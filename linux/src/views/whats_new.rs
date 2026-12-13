use gtk4::{Align, Orientation, glib};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use serde_json::json;

use crate::i18n::tr;
use crate::models::WhatsNewInfo;
use crate::views::{AppContext, attach_escape_close, launch_web_url};

const CHANGELOG_MD: &str = include_str!("../../../CHANGELOG.md");

pub fn open_whats_new_window(ctx: &AppContext) {
    let dlg = adw::Window::builder()
        .title(&tr("Що нового в Gradient"))
        .modal(true)
        .transient_for(&ctx.window)
        .default_width(640)
        .default_height(520)
        .build();
    attach_escape_close(&dlg);

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let github_btn = gtk4::Button::with_label("GitHub");
    github_btn.set_visible(false);
    header.pack_end(&github_btn);
    toolbar.add_top_bar(&header);

    let content_box = gtk4::Box::new(Orientation::Vertical, 6);
    content_box.set_margin_top(16);
    content_box.set_margin_bottom(20);
    content_box.set_margin_start(20);
    content_box.set_margin_end(20);

    let loading_lbl = gtk4::Label::new(Some(&tr("Завантаження приміток до релізу…")));
    loading_lbl.set_halign(Align::Start);
    loading_lbl.add_css_class("muted-label");
    content_box.append(&loading_lbl);

    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_child(Some(&content_box));

    toolbar.set_content(Some(&scroll));
    dlg.set_content(Some(&toolbar));

    let ctx_c = ctx.clone();
    let dlg_c = dlg.clone();
    let box_c = content_box.clone();
    let github_c = github_btn.clone();
    glib::spawn_future_local(async move {
        let (version, date, body, url) = match ctx_c
            .core
            .call::<WhatsNewInfo>(json!({ "method": "whats_new" }))
            .await
        {
            Ok(info) => (
                info.version,
                info.date,
                if info.body.trim().is_empty() {
                    CHANGELOG_MD.to_owned()
                } else {
                    info.body
                },
                info.url,
            ),
            Err(_) => (String::new(), None, CHANGELOG_MD.to_owned(), String::new()),
        };

        if !version.is_empty() {
            dlg_c.set_title(Some(&format!("Що нового — {version}")));
        }

        while let Some(child) = box_c.first_child() {
            box_c.remove(&child);
        }

        if let Some(date) = date.as_deref().filter(|d| !d.is_empty()) {
            let date_lbl = gtk4::Label::new(Some(date));
            date_lbl.set_halign(Align::Start);
            date_lbl.add_css_class("caption");
            date_lbl.add_css_class("muted-label");
            date_lbl.set_margin_bottom(6);
            box_c.append(&date_lbl);
        }

        render_markdown_into(&box_c, &body);

        if !url.is_empty() {
            let ctx_url = ctx_c.clone();
            github_c.set_visible(true);
            github_c.connect_clicked(move |_| {
                if let Err(err) = launch_web_url(&ctx_url.window, &url) {
                    ctx_url.show_toast(&err);
                }
            });
        }
    });

    dlg.present();
}

pub fn render_markdown_into(container: &gtk4::Box, markdown: &str) {
    for raw_line in markdown.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("### ") {
            let lbl = gtk4::Label::new(None);
            lbl.set_markup(&format!("<b>{}</b>", inline_markdown_to_pango(rest)));
            lbl.set_halign(Align::Start);
            lbl.set_wrap(true);
            lbl.set_margin_top(6);
            container.append(&lbl);
        } else if let Some(rest) = trimmed.strip_prefix("## ") {
            let lbl = gtk4::Label::new(Some(rest));
            lbl.add_css_class("title-4");
            lbl.set_halign(Align::Start);
            lbl.set_wrap(true);
            lbl.set_margin_top(8);
            container.append(&lbl);
        } else if let Some(rest) = trimmed.strip_prefix("# ") {
            let lbl = gtk4::Label::new(Some(rest));
            lbl.add_css_class("title-3");
            lbl.set_halign(Align::Start);
            lbl.set_wrap(true);
            lbl.set_margin_top(8);
            container.append(&lbl);
        } else if let Some(rest) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            let lbl = gtk4::Label::new(None);
            lbl.set_markup(&format!("• {}", inline_markdown_to_pango(rest)));
            lbl.set_halign(Align::Start);
            lbl.set_wrap(true);
            lbl.set_selectable(true);
            lbl.set_margin_start(6);
            container.append(&lbl);
        } else {
            let lbl = gtk4::Label::new(None);
            lbl.set_markup(&inline_markdown_to_pango(trimmed));
            lbl.set_halign(Align::Start);
            lbl.set_wrap(true);
            lbl.set_selectable(true);
            container.append(&lbl);
        }
    }
}

fn inline_markdown_to_pango(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let bold_pos = rest.find("**");
        let code_pos = rest.find('`');
        match (bold_pos, code_pos) {
            (Some(b), c) if c.is_none_or(|ci| b <= ci) => {
                let (before, after_start) = rest.split_at(b);
                out.push_str(&glib::markup_escape_text(before));
                let inner_start = &after_start[2..];
                if let Some(end) = inner_start.find("**") {
                    let (bold, after_end) = inner_start.split_at(end);
                    out.push_str("<b>");
                    out.push_str(&glib::markup_escape_text(bold));
                    out.push_str("</b>");
                    rest = &after_end[2..];
                } else {
                    out.push_str(&glib::markup_escape_text(after_start));
                    break;
                }
            }
            (_, Some(c)) => {
                let (before, after_start) = rest.split_at(c);
                out.push_str(&glib::markup_escape_text(before));
                let inner_start = &after_start[1..];
                if let Some(end) = inner_start.find('`') {
                    let (code, after_end) = inner_start.split_at(end);
                    out.push_str("<tt>");
                    out.push_str(&glib::markup_escape_text(code));
                    out.push_str("</tt>");
                    rest = &after_end[1..];
                } else {
                    out.push_str(&glib::markup_escape_text(after_start));
                    break;
                }
            }
            (None, None) => {
                out.push_str(&glib::markup_escape_text(rest));
                break;
            }
        }
    }
    out
}
