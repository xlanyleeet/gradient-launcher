//! Канал до `gradient-core`: рядки JSON через stdin і stdout. Основа взята з `linux/`.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::runtime::Runtime;
use tokio::sync::{Mutex, oneshot};

use crate::models::{CoreEvent, InstallJob, World, WorldEntry};

static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("не вдалося створити середовище tokio")
});

struct CoreProcess {
    /// Ядро живе довше за вікно, тому тут воно лише зберігається, а не зупиняється.
    child: Mutex<Option<Child>>,
    stdin: Mutex<Option<ChildStdin>>,
}

struct Inner {
    start_lock: Mutex<()>,
    process: Mutex<Option<Arc<CoreProcess>>>,
    last_start_error: Mutex<Option<(Instant, String)>>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>,
    stderr_lines: Mutex<VecDeque<String>>,
    next_id: AtomicU64,
    event_tx: async_channel::Sender<CoreEvent>,
}

/// Коли вікно закривається, канал закривається разом із ним. Ядро саме завершить роботу, щойно
/// закінчаться гра та встановлення, а нове вікно зможе до нього під'єднатися.
#[derive(Clone)]
pub struct CoreClient {
    inner: Arc<Inner>,
}

/// Виконує роботу поза потоком інтерфейсу. `None`, якщо вона аварійно завершилася.
pub fn background<T: Send + 'static>(
    work: impl Future<Output = T> + Send + 'static,
) -> impl Future<Output = Option<T>> {
    let task = RUNTIME.spawn(work);
    async move { task.await.ok() }
}

impl CoreClient {
    pub fn new() -> (Self, async_channel::Receiver<CoreEvent>) {
        let (event_tx, event_rx) = async_channel::unbounded();
        let inner = Arc::new(Inner {
            start_lock: Mutex::default(),
            process: Mutex::default(),
            last_start_error: Mutex::default(),
            pending: Mutex::default(),
            stderr_lines: Mutex::default(),
            next_id: AtomicU64::new(1),
            event_tx,
        });
        (Self { inner }, event_rx)
    }

    /// Виконує запит поза потоком інтерфейсу.
    pub fn call<T: DeserializeOwned + Send + 'static>(
        &self,
        payload: Value,
    ) -> impl Future<Output = Result<T, String>> + use<T> {
        let inner = self.inner.clone();
        let task = RUNTIME.spawn(async move { request(&inner, payload).await });
        async move {
            task.await
                .map_err(|err| format!("Внутрішня помилка запиту: {err}"))?
        }
    }

    /// Світи збірки разом з іконками, які гра зберегла в їхніх папках.
    pub fn worlds(&self, id: String) -> impl Future<Output = Result<Vec<World>, String>> + use<> {
        let inner = self.inner.clone();
        let task = RUNTIME.spawn(async move {
            let mut worlds: Vec<WorldEntry> =
                request(&inner, json!({ "method": "worlds", "id": id })).await?;
            // Дата у форматі ISO впорядковується як текст.
            worlds.sort_by(|a, b| b.last_played.cmp(&a.last_played));
            let folder =
                request::<PathBuf>(&inner, json!({ "method": "profile_folder", "id": id }))
                    .await
                    .ok();
            let mut found = Vec::with_capacity(worlds.len());
            for entry in worlds {
                let icon = folder
                    .as_ref()
                    .map(|folder| folder.join("saves").join(&entry.id).join("icon.png"));
                let icon = match icon {
                    Some(path) if tokio::fs::try_exists(&path).await.unwrap_or(false) => Some(path),
                    _ => None,
                };
                found.push(World { entry, icon });
            }
            Ok(found)
        });
        async move {
            task.await
                .map_err(|err| format!("Внутрішня помилка запиту: {err}"))?
        }
    }
}

async fn request<T: DeserializeOwned>(inner: &Arc<Inner>, mut payload: Value) -> Result<T, String> {
    let method = payload["method"].as_str().unwrap_or_default().to_owned();
    let timeout = Duration::from_secs(if is_long_operation(&method) { 600 } else { 60 });

    let process = ensure_started(inner).await?;
    let id = inner.next_id.fetch_add(1, Ordering::Relaxed);
    payload["req_id"] = id.into();

    let (tx, rx) = oneshot::channel();
    inner.pending.lock().await.insert(id, tx);

    let written = match process.stdin.lock().await.as_mut() {
        Some(stdin) => stdin
            .write_all(format!("{payload}\n").as_bytes())
            .await
            .map_err(|err| err.to_string()),
        None => Err("канал закрито".to_owned()),
    };
    if let Err(err) = written {
        inner.pending.lock().await.remove(&id);
        reap(inner, &process).await;
        return Err(format!("Не вдалося надіслати команду ядру: {err}"));
    }

    let reply = match tokio::time::timeout(timeout, rx).await {
        Ok(Ok(reply)) => reply?,
        Ok(Err(_)) => return Err("З’єднання з ядром втрачено.".to_owned()),
        Err(_) => {
            inner.pending.lock().await.remove(&id);
            return Err("Ядро не відповіло вчасно.".to_owned());
        }
    };
    serde_json::from_value(reply)
        .map_err(|err| format!("Незрозуміла відповідь ядра ({method}): {err}"))
}

/// Прибирає саме цей процес: замість нього вже міг запуститися інший.
async fn reap(inner: &Arc<Inner>, process: &Arc<CoreProcess>) {
    inner
        .process
        .lock()
        .await
        .take_if(|current| Arc::ptr_eq(current, process));
    process.stdin.lock().await.take();
    if let Some(mut child) = process.child.lock().await.take()
        && tokio::time::timeout(Duration::from_secs(2), child.wait())
            .await
            .is_err()
    {
        let _ = child.kill().await;
    }
}

async fn ensure_started(inner: &Arc<Inner>) -> Result<Arc<CoreProcess>, String> {
    let _guard = inner.start_lock.lock().await;
    if let Some(process) = inner.process.lock().await.clone() {
        return Ok(process);
    }
    // Кілька запитів поспіль не повинні щоразу запускати ядро, яке щойно не змогло стартувати.
    if let Some((when, err)) = inner.last_start_error.lock().await.as_ref()
        && when.elapsed() < Duration::from_secs(2)
    {
        return Err(err.clone());
    }
    let started = start(inner).await;
    *inner.last_start_error.lock().await = started
        .as_ref()
        .err()
        .map(|err| (Instant::now(), err.clone()));
    started
}

async fn start(inner: &Arc<Inner>) -> Result<Arc<CoreProcess>, String> {
    inner.stderr_lines.lock().await.clear();

    let path = core_binary()?;
    let mut command = Command::new(&path);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|err| format!("Не вдалося запустити {}: {err}", path.display()))?;
    let (Some(stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        let _ = child.kill().await;
        return Err("Не вдалося відкрити канал до ядра.".to_owned());
    };

    let weak = Arc::downgrade(inner);
    let stderr_task = tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let Some(inner) = weak.upgrade() else { break };
            let mut tail = inner.stderr_lines.lock().await;
            if tail.len() >= 5 {
                tail.pop_front();
            }
            tail.push_back(clean_error(&line));
        }
    });

    let mut lines = BufReader::new(stdout).lines();
    let hello = match tokio::time::timeout(Duration::from_secs(20), lines.next_line()).await {
        Ok(Ok(Some(line))) => serde_json::from_str::<Value>(&line)
            .ok()
            .and_then(|hello| hello["protocol"].as_u64())
            .ok_or_else(|| "Ядро надіслало незрозуміле вітання.".to_owned()),
        Ok(Ok(None)) => {
            let _ = stderr_task.await;
            let reason = stderr_tail(inner).await;
            Err(if reason.is_empty() {
                "Ядро завершилося під час запуску.".to_owned()
            } else {
                reason
            })
        }
        Ok(Err(err)) => Err(format!("Не вдалося прочитати відповідь ядра: {err}")),
        Err(_) => Err("Ядро не відповіло вчасно під час запуску.".to_owned()),
    };
    let hello = hello.and_then(|version| match version {
        1 | 2 => Ok(()),
        _ => Err(format!("Непідтримувана версія протоколу ядра: {version}.")),
    });
    if let Err(err) = hello {
        let _ = child.kill().await;
        return Err(err);
    }

    let process = Arc::new(CoreProcess {
        child: Mutex::new(Some(child)),
        stdin: Mutex::new(Some(stdin)),
    });
    *inner.process.lock().await = Some(process.clone());

    let weak = Arc::downgrade(inner);
    let reader_process = process.clone();
    tokio::spawn(async move {
        while let Ok(Some(line)) = lines.next_line().await {
            let Some(inner) = weak.upgrade() else { return };
            let Ok(value) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if let Some(id) = value["req_id"].as_u64() {
                if let Some(tx) = inner.pending.lock().await.remove(&id) {
                    let _ = tx.send(parse_reply(value));
                }
            } else if let Some(event) = parse_event(&value) {
                let _ = inner.event_tx.try_send(event);
            }
        }

        let Some(inner) = weak.upgrade() else { return };
        reap(&inner, &reader_process).await;
        let reason = stderr_tail(&inner).await;
        for (_, tx) in inner.pending.lock().await.drain() {
            let _ = tx.send(Err("Ядро несподівано завершило роботу.".to_owned()));
        }
        let _ = inner.event_tx.try_send(CoreEvent::CoreExited(reason));
    });

    Ok(process)
}

async fn stderr_tail(inner: &Inner) -> String {
    let lines = inner.stderr_lines.lock().await;
    lines.iter().cloned().collect::<Vec<_>>().join("\n")
}

/// Rust друкує помилку `main` як `Error: "…"`.
fn clean_error(raw: &str) -> String {
    let raw = raw.trim();
    let Some(rest) = raw.strip_prefix("Error:").map(str::trim) else {
        return raw.to_owned();
    };
    serde_json::from_str(rest).unwrap_or_else(|_| rest.to_owned())
}

fn core_binary() -> Result<PathBuf, String> {
    if let Some(explicit) = std::env::var_os("GRADIENT_CORE") {
        let path = PathBuf::from(explicit);
        return if path.is_file() {
            Ok(path)
        } else {
            Err(format!(
                "Змінна GRADIENT_CORE вказує на файл, якого немає: {}",
                path.display()
            ))
        };
    }

    let name = format!("gradient-core{}", std::env::consts::EXE_SUFFIX);
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        candidates.push(exe.with_file_name(&name));
    }
    #[cfg(debug_assertions)]
    {
        // Неоптимізованому ядру бракує стека потоків, тому потрібна саме release-збірка.
        let target = concat!(env!("CARGO_MANIFEST_DIR"), "/../core/target/release");
        candidates.push(PathBuf::from(target).join(&name));
    }
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| {
            format!("Не знайдено {name}. Збери його в папці core з --release або вкажи шлях у GRADIENT_CORE.")
        })
}

/// Залежать від мережі, розміру збірки або запуску гри й можуть тривати понад хвилину.
fn is_long_operation(method: &str) -> bool {
    matches!(
        method,
        "play"
            | "open_world"
            | "create_profile"
            | "update_content"
            | "update_all_content"
            | "profile_size"
            | "finish_login"
            | "discover"
            | "current_skin_preview"
            | "skin_library"
            | "upload_skin"
            | "equip_skin"
            | "equip_cape"
            | "remove_skin"
            | "reset_skin"
            | "import"
            | "import_profile"
            | "detect_java"
            | "download_java_runtime"
    )
}

fn parse_reply(mut value: Value) -> Result<Value, String> {
    match value["error"].as_str() {
        Some(err) => Err(clean_error(err)),
        None => Ok(value["ok"].take()),
    }
}

fn parse_event(value: &Value) -> Option<CoreEvent> {
    match value["event"].as_str()? {
        "job" => serde_json::from_value::<InstallJob>(value["job"].clone())
            .ok()
            .map(CoreEvent::Job),
        "instance" | "process" => Some(CoreEvent::Instance {
            instance_id: value["instance_id"].as_str().unwrap_or_default().to_owned(),
        }),
        "log" => Some(CoreEvent::Log {
            instance_id: value["instance_id"].as_str()?.to_owned(),
        }),
        _ => None,
    }
}

/// Лише сторінка входу Microsoft: інших адрес застосунок у браузері не відкриває.
pub fn check_login_url(url: &str) -> Result<(), String> {
    let trusted = url::Url::parse(url).is_ok_and(|url| {
        url.scheme() == "https"
            && matches!(
                url.host_str(),
                Some("login.live.com" | "login.microsoftonline.com")
            )
    });
    if trusted {
        Ok(())
    } else {
        Err("Ядро повернуло недовірену адресу входу.".to_owned())
    }
}

/// Дістає код входу з адреси, на яку Microsoft переспрямувала браузер, або приймає сам код.
pub fn extract_oauth_code(input: &str) -> Result<String, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Встав адресу сторінки, на якій закінчився вхід.".to_owned());
    }
    let Ok(url) = url::Url::parse(input) else {
        return Ok(input.to_owned());
    };
    if url.scheme() != "https" || url.host_str() != Some("login.live.com") {
        return Err("Адреса має починатися з https://login.live.com.".to_owned());
    }
    let param = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    if let Some(error) = param("error") {
        let reason = param("error_description").unwrap_or(error);
        return Err(format!("Microsoft відхилила вхід: {reason}"));
    }
    param("code").ok_or_else(|| "У цій адресі немає коду входу. Скопіюй її повністю.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ok_and_error_replies() {
        assert_eq!(parse_reply(json!({ "ok": [1, 2] })), Ok(json!([1, 2])));
        assert_eq!(parse_reply(json!({ "ok": null })), Ok(Value::Null));
        assert_eq!(
            parse_reply(json!({ "error": "Помилка" })),
            Err("Помилка".to_owned())
        );
        assert_eq!(
            clean_error(r#"Error: "Ядро \"зайняте\"""#),
            "Ядро \"зайняте\""
        );
    }

    #[test]
    fn parses_push_events() {
        let event = parse_event(&json!({ "event": "job", "job": {
            "job_id": "00000000-0000-0000-0000-000000000001",
            "instance_id": "p1", "status": "running", "phase": "downloading_minecraft",
            "paused": false, "can_pause": true, "can_cancel": true, "progress": 0.5, "error": null,
        } }));
        assert!(matches!(event, Some(CoreEvent::Job(job)) if job.is_active() && job.can_cancel));
        let event = parse_event(&json!({ "event": "log", "instance_id": "p1" }));
        assert!(matches!(event, Some(CoreEvent::Log { instance_id }) if instance_id == "p1"));
    }

    #[test]
    fn only_microsoft_pages_are_opened() {
        assert!(check_login_url("https://login.live.com/oauth20_authorize.srf?a=b").is_ok());
        assert!(check_login_url("http://login.live.com/").is_err());
        assert!(check_login_url("https://login.live.com.example.com/").is_err());
    }

    #[test]
    fn extracts_oauth_code_from_url_or_raw() {
        let page = "https://login.live.com/oauth20_desktop.srf";
        let code = extract_oauth_code(&format!("{page}?code=M.C501_BAY.2.U.12345&lc=1033"));
        assert_eq!(code.as_deref(), Ok("M.C501_BAY.2.U.12345"));
        assert_eq!(
            extract_oauth_code("  RAW_CODE  ").as_deref(),
            Ok("RAW_CODE")
        );
        assert!(extract_oauth_code(&format!("{page}?error=access_denied")).is_err());
        assert!(extract_oauth_code("https://example.com/oauth?code=123").is_err());
        assert!(extract_oauth_code("").is_err());
    }
}
