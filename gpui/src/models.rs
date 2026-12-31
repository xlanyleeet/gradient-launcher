//! Відповіді й події ядра: лише ті поля, які показує ця оболонка.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::RenderImage;
use serde::{Deserialize, Deserializer};
use uuid::Uuid;

use crate::pictures;
use crate::text;

#[derive(Debug, Clone, Deserialize)]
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
    pub play_seconds: u64,
    #[serde(default)]
    pub running: bool,
    /// Вікно гри вже закрите, але процес Java ще працює.
    #[serde(default)]
    pub closing: bool,
    #[serde(default)]
    pub quarantined: bool,
    /// Проєкт Modrinth, з якого створено збірку.
    #[serde(default)]
    pub modpack_project_id: Option<String>,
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
    pub can_cancel: bool,
    #[serde(default)]
    pub progress: Option<f32>,
    #[serde(default)]
    pub error: Option<String>,
}

impl InstallJob {
    pub fn is_active(&self) -> bool {
        matches!(self.status.as_str(), "queued" | "running")
    }

    pub fn is_failed(&self) -> bool {
        matches!(self.status.as_str(), "failed" | "interrupted")
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ContentItem {
    #[serde(default)]
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub has_update: bool,
    #[serde(default)]
    pub synced: bool,
    #[serde(default)]
    pub pack_default: bool,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub icon: Option<String>,
    /// Іконка з самого файлу, яку зберегло ядро.
    #[serde(default)]
    pub icon_path: Option<PathBuf>,
    /// Проєкти Modrinth, без яких файл не працює.
    #[serde(default)]
    pub requires: Vec<String>,
}

impl ContentItem {
    /// Ті самі умови, за якими ядро вибирає файли для «Оновити всі».
    pub fn can_update(&self) -> bool {
        self.has_update
            && !self.locked
            && !self.synced
            && !self.pack_default
            && !self.path.is_empty()
    }
}

/// Рядок у результатах пошуку каталогу.
#[derive(Debug, Clone, Deserialize)]
pub struct Hit {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub downloads: u64,
    /// Сторінка на сайті каталогу. Є лише в CurseForge.
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SearchPage {
    pub hits: Vec<Hit>,
    #[serde(default)]
    pub next_offset: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProjectVersion {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub game_versions: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProjectInfo {
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub license_id: String,
    #[serde(default)]
    pub updated: String,
    pub url: String,
    #[serde(default)]
    pub gallery: Option<String>,
    #[serde(default)]
    pub gallery_images: Vec<String>,
    #[serde(default)]
    pub gallery_originals: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateCheck {
    #[serde(default)]
    pub available: Option<Release>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub version: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReleaseNotes {
    pub version: String,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WorldEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub last_played: Option<String>,
}

#[derive(Debug, Clone)]
pub struct World {
    pub entry: WorldEntry,
    /// `icon.png`, який гра зберігає в папці світу.
    pub icon: Option<PathBuf>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProfileSize {
    #[serde(default)]
    pub bytes: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateAllResult {
    #[serde(default)]
    pub updated: u32,
    #[serde(default)]
    pub failed: u32,
    #[serde(default)]
    pub errors: Vec<UpdateFailure>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateFailure {
    pub path: String,
    pub error: String,
}

#[derive(Debug, Clone)]
pub enum CoreEvent {
    Job(InstallJob),
    /// Змінилася збірка або її гра запустилася чи завершилася.
    Instance {
        instance_id: String,
    },
    /// Гра дописала рядки в лог.
    Log {
        instance_id: String,
    },
    CoreExited(String),
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LogFile {
    pub log_type: String,
    pub filename: String,
}

impl LogFile {
    pub fn is_crash(&self) -> bool {
        self.log_type == "CrashReport"
    }

    /// Minecraft пише сюди поточний або останній запуск.
    pub fn is_latest(&self) -> bool {
        self.filename == "latest.log"
    }

    /// Дату беремо з назви: архів логу створюється вже під час наступного запуску.
    pub fn label(&self) -> String {
        if self.is_latest() {
            return "Останній запуск".to_owned();
        }
        if let Some((date, time)) = self
            .filename
            .strip_prefix("crash-")
            .and_then(|name| name.split_once('_'))
            && let [hour, minute, ..] = time.split('.').collect::<Vec<_>>()[..]
        {
            return format!("Збій: {}, {hour}:{minute}", text::day(date));
        }
        if let Some((date, number)) = self
            .filename
            .strip_suffix(".log.gz")
            .and_then(|name| name.rsplit_once('-'))
            && date.len() == 10
        {
            return format!("{}, запуск {number}", text::day(date));
        }
        self.filename.clone()
    }
}

/// Підказка ядра про причину збою.
#[derive(Debug, Clone, Deserialize)]
pub struct CrashReport {
    pub detected: bool,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub suggestion: String,
}

/// Ядро віддає довгі шляхи Windows із префіксом `\\?\`, якого не розуміють Провідник і кошик.
fn plain_path<'de, D: Deserializer<'de>>(source: D) -> Result<PathBuf, D::Error> {
    let path = String::deserialize(source)?;
    let plain = path
        .strip_prefix(r"\\?\")
        .filter(|rest| rest.as_bytes().get(1) == Some(&b':'));
    Ok(plain.unwrap_or(&path).into())
}

#[derive(Clone, Deserialize)]
pub struct Screenshot {
    pub filename: String,
    #[serde(deserialize_with = "plain_path")]
    pub path: PathBuf,
}

/// Спільні налаштування запуску.
#[derive(Clone, Deserialize)]
pub struct LaunchSettings {
    pub memory_mib: u32,
    pub fullscreen: bool,
    pub width: u16,
    pub height: u16,
    #[serde(default)]
    pub arguments: Vec<String>,
    pub discord_rpc: Option<bool>,
    pub system_memory_mib: Option<u32>,
    pub recommended_memory_mib: Option<u32>,
}

/// Власні налаштування збірки; `None` означає спільне.
#[derive(Deserialize)]
pub struct BuildSettings {
    pub memory: Option<String>,
    pub java: Option<String>,
    pub arguments: Option<String>,
    pub width: Option<String>,
    pub height: Option<String>,
    pub fullscreen: Option<String>,
}

#[derive(Deserialize)]
pub struct JavaRuntime {
    pub parsed_version: u32,
    pub version: String,
    pub path: String,
}

#[derive(Deserialize)]
pub struct Locations {
    pub data: String,
    pub backups: String,
}

#[derive(Deserialize)]
#[serde(from = "RawPreview")]
pub struct SkinPreview {
    pub preview: Option<Arc<RenderImage>>,
    pub variant: String,
    /// Чи намальовано у файлі тонкі руки.
    pub slim_arms: bool,
}

#[derive(Deserialize)]
struct RawPreview {
    preview: String,
    texture: String,
    variant: String,
}

impl From<RawPreview> for SkinPreview {
    fn from(raw: RawPreview) -> Self {
        Self {
            preview: pictures::pixel_art(&raw.preview),
            slim_arms: pictures::has_slim_arms(&raw.texture),
            variant: raw.variant,
        }
    }
}

#[derive(Deserialize)]
pub struct SkinLibrary {
    pub online: bool,
    pub skins: Vec<Skin>,
    pub capes: Vec<Cape>,
}

#[derive(Deserialize)]
pub struct Skin {
    pub texture_key: String,
    pub name: Option<String>,
    pub cape_id: Option<Uuid>,
    pub source: String,
    pub is_equipped: bool,
    #[serde(default, deserialize_with = "pixel_art")]
    pub preview: Option<Arc<RenderImage>>,
}

impl Skin {
    pub fn is_default(&self) -> bool {
        self.source == "default"
    }

    /// Скін, який надягли поза лаунчером, ядро видаляти не вміє.
    pub fn is_removable(&self) -> bool {
        self.source == "custom" && !self.is_equipped
    }
}

#[derive(Deserialize)]
pub struct Cape {
    pub id: Uuid,
    pub name: String,
    pub is_equipped: bool,
    #[serde(default, deserialize_with = "pixel_art")]
    pub preview: Option<Arc<RenderImage>>,
}

/// Картинка в base64. Розбирається поза потоком інтерфейсу разом з усією відповіддю.
fn pixel_art<'de, D: Deserializer<'de>>(source: D) -> Result<Option<Arc<RenderImage>>, D::Error> {
    let encoded = Option::<String>::deserialize(source)?;
    Ok(encoded.and_then(|encoded| pictures::pixel_art(&encoded)))
}

#[cfg(test)]
mod tests {
    use super::Screenshot;

    #[test]
    fn long_path_prefix_is_removed() {
        let path = |raw: &str| {
            let value = serde_json::json!({ "filename": "a.png", "path": raw });
            serde_json::from_value::<Screenshot>(value).unwrap().path
        };
        assert_eq!(path(r"\\?\C:\a\b.png"), std::path::Path::new(r"C:\a\b.png"));
        assert_eq!(path("/home/a.png"), std::path::Path::new("/home/a.png"));
        // Мережевий шлях без префікса означав би вже інше місце.
        let network = r"\\?\UNC\server\a.png";
        assert_eq!(path(network), std::path::Path::new(network));
    }
}
