#![recursion_limit = "1024"]

use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fs::OpenOptions;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use theseus::{
    AppEvent, EventState, State, install, instance, logs, minecraft_auth,
    process, worlds,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};

mod diagnostics;
mod discover;
mod horizon;
mod ipc;
mod skin;
mod preferences;
mod updates;

type Result<T> =
    std::result::Result<T, Box<dyn Error + Send + Sync + 'static>>;

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Request {
    Library,
    QuickPlay,
    NetworkStatus,
    CheckUpdate,
    WhatsNew,
    PrepareLauncherUpdate,
    CancelLauncherUpdate,
    CreateProfileShortcut {
        id: String,
    },
    ResolveProfileShortcut {
        url: String,
    },
    UploadSkin {
        path: PathBuf,
        variant: SkinVariant,
    },
    CurrentSkinPreview,
    PreviewSkin { path: PathBuf, variant: SkinVariant },
    ResetSkin,
    SkinLibrary,
    EquipSkin {
        texture_key: String,
        #[serde(default)]
        cape_id: Option<uuid::Uuid>,
    },
    RemoveSkin {
        texture_key: String,
    },
    EquipCape {
        #[serde(default)]
        cape_id: Option<uuid::Uuid>,
    },
    PingServer {
        address: String,
    },
    AnalyzeCrash {
        id: String,
        #[serde(default)]
        kind: Option<logs::LogType>,
        #[serde(default)]
        filename: Option<String>,
    },
    UploadLog {
        id: String,
        #[serde(default)]
        kind: Option<logs::LogType>,
        #[serde(default)]
        filename: Option<String>,
    },
    ProcessMemory {
        id: String,
    },
    JobDiagnostics {
        id: uuid::Uuid,
    },
    InstalledModVersions {
        id: String,
        path: String,
    },
    SwitchModVersion {
        id: String,
        path: String,
        version: String,
    },
    ProfileFolder {
        id: String,
    },
    ProfileSize {
        id: String,
    },
    Groups {
        #[serde(default)]
        id: Option<String>,
    },
    CreateGroup {
        name: String,
    },
    SetGroups {
        id: String,
        groups: Vec<String>,
    },
    ExportCandidates {
        id: String,
    },
    ExportProfile {
        id: String,
        path: PathBuf,
        included: Vec<String>,
    },
    ImportSources {
        launcher: theseus::pack::import::ImportLauncherType,
        base: PathBuf,
    },
    ImportProfile {
        launcher: theseus::pack::import::ImportLauncherType,
        base: PathBuf,
        folder: String,
    },
    UpdateContent {
        id: String,
        path: String,
    },
    UpdateAllContent {
        id: String,
        /// Чи дозволив користувач змінювати стандартний контент модпака.
        #[serde(default)]
        include_pack: bool,
    },
    ModpackVersions {
        id: String,
    },
    UpdateModpack {
        id: String,
        version: String,
    },
    Files {
        id: String,
        path: String,
    },
    PreviewFile {
        id: String,
        path: String,
    },
    CopyFile {
        id: String,
        path: String,
        destination: PathBuf,
    },
    SaveProfileText {
        id: String,
        path: String,
        before: String,
        text: String,
    },
    Discover {
        #[serde(flatten)]
        request: discover::Request,
    },
    LaunchSettings,
    JavaRuntimes,
    DetectJava {
        major: String,
    },
    SetJavaRuntime {
        major: String,
        path: PathBuf,
    },
    DownloadJavaRuntime {
        major: String,
    },
    ProfileLaunchSettings {
        id: String,
    },
    SaveProfileLaunchSettings {
        id: String,
        memory: String,
        java: String,
        #[serde(default)]
        arguments: Option<String>,
        #[serde(default)]
        width: Option<String>,
        #[serde(default)]
        height: Option<String>,
        #[serde(default)]
        fullscreen: Option<String>,
        #[serde(default)]
        game_version: Option<String>,
        #[serde(default)]
        loader: Option<String>,
        #[serde(default)]
        loader_version: Option<String>,
    },
    SaveLaunchSettings {
        values: LaunchSettings,
    },
    Preferences { request: preferences::Request },
    SetDiscordPresence {
        enabled: bool,
    },
    GameVersions {
        #[serde(default)]
        include_snapshots: bool,
    },
    LoaderVersions {
        loader: String,
        game_version: String,
    },
    CreateProfile {
        name: String,
        version: String,
        loader: String,
        #[serde(default)]
        loader_version: Option<String>,
    },
    RenameProfile {
        id: String,
        name: String,
    },
    ProfileIcon {
        id: String,
        path: PathBuf,
    },
    DuplicateProfile {
        id: String,
    },
    RemoveProfile {
        id: String,
    },
    Accounts,
    UseAccount {
        id: uuid::Uuid,
    },
    RemoveAccount {
        id: uuid::Uuid,
    },
    Cover {
        id: String,
    },
    Screenshots {
        id: String,
    },
    ExportScreenshots {
        id: String,
        path: PathBuf,
    },
    Play {
        id: String,
    },
    Stop {
        id: String,
    },
    Log {
        id: String,
    },
    LogHistory {
        id: String,
    },
    ReadLog {
        id: String,
        kind: logs::LogType,
        filename: String,
    },
    ClearLogs {
        id: String,
    },
    Content {
        id: String,
        #[serde(default)]
        include_pack: bool,
    },
    AddMod {
        id: String,
        path: PathBuf,
    },
    AddContent {
        id: String,
        path: PathBuf,
        kind: theseus::data::ProjectType,
    },
    SetContentEnabled {
        id: String,
        path: String,
        action: ContentAction,
    },
    RemoveContent {
        id: String,
        path: String,
    },
    Worlds {
        id: String,
    },
    Servers {
        id: String,
    },
    SaveServer {
        id: String,
        server: Option<String>,
        name: String,
        address: String,
    },
    RemoveServer {
        id: String,
        server: String,
    },
    JoinServer {
        id: String,
        server: String,
    },
    JoinServerAddress {
        id: String,
        address: String,
    },
    OpenWorld {
        id: String,
        world: String,
    },
    BackupWorld {
        id: String,
        world: String,
    },
    Queue,
    Import {
        path: PathBuf,
    },
    Job {
        id: uuid::Uuid,
        action: JobAction,
    },
    OfflineLogin {
        name: String,
    },
    BeginLogin,
    FinishLogin {
        code: String,
    },
    CancelLogin,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum SkinVariant {
    Classic,
    Slim,
}

#[derive(serde::Serialize, Deserialize)]
struct LaunchSettings {
    memory_mib: u32,
    fullscreen: bool,
    width: u16,
    height: u16,
    arguments: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    discord_rpc: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    system_memory_mib: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recommended_memory_mib: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum JobAction {
    Pause,
    Resume,
    Cancel,
    Retry,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum ContentAction {
    Enable,
    Disable,
}

type PendingLogin = Option<(Instant, theseus::data::MinecraftLoginFlow)>;

static NETWORK_CACHE: tokio::sync::RwLock<Option<(Instant, bool)>> =
    tokio::sync::RwLock::const_new(None);
const NETWORK_CACHE_TTL: Duration = Duration::from_secs(15);

/// Запити, що запускають гру або нові встановлення, тримають read-lock, а
/// `PrepareLauncherUpdate` бере write-lock: перевірка «нічого не запущено» і
/// перехід у режим оновлення стають атомарними.
static UPDATE_GATE: tokio::sync::RwLock<()> = tokio::sync::RwLock::const_new(());

fn starts_new_work(request: &Request) -> bool {
    matches!(
        request,
        Request::Play { .. }
            | Request::JoinServer { .. }
            | Request::JoinServerAddress { .. }
            | Request::OpenWorld { .. }
            | Request::CreateProfile { .. }
            | Request::DuplicateProfile { .. }
            | Request::Import { .. }
            | Request::ImportProfile { .. }
            | Request::UpdateModpack { .. }
            | Request::UpdateContent { .. }
            | Request::UpdateAllContent { .. }
            | Request::SwitchModVersion { .. }
            | Request::DownloadJavaRuntime { .. }
            | Request::Discover { .. }
            | Request::Job { .. }
    )
}

static INSTANCE_LOCKS: std::sync::LazyLock<
    tokio::sync::Mutex<HashMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>>,
> = std::sync::LazyLock::new(|| tokio::sync::Mutex::new(HashMap::new()));

async fn instance_lock(id: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    let mut map = INSTANCE_LOCKS.lock().await;
    map.entry(id.to_owned())
        .or_insert_with(|| std::sync::Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

const MAX_JVM_ARGS: usize = 128;
const MAX_JVM_ARG_LEN: usize = 1024;
const MAX_JVM_ARGS_TOTAL_LEN: usize = 8192;

fn validate_jvm_args(args: &[String]) -> Result<()> {
    if args.len() > MAX_JVM_ARGS {
        return Err("Занадто багато JVM-аргументів.".into());
    }
    let mut total = 0usize;
    for arg in args {
        if arg.contains('\0') || arg.len() > MAX_JVM_ARG_LEN {
            return Err("Некоректний JVM-аргумент.".into());
        }
        total = total.saturating_add(arg.len());
    }
    if total > MAX_JVM_ARGS_TOTAL_LEN {
        return Err("JVM-аргументи перевищують допустиму довжину.".into());
    }
    Ok(())
}

fn parse_jvm_args(raw: &str) -> Result<Vec<String>> {
    if raw.contains('\0') {
        return Err("Некоректні JVM-аргументи.".into());
    }
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut chars = raw.chars().peekable();

    while let Some(ch) = chars.next() {
        match quote {
            Some('"') => match ch {
                '"' => quote = None,
                '\\' => match chars.peek().copied() {
                    Some('"') | Some('\\') => {
                        if let Some(escaped) = chars.next() {
                            current.push(escaped);
                        }
                    }
                    _ => current.push('\\'),
                },
                other => current.push(other),
            },
            Some('\'') => match ch {
                '\'' => quote = None,
                other => current.push(other),
            },
            Some(_) => unreachable!(),
            None => match ch {
                '"' | '\'' => {
                    quote = Some(ch);
                    in_token = true;
                }
                c if c.is_whitespace() => {
                    if in_token {
                        args.push(std::mem::take(&mut current));
                        in_token = false;
                    }
                }
                other => {
                    current.push(other);
                    in_token = true;
                }
            },
        }
    }

    if quote.is_some() {
        return Err("Незакриті лапки в JVM-аргументах.".into());
    }
    if in_token {
        args.push(current);
    }
    Ok(args)
}

fn format_jvm_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            let needs_quotes = arg.is_empty()
                || arg
                    .chars()
                    .any(|ch| ch.is_whitespace() || matches!(ch, '"' | '\'' | '\\'));
            if !needs_quotes {
                return arg.clone();
            }
            let mut out = String::with_capacity(arg.len() + 2);
            out.push('"');
            for ch in arg.chars() {
                if matches!(ch, '"' | '\\') {
                    out.push('\\');
                }
                out.push(ch);
            }
            out.push('"');
            out
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Дата в локальному часовому поясі ПК: БД зберігає UTC, і без перетворення
/// «Сьогодні» / «Вчора» визначалися неправильно після опівночі за Києвом.
fn local_date<Tz: chrono::TimeZone>(date: chrono::DateTime<Tz>) -> String {
    date.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string()
}

pub(crate) async fn is_online() -> bool {
    if let Some((checked_at, online)) = *NETWORK_CACHE.read().await
        && checked_at.elapsed() < NETWORK_CACHE_TTL
    {
        return online;
    }
    // Інтернет вважається доступним, якщо відповідає хоча б один із незалежних
    // хостів: недоступність лише Modrinth не повинна вмикати офлайн-режим.
    let probe = |host: &'static str| async move {
        tokio::time::timeout(Duration::from_millis(1200), tokio::net::TcpStream::connect(host))
            .await
            .is_ok_and(|res| res.is_ok())
    };
    let (modrinth, mojang, github) = tokio::join!(
        probe("api.modrinth.com:443"),
        probe("sessionserver.mojang.com:443"),
        probe("github.com:443"),
    );
    let online = modrinth || mojang || github;
    *NETWORK_CACHE.write().await = Some((Instant::now(), online));
    online
}

async fn require_stopped(id: &str) -> Result<()> {
    if !process::get_by_instance_id(id).await?.is_empty() || horizon::is_running(id).await {
        return Err("Спочатку закрийте Minecraft для цього профілю.".into());
    }
    Ok(())
}

/// Єдиний шлях запуску гри: під блокуванням профілю та з урахуванням Horizon.
async fn launch_game(
    id: &str,
    quick_play: Option<horizon::QuickPlay>,
) -> Result<()> {
    horizon::load_profiles_if_needed().await?;
    let lock = instance_lock(id).await;
    let _guard = lock.lock().await;
    require_stopped(id).await?;
    if horizon::is_horizon_profile(id) {
        let profile = instance::get(id).await?.ok_or("Профіль не знайдено.")?;
        return horizon::launch_profile(id, &profile, quick_play).await;
    }
    let target = match quick_play {
        None => instance::QuickPlayType::None,
        Some(horizon::QuickPlay::World(world)) => instance::QuickPlayType::Singleplayer(world),
        Some(horizon::QuickPlay::Server(address)) => instance::QuickPlayType::Server(
            theseus::server_address::ServerAddress::Unresolved(address),
        ),
    };
    Box::pin(instance::run(id, target)).await?;
    Ok(())
}

/// Контент, що належить модпаку: інтерфейс показує його захищеним.
fn is_pack_default(item: &theseus::data::ContentItem) -> bool {
    item.file_path.is_empty()
        || matches!(
            item.source_kind.map(|kind| kind.as_str()),
            Some("modrinth_modpack" | "imported_modpack" | "shared_instance" | "server_project")
        )
}

/// Версії завантажувача для версії гри; порожньо, якщо він її не підтримує.
fn loader_version_ids(manifest: &theseus::metadata::Manifest, game_version: &str) -> Vec<String> {
    // Fabric і Quilt тримають спільний список в окремому записі-заповнювачі.
    const SHARED_ENTRY: &str = "${modrinth.gameVersion}";
    let loaders_of = |id: &str| {
        let entry = manifest.game_versions.iter().find(|v| v.id == id)?;
        if !entry.loaders.is_empty() {
            return Some(entry.loaders.as_slice());
        }
        let group_id = entry.version_group.as_deref()?;
        manifest
            .version_groups
            .iter()
            .find(|group| group.id == group_id)
            .map(|group| group.loaders.as_slice())
    };
    if !manifest.game_versions.iter().any(|v| v.id == game_version) {
        return Vec::new();
    }
    loaders_of(game_version)
        .or_else(|| loaders_of(SHARED_ENTRY))
        .unwrap_or(&[])
        .iter()
        .take(100)
        .map(|v| v.id.clone())
        .collect()
}

enum LoaderChoice {
    Theseus(theseus::data::ModLoader),
    Horizon,
}

fn parse_loader_choice(raw: &str) -> Result<LoaderChoice> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "horizon" | "horizon (rust)" => Ok(LoaderChoice::Horizon),
        "vanilla" => Ok(LoaderChoice::Theseus(theseus::data::ModLoader::Vanilla)),
        "fabric" => Ok(LoaderChoice::Theseus(theseus::data::ModLoader::Fabric)),
        "forge" => Ok(LoaderChoice::Theseus(theseus::data::ModLoader::Forge)),
        "neoforge" => Ok(LoaderChoice::Theseus(theseus::data::ModLoader::NeoForge)),
        "quilt" => Ok(LoaderChoice::Theseus(theseus::data::ModLoader::Quilt)),
        other => Err(format!("Невідомий завантажувач: {other}").into()),
    }
}

fn supported_java_major(value: &str) -> Result<u32> {
    let major = value.parse()?;
    if !matches!(major, 8 | 17 | 21 | 25) {
        return Err("Виберіть Java 8, 17, 21 або 25.".into());
    }
    Ok(major)
}

async fn find_server(
    id: &str,
    server: &str,
    write: bool,
) -> Result<(usize, String, worlds::ServerPackStatus)> {
    for world in worlds::get_instance_worlds(id).await? {
        if let worlds::WorldDetails::Server {
            index,
            server_id,
            source,
            address,
            pack_status,
            ..
        } = world.details
            && server_id == server
        {
            if write
                && !matches!(
                    source,
                    instance::ServerSource::UserSynced
                        | instance::ServerSource::LocalDesynced
                )
            {
                return Err("Сервером керує модпак або проєкт.".into());
            }
            return Ok((index, address, pack_status));
        }
    }
    Err("Сервер не знайдено.".into())
}

async fn local_world(id: &str, world: &str) -> Result<worlds::World> {
    if !matches!(
        Path::new(world).components().collect::<Vec<_>>().as_slice(),
        [Component::Normal(_)]
    ) {
        return Err("Неприпустима назва папки світу.".into());
    }
    Ok(worlds::get_singleplayer_world(id, world).await?)
}

/// Кількість жорстких посилань на файл (`None`, якщо дізнатися не вдалося).
#[cfg(unix)]
fn hard_link_count(_path: &Path, meta: &std::fs::Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(meta.nlink())
}

#[cfg(windows)]
fn hard_link_count(path: &Path, _meta: &std::fs::Metadata) -> Option<u64> {
    let file = std::fs::File::open(path).ok()?;
    winapi_util::file::information(&file)
        .ok()
        .map(|info| info.number_of_links())
}

#[cfg(not(any(unix, windows)))]
fn hard_link_count(_path: &Path, _meta: &std::fs::Metadata) -> Option<u64> {
    None
}

/// Розмір профілю: `unique` — файли лише цього профілю (звільниться після видалення),
/// `shared` — файли зі спільного сховища контенту (жорсткі посилання), які раніше
/// рахувалися як власні й завищували розмір.
fn dir_size_bytes(root: &Path) -> (u64, u64) {
    let (mut unique, mut shared) = (0u64, 0u64);
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_file() {
                if hard_link_count(&entry.path(), &meta).is_some_and(|links| links > 1) {
                    shared = shared.saturating_add(meta.len());
                } else {
                    unique = unique.saturating_add(meta.len());
                }
            } else if meta.is_dir() && !entry.file_type().is_ok_and(|kind| kind.is_symlink()) {
                stack.push(entry.path());
            }
        }
    }
    (unique, shared)
}

fn strip_mc_formatting(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '§' {
            let _ = chars.next();
        } else {
            out.push(ch);
        }
    }
    out
}

fn extract_motd_value(value: &Value, out: &mut String) {
    match value {
        Value::String(s) => out.push_str(&strip_mc_formatting(s)),
        Value::Array(items) => {
            for item in items {
                extract_motd_value(item, out);
            }
        }
        Value::Object(map) => {
            if let Some(text) = map.get("text").and_then(Value::as_str) {
                out.push_str(&strip_mc_formatting(text));
            }
            if let Some(extra) = map.get("extra") {
                extract_motd_value(extra, out);
            }
        }
        _ => {}
    }
}

async fn read_log_target(
    id: &str,
    kind: Option<logs::LogType>,
    filename: Option<String>,
) -> Result<String> {
    match (kind, filename) {
        (Some(kind), Some(filename)) if !filename.is_empty() => {
            let path = Path::new(&filename);
            if path.file_name() != Some(path.as_os_str())
                || filename.contains(['/', '\\'])
            {
                return Err("Неприпустима назва файлу логу.".into());
            }
            Ok(logs::get_output_by_filename(id, kind, &filename)
                .await?
                .into_inner())
        }
        _ => {
            if let Some(live) = horizon::get_live_log(id).await {
                return Ok(live);
            }
            Ok(logs::get_live_log_buffer(id).await?.into_inner())
        }
    }
}

async fn handle(
    request: Request,
    login: &tokio::sync::Mutex<PendingLogin>,
    shutting_down: &AtomicBool,
) -> Result<Value> {
    let _update_gate = if starts_new_work(&request) {
        let guard = UPDATE_GATE.read().await;
        if shutting_down.load(Ordering::Acquire) {
            return Err("Gradient оновлюється. Дочекайтеся завершення оновлення.".into());
        }
        Some(guard)
    } else {
        None
    };
    Ok(match request {
        Request::NetworkStatus => json!({ "online": is_online().await }),
        Request::CheckUpdate => updates::check().await?,
        Request::WhatsNew => updates::whats_new().await?,
        Request::PrepareLauncherUpdate => {
            let _gate = UPDATE_GATE.write().await;
            if !process::get_all().await?.is_empty()
                || horizon::any_running().await
                || install::list_jobs(false).await?.iter().any(|job| {
                    matches!(job.status, install::InstallJobStatus::Queued | install::InstallJobStatus::Running)
                })
            {
                return Err("Закрийте Minecraft і дочекайтеся завершення встановлень перед оновленням Gradient.".into());
            }
            shutting_down.store(true, Ordering::Release);
            Value::Null
        }
        Request::CancelLauncherUpdate => {
            // Оновлення не вдалося (мережа, підпис тощо): повертаємо ядро в робочий стан.
            shutting_down.store(false, Ordering::Release);
            Value::Null
        }
        Request::CreateProfileShortcut { id } => {
            let profile = instance::get(&id).await?.ok_or("Профіль не знайдено.")?;
            let mut url = url::Url::parse("gradient-native://launch/instance")?;
            url.query_pairs_mut().append_pair("id", &profile.instance.id);
            json!(url.as_str())
        }
        Request::ResolveProfileShortcut { url } => {
            let url = url::Url::parse(&url)?;
            if url.scheme() != "gradient-native" || url.host_str() != Some("launch")
                || url.path() != "/instance" || !url.username().is_empty()
                || url.password().is_some() || url.port().is_some() || url.fragment().is_some() {
                return Err("Непідтримуваний ярлик профілю.".into());
            }
            let mut fields = url.query_pairs();
            let Some((key, value)) = fields.next() else {
                return Err("Ярлик не містить профілю.".into());
            };
            if key != "id" || value.is_empty() || fields.next().is_some() {
                return Err("Непідтримуваний ярлик профілю.".into());
            }
            let profile = instance::get(&value).await?.ok_or("Профіль не знайдено.")?;
            json!({ "id": profile.instance.id, "name": profile.instance.name, "quarantined": profile.quarantined })
        }
        Request::UploadSkin { path, variant } => {
            let bytes = skin::read_texture(&path)?;
            let variant = match variant {
                SkinVariant::Classic => theseus::minecraft_skins::MinecraftSkinVariant::Classic,
                SkinVariant::Slim => theseus::minecraft_skins::MinecraftSkinVariant::Slim,
            };
            if let Some(id) = skin::active_offline_account().await? {
                skin::save_offline(
                    id,
                    bytes,
                    matches!(variant, theseus::minecraft_skins::MinecraftSkinVariant::Slim),
                )
                .await?;
                return Ok(Value::Null);
            }
            let cape = Box::pin(theseus::minecraft_skins::get_available_capes())
                .await?.into_iter().find(|cape| cape.is_equipped);
            Box::pin(theseus::minecraft_skins::add_and_equip_custom_skin(bytes.into(), variant, cape)).await?;
            Box::pin(theseus::minecraft_skins::flush_pending_skin_change()).await?;
            Value::Null
        }
        Request::CurrentSkinPreview => Box::pin(skin::current_preview()).await?,
        Request::PreviewSkin { path, variant } =>
            skin::preview(&skin::read_texture(&path)?, matches!(variant, SkinVariant::Slim))?,
        Request::ResetSkin => {
            if let Some(id) = skin::active_offline_account().await? {
                skin::reset_offline(id).await?;
                return Ok(Value::Null);
            }
            Box::pin(theseus::minecraft_skins::unequip_skin()).await?;
            Box::pin(theseus::minecraft_skins::flush_pending_skin_change()).await?;
            Value::Null
        }
        Request::SkinLibrary => Box::pin(skin::library()).await?,
        Request::EquipSkin { texture_key, cape_id } => {
            Box::pin(skin::equip(&texture_key, cape_id)).await?;
            Value::Null
        }
        Request::RemoveSkin { texture_key } => {
            Box::pin(skin::remove(&texture_key)).await?;
            Value::Null
        }
        Request::EquipCape { cape_id } => {
            Box::pin(skin::equip_cape(cape_id)).await?;
            Value::Null
        }
        Request::PingServer { address } => {
            let address = address.trim().to_owned();
            theseus::server_address::parse_server_address(&address)?;
            let status = theseus::worlds::get_server_status(&address, None).await?;
            let motd = status
                .description
                .and_then(|raw| serde_json::from_str::<Value>(raw.get()).ok())
                .map(|val| {
                    let mut text = String::new();
                    extract_motd_value(&val, &mut text);
                    text.trim().to_owned()
                })
                .filter(|text| !text.is_empty());
            let favicon_png = status.favicon.and_then(|url| {
                url.as_str()
                    .strip_prefix("data:image/png;base64,")
                    .map(|b64| b64.replace(['\r', '\n'], ""))
            });
            json!({
                "motd": motd,
                "online": status.players.as_ref().map(|p| p.online),
                "max": status.players.as_ref().map(|p| p.max),
                "ping": status.ping,
                "version": status.version.map(|v| strip_mc_formatting(&v.name)),
                "favicon_png": favicon_png,
            })
        }
        Request::AnalyzeCrash { id, kind, filename } => {
            let text = read_log_target(&id, kind, filename).await?;
            diagnostics::analyze(&text)
        }
        Request::UploadLog { id, kind, filename } => {
            let text = read_log_target(&id, kind, filename).await?;
            let mut secrets: Vec<String> = theseus::settings::get()
                .await?
                .custom_env_vars
                .into_iter()
                .map(|(_, value)| value)
                .collect();
            if let Ok(users) = minecraft_auth::users().await {
                for user in users {
                    if !skin::is_offline(&user.access_token, &user.refresh_token) {
                        secrets.push(user.access_token);
                        secrets.push(user.refresh_token);
                    }
                }
            }
            let url = diagnostics::upload_mclogs(&text, &secrets).await?;
            json!({ "url": url })
        }
        Request::ProcessMemory { id } => {
            let used_mib = match process::get_instance_memory_mib(&id).await? {
                Some(mem) => Some(mem),
                None => horizon::get_memory_mib(&id).await,
            };
            let profile = instance::get(&id).await?;
            let max_mib = if let Some(max) = profile
                .and_then(|p| p.launch_overrides.memory)
                .map(|m| m.maximum)
            {
                max
            } else {
                theseus::settings::get().await?.memory.maximum
            };
            json!({ "used_mib": used_mib, "max_mib": max_mib })
        }
        Request::JobDiagnostics { id } => json!(install::job_support_details(id).await?),
        Request::InstalledModVersions { id, path } => discover::installed_mod_versions(&id, &path).await?,
        Request::SwitchModVersion { id, path, version } => {
            discover::switch_installed_mod(&id, &path, &version).await?;
            Value::Null
        }
        Request::ProfileFolder { id } => json!(instance::get_full_path(&id).await?),
        Request::ProfileSize { id } => {
            let dir = instance::get_full_path(&id).await?;
            let (unique, shared) = tokio::task::spawn_blocking(move || dir_size_bytes(&dir))
                .await
                .unwrap_or((0, 0));
            json!({ "bytes": unique, "shared_bytes": shared })
        }
        Request::Groups { id } => {
            let selected_groups = if let Some(id) = id {
                instance::get(&id)
                    .await?
                    .ok_or("Профіль не знайдено.")?
                    .group_ids
            } else {
                Vec::new()
            };
            json!(instance::list_groups().await?.into_iter().map(|group| {
                json!({
                    "id": group.id,
                    "name": group.name,
                    "selected": selected_groups.contains(&group.id),
                })
            }).collect::<Vec<_>>())
        }
        Request::CreateGroup { name } => json!(instance::create_group(name).await?),
        Request::SetGroups { id, groups } => {
            instance::set_group_memberships(vec![instance::InstanceGroupMembershipUpdate { instance_id: id, group_ids: groups }]).await?;
            Value::Null
        }
        Request::ExportCandidates { id } => json!(instance::get_pack_export_candidates(&id).await?),
        Request::ExportProfile { id, path, included } => {
            let lock = instance_lock(&id).await;
            let _guard = lock.lock().await;
            require_stopped(&id).await?;
            instance::export_mrpack(&id, path, included, Vec::new(), None, None, None).await?;
            Value::Null
        }
        Request::ImportSources { launcher, base } => {
            let mut folders = theseus::pack::import::get_importable_instances(launcher, base).await?;
            folders.sort_by_cached_key(|folder| folder.to_lowercase());
            json!(folders)
        }
        Request::ImportProfile { launcher, base, folder } => {
            let folders = theseus::pack::import::get_importable_instances(launcher, base.clone()).await?;
            if !folders.contains(&folder) { return Err("Профіль для імпорту не знайдено.".into()); }
            install::import_instance(launcher, base, folder).await?;
            Value::Null
        }
        Request::UpdateContent { id, path } => {
            require_stopped(&id).await?;
            // Файл оновленого контенту зазвичай має іншу назву: клієнтам потрібен новий шлях.
            json!(instance::update_project(&id, &path, None).await?)
        }
        Request::UpdateAllContent { id, include_pack } => {
            require_stopped(&id).await?;
            let items = instance::get_content_items(&id, None).await?;
            let mut updated = 0u32;
            let mut failed = 0u32;
            let mut errors: Vec<Value> = Vec::new();
            for item in items {
                if item.has_update
                    && (include_pack || !is_pack_default(&item))
                    && !item.locked
                    && item.synced_pack.is_none()
                    && !item.file_path.is_empty()
                {
                    match instance::update_project(&id, &item.file_path, None).await {
                        Ok(_) => updated += 1,
                        Err(err) => {
                            failed += 1;
                            errors.push(json!({
                                "path": item.file_path,
                                "error": err.to_string(),
                            }));
                        }
                    }
                }
            }
            json!({ "updated": updated, "failed": failed, "errors": errors })
        }
        Request::ModpackVersions { id } => {
            let profile = instance::get(&id).await?.ok_or("Профіль не знайдено.")?;
            let theseus::data::InstanceLink::ModrinthModpack {
                project_id,
                version_id,
            } = profile.link
            else {
                return Err("Профіль не пов’язаний із модпаком Modrinth.".into());
            };
            let mut versions = Box::pin(theseus::cache::get_project_versions(
                &project_id,
                Some(theseus::data::CacheBehaviour::MustRevalidate),
            ))
            .await?
            .unwrap_or_default();
            versions.sort_by_key(|v| std::cmp::Reverse(v.date_published));
            let options: Vec<_> = versions
                .into_iter()
                .map(|v| {
                    json!({
                        "id": v.id,
                        "name": v.version_number,
                        "channel": v.version_type,
                        "game_versions": v.game_versions,
                    })
                })
                .collect();
            json!({ "current_id": version_id, "options": options })
        }
        Request::UpdateModpack { id, version } => {
            let lock = instance_lock(&id).await;
            let _guard = lock.lock().await;
            require_stopped(&id).await?;
            Box::pin(instance::update_managed_modrinth_version(&id, &version))
                .await?;
            Value::Null
        }
        Request::Files { id, path } => {
            let mut entries = instance::list_instance_files(&id, &path).await?;
            entries.sort_by_cached_key(|entry| (entry.kind != "directory", entry.name.to_lowercase()));
            json!(entries)
        }
        Request::PreviewFile { id, path } => json!(instance::preview_instance_text(&id, &path).await?),
        Request::CopyFile { id, path, destination } => {
            instance::save_instance_file_as(&id, &path, &destination).await?;
            Value::Null
        }
        Request::SaveProfileText { id, path, before, text } => {
            let lock = instance_lock(&id).await;
            let _guard = lock.lock().await;
            require_stopped(&id).await?;
            if text.len() > 256 * 1024 || text.contains('\0') {
                return Err("Редактор підтримує текстові файли до 256 КіБ.".into());
            }
            if instance::preview_instance_text(&id, &path).await? != before {
                return Err("Файл змінився на диску. Відкрийте його знову перед збереженням.".into());
            }
            instance::write_instance_file(&id, &path, text.as_bytes(), false).await?;
            Value::Null
        }
        Request::Discover { request } => Box::pin(discover::handle(request)).await?,
        Request::LaunchSettings => {
            let settings = theseus::settings::get().await?;
            let system_memory_kib = theseus::jre::get_max_memory().await.unwrap_or(0);
            json!(LaunchSettings {
                memory_mib: settings.memory.maximum,
                fullscreen: settings.force_fullscreen,
                width: settings.game_resolution.0,
                height: settings.game_resolution.1,
                arguments: settings.extra_launch_args,
                discord_rpc: Some(settings.discord_rpc),
                system_memory_mib: (system_memory_kib > 0).then_some(system_memory_kib / 1024),
                recommended_memory_mib: Some(theseus::jre::default_memory_max_mb()),
            })
        }
        Request::JavaRuntimes => {
            let mut versions: Vec<_> = theseus::jre::get_java_versions().await?
                .into_iter().map(|(_, version)| version).collect();
            versions.sort_by_key(|version| version.parsed_version);
            json!(versions)
        }
        Request::DetectJava { major } => {
            let major = supported_java_major(&major)?;
            json!(theseus::jre::find_filtered_jres(Some(major)).await?)
        }
        Request::SetJavaRuntime { major, path } => {
            let major = supported_java_major(&major)?;
            let version = theseus::jre::check_jre(path).await?;
            if version.parsed_version != major {
                return Err(format!("Потрібна Java {major}, знайдено Java {}.", version.parsed_version).into());
            }
            theseus::jre::set_java_version(version).await?;
            Value::Null
        }
        Request::DownloadJavaRuntime { major } => {
            let major = supported_java_major(&major)?;
            let path = theseus::jre::auto_install_java(major).await?;
            let version = theseus::jre::check_jre(path).await?;
            theseus::jre::set_java_version(version).await?;
            Value::Null
        }
        Request::ProfileLaunchSettings { id } => {
            horizon::load_profiles_if_needed().await?;
            let entry = instance::get(&id).await?.ok_or("Профіль не знайдено.")?;
            let values = entry.launch_overrides;
            let content = entry.applied_content_set;
            let hz_cfg = horizon::get_profile_config(&id);
            let loader_val = if hz_cfg.is_some() {
                json!("horizon")
            } else {
                json!(content.loader)
            };
            let loader_ver = if let Some(cfg) = hz_cfg {
                cfg.release_tag
            } else {
                content.loader_version
            };
            json!({
                "memory": values.memory.map(|value| value.maximum.to_string()),
                "java": values.java_path,
                "arguments": values.extra_launch_args.map(|args| format_jvm_args(&args)),
                "width": values.game_resolution.map(|size| size.0.to_string()),
                "height": values.game_resolution.map(|size| size.1.to_string()),
                "fullscreen": values.force_fullscreen.map(|value| if value { "true" } else { "false" }),
                "game_version": content.game_version,
                "loader": loader_val,
                "loader_version": loader_ver,
            })
        }
        Request::SaveProfileLaunchSettings {
            id,
            memory,
            java,
            arguments,
            width,
            height,
            fullscreen,
            game_version,
            loader,
            loader_version,
        } => {
            horizon::load_profiles_if_needed().await?;
            require_stopped(&id).await?;
            let existing = instance::get(&id).await?.ok_or("Профіль не знайдено.")?;
            let loader_choice = loader.as_deref().map(parse_loader_choice).transpose()?;
            let is_horizon = match loader_choice {
                Some(LoaderChoice::Horizon) => true,
                Some(LoaderChoice::Theseus(_)) => false,
                None => horizon::is_horizon_profile(&id),
            };
            let memory = match memory.trim() {
                "" => None,
                value => {
                    let maximum: u32 = value.parse()?;
                    if maximum == 0 { return Err("Вкажіть додатній обсяг пам’яті.".into()); }
                    Some(theseus::data::MemorySettings { maximum })
                }
            };
            let java = match java.trim() {
                "" => None,
                value => {
                    if !is_horizon {
                        theseus::jre::check_jre(PathBuf::from(value)).await?;
                    }
                    Some(value.to_owned())
                }
            };
            let extra_launch_args = match arguments {
                Some(raw) => {
                    if raw.contains('\0') || raw.len() > MAX_JVM_ARGS_TOTAL_LEN {
                        return Err("Некоректні JVM-аргументи.".into());
                    }
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        Some(None)
                    } else {
                        let parsed = parse_jvm_args(trimmed)?;
                        validate_jvm_args(&parsed)?;
                        Some(Some(parsed))
                    }
                }
                None => None,
            };
            let game_resolution = if width.is_some() || height.is_some() {
                let w = width.as_deref().unwrap_or("").trim();
                let h = height.as_deref().unwrap_or("").trim();
                if w.is_empty() && h.is_empty() {
                    Some(None)
                } else if w.is_empty() || h.is_empty() {
                    return Err("Вкажіть ширину та висоту вікна або залиште обидва поля порожніми.".into());
                } else {
                    let parsed_w: u16 = w.parse()?;
                    let parsed_h: u16 = h.parse()?;
                    if parsed_w == 0 || parsed_h == 0 {
                        return Err("Роздільна здатність має бути більшою за нуль.".into());
                    }
                    Some(Some(theseus::data::WindowSize(parsed_w, parsed_h)))
                }
            } else {
                None
            };
            let force_fullscreen = match fullscreen.as_deref().map(str::trim) {
                None => None,
                Some("") => Some(None),
                Some("true") => Some(Some(true)),
                Some("false") => Some(Some(false)),
                Some(_) => return Err("Некоректне значення повноекранного режиму.".into()),
            };
            let next_game_version = game_version
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty());
            let theseus_loader = match loader_choice {
                Some(LoaderChoice::Horizon) => Some(theseus::data::ModLoader::Vanilla),
                Some(LoaderChoice::Theseus(l)) => Some(l),
                None => None,
            };
            let next_loader = theseus_loader.unwrap_or(existing.applied_content_set.loader);
            let next_loader_version = if is_horizon || next_loader == theseus::data::ModLoader::Vanilla {
                Some(None)
            } else {
                loader_version.as_ref().map(|v| {
                    let trimmed = v.trim();
                    if trimmed.is_empty() { None } else { Some(trimmed.to_owned()) }
                })
            };
            if is_horizon {
                let tag = loader_version
                    .clone()
                    .or_else(|| horizon::get_profile_config(&id).and_then(|c| c.release_tag));
                horizon::set_profile_config(&id, tag).await?;
            } else if loader_choice.is_some() {
                horizon::remove_profile_config(&id).await?;
            }
            let content_changed = next_game_version.as_ref().is_some_and(|v| v != &existing.applied_content_set.game_version)
                || theseus_loader.is_some_and(|l| l != existing.applied_content_set.loader)
                || next_loader_version.as_ref().is_some_and(|lv| lv != &existing.applied_content_set.loader_version);
            let content_set_patch = if content_changed {
                Some(theseus::data::AppliedContentSetPatch {
                    game_version: next_game_version,
                    loader: theseus_loader,
                    loader_version: next_loader_version,
                    ..Default::default()
                })
            } else {
                None
            };
            instance::edit(&id, theseus::data::EditInstance {
                launch_overrides: Some(theseus::data::InstanceLaunchOverridesPatch {
                    memory: Some(memory),
                    java_path: Some(java),
                    extra_launch_args,
                    game_resolution,
                    force_fullscreen,
                    ..Default::default()
                }),
                content_set_patch,
                ..Default::default()
            }).await?;
            Value::Null
        }
        Request::SaveLaunchSettings { values } => {
            if values.memory_mib == 0 || values.width == 0 || values.height == 0 {
                return Err("Пам’ять і роздільна здатність мають бути більшими за нуль.".into());
            }
            validate_jvm_args(&values.arguments)?;
            let mut settings = theseus::settings::get().await?;
            settings.memory.maximum = values.memory_mib;
            settings.force_fullscreen = values.fullscreen;
            settings.game_resolution = theseus::data::WindowSize(values.width, values.height);
            settings.extra_launch_args = values.arguments;
            theseus::settings::set(settings).await?;
            Value::Null
        }
        Request::Preferences { request } => Box::pin(preferences::handle(request)).await?,
        Request::SetDiscordPresence { enabled } => {
            theseus::settings::set_discord_presence(enabled).await?;
            Value::Null
        }
        Request::GameVersions { include_snapshots } => {
            let manifest = theseus::metadata::get_minecraft_versions().await?;
            json!(manifest.versions.into_iter()
                .filter(|version| include_snapshots || version.type_.as_str() == "release")
                .map(|version| version.id).collect::<Vec<_>>())
        }
        Request::LoaderVersions { loader, game_version } => {
            match parse_loader_choice(&loader)? {
                LoaderChoice::Horizon => json!(horizon::list_release_tags().await?),
                LoaderChoice::Theseus(loader) => {
                    if loader == theseus::data::ModLoader::Vanilla {
                        return Ok(json!([]));
                    }
                    let manifest = theseus::metadata::get_loader_versions(loader.as_str()).await?;
                    json!(loader_version_ids(&manifest, &game_version))
                }
            }
        }
        Request::CreateProfile { name, version, loader, loader_version } => {
            let name = name.trim();
            if name.is_empty() { return Err("Введіть назву профілю.".into()); }
            let loader_version = loader_version
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty());
            match parse_loader_choice(&loader)? {
                LoaderChoice::Horizon => {
                    let snap = install::create_instance(
                        name.to_owned(),
                        version,
                        theseus::data::ModLoader::Vanilla,
                        None,
                        None,
                        None,
                        theseus::data::InstanceLink::Unmanaged,
                    )
                    .await?;
                    if let Some(instance_id) = snap.instance_id.as_deref() {
                        horizon::set_profile_config(instance_id, loader_version).await?;
                    }
                }
                LoaderChoice::Theseus(loader) => {
                    install::create_instance(
                        name.to_owned(),
                        version,
                        loader,
                        loader_version,
                        None,
                        None,
                        theseus::data::InstanceLink::Unmanaged,
                    )
                    .await?;
                }
            }
            Value::Null
        }
        Request::RenameProfile { id, name } => {
            let name = name.trim();
            if name.is_empty() { return Err("Введіть назву профілю.".into()); }
            instance::edit(&id, theseus::data::EditInstance {
                name: Some(name.to_owned()),
                ..Default::default()
            }).await?;
            Value::Null
        }
        Request::ProfileIcon { id, path } => {
            instance::edit_icon(&id, Some(&path)).await?;
            Value::Null
        }
        Request::DuplicateProfile { id } => {
            require_stopped(&id).await?;
            let snap = install::duplicate_instance(id.clone()).await?;
            if let Some(new_id) = snap.instance_id.as_deref() {
                horizon::duplicate_profile_config(&id, new_id).await?;
            }
            Value::Null
        }
        Request::RemoveProfile { id } => {
            let lock = instance_lock(&id).await;
            let _guard = lock.lock().await;
            require_stopped(&id).await?;
            instance::remove(&id).await?;
            horizon::remove_profile_config(&id).await?;
            Value::Null
        }
        Request::Accounts => {
            let selected = minecraft_auth::get_default_user().await?;
            let mut accounts = Vec::new();
            for account in minecraft_auth::users().await? {
                let profile = &account.offline_profile;
                let is_selected = selected == Some(profile.id);
                let avatar_png = if !is_selected || account.needs_reauth {
                    None
                } else if skin::is_offline(&account.access_token, &account.refresh_token) {
                    skin::offline_avatar(profile.id).await.ok().flatten()
                } else {
                    Box::pin(skin::online_avatar(&account)).await.ok().flatten()
                };
                accounts.push(json!({ "id": profile.id, "name": profile.name, "selected": is_selected,
                    "avatar_png": avatar_png, "needs_reauth": account.needs_reauth }));
            }
            json!(accounts)
        }
        Request::UseAccount { id } => {
            minecraft_auth::set_default_user(id).await?;
            Value::Null
        }
        Request::RemoveAccount { id } => {
            minecraft_auth::remove_user(id).await?;
            Value::Null
        }
        Request::Library => {
            horizon::load_profiles_if_needed().await?;
            let running = process::get_all().await?;
            let instances = instance::list().await?;
            let mut profiles = Vec::with_capacity(instances.len());
            for entry in instances {
                let profile = entry.instance;
                let is_hz = horizon::is_horizon_profile(&profile.id);
                let is_running = running.iter().any(|game| game.instance_id == profile.id)
                    || horizon::is_running(&profile.id).await;
                profiles.push(json!({
                    "id": profile.id,
                    "name": profile.name,
                    "icon": profile.icon_path,
                    "version": entry.applied_content_set.game_version,
                    "loader": if is_hz { json!("horizon") } else { json!(entry.applied_content_set.loader) },
                    "last_played": profile.last_played.map(local_date),
                    // Точний час для сортування: у даті немає порядку в межах дня.
                    "last_played_at": profile.last_played.map(|date| date.timestamp()),
                    "play_seconds": profile.submitted_time_played.saturating_add(profile.recent_time_played),
                    "running": is_running,
                    "closing": is_running && process::is_closing(&profile.id),
                    "quarantined": entry.quarantined,
                    "is_modpack": matches!(entry.link, theseus::data::InstanceLink::ModrinthModpack { .. }),
                    "modpack_project_id": match &entry.link {
                        theseus::data::InstanceLink::ModrinthModpack { project_id, .. } => Some(project_id),
                        _ => None,
                    },
                    "group_ids": entry.group_ids,
                }));
            }
            json!(profiles)
        }
        Request::QuickPlay => {
            let recent = Box::pin(worlds::get_recent_worlds(
                6, worlds::DisplayStatus::Normal | worlds::DisplayStatus::Favorite
            )).await?;
            json!(recent.into_iter().map(|entry| {
                let world = entry.world;
                let (id, server, address) = match world.details {
                    worlds::WorldDetails::Singleplayer { path, .. } => (path, false, None),
                    worlds::WorldDetails::Server { server_id, address, .. } => {
                        (server_id, true, Some(address))
                    }
                };
                let icon_png = world.icon.as_ref().and_then(|icon| {
                    icon.as_ref().right().and_then(|url| {
                        url.as_str()
                            .strip_prefix("data:image/png;base64,")
                            .map(|b64| b64.replace(['\r', '\n'], ""))
                    })
                });
                let icon_path = world
                    .icon
                    .as_ref()
                    .and_then(|icon| icon.as_ref().left())
                    .map(|path| path.to_string_lossy().into_owned());
                json!({
                    "id": id,
                    "profile": entry.instance_id,
                    "name": world.name,
                    "server": server,
                    "address": address,
                    "icon_png": icon_png,
                    "icon_path": icon_path,
                })
            }).collect::<Vec<_>>())
        }
        Request::Cover { id } => json!(
            instance::list_screenshots(&id)
                .await?
                .into_iter()
                .max_by_key(|shot| shot.modified_at)
                .map(|shot| shot.path)
        ),
        Request::Screenshots { id } => {
            let mut screenshots = instance::list_screenshots(&id).await?;
            screenshots.sort_by_key(|shot| std::cmp::Reverse(shot.modified_at));
            json!(screenshots.into_iter().map(|shot| json!({
                "filename": shot.file_name,
                "path": shot.path,
            })).collect::<Vec<_>>())
        }
        Request::ExportScreenshots { id, path } => {
            let keys: Vec<_> = instance::list_screenshots(&id).await?.into_iter()
                .map(|shot| instance::ScreenshotKey {
                    instance_id: id.clone(),
                    file_name: shot.file_name,
                }).collect();
            instance::export_screenshots(&keys, path).await?;
            Value::Null
        }
        Request::Play { id } => {
            launch_game(&id, None).await?;
            Value::Null
        }
        Request::Stop { id } => {
            if !horizon::stop_profile(&id).await? {
                instance::kill(&id).await?;
            }
            Value::Null
        }
        Request::Log { id } => {
            let text = read_log_target(&id, None, None).await?;
            json!(diagnostics::redact_secrets(&text))
        }
        Request::LogHistory { id } => json!(logs::get_logs(&id, Some(true)).await?),
        Request::ReadLog { id, kind, filename } => {
            let path = Path::new(&filename);
            if path.file_name() != Some(path.as_os_str()) || filename.contains(['/', '\\']) {
                return Err("Неприпустима назва файлу логу.".into());
            }
            let text = logs::get_output_by_filename(&id, kind, &filename).await?.into_inner();
            json!(diagnostics::redact_secrets(&text))
        }
        Request::ClearLogs { id } => {
            require_stopped(&id).await?;
            logs::delete_logs(&id).await?;
            Value::Null
        }
        Request::Content { id, include_pack } => {
            instance::sync_content_files(&id).await?;
            let mut items = instance::get_content_items(&id, None).await?;
            let linked = if include_pack {
                Box::pin(instance::get_linked_modpack_content(&id, None)).await?
            } else {
                Vec::new()
            };
            for mut item in linked {
                let installed = items.iter_mut().find(|installed| installed.id == item.id
                    || installed.project.as_ref().zip(item.project.as_ref()).is_some_and(|(a, b)| a.id == b.id)
                    && installed.version.as_ref().zip(item.version.as_ref()).is_some_and(|(a, b)| a.id == b.id));
                if let Some(installed) = installed {
                    installed.source_kind = item.source_kind.or(installed.source_kind);
                } else {
                    item.locked = true;
                    item.file_path.clear();
                    items.push(item);
                }
            }
            items.sort_by_cached_key(|item| item.file_name.to_lowercase());
            // Обов'язкові залежності відомі лише для файлів із Modrinth. Без мережі їх може не бути.
            let version_ids: Vec<&str> = items.iter()
                .filter_map(|item| item.version.as_ref().map(|version| version.id.as_str()))
                .collect();
            let mut requires: HashMap<String, Vec<String>> = theseus::cache::get_version_many(&version_ids, None)
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|version| {
                    let projects = version.dependencies.into_iter()
                        .filter(|dependency| matches!(dependency.dependency_type, theseus::data::DependencyType::Required))
                        .filter_map(|dependency| dependency.project_id)
                        .collect();
                    (version.id, projects)
                })
                .collect();
            json!(items.into_iter().map(|item| {
                let pack_default = is_pack_default(&item);
                let can_choose_version = item.project_type == theseus::data::ProjectType::Mod
                    && item.project.is_some() && !item.locked && item.synced_pack.is_none();
                let project_id = item.project.as_ref().map(|project| project.id.clone());
                let icon = item.project.as_ref().and_then(|project| project.icon_url.clone());
                let icon_path = item.embedded_metadata.as_ref().and_then(|meta| meta.icon_path.clone());
                let requires = item.version.as_ref()
                    .and_then(|version| requires.remove(&version.id))
                    .unwrap_or_default();
                let name = item.project.map(|project| project.title)
                    .or_else(|| item.embedded_metadata.as_ref().and_then(|meta| meta.name.clone()))
                    .unwrap_or_else(|| item.file_name.clone());
                let version = item.version.map(|version| version.version_number)
                    .or_else(|| item.embedded_metadata.and_then(|meta| meta.version));
                json!({
                    "entry_id": item.id,
                    "path": item.file_path,
                    "name": name,
                    "file": item.file_name,
                    "version": version,
                    "enabled": item.enabled,
                    "locked": item.locked,
                    "has_update": item.has_update,
                    "synced": item.synced_pack.is_some(),
                    "pack_default": pack_default,
                    "kind": item.project_type,
                    "can_choose_version": can_choose_version,
                    "project_id": project_id,
                    "icon": icon,
                    "icon_path": icon_path,
                    "requires": requires,
                })
            }).collect::<Vec<_>>())
        }
        Request::AddMod { id, path } => {
            require_stopped(&id).await?;
            if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("jar")) {
                return Err("Виберіть файл мода .jar.".into());
            }
            instance::add_project_from_path(&id, &path, Some(theseus::data::ProjectType::Mod)).await?;
            Value::Null
        }
        Request::AddContent { id, path, kind } => {
            require_stopped(&id).await?;
            let expected_ext = match kind {
                theseus::data::ProjectType::Mod => "jar",
                theseus::data::ProjectType::ResourcePack
                | theseus::data::ProjectType::ShaderPack
                | theseus::data::ProjectType::DataPack => "zip",
            };
            if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case(expected_ext)) {
                return Err(format!("Виберіть файл .{expected_ext}.").into());
            }
            instance::add_project_from_path(&id, &path, Some(kind)).await?;
            Value::Null
        }
        Request::SetContentEnabled { id, path, action } => {
            require_stopped(&id).await?;
            instance::toggle_disable_project(&id, &path, Some(matches!(action, ContentAction::Enable))).await?;
            Value::Null
        }
        Request::RemoveContent { id, path } => {
            require_stopped(&id).await?;
            instance::remove_project(&id, &path).await?;
            Value::Null
        }
        Request::Worlds { id } => json!(
            worlds::get_instance_worlds(&id).await?.into_iter()
                .filter(|world| matches!(&world.details, worlds::WorldDetails::Singleplayer { .. }))
                .map(|world| json!({
                    "id": world.world_id(),
                    "name": world.name,
                    "last_played": world.last_played.map(local_date),
                }))
                .collect::<Vec<_>>()
        ),
        Request::Servers { id } => json!(worlds::get_instance_worlds(&id).await?
            .into_iter().filter_map(|world| {
                let worlds::WorldDetails::Server { server_id, address, source, .. } = world.details else { return None; };
                Some(json!({
                    "id": server_id, "name": world.name, "address": address,
                    "editable": matches!(source, instance::ServerSource::UserSynced | instance::ServerSource::LocalDesynced),
                }))
            }).collect::<Vec<_>>()),
        Request::SaveServer { id, server, name, address } => {
            require_stopped(&id).await?;
            let (name, address) = (name.trim().to_owned(), address.trim().to_owned());
            if name.is_empty() { return Err("Введіть назву сервера.".into()); }
            theseus::server_address::parse_server_address(&address)?;
            if let Some(server) = server {
                let (index, _, status) = find_server(&id, &server, true).await?;
                worlds::edit_server_in_instance(&id, index, name, address, status).await?;
            } else {
                worlds::add_server_to_instance(&id, name, address, worlds::ServerPackStatus::Prompt, None, None).await?;
            }
            Value::Null
        }
        Request::RemoveServer { id, server } => {
            require_stopped(&id).await?;
            let (index, _, _) = find_server(&id, &server, true).await?;
            worlds::remove_server_from_instance(&id, index).await?;
            Value::Null
        }
        Request::JoinServer { id, server } => {
            let (_, address, _) = find_server(&id, &server, false).await?;
            launch_game(&id, Some(horizon::QuickPlay::Server(address))).await?;
            Value::Null
        }
        Request::JoinServerAddress { id, address } => {
            let address = address.trim().to_owned();
            theseus::server_address::parse_server_address(&address)?;
            launch_game(&id, Some(horizon::QuickPlay::Server(address))).await?;
            Value::Null
        }
        Request::OpenWorld { id, world } => {
            let world = local_world(&id, &world).await?;
            launch_game(&id, Some(horizon::QuickPlay::World(world.world_id().to_owned()))).await?;
            Value::Null
        }
        Request::BackupWorld { id, world } => {
            let lock = instance_lock(&id).await;
            let _guard = lock.lock().await;
            require_stopped(&id).await?;
            let world = local_world(&id, &world).await?;
            let directory = instance::get_full_path(&id).await?;
            json!(worlds::backup_world(&directory, world.world_id()).await?)
        }
        Request::Queue => {
            let jobs: Vec<_> = install::list_jobs(true)
                .await?
                .iter()
                .map(job_json)
                .collect();
            json!(jobs)
        }
        Request::Import { path } => json!(
            install::create_modpack_instance(
                theseus::pack::install_from::CreatePackLocation::FromFile {
                    path
                },
                None
            )
            .await?
        ),
        Request::Job { id, action } => json!(match action {
            JobAction::Pause => install::pause_job(id).await?,
            JobAction::Resume => install::resume_job(id).await?,
            JobAction::Cancel => install::cancel_job(id).await?,
            JobAction::Retry => install::retry_job(id).await?,
        }),
        Request::OfflineLogin { name } => {
            let account = minecraft_auth::login_offline(name.trim()).await?;
            minecraft_auth::set_default_user(account.offline_profile.id)
                .await?;
            Value::Null
        }
        Request::BeginLogin => {
            let flow = minecraft_auth::begin_login().await?;
            let url = json!(&flow.auth_request_uri);
            *login.lock().await = Some((Instant::now(), flow));
            url
        }
        Request::FinishLogin { code } => {
            let (started, flow) = login
                .lock()
                .await
                .take()
                .ok_or("No active Microsoft login")?;
            if started.elapsed() > Duration::from_secs(600) {
                return Err("Microsoft login expired".into());
            }
            let account = minecraft_auth::finish_login(&code, flow).await?;
            minecraft_auth::set_default_user(account.offline_profile.id)
                .await?;
            Value::Null
        }
        Request::CancelLogin => {
            *login.lock().await = None;
            Value::Null
        }
    })
}

fn job_json(job: &install::InstallJobSnapshot) -> Value {
    json!({
        "job_id": job.job_id,
        "instance_id": job.instance_id,
        "status": job.status,
        "phase": job.phase,
        "paused": job.paused,
        "can_pause": job.can_pause,
        "can_cancel": job.can_cancel,
        "progress": job.progress.as_ref().filter(|progress| progress.total > 0)
            .map(|progress| (progress.current as f64 / progress.total as f64).min(1.0)),
        "error": job.error.as_ref().map(|error| error.message.clone()),
    })
}

async fn read_bounded_line_async<R: tokio::io::AsyncBufRead + Unpin>(
    reader: &mut R,
    max_bytes: usize,
) -> io::Result<Option<String>> {
    let mut buf = Vec::new();
    let read = reader
        .take((max_bytes + 1) as u64)
        .read_until(b'\n', &mut buf)
        .await?;
    if read == 0 {
        return Ok(None);
    }
    if buf.len() > max_bytes {
        if !buf.ends_with(b"\n") {
            let mut discard = Vec::new();
            loop {
                discard.clear();
                let n = reader
                    .take(64 * 1024)
                    .read_until(b'\n', &mut discard)
                    .await?;
                if n == 0 || discard.ends_with(b"\n") {
                    break;
                }
            }
        }
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "IPC request line exceeds 8 MiB limit",
        ));
    }
    while matches!(buf.last(), Some(b'\n' | b'\r')) {
        buf.pop();
    }
    String::from_utf8(buf)
        .map(Some)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

async fn serve_session<R, W>(
    reader: R,
    mut writer: W,
    event_state: &EventState,
    login: Arc<tokio::sync::Mutex<PendingLogin>>,
    shutting_down: Arc<AtomicBool>,
) -> Result<()>
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
    W: tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<Value>(1024);
    if out_tx.send(json!({ "protocol": 2 })).await.is_err() {
        return Ok(());
    }

    let writer_task = tokio::spawn(async move {
        while let Some(value) = out_rx.recv().await {
            let mut line = match serde_json::to_string(&value) {
                Ok(text) => text,
                Err(_) => continue,
            };
            line.push('\n');
            if writer.write_all(line.as_bytes()).await.is_err() {
                break;
            }
            if writer.flush().await.is_err() {
                break;
            }
        }
    });

    let event_tx = out_tx.clone();
    let mut events = event_state.subscribe();
    let mut horizon_events = horizon::subscribe();
    let forwarder = tokio::spawn(async move {
        let mut log_throttles: HashMap<String, Instant> = HashMap::new();
        let mut pending_logs: HashSet<String> = HashSet::new();
        let mut flush_tick = tokio::time::interval(Duration::from_millis(150));
        flush_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                res = events.recv() => {
                    let (is_log, payload) = match res {
                        Ok(AppEvent::InstallJob(snapshot)) => {
                            (false, Some(json!({ "event": "job", "job": job_json(&snapshot) })))
                        }
                        Ok(AppEvent::Process(process)) => (false, Some(json!({
                            "event": "process",
                            "instance_id": process.instance_id,
                            "kind": process.event,
                        }))),
                        Ok(AppEvent::Instance(instance)) => (false, Some(json!({
                            "event": "instance",
                            "instance_id": instance.instance_id,
                        }))),
                        Ok(AppEvent::InstanceGroupsChanged(_)) => {
                            (false, Some(json!({ "event": "instance", "instance_id": "" })))
                        }
                        Ok(AppEvent::Log(log)) => {
                            let now = Instant::now();
                            if log_throttles.len() > 256 {
                                log_throttles.retain(|_, last| {
                                    now.duration_since(*last) < Duration::from_secs(60)
                                });
                            }
                            let allow = log_throttles
                                .get(&log.instance_id)
                                .is_none_or(|last| now.duration_since(*last) >= Duration::from_millis(150));
                            if allow {
                                log_throttles.insert(log.instance_id.clone(), now);
                                pending_logs.remove(&log.instance_id);
                                (true, Some(json!({
                                    "event": "log",
                                    "instance_id": log.instance_id,
                                })))
                            } else {
                                pending_logs.insert(log.instance_id);
                                (true, None)
                            }
                        }
                        Ok(_) => (false, None),
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            (false, Some(json!({ "event": "instance", "instance_id": "" })))
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    };
                    if let Some(value) = payload {
                        if is_log {
                            if event_tx.try_send(value).is_err()
                                && event_tx.is_closed()
                            {
                                break;
                            }
                        } else if event_tx.send(value).await.is_err() {
                            break;
                        }
                    }
                }
                res = horizon_events.recv() => {
                    let value = match res {
                        Ok(value) => value,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            json!({ "event": "instance", "instance_id": "" })
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    };
                    if value["event"] == "log" {
                        if event_tx.try_send(value).is_err() && event_tx.is_closed() {
                            break;
                        }
                    } else if event_tx.send(value).await.is_err() {
                        break;
                    }
                }
                _ = flush_tick.tick(), if !pending_logs.is_empty() => {
                    let now = Instant::now();
                    if log_throttles.len() > 256 {
                        log_throttles.retain(|_, last| {
                            now.duration_since(*last) < Duration::from_secs(60)
                        });
                    }
                    for instance_id in pending_logs.drain() {
                        log_throttles.insert(instance_id.clone(), now);
                        if event_tx.try_send(json!({
                            "event": "log",
                            "instance_id": instance_id,
                        })).is_err()
                            && event_tx.is_closed()
                        {
                            return;
                        }
                    }
                }
            }
        }
    });

    const MAX_IPC_LINE_BYTES: usize = 8 * 1024 * 1024;
    let (in_tx, mut in_rx) =
        tokio::sync::mpsc::channel::<io::Result<String>>(256);
    tokio::spawn(async move {
        let mut buf_reader = tokio::io::BufReader::new(reader);
        loop {
            match read_bounded_line_async(&mut buf_reader, MAX_IPC_LINE_BYTES).await {
                Ok(Some(line)) => {
                    if in_tx.send(Ok(line)).await.is_err() {
                        break;
                    }
                }
                Ok(None) => break,
                Err(err) => {
                    let stop = err.kind() != io::ErrorKind::InvalidData;
                    if in_tx.send(Err(err)).await.is_err() || stop {
                        break;
                    }
                }
            }
        }
    });

    let worker_sem = Arc::new(tokio::sync::Semaphore::new(24));
    let mut workers = tokio::task::JoinSet::new();
    let mut active_req_ids: HashMap<tokio::task::Id, Option<u64>> = HashMap::new();

    let handle_worker_exit = |res: std::result::Result<(tokio::task::Id, ()), tokio::task::JoinError>,
                              active_req_ids: &mut HashMap<tokio::task::Id, Option<u64>>,
                              out_tx: &tokio::sync::mpsc::Sender<Value>| {
        match res {
            Ok((task_id, ())) => {
                active_req_ids.remove(&task_id);
                None
            }
            Err(join_err) => {
                let req_id = active_req_ids.remove(&join_err.id()).flatten();
                eprintln!("IPC worker panicked: {join_err}");
                let mut resp = json!({ "error": "Internal worker error" });
                if let Some(id) = req_id
                    && let Some(obj) = resp.as_object_mut()
                {
                    obj.insert("req_id".to_string(), json!(id));
                }
                Some((out_tx.clone(), resp))
            }
        }
    };

    while let Some(line_res) = in_rx.recv().await {
        let line = match line_res {
            Ok(line) => line,
            Err(err) if err.kind() == io::ErrorKind::InvalidData => {
                let _ = out_tx.send(json!({ "error": err.to_string() })).await;
                continue;
            }
            Err(err) => {
                eprintln!("IPC read error: {err}");
                break;
            }
        };
        let Ok(permit) = worker_sem.clone().acquire_owned().await else {
            break;
        };
        let req_id = serde_json::from_str::<Value>(&line)
            .ok()
            .and_then(|v| v.get("req_id").and_then(Value::as_u64));
        let out_tx_worker = out_tx.clone();
        let login = login.clone();
        let shutting_down = shutting_down.clone();
        let abort_handle = workers.spawn(async move {
            let _permit = permit;
            let mut id = None;
            let result = match serde_json::from_str::<Value>(&line) {
                Ok(mut raw) => {
                    id = raw
                        .as_object_mut()
                        .and_then(|object| object.remove("req_id"))
                        .and_then(|value| value.as_u64());
                    match serde_json::from_value::<Request>(raw) {
                        Ok(request) => {
                            Box::pin(handle(request, &login, &shutting_down)).await
                        }
                        Err(error) => Err(error.into()),
                    }
                }
                Err(error) => Err(error.into()),
            };
            let mut response = match result {
                Ok(value) => json!({ "ok": value }),
                Err(error) => json!({ "error": error.to_string() }),
            };
            if let Some(id) = id
                && let Some(object) = response.as_object_mut()
            {
                object.insert("req_id".to_string(), json!(id));
            }
            let _ = out_tx_worker.send(response).await;
        });
        active_req_ids.insert(abort_handle.id(), req_id);
        while let Some(res) = workers.try_join_next_with_id() {
            if let Some((tx, resp)) = handle_worker_exit(res, &mut active_req_ids, &out_tx) {
                let _ = tx.send(resp).await;
            }
        }
    }

    while let Some(res) = workers.join_next_with_id().await {
        if let Some((tx, resp)) = handle_worker_exit(res, &mut active_req_ids, &out_tx) {
            let _ = tx.send(resp).await;
        }
    }
    forwarder.abort();
    drop(out_tx);
    let _ = writer_task.await;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let identifier = "com.gradient.launcher.native";
    let directory =
        theseus::data::DirectoryInfo::initial_settings_dir_path(identifier)
            .ok_or("Gradient data directory is unavailable")?;
    std::fs::create_dir_all(&directory)?;
    let endpoint = ipc::IpcEndpoint::for_directory(&directory);
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join("gradient-native.lock"))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            if ipc::try_proxy_to_running(&endpoint).await? {
                return Ok(());
            }
            return Err("Інший процес Gradient Core уже працює (ймовірно, запущено Minecraft або активне встановлення). Закрийте гру або дочекайтеся завершення і спробуйте знову.".into());
        }
        Err(std::fs::TryLockError::Error(err)) => return Err(err.into()),
    }

    let event_state = Arc::new(EventState::init().await?);
    State::init(identifier.to_owned()).await?;

    let login = Arc::new(tokio::sync::Mutex::new(None));
    let shutting_down = Arc::new(AtomicBool::new(false));
    let active_sessions = Arc::new(AtomicUsize::new(0));

    {
        let event_state = event_state.clone();
        let login = login.clone();
        let shutting_down_srv = shutting_down.clone();
        let active_sessions = active_sessions.clone();
        if let Err(err) = ipc::spawn_ipc_server(endpoint.clone(), shutting_down.clone(), move |stream| {
            let event_state = event_state.clone();
            let login = login.clone();
            let shutting_down = shutting_down_srv.clone();
            let active_sessions = active_sessions.clone();
            active_sessions.fetch_add(1, Ordering::AcqRel);
            tokio::spawn(async move {
                let (reader, writer) = tokio::io::split(stream);
                let _ = serve_session(reader, writer, &event_state, login, shutting_down).await;
                active_sessions.fetch_sub(1, Ordering::AcqRel);
            });
        }) {
            eprintln!("Failed to start Core IPC reconnect server: {err}");
        }
    }

    serve_session(
        tokio::io::stdin(),
        tokio::io::stdout(),
        &event_state,
        login,
        shutting_down.clone(),
    )
    .await?;

    // Keep game output, active installations, and reconnected UI sessions alive after the initial UI closes.
    loop {
        let installs_running =
            install::list_jobs(false).await?.iter().any(|job| {
                !job.paused
                    && matches!(
                        job.status,
                        install::InstallJobStatus::Queued
                            | install::InstallJobStatus::Running
                    )
            });
        let has_sessions = active_sessions.load(Ordering::Acquire) > 0;
        if !has_sessions
            && !installs_running
            && process::get_all().await?.is_empty()
            && !horizon::any_running().await
        {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    shutting_down.store(true, Ordering::Release);
    endpoint.cleanup();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loader_versions_match_the_requested_game_version() {
        let loader = |id: &str| json!({ "id": id, "url": "", "stable": true });
        // Fabric: спільний список у записі-заповнювачі.
        let fabric = serde_json::from_value(json!({ "gameVersions": [
            { "id": "${modrinth.gameVersion}", "stable": true, "loaders": [loader("0.20.1")] },
            { "id": "1.21", "stable": true, "loaders": [] },
        ] })).unwrap();
        assert_eq!(loader_version_ids(&fabric, "1.21"), ["0.20.1"]);
        assert!(loader_version_ids(&fabric, "1.2.5").is_empty());

        // Forge: власний список або група версій.
        let forge = serde_json::from_value(json!({
            "gameVersions": [
                { "id": "1.20.1", "stable": true, "loaders": [loader("47.4.0")] },
                { "id": "1.21", "stable": true, "versionGroup": "g", "loaders": [] },
            ],
            "versionGroups": [{ "id": "g", "loaders": [loader("51.0.0")] }],
        })).unwrap();
        assert_eq!(loader_version_ids(&forge, "1.20.1"), ["47.4.0"]);
        assert_eq!(loader_version_ids(&forge, "1.21"), ["51.0.0"]);
        assert!(loader_version_ids(&forge, "99.9").is_empty());
    }

    #[test]
    fn jvm_args_roundtrip_preserves_spaces_and_quotes() {
        let input = r#"-Xmx4G -Dpath="C:\Program Files\My Mod\data" -Dsingle='hello world' -Dplain"#;
        let parsed = parse_jvm_args(input).expect("parse should succeed");
        assert_eq!(
            parsed,
            vec![
                "-Xmx4G",
                r"-Dpath=C:\Program Files\My Mod\data",
                "-Dsingle=hello world",
                "-Dplain",
            ]
        );
        let formatted = format_jvm_args(&parsed);
        let reparsed = parse_jvm_args(&formatted).expect("reparse should succeed");
        assert_eq!(reparsed, parsed);
    }

    #[test]
    fn jvm_args_rejects_unclosed_quote() {
        assert!(parse_jvm_args(r#"-Xmx2G -Dbad="unclosed"#).is_err());
    }
}
