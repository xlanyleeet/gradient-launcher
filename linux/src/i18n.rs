use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

const STRINGS_JSON: &str =
    include_str!("../../swiftui/Sources/Gradient/Resources/InterfaceStrings.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
struct UiConfig {
    #[serde(default = "default_lang")]
    language: String,
    #[serde(default = "default_theme")]
    theme: String,
    #[serde(default)]
    dismissed_update_version: Option<String>,
}

fn default_lang() -> String {
    "uk".to_owned()
}

fn default_theme() -> String {
    "system".to_owned()
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            language: default_lang(),
            theme: default_theme(),
            dismissed_update_version: None,
        }
    }
}

#[derive(Deserialize)]
struct StringsFile {
    #[serde(default)]
    english: HashMap<String, String>,
}

static ENGLISH_MAP: OnceLock<HashMap<String, String>> = OnceLock::new();
static CONFIG: OnceLock<Mutex<UiConfig>> = OnceLock::new();

fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("gradient-native").join("linux-ui.json"))
}

fn load_config() -> UiConfig {
    let Some(path) = config_path() else {
        return UiConfig::default();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<UiConfig>(&raw).ok())
        .unwrap_or_default()
}

fn save_config(cfg: &UiConfig) {
    let Some(path) = config_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let _ = std::fs::write(path, json);
    }
}

fn config_state() -> &'static Mutex<UiConfig> {
    CONFIG.get_or_init(|| Mutex::new(load_config()))
}

fn english_map() -> &'static HashMap<String, String> {
    ENGLISH_MAP.get_or_init(|| {
        serde_json::from_str::<StringsFile>(STRINGS_JSON)
            .map(|f| f.english)
            .unwrap_or_default()
    })
}

pub fn tr(key: &str) -> String {
    let lang = current_language();
    if lang == "en" {
        if let Some(val) = english_map().get(key) {
            return val.clone();
        }
    }
    key.to_owned()
}

pub fn current_language() -> String {
    config_state()
        .lock()
        .map(|g| g.language.clone())
        .unwrap_or_else(|_| "uk".to_owned())
}

pub fn set_language(lang: &str) {
    if let Ok(mut guard) = config_state().lock() {
        guard.language = if lang == "en" { "en" } else { "uk" }.to_owned();
        save_config(&guard);
    }
}

pub fn saved_theme() -> String {
    config_state()
        .lock()
        .map(|g| g.theme.clone())
        .unwrap_or_else(|_| "system".to_owned())
}

pub fn set_saved_theme(theme: &str) {
    if let Ok(mut guard) = config_state().lock() {
        guard.theme = match theme {
            "light" | "dark" => theme,
            _ => "system",
        }
        .to_owned();
        save_config(&guard);
    }
}

pub fn dismissed_update_version() -> Option<String> {
    config_state()
        .lock()
        .ok()
        .and_then(|g| g.dismissed_update_version.clone())
}

pub fn set_dismissed_update_version(version: &str) {
    if let Ok(mut guard) = config_state().lock() {
        guard.dismissed_update_version = Some(version.to_owned());
        save_config(&guard);
    }
}
