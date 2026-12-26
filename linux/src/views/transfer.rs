use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use gtk4::{Align, Orientation, gio, glib};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use serde_json::json;

use crate::i18n::tr;
use crate::models::{ExportCandidate, ProfileGroup};
use crate::views::{AppContext, attach_escape_close};

pub fn open_export_profile_dialog(ctx: &AppContext, profile_id: &str) {
    let dialog = adw::Window::builder()
        .title(&tr("Експорт профілю (.mrpack)"))
        .modal(true)
        .transient_for(&ctx.window)
        .default_width(480)
        .default_height(460)
        .build();
    attach_escape_close(&dialog);

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());

    let body = gtk4::Box::new(Orientation::Vertical, 12);
    body.set_margin_top(14);
    body.set_margin_bottom(14);
    body.set_margin_start(16);
    body.set_margin_end(16);

    let list = gtk4::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk4::SelectionMode::None);
    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_child(Some(&list));
    body.append(&scroll);

    let export_btn = gtk4::Button::with_label(&tr("Експортувати .mrpack"));
    export_btn.add_css_class("suggested-action");
    export_btn.add_css_class("pill");
    export_btn.set_halign(Align::End);
    export_btn.set_sensitive(false);
    body.append(&export_btn);

    toolbar.set_content(Some(&body));
    dialog.set_content(Some(&toolbar));

    let selected: Rc<RefCell<HashSet<String>>> = Rc::new(RefCell::new(HashSet::new()));

    {
        let ctx = ctx.clone();
        let profile_id = profile_id.to_owned();
        let list = list.clone();
        let selected = selected.clone();
        let export_btn = export_btn.clone();
        glib::spawn_future_local(async move {
            match ctx
                .core
                .call::<Vec<ExportCandidate>>(json!({
                    "method": "export_candidates",
                    "id": profile_id
                }))
                .await
            {
                Ok(candidates) => {
                    for c in candidates {
                        let row = adw::ActionRow::builder().use_markup(false).title(&c.path).build();
                        let check = gtk4::CheckButton::new();
                        check.set_active(c.default_selected);
                        check.set_sensitive(!c.disabled);
                        if c.default_selected {
                            selected.borrow_mut().insert(c.path.clone());
                        }
                        let sel = selected.clone();
                        let path = c.path.clone();
                        check.connect_toggled(move |btn| {
                            if btn.is_active() {
                                sel.borrow_mut().insert(path.clone());
                            } else {
                                sel.borrow_mut().remove(&path);
                            }
                        });
                        row.add_prefix(&check);
                        list.append(&row);
                    }
                    export_btn.set_sensitive(true);
                }
                Err(err) => ctx.show_error(&err),
            }
        });
    }

    let ctx_exp = ctx.clone();
    let profile_id = profile_id.to_owned();
    let dialog_weak = dialog.downgrade();
    export_btn.connect_clicked(move |_| {
        let save_dlg = gtk4::FileDialog::builder()
            .title(tr("Зберегти модпак"))
            .initial_name("modpack.mrpack")
            .build();
        let ctx = ctx_exp.clone();
        let pid = profile_id.clone();
        let included: Vec<String> = selected.borrow().iter().cloned().collect();
        let dialog_weak = dialog_weak.clone();
        save_dlg.save(Some(&ctx_exp.window), gio::Cancellable::NONE, move |res| {
            if let Ok(file) = res {
                if let Some(path) = file.path() {
                    let ctx = ctx.clone();
                    let pid = pid.clone();
                    let included = included.clone();
                    let dialog_weak = dialog_weak.clone();
                    glib::spawn_future_local(async move {
                        match ctx
                            .core
                            .call::<serde_json::Value>(json!({
                                "method": "export_profile",
                                "id": pid,
                                "path": path,
                                "included": included
                            }))
                            .await
                        {
                            Ok(_) => {
                                ctx.show_toast(&tr("Профіль експортовано."));
                                if let Some(d) = dialog_weak.upgrade() {
                                    d.close();
                                }
                            }
                            Err(err) => ctx.show_error(&err),
                        }
                    });
                }
            }
        });
    });

    dialog.present();
}

pub fn open_import_launcher_dialog(ctx: &AppContext) {
    let dialog = adw::Window::builder()
        .title(&tr("Імпорт з іншого лаунчера"))
        .modal(true)
        .transient_for(&ctx.window)
        .default_width(480)
        .default_height(420)
        .build();
    attach_escape_close(&dialog);

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());

    let body = gtk4::Box::new(Orientation::Vertical, 14);
    body.set_margin_top(16);
    body.set_margin_bottom(16);
    body.set_margin_start(16);
    body.set_margin_end(16);

    let group = adw::PreferencesGroup::new();
    let launchers = ["PrismLauncher", "MultiMC", "ATLauncher", "GDLauncher", "CurseForge"];
    let launcher_model = gtk4::StringList::new(&launchers);
    let launcher_row = adw::ComboRow::builder()
        .title(tr("Лаунчер"))
        .model(&launcher_model)
        .build();
    group.add(&launcher_row);

    let folder_row = adw::ActionRow::builder()
        .use_markup(false)
        .title(tr("Папка даних лаунчера"))
        .subtitle(tr("Не вибрано"))
        .build();
    let pick_btn = gtk4::Button::with_label(&tr("Вибрати папку"));
    pick_btn.set_valign(Align::Center);
    folder_row.add_suffix(&pick_btn);
    group.add(&folder_row);

    let instance_model = gtk4::StringList::new(&[&tr("Спочатку виберіть папку")]);
    let instance_row = adw::ComboRow::builder()
        .title(tr("Профіль для імпорту"))
        .model(&instance_model)
        .sensitive(false)
        .build();
    group.add(&instance_row);
    body.append(&group);

    let import_btn = gtk4::Button::with_label(&tr("Імпортувати"));
    import_btn.add_css_class("suggested-action");
    import_btn.add_css_class("pill");
    import_btn.set_halign(Align::End);
    import_btn.set_sensitive(false);
    body.append(&import_btn);

    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_child(Some(&body));
    toolbar.set_content(Some(&scroll));
    dialog.set_content(Some(&toolbar));

    let chosen_base: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));

    let load_sources = {
        let ctx = ctx.clone();
        let chosen_base = chosen_base.clone();
        let launcher_row = launcher_row.clone();
        let instance_model = instance_model.clone();
        let instance_row = instance_row.clone();
        let import_btn = import_btn.clone();
        move || {
            let Some(path) = chosen_base.borrow().clone() else {
                return;
            };
            let launcher = launchers
                .get(launcher_row.selected() as usize)
                .copied()
                .unwrap_or("PrismLauncher")
                .to_owned();
            let ctx = ctx.clone();
            let instance_model = instance_model.clone();
            let instance_row = instance_row.clone();
            let import_btn = import_btn.clone();
            glib::spawn_future_local(async move {
                match ctx
                    .core
                    .call::<Vec<String>>(json!({
                        "method": "import_sources",
                        "launcher": launcher,
                        "base": path
                    }))
                    .await
                {
                    Ok(folders) if !folders.is_empty() => {
                        let refs: Vec<&str> = folders.iter().map(String::as_str).collect();
                        instance_model.splice(0, instance_model.n_items(), &refs);
                        instance_row.set_sensitive(true);
                        import_btn.set_sensitive(true);
                    }
                    Ok(_) => {
                        let empty_msg = tr("Профілі не знайдено");
                        instance_model.splice(
                            0,
                            instance_model.n_items(),
                            &[empty_msg.as_str()],
                        );
                        instance_row.set_sensitive(false);
                        import_btn.set_sensitive(false);
                    }
                    Err(err) => ctx.show_error(&err),
                }
            });
        }
    };

    {
        let load_sources = load_sources.clone();
        launcher_row.connect_selected_notify(move |_| load_sources());
    }

    let ctx_pick = ctx.clone();
    let chosen_base_pick = chosen_base.clone();
    let folder_row_pick = folder_row.clone();
    let load_sources_pick = load_sources.clone();
    pick_btn.connect_clicked(move |_| {
        let dlg = gtk4::FileDialog::builder()
            .title(&tr("Виберіть папку лаунчера"))
            .build();
        let chosen_base = chosen_base_pick.clone();
        let folder_row = folder_row_pick.clone();
        let load_sources = load_sources_pick.clone();
        dlg.select_folder(Some(&ctx_pick.window), gio::Cancellable::NONE, move |res| {
            if let Ok(file) = res {
                if let Some(path) = file.path() {
                    folder_row.set_subtitle(&path.display().to_string());
                    *chosen_base.borrow_mut() = Some(path);
                    load_sources();
                }
            }
        });
    });

    let ctx_imp = ctx.clone();
    let dialog_weak = dialog.downgrade();
    import_btn.connect_clicked(move |btn| {
        let Some(base) = chosen_base.borrow().clone() else {
            return;
        };
        let launcher = launchers
            .get(launcher_row.selected() as usize)
            .copied()
            .unwrap_or("PrismLauncher")
            .to_owned();
        let Some(folder) = instance_row
            .selected_item()
            .and_then(|o| o.downcast::<gtk4::StringObject>().ok())
            .map(|s| s.string().to_string())
        else {
            return;
        };
        btn.set_sensitive(false);
        let btn_c = btn.clone();
        let ctx = ctx_imp.clone();
        let dialog_weak = dialog_weak.clone();
        glib::spawn_future_local(async move {
            match ctx
                .core
                .call::<serde_json::Value>(json!({
                    "method": "import_profile",
                    "launcher": launcher,
                    "base": base,
                    "folder": folder
                }))
                .await
            {
                Ok(_) => {
                    ctx.show_toast(&tr("Профіль імпортовано."));
                    ctx.refresh_library();
                    if let Some(d) = dialog_weak.upgrade() {
                        d.close();
                    }
                }
                Err(err) => {
                    btn_c.set_sensitive(true);
                    ctx.show_error(&err);
                }
            }
        });
    });

    dialog.present();
}

pub fn open_groups_dialog(ctx: &AppContext, profile_id: &str) {
    let dialog = adw::Window::builder()
        .title(&tr("Групи профілю"))
        .modal(true)
        .transient_for(&ctx.window)
        .default_width(400)
        .default_height(380)
        .build();
    attach_escape_close(&dialog);

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());

    let body = gtk4::Box::new(Orientation::Vertical, 12);
    body.set_margin_top(14);
    body.set_margin_bottom(14);
    body.set_margin_start(16);
    body.set_margin_end(16);

    let create_row = gtk4::Box::new(Orientation::Horizontal, 8);
    let new_entry = gtk4::Entry::builder()
        .placeholder_text(tr("Нова група..."))
        .hexpand(true)
        .build();
    let create_btn = gtk4::Button::with_label(&tr("Створити"));
    create_row.append(&new_entry);
    create_row.append(&create_btn);
    body.append(&create_row);

    let list = gtk4::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk4::SelectionMode::None);
    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_child(Some(&list));
    body.append(&scroll);

    let save_btn = gtk4::Button::with_label(&tr("Зберегти"));
    save_btn.add_css_class("suggested-action");
    save_btn.add_css_class("pill");
    save_btn.set_halign(Align::End);
    body.append(&save_btn);

    toolbar.set_content(Some(&body));
    dialog.set_content(Some(&toolbar));

    let selected: Rc<RefCell<HashSet<String>>> = Rc::new(RefCell::new(HashSet::new()));

    let load_groups = {
        let ctx = ctx.clone();
        let pid = profile_id.to_owned();
        let list = list.clone();
        let selected = selected.clone();
        move || {
            let ctx = ctx.clone();
            let pid = pid.clone();
            let list = list.clone();
            let selected = selected.clone();
            glib::spawn_future_local(async move {
                while let Some(child) = list.first_child() {
                    list.remove(&child);
                }
                selected.borrow_mut().clear();
                if let Ok(groups) = ctx
                    .core
                    .call::<Vec<ProfileGroup>>(json!({ "method": "groups", "id": pid }))
                    .await
                {
                    for g in groups {
                        let row = adw::ActionRow::builder().use_markup(false).title(&g.name).build();
                        let check = gtk4::CheckButton::new();
                        check.set_active(g.selected);
                        if g.selected {
                            selected.borrow_mut().insert(g.id.clone());
                        }
                        let sel = selected.clone();
                        let gid = g.id.clone();
                        check.connect_toggled(move |btn| {
                            if btn.is_active() {
                                sel.borrow_mut().insert(gid.clone());
                            } else {
                                sel.borrow_mut().remove(&gid);
                            }
                        });
                        row.add_prefix(&check);
                        list.append(&row);
                    }
                }
            });
        }
    };

    load_groups();

    {
        let ctx = ctx.clone();
        let new_entry = new_entry.clone();
        let load = load_groups.clone();
        create_btn.connect_clicked(move |_| {
            let name = new_entry.text().to_string();
            if name.trim().is_empty() {
                return;
            }
            let ctx = ctx.clone();
            let new_entry = new_entry.clone();
            let load = load.clone();
            glib::spawn_future_local(async move {
                match ctx
                    .core
                    .call::<serde_json::Value>(json!({ "method": "create_group", "name": name }))
                    .await
                {
                    Ok(_) => {
                        new_entry.set_text("");
                        load();
                    }
                    Err(err) => ctx.show_error(&err),
                }
            });
        });
    }

    let ctx_save = ctx.clone();
    let pid_save = profile_id.to_owned();
    let dialog_weak = dialog.downgrade();
    save_btn.connect_clicked(move |_| {
        let ctx = ctx_save.clone();
        let pid = pid_save.clone();
        let groups: Vec<String> = selected.borrow().iter().cloned().collect();
        let dialog_weak = dialog_weak.clone();
        glib::spawn_future_local(async move {
            match ctx
                .core
                .call::<serde_json::Value>(json!({
                    "method": "set_groups",
                    "id": pid,
                    "groups": groups
                }))
                .await
            {
                Ok(_) => {
                    ctx.show_toast(&tr("Групи оновлено."));
                    if let Some(d) = dialog_weak.upgrade() {
                        d.close();
                    }
                }
                Err(err) => ctx.show_error(&err),
            }
        });
    });

    dialog.present();
}
