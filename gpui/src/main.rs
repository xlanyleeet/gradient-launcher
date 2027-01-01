#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod arguments;
mod art;
mod core_client;
mod diagnostics;
mod log_text;
// Без вбудованої сторінки ці правила й події лишаються без роботи.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
mod login_page;
mod markdown;
mod models;
mod pictures;
mod recycle;
mod text;
mod theme;
mod views;
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
mod webview;

use std::borrow::Cow;

use gpui_kit::component::TitleBar;
use gpui_kit::component::input;
use gpui_kit::*;

/// Geologica, SIL OFL 1.1.
const FONTS: [&[u8]; 3] = [
    include_bytes!("../assets/fonts/Geologica-Regular.ttf"),
    include_bytes!("../assets/fonts/Geologica-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Geologica-Bold.ttf"),
];

/// На macOS сторінка входу отримує Cmd+C та Cmd+V лише через меню програми.
fn edit_menu() -> Vec<Menu> {
    vec![
        Menu::new("Gradient"),
        Menu::new("Редагування").items([
            MenuItem::os_action("Вирізати", input::Cut, OsAction::Cut),
            MenuItem::os_action("Копіювати", input::Copy, OsAction::Copy),
            MenuItem::os_action("Вставити", input::Paste, OsAction::Paste),
            MenuItem::os_action("Вибрати все", input::SelectAll, OsAction::SelectAll),
        ]),
    ]
}

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx| {
            diagnostics::watch(cx);
            gpui_kit::init(cx);
            theme::apply(cx);
            if cfg!(target_os = "macos") {
                cx.set_menus(edit_menu());
            }
            cx.text_system()
                .add_fonts(FONTS.map(Cow::Borrowed).to_vec())
                .expect("вбудований шрифт пошкоджено");
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(size(px(1440.), px(900.)), cx)),
                window_min_size: Some(size(px(1100.), px(700.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Gradient".into()),
                    ..TitleBar::title_bar_options()
                }),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| views::Launcher::new(window, cx))
            })
            .expect("не вдалося відкрити вікно");
            cx.activate(true);
        });
}
