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
