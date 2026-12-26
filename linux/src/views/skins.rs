use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gtk4::{Align, Orientation, gio, glib};
use gtk4::prelude::*;
use serde_json::json;

use crate::i18n::tr;
use crate::models::{SkinLibraryResponse, SkinPreview};
use crate::views::{AppContext, confirm_dialog, texture_from_base64_png};

#[derive(Clone)]
pub struct SkinsView {
    pub root: gtk4::Box,
    ctx: AppContext,
    preview_picture: gtk4::Picture,
    player_label: gtk4::Label,
    variant_drop: gtk4::DropDown,
    skins_flow: gtk4::FlowBox,
    capes_flow: gtk4::FlowBox,
    library_section: gtk4::Box,
    loaded: Rc<Cell<bool>>,
    loading: Rc<Cell<bool>>,
}

impl SkinsView {
    pub fn new(ctx: AppContext) -> Self {
        let root = gtk4::Box::new(Orientation::Vertical, 0);

        let content = gtk4::Box::new(Orientation::Vertical, 20);
        content.set_margin_top(20);
        content.set_margin_bottom(24);
        content.set_margin_start(24);
        content.set_margin_end(24);

        let header = gtk4::Box::new(Orientation::Horizontal, 12);
        let title = gtk4::Label::new(Some(&tr("Скін Minecraft")));
        title.add_css_class("title-2");
        title.set_halign(Align::Start);
        title.set_hexpand(true);
        header.append(&title);

        let refresh_btn = gtk4::Button::from_icon_name("view-refresh-symbolic");
        refresh_btn.set_tooltip_text(Some(&tr("Оновити скіни")));
        let zoom_btn = gtk4::ToggleButton::with_label(&tr("Збільшити прев’ю"));
        header.append(&zoom_btn);
        header.append(&refresh_btn);
        content.append(&header);

        // Current skin card
        let hero = gtk4::Box::new(Orientation::Horizontal, 20);
        hero.add_css_class("surface-card");

        let preview_frame = gtk4::Box::new(Orientation::Vertical, 0);
        preview_frame.add_css_class("skin-preview-box");
        let preview_picture = gtk4::Picture::new();
        preview_picture.set_size_request(128, 220);
        preview_picture.set_can_shrink(true);
        preview_frame.append(&preview_picture);
        hero.append(&preview_frame);

        let controls = gtk4::Box::new(Orientation::Vertical, 12);
        controls.set_valign(Align::Center);
        controls.set_hexpand(true);

        let player_label = gtk4::Label::new(Some(&tr("Поточний скін")));
        player_label.set_halign(Align::Start);
        player_label.add_css_class("title-3");
        controls.append(&player_label);

        let hint = gtk4::Label::new(Some(
            &tr("Перетягніть PNG-файл (64×64 або 64×32) у вікно або виберіть файл вручну."),
        ));
        hint.set_halign(Align::Start);
        hint.set_wrap(true);
        hint.add_css_class("muted-label");
        controls.append(&hint);

        let variant_box = gtk4::Box::new(Orientation::Horizontal, 10);
        variant_box.append(&gtk4::Label::new(Some(&tr("Модель рук:"))));
        let variant_drop = gtk4::DropDown::from_strings(&[&tr("Звичайна (Classic)"), &tr("Тонка (Slim)")]);
        variant_box.append(&variant_drop);
        controls.append(&variant_box);

        let btn_row = gtk4::Box::new(Orientation::Horizontal, 10);
        let upload_btn = gtk4::Button::with_label(&tr("Завантажити PNG"));
        upload_btn.add_css_class("suggested-action");
        let reset_btn = gtk4::Button::with_label(&tr("Скинути скін"));
        btn_row.append(&upload_btn);
        btn_row.append(&reset_btn);
        controls.append(&btn_row);

        hero.append(&controls);
        content.append(&hero);

        // Online library section
        let library_section = gtk4::Box::new(Orientation::Vertical, 16);

        let skins_title = gtk4::Label::new(Some(&tr("Бібліотека скінів")));
        skins_title.add_css_class("title-4");
        skins_title.set_halign(Align::Start);
        library_section.append(&skins_title);

        let skins_flow = gtk4::FlowBox::new();
        skins_flow.set_selection_mode(gtk4::SelectionMode::None);
        skins_flow.set_max_children_per_line(5);
        skins_flow.set_min_children_per_line(2);
        skins_flow.set_column_spacing(12);
        skins_flow.set_row_spacing(12);
        library_section.append(&skins_flow);

        let capes_header = gtk4::Box::new(Orientation::Horizontal, 12);
        let capes_title = gtk4::Label::new(Some(&tr("Плащі")));
        capes_title.add_css_class("title-4");
        capes_title.set_halign(Align::Start);
        capes_title.set_hexpand(true);
        capes_header.append(&capes_title);

        let no_cape_btn = gtk4::Button::with_label(&tr("Зняти плащ"));
        capes_header.append(&no_cape_btn);
        library_section.append(&capes_header);

        let capes_flow = gtk4::FlowBox::new();
        capes_flow.set_selection_mode(gtk4::SelectionMode::None);
        capes_flow.set_max_children_per_line(6);
        capes_flow.set_min_children_per_line(2);
        capes_flow.set_column_spacing(12);
        capes_flow.set_row_spacing(12);
        library_section.append(&capes_flow);

        content.append(&library_section);

        let scroll = gtk4::ScrolledWindow::new();
        scroll.set_vexpand(true);
        scroll.set_child(Some(&content));
        root.append(&scroll);

        let view = Self {
            root,
            ctx,
            preview_picture,
            player_label,
            variant_drop,
            skins_flow,
            capes_flow,
            library_section,
            loaded: Rc::new(Cell::new(false)),
            loading: Rc::new(Cell::new(false)),
        };

        {
            let v = view.clone();
            refresh_btn.connect_clicked(move |_| v.refresh());
        }
        {
            let pic = view.preview_picture.clone();
            zoom_btn.connect_toggled(move |btn| {
                if btn.is_active() {
                    pic.set_size_request(192, 330);
                } else {
                    pic.set_size_request(128, 220);
                }
            });
        }
        {
            let v = view.clone();
            upload_btn.connect_clicked(move |_| v.pick_and_upload());
        }
        {
            let v = view.clone();
            reset_btn.connect_clicked(move |_| v.reset_skin());
        }
        {
            let v = view.clone();
            no_cape_btn.connect_clicked(move |_| v.equip_cape(None));
        }

        view
    }

    fn selected_variant(&self) -> &'static str {
        if self.variant_drop.selected() == 1 {
            "slim"
        } else {
            "classic"
        }
    }

    pub fn ensure_loaded(&self) {
        if !self.loaded.get() && !self.loading.get() {
            self.refresh();
        }
    }

    pub fn refresh(&self) {
        if self.loading.get() {
            return;
        }
        self.loading.set(true);
        let this = self.clone();
        glib::spawn_future_local(async move {
            let (preview_res, lib_res) = tokio::join!(
                this.ctx
                    .core
                    .call::<SkinPreview>(json!({ "method": "current_skin_preview" })),
                this.ctx
                    .core
                    .call::<SkinLibraryResponse>(json!({ "method": "skin_library" })),
            );

            if let Ok(ref preview) = preview_res {
                if let Some(name) = &preview.player_name {
                    this.player_label.set_text(name);
                } else {
                    this.player_label.set_text(&tr("Поточний скін"));
                }
                if let Some(var) = &preview.variant {
                    this.variant_drop.set_selected(if var == "slim" { 1 } else { 0 });
                }
                if let Some(b64) = &preview.preview {
                    if let Some(tex) = texture_from_base64_png(b64) {
                        this.preview_picture.set_paintable(Some(&tex));
                    }
                }
            }

            if let Ok(lib) = lib_res {
                this.render_library(lib);
                this.loaded.set(true);
            } else if preview_res.is_ok() {
                this.loaded.set(true);
            }
            this.loading.set(false);
        });
    }

    fn render_library(&self, lib: SkinLibraryResponse) {
        while let Some(child) = self.skins_flow.first_child() {
            self.skins_flow.remove(&child);
        }
        while let Some(child) = self.capes_flow.first_child() {
            self.capes_flow.remove(&child);
        }

        self.library_section.set_visible(lib.online);
        if !lib.online {
            return;
        }

        for skin in lib.skins {
            let card = gtk4::Box::new(Orientation::Vertical, 8);
            card.add_css_class("profile-card");
            card.set_width_request(150);

            if let Some(b64) = &skin.preview {
                if let Some(tex) = texture_from_base64_png(b64) {
                    let pic = gtk4::Picture::for_paintable(&tex);
                    pic.set_size_request(96, 150);
                    pic.set_halign(Align::Center);
                    card.append(&pic);
                }
            }

            let name = skin.name.clone().unwrap_or_else(|| tr("Скін"));
            let lbl = gtk4::Label::new(Some(&name));
            lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            lbl.add_css_class("heading");
            card.append(&lbl);

            if let Some(sec) = &skin.section {
                let sec_lbl = gtk4::Label::new(Some(sec));
                sec_lbl.add_css_class("caption");
                sec_lbl.add_css_class("muted-label");
                card.append(&sec_lbl);
            }

            let btns = gtk4::Box::new(Orientation::Horizontal, 6);
            let equip_btn = gtk4::Button::with_label(&tr(if skin.is_equipped { "Активний" } else { "Обрати" }));
            equip_btn.set_hexpand(true);
            equip_btn.set_sensitive(!skin.is_equipped);
            if !skin.is_equipped {
                equip_btn.add_css_class("suggested-action");
            }
            let this = self.clone();
            let key = skin.texture_key.clone();
            let cape_id = skin.cape_id;
            equip_btn.connect_clicked(move |_| {
                let this = this.clone();
                let key = key.clone();
                glib::spawn_future_local(async move {
                    match this
                        .ctx
                        .core
                        .call::<serde_json::Value>(json!({
                            "method": "equip_skin",
                            "texture_key": key,
                            "cape_id": cape_id
                        }))
                        .await
                    {
                        Ok(_) => {
                            this.ctx.show_toast(&tr("Скін застосовано."));
                            this.ctx.refresh_accounts();
                            this.refresh();
                        }
                        Err(err) => this.ctx.show_error(&err),
                    }
                });
            });
            btns.append(&equip_btn);

            if skin.source.as_deref() == Some("custom") && !skin.is_equipped {
                let del_btn = gtk4::Button::from_icon_name("user-trash-symbolic");
                del_btn.add_css_class("flat");
                del_btn.set_tooltip_text(Some(&tr("Видалити скін")));
                let this = self.clone();
                let key = skin.texture_key.clone();
                let skin_name = skin.name.clone().unwrap_or_else(|| tr("Скін"));
                del_btn.connect_clicked(move |_| {
                    let this_inner = this.clone();
                    let key_inner = key.clone();
                    confirm_dialog(
                        &this.ctx.window,
                        &tr("Видалити скін?"),
                        &format!("{} «{}»?", tr("Видалити скін"), skin_name),
                        &tr("Видалити"),
                        true,
                        move || {
                            let this = this_inner.clone();
                            let key = key_inner.clone();
                            glib::spawn_future_local(async move {
                                if let Err(err) = this
                                    .ctx
                                    .core
                                    .call::<serde_json::Value>(json!({
                                        "method": "remove_skin",
                                        "texture_key": key
                                    }))
                                    .await
                                {
                                    this.ctx.show_error(&err);
                                } else {
                                    this.refresh();
                                }
                            });
                        },
                    );
                });
                btns.append(&del_btn);
            }

            card.append(&btns);
            self.skins_flow.insert(&card, -1);
        }

        for cape in lib.capes {
            let card = gtk4::Box::new(Orientation::Vertical, 8);
            card.add_css_class("profile-card");
            card.set_width_request(130);

            if let Some(b64) = &cape.preview {
                if let Some(tex) = texture_from_base64_png(b64) {
                    let pic = gtk4::Picture::for_paintable(&tex);
                    pic.set_size_request(70, 112);
                    pic.set_halign(Align::Center);
                    card.append(&pic);
                }
            }

            let name = cape.name.clone().unwrap_or_else(|| tr("Плащ"));
            let lbl = gtk4::Label::new(Some(&name));
            lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            lbl.add_css_class("caption");
            card.append(&lbl);

            let btn = gtk4::Button::with_label(&tr(if cape.is_equipped { "Активний" } else { "Обрати" }));
            btn.set_sensitive(!cape.is_equipped);
            let this = self.clone();
            let id = cape.id;
            btn.connect_clicked(move |_| this.equip_cape(Some(id)));
            card.append(&btn);

            self.capes_flow.insert(&card, -1);
        }
    }

    fn equip_cape(&self, cape_id: Option<uuid::Uuid>) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            match this
                .ctx
                .core
                .call::<serde_json::Value>(json!({
                    "method": "equip_cape",
                    "cape_id": cape_id
                }))
                .await
            {
                Ok(_) => {
                    this.ctx.show_toast(&tr("Плащ оновлено."));
                    this.refresh();
                }
                Err(err) => this.ctx.show_error(&err),
            }
        });
    }

    fn pick_and_upload(&self) {
        let filter = gtk4::FileFilter::new();
        filter.set_name(Some(&tr("Скін Minecraft (*.png)")));
        filter.add_pattern("*.png");
        let filters = gio::ListStore::new::<gtk4::FileFilter>();
        filters.append(&filter);

        let dialog = gtk4::FileDialog::builder()
            .title(tr("Виберіть PNG-файл скіна"))
            .filters(&filters)
            .build();

        let this = self.clone();
        dialog.open(Some(&self.ctx.window), gio::Cancellable::NONE, move |res| {
            if let Ok(file) = res {
                if let Some(path) = file.path() {
                    this.upload_path(path);
                }
            }
        });
    }

    pub fn handle_dropped_skin(&self, path: PathBuf) {
        self.upload_path(path);
    }

    fn upload_path(&self, path: PathBuf) {
        let variant = self.selected_variant();
        let this = self.clone();
        glib::spawn_future_local(async move {
            match this
                .ctx
                .core
                .call::<serde_json::Value>(json!({
                    "method": "upload_skin",
                    "path": path,
                    "variant": variant
                }))
                .await
            {
                Ok(_) => {
                    this.ctx.show_toast(&tr("Скін застосовано."));
                    this.ctx.refresh_accounts();
                    this.refresh();
                }
                Err(err) => this.ctx.show_error(&err),
            }
        });
    }

    fn reset_skin(&self) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            match this
                .ctx
                .core
                .call::<serde_json::Value>(json!({ "method": "reset_skin" }))
                .await
            {
                Ok(_) => {
                    this.ctx.show_toast(&tr("Стандартний скін відновлено."));
                    this.ctx.refresh_accounts();
                    this.refresh();
                }
                Err(err) => this.ctx.show_error(&err),
            }
        });
    }
}
