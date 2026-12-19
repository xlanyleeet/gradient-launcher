use std::collections::HashMap;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, LazyLock, OnceLock, RwLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use theseus::{State, data, minecraft_auth};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::{Mutex, mpsc, oneshot};

const RELEASES_API_URL: &str = "https://api.github.com/repos/horizon-rust/horizon/releases";
const MAX_ARCHIVE_BYTES: usize = 300 * 1024 * 1024;
const MAX_LOG_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HorizonProfileConfig {
    #[serde(default)]
    pub release_tag: Option<String>,
}

pub struct HorizonBinaries {
    pub client: PathBuf,
    pub prepare: Option<PathBuf>,
}

struct HorizonProcess {
    pid: u32,
    kill_tx: Option<oneshot::Sender<()>>,
}

#[derive(Debug, Serialize)]
struct SessionStdinPayload<'a> {
    name: &'a str,
    uuid: String,
    access_token: &'a str,
    user_type: &'a str,
    xuid: &'a str,
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct GitHubAsset {
    /// Унікальний ID завантаження: змінюється з кожною новою збіркою, навіть
    /// якщо тег той самий (`nightly`), тому використовується в імені кешу.
    #[serde(default)]
    id: u64,
    name: String,
    #[serde(default)]
    url: String,
    browser_download_url: String,
}

static PROFILES: OnceLock<RwLock<HashMap<String, HorizonProfileConfig>>> = OnceLock::new();
static PROFILES_LOADED: OnceLock<Mutex<bool>> = OnceLock::new();
static HORIZON_PROCESSES: LazyLock<Mutex<HashMap<String, HorizonProcess>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static HORIZON_LOGS: LazyLock<Mutex<HashMap<String, Arc<Mutex<String>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

fn http_client() -> super::Result<&'static reqwest::Client> {
    if let Some(client) = HTTP_CLIENT.get() {
        return Ok(client);
    }
    let client = reqwest::Client::builder()
        .user_agent("Gradient-Native")
        .https_only(true)
        .timeout(Duration::from_secs(120))
        .build()?;
    let _ = HTTP_CLIENT.set(client);
    Ok(HTTP_CLIENT.get().expect("client initialized"))
}

fn profiles_map() -> &'static RwLock<HashMap<String, HorizonProfileConfig>> {
    PROFILES.get_or_init(|| RwLock::new(HashMap::new()))
}

async fn horizon_root_dir() -> super::Result<PathBuf> {
    let state = State::get().await?;
    let caches = state.directories.caches_dir();
    let base = caches.parent().unwrap_or(&caches);
    Ok(base.join("horizon"))
}

pub async fn load_profiles_if_needed() -> super::Result<()> {
    let lock = PROFILES_LOADED.get_or_init(|| Mutex::new(false));
    let mut loaded = lock.lock().await;
    if *loaded {
        return Ok(());
    }
    let path = horizon_root_dir().await?.join("profiles.json");
    if tokio::fs::try_exists(&path).await.unwrap_or(false) {
        if let Ok(raw) = tokio::fs::read_to_string(&path).await {
            if let Ok(map) = serde_json::from_str::<HashMap<String, HorizonProfileConfig>>(&raw) {
                if let Ok(mut guard) = profiles_map().write() {
                    *guard = map;
                }
            }
        }
    }
    *loaded = true;
    Ok(())
}

async fn save_profiles() -> super::Result<()> {
    let path = horizon_root_dir().await?.join("profiles.json");
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let snapshot = profiles_map()
        .read()
        .map_err(|_| "Не вдалося прочитати конфігурацію Horizon.")?
        .clone();
    let json = serde_json::to_string_pretty(&snapshot)?;
    tokio::fs::write(&path, json).await?;
    Ok(())
}

pub fn is_horizon_profile(id: &str) -> bool {
    profiles_map()
        .read()
        .map(|m| m.contains_key(id))
        .unwrap_or(false)
}

pub fn get_profile_config(id: &str) -> Option<HorizonProfileConfig> {
    profiles_map().read().ok()?.get(id).cloned()
}

pub async fn set_profile_config(id: &str, release_tag: Option<String>) -> super::Result<()> {
    load_profiles_if_needed().await?;
    let tag = release_tag
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    {
        let mut guard = profiles_map()
            .write()
            .map_err(|_| "Не вдалося оновити конфігурацію Horizon.")?;
        guard.insert(id.to_owned(), HorizonProfileConfig { release_tag: tag });
    }
    save_profiles().await
}

pub async fn remove_profile_config(id: &str) -> super::Result<()> {
    load_profiles_if_needed().await?;
    let removed = {
        let mut guard = profiles_map()
            .write()
            .map_err(|_| "Не вдалося оновити конфігурацію Horizon.")?;
        guard.remove(id).is_some()
    };
    if removed {
        save_profiles().await?;
    }
    Ok(())
}

pub async fn duplicate_profile_config(src_id: &str, dst_id: &str) -> super::Result<()> {
    load_profiles_if_needed().await?;
    if let Some(cfg) = get_profile_config(src_id) {
        set_profile_config(dst_id, cfg.release_tag).await?;
    }
    Ok(())
}

pub async fn list_release_tags() -> super::Result<Vec<String>> {
    let client = http_client()?;
    let url = format!("{RELEASES_API_URL}?per_page=30");
    match client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            let releases: Vec<GitHubRelease> = resp.json().await?;
            let mut tags = vec!["latest".to_owned()];
            tags.extend(
                releases
                    .into_iter()
                    .filter(|r| !r.draft && select_platform_asset(&r.assets).is_some())
                    .map(|r| r.tag_name),
            );
            Ok(tags)
        }
        _ => Ok(vec!["latest".to_owned()]),
    }
}

pub async fn is_running(id: &str) -> bool {
    HORIZON_PROCESSES.lock().await.contains_key(id)
}

pub async fn any_running() -> bool {
    !HORIZON_PROCESSES.lock().await.is_empty()
}

pub async fn get_live_log(id: &str) -> Option<String> {
    let buf = HORIZON_LOGS.lock().await.get(id).cloned()?;
    Some(buf.lock().await.clone())
}

pub async fn get_memory_mib(id: &str) -> Option<u64> {
    let pid = HORIZON_PROCESSES.lock().await.get(id).map(|p| p.pid)?;
    let target = Pid::from_u32(pid);
    tokio::task::spawn_blocking(move || {
        let mut sys = System::new();
        sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[target]),
            true,
            ProcessRefreshKind::nothing().with_memory(),
        );
        sys.process(target)
            .map(|proc| proc.memory() / (1024 * 1024))
    })
    .await
    .ok()
    .flatten()
}

pub async fn stop_profile(id: &str) -> super::Result<bool> {
    let tx = {
        let mut procs = HORIZON_PROCESSES.lock().await;
        procs.get_mut(id).and_then(|p| p.kill_tx.take())
    };
    if let Some(tx) = tx {
        let _ = tx.send(());
        Ok(true)
    } else {
        Ok(false)
    }
}

fn validate_github_download_url(raw: &str) -> super::Result<()> {
    let parsed = url::Url::parse(raw)?;
    if parsed.scheme() != "https" {
        return Err("Дозволено лише HTTPS-завантаження Horizon.".into());
    }
    let host = parsed.host_str().unwrap_or_default();
    if !matches!(
        host,
        "github.com"
            | "api.github.com"
            | "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
    ) {
        return Err(format!("Недовірений домен завантаження Horizon: {host}").into());
    }
    Ok(())
}

fn client_binary_name() -> &'static str {
    if cfg!(windows) {
        "horizon-client.exe"
    } else {
        "horizon-client"
    }
}

fn prepare_binary_name() -> &'static str {
    if cfg!(windows) {
        "horizon-prepare.exe"
    } else {
        "horizon-prepare"
    }
}

fn find_binary_recursive(dir: &Path, name: &str, depth: usize) -> Option<PathBuf> {
    if depth > 4 {
        return None;
    }
    let direct = dir.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_binary_recursive(&path, name, depth + 1) {
                return Some(found);
            }
        }
    }
    None
}

fn select_platform_asset(assets: &[GitHubAsset]) -> Option<&GitHubAsset> {
    let os_tokens: &[&str] = if cfg!(target_os = "windows") {
        &["windows", "win64", "win32"]
    } else if cfg!(target_os = "macos") {
        &["macos", "darwin", "apple"]
    } else {
        &["linux"]
    };
    let arch_tokens: &[&str] = if cfg!(target_arch = "aarch64") {
        &["aarch64", "arm64"]
    } else {
        &["x86_64", "x64", "amd64"]
    };

    assets.iter().find(|asset| {
        let lower = asset.name.to_ascii_lowercase();
        let is_archive = lower.ends_with(".zip") || lower.ends_with(".tar.gz") || lower.ends_with(".tgz");
        // Релізи `launcher@*` містять лише horizon-launcher, а поряд із клієнтом
        // лежать архіви сервера, musl-збірки та вихідний код — вони не підходять.
        let is_client = ["launcher", "server", "musl", "source", "sdk"]
            .iter()
            .all(|t| !lower.contains(t));
        let matches_os = os_tokens.iter().any(|t| lower.contains(t));
        let matches_arch = arch_tokens.iter().any(|t| lower.contains(t));
        is_archive && is_client && matches_os && matches_arch
    })
}

fn safe_dir_component(raw: &str) -> String {
    raw.chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect()
}

async fn fetch_release(requested_tag: &str) -> super::Result<(GitHubRelease, GitHubAsset)> {
    let client = http_client()?;
    if requested_tag != "latest" {
        let release: GitHubRelease = client
            .get(format!("{RELEASES_API_URL}/tags/{requested_tag}"))
            .header("Accept", "application/vnd.github+json")
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let asset = select_platform_asset(&release.assets).cloned().ok_or_else(|| {
            format!(
                "У релізі Horizon {} немає клієнта для поточної ОС/архітектури.",
                release.tag_name
            )
        })?;
        return Ok((release, asset));
    }
    // `/releases/latest` вказує на реліз лаунчера Horizon без клієнта, тому
    // беремо найновіший реліз (зокрема nightly), який має архів клієнта.
    let releases: Vec<GitHubRelease> = client
        .get(format!("{RELEASES_API_URL}?per_page=30"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    releases
        .into_iter()
        .filter(|release| !release.draft)
        .find_map(|release| {
            let asset = select_platform_asset(&release.assets).cloned()?;
            Some((release, asset))
        })
        .ok_or_else(|| "Не знайдено релізу Horizon із клієнтом для поточної ОС/архітектури.".into())
}

/// Найсвіжіша вже встановлена збірка (для офлайн-запуску або недоступного GitHub).
fn newest_installed(releases_dir: &Path, tag_prefix: Option<&str>) -> Option<HorizonBinaries> {
    let mut candidates: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(releases_dir)
        .ok()?
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            !name.starts_with('.') && tag_prefix.is_none_or(|prefix| name.starts_with(prefix))
        })
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((modified, entry.path()))
        })
        .collect();
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates.into_iter().find_map(|(_, dir)| {
        let client = find_binary_recursive(&dir, client_binary_name(), 0)?;
        let prepare = find_binary_recursive(&dir, prepare_binary_name(), 0);
        Some(HorizonBinaries { client, prepare })
    })
}

/// Публічні ключі релізів Horizon (`crates/horizon-release-sign/release-keys.txt`
/// у їхньому репозиторії). Підпис у `SHA256SUMS.sig` охоплює рядок
/// `horizon release <tag>\n` і байти `SHA256SUMS`, тож список не можна видати за інший тег.
const HORIZON_RELEASE_KEYS: &[&str] = &[
    "MU4oiIQcCxkZvbwSjjXs7SySCuM6ywRQ3nGaJYZG0gw=",
    "m++JJAsVOqwwVfOArWR4yvwctB7mxJbeapvFs2ZcUfw=",
];

fn horizon_sums_signed(tag: &str, sums: &[u8], signatures: &str) -> bool {
    use base64::Engine;
    let engine = base64::engine::general_purpose::STANDARD;
    let mut message = format!("horizon release {tag}\n").into_bytes();
    message.extend_from_slice(sums);
    let keys: Vec<Vec<u8>> = HORIZON_RELEASE_KEYS
        .iter()
        .filter_map(|key| engine.decode(key).ok())
        .filter(|key| key.len() == 32)
        .collect();
    signatures
        .lines()
        .filter_map(|line| engine.decode(line.trim()).ok())
        .any(|signature| {
            keys.iter().any(|key| {
                ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
                    .verify(&message, &signature)
                    .is_ok()
            })
        })
}

fn expected_sha256_for(sums_text: &str, asset_name: &str) -> Option<String> {
    sums_text.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?.trim_start_matches('*');
        (file == asset_name
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| hash.to_ascii_lowercase())
    })
}

fn safe_relative_extract_path(raw: &Path) -> Option<PathBuf> {
    let mut clean = PathBuf::new();
    for comp in raw.components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if clean.as_os_str().is_empty() {
        None
    } else {
        Some(clean)
    }
}

fn extract_archive_bytes(bytes: &[u8], filename: &str, dest_dir: &Path) -> super::Result<()> {
    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        let reader = std::io::Cursor::new(bytes);
        let mut archive = zip::ZipArchive::new(reader)?;
        for i in 0..archive.len() {
            let mut file = archive.by_index(i)?;
            let Some(rel) = file
                .enclosed_name()
                .and_then(|p| safe_relative_extract_path(&p))
            else {
                continue;
            };
            let out_path = dest_dir.join(rel);
            if file.is_dir() {
                std::fs::create_dir_all(&out_path)?;
                continue;
            }
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut out = std::fs::File::create(&out_path)?;
            std::io::copy(&mut file, &mut out)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Some(mode) = file.unix_mode() {
                    let _ = std::fs::set_permissions(&out_path, std::fs::Permissions::from_mode(mode));
                }
            }
        }
        Ok(())
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        let gz = flate2::read::GzDecoder::new(std::io::Cursor::new(bytes));
        let mut archive = tar::Archive::new(gz);
        for entry in archive.entries()? {
            let mut entry = entry?;
            let path = entry.path()?.into_owned();
            let Some(rel) = safe_relative_extract_path(&path) else {
                continue;
            };
            let out_path = dest_dir.join(rel);
            if entry.header().entry_type().is_dir() {
                std::fs::create_dir_all(&out_path)?;
                continue;
            }
            if !entry.header().entry_type().is_file() {
                continue;
            }
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut out = std::fs::File::create(&out_path)?;
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf)?;
            std::io::Write::write_all(&mut out, &buf)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Ok(mode) = entry.header().mode() {
                    let _ = std::fs::set_permissions(&out_path, std::fs::Permissions::from_mode(mode));
                }
            }
        }
        Ok(())
    } else {
        Err(format!("Непідтримуваний формат архіву Horizon: {filename}").into())
    }
}

#[cfg(unix)]
fn ensure_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_mode(perms.mode() | 0o755);
        let _ = std::fs::set_permissions(path, perms);
    }
}

#[cfg(not(unix))]
fn ensure_executable(_path: &Path) {}

async fn download_bytes_capped(
    url: &str,
    max_bytes: usize,
    accept: Option<&str>,
) -> super::Result<Vec<u8>> {
    validate_github_download_url(url)?;
    let client = http_client()?;
    let mut last_err: Option<super::Result<Vec<u8>>> = None;
    for attempt in 0..3 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(attempt as u64)).await;
        }
        let mut req = client.get(url);
        if let Some(acc) = accept {
            req = req.header("Accept", acc);
        }
        let resp = match req.send().await {
            Ok(r) => r,
            Err(err) => {
                last_err = Some(Err(err.into()));
                continue;
            }
        };
        if resp.status().is_server_error() || resp.status().as_u16() == 429 {
            last_err = Some(Err(format!(
                "HTTP status server error ({}) for url ({url})",
                resp.status()
            )
            .into()));
            continue;
        }
        let mut resp = resp.error_for_status()?;
        if resp.content_length().is_some_and(|len| len > max_bytes as u64) {
            return Err("Архів Horizon перевищує допустимий розмір.".into());
        }
        let mut buf = Vec::new();
        let mut chunk_err = None;
        loop {
            match resp.chunk().await {
                Ok(Some(chunk)) => {
                    if buf.len().saturating_add(chunk.len()) > max_bytes {
                        return Err("Архів Horizon перевищує допустимий розмір.".into());
                    }
                    buf.extend_from_slice(&chunk);
                }
                Ok(None) => break,
                Err(err) => {
                    chunk_err = Some(err);
                    break;
                }
            }
        }
        if let Some(err) = chunk_err {
            last_err = Some(Err(err.into()));
            continue;
        }
        return Ok(buf);
    }
    last_err.unwrap_or_else(|| Err("Не вдалося завантажити архів Horizon.".into()))
}

async fn append_log_line(
    id: &str,
    log_buffer: &Arc<Mutex<String>>,
    log_file: &Arc<Mutex<Option<tokio::fs::File>>>,
    line: &str,
    out_tx: &mpsc::Sender<Value>,
    last_emit: &Arc<Mutex<Instant>>,
) {
    {
        let mut guard = log_buffer.lock().await;
        if guard.len() > MAX_LOG_BYTES {
            let trim_at = guard.len() / 2;
            let split = guard
                .char_indices()
                .find(|(idx, _)| *idx >= trim_at)
                .map(|(idx, _)| idx)
                .unwrap_or(trim_at);
            guard.drain(..split);
        }
        guard.push_str(line);
        if !line.ends_with('\n') {
            guard.push('\n');
        }
    }
    {
        let mut f_guard = log_file.lock().await;
        if let Some(file) = f_guard.as_mut() {
            let _ = file.write_all(line.as_bytes()).await;
            if !line.ends_with('\n') {
                let _ = file.write_all(b"\n").await;
            }
        }
    }
    let should_emit = {
        let mut last = last_emit.lock().await;
        if last.elapsed() >= Duration::from_millis(120) {
            *last = Instant::now();
            true
        } else {
            false
        }
    };
    if should_emit {
        let _ = out_tx.try_send(json!({ "event": "log", "instance_id": id }));
    }
}

pub async fn ensure_runtime(
    release_tag: Option<&str>,
    custom_path: Option<&str>,
    id: &str,
    log_buffer: &Arc<Mutex<String>>,
    log_file: &Arc<Mutex<Option<tokio::fs::File>>>,
    out_tx: &mpsc::Sender<Value>,
    last_emit: &Arc<Mutex<Instant>>,
) -> super::Result<HorizonBinaries> {
    if let Some(custom) = custom_path.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(custom);
        if p.is_file() {
            let dir = p.parent().unwrap_or_else(|| Path::new("."));
            let prepare = find_binary_recursive(dir, prepare_binary_name(), 0);
            return Ok(HorizonBinaries { client: p, prepare });
        }
        if p.is_dir() {
            if let Some(client) = find_binary_recursive(&p, client_binary_name(), 0) {
                let prepare = find_binary_recursive(&p, prepare_binary_name(), 0);
                return Ok(HorizonBinaries { client, prepare });
            }
        }
        return Err(format!("У вказаному шляху не знайдено {}: {custom}", client_binary_name()).into());
    }

    if let Ok(env_dir) = std::env::var("HORIZON_BIN_DIR") {
        let p = PathBuf::from(env_dir.trim());
        if let Some(client) = find_binary_recursive(&p, client_binary_name(), 0) {
            let prepare = find_binary_recursive(&p, prepare_binary_name(), 0);
            return Ok(HorizonBinaries { client, prepare });
        }
    }

    let requested_tag = release_tag
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "latest")
        .unwrap_or("latest");
    let releases_dir = horizon_root_dir().await?.join("releases");
    let tag_prefix = (requested_tag != "latest").then(|| safe_dir_component(requested_tag));

    let (release, asset) = match fetch_release(requested_tag).await {
        Ok(found) => found,
        Err(err) => {
            if let Some(bins) = newest_installed(&releases_dir, tag_prefix.as_deref()) {
                append_log_line(
                    id,
                    log_buffer,
                    log_file,
                    "[Gradient/Horizon] GitHub недоступний, запускаємо встановлену збірку Horizon.",
                    out_tx,
                    last_emit,
                )
                .await;
                return Ok(bins);
            }
            return Err(err);
        }
    };
    let safe_dir_name = format!("{}-{}", safe_dir_component(&release.tag_name), asset.id);
    let install_dir = releases_dir.join(&safe_dir_name);

    if let Some(client) = find_binary_recursive(&install_dir, client_binary_name(), 0) {
        let prepare = find_binary_recursive(&install_dir, prepare_binary_name(), 0);
        return Ok(HorizonBinaries { client, prepare });
    }

    append_log_line(
        id,
        log_buffer,
        log_file,
        &format!(
            "[Gradient/Horizon] Завантаження Horizon {} ({})...",
            release.tag_name, asset.name
        ),
        out_tx,
        last_emit,
    )
    .await;

    let archive_bytes = match download_bytes_capped(&asset.browser_download_url, MAX_ARCHIVE_BYTES, None).await {
        Ok(bytes) => bytes,
        Err(err) if !asset.url.is_empty() => {
            download_bytes_capped(&asset.url, MAX_ARCHIVE_BYTES, Some("application/octet-stream"))
                .await
                .map_err(|_| err)?
        }
        Err(err) => return Err(err),
    };

    // Fail-closed: Horizon — сторонній виконуваний файл, тому без опублікованої
    // контрольної суми SHA-256 архів не розпаковується й не запускається.
    let sums_asset = release
        .assets
        .iter()
        .find(|a| {
            let l = a.name.to_ascii_lowercase();
            l == "sha256sums" || l == "sha256sums.txt"
        })
        .ok_or("Реліз Horizon не містить SHA256SUMS. Встановлення скасовано з міркувань безпеки.")?;
    let sums_bytes = download_bytes_capped(&sums_asset.browser_download_url, 1024 * 1024, None)
        .await
        .map_err(|err| format!("Не вдалося завантажити SHA256SUMS для Horizon: {err}"))?;
    let signature_asset = release
        .assets
        .iter()
        .find(|a| a.name == "SHA256SUMS.sig")
        .ok_or("Реліз Horizon не містить підпису SHA256SUMS.sig. Встановлення скасовано з міркувань безпеки.")?;
    let signature_bytes = download_bytes_capped(&signature_asset.browser_download_url, 64 * 1024, None)
        .await
        .map_err(|err| format!("Не вдалося завантажити SHA256SUMS.sig для Horizon: {err}"))?;
    let signatures = String::from_utf8(signature_bytes)
        .map_err(|_| "Некоректний файл SHA256SUMS.sig у релізі Horizon.")?;
    if !horizon_sums_signed(&release.tag_name, &sums_bytes, &signatures) {
        return Err("Підпис SHA256SUMS релізу Horizon недійсний. Встановлення скасовано: завантаження могло бути підмінене.".into());
    }
    let sums_text = String::from_utf8(sums_bytes)
        .map_err(|_| "Некоректний файл SHA256SUMS у релізі Horizon.")?;
    let expected_hex = expected_sha256_for(&sums_text, &asset.name)
        .ok_or("SHA256SUMS не містить контрольної суми для архіву Horizon.")?;
    let actual_hex = format!("{:x}", Sha256::digest(&archive_bytes));
    if actual_hex != expected_hex {
        return Err("Помилка перевірки SHA-256 архіву Horizon.".into());
    }

    let tmp_dir = horizon_root_dir()
        .await?
        .join("releases")
        .join(format!(".tmp-{}-{}", safe_dir_name, uuid::Uuid::new_v4()));
    tokio::fs::create_dir_all(&tmp_dir).await?;
    let asset_name = asset.name.clone();
    let tmp_dir_c = tmp_dir.clone();
    let extract_res =
        tokio::task::spawn_blocking(move || extract_archive_bytes(&archive_bytes, &asset_name, &tmp_dir_c))
            .await?;
    if let Err(err) = extract_res {
        let _ = tokio::fs::remove_dir_all(&tmp_dir).await;
        return Err(err);
    }

    if tokio::fs::try_exists(&install_dir).await.unwrap_or(false) {
        let _ = tokio::fs::remove_dir_all(&install_dir).await;
    }
    if let Some(parent) = install_dir.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::rename(&tmp_dir, &install_dir).await?;

    let client_bin = find_binary_recursive(&install_dir, client_binary_name(), 0)
        .ok_or("У завантаженому архіві Horizon відсутній horizon-client.")?;
    let prepare_bin = find_binary_recursive(&install_dir, prepare_binary_name(), 0);
    ensure_executable(&client_bin);
    if let Some(ref prep) = prepare_bin {
        ensure_executable(prep);
    }
    Ok(HorizonBinaries {
        client: client_bin,
        prepare: prepare_bin,
    })
}

/// Що підтримує встановлений `horizon-prepare` (`--launch-api`, Launch API Horizon).
#[derive(Debug, Deserialize)]
struct PrepareLaunchApi {
    horizon: String,
    minecraft: String,
    #[serde(default)]
    java_major: Option<u32>,
    #[serde(default)]
    output_version: Option<u64>,
    #[serde(default)]
    options: Vec<PrepareOption>,
}

#[derive(Debug, Deserialize)]
struct PrepareOption {
    name: String,
}

impl PrepareLaunchApi {
    fn supports(&self, option: &str) -> bool {
        self.options.iter().any(|o| o.name == option)
    }

    fn marker(&self) -> String {
        format!("{}\n{}\n", self.horizon, self.output_version.unwrap_or(0))
    }
}

const OUTDATED_PREPARE: &str = "Встановлена збірка Horizon застаріла: horizon-prepare не підтримує потрібні параметри. Gradient завантажить новішу збірку під час наступного запуску з інтернетом.";

async fn query_prepare_api(prepare_bin: &Path) -> super::Result<PrepareLaunchApi> {
    let output = tokio::time::timeout(
        Duration::from_secs(30),
        Command::new(prepare_bin)
            .arg("--launch-api")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output(),
    )
    .await
    .map_err(|_| "horizon-prepare --launch-api не відповів за 30 с.")??;
    if !output.status.success() {
        return Err(OUTDATED_PREPARE.into());
    }
    serde_json::from_slice(&output.stdout).map_err(|_| OUTDATED_PREPARE.into())
}

/// Рядок `--progress json` має вигляд `{"message": ...}`: показуємо текст, а не JSON.
fn progress_line_text(line: &str) -> String {
    serde_json::from_str::<Value>(line)
        .ok()
        .and_then(|value| value.get("message").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_else(|| line.to_owned())
}

async fn java_home_for(major: u32) -> Option<PathBuf> {
    let versions = theseus::jre::get_java_versions().await.ok()?;
    let java = versions.get(&major)?;
    // `path` вказує на виконуваний файл java у `<home>/bin/`.
    PathBuf::from(&java.path).parent()?.parent().map(Path::to_path_buf)
}

async fn ensure_prepared_resources(
    prepare_bin: Option<&Path>,
    game_version: &str,
    id: &str,
    log_buffer: &Arc<Mutex<String>>,
    log_file: &Arc<Mutex<Option<tokio::fs::File>>>,
    out_tx: &mpsc::Sender<Value>,
    last_emit: &Arc<Mutex<Instant>>,
) -> super::Result<PathBuf> {
    let Some(prepare_bin) = prepare_bin else {
        return Err("У комплекті Horizon не знайдено утиліту horizon-prepare.".into());
    };
    let api = query_prepare_api(prepare_bin).await?;
    if api.minecraft != game_version {
        return Err(format!(
            "Horizon {} працює лише з Minecraft {}, а профіль використовує {game_version}. Змініть версію Minecraft у параметрах профілю на {}.",
            api.horizon, api.minecraft, api.minecraft
        )
        .into());
    }
    if !["--version-json", "--client-jar", "--libraries-dir", "--assets-dir", "--output"]
        .iter()
        .all(|option| api.supports(option))
    {
        return Err(OUTDATED_PREPARE.into());
    }

    let resources_dir = horizon_root_dir().await?.join("resources").join(game_version);
    let marker = resources_dir.join(".prepared");
    // Ресурси перевикористовуються, лише якщо їх підготувала та сама збірка Horizon.
    if tokio::fs::read_to_string(&marker).await.is_ok_and(|text| text == api.marker()) {
        return Ok(resources_dir);
    }

    let state = State::get().await?;
    let version_dir = state.directories.version_dir(game_version);
    let version_json = version_dir.join(format!("{game_version}.json"));
    let client_jar = version_dir.join(format!("{game_version}.jar"));
    let libraries_dir = state.directories.libraries_dir();
    let assets_dir = state.directories.assets_dir();

    if !tokio::fs::try_exists(&version_json).await.unwrap_or(false)
        || !tokio::fs::try_exists(&client_jar).await.unwrap_or(false)
    {
        return Err(format!(
            "Не знайдено файли Minecraft {game_version} ({}). Спочатку створіть або завантажте версію {game_version}.",
            client_jar.display()
        )
        .into());
    }

    tokio::fs::create_dir_all(&resources_dir).await?;
    let _ = tokio::fs::remove_file(&marker).await;
    append_log_line(
        id,
        log_buffer,
        log_file,
        &format!(
            "[Gradient/Horizon] Підготовка ресурсів Minecraft {game_version} через horizon-prepare ({})...",
            api.horizon
        ),
        out_tx,
        last_emit,
    )
    .await;

    let mut command = Command::new(prepare_bin);
    command
        .arg("--version-json")
        .arg(&version_json)
        .arg("--client-jar")
        .arg(&client_jar)
        .arg("--libraries-dir")
        .arg(&libraries_dir)
        .arg("--assets-dir")
        .arg(&assets_dir)
        .arg("--output")
        .arg(&resources_dir);
    if api.supports("--progress") {
        command.arg("--progress").arg("json");
    }
    if api.supports("--java-home")
        && let Some(major) = api.java_major
        && let Some(home) = java_home_for(major).await
    {
        command.arg("--java-home").arg(home);
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    // stdout і stderr читаються одночасно: інакше заповнений буфер stderr
    // заблокує horizon-prepare, поки ми чекаємо кінця stdout.
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let read_stdout = async {
        if let Some(stdout) = stdout {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                append_log_line(id, log_buffer, log_file, &progress_line_text(&line), out_tx, last_emit).await;
            }
        }
    };
    let read_stderr = async {
        if let Some(stderr) = stderr {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                append_log_line(id, log_buffer, log_file, &line, out_tx, last_emit).await;
            }
        }
    };
    tokio::join!(read_stdout, read_stderr);

    let status = child.wait().await?;
    if !status.success() {
        return Err(format!("horizon-prepare завершився з помилкою ({status}). Подробиці в лозі профілю.").into());
    }
    tokio::fs::write(&marker, api.marker()).await?;
    Ok(resources_dir)
}

pub async fn launch_profile(
    id: &str,
    profile: &data::InstanceMetadata,
    out_tx: mpsc::Sender<Value>,
) -> super::Result<()> {
    load_profiles_if_needed().await?;
    if is_running(id).await {
        return Err("Horizon уже запущено для цього профілю.".into());
    }

    let instance_dir = theseus::instance::get_full_path(id).await?;
    let logs_dir = instance_dir.join("logs");
    tokio::fs::create_dir_all(&logs_dir).await?;
    let latest_log_path = logs_dir.join("latest.log");
    let latest_file = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&latest_log_path)
        .await
        .ok();

    let log_buffer = Arc::new(Mutex::new(String::new()));
    HORIZON_LOGS
        .lock()
        .await
        .insert(id.to_owned(), log_buffer.clone());
    let log_file = Arc::new(Mutex::new(latest_file));
    let last_emit = Arc::new(Mutex::new(Instant::now()));

    let cfg = get_profile_config(id).unwrap_or_default();
    let release_tag = cfg
        .release_tag
        .as_deref()
        .or(profile.applied_content_set.loader_version.as_deref());
    let custom_bin = profile.launch_overrides.java_path.as_deref();

    let bins = ensure_runtime(
        release_tag,
        custom_bin,
        id,
        &log_buffer,
        &log_file,
        &out_tx,
        &last_emit,
    )
    .await?;

    let game_version = profile.applied_content_set.game_version.clone();
    let resources_dir = ensure_prepared_resources(
        bins.prepare.as_deref(),
        &game_version,
        id,
        &log_buffer,
        &log_file,
        &out_tx,
        &last_emit,
    )
    .await?;

    let global_settings = theseus::settings::get().await?;
    let fullscreen = profile
        .launch_overrides
        .force_fullscreen
        .unwrap_or(global_settings.force_fullscreen);

    let mut cmd = Command::new(&bins.client);
    cmd.arg("--resources")
        .arg(&resources_dir)
        .arg("--game-dir")
        .arg(&instance_dir)
        .arg("--home")
        .arg(&instance_dir);
    if fullscreen {
        cmd.arg("--fullscreen");
    }
    if let Some(extra) = profile.launch_overrides.extra_launch_args.as_ref() {
        for arg in extra {
            cmd.arg(arg);
        }
    }

    let selected_user_id = minecraft_auth::get_default_user().await?;
    let active_account = if let Some(sel) = selected_user_id {
        minecraft_auth::users()
            .await?
            .into_iter()
            .find(|u| u.offline_profile.id == sel)
    } else {
        None
    };

    let session_json = active_account.as_ref().and_then(|acc| {
        if crate::skin::is_offline(&acc.access_token, &acc.refresh_token) {
            None
        } else {
            let payload = SessionStdinPayload {
                name: &acc.offline_profile.name,
                uuid: acc.offline_profile.id.hyphenated().to_string(),
                access_token: &acc.access_token,
                user_type: "msa",
                xuid: "",
            };
            serde_json::to_vec(&payload).ok()
        }
    });

    if session_json.is_some() {
        cmd.arg("--session-stdin");
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    append_log_line(
        id,
        &log_buffer,
        &log_file,
        &format!("[Gradient/Horizon] Запуск {}...", bins.client.display()),
        &out_tx,
        &last_emit,
    )
    .await;

    let mut child = cmd.spawn()?;
    if let (Some(bytes), Some(mut stdin)) = (session_json, child.stdin.take()) {
        let _ = stdin.write_all(&bytes).await;
        let _ = stdin.write_all(b"\n").await;
        let _ = stdin.shutdown().await;
        drop(stdin);
    }

    let pid = child.id().unwrap_or(0);
    let (kill_tx, kill_rx) = oneshot::channel();
    HORIZON_PROCESSES.lock().await.insert(
        id.to_owned(),
        HorizonProcess {
            pid,
            kill_tx: Some(kill_tx),
        },
    );

    let _ = out_tx
        .send(json!({ "event": "process", "instance_id": id, "kind": "launched" }))
        .await;
    let _ = out_tx
        .send(json!({ "event": "instance", "instance_id": id }))
        .await;

    if let Some(stdout) = child.stdout.take() {
        let id_c = id.to_owned();
        let buf_c = log_buffer.clone();
        let file_c = log_file.clone();
        let tx_c = out_tx.clone();
        let emit_c = last_emit.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                append_log_line(&id_c, &buf_c, &file_c, &line, &tx_c, &emit_c).await;
            }
        });
    }

    if let Some(stderr) = child.stderr.take() {
        let id_c = id.to_owned();
        let buf_c = log_buffer.clone();
        let file_c = log_file.clone();
        let tx_c = out_tx.clone();
        let emit_c = last_emit.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                append_log_line(&id_c, &buf_c, &file_c, &line, &tx_c, &emit_c).await;
            }
        });
    }

    let id_wait = id.to_owned();
    let tx_wait = out_tx.clone();
    tokio::spawn(async move {
        tokio::select! {
            _ = child.wait() => {}
            _ = kill_rx => {
                let _ = child.kill().await;
                let _ = child.wait().await;
            }
        }
        HORIZON_PROCESSES.lock().await.remove(&id_wait);
        let _ = tx_wait
            .send(json!({ "event": "process", "instance_id": id_wait, "kind": "finished" }))
            .await;
        let _ = tx_wait
            .send(json!({ "event": "instance", "instance_id": id_wait }))
            .await;
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_asset_skips_launcher_server_and_musl_archives() {
        let asset = |id: u64, name: &str| GitHubAsset {
            id,
            name: name.to_owned(),
            url: String::new(),
            browser_download_url: String::new(),
        };
        let os = if cfg!(target_os = "windows") { "windows" } else if cfg!(target_os = "macos") { "macos" } else { "linux" };
        let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x86_64" };
        let assets = vec![
            asset(1, &format!("horizon-launcher-{os}-{arch}.zip")),
            asset(2, &format!("horizon-{os}-musl-{arch}.tar.gz")),
            asset(3, &format!("horizon-server-{os}-{arch}.tar.gz")),
            asset(4, "horizon-source.tar.gz"),
            asset(5, &format!("horizon-{os}-{arch}.zip")),
        ];
        assert_eq!(select_platform_asset(&assets).map(|a| a.id), Some(5));
        assert!(select_platform_asset(&assets[..4]).is_none());
    }

    #[test]
    fn launch_api_parses_options_and_progress_lines() {
        let api: PrepareLaunchApi = serde_json::from_str(
            r#"{"launch_api":"0.1.1","horizon":"nightly-2026-12-13","minecraft":"26.3","java_major":25,"output_version":5,"options":[{"name":"--version-json","value":"PATH"},{"name":"--prepare","value":null}]}"#,
        )
        .unwrap();
        assert_eq!(api.minecraft, "26.3");
        assert!(api.supports("--version-json"));
        assert!(!api.supports("--java-home"));
        assert_eq!(api.marker(), "nightly-2026-12-13
5
");
        assert_eq!(progress_line_text(r#"{"message":"Reading client jar"}"#), "Reading client jar");
        assert_eq!(progress_line_text("plain line"), "plain line");
    }

    #[test]
    fn horizon_signature_requires_matching_tag_and_key() {
        // Справжні SHA256SUMS і SHA256SUMS.sig релізу nightly від 2026-12-14.
        let sums = "d7b952a591caa323d8f02cd7b25d876fc475abf8c60ee658e7c3b4b14d3a3774  horizon-linux-x86_64.tar.gz\n9d02f11c2b515c435fe0e4b9a08ad449d747d49fa6e52550408fcf1fabd77ab2  horizon-windows-x64.zip\n90a3efa74a6abb13e797368ec3a0c580e62627d0e22b941195fad69001ada431  horizon-windows-arm64.zip\n2a2f77d680a30b8e4cfa6afd829017b483faed323378bc9e6b61c1cd7881c8e7  horizon-linux-musl-x86_64.tar.gz\nfbbfb01bf4802667c50e56e7c7dfe97160a0a93d90a4de5275df6d4bc49f3e2a  horizon-macos-arm64.zip\n4b2bba763d8fbe161df043a5b5e573b16bdeda33dd825103deafa22d3a9107d6  horizon-macos-x64.zip\n529a7f3dc88b7ad72b7e5011a052639781a52e8d709ec4f164b8f3f6f141937b  horizon-server-linux-x86_64.tar.gz\n5c5995db2eb91ec17391b489f28585180039323169a3aed809d8d3329a3755ab  horizon-source.tar.gz\n01913d2ff792c6576a09511dd779378412b83c840c60a005871d1385dd3866e6  sdk.json\n";
        let sig = "0k9ew+p0/Iht+k/DvHdl8DKzd04a45AWJPJayRQjIoXkVxPgtPP0uIO9vpO4a143zgHD0Ow3yRtw3tehnsQXBQ==\n";
        assert!(horizon_sums_signed("nightly", sums.as_bytes(), sig));
        assert!(!horizon_sums_signed("launcher@0.2.110", sums.as_bytes(), sig));
        assert!(!horizon_sums_signed("nightly", b"tampered", sig));
        assert!(!horizon_sums_signed("nightly", sums.as_bytes(), "not base64"));
    }

    #[test]
    fn sha256sums_lookup_requires_exact_name_and_valid_hash() {
        let hash = "a".repeat(64);
        let sums = format!("{hash}  horizon-linux.tar.gz\n{}  other.zip\nbad  horizon.zip\n", "b".repeat(64));
        assert_eq!(expected_sha256_for(&sums, "horizon-linux.tar.gz"), Some(hash));
        assert_eq!(expected_sha256_for(&sums, "horizon"), None);
        assert_eq!(expected_sha256_for(&sums, "horizon.zip"), None);
    }

    #[test]
    fn safe_extract_rejects_traversal_and_absolute_paths() {
        assert!(safe_relative_extract_path(Path::new("../evil")).is_none());
        assert!(safe_relative_extract_path(Path::new("a/../../b")).is_none());
        assert!(safe_relative_extract_path(Path::new("/etc/passwd")).is_none());
        assert_eq!(
            safe_relative_extract_path(Path::new("bin/horizon-client")),
            Some(PathBuf::from("bin/horizon-client"))
        );
    }

    #[test]
    fn session_stdin_serializes_expected_fields() {
        let payload = SessionStdinPayload {
            name: "Steve",
            uuid: "00000000-0000-0000-0000-000000000001".to_owned(),
            access_token: "tok",
            user_type: "msa",
            xuid: "",
        };
        let v: Value = serde_json::to_value(payload).unwrap();
        assert_eq!(v["name"], "Steve");
        assert_eq!(v["user_type"], "msa");
        assert_eq!(v["access_token"], "tok");
    }

    #[test]
    fn select_platform_asset_ignores_server_only_and_wrong_ext() {
        let assets = vec![
            GitHubAsset {
                id: 1,
                name: "horizon-server-only-linux-x86_64.tar.gz".to_owned(),
                url: String::new(),
                browser_download_url: "https://github.com/a".to_owned(),
            },
            GitHubAsset {
                id: 2,
                name: "horizon-linux-x86_64.tar.gz.sig".to_owned(),
                url: String::new(),
                browser_download_url: "https://github.com/b".to_owned(),
            },
        ];
        assert!(select_platform_asset(&assets).is_none());
    }
}
