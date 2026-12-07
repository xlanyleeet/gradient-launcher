mod core_client;
mod i18n;
mod models;
mod updater;
mod views;
mod window;

use gtk4::gio;
use gtk4::prelude::*;
use libadwaita as adw;

const APP_ID: &str = "com.gradient.launcher.native";

fn main() {
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    app.connect_startup(|_| {
        load_css();
        let scheme = match i18n::saved_theme().as_str() {
            "light" => adw::ColorScheme::ForceLight,
            "dark" => adw::ColorScheme::ForceDark,
            _ => adw::ColorScheme::Default,
        };
        adw::StyleManager::default().set_color_scheme(scheme);
    });

    app.connect_activate(|app| {
        if let Some(win) = app.active_window() {
            win.present();
            return;
        }
        let launcher_win = window::LauncherWindow::new(app);
        launcher_win.present();
    });

    app.connect_open(|app, files, _| {
        let win = if let Some(existing) = app.active_window() {
            existing.present();
            window::LauncherWindow::from_window(&existing)
        } else {
            let created = window::LauncherWindow::new(app);
            created.present();
            Some(created)
        };
        if let Some(win) = win {
            for file in files {
                if let Some(path) = file.path() {
                    win.handle_open_path(path);
                } else {
                    win.handle_open_uri(file.uri().to_string());
                }
            }
        }
    });

    app.run();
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
