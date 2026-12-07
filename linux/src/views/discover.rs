use std::cell::RefCell;
use std::rc::Rc;

use gtk4::{Align, Orientation, glib};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use serde_json::json;

use crate::core_client::runtime;
use crate::models::{DiscoverHit, DiscoverProjectDetail, DiscoverResponse, DiscoverVersion};
use crate::views::AppContext;

#[derive(Clone)]
pub struct DiscoverView {
    pub root: gtk4::Box,
    ctx: AppContext,
    search_entry: gtk4::SearchEntry,
    source_drop: gtk4::DropDown,
    kind_drop: gtk4::DropDown,
    sort_drop: gtk4::DropDown,
    results_list: gtk4::ListBox,
    loaded_once: Rc<RefCell<bool>>,
}

impl DiscoverView {
    pub fn new(ctx: AppContext) -> Self {
        let root = gtk4::Box::new(Orientation::Vertical, 14);
        root.set_margin_top(16);
        root.set_margin_bottom(20);
        root.set_margin_start(24);
        root.set_margin_end(24);

        let header_row = gtk4::Box::new(Orientation::Horizontal, 12);
        header_row.set_valign(Align::Center);
        let header_title = gtk4::Label::new(Some("Каталог"));
        header_title.add_css_class("title-2");
        header_title.set_halign(Align::Start);
        header_title.set_valign(Align::Center);
        header_row.append(&header_title);

        let source_drop = gtk4::DropDown::from_strings(&["Modrinth", "CurseForge"]);
        source_drop.set_valign(Align::Center);
        header_row.append(&source_drop);

        let spacer = gtk4::Box::new(Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        header_row.append(&spacer);

        let link_btn = gtk4::Button::with_label("Відкрити посилання");
        link_btn.set_valign(Align::Center);
        header_row.append(&link_btn);
        root.append(&header_row);

        let controls = gtk4::Box::new(Orientation::Horizontal, 8);
        controls.add_css_class("profile-card");
        let search_entry = gtk4::SearchEntry::builder()
            .placeholder_text("Пошук модпаків і модів...")
            .hexpand(true)
            .build();
        controls.append(&search_entry);

        let kind_drop = gtk4::DropDown::from_strings(&[
            "Модпаки",
            "Моди",
            "Ресурспаки",
            "Шейдери",
            "Сервери",
        ]);
        controls.append(&kind_drop);

        let sort_drop = gtk4::DropDown::from_strings(&["Завантаження", "Релевантність", "Оновлення", "Нові"]);
        controls.append(&sort_drop);

        let search_btn = gtk4::Button::with_label("Знайти");
        search_btn.add_css_class("suggested-action");
        controls.append(&search_btn);
        root.append(&controls);

        let results_list = gtk4::ListBox::new();
        results_list.add_css_class("boxed-list");
        results_list.set_selection_mode(gtk4::SelectionMode::None);
        let scroll = gtk4::ScrolledWindow::new();
        scroll.set_vexpand(true);
        scroll.set_child(Some(&results_list));
        root.append(&scroll);

        let view = Self {
            root,
            ctx,
            search_entry,
            source_drop,
            kind_drop,
            sort_drop,
            results_list,
            loaded_once: Rc::new(RefCell::new(false)),
        };

        {
            let v = view.clone();
            link_btn.connect_clicked(move |_| v.open_link_dialog());
        }
        {
            let v = view.clone();
            search_btn.connect_clicked(move |_| v.search());
        }
        {
            let v = view.clone();
            view.search_entry.connect_activate(move |_| v.search());
        }
        {
            let v = view.clone();
            view.source_drop.connect_selected_notify(move |_| v.search());
        }
        {
            let v = view.clone();
            view.kind_drop.connect_selected_notify(move |_| v.search());
        }
        {
            let v = view.clone();
            view.sort_drop.connect_selected_notify(move |_| v.search());
        }

        view
    }

    pub fn ensure_loaded(&self) {
        if !*self.loaded_once.borrow() {
            *self.loaded_once.borrow_mut() = true;
            self.search();
        }
    }

    fn selected_source(&self) -> &'static str {
        if self.source_drop.selected() == 1 {
            "curseforge"
        } else {
            "modrinth"
        }
    }

    fn selected_kind(&self) -> &'static str {
        match self.kind_drop.selected() {
            1 => "mod",
            2 => "resourcepack",
            3 => "shader",
            4 => "server",
            _ => "modpack",
        }
    }

    fn selected_sort(&self) -> &'static str {
        match self.sort_drop.selected() {
            1 => "relevance",
            2 => "updated",
            3 => "newest",
            _ => "downloads",
        }
    }

    pub fn search(&self) {
        let query = self.search_entry.text().to_string();
        let source = self.selected_source();
        let kind = self.selected_kind();
        let sort = self.selected_sort();

        let this = self.clone();
        glib::spawn_future_local(async move {
            let payload = json!({
                "method": "discover",
                "action": "search",
                "source": source,
                "query": query,
                "kind": kind,
                "sort": sort,
            });
            match this.ctx.core.call::<DiscoverResponse>(payload).await {
                Ok(resp) => this.render_hits(&resp.hits, kind, source),
                Err(err) => {
                    this.render_error(&err);
                }
            }
        });
    }

    fn render_error(&self, err: &str) {
        while let Some(child) = self.results_list.first_child() {
            self.results_list.remove(&child);
        }
        let row = adw::ActionRow::builder()
            .title("Не вдалося завантажити каталог")
            .subtitle(err)
            .build();
        self.results_list.append(&row);
    }

    fn render_hits(&self, hits: &[DiscoverHit], kind: &str, source: &str) {
        while let Some(child) = self.results_list.first_child() {
            self.results_list.remove(&child);
        }
        if hits.is_empty() {
            let empty = adw::ActionRow::builder()
                .title("Нічого не знайдено")
                .subtitle("Спробуйте змінити пошуковий запит або фільтри.")
                .build();
            self.results_list.append(&empty);
            return;
        }

        for hit in hits {
            let subtitle = if hit.author.is_empty() {
                hit.description.clone()
            } else {
                format!("від {} · {}", hit.author, hit.description)
            };
            let row = adw::ActionRow::builder()
                .title(&hit.name)
                .subtitle(&subtitle)
                .subtitle_lines(2)
                .build();

            if kind == "server" {
                let join_btn = gtk4::Button::with_label("Приєднатися");
                join_btn.add_css_class("suggested-action");
                join_btn.set_valign(Align::Center);
                let this = self.clone();
                let addr = hit.id.clone();
                let name = hit.name.clone();
                join_btn.connect_clicked(move |_| this.prompt_join_server(&addr, &name));
                row.add_suffix(&join_btn);
            } else if source == "modrinth" {
                let details_btn = gtk4::Button::with_label("Детальніше");
                details_btn.set_valign(Align::Center);
                let this_d = self.clone();
                let pid_d = hit.id.clone();
                let pname_d = hit.name.clone();
                let kind_d = kind.to_owned();
                details_btn.connect_clicked(move |_| {
                    this_d.open_project_detail(&pid_d, &pname_d, &kind_d);
                });
                row.add_suffix(&details_btn);

                let install_btn = gtk4::Button::with_label("Встановити");
                install_btn.add_css_class("suggested-action");
                install_btn.set_valign(Align::Center);
                let this = self.clone();
                let project_id = hit.id.clone();
                let project_name = hit.name.clone();
                let kind = kind.to_owned();
                install_btn.connect_clicked(move |_| {
                    this.prompt_install(&project_id, &project_name, &kind);
                });
                row.add_suffix(&install_btn);
            }

            self.results_list.append(&row);
        }
    }

    fn open_link_dialog(&self) {
        let dlg = adw::MessageDialog::new(
            Some(&self.ctx.window),
            Some("Відкрити посилання Modrinth"),
            Some("Вставте URL проєкту Modrinth (наприклад, https://modrinth.com/mod/sodium)."),
        );
        let entry = gtk4::Entry::builder()
            .placeholder_text("https://modrinth.com/mod/...")
            .build();
        dlg.set_extra_child(Some(&entry));
        dlg.add_response("cancel", "Скасувати");
        dlg.add_response("open", "Відкрити");
        dlg.set_response_appearance("open", adw::ResponseAppearance::Suggested);

        let this = self.clone();
        dlg.connect_response(None, move |_, resp| {
            if resp == "open" {
                let url = entry.text().to_string();
                let this = this.clone();
                glib::spawn_future_local(async move {
                    match this
                        .ctx
                        .core
                        .call::<serde_json::Value>(json!({
                            "method": "discover",
                            "action": "resolve_link",
                            "url": url
                        }))
                        .await
                    {
                        Ok(val) => {
                            let id = val.get("id").and_then(|v| v.as_str()).unwrap_or_default();
                            let name = val.get("name").and_then(|v| v.as_str()).unwrap_or(id);
                            let kind = val.get("kind").and_then(|v| v.as_str()).unwrap_or("mod");
                            if !id.is_empty() {
                                this.prompt_install(id, name, kind);
                            }
                        }
                        Err(err) => this.ctx.show_toast(&err),
                    }
                });
            }
        });
        dlg.present();
    }

    fn open_project_detail(&self, project_id: &str, project_name: &str, kind: &str) {
        let this = self.clone();
        let pid = project_id.to_owned();
        let pname = project_name.to_owned();
        let kind = kind.to_owned();
        glib::spawn_future_local(async move {
            match this
                .ctx
                .core
                .call::<DiscoverProjectDetail>(json!({
                    "method": "discover",
                    "action": "project",
                    "project": pid,
                    "kind": kind
                }))
                .await
            {
                Ok(detail) => {
                    let dlg = adw::Window::builder()
                        .title(&pname)
                        .modal(true)
                        .transient_for(&this.ctx.window)
                        .default_width(680)
                        .default_height(560)
                        .build();
                    let toolbar = adw::ToolbarView::new();
                    let header = adw::HeaderBar::new();

                    let install_btn = gtk4::Button::with_label("Встановити");
                    install_btn.add_css_class("suggested-action");
                    let this_i = this.clone();
                    let pid_i = pid.clone();
                    let pname_i = pname.clone();
                    let kind_i = kind.clone();
                    let dlg_w = dlg.downgrade();
                    install_btn.connect_clicked(move |_| {
                        if let Some(d) = dlg_w.upgrade() {
                            d.close();
                        }
                        this_i.prompt_install(&pid_i, &pname_i, &kind_i);
                    });
                    header.pack_end(&install_btn);

                    if let Some(url) = detail.url.clone() {
                        let web_btn = gtk4::Button::with_label("Modrinth");
                        let win_c = this.ctx.window.clone();
                        web_btn.connect_clicked(move |_| {
                            gtk4::UriLauncher::new(&url).launch(
                                Some(&win_c),
                                gtk4::gio::Cancellable::NONE,
                                |_| {},
                            );
                        });
                        header.pack_start(&web_btn);
                    }
                    toolbar.add_top_bar(&header);

                    let body = gtk4::Box::new(Orientation::Vertical, 14);
                    body.set_margin_top(16);
                    body.set_margin_bottom(20);
                    body.set_margin_start(20);
                    body.set_margin_end(20);

                    let meta = format!(
                        "{} · {} завантажень · Оновлено {}",
                        detail.license.as_deref().unwrap_or("Невідома ліцензія"),
                        detail.downloads.unwrap_or(0),
                        detail.updated.as_deref().unwrap_or("—")
                    );
                    let meta_lbl = gtk4::Label::new(Some(&meta));
                    meta_lbl.set_halign(Align::Start);
                    meta_lbl.add_css_class("caption");
                    meta_lbl.add_css_class("muted-label");
                    body.append(&meta_lbl);

                    let desc_lbl = gtk4::Label::new(Some(&detail.description));
                    desc_lbl.set_halign(Align::Start);
                    desc_lbl.set_wrap(true);
                    body.append(&desc_lbl);

                    if let Some(img_url) = detail.gallery.clone() {
                        let pic = gtk4::Picture::new();
                        pic.set_size_request(-1, 220);
                        pic.set_content_fit(gtk4::ContentFit::Cover);
                        pic.add_css_class("screenshot-thumb");
                        body.append(&pic);
                        glib::spawn_future_local(async move {
                            if let Ok(Ok(bytes)) = runtime()
                                .spawn(async move {
                                    reqwest::get(&img_url)
                                        .await
                                        .ok()?
                                        .bytes()
                                        .await
                                        .ok()
                                })
                                .await
                                .map(|opt| opt.ok_or(()))
                            {
                                let gbytes = glib::Bytes::from_owned(bytes.to_vec());
                                if let Ok(tex) = gtk4::gdk::Texture::from_bytes(&gbytes) {
                                    pic.set_paintable(Some(&tex));
                                }
                            }
                        });
                    }

                    if !detail.body.trim().is_empty() {
                        let buf = gtk4::TextBuffer::new(None);
                        buf.set_text(&detail.body);
                        let tv = gtk4::TextView::with_buffer(&buf);
                        tv.set_editable(false);
                        tv.set_cursor_visible(false);
                        tv.set_wrap_mode(gtk4::WrapMode::WordChar);
                        tv.add_css_class("log-view");
                        body.append(&tv);
                    }

                    let scroll = gtk4::ScrolledWindow::new();
                    scroll.set_vexpand(true);
                    scroll.set_child(Some(&body));
                    toolbar.set_content(Some(&scroll));
                    dlg.set_content(Some(&toolbar));
                    dlg.present();
                }
                Err(err) => this.ctx.show_toast(&err),
            }
        });
    }

    fn prompt_join_server(&self, address: &str, name: &str) {
        let profiles = self.ctx.profiles.borrow().clone();
        if profiles.is_empty() {
            self.ctx
                .show_toast("Спочатку створіть профіль у бібліотеці для входу на сервер.");
            return;
        }
        let dlg = adw::MessageDialog::new(
            Some(&self.ctx.window),
            Some(&format!("Приєднатися до {name}")),
            Some(&format!("Адреса: {address}")),
        );
        let names: Vec<&str> = profiles.iter().map(|p| p.name.as_str()).collect();
        let drop = gtk4::DropDown::from_strings(&names);
        dlg.set_extra_child(Some(&drop));
        dlg.add_response("cancel", "Скасувати");
        dlg.add_response("join", "Грати");
        dlg.set_response_appearance("join", adw::ResponseAppearance::Suggested);

        let ctx = self.ctx.clone();
        let addr = address.to_owned();
        dlg.connect_response(None, move |_, resp| {
            if resp == "join" {
                if let Some(profile) = profiles.get(drop.selected() as usize) {
                    let ctx = ctx.clone();
                    let pid = profile.id.clone();
                    let addr = addr.clone();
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
                            ctx.show_toast(&err);
                        } else {
                            ctx.refresh_library();
                        }
                    });
                }
            }
        });
        dlg.present();
    }

    fn prompt_install(&self, project_id: &str, project_name: &str, kind: &str) {
        let is_modpack = kind == "modpack";
        let profiles = self.ctx.profiles.borrow().clone();
        if !is_modpack && profiles.is_empty() {
            self.ctx
                .show_toast("Спочатку створіть профіль у бібліотеці для встановлення контенту.");
            return;
        }

        let dlg = adw::Window::builder()
            .title(&format!("Встановити: {project_name}"))
            .modal(true)
            .transient_for(&self.ctx.window)
            .default_width(440)
            .default_height(380)
            .build();
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());

        let body = gtk4::Box::new(Orientation::Vertical, 12);
        body.set_margin_top(14);
        body.set_margin_bottom(14);
        body.set_margin_start(16);
        body.set_margin_end(16);

        let profile_drop = if !is_modpack {
            let names: Vec<&str> = profiles.iter().map(|p| p.name.as_str()).collect();
            let drop = gtk4::DropDown::from_strings(&names);
            let row = gtk4::Box::new(Orientation::Horizontal, 8);
            row.append(&gtk4::Label::new(Some("Профіль:")));
            drop.set_hexpand(true);
            row.append(&drop);
            body.append(&row);
            Some(drop)
        } else {
            None
        };

        let ver_list = gtk4::ListBox::new();
        ver_list.add_css_class("boxed-list");
        ver_list.set_selection_mode(gtk4::SelectionMode::None);
        let scroll = gtk4::ScrolledWindow::new();
        scroll.set_vexpand(true);
        scroll.set_child(Some(&ver_list));
        body.append(&scroll);

        toolbar.set_content(Some(&body));
        dlg.set_content(Some(&toolbar));

        let load_versions = {
            let ctx = self.ctx.clone();
            let project_id = project_id.to_owned();
            let project_name = project_name.to_owned();
            let kind = kind.to_owned();
            let ver_list = ver_list.clone();
            let profiles = profiles.clone();
            let profile_drop = profile_drop.clone();
            let dlg_weak = dlg.downgrade();
            move || {
                let target_profile = profile_drop
                    .as_ref()
                    .and_then(|d| profiles.get(d.selected() as usize))
                    .map(|p| p.id.clone());
                let ctx = ctx.clone();
                let project_id = project_id.clone();
                let project_name = project_name.clone();
                let kind = kind.clone();
                let ver_list = ver_list.clone();
                let dlg_weak = dlg_weak.clone();
                glib::spawn_future_local(async move {
                    while let Some(child) = ver_list.first_child() {
                        ver_list.remove(&child);
                    }
                    match ctx
                        .core
                        .call::<Vec<DiscoverVersion>>(json!({
                            "method": "discover",
                            "action": "versions",
                            "project": project_id,
                            "kind": kind,
                            "profile": target_profile,
                        }))
                        .await
                    {
                        Ok(versions) if !versions.is_empty() => {
                            for v in versions.into_iter().take(25) {
                                let sub = if v.game_versions.is_empty() {
                                    v.channel.clone()
                                } else {
                                    format!("{} · MC {}", v.channel, v.game_versions.join(", "))
                                };
                                let row = adw::ActionRow::builder()
                                    .title(&v.name)
                                    .subtitle(&sub)
                                    .build();
                                let btn = gtk4::Button::with_label("Встановити");
                                btn.add_css_class("suggested-action");
                                btn.set_valign(Align::Center);
                                let ctx_i = ctx.clone();
                                let pid_i = project_id.clone();
                                let pname_i = project_name.clone();
                                let kind_i = kind.clone();
                                let ver_id = v.id.clone();
                                let ver_name = v.name.clone();
                                let prof_i = target_profile.clone();
                                let dlg_w = dlg_weak.clone();
                                btn.connect_clicked(move |_| {
                                    let ctx = ctx_i.clone();
                                    let pid = pid_i.clone();
                                    let pname = pname_i.clone();
                                    let kind = kind_i.clone();
                                    let ver_id = ver_id.clone();
                                    let ver_name = ver_name.clone();
                                    let prof = prof_i.clone();
                                    let dlg_w = dlg_w.clone();
                                    glib::spawn_future_local(async move {
                                        match ctx
                                            .core
                                            .call::<serde_json::Value>(json!({
                                                "method": "discover",
                                                "action": "install",
                                                "project": pid,
                                                "version": ver_id,
                                                "kind": kind,
                                                "profile": prof,
                                            }))
                                            .await
                                        {
                                            Ok(_) => {
                                                ctx.show_toast(&format!(
                                                    "Встановлення «{pname}» ({ver_name}) додано в чергу."
                                                ));
                                                ctx.open_queue();
                                                ctx.refresh_library();
                                                if let Some(d) = dlg_w.upgrade() {
                                                    d.close();
                                                }
                                            }
                                            Err(err) => ctx.show_toast(&err),
                                        }
                                    });
                                });
                                row.add_suffix(&btn);
                                ver_list.append(&row);
                            }
                        }
                        Ok(_) => {
                            let empty = adw::ActionRow::builder()
                                .title("Сумісні версії не знайдено")
                                .build();
                            ver_list.append(&empty);
                        }
                        Err(err) => ctx.show_toast(&err),
                    }
                });
            }
        };

        load_versions();
        if let Some(drop) = profile_drop {
            drop.connect_selected_notify(move |_| load_versions());
        }
        dlg.present();
    }

    fn open_project_detail(&self, project_id: &str, project_name: &str, kind: &str) {
        let this = self.clone();
        let pid = project_id.to_owned();
        let pname = project_name.to_owned();
        let kind = kind.to_owned();
        glib::spawn_future_local(async move {
            match this
                .ctx
                .core
                .call::<DiscoverProjectDetail>(json!({
                    "method": "discover",
                    "action": "project",
                    "project": pid,
                    "kind": kind
                }))
                .await
            {
                Ok(detail) => {
                    let dlg = adw::Window::builder()
                        .title(&pname)
                        .modal(true)
                        .transient_for(&this.ctx.window)
                        .default_width(680)
                        .default_height(560)
                        .build();
                    let toolbar = adw::ToolbarView::new();
                    let header = adw::HeaderBar::new();

                    let install_btn = gtk4::Button::with_label("Встановити");
                    install_btn.add_css_class("suggested-action");
                    let this_i = this.clone();
                    let pid_i = pid.clone();
                    let pname_i = pname.clone();
                    let kind_i = kind.clone();
                    let dlg_w = dlg.downgrade();
                    install_btn.connect_clicked(move |_| {
                        if let Some(d) = dlg_w.upgrade() {
                            d.close();
                        }
                        this_i.prompt_install(&pid_i, &pname_i, &kind_i);
                    });
                    header.pack_end(&install_btn);

                    if let Some(url) = detail.url.clone() {
                        let web_btn = gtk4::Button::with_label("Modrinth");
                        let win_c = this.ctx.window.clone();
                        web_btn.connect_clicked(move |_| {
                            gtk4::UriLauncher::new(&url).launch(
                                Some(&win_c),
                                gtk4::gio::Cancellable::NONE,
                                |_| {},
                            );
                        });
                        header.pack_start(&web_btn);
                    }
                    toolbar.add_top_bar(&header);

                    let body = gtk4::Box::new(Orientation::Vertical, 14);
                    body.set_margin_top(16);
                    body.set_margin_bottom(20);
                    body.set_margin_start(20);
                    body.set_margin_end(20);

                    let meta = format!(
                        "{} · {} завантажень · Оновлено {}",
                        detail.license.as_deref().unwrap_or("Невідома ліцензія"),
                        detail.downloads.unwrap_or(0),
                        detail.updated.as_deref().unwrap_or("—")
                    );
                    let meta_lbl = gtk4::Label::new(Some(&meta));
                    meta_lbl.set_halign(Align::Start);
                    meta_lbl.add_css_class("caption");
                    meta_lbl.add_css_class("muted-label");
                    body.append(&meta_lbl);

                    let desc_lbl = gtk4::Label::new(Some(&detail.description));
                    desc_lbl.set_halign(Align::Start);
                    desc_lbl.set_wrap(true);
                    body.append(&desc_lbl);

                    if let Some(img_url) = detail.gallery.clone() {
                        let pic = gtk4::Picture::new();
                        pic.set_size_request(-1, 220);
                        pic.set_content_fit(gtk4::ContentFit::Cover);
                        pic.add_css_class("screenshot-thumb");
                        body.append(&pic);
                        glib::spawn_future_local(async move {
                            if let Ok(Ok(bytes)) = runtime()
                                .spawn(async move {
                                    reqwest::get(&img_url)
                                        .await
                                        .ok()?
                                        .bytes()
                                        .await
                                        .ok()
                                })
                                .await
                                .map(|opt| opt.ok_or(()))
                            {
                                let gbytes = glib::Bytes::from_owned(bytes.to_vec());
                                if let Ok(tex) = gtk4::gdk::Texture::from_bytes(&gbytes) {
                                    pic.set_paintable(Some(&tex));
                                }
                            }
                        });
                    }

                    if !detail.body.trim().is_empty() {
                        let buf = gtk4::TextBuffer::new(None);
                        buf.set_text(&detail.body);
                        let tv = gtk4::TextView::with_buffer(&buf);
                        tv.set_editable(false);
                        tv.set_cursor_visible(false);
                        tv.set_wrap_mode(gtk4::WrapMode::WordChar);
                        tv.add_css_class("log-view");
                        body.append(&tv);
                    }

                    let scroll = gtk4::ScrolledWindow::new();
                    scroll.set_vexpand(true);
                    scroll.set_child(Some(&body));
                    toolbar.set_content(Some(&scroll));
                    dlg.set_content(Some(&toolbar));
                    dlg.present();
                }
                Err(err) => this.ctx.show_toast(&err),
            }
        });
    }

    fn prompt_join_server(&self, address: &str, name: &str) {
        let profiles = self.ctx.profiles.borrow().clone();
        if profiles.is_empty() {
            self.ctx
                .show_toast("Спочатку створіть профіль у бібліотеці для входу на сервер.");
            return;
        }
        let dlg = adw::MessageDialog::new(
            Some(&self.ctx.window),
            Some(&format!("Приєднатися до {name}")),
            Some(&format!("Адреса: {address}")),
        );
        let names: Vec<&str> = profiles.iter().map(|p| p.name.as_str()).collect();
        let drop = gtk4::DropDown::from_strings(&names);
        dlg.set_extra_child(Some(&drop));
        dlg.add_response("cancel", "Скасувати");
        dlg.add_response("join", "Грати");
        dlg.set_response_appearance("join", adw::ResponseAppearance::Suggested);

        let ctx = self.ctx.clone();
        let addr = address.to_owned();
        dlg.connect_response(None, move |_, resp| {
            if resp == "join" {
                if let Some(profile) = profiles.get(drop.selected() as usize) {
                    let ctx = ctx.clone();
                    let pid = profile.id.clone();
                    let addr = addr.clone();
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
                            ctx.show_toast(&err);
                        } else {
                            ctx.refresh_library();
                        }
                    });
                }
            }
        });
        dlg.present();
    }
}
