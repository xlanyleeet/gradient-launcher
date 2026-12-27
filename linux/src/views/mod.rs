pub mod accounts;
pub mod command_palette;
pub mod discover;
pub mod library;
pub mod profile;
pub mod queue;
pub mod settings;
pub mod skins;
pub mod transfer;
pub mod whats_new;

use std::cell::RefCell;
use std::rc::Rc;

use base64::{Engine, engine::general_purpose::STANDARD};
use gtk4::{gdk, gio, glib};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::core_client::CoreClient;
use serde_json::json;

use crate::i18n::{tr, tr_args};
use crate::models::{PreferencesValues, Profile};

#[derive(Clone)]
pub struct AppContext {
    pub core: CoreClient,
    pub window: adw::ApplicationWindow,
    pub toast_overlay: adw::ToastOverlay,
    /// Модальне вікно налаштувань: поки воно відкрите, сповіщення показуємо в ньому,
    /// бо головне вікно за ним не видно.
    pub toast_window: glib::WeakRef<adw::PreferencesWindow>,
    pub profiles: Rc<RefCell<Vec<Profile>>>,
    pub on_open_profile: Rc<RefCell<Option<Box<dyn Fn(Profile)>>>>,
    pub on_back_library: Rc<RefCell<Option<Box<dyn Fn()>>>>,
    pub on_refresh_library: Rc<RefCell<Option<Box<dyn Fn()>>>>,
    /// Викликається, коли бібліотека отримала свіжий список профілів.
    pub on_profiles_loaded: Rc<RefCell<Option<Box<dyn Fn(&[Profile])>>>>,
    pub on_refresh_accounts: Rc<RefCell<Option<Box<dyn Fn()>>>>,
    pub on_open_queue: Rc<RefCell<Option<Box<dyn Fn()>>>>,
    pub on_open_skins: Rc<RefCell<Option<Box<dyn Fn()>>>>,
    pub on_open_discover: Rc<RefCell<Option<Box<dyn Fn()>>>>,
    pub on_preferences_changed: Rc<RefCell<Option<Box<dyn Fn(PreferencesValues)>>>>,
    pub on_language_changed: Rc<RefCell<Option<Box<dyn Fn()>>>>,
}

impl AppContext {
    pub fn show_toast(&self, message: &str) {
        let toast = adw::Toast::builder()
            .use_markup(false)
            .title(message)
            .timeout(4)
            .build();
        self.present_toast(toast);
    }

    /// Помилка: довше на екрані, а повний текст можна відкрити й скопіювати.
    pub fn show_error(&self, message: &str) {
        let toast = adw::Toast::builder()
            .use_markup(false)
            .title(message)
            .timeout(12)
            .priority(adw::ToastPriority::High)
            .button_label(tr("Докладніше"))
            .build();
        let ctx = self.clone();
        let text = message.to_owned();
        toast.connect_button_clicked(move |_| ctx.show_error_details(&text));
        self.present_toast(toast);
    }

    fn show_error_details(&self, message: &str) {
        let parent = self
            .settings_window()
            .map(|win| win.upcast::<gtk4::Window>())
            .unwrap_or_else(|| self.window.clone().upcast());
        let dialog = adw::MessageDialog::new(Some(&parent), Some(&tr("Помилка")), Some(message));
        dialog.add_response("copy", &tr("Копіювати"));
        dialog.add_response("close", &tr("Закрити"));
        dialog.set_default_response(Some("close"));
        dialog.set_close_response("close");
        let text = message.to_owned();
        dialog.connect_response(None, move |_, response| {
            if response == "copy" {
                if let Some(display) = gdk::Display::default() {
                    display.clipboard().set_text(&text);
                }
            }
        });
        dialog.present();
    }

    fn settings_window(&self) -> Option<adw::PreferencesWindow> {
        self.toast_window.upgrade().filter(|win| win.is_visible())
    }

    fn present_toast(&self, toast: adw::Toast) {
        match self.settings_window() {
            Some(win) => win.add_toast(toast),
            None => self.toast_overlay.add_toast(toast),
        }
    }

    pub fn open_folder(&self, profile_id: &str) {
        let ctx = self.clone();
        let id = profile_id.to_owned();
        glib::spawn_future_local(async move {
            match ctx
                .core
                .call::<String>(json!({ "method": "profile_folder", "id": id }))
                .await
            {
                Ok(path) => {
                    let uri = gio::File::for_path(&path).uri();
                    gtk4::UriLauncher::new(&uri).launch(
                        Some(&ctx.window),
                        gio::Cancellable::NONE,
                        |_| {},
                    );
                }
                Err(err) => ctx.show_error(&err),
            }
        });
    }

    pub fn duplicate_profile(&self, profile_id: &str) {
        let ctx = self.clone();
        let id = profile_id.to_owned();
        glib::spawn_future_local(async move {
            match ctx
                .core
                .call::<serde_json::Value>(json!({ "method": "duplicate_profile", "id": id }))
                .await
            {
                Ok(_) => {
                    ctx.show_toast(&tr("Профіль дубльовано."));
                    ctx.refresh_library();
                }
                Err(err) => ctx.show_error(&err),
            }
        });
    }

    pub fn confirm_remove_profile(&self, profile: &Profile) {
        let ctx = self.clone();
        let id = profile.id.clone();
        confirm_dialog(
            &self.window,
            &tr("Видалити профіль?"),
            &tr_args("Профіль «{0}» та всі його файли буде видалено.", &[&profile.name]),
            &tr("Видалити"),
            true,
            move || {
                let ctx = ctx.clone();
                let id = id.clone();
                glib::spawn_future_local(async move {
                    match ctx
                        .core
                        .call::<serde_json::Value>(json!({ "method": "remove_profile", "id": id }))
                        .await
                    {
                        Ok(_) => {
                            ctx.show_toast(&tr("Профіль видалено."));
                            ctx.back_to_library();
                            ctx.refresh_library();
                        }
                        Err(err) => ctx.show_error(&err),
                    }
                });
            },
        );
    }

    pub fn open_profile(&self, profile: Profile) {
        if let Some(cb) = self.on_open_profile.borrow().as_ref() {
            cb(profile);
        }
    }

    pub fn back_to_library(&self) {
        if let Some(cb) = self.on_back_library.borrow().as_ref() {
            cb();
        }
    }

    pub fn refresh_library(&self) {
        if let Some(cb) = self.on_refresh_library.borrow().as_ref() {
            cb();
        }
    }

    pub fn profiles_loaded(&self, profiles: &[Profile]) {
        if let Some(cb) = self.on_profiles_loaded.borrow().as_ref() {
            cb(profiles);
        }
    }

    pub fn refresh_accounts(&self) {
        if let Some(cb) = self.on_refresh_accounts.borrow().as_ref() {
            cb();
        }
    }

    pub fn open_queue(&self) {
        if let Some(cb) = self.on_open_queue.borrow().as_ref() {
            cb();
        }
    }

    pub fn open_skins(&self) {
        if let Some(cb) = self.on_open_skins.borrow().as_ref() {
            cb();
        }
    }

    pub fn open_discover(&self) {
        if let Some(cb) = self.on_open_discover.borrow().as_ref() {
            cb();
        }
    }

    pub fn apply_preferences(&self, prefs: PreferencesValues) {
        if let Some(cb) = self.on_preferences_changed.borrow().as_ref() {
            cb(prefs);
        }
    }

    pub fn reload_language(&self) {
        if let Some(cb) = self.on_language_changed.borrow().as_ref() {
            cb();
        }
    }
}

pub fn confirm_dialog(
    parent: &adw::ApplicationWindow,
    heading: &str,
    body: &str,
    confirm_label: &str,
    destructive: bool,
    on_confirm: impl Fn() + 'static,
) {
    let dialog = adw::MessageDialog::new(Some(parent), Some(heading), Some(body));
    dialog.add_response("cancel", &tr("Скасувати"));
    dialog.add_response("confirm", confirm_label);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    if destructive {
        dialog.set_response_appearance("confirm", adw::ResponseAppearance::Destructive);
    } else {
        dialog.set_response_appearance("confirm", adw::ResponseAppearance::Suggested);
    }
    dialog.connect_response(None, move |_, response| {
        if response == "confirm" {
            on_confirm();
        }
    });
    dialog.present();
}

/// Ядро повертає технічний текст англійською: спершу пояснюємо причину, а його показуємо нижче.
pub fn friendly_install_error(error: &str) -> String {
    let error = error.to_lowercase();
    let has = |parts: &[&str]| parts.iter().any(|part| error.contains(part));
    tr(if has(&["os error 112", "os error 28", "no space", "not enough space"]) {
        "На диску недостатньо місця."
    } else if has(&["hash", "checksum"]) {
        "Завантажений файл пошкоджений. Повторіть встановлення."
    } else if has(&["timed out", "timeout", "dns", "connect", "error sending request", "network"]) {
        "Не вдалося з’єднатися із сервером. Перевірте інтернет і повторіть."
    } else if has(&["access is denied", "permission denied", "os error 13"]) {
        "Немає доступу до файлів профілю. Закрийте програми, що їх використовують."
    } else {
        "Не вдалося завершити встановлення."
    })
}

pub fn loader_display_name(loader: &str) -> &str {
    match loader.to_lowercase().as_str() {
        "vanilla" => "Vanilla",
        "fabric" => "Fabric",
        "forge" => "Forge",
        "neoforge" => "NeoForge",
        "quilt" => "Quilt",
        "horizon" => "Horizon (Rust)",
        _ => loader,
    }
}

pub fn texture_from_base64_png(b64: &str) -> Option<gdk::Texture> {
    let bytes = STANDARD.decode(b64.trim()).ok()?;
    let glib_bytes = glib::Bytes::from_owned(bytes);
    gdk::Texture::from_bytes(&glib_bytes).ok()
}

pub fn texture_from_path(path: &str) -> Option<gdk::Texture> {
    if path.trim().is_empty() {
        return None;
    }
    gdk::Texture::from_filename(path).ok()
}

fn days_from_civil(y: i32, m: i32, d: i32) -> i32 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn format_relative_date(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "—".to_owned();
    }
    let slice = trimmed.get(..10).unwrap_or(trimmed);
    let mut parts = slice.split('-');
    let (Some(ys), Some(ms), Some(ds)) = (parts.next(), parts.next(), parts.next()) else {
        return trimmed.to_owned();
    };
    let (Ok(y), Ok(m), Ok(d)) = (ys.parse::<i32>(), ms.parse::<i32>(), ds.parse::<i32>()) else {
        return trimmed.to_owned();
    };
    let Ok(now) = glib::DateTime::now_local() else {
        return trimmed.to_owned();
    };
    let days = days_from_civil(now.year(), now.month(), now.day_of_month()) - days_from_civil(y, m, d);
    if days <= 0 {
        return tr("Сьогодні");
    }
    if days == 1 {
        return tr("Вчора");
    }
    if days == 2 {
        return tr("Позавчора");
    }
    if days < 7 {
        return if days <= 4 {
            format!("{days} {}", tr("дні тому"))
        } else {
            format!("{days} {}", tr("днів тому"))
        };
    }
    if days < 30 {
        let weeks = days / 7;
        return if weeks == 1 {
            tr("Тиждень тому")
        } else {
            format!("{weeks} {}", tr("тижні тому"))
        };
    }
    if days < 365 {
        let months = days / 30;
        if months == 1 {
            return tr("Місяць тому");
        }
        return if (2..=4).contains(&months) {
            format!("{months} {}", tr("місяці тому"))
        } else {
            format!("{months} {}", tr("місяців тому"))
        };
    }
    let years = days / 365;
    if years == 1 {
        return tr("Рік тому");
    }
    let mod10 = years % 10;
    let mod100 = years % 100;
    if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
        format!("{years} {}", tr("роки тому"))
    } else {
        format!("{years} {}", tr("років тому"))
    }
}

pub fn launch_web_url(window: &impl IsA<gtk4::Window>, url: &str) -> Result<(), String> {
    let parsed = url::Url::parse(url.trim())
        .map_err(|_| tr("Некоректне посилання."))?;
    if parsed.scheme() != "https" || parsed.host_str().is_none() {
        return Err(tr("Дозволено лише безпечні HTTPS-посилання."));
    }
    gtk4::UriLauncher::new(parsed.as_str()).launch(
        Some(window.as_ref()),
        gio::Cancellable::NONE,
        |_| {},
    );
    Ok(())
}

pub fn launch_oauth_url(window: &impl IsA<gtk4::Window>, url: &str) -> Result<(), String> {
    let parsed = url::Url::parse(url.trim())
        .map_err(|_| tr("Некоректне посилання авторизації."))?;
    let host = parsed.host_str().unwrap_or_default();
    if parsed.scheme() != "https" || !matches!(host, "login.live.com" | "login.microsoftonline.com")
    {
        return Err(tr("Недовірений домен авторизації Microsoft."));
    }
    gtk4::UriLauncher::new(parsed.as_str()).launch(
        Some(window.as_ref()),
        gio::Cancellable::NONE,
        |_| {},
    );
    Ok(())
}

pub fn attach_escape_close(win: &impl IsA<gtk4::Window>) {
    let key_ctrl = gtk4::EventControllerKey::new();
    let win_weak = win.as_ref().downgrade();
    key_ctrl.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            if let Some(w) = win_weak.upgrade() {
                w.close();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    win.as_ref().add_controller(key_ctrl);
}
