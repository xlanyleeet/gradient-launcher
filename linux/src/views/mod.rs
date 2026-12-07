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
use gtk4::{gdk, glib};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::core_client::CoreClient;
use crate::models::Profile;

#[derive(Clone)]
pub struct AppContext {
    pub core: CoreClient,
    pub window: adw::ApplicationWindow,
    pub toast_overlay: adw::ToastOverlay,
    pub profiles: Rc<RefCell<Vec<Profile>>>,
    pub on_open_profile: Rc<RefCell<Option<Box<dyn Fn(Profile)>>>>,
    pub on_back_library: Rc<RefCell<Option<Box<dyn Fn()>>>>,
    pub on_refresh_library: Rc<RefCell<Option<Box<dyn Fn()>>>>,
    pub on_refresh_accounts: Rc<RefCell<Option<Box<dyn Fn()>>>>,
    pub on_open_queue: Rc<RefCell<Option<Box<dyn Fn()>>>>,
    pub on_open_skins: Rc<RefCell<Option<Box<dyn Fn()>>>>,
    pub on_open_discover: Rc<RefCell<Option<Box<dyn Fn()>>>>,
}

impl AppContext {
    pub fn show_toast(&self, message: &str) {
        let toast = adw::Toast::new(message);
        toast.set_timeout(4);
        self.toast_overlay.add_toast(toast);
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
    dialog.add_response("cancel", "Скасувати");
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

pub fn loader_display_name(loader: &str) -> &str {
    match loader.to_lowercase().as_str() {
        "vanilla" => "Vanilla",
        "fabric" => "Fabric",
        "forge" => "Forge",
        "neoforge" => "NeoForge",
        "quilt" => "Quilt",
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
        return "Сьогодні".to_owned();
    }
    if days == 1 {
        return "Вчора".to_owned();
    }
    if days == 2 {
        return "Позавчора".to_owned();
    }
    if days < 7 {
        return if days <= 4 {
            format!("{days} дні тому")
        } else {
            format!("{days} днів тому")
        };
    }
    if days < 30 {
        let weeks = days / 7;
        return if weeks == 1 {
            "Тиждень тому".to_owned()
        } else {
            format!("{weeks} тижні тому")
        };
    }
    if days < 365 {
        let months = days / 30;
        if months == 1 {
            return "Місяць тому".to_owned();
        }
        return if (2..=4).contains(&months) {
            format!("{months} місяці тому")
        } else {
            format!("{months} місяців тому")
        };
    }
    let years = days / 365;
    if years == 1 {
        return "Рік тому".to_owned();
    }
    let mod10 = years % 10;
    let mod100 = years % 100;
    if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
        format!("{years} роки тому")
    } else {
        format!("{years} років тому")
    }
}
