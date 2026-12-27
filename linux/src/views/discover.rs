use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Duration;

use gtk4::{Align, Orientation, gdk, glib};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use serde_json::json;

use crate::core_client::runtime;
use crate::i18n::{current_language, tr, tr_args};
use crate::models::{DiscoverHit, DiscoverProjectDetail, DiscoverResponse, DiscoverVersion};
use crate::views::whats_new::render_markdown_into;
use crate::views::{AppContext, attach_escape_close, launch_web_url};

const MAX_GALLERY_IMAGE_BYTES: usize = 10 * 1024 * 1024;
const MAX_ICON_IMAGE_BYTES: usize = 2 * 1024 * 1024;
static GALLERY_HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

fn gallery_client() -> Option<&'static reqwest::Client> {
    if let Some(c) = GALLERY_HTTP_CLIENT.get() {
        return Some(c);
    }
    let client = reqwest::Client::builder()
        .user_agent("Gradient-Native-Linux")
        .https_only(true)
        .timeout(Duration::from_secs(15))
        .build()
        .ok()?;
    let _ = GALLERY_HTTP_CLIENT.set(client);
    GALLERY_HTTP_CLIENT.get()
}

async fn fetch_https_image_bytes(img_url: String, max_bytes: usize) -> Option<Vec<u8>> {
    if !url::Url::parse(&img_url)
        .is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some())
    {
        return None;
    }
    runtime()
        .spawn(async move {
            let client = gallery_client().ok_or(())?;
            let mut resp = client.get(&img_url).send().await.map_err(|_| ())?;
            if !resp.status().is_success() {
                return Err(());
            }
            if resp
                .content_length()
                .is_some_and(|len| len > max_bytes as u64)
            {
                return Err(());
            }
            let mut buf = Vec::new();
            while let Ok(Some(chunk)) = resp.chunk().await {
                if buf.len().saturating_add(chunk.len()) > max_bytes {
                    return Err(());
                }
                buf.extend_from_slice(&chunk);
            }
            Ok::<Vec<u8>, ()>(buf)
        })
        .await
        .ok()
        .and_then(Result::ok)
}

const LOADERS: [&str; 4] = ["fabric", "forge", "neoforge", "quilt"];

#[derive(Clone)]
pub struct DiscoverView {
    pub root: gtk4::Box,
    ctx: AppContext,
    search_entry: gtk4::SearchEntry,
    source_drop: gtk4::DropDown,
    kind_drop: gtk4::DropDown,
    sort_drop: gtk4::DropDown,
    version_entry: gtk4::SearchEntry,
    loader_drop: gtk4::DropDown,
    spinner: gtk4::Spinner,
    results_list: gtk4::ListBox,
    load_more_btn: gtk4::Button,
    loaded_once: Rc<RefCell<bool>>,
    search_gen: Rc<Cell<u64>>,
    next_offset: Rc<Cell<Option<u32>>>,
    icon_cache: Rc<RefCell<HashMap<String, gdk::Texture>>>,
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
        let header_title = gtk4::Label::new(Some(&tr("Каталог")));
        header_title.add_css_class("title-2");
        header_title.set_halign(Align::Start);
        header_title.set_valign(Align::Center);
        header_row.append(&header_title);

        let source_drop = gtk4::DropDown::from_strings(&["Modrinth", "CurseForge"]);
        source_drop.set_valign(Align::Center);
        header_row.append(&source_drop);

        let spinner = gtk4::Spinner::new();
        spinner.set_visible(false);
        spinner.set_valign(Align::Center);
        header_row.append(&spinner);

        let spacer = gtk4::Box::new(Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        header_row.append(&spacer);

        let link_btn = gtk4::Button::with_label(&tr("Відкрити посилання"));
        link_btn.set_valign(Align::Center);
        header_row.append(&link_btn);
        root.append(&header_row);

        let controls = gtk4::Box::new(Orientation::Vertical, 8);
        controls.add_css_class("surface-card");

        let search_row = gtk4::Box::new(Orientation::Horizontal, 8);
        let search_entry = gtk4::SearchEntry::builder()
            .placeholder_text(&tr("Пошук модпаків і модів..."))
            .hexpand(true)
            .build();
        search_row.append(&search_entry);

        let search_btn = gtk4::Button::with_label(&tr("Знайти"));
        search_btn.add_css_class("suggested-action");
        search_row.append(&search_btn);
        controls.append(&search_row);

        let filter_row = gtk4::Box::new(Orientation::Horizontal, 8);
        let kind_drop = gtk4::DropDown::from_strings(&[
            &tr("Модпаки"),
            &tr("Моди"),
            &tr("Пакети ресурсів"),
            &tr("Шейдери"),
            &tr("Пакети даних"),
            &tr("Сервери"),
        ]);
        filter_row.append(&kind_drop);

        let sort_drop = gtk4::DropDown::from_strings(&[
            &tr("Завантаження"),
            &tr("Релевантність"),
            &tr("Оновлення"),
            &tr("Нові"),
        ]);
        filter_row.append(&sort_drop);

        let version_entry = gtk4::SearchEntry::builder()
            .placeholder_text(&tr("Версія Minecraft"))
            .width_chars(16)
            .search_delay(500)
            .build();
        filter_row.append(&version_entry);

        let mut loader_names = vec![tr("Усі завантажувачі")];
        loader_names.extend(LOADERS.iter().map(|key| crate::views::loader_display_name(key).to_owned()));
        let loader_names: Vec<&str> = loader_names.iter().map(String::as_str).collect();
        let loader_drop = gtk4::DropDown::from_strings(&loader_names);
        filter_row.append(&loader_drop);
        controls.append(&filter_row);
        root.append(&controls);

        let results_container = gtk4::Box::new(Orientation::Vertical, 12);
        let results_list = gtk4::ListBox::new();
        results_list.add_css_class("boxed-list");
        results_list.set_selection_mode(gtk4::SelectionMode::None);
        results_container.append(&results_list);

        let load_more_btn = gtk4::Button::with_label(&tr("Завантажити ще"));
        load_more_btn.add_css_class("pill");
        load_more_btn.set_halign(Align::Center);
        load_more_btn.set_visible(false);
        results_container.append(&load_more_btn);

        let scroll = gtk4::ScrolledWindow::new();
        scroll.set_vexpand(true);
        scroll.set_child(Some(&results_container));
        root.append(&scroll);

        let view = Self {
            root,
            ctx,
            search_entry,
            source_drop,
            kind_drop,
            sort_drop,
            version_entry,
            loader_drop,
            spinner,
            results_list,
            load_more_btn: load_more_btn.clone(),
            loaded_once: Rc::new(RefCell::new(false)),
            search_gen: Rc::new(Cell::new(0)),
            next_offset: Rc::new(Cell::new(None)),
            icon_cache: Rc::new(RefCell::new(HashMap::new())),
        };

        {
            let v = view.clone();
            load_more_btn.connect_clicked(move |_| v.load_more());
        }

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
            view.kind_drop.connect_selected_notify(move |_| {
                v.update_filter_visibility();
                v.search();
            });
        }
        {
            let v = view.clone();
            view.sort_drop.connect_selected_notify(move |_| v.search());
        }
        {
            let v = view.clone();
            view.version_entry.connect_search_changed(move |_| v.search());
        }
        {
            let v = view.clone();
            view.loader_drop.connect_selected_notify(move |_| v.search());
        }

        view
    }

    /// Версія не стосується серверів, а завантажувач — лише модпаків і модів.
    fn update_filter_visibility(&self) {
        let kind = self.selected_kind();
        self.version_entry.set_visible(kind != "server");
        self.loader_drop.set_visible(matches!(kind, "modpack" | "mod"));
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
            4 => "datapack",
            5 => "server",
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
        self.next_offset.set(None);
        self.load_more_btn.set_visible(false);
        self.run_search(None, false);
    }

    fn load_more(&self) {
        let Some(offset) = self.next_offset.get() else {
            return;
        };
        self.load_more_btn.set_sensitive(false);
        self.run_search(Some(offset), true);
    }

    fn run_search(&self, offset: Option<u32>, append: bool) {
        let query = self.search_entry.text().to_string();
        let source = self.selected_source();
        let kind = self.selected_kind();
        let sort = self.selected_sort();
        let version = Some(self.version_entry.text().trim().to_owned())
            .filter(|version| kind != "server" && !version.is_empty());
        let loader = (self.loader_drop.selected() as usize)
            .checked_sub(1)
            .and_then(|index| LOADERS.get(index))
            .filter(|_| matches!(kind, "modpack" | "mod"));
        let gen = self.search_gen.get().wrapping_add(1);
        self.search_gen.set(gen);
        self.spinner.set_visible(true);
        self.spinner.start();

        let this = self.clone();
        glib::spawn_future_local(async move {
            let mut payload = json!({
                "method": "discover",
                "action": "search",
                "source": source,
                "query": query,
                "kind": kind,
                "sort": sort,
            });
            if let Some(version) = version {
                payload["game_version"] = json!(version);
            }
            if let Some(loader) = loader {
                payload["loader"] = json!(loader);
            }
            if let Some(off) = offset {
                payload["offset"] = json!(off.to_string());
            }
            let res = this.ctx.core.call::<DiscoverResponse>(payload).await;
            if this.search_gen.get() != gen {
                return;
            }
            this.spinner.stop();
            this.spinner.set_visible(false);
            this.load_more_btn.set_sensitive(true);
            match res {
                Ok(resp) => {
                    this.next_offset.set(resp.next_offset);
                    this.load_more_btn.set_visible(resp.next_offset.is_some());
                    this.render_hits(&resp.hits, kind, source, append);
                }
                Err(err) => {
                    if append {
                        this.ctx.show_error(&err);
                    } else {
                        this.next_offset.set(None);
                        this.load_more_btn.set_visible(false);
                        this.render_error(&err);
                    }
                }
            }
        });
    }

    fn render_error(&self, err: &str) {
        while let Some(child) = self.results_list.first_child() {
            self.results_list.remove(&child);
        }
        let row = adw::ActionRow::builder()
            .use_markup(false)
            .title(&tr("Не вдалося завантажити каталог"))
            .subtitle(err)
            .build();
        self.results_list.append(&row);
    }

    fn render_hits(&self, hits: &[DiscoverHit], kind: &str, source: &str, append: bool) {
        if !append {
            while let Some(child) = self.results_list.first_child() {
                self.results_list.remove(&child);
            }
            if hits.is_empty() {
                let empty_box = gtk4::Box::new(Orientation::Vertical, 10);
                empty_box.set_margin_top(32);
                empty_box.set_margin_bottom(32);
                empty_box.set_margin_start(24);
                empty_box.set_margin_end(24);
                empty_box.set_halign(Align::Center);

                let icon = gtk4::Image::from_icon_name("system-search-symbolic");
                icon.set_pixel_size(36);
                icon.add_css_class("dim-label");
                empty_box.append(&icon);

                let title = gtk4::Label::new(Some(&tr("Нічого не знайдено")));
                title.add_css_class("title-3");
                empty_box.append(&title);

                let desc = gtk4::Label::new(Some(&tr("Спробуйте змінити пошуковий запит або фільтри.")));
                desc.add_css_class("muted-label");
                desc.set_wrap(true);
                desc.set_justify(gtk4::Justification::Center);
                desc.set_max_width_chars(48);
                empty_box.append(&desc);

                let reset_btn = gtk4::Button::with_label(&tr("Скинути фільтри"));
                reset_btn.add_css_class("pill");
                reset_btn.set_halign(Align::Center);
                reset_btn.set_margin_top(4);
                let this = self.clone();
                reset_btn.connect_clicked(move |_| {
                    this.search_entry.set_text("");
                    this.sort_drop.set_selected(0);
                    this.version_entry.set_text("");
                    this.loader_drop.set_selected(0);
                    this.search();
                });
                empty_box.append(&reset_btn);

                let empty_row = gtk4::ListBoxRow::new();
                empty_row.set_activatable(false);
                empty_row.set_selectable(false);
                empty_row.set_child(Some(&empty_box));
                self.results_list.append(&empty_row);
                return;
            }
        }

        for hit in hits {
            let line = gtk4::Box::new(Orientation::Horizontal, 12);
            line.set_margin_top(10);
            line.set_margin_bottom(10);
            line.set_margin_start(12);
            line.set_margin_end(12);

            let info = gtk4::Box::new(Orientation::Vertical, 4);
            info.set_hexpand(true);
            info.set_valign(Align::Center);
            let heading = gtk4::Box::new(Orientation::Horizontal, 8);
            let name_lbl = gtk4::Label::new(Some(&hit.name));
            name_lbl.add_css_class("heading");
            name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            heading.append(&name_lbl);
            if !hit.author.is_empty() {
                let author = gtk4::Label::new(Some(&format!("{} {}", tr("від"), hit.author)));
                author.add_css_class("caption");
                author.add_css_class("muted-label");
                author.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                heading.append(&author);
            }
            info.append(&heading);
            if !hit.description.is_empty() {
                let description = gtk4::Label::new(Some(&hit.description));
                description.set_xalign(0.0);
                description.set_wrap(true);
                description.set_lines(2);
                description.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                info.append(&description);
            }
            if !hit.categories.is_empty() {
                let categories = gtk4::Box::new(Orientation::Horizontal, 6);
                for category in hit.categories.iter().take(3) {
                    let pill = gtk4::Label::new(Some(category));
                    pill.add_css_class("pill-badge");
                    pill.add_css_class("badge-loader");
                    categories.append(&pill);
                }
                info.append(&categories);
            }

            let icon_pic = gtk4::Picture::new();
            icon_pic.set_size_request(36, 36);
            icon_pic.set_content_fit(gtk4::ContentFit::Cover);
            icon_pic.add_css_class("avatar-image");
            icon_pic.set_valign(Align::Center);
            if let Some(icon_url) = hit.icon.clone().filter(|u| !u.is_empty()) {
                if let Some(tex) = self.icon_cache.borrow().get(&icon_url).cloned() {
                    icon_pic.set_paintable(Some(&tex));
                } else {
                    let pic_c = icon_pic.clone();
                    let cache_c = self.icon_cache.clone();
                    glib::spawn_future_local(async move {
                        if let Some(bytes) =
                            fetch_https_image_bytes(icon_url.clone(), MAX_ICON_IMAGE_BYTES).await
                        {
                            let gbytes = glib::Bytes::from_owned(bytes);
                            if let Ok(tex) = gdk::Texture::from_bytes(&gbytes) {
                                pic_c.set_paintable(Some(&tex));
                                cache_c.borrow_mut().insert(icon_url, tex);
                            }
                        }
                    });
                }
                line.append(&icon_pic);
            } else {
                let fallback = gtk4::Image::from_icon_name("application-x-addon-symbolic");
                fallback.set_pixel_size(32);
                line.append(&fallback);
            }
            line.append(&info);

            if let Some(downloads) = hit.downloads {
                let dl = gtk4::Label::new(Some(&format!("↓ {}", format_compact_count(downloads))));
                dl.add_css_class("pill-badge");
                dl.add_css_class("badge-loader");
                dl.set_valign(Align::Center);
                line.append(&dl);
            }

            if kind == "server" {
                let join_btn = gtk4::Button::with_label(&tr("Приєднатися"));
                join_btn.add_css_class("suggested-action");
                join_btn.set_valign(Align::Center);
                let this = self.clone();
                let addr = hit.id.clone();
                let name = hit.name.clone();
                join_btn.connect_clicked(move |_| this.prompt_join_server(&addr, &name));
                line.append(&join_btn);
            } else {
                let details_btn = gtk4::Button::with_label(&tr("Детальніше"));
                details_btn.set_valign(Align::Center);
                let this_d = self.clone();
                let pid_d = hit.id.clone();
                let pname_d = hit.name.clone();
                let kind_d = kind.to_owned();
                let source_d = source.to_owned();
                details_btn.connect_clicked(move |_| {
                    this_d.open_project_detail(&pid_d, &pname_d, &kind_d, &source_d);
                });
                line.append(&details_btn);

                let install_btn = gtk4::Button::with_label(&tr("Встановити"));
                install_btn.add_css_class("suggested-action");
                install_btn.set_valign(Align::Center);
                let this = self.clone();
                let project_id = hit.id.clone();
                let project_name = hit.name.clone();
                let kind = kind.to_owned();
                let source_i = source.to_owned();
                install_btn.connect_clicked(move |_| {
                    this.prompt_install(&project_id, &project_name, &kind, &source_i);
                });
                line.append(&install_btn);
            }

            let row = gtk4::ListBoxRow::new();
            row.set_activatable(false);
            row.set_child(Some(&line));
            self.results_list.append(&row);
        }
    }

    fn open_link_dialog(&self) {
        let dlg = adw::MessageDialog::new(
            Some(&self.ctx.window),
            Some(&tr("Відкрити посилання Modrinth")),
            Some(&tr("Вставте URL проєкту Modrinth (наприклад, https://modrinth.com/mod/sodium).")),
        );
        let entry = gtk4::Entry::builder()
            .placeholder_text("https://modrinth.com/mod/...")
            .activates_default(true)
            .build();
        dlg.set_extra_child(Some(&entry));
        dlg.add_response("cancel", &tr("Скасувати"));
        dlg.add_response("open", &tr("Відкрити"));
        dlg.set_default_response(Some("open"));
        dlg.set_close_response("cancel");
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
                            let source = val.get("source").and_then(|v| v.as_str()).unwrap_or("modrinth");
                            if !id.is_empty() {
                                this.prompt_install(id, name, kind, source);
                            }
                        }
                        Err(err) => this.ctx.show_error(&err),
                    }
                });
            }
        });
        dlg.present();
    }

    fn open_project_detail(&self, project_id: &str, project_name: &str, kind: &str, source: &str) {
        let this = self.clone();
        let pid = project_id.to_owned();
        let pname = project_name.to_owned();
        let kind = kind.to_owned();
        let source = source.to_owned();
        glib::spawn_future_local(async move {
            match this
                .ctx
                .core
                .call::<DiscoverProjectDetail>(json!({
                    "method": "discover",
                    "action": "project",
                    "project": pid,
                    "kind": kind,
                    "source": source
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
                    attach_escape_close(&dlg);
                    let toolbar = adw::ToolbarView::new();
                    let header = adw::HeaderBar::new();

                    let install_btn = gtk4::Button::with_label(&tr("Встановити"));
                    install_btn.add_css_class("suggested-action");
                    let this_i = this.clone();
                    let pid_i = pid.clone();
                    let pname_i = pname.clone();
                    let kind_i = kind.clone();
                    let source_i = source.clone();
                    let dlg_w = dlg.downgrade();
                    install_btn.connect_clicked(move |_| {
                        if let Some(d) = dlg_w.upgrade() {
                            d.close();
                        }
                        this_i.prompt_install(&pid_i, &pname_i, &kind_i, &source_i);
                    });
                    header.pack_end(&install_btn);

                    if let Some(url) = detail.url.clone() {
                        let web_label = if source == "curseforge" {
                            "CurseForge"
                        } else {
                            "Modrinth"
                        };
                        let web_btn = gtk4::Button::with_label(web_label);
                        let ctx_w = this.ctx.clone();
                        web_btn.connect_clicked(move |_| {
                            if let Err(err) = launch_web_url(&ctx_w.window, &url) {
                                ctx_w.show_error(&err);
                            }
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
                        "{} · {} {} · {} {}",
                        detail.license.as_deref().unwrap_or(&tr("Невідома ліцензія")),
                        detail.downloads.unwrap_or(0),
                        tr("завантажень"),
                        tr("Оновлено"),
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

                    let mut gallery_urls = detail.gallery_images.clone();
                    if gallery_urls.is_empty() {
                        if let Some(single) = detail.gallery.clone() {
                            gallery_urls.push(single);
                        }
                    }
                    if !gallery_urls.is_empty() {
                        let gallery_scroll = gtk4::ScrolledWindow::new();
                        gallery_scroll.set_policy(
                            gtk4::PolicyType::Automatic,
                            gtk4::PolicyType::Never,
                        );
                        let gallery_box = gtk4::Box::new(Orientation::Horizontal, 10);
                        gallery_scroll.set_child(Some(&gallery_box));
                        body.append(&gallery_scroll);

                        for img_url in gallery_urls.into_iter().take(12) {
                            let pic = gtk4::Picture::new();
                            pic.set_size_request(320, 180);
                            pic.set_content_fit(gtk4::ContentFit::Cover);
                            pic.add_css_class("screenshot-thumb");
                            gallery_box.append(&pic);
                            glib::spawn_future_local(async move {
                                if let Some(bytes) =
                                    fetch_https_image_bytes(img_url, MAX_GALLERY_IMAGE_BYTES).await
                                {
                                    let gbytes = glib::Bytes::from_owned(bytes);
                                    if let Ok(tex) = gdk::Texture::from_bytes(&gbytes) {
                                        pic.set_paintable(Some(&tex));
                                    }
                                }
                            });
                        }
                    }

                    if !detail.body.trim().is_empty() {
                        let md_box = gtk4::Box::new(Orientation::Vertical, 6);
                        render_markdown_into(&md_box, &detail.body);
                        body.append(&md_box);
                    }

                    let scroll = gtk4::ScrolledWindow::new();
                    scroll.set_vexpand(true);
                    scroll.set_child(Some(&body));
                    toolbar.set_content(Some(&scroll));
                    dlg.set_content(Some(&toolbar));
                    dlg.present();
                }
                Err(err) => this.ctx.show_error(&err),
            }
        });
    }

    fn prompt_join_server(&self, address: &str, name: &str) {
        let profiles = self.ctx.profiles.borrow().clone();
        if profiles.is_empty() {
            self.ctx
                .show_toast(&tr("Спочатку створіть профіль у бібліотеці для входу на сервер."));
            return;
        }
        let dlg = adw::MessageDialog::new(
            Some(&self.ctx.window),
            Some(&tr_args("Приєднатися до {0}", &[&name])),
            Some(&tr_args("Адреса: {0}", &[&address])),
        );
        let names: Vec<&str> = profiles.iter().map(|p| p.name.as_str()).collect();
        let drop = gtk4::DropDown::from_strings(&names);
        dlg.set_extra_child(Some(&drop));
        dlg.add_response("cancel", &tr("Скасувати"));
        dlg.add_response("join", &tr("Грати"));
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
                            ctx.show_error(&err);
                        } else {
                            ctx.refresh_library();
                        }
                    });
                }
            }
        });
        dlg.present();
    }

    fn prompt_install(&self, project_id: &str, project_name: &str, kind: &str, source: &str) {
        let is_modpack = kind == "modpack";
        let mut profiles = self.ctx.profiles.borrow().clone();
        if !is_modpack && profiles.is_empty() {
            self.ctx
                .show_toast(&tr("Спочатку створіть профіль у бібліотеці для встановлення контенту."));
            return;
        }

        if !is_modpack {
            profiles.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
            let dlg = adw::Window::builder()
                .title(&format!("{} {project_name}", tr("Встановити")))
                .modal(true)
                .transient_for(&self.ctx.window)
                .default_width(480)
                .default_height(420)
                .build();
            attach_escape_close(&dlg);
            let toolbar = adw::ToolbarView::new();
            toolbar.add_top_bar(&adw::HeaderBar::new());

            let list = gtk4::ListBox::new();
            list.add_css_class("boxed-list");
            list.set_selection_mode(gtk4::SelectionMode::None);

            for profile in profiles {
                let row = adw::ActionRow::builder()
                    .use_markup(false)
                    .title(&profile.name)
                    .subtitle(&format!("{} · {}", profile.version, crate::views::loader_display_name(&profile.loader)))
                    .build();
                if let Some(icon_path) = profile.icon.as_deref() {
                    if let Some(tex) = crate::views::texture_from_path(icon_path) {
                        let img = gtk4::Image::from_paintable(Some(&tex));
                        img.set_pixel_size(32);
                        row.add_prefix(&img);
                    } else {
                        row.add_prefix(&gtk4::Image::from_icon_name("application-x-executable-symbolic"));
                    }
                } else {
                    row.add_prefix(&gtk4::Image::from_icon_name("application-x-executable-symbolic"));
                }

                if profile.running {
                    let lbl = gtk4::Label::new(Some(&tr("Запущено")));
                    lbl.add_css_class("dim-label");
                    lbl.set_valign(Align::Center);
                    row.add_suffix(&lbl);
                } else if profile.quarantined {
                    let lbl = gtk4::Label::new(Some(&tr("Несумісно")));
                    lbl.add_css_class("dim-label");
                    lbl.set_valign(Align::Center);
                    row.add_suffix(&lbl);
                } else {
                    let btn = gtk4::Button::with_label(&tr("Встановити"));
                    btn.add_css_class("suggested-action");
                    btn.set_valign(Align::Center);
                    let this_i = self.clone();
                    let pid_i = project_id.to_owned();
                    let pname_i = project_name.to_owned();
                    let kind_i = kind.to_owned();
                    let source_i = source.to_owned();
                    let prof_id = profile.id.clone();
                    let btn_c = btn.clone();
                    let dlg_parent = dlg.downgrade();
                    btn.connect_clicked(move |_| {
                        btn_c.set_sensitive(false);
                        btn_c.set_label(&tr("Завантаження…"));
                        let this = this_i.clone();
                        let pid = pid_i.clone();
                        let pname = pname_i.clone();
                        let kind = kind_i.clone();
                        let source = source_i.clone();
                        let prof = prof_id.clone();
                        let btn_u = btn_c.clone();
                        let dlg_parent = dlg_parent.clone();
                        glib::spawn_future_local(async move {
                            match this
                                .ctx
                                .core
                                .call::<Vec<DiscoverVersion>>(json!({
                                    "method": "discover",
                                    "action": "versions",
                                    "project": pid,
                                    "kind": kind,
                                    "source": source,
                                    "profile": prof,
                                }))
                                .await
                            {
                                Ok(versions) if versions.is_empty() => {
                                    btn_u.set_label(&tr("Несумісно"));
                                }
                                Ok(versions) if versions.len() == 1 => {
                                    btn_u.set_label(&tr("Встановлюємо…"));
                                    let first = &versions[0];
                                    match this
                                        .ctx
                                        .core
                                        .call::<serde_json::Value>(json!({
                                            "method": "discover",
                                            "action": "install",
                                            "project": pid,
                                            "version": first.id,
                                            "kind": kind,
                                            "source": source,
                                            "profile": prof,
                                        }))
                                        .await
                                    {
                                        Ok(_) => {
                                            btn_u.set_label(&tr("Встановлено"));
                                            this.ctx.refresh_library();
                                        }
                                        Err(err) => {
                                            this.ctx.show_error(&err);
                                            btn_u.set_sensitive(true);
                                            btn_u.set_label(&tr("Встановити"));
                                        }
                                    }
                                }
                                Ok(versions) => {
                                    btn_u.set_sensitive(true);
                                    btn_u.set_label(&tr("Встановити"));
                                    if let Some(d) = dlg_parent.upgrade() {
                                        d.close();
                                    }
                                    this.open_mod_version_picker(
                                        &pid,
                                        &pname,
                                        &kind,
                                        &source,
                                        &prof,
                                        versions,
                                    );
                                }
                                Err(err) => {
                                    this.ctx.show_error(&err);
                                    btn_u.set_sensitive(true);
                                    btn_u.set_label(&tr("Встановити"));
                                }
                            }
                        });
                    });
                    row.add_suffix(&btn);
                }
                list.append(&row);
            }

            let scroll = gtk4::ScrolledWindow::new();
            scroll.set_vexpand(true);
            scroll.set_margin_top(12);
            scroll.set_margin_bottom(12);
            scroll.set_margin_start(16);
            scroll.set_margin_end(16);
            scroll.set_child(Some(&list));
            toolbar.set_content(Some(&scroll));
            dlg.set_content(Some(&toolbar));
            dlg.present();
            return;
        }

        let dlg = adw::Window::builder()
            .title(&format!("{}: {project_name}", tr("Встановити")))
            .modal(true)
            .transient_for(&self.ctx.window)
            .default_width(440)
            .default_height(380)
            .build();
        attach_escape_close(&dlg);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());

        let body = gtk4::Box::new(Orientation::Vertical, 12);
        body.set_margin_top(14);
        body.set_margin_bottom(14);
        body.set_margin_start(16);
        body.set_margin_end(16);

        let ver_list = gtk4::ListBox::new();
        ver_list.add_css_class("boxed-list");
        ver_list.set_selection_mode(gtk4::SelectionMode::None);
        let scroll = gtk4::ScrolledWindow::new();
        scroll.set_vexpand(true);
        scroll.set_child(Some(&ver_list));
        body.append(&scroll);

        toolbar.set_content(Some(&body));
        dlg.set_content(Some(&toolbar));

        {
            let ctx = self.ctx.clone();
            let project_id = project_id.to_owned();
            let project_name = project_name.to_owned();
            let kind = kind.to_owned();
            let source = source.to_owned();
            let ver_list = ver_list.clone();
            let dlg_weak = dlg.downgrade();
            glib::spawn_future_local(async move {
                match ctx
                    .core
                    .call::<Vec<DiscoverVersion>>(json!({
                        "method": "discover",
                        "action": "versions",
                        "project": project_id,
                        "kind": kind,
                        "source": source,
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
                                .use_markup(false)
                                .title(&v.name)
                                .subtitle(&sub)
                                .build();
                            let btn = gtk4::Button::with_label(&tr("Встановити"));
                            btn.add_css_class("suggested-action");
                            btn.set_valign(Align::Center);
                            let ctx_i = ctx.clone();
                            let pid_i = project_id.clone();
                            let pname_i = project_name.clone();
                            let kind_i = kind.clone();
                            let source_i = source.clone();
                            let ver_id = v.id.clone();
                            let ver_name = v.name.clone();
                            let dlg_w = dlg_weak.clone();
                            btn.connect_clicked(move |_| {
                                let ctx = ctx_i.clone();
                                let pid = pid_i.clone();
                                let pname = pname_i.clone();
                                let kind = kind_i.clone();
                                let source = source_i.clone();
                                let ver_id = ver_id.clone();
                                let ver_name = ver_name.clone();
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
                                            "source": source,
                                        }))
                                        .await
                                    {
                                        Ok(_) => {
                                            ctx.show_toast(&tr_args("Встановлення «{0}» ({1}) додано в чергу.", &[&pname, &ver_name]));
                                            ctx.open_queue();
                                            ctx.refresh_library();
                                            if let Some(d) = dlg_w.upgrade() {
                                                d.close();
                                            }
                                        }
                                        Err(err) => ctx.show_error(&err),
                                    }
                                });
                            });
                            row.add_suffix(&btn);
                            ver_list.append(&row);
                        }
                    }
                    Ok(_) => {
                        let empty = adw::ActionRow::builder()
                            .use_markup(false)
                            .title(&tr("Сумісні версії не знайдено"))
                            .build();
                        ver_list.append(&empty);
                    }
                    Err(err) => ctx.show_error(&err),
                }
            });
        }
        dlg.present();
    }

    fn open_mod_version_picker(
        &self,
        project_id: &str,
        project_name: &str,
        kind: &str,
        source: &str,
        profile_id: &str,
        versions: Vec<DiscoverVersion>,
    ) {
        let dlg = adw::Window::builder()
            .title(&format!("{}: {project_name}", tr("Оберіть версію")))
            .modal(true)
            .transient_for(&self.ctx.window)
            .default_width(460)
            .default_height(420)
            .build();
        attach_escape_close(&dlg);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());

        let ver_list = gtk4::ListBox::new();
        ver_list.add_css_class("boxed-list");
        ver_list.set_selection_mode(gtk4::SelectionMode::None);

        let dlg_weak = dlg.downgrade();
        for v in versions.into_iter().take(30) {
            let sub = if v.game_versions.is_empty() {
                v.channel.clone()
            } else {
                format!("{} · MC {}", v.channel, v.game_versions.join(", "))
            };
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(&v.name)
                .subtitle(&sub)
                .build();
            let btn = gtk4::Button::with_label(&tr("Встановити"));
            btn.add_css_class("suggested-action");
            btn.set_valign(Align::Center);

            let ctx = self.ctx.clone();
            let pid = project_id.to_owned();
            let pname = project_name.to_owned();
            let kind = kind.to_owned();
            let source = source.to_owned();
            let prof = profile_id.to_owned();
            let ver_id = v.id.clone();
            let ver_name = v.name.clone();
            let dlg_w = dlg_weak.clone();
            btn.connect_clicked(move |b| {
                b.set_sensitive(false);
                b.set_label(&tr("Встановлюємо…"));
                let ctx = ctx.clone();
                let pid = pid.clone();
                let pname = pname.clone();
                let kind = kind.clone();
                let source = source.clone();
                let prof = prof.clone();
                let ver_id = ver_id.clone();
                let ver_name = ver_name.clone();
                let dlg_w = dlg_w.clone();
                let b = b.clone();
                glib::spawn_future_local(async move {
                    match ctx
                        .core
                        .call::<serde_json::Value>(json!({
                            "method": "discover",
                            "action": "install",
                            "project": pid,
                            "version": ver_id,
                            "kind": kind,
                            "source": source,
                            "profile": prof,
                        }))
                        .await
                    {
                        Ok(_) => {
                            ctx.show_toast(&format!(
                                "«{pname}» ({ver_name}) {}",
                                tr("успішно встановлено")
                            ));
                            ctx.refresh_library();
                            if let Some(d) = dlg_w.upgrade() {
                                d.close();
                            }
                        }
                        Err(err) => {
                            b.set_sensitive(true);
                            b.set_label(&tr("Встановити"));
                            ctx.show_error(&err);
                        }
                    }
                });
            });
            row.add_suffix(&btn);
            ver_list.append(&row);
        }

        let scroll = gtk4::ScrolledWindow::new();
        scroll.set_vexpand(true);
        scroll.set_margin_top(12);
        scroll.set_margin_bottom(12);
        scroll.set_margin_start(16);
        scroll.set_margin_end(16);
        scroll.set_child(Some(&ver_list));
        toolbar.set_content(Some(&scroll));
        dlg.set_content(Some(&toolbar));
        dlg.present();
    }
}

fn format_compact_count(count: u64) -> String {
    let short = |divisor: f64| {
        let text = format!("{:.1}", count as f64 / divisor);
        let text = text.strip_suffix(".0").unwrap_or(&text);
        if current_language() == "en" { text.to_owned() } else { text.replace('.', ",") }
    };
    if count >= 999_950_000 {
        tr_args("{0} млрд", &[&short(1_000_000_000.0)])
    } else if count >= 999_950 {
        tr_args("{0} млн", &[&short(1_000_000.0)])
    } else if count >= 1_000 {
        tr_args("{0} тис.", &[&short(1_000.0)])
    } else {
        count.to_string()
    }
}
