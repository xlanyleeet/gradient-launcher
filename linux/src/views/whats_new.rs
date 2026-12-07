use gtk4::{Orientation, gio, glib};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use serde_json::json;

use crate::models::WhatsNewInfo;
use crate::views::AppContext;

const CHANGELOG_MD: &str = include_str!("../../../CHANGELOG.md");

pub fn open_whats_new_window(ctx: &AppContext) {
    let dlg = adw::Window::builder()
        .title("Що нового в Gradient")
        .modal(true)
        .transient_for(&ctx.window)
        .default_width(640)
        .default_height(520)
        .build();

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let github_btn = gtk4::Button::with_label("GitHub");
    github_btn.set_visible(false);
    header.pack_end(&github_btn);
    toolbar.add_top_bar(&header);

    let box_root = gtk4::Box::new(Orientation::Vertical, 10);
    box_root.set_margin_top(14);
    box_root.set_margin_bottom(14);
    box_root.set_margin_start(16);
    box_root.set_margin_end(16);

    let buf = gtk4::TextBuffer::new(None);
    buf.set_text("Завантаження приміток до релізу...");
    let tv = gtk4::TextView::with_buffer(&buf);
    tv.set_editable(false);
    tv.set_cursor_visible(false);
    tv.set_wrap_mode(gtk4::WrapMode::WordChar);
    tv.add_css_class("log-view");

    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_child(Some(&tv));
    box_root.append(&scroll);

    toolbar.set_content(Some(&box_root));
    dlg.set_content(Some(&toolbar));

    let ctx_c = ctx.clone();
    let dlg_c = dlg.clone();
    let buf_c = buf.clone();
    let github_c = github_btn.clone();
    glib::spawn_future_local(async move {
        match ctx_c
            .core
            .call::<WhatsNewInfo>(json!({ "method": "whats_new" }))
            .await
        {
            Ok(info) => {
                if !info.version.is_empty() {
                    dlg_c.set_title(Some(&format!("Що нового — {}", info.version)));
                }
                let mut text = String::new();
                if let Some(date) = info.date.as_deref().filter(|d| !d.is_empty()) {
                    text.push_str(&format!("Дата релізу: {date}\n\n"));
                }
                if info.body.trim().is_empty() {
                    text.push_str(CHANGELOG_MD);
                } else {
                    text.push_str(&info.body);
                }
                buf_c.set_text(&text);

                if !info.url.is_empty() {
                    let url = info.url.clone();
                    let win_c = ctx_c.window.clone();
                    github_c.set_visible(true);
                    github_c.connect_clicked(move |_| {
                        gtk4::UriLauncher::new(&url).launch(
                            Some(&win_c),
                            gio::Cancellable::NONE,
                            |_| {},
                        );
                    });
                }
            }
            Err(_) => {
                buf_c.set_text(CHANGELOG_MD);
            }
        }
    });

    dlg.present();
}
