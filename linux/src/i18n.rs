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

#[derive(Default, Deserialize)]
struct StringsFile {
    #[serde(default)]
    english: HashMap<String, String>,
    #[serde(default)]
    install: HashMap<String, String>,
}

static STRINGS: OnceLock<StringsFile> = OnceLock::new();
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

fn strings() -> &'static StringsFile {
    STRINGS.get_or_init(|| serde_json::from_str(STRINGS_JSON).unwrap_or_default())
}

fn english_map() -> &'static HashMap<String, String> {
    &strings().english
}

/// Назва стану чи етапу встановлення; невідомий ключ лишається як є.
pub fn install_label(key: &str) -> String {
    strings()
        .install
        .get(key)
        .map_or_else(|| key.to_owned(), |label| tr(label))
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

/// Перекладає шаблон і підставляє аргументи замість `{0}`, `{1}`…
/// Один прохід: дужки всередині самих значень лишаються як є.
pub fn tr_args(key: &str, args: &[&dyn std::fmt::Display]) -> String {
    fill_template(&tr(key), args)
}

fn fill_template(template: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let (before, tail) = rest.split_at(start);
        out.push_str(before);
        let arg = tail.find('}').and_then(|end| {
            let index: usize = tail[1..end].parse().ok()?;
            Some((args.get(index)?, end))
        });
        if let Some((value, end)) = arg {
            out.push_str(&value.to_string());
            rest = &tail[end + 1..];
        } else {
            out.push('{');
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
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

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Catalog {
        english: HashMap<String, String>,
        install: HashMap<String, String>,
    }

    // Файл спільний для всіх клієнтів: WinUI і SwiftUI чекають обидва розділи на верхньому рівні.
    #[test]
    fn interface_strings_match_the_shape_all_clients_expect() {
        let catalog: Catalog = serde_json::from_str(STRINGS_JSON).unwrap();
        assert_eq!(
            catalog.install.get("queued").map(String::as_str),
            Some("У черзі")
        );
        assert_eq!(
            catalog.english.get("Налаштування").map(String::as_str),
            Some("Settings")
        );
        assert!(!english_map().is_empty());
    }

    #[test]
    fn fills_numbered_placeholders_once() {
        assert_eq!(fill_template("{0}/{1} · {0}", &[&1, &"b"]), "1/b · 1");
        assert_eq!(fill_template("«{0}» {1}", &[&"{1}", &"x"]), "«{1}» x");
        assert_eq!(fill_template("{name} {5}", &[&1]), "{name} {5}");
    }
}
