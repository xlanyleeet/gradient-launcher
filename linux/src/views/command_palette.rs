use gtk4::{Align, gdk, glib};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use serde_json::json;

use crate::i18n::{tr, tr_args};
use crate::views::settings::open_settings_window;
use crate::views::whats_new::open_whats_new_window;
use crate::views::AppContext;

pub fn open_command_palette(ctx: &AppContext) {
    let dlg = adw::Window::builder()
        .title(&tr("Командна палітра"))
        .modal(true)
        .transient_for(&ctx.window)
        .default_width(520)
        .default_height(420)
        .build();

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let search = gtk4::SearchEntry::builder()
        .placeholder_text(&tr("Пошук профілів, розділів або IP сервера..."))
        .hexpand(true)
        .build();
    header.set_title_widget(Some(&search));
    toolbar.add_top_bar(&header);

    let list = gtk4::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_margin_top(12);
    list.set_margin_bottom(12);
    list.set_margin_start(14);
    list.set_margin_end(14);
    list.set_selection_mode(gtk4::SelectionMode::Single);

    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_child(Some(&list));
    toolbar.set_content(Some(&scroll));
    dlg.set_content(Some(&toolbar));

    let clipboard_addr = std::rc::Rc::new(std::cell::RefCell::new(None::<String>));
    if let Some(display) = gdk::Display::default() {
        let cb_addr = clipboard_addr.clone();
        let search_c = search.clone();
        display.clipboard().read_text_async(
            gtk4::gio::Cancellable::NONE,
            move |res| {
                if let Ok(Some(text)) = res {
                    let trimmed = text.trim().to_owned();
                    if looks_like_server_address(&trimmed) {
                        *cb_addr.borrow_mut() = Some(trimmed);
                        search_c.emit_by_name::<()>("search-changed", &[]);
                    }
                }
            },
        );
    }

    let populate = {
        let ctx = ctx.clone();
        let list = list.clone();
        let dlg_weak = dlg.downgrade();
        let clipboard_addr = clipboard_addr.clone();
        move |query: &str| {
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            let q = query.trim().to_lowercase();
            let profiles = ctx.profiles.borrow().clone();

            // Clipboard quick join
            if let Some(addr) = clipboard_addr.borrow().clone() {
                if (q.is_empty() || addr.to_lowercase().contains(&q) || "ip".contains(&q))
                    && !profiles.is_empty()
                {
                    let row = adw::ActionRow::builder()
                        .use_markup(false)
                        .title(tr_args("Вставити й підключитись: {0}", &[&addr]))
                        .subtitle(tr_args("Через профіль «{0}»", &[&profiles[0].name]))
                        .activatable(true)
                        .build();
                    row.add_prefix(&gtk4::Image::from_icon_name("network-server-symbolic"));
                    let ctx_j = ctx.clone();
                    let pid = profiles[0].id.clone();
                    let dlg_w = dlg_weak.clone();
                    row.connect_activated(move |_| {
                        let ctx = ctx_j.clone();
                        let pid = pid.clone();
                        let addr = addr.clone();
                        let dlg_w = dlg_w.clone();
                        glib::spawn_future_local(async move {
                            if let Err(err) = ctx
                                .core
                                .call::<serde_json::Value>(json!({
                                    "method": "join_server_address",
                                    "id": pid,
                                    "address": addr
                                }))
                                .await
                            {
                                ctx.show_error(&err);
                            } else {
                                ctx.refresh_library();
                                if let Some(d) = dlg_w.upgrade() {
                                    d.close();
                                }
                            }
                        });
                    });
                    list.append(&row);
                }
            }

            // Profiles
            for p in profiles {
                if !q.is_empty()
                    && !p.name.to_lowercase().contains(&q)
                    && !p.version.to_lowercase().contains(&q)
                {
                    continue;
                }
                let row = adw::ActionRow::builder()
                    .use_markup(false)
                    .title(&p.name)
                    .subtitle(&format!("{} · {}", p.version, p.loader))
                    .activatable(true)
                    .build();
                row.add_prefix(&gtk4::Image::from_icon_name("applications-games-symbolic"));

                let play_btn = gtk4::Button::with_label(&tr(if p.running { "Зупинити" } else { "Грати" }));
                play_btn.set_valign(Align::Center);
                if !p.running {
                    play_btn.add_css_class("suggested-action");
                }
                let ctx_p = ctx.clone();
                let pid = p.id.clone();
                let running = p.running;
                let dlg_w = dlg_weak.clone();
                play_btn.connect_clicked(move |_| {
                    let ctx = ctx_p.clone();
                    let pid = pid.clone();
                    let dlg_w = dlg_w.clone();
                    glib::spawn_future_local(async move {
                        let method = if running { "stop" } else { "play" };
                        if let Err(err) = ctx
                            .core
                            .call::<serde_json::Value>(json!({ "method": method, "id": pid }))
                            .await
                        {
                            ctx.show_error(&err);
                        }
                        ctx.refresh_library();
                        if let Some(d) = dlg_w.upgrade() {
                            d.close();
                        }
                    });
                });
                row.add_suffix(&play_btn);

                let ctx_o = ctx.clone();
                let prof = p.clone();
                let dlg_w2 = dlg_weak.clone();
                row.connect_activated(move |_| {
                    ctx_o.open_profile(prof.clone());
                    if let Some(d) = dlg_w2.upgrade() {
                        d.close();
                    }
                });
                list.append(&row);
            }

            // Navigation shortcuts
            let nav_items: [(&str, &str); 6] = [
                ("Бібліотека", "library"),
                ("Каталог", "discover"),
                ("Завантаження", "queue"),
                ("Скіни", "skins"),
                ("Налаштування", "settings"),
                ("Що нового", "whats_new"),
            ];
            for (title, target) in nav_items {
                let title = tr(title);
                if !q.is_empty() && !title.to_lowercase().contains(&q) {
                    continue;
                }
                let row = adw::ActionRow::builder()
                    .use_markup(false)
                    .title(title)
                    .subtitle(tr("Перейти до розділу"))
                    .activatable(true)
                    .build();
                let ctx_n = ctx.clone();
                let dlg_w = dlg_weak.clone();
                row.connect_activated(move |_| {
                    if let Some(d) = dlg_w.upgrade() {
                        d.close();
                    }
                    match target {
                        "library" => ctx_n.back_to_library(),
                        "discover" => ctx_n.open_discover(),
                        "queue" => ctx_n.open_queue(),
                        "skins" => ctx_n.open_skins(),
                        "settings" => open_settings_window(&ctx_n),
                        "whats_new" => open_whats_new_window(&ctx_n),
                        _ => {}
                    }
                });
                list.append(&row);
            }
            if let Some(first) = list.row_at_index(0) {
                list.select_row(Some(&first));
            }
        }
    };

    populate("");
    let pop_c = populate.clone();
    search.connect_search_changed(move |entry| {
        pop_c(&entry.text());
    });

    let list_act = list.clone();
    search.connect_activate(move |_| {
        if let Some(row) = list_act.selected_row().or_else(|| list_act.row_at_index(0)) {
            row.activate();
        }
    });

    // Keyboard navigation (Escape, Up, Down)
    let key_ctrl = gtk4::EventControllerKey::new();
    key_ctrl.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let dlg_esc = dlg.downgrade();
    let list_nav = list.clone();
    key_ctrl.connect_key_pressed(move |_, key, _, _| match key {
        gdk::Key::Escape => {
            if let Some(d) = dlg_esc.upgrade() {
                d.close();
            }
            glib::Propagation::Stop
        }
        gdk::Key::Down | gdk::Key::KP_Down => {
            let next_idx = list_nav
                .selected_row()
                .map(|r| r.index() + 1)
                .unwrap_or(0);
            if let Some(row) = list_nav.row_at_index(next_idx) {
                list_nav.select_row(Some(&row));
            }
            glib::Propagation::Stop
        }
        gdk::Key::Up | gdk::Key::KP_Up => {
            let prev_idx = list_nav
                .selected_row()
                .map(|r| (r.index() - 1).max(0))
                .unwrap_or(0);
            if let Some(row) = list_nav.row_at_index(prev_idx) {
                list_nav.select_row(Some(&row));
            }
            glib::Propagation::Stop
        }
        _ => glib::Propagation::Proceed,
    });
    dlg.add_controller(key_ctrl);

    dlg.present();
    search.grab_focus();
}

fn looks_like_server_address(text: &str) -> bool {
    if text.is_empty() || text.len() > 120 || text.contains(char::is_whitespace) || text.contains('/') {
        return false;
    }
    text.contains('.') || text.contains(':')
}
