mod core_client;
mod i18n;
mod models;
mod updater;
mod views;
mod window;

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::gio;
use gtk4::prelude::*;
use libadwaita as adw;

const APP_ID: &str = "com.gradient.launcher.native";

fn main() {
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    let active_window_holder: Rc<RefCell<Option<window::LauncherWindow>>> =
        Rc::new(RefCell::new(None));

    app.connect_startup(|_| {
        load_css();
        let scheme = match i18n::saved_theme().as_str() {
            "light" => adw::ColorScheme::ForceLight,
            "dark" => adw::ColorScheme::ForceDark,
            _ => adw::ColorScheme::Default,
        };
        adw::StyleManager::default().set_color_scheme(scheme);
    });

    let holder_act = active_window_holder.clone();
    app.connect_activate(move |app| {
        if let Some(win) = app.active_window() {
            win.present();
            return;
        }
        let launcher_win = create_and_bind_window(app, &holder_act);
        launcher_win.present();
    });

    let holder_open = active_window_holder.clone();
    app.connect_open(move |app, files, _| {
        let win = if let Some(existing) = holder_open.borrow().clone() {
            existing.present();
            existing
        } else {
            let created = create_and_bind_window(app, &holder_open);
            created.present();
            created
        };
        for file in files {
            if let Some(path) = file.path() {
                win.handle_open_path(path);
            } else {
                win.handle_open_uri(file.uri().to_string());
            }
        }
    });

    app.run();
}

fn create_and_bind_window(
    app: &adw::Application,
    holder: &Rc<RefCell<Option<window::LauncherWindow>>>,
) -> window::LauncherWindow {
    let win = window::LauncherWindow::new(app);
    *holder.borrow_mut() = Some(win.clone());
    let app_c = app.clone();
    let holder_c = holder.clone();
    let win_c = win.clone();
    win.set_language_reload_callback(move || {
        let app_c = app_c.clone();
        let holder_c = holder_c.clone();
        let old_win = win_c.clone();
        gtk4::glib::spawn_future_local(async move {
            old_win.prepare_reload().await;
            let next_win = create_and_bind_window(&app_c, &holder_c);
            next_win.present();
        });
    });
    win
}

fn load_css() {
    let provider = gtk4::CssProvider::new();
    provider.load_from_string(include_str!("../resources/style.css"));
    if let Some(display) = gtk4::gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}
