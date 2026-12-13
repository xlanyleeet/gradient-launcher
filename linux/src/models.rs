use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    pub version: String,
    pub loader: String,
    #[serde(default)]
    pub last_played: Option<String>,
    #[serde(default)]
    pub play_seconds: Option<u64>,
    #[serde(default)]
    pub running: bool,
    #[serde(default)]
    pub quarantined: bool,
    #[serde(default)]
    pub is_modpack: Option<bool>,
    #[serde(default)]
    pub group_ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct QuickPlayItem {
    pub id: String,
    pub profile: String,
    pub name: String,
    #[serde(default)]
    pub server: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Account {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub selected: bool,
    #[serde(default)]
    pub avatar_png: Option<String>,
    #[serde(default)]
    pub needs_reauth: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InstallJob {
    pub job_id: Uuid,
    #[serde(default)]
    pub instance_id: Option<String>,
    pub status: String,
    #[serde(default)]
    pub phase: Option<String>,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub can_pause: bool,
    #[serde(default)]
    pub can_cancel: bool,
    #[serde(default)]
    pub progress: Option<f64>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ContentItem {
    #[serde(default)]
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub has_update: bool,
    #[serde(default)]
    pub pack_default: bool,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub can_choose_version: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WorldEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub last_played: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServerEntry {
    pub id: String,
    pub name: String,
    pub address: String,
    #[serde(default)]
    pub editable: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServerPing {
    #[serde(default)]
    pub motd: Option<String>,
    #[serde(default)]
    pub online: Option<u32>,
    #[serde(default)]
    pub max: Option<u32>,
    #[serde(default)]
    pub ping: Option<i64>,
    #[serde(default)]
    pub version: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LaunchSettings {
    pub memory_mib: u32,
    pub fullscreen: bool,
    pub width: u16,
    pub height: u16,
    #[serde(default)]
    pub arguments: Vec<String>,
    #[serde(default)]
    pub discord_rpc: Option<bool>,
    #[serde(default)]
    pub system_memory_mib: Option<u32>,
    #[serde(default)]
    pub recommended_memory_mib: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct JavaRuntime {
    pub path: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub architecture: String,
    #[serde(default)]
    pub parsed_version: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NetworkStatus {
    pub online: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DiscoverHit {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub downloads: Option<u64>,
    #[serde(default)]
    pub categories: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DiscoverResponse {
    #[serde(default)]
    pub hits: Vec<DiscoverHit>,
    #[serde(default)]
    pub next_offset: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DiscoverVersion {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub game_versions: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CrashAnalysis {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub details: Option<String>,
    #[serde(default)]
    pub recommendations: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateAllResult {
    #[serde(default)]
    pub updated: u32,
    #[serde(default)]
    pub failed: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AvailableUpdate {
    pub version: String,
    pub download_url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateCheck {
    #[serde(default)]
    pub installed: String,
    #[serde(default)]
    pub available: Option<AvailableUpdate>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WhatsNewInfo {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DiscoverProjectDetail {
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub downloads: Option<u64>,
    #[serde(default)]
    pub updated: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub gallery: Option<String>,
    #[serde(default)]
    pub gallery_images: Vec<String>,
    #[serde(default)]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PreferencesHooks {
    #[serde(default)]
    pub pre_launch: Option<String>,
    #[serde(default)]
    pub wrapper: Option<String>,
    #[serde(default)]
    pub post_exit: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PreferencesValues {
    #[serde(default)]
    pub compact_instance_cards: bool,
    #[serde(default)]
    pub show_play_time: bool,
    #[serde(default)]
    pub show_jump_in: bool,
    #[serde(default)]
    pub hide_installed_modpacks: bool,
    #[serde(default)]
    pub show_worlds_tab_in_instances: bool,
    #[serde(default)]
    pub show_files_tab_in_instances: bool,
    #[serde(default)]
    pub show_screenshots_tab_in_instances: bool,
    #[serde(default)]
    pub show_skin_selector_in_sidebar: bool,
    #[serde(default)]
    pub hide_on_process_start: bool,
    #[serde(default)]
    pub refocus_on_game_close: bool,
    #[serde(default)]
    pub warn_on_unknown_modpacks: bool,
    #[serde(default)]
    pub always_show_copy_details: bool,
    #[serde(default)]
    pub max_concurrent_downloads: usize,
    #[serde(default)]
    pub max_concurrent_writes: usize,
    #[serde(default)]
    pub custom_env_vars: Vec<(String, String)>,
    pub hooks: PreferencesHooks,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UploadLogResponse {
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProcessMemoryInfo {
    #[serde(default)]
    pub used_mib: Option<u64>,
    #[serde(default)]
    pub max_mib: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProfileSizeInfo {
    #[serde(default)]
    pub bytes: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProfileFileEntry {
    pub name: String,
    pub path: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(rename = "readOnly", default)]
    pub read_only: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScreenshotEntry {
    pub filename: String,
    pub path: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProfileLaunchSettings {
    #[serde(default)]
    pub memory: Option<String>,
    #[serde(default)]
    pub java: Option<String>,
    #[serde(default)]
    pub arguments: Option<String>,
    #[serde(default)]
    pub width: Option<String>,
    #[serde(default)]
    pub height: Option<String>,
    #[serde(default)]
    pub fullscreen: Option<String>,
    #[serde(default)]
    pub game_version: Option<String>,
    #[serde(default)]
    pub loader: Option<String>,
    #[serde(default)]
    pub loader_version: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProfileGroup {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub selected: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExportCandidate {
    pub path: String,
    #[serde(default)]
    pub disabled: bool,
    #[serde(rename = "defaultSelected", default)]
    pub default_selected: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModpackVersionOption {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub game_versions: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModpackVersionsResponse {
    #[serde(default)]
    pub current_id: Option<String>,
    #[serde(default)]
    pub options: Vec<ModpackVersionOption>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InstalledModVersionsResponse {
    #[serde(default)]
    pub current_id: Option<String>,
    #[serde(default)]
    pub options: Vec<ModpackVersionOption>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LogHistoryEntry {
    pub filename: String,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub age: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SkinPreview {
    #[serde(default)]
    pub preview: Option<String>,
    #[serde(default)]
    pub texture: Option<String>,
    #[serde(default)]
    pub variant: Option<String>,
    #[serde(default)]
    pub player_name: Option<String>,
    #[serde(default)]
    pub cape_texture: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SkinEntry {
    pub texture_key: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub section: Option<String>,
    #[serde(default)]
    pub variant: Option<String>,
    #[serde(default)]
    pub cape_id: Option<Uuid>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub is_equipped: bool,
    #[serde(default)]
    pub preview: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CapeEntry {
    pub id: Uuid,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub is_equipped: bool,
    #[serde(default)]
    pub preview: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SkinLibraryResponse {
    #[serde(default)]
    pub online: bool,
    #[serde(default)]
    pub skins: Vec<SkinEntry>,
    #[serde(default)]
    pub capes: Vec<CapeEntry>,
}

#[derive(Debug, Clone)]
pub enum CoreEvent {
    Job(InstallJob),
    Process { instance_id: String, kind: String },
    Instance { instance_id: String },
    Log { instance_id: String },
    CoreExited(String),
    CoreLocked(String),
}
