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

use crate::i18n::{tr, tr_args};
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
        // Ремонт сховища й експорт діагностики передають назву операції в request.action.
        let operation = if method == "preferences" {
            payload["request"]["action"].as_str().unwrap_or("")
        } else {
            method.as_str()
        };
        let timeout = if is_long_operation(operation) {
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
                    .ok_or_else(|| tr("Некоректний формат запиту до ядра."))?;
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
                        Err(tr("stdin ядра закрито"))
                    }
                };
                if let Err(err) = write_res {
                    inner.pending.lock().await.remove(&id);
                    reap_process(&inner).await;
                    return Err(tr_args("Не вдалося надіслати команду ядру: {0}", &[&err]));
                }

                let response = match tokio::time::timeout(timeout, rx).await {
                    Ok(Ok(res)) => res?,
                    Ok(Err(_)) => return Err(tr("З’єднання з ядром втрачено.")),
                    Err(_) => {
                        inner.pending.lock().await.remove(&id);
                        return Err(tr("Час очікування відповіді ядра вичерпано."));
                    }
                };

                serde_json::from_value::<T>(response)
                    .map_err(|e| tr_args("Помилка розбору відповіді ядра ({0}): {1}", &[&method, &e]))
            })
            .await
            .map_err(|e| tr_args("Внутрішня помилка виконання запиту: {0}", &[&e]))?
    }

    pub async fn retry_start(&self) -> Result<(), String> {
        *self.inner.last_start_error.lock().await = None;
        let inner = self.inner.clone();
        runtime()
            .spawn(async move { ensure_started(&inner).await.map(|_| ()) })
            .await
            .map_err(|e| tr_args("Внутрішня помилка запуску ядра: {0}", &[&e]))?
    }

    pub async fn shutdown_async(&self) {
        reap_process(&self.inner).await;
    }

    /// Закриває канал до ядра, але не зупиняє його: ядро саме завершиться, коли закінчаться
    /// гра та встановлення, а новий клієнт зможе до нього під'єднатися.
    pub fn detach(&self) {
        let inner = self.inner.clone();
        runtime().block_on(async move {
            drop(detach_process(&inner).await);
        });
    }

    /// Те саме, але дає вільному ядру час завершитися, щоб новий клієнт запустив своє.
    pub async fn detach_async(&self) {
        let inner = self.inner.clone();
        let _ = runtime()
            .spawn(async move {
                if let Some(mut child) = detach_process(&inner).await {
                    let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
                }
            })
            .await;
    }
}

async fn detach_process(inner: &Arc<CoreClientInner>) -> Option<Child> {
    let proc_handle = inner.process.lock().await.take()?;
    let _ = proc_handle.stdin.lock().await.take();
    let child = proc_handle.child.lock().await.take();
    child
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
            tr_args("Не вдалося запустити gradient-core ({0}): {1}", &[&core_path.display(), &e])
        })?;

    let stdin = match child.stdin.take() {
        Some(s) => s,
        None => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(tr("Не вдалося відкрити stdin ядра."));
        }
    };
    let stdout = match child.stdout.take() {
        Some(s) => s,
        None => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(tr("Не вдалося відкрити stdout ядра."));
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
            return Err(tr_args("Помилка читання stdout ядра: {0}", &[&e]));
        }
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(tr("Ядро не відповіло вчасно під час запуску."));
        }
    };

    let Some(first_line) = handshake else {
        let _ = child.wait().await;
        let diag = format_stderr(&inner.stderr_lines).await;
        return Err(if diag.is_empty() {
            tr("Процес gradient-core завершився до ініціалізації.")
        } else {
            tr_args("Процес gradient-core завершився до ініціалізації.{0}", &[&diag])
        });
    };

    let hello: Value = match serde_json::from_str(&first_line) {
        Ok(v) => v,
        Err(e) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(tr_args("Некоректне вітання протоколу ядра: {0}", &[&e]));
        }
    };
    let protocol = hello.get("protocol").and_then(Value::as_u64).unwrap_or(0);
    if !matches!(protocol, 1 | 2) {
        let _ = child.kill().await;
        let _ = child.wait().await;
        return Err(tr_args("Непідтримувана версія протоколу ядра: {0}", &[&protocol]));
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
            let msg = tr_args("Ядро завершило роботу.{0}", &[&diag]);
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
    lower.contains("gradient core")
        && (lower.contains("уже працює") || lower.contains("already running"))
}

fn resolve_core_binary() -> Result<PathBuf, String> {
    if let Ok(explicit) = std::env::var("GRADIENT_CORE") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Ok(path);
        }
        return Err(tr_args("Змінна GRADIENT_CORE вказує на неіснуючий файл: {0}", &[&path.display()]));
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

    Err(tr("Не знайдено виконуваний файл gradient-core. Зберіть його в core/ або задайте GRADIENT_CORE."))
}

fn is_long_operation(method: &str) -> bool {
    matches!(
        method,
        "download_java_runtime"
            | "store_repair"
            | "store_cleanup"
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
        return Err(tr("Вставте посилання перенаправлення або код авторизації."));
    }
    if let Ok(parsed) = url::Url::parse(trimmed) {
        if parsed.scheme() != "https" || parsed.host_str() != Some("login.live.com") {
            return Err(tr("Очікується HTTPS-посилання з домену login.live.com."));
        }
        if let Some((_, err)) = parsed.query_pairs().find(|(k, _)| k == "error") {
            let desc = parsed
                .query_pairs()
                .find(|(k, _)| k == "error_description")
                .map(|(_, v)| v.into_owned())
                .unwrap_or_else(|| err.into_owned());
            return Err(tr_args("Помилка входу Microsoft: {0}", &[&desc]));
        }
        if let Some((_, code)) = parsed.query_pairs().find(|(k, _)| k == "code") {
            let code = code.trim().to_owned();
            if !code.is_empty() {
                return Ok(code);
            }
        }
        return Err(tr("У вставленому посиланні не знайдено параметр code."));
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
    fn only_the_core_lock_message_counts_as_locked() {
        assert!(is_core_locked_error("Інший процес Gradient Core уже працює (ймовірно, запущено Minecraft)."));
        assert!(!is_core_locked_error("Failed to download block textures"));
        assert!(!is_core_locked_error("database is locked"));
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
