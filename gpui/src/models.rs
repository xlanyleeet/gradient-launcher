//! Відповіді й події ядра: лише ті поля, які показує ця оболонка.

use std::path::PathBuf;

use serde::Deserialize;
use uuid::Uuid;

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
    #[serde(default)]
    pub quarantined: bool,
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
    CoreExited(String),
}
