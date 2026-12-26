use std::rc::Rc;

use gtk4::{Align, Orientation, glib};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use serde_json::json;

use crate::core_client::extract_oauth_code;
use crate::i18n::tr;
use crate::models::Account;
use crate::views::{AppContext, attach_escape_close, confirm_dialog, launch_oauth_url};

pub fn open_accounts_window(ctx: &AppContext) {
    let dialog = adw::Window::builder()
        .title(&tr("Акаунти Minecraft"))
        .modal(true)
        .transient_for(&ctx.window)
        .default_width(480)
        .default_height(420)
        .build();
    attach_escape_close(&dialog);

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    toolbar.add_top_bar(&header);

    let body = gtk4::Box::new(Orientation::Vertical, 14);
    body.set_margin_top(16);
    body.set_margin_bottom(16);
    body.set_margin_start(16);
    body.set_margin_end(16);

    let list_box = gtk4::ListBox::new();
    list_box.add_css_class("boxed-list");
    list_box.set_selection_mode(gtk4::SelectionMode::None);
    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_child(Some(&list_box));
    body.append(&scroll);

    let footer = gtk4::Box::new(Orientation::Horizontal, 10);
    let ms_btn = gtk4::Button::with_label(&tr("Увійти в Microsoft"));
    ms_btn.add_css_class("suggested-action");
    let offline_btn = gtk4::Button::with_label(&tr("Додати офлайн-акаунт"));
    footer.append(&ms_btn);
    footer.append(&offline_btn);
    body.append(&footer);

    toolbar.set_content(Some(&body));
    dialog.set_content(Some(&toolbar));

    let reload_slot: Rc<std::cell::RefCell<Option<Rc<dyn Fn()>>>> =
        Rc::new(std::cell::RefCell::new(None));
    let reload: Rc<dyn Fn()> = {
        let ctx = ctx.clone();
        let list_box = list_box.clone();
        let reload_slot = reload_slot.clone();
        Rc::new(move || {
            let ctx = ctx.clone();
            let list_box = list_box.clone();
            let reload_slot = reload_slot.clone();
            glib::spawn_future_local(async move {
                while let Some(child) = list_box.first_child() {
                    list_box.remove(&child);
                }
                match ctx.core.call::<Vec<Account>>(json!({ "method": "accounts" })).await {
                    Ok(accounts) if !accounts.is_empty() => {
                        for acc in accounts {
                            let subtitle = if acc.needs_reauth {
                                tr("Потрібен повторний вхід")
                            } else if acc.selected {
                                tr("Активний акаунт")
                            } else {
                                tr("Збережений акаунт")
                            };
                            let row = adw::ActionRow::builder()
                                .use_markup(false)
                                .title(&acc.name)
                                .subtitle(&subtitle)
                                .build();

                            if !acc.selected {
                                let use_btn = gtk4::Button::with_label(&tr("Обрати"));
                                use_btn.set_valign(Align::Center);
                                let ctx_u = ctx.clone();
                                let id = acc.id;
                                let reload_u = reload_slot.clone();
                                use_btn.connect_clicked(move |_| {
                                    let ctx = ctx_u.clone();
                                    let reload_u = reload_u.clone();
                                    glib::spawn_future_local(async move {
                                        if let Err(err) = ctx
                                            .core
                                            .call::<serde_json::Value>(json!({
                                                "method": "use_account",
                                                "id": id
                                            }))
                                            .await
                                        {
                                            ctx.show_error(&err);
                                        } else {
                                            ctx.refresh_accounts();
                                            if let Some(cb) = reload_u.borrow().as_ref() {
                                                cb();
                                            }
                                        }
                                    });
                                });
                                row.add_suffix(&use_btn);
                            }

                            let del_btn = gtk4::Button::from_icon_name("user-trash-symbolic");
                            del_btn.add_css_class("flat");
                            del_btn.set_tooltip_text(Some(&tr("Видалити")));
                            del_btn.set_valign(Align::Center);
                            let ctx_d = ctx.clone();
                            let id = acc.id;
                            let acc_name = acc.name.clone();
                            let reload_d = reload_slot.clone();
                            del_btn.connect_clicked(move |_| {
                                let ctx_inner = ctx_d.clone();
                                let reload_inner = reload_d.clone();
                                confirm_dialog(
                                    &ctx_d.window,
                                    &tr("Видалити акаунт?"),
                                    &format!("{} «{}»?", tr("Видалити акаунт"), acc_name),
                                    &tr("Видалити"),
                                    true,
                                    move || {
                                        let ctx = ctx_inner.clone();
                                        let reload_inner = reload_inner.clone();
                                        glib::spawn_future_local(async move {
                                            if let Err(err) = ctx
                                                .core
                                                .call::<serde_json::Value>(json!({
                                                    "method": "remove_account",
                                                    "id": id
                                                }))
                                                .await
                                            {
                                                ctx.show_error(&err);
                                            } else {
                                                ctx.refresh_accounts();
                                                if let Some(cb) = reload_inner.borrow().as_ref() {
                                                    cb();
                                                }
                                            }
                                        });
                                    },
                                );
                            });
                            row.add_suffix(&del_btn);
                            list_box.append(&row);
                        }
                    }
                    Ok(_) => {
                        let empty = adw::ActionRow::builder()
                            .use_markup(false)
                            .title(&tr("Немає збережених акаунтів"))
                            .subtitle(&tr("Увійдіть через Microsoft або створіть офлайн-профіль."))
                            .build();
                        list_box.append(&empty);
                    }
                    Err(err) => ctx.show_error(&err),
                }
            });
        })
    };

    *reload_slot.borrow_mut() = Some(reload.clone());
    reload();

    let ctx_ms = ctx.clone();
    let dialog_weak = dialog.downgrade();
    ms_btn.connect_clicked(move |_| {
        if let Some(d) = dialog_weak.upgrade() {
            d.close();
        }
        open_microsoft_login_dialog(&ctx_ms);
    });

    let ctx_off = ctx.clone();
    let dialog_weak2 = dialog.downgrade();
    offline_btn.connect_clicked(move |_| {
        if let Some(d) = dialog_weak2.upgrade() {
            d.close();
        }
        open_offline_login_dialog(&ctx_off);
    });

    dialog.present();
}

pub fn open_offline_login_dialog(ctx: &AppContext) {
    let dialog = adw::MessageDialog::new(
        Some(&ctx.window),
        Some(&tr("Офлайн-акаунт")),
        Some(&tr("Введіть нікнейм гравця для локальної гри.")),
    );
    let entry = gtk4::Entry::builder()
        .placeholder_text("Steve")
        .activates_default(true)
        .build();
    dialog.set_extra_child(Some(&entry));
    dialog.add_response("cancel", &tr("Скасувати"));
    dialog.add_response("add", &tr("Додати"));
    dialog.set_default_response(Some("add"));
    dialog.set_close_response("cancel");
    dialog.set_response_appearance("add", adw::ResponseAppearance::Suggested);

    let ctx = ctx.clone();
    dialog.connect_response(None, move |_, resp| {
        if resp == "add" {
            let name = entry.text().to_string();
            let ctx = ctx.clone();
            glib::spawn_future_local(async move {
                match ctx
                    .core
                    .call::<serde_json::Value>(json!({
                        "method": "offline_login",
                        "name": name
                    }))
                    .await
                {
                    Ok(_) => {
                        ctx.show_toast(&tr("Офлайн-акаунт додано."));
                        ctx.refresh_accounts();
                    }
                    Err(err) => ctx.show_error(&err),
                }
            });
        }
    });
    dialog.present();
}

pub fn open_microsoft_login_dialog(ctx: &AppContext) {
    let ctx_start = ctx.clone();
    glib::spawn_future_local(async move {
        let auth_url = match ctx_start
            .core
            .call::<String>(json!({ "method": "begin_login" }))
            .await
        {
            Ok(url) => url,
            Err(err) => {
                ctx_start.show_error(&err);
                return;
            }
        };

        if let Err(err) = launch_oauth_url(&ctx_start.window, &auth_url) {
            ctx_start.show_error(&err);
            return;
        }

        let dialog = adw::MessageDialog::new(
            Some(&ctx_start.window),
            Some(&tr("Вхід у Microsoft")),
            Some(&tr("Увійдіть у відкритому вікні браузера. Після перенаправлення на порожню сторінку скопіюйте її повну адресу з адресного рядка та вставте нижче.")),
        );

        let box_extra = gtk4::Box::new(Orientation::Vertical, 8);
        let entry = gtk4::Entry::builder()
            .placeholder_text("https://login.live.com/oauth20_desktop.srf?code=...")
            .activates_default(true)
            .build();
        box_extra.append(&entry);

        let reopen_btn = gtk4::Button::with_label(&tr("Відкрити браузер ще раз"));
        let url_clone = auth_url.clone();
        let ctx_reopen = ctx_start.clone();
        reopen_btn.connect_clicked(move |_| {
            if let Err(err) = launch_oauth_url(&ctx_reopen.window, &url_clone) {
                ctx_reopen.show_error(&err);
            }
        });
        box_extra.append(&reopen_btn);

        dialog.set_extra_child(Some(&box_extra));
        dialog.add_response("cancel", &tr("Скасувати"));
        dialog.add_response("finish", &tr("Завершити вхід"));
        dialog.set_default_response(Some("finish"));
        dialog.set_close_response("cancel");
        dialog.set_response_appearance("finish", adw::ResponseAppearance::Suggested);

        let ctx_finish = ctx_start.clone();
        dialog.connect_response(None, move |_, resp| {
            let ctx = ctx_finish.clone();
            if resp == "finish" {
                let raw = entry.text().to_string();
                match extract_oauth_code(&raw) {
                    Ok(code) => {
                        glib::spawn_future_local(async move {
                            match ctx
                                .core
                                .call::<serde_json::Value>(json!({
                                    "method": "finish_login",
                                    "code": code
                                }))
                                .await
                            {
                                Ok(_) => {
                                    ctx.show_toast(&tr("Вхід у Microsoft виконано."));
                                    ctx.refresh_accounts();
                                }
                                Err(err) => ctx.show_error(&err),
                            }
                        });
                    }
                    Err(err) => ctx.show_error(&err),
                }
            } else {
                glib::spawn_future_local(async move {
                    let _ = ctx
                        .core
                        .call::<serde_json::Value>(json!({ "method": "cancel_login" }))
                        .await;
                });
            }
        });

        dialog.present();
    });
}
