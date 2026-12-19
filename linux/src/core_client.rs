use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex, oneshot};

use crate::models::{CoreEvent, InstallJob};

static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

pub fn runtime() -> &'static tokio::runtime::Runtime {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("failed to initialize tokio runtime")
    })
}

struct CoreProcess {
    child: Mutex<Option<Child>>,
    stdin: Mutex<Option<ChildStdin>>,
}

struct CoreClientInner {
    start_lock: Mutex<()>,
    process: Mutex<Option<Arc<CoreProcess>>>,
    last_start_error: Mutex<Option<(Instant, String)>>,
    pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>,
    stderr_lines: Arc<Mutex<VecDeque<String>>>,
    next_id: AtomicU64,
    event_tx: async_channel::Sender<CoreEvent>,
}

#[derive(Clone)]
pub struct CoreClient {
    inner: Arc<CoreClientInner>,
}

impl CoreClient {
    pub fn new() -> (Self, async_channel::Receiver<CoreEvent>) {
        let (event_tx, event_rx) = async_channel::bounded(512);
        let client = Self {
            inner: Arc::new(CoreClientInner {
                start_lock: Mutex::new(()),
                process: Mutex::new(None),
                last_start_error: Mutex::new(None),
                pending: Arc::new(Mutex::new(HashMap::new())),
                stderr_lines: Arc::new(Mutex::new(VecDeque::with_capacity(50))),
                next_id: AtomicU64::new(1),
                event_tx,
            }),
        };
        (client, event_rx)
    }

    pub async fn call<T: DeserializeOwned + Send + 'static>(&self, mut payload: Value) -> Result<T, String> {
        let method = payload
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let timeout = if is_long_operation(&method) {
            Duration::from_secs(600)
        } else {
            Duration::from_secs(60)
        };

        let inner = self.inner.clone();
        runtime()
            .spawn(async move {
                let proc_handle = ensure_started(&inner).await?;
                let id = inner.next_id.fetch_add(1, Ordering::Relaxed);
                let obj = payload
                    .as_object_mut()
                    .ok_or_else(|| "Некоректний формат запиту до ядра.".to_owned())?;
                obj.insert("req_id".to_owned(), Value::from(id));
                let line = serde_json::to_string(&payload).map_err(|e| e.to_string())?;

                let (tx, rx) = oneshot::channel();
                inner.pending.lock().await.insert(id, tx);

                let write_res = {
                    let mut stdin_guard = proc_handle.stdin.lock().await;
                    if let Some(stdin) = stdin_guard.as_mut() {
                        stdin
                            .write_all(format!("{line}\n").as_bytes())
                            .await
                            .map_err(|e| e.to_string())
                    } else {
                        Err("stdin ядра закрито".to_owned())
                    }
                };
                if let Err(err) = write_res {
                    inner.pending.lock().await.remove(&id);
                    reap_process(&inner).await;
                    return Err(format!("Не вдалося надіслати команду ядру: {err}"));
                }

                let response = match tokio::time::timeout(timeout, rx).await {
                    Ok(Ok(res)) => res?,
                    Ok(Err(_)) => return Err("З’єднання з ядром втрачено.".to_owned()),
                    Err(_) => {
                        inner.pending.lock().await.remove(&id);
                        return Err("Час очікування відповіді ядра вичерпано.".to_owned());
                    }
                };

                serde_json::from_value::<T>(response)
                    .map_err(|e| format!("Помилка розбору відповіді ядра ({method}): {e}"))
            })
            .await
            .map_err(|e| format!("Внутрішня помилка виконання запиту: {e}"))?
    }

    pub async fn retry_start(&self) -> Result<(), String> {
        *self.inner.last_start_error.lock().await = None;
        let inner = self.inner.clone();
        runtime()
            .spawn(async move { ensure_started(&inner).await.map(|_| ()) })
            .await
            .map_err(|e| format!("Внутрішня помилка запуску ядра: {e}"))?
    }

    pub async fn shutdown_async(&self) {
        reap_process(&self.inner).await;
    }

    pub fn shutdown(&self) {
        let this = self.clone();
        let _ = runtime().block_on(async move {
            this.shutdown_async().await;
        });
    }
}

async fn reap_process(inner: &Arc<CoreClientInner>) {
    let proc_opt = inner.process.lock().await.take();
    if let Some(proc_handle) = proc_opt {
        let _ = proc_handle.stdin.lock().await.take();
        if let Some(mut child) = proc_handle.child.lock().await.take() {
            match tokio::time::timeout(Duration::from_secs(2), child.wait()).await {
                Ok(_) => {}
                Err(_) => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                }
            }
        }
    }
}

async fn ensure_started(inner: &Arc<CoreClientInner>) -> Result<Arc<CoreProcess>, String> {
    if let Some(existing) = inner.process.lock().await.clone() {
        return Ok(existing);
    }

    let _guard = inner.start_lock.lock().await;
    if let Some(existing) = inner.process.lock().await.clone() {
        return Ok(existing);
    }

    // Coalesce concurrent startup failures within a short window so queued calls
    // don't repeatedly spawn gradient-core.
    if let Some((when, err)) = inner.last_start_error.lock().await.as_ref() {
        if when.elapsed() < Duration::from_secs(2) {
            return Err(err.clone());
        }
    }

    let res = start_core_process(inner).await;
    match &res {
        Ok(_) => {
            *inner.last_start_error.lock().await = None;
        }
        Err(err) => {
            *inner.last_start_error.lock().await = Some((Instant::now(), err.clone()));
            if is_core_locked_error(err) {
                let _ = inner.event_tx.try_send(CoreEvent::CoreLocked(err.clone()));
            }
        }
    }
    res
}

async fn start_core_process(inner: &Arc<CoreClientInner>) -> Result<Arc<CoreProcess>, String> {
    inner.stderr_lines.lock().await.clear();

    let core_path = resolve_core_binary()?;
    let mut child = Command::new(&core_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(false)
        .spawn()
        .map_err(|e| {
            format!(
                "Не вдалося запустити gradient-core ({}): {e}",
                core_path.display()
            )
        })?;

    let stdin = match child.stdin.take() {
        Some(s) => s,
        None => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err("Не вдалося відкрити stdin ядра.".to_owned());
        }
    };
    let stdout = match child.stdout.take() {
        Some(s) => s,
        None => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err("Не вдалося відкрити stdout ядра.".to_owned());
        }
    };
    let stderr = child.stderr.take();

    if let Some(stderr) = stderr {
        let stderr_lines = inner.stderr_lines.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let mut buf = stderr_lines.lock().await;
                if buf.len() >= 50 {
                    buf.pop_front();
                }
                buf.push_back(line);
            }
        });
    }

    let mut stdout_lines = BufReader::new(stdout).lines();
    let handshake = match tokio::time::timeout(Duration::from_secs(20), stdout_lines.next_line()).await {
        Ok(Ok(line)) => line,
        Ok(Err(e)) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(format!("Помилка читання stdout ядра: {e}"));
        }
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err("Ядро не відповіло вчасно під час запуску.".to_owned());
        }
    };

    let Some(first_line) = handshake else {
        let _ = child.wait().await;
        let diag = format_stderr(&inner.stderr_lines).await;
        return Err(if diag.is_empty() {
            "Процес gradient-core завершився до ініціалізації.".to_owned()
        } else {
            format!("Процес gradient-core завершився до ініціалізації.{diag}")
        });
    };

    let hello: Value = match serde_json::from_str(&first_line) {
        Ok(v) => v,
        Err(e) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(format!("Некоректне вітання протоколу ядра: {e}"));
        }
    };
    let protocol = hello.get("protocol").and_then(Value::as_u64).unwrap_or(0);
    if !matches!(protocol, 1 | 2) {
        let _ = child.kill().await;
        let _ = child.wait().await;
        return Err(format!("Непідтримувана версія протоколу ядра: {protocol}"));
    }

    let proc_handle = Arc::new(CoreProcess {
        child: Mutex::new(Some(child)),
        stdin: Mutex::new(Some(stdin)),
    });
    *inner.process.lock().await = Some(proc_handle.clone());

    let inner_weak = Arc::downgrade(inner);
    tokio::spawn(async move {
        while let Ok(Some(line)) = stdout_lines.next_line().await {
            let Some(inner) = inner_weak.upgrade() else {
                break;
            };
            let Ok(value) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if let Some(req_id) = value.get("req_id").and_then(Value::as_u64) {
                if let Some(tx) = inner.pending.lock().await.remove(&req_id) {
                    let _ = tx.send(parse_reply(value));
                }
                continue;
            }
            if let Some(event) = parse_event(&value) {
                let _ = inner.event_tx.try_send(event);
            }
        }

        if let Some(inner) = inner_weak.upgrade() {
            reap_process(&inner).await;
            let diag = format_stderr(&inner.stderr_lines).await;
            let msg = format!("Ядро завершило роботу.{diag}");
            let mut pending = inner.pending.lock().await;
            for (_, tx) in pending.drain() {
                let _ = tx.send(Err(msg.clone()));
            }
            if is_core_locked_error(&msg) {
                let _ = inner.event_tx.try_send(CoreEvent::CoreLocked(msg));
            } else {
                let _ = inner.event_tx.try_send(CoreEvent::CoreExited(msg));
            }
        }
    });

    Ok(proc_handle)
}

async fn format_stderr(lines: &Arc<Mutex<VecDeque<String>>>) -> String {
    let guard = lines.lock().await;
    if guard.is_empty() {
        return String::new();
    }
    let tail: Vec<_> = guard
        .iter()
        .rev()
        .take(5)
        .rev()
        .map(|l| clean_core_error(l))
        .collect();
    format!("\n{}", tail.join("\n"))
}

pub fn clean_core_error(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("Error:") {
        let inner = rest.trim();
        if inner.len() >= 2 && inner.starts_with('"') && inner.ends_with('"') {
            return inner[1..inner.len() - 1]
                .replace("\\\"", "\"")
                .replace("\\n", "\n");
        }
        return inner.to_owned();
    }
    trimmed.to_owned()
}

pub fn is_core_locked_error(msg: &str) -> bool {
    let lower = msg.to_lowercase();
    lower.contains("already running")
        || lower.contains("failed to acquire lock")
        || lower.contains("lock")
        || lower.contains("resource temporarily unavailable")
        || lower.contains("зайнято")
        || lower.contains("інший екземпляр")
        || lower.contains("another instance")
}

fn resolve_core_binary() -> Result<PathBuf, String> {
    if let Ok(explicit) = std::env::var("GRADIENT_CORE") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Ok(path);
        }
        return Err(format!(
            "Змінна GRADIENT_CORE вказує на неіснуючий файл: {}",
            path.display()
        ));
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("gradient-core");
            if sibling.is_file() {
                return Ok(sibling);
            }
        }
    }

    #[cfg(debug_assertions)]
    for candidate in [
        "../core/target/release/gradient-core",
        "../core/target/debug/gradient-core",
        "core/target/release/gradient-core",
        "core/target/debug/gradient-core",
    ] {
        let path = PathBuf::from(candidate);
        if path.is_file() {
            return Ok(path);
        }
    }

    Err("Не знайдено виконуваний файл gradient-core. Зберіть його в core/ або задайте GRADIENT_CORE.".to_owned())
}

fn is_long_operation(method: &str) -> bool {
    matches!(
        method,
        "download_java_runtime"
            | "store_repair"
            | "export_debug"
            | "update_all_content"
            | "import"
            | "import_profile"
            | "update_modpack"
            | "export_profile"
            | "backup_world"
            | "discover"
            | "play"
            | "open_world"
            | "join_server"
            | "join_server_address"
            // Залежать від мережі або розміру профілю: на повільному інтернеті тривають понад хвилину.
            | "update_content"
            | "switch_mod_version"
            | "export_screenshots"
            | "upload_log"
            | "detect_java"
            | "profile_size"
            | "create_profile"
            | "add_content"
            | "add_mod"
            | "finish_login"
            | "copy_file"
    )
}

pub fn parse_reply(value: Value) -> Result<Value, String> {
    if let Some(err) = value.get("error").and_then(Value::as_str) {
        return Err(clean_core_error(err));
    }
    Ok(value.get("ok").cloned().unwrap_or(Value::Null))
}

pub fn parse_event(value: &Value) -> Option<CoreEvent> {
    let kind = value.get("event").and_then(Value::as_str)?;
    match kind {
        "job" => {
            let job = serde_json::from_value::<InstallJob>(value.get("job")?.clone()).ok()?;
            Some(CoreEvent::Job(job))
        }
        "process" => Some(CoreEvent::Process {
            instance_id: value.get("instance_id")?.as_str()?.to_owned(),
            kind: value
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        }),
        "instance" => Some(CoreEvent::Instance {
            instance_id: value
                .get("instance_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        }),
        "log" => Some(CoreEvent::Log {
            instance_id: value.get("instance_id")?.as_str()?.to_owned(),
        }),
        _ => None,
    }
}

/// Extracts an OAuth `code` from either a full redirect URL (`https://login.live.com/oauth20_desktop.srf?code=...`)
/// or a raw code string pasted by the user.
pub fn extract_oauth_code(input: &str) -> Result<String, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Вставте посилання перенаправлення або код авторизації.".to_owned());
    }
    if let Ok(parsed) = url::Url::parse(trimmed) {
        if parsed.scheme() != "https" || parsed.host_str() != Some("login.live.com") {
            return Err("Очікується HTTPS-посилання з домену login.live.com.".to_owned());
        }
        if let Some((_, err)) = parsed.query_pairs().find(|(k, _)| k == "error") {
            let desc = parsed
                .query_pairs()
                .find(|(k, _)| k == "error_description")
                .map(|(_, v)| v.into_owned())
                .unwrap_or_else(|| err.into_owned());
            return Err(format!("Помилка входу Microsoft: {desc}"));
        }
        if let Some((_, code)) = parsed.query_pairs().find(|(k, _)| k == "code") {
            let code = code.trim().to_owned();
            if !code.is_empty() {
                return Ok(code);
            }
        }
        return Err("У вставленому посиланні не знайдено параметр code.".to_owned());
    }
    Ok(trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_ok_and_error_replies() {
        assert_eq!(parse_reply(json!({ "ok": [1, 2] })).unwrap(), json!([1, 2]));
        assert_eq!(
            parse_reply(json!({ "error": "Помилка" })).unwrap_err(),
            "Помилка"
        );
    }

    #[test]
    fn parses_push_events() {
        let job_evt = parse_event(&json!({
            "event": "job",
            "job": {
                "job_id": "00000000-0000-0000-0000-000000000001",
                "instance_id": "p1",
                "status": "running",
                "phase": "downloading",
                "paused": false,
                "can_pause": true,
                "can_cancel": true,
                "progress": 0.5
            }
        }));
        assert!(matches!(job_evt, Some(CoreEvent::Job(_))));

        let log_evt = parse_event(&json!({ "event": "log", "instance_id": "p1" }));
        assert!(matches!(log_evt, Some(CoreEvent::Log { instance_id }) if instance_id == "p1"));
    }

    #[test]
    fn extracts_oauth_code_from_url_or_raw() {
        let url = "https://login.live.com/oauth20_desktop.srf?code=M.C501_BAY.2.U.12345&lc=1033";
        assert_eq!(extract_oauth_code(url).unwrap(), "M.C501_BAY.2.U.12345");
        assert_eq!(extract_oauth_code("  RAW_CODE_123  ").unwrap(), "RAW_CODE_123");
        assert!(extract_oauth_code("https://login.live.com/oauth20_desktop.srf?error=access_denied").is_err());
        assert!(extract_oauth_code("https://evil.example.com/oauth?code=123").is_err());
        assert!(extract_oauth_code("http://login.live.com/oauth20_desktop.srf?code=123").is_err());
    }
}
