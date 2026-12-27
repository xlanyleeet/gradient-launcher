use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gtk4::{Align, Orientation, gdk, gio, glib};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use serde_json::json;

use crate::i18n::tr;
use crate::models::{PreferencesValues, Profile, ProfileGroup, QuickPlayItem};
use crate::views::transfer::open_import_launcher_dialog;
use crate::views::{AppContext, attach_escape_close, loader_display_name, texture_from_path};

#[derive(Clone)]
pub struct LibraryView {
    pub root: gtk4::Box,
    ctx: AppContext,
    quick_section: gtk4::Box,
    quick_box: gtk4::Box,
    flow_box: gtk4::FlowBox,
    list_box: gtk4::ListBox,
    cards_btn: gtk4::ToggleButton,
    list_btn: gtk4::ToggleButton,
    compact_mode: Rc<Cell<bool>>,
    show_jump_in: Rc<Cell<bool>>,
    show_play_time: Rc<Cell<bool>>,
    last_quick_items: Rc<RefCell<Vec<QuickPlayItem>>>,
    empty_state: adw::StatusPage,
    no_results_state: adw::StatusPage,
    scroll: gtk4::ScrolledWindow,
    filter: Rc<RefCell<String>>,
    reset_search: Rc<RefCell<Option<Box<dyn Fn()>>>>,
    applying_preferences: Rc<Cell<bool>>,
    group_drop: gtk4::DropDown,
    group_model: gtk4::StringList,
    groups: Rc<RefCell<Vec<ProfileGroup>>>,
    selected_group_id: Rc<RefCell<Option<String>>>,
    all_profiles: Rc<RefCell<Vec<Profile>>>,
    /// Номер останнього оновлення: запізніла відповідь не повинна повернути старий стан.
    refresh_generation: Rc<Cell<u64>>,
    cover_cache: Rc<RefCell<HashMap<String, Option<gdk::Texture>>>>,
    icon_cache: Rc<RefCell<HashMap<String, gdk::Texture>>>,
}

impl LibraryView {
    pub fn new(ctx: AppContext) -> Self {
        let root = gtk4::Box::new(Orientation::Vertical, 0);

        let content_box = gtk4::Box::new(Orientation::Vertical, 20);
        content_box.set_margin_top(20);
        content_box.set_margin_bottom(24);
        content_box.set_margin_start(24);
        content_box.set_margin_end(24);

        // Quick Play section
        let quick_section = gtk4::Box::new(Orientation::Vertical, 10);
        quick_section.set_visible(false);
        let quick_title = gtk4::Label::new(Some(&tr("Швидкий перехід")));
        quick_title.add_css_class("title-4");
        quick_title.set_halign(Align::Start);
        quick_section.append(&quick_title);

        let quick_scroll = gtk4::ScrolledWindow::new();
        quick_scroll.set_policy(gtk4::PolicyType::Automatic, gtk4::PolicyType::Never);
        let quick_box = gtk4::Box::new(Orientation::Horizontal, 12);
        quick_scroll.set_child(Some(&quick_box));
        quick_section.append(&quick_scroll);
        content_box.append(&quick_section);

        // Profiles header
        let profiles_header = gtk4::Box::new(Orientation::Horizontal, 12);
        let profiles_title = gtk4::Label::new(Some(&tr("Профілі")));
        profiles_title.add_css_class("title-3");
        profiles_title.set_halign(Align::Start);
        profiles_title.set_hexpand(true);
        profiles_header.append(&profiles_title);

        let group_model = gtk4::StringList::new(&[&tr("Усі групи")]);
        let group_drop = gtk4::DropDown::builder()
            .model(&group_model)
            .visible(false)
            .build();
        profiles_header.append(&group_drop);

        let cards_btn = gtk4::ToggleButton::new();
        cards_btn.set_icon_name("view-grid-symbolic");
        cards_btn.set_tooltip_text(Some(&tr("Картками")));
        cards_btn.set_active(true);
        let list_btn = gtk4::ToggleButton::new();
        list_btn.set_icon_name("view-list-symbolic");
        list_btn.set_tooltip_text(Some(&tr("Списком")));
        list_btn.set_group(Some(&cards_btn));

        let view_toggle_box = gtk4::Box::new(Orientation::Horizontal, 0);
        view_toggle_box.add_css_class("linked");
        view_toggle_box.append(&cards_btn);
        view_toggle_box.append(&list_btn);
        profiles_header.append(&view_toggle_box);
        content_box.append(&profiles_header);

        // Profiles grid
        let flow_box = gtk4::FlowBox::new();
        flow_box.set_valign(Align::Start);
        flow_box.set_max_children_per_line(4);
        flow_box.set_min_children_per_line(1);
        flow_box.set_column_spacing(14);
        flow_box.set_row_spacing(14);
        flow_box.set_homogeneous(true);
        flow_box.set_selection_mode(gtk4::SelectionMode::None);
        content_box.append(&flow_box);

        // Profiles compact list
        let list_box = gtk4::ListBox::new();
        list_box.add_css_class("boxed-list");
        list_box.set_selection_mode(gtk4::SelectionMode::None);
        list_box.set_visible(false);
        content_box.append(&list_box);

        let scroll = gtk4::ScrolledWindow::new();
        scroll.set_vexpand(true);
        scroll.set_child(Some(&content_box));

        // Empty state
        let empty_state = adw::StatusPage::builder()
            .icon_name("applications-games-symbolic")
            .title(&tr("Бібліотека порожня"))
            .description(&tr("Створіть новий профіль Minecraft або імпортуйте модпак .mrpack."))
            .build();
        empty_state.set_vexpand(true);
        empty_state.set_visible(false);

        let no_results_state = adw::StatusPage::builder()
            .icon_name("system-search-symbolic")
            .title(&tr("Нічого не знайдено"))
            .description(&tr("Спробуйте змінити пошуковий запит або фільтри."))
            .build();
        no_results_state.set_vexpand(true);
        no_results_state.set_visible(false);
        let reset_filters_btn = gtk4::Button::with_label(&tr("Скинути фільтри"));
        reset_filters_btn.add_css_class("pill");
        reset_filters_btn.set_halign(Align::Center);
        no_results_state.set_child(Some(&reset_filters_btn));
        // Усередині сторінки, а не замість неї: інакше разом зі списком зникав би
        // і вибір групи, і повернутися до всіх профілів було б нічим.
        content_box.append(&no_results_state);

        let empty_actions = gtk4::Box::new(Orientation::Horizontal, 12);
        empty_actions.set_halign(Align::Center);
        let empty_new = gtk4::Button::with_label(&tr("Створити профіль"));
        empty_new.add_css_class("suggested-action");
        empty_new.add_css_class("pill");
        let ctx_empty_new = ctx.clone();
        empty_new.connect_clicked(move |_| open_create_profile_dialog(&ctx_empty_new));

        let empty_import = gtk4::Button::with_label(&tr("Імпортувати .mrpack"));
        empty_import.add_css_class("pill");
        let ctx_empty_imp = ctx.clone();
        empty_import.connect_clicked(move |_| open_import_mrpack_dialog(&ctx_empty_imp));

        let empty_launcher = gtk4::Button::with_label(&tr("Імпорт з лаунчера"));
        empty_launcher.add_css_class("pill");
        let ctx_empty_lnch = ctx.clone();
        empty_launcher.connect_clicked(move |_| open_import_launcher_dialog(&ctx_empty_lnch));

        empty_actions.append(&empty_new);
        empty_actions.append(&empty_import);
        empty_actions.append(&empty_launcher);
        empty_state.set_child(Some(&empty_actions));

        root.append(&scroll);
        root.append(&empty_state);

        let compact_mode = Rc::new(Cell::new(false));
        let view = Self {
            root,
            ctx,
            quick_section,
            quick_box,
            flow_box,
            list_box,
            cards_btn: cards_btn.clone(),
            list_btn: list_btn.clone(),
            compact_mode,
            show_jump_in: Rc::new(Cell::new(true)),
            show_play_time: Rc::new(Cell::new(true)),
            last_quick_items: Rc::new(RefCell::new(Vec::new())),
            empty_state,
            no_results_state,
            scroll,
            filter: Rc::new(RefCell::new(String::new())),
            reset_search: Rc::new(RefCell::new(None)),
            applying_preferences: Rc::new(Cell::new(false)),
            group_drop: group_drop.clone(),
            group_model,
            groups: Rc::new(RefCell::new(Vec::new())),
            selected_group_id: Rc::new(RefCell::new(None)),
            all_profiles: Rc::new(RefCell::new(Vec::new())),
            refresh_generation: Rc::new(Cell::new(0)),
            cover_cache: Rc::new(RefCell::new(HashMap::new())),
            icon_cache: Rc::new(RefCell::new(HashMap::new())),
        };
        {
            let v = view.clone();
            group_drop.connect_selected_notify(move |drop| {
                let sel = drop.selected();
                let next_id = if sel == 0 {
                    None
                } else {
                    v.groups
                        .borrow()
                        .get((sel - 1) as usize)
                        .map(|g| g.id.clone())
                };
                *v.selected_group_id.borrow_mut() = next_id;
                v.render_profiles();
            });
        }
        {
            let v = view.clone();
            cards_btn.connect_toggled(move |btn| {
                if btn.is_active() {
                    v.set_compact(false);
                }
            });
        }
        {
            let v = view.clone();
            list_btn.connect_toggled(move |btn| {
                if btn.is_active() {
                    v.set_compact(true);
                }
            });
        }
        {
            let v = view.clone();
            reset_filters_btn.connect_clicked(move |_| {
                if let Some(reset) = v.reset_search.borrow().as_ref() {
                    reset();
                }
                v.group_drop.set_selected(0);
            });
        }
        view
    }

    /// Очищення поля пошуку: саме поле живе в заголовку вікна.
    pub fn set_reset_search(&self, reset: impl Fn() + 'static) {
        *self.reset_search.borrow_mut() = Some(Box::new(reset));
    }

    fn set_compact(&self, compact: bool) {
        self.compact_mode.set(compact);
        self.render_profiles();
        if self.applying_preferences.get() {
            return;
        }
        // Вибір вигляду зберігаємо, щоб він пережив перезапуск.
        let ctx = self.ctx.clone();
        glib::spawn_future_local(async move {
            let saved = async {
                let mut prefs = ctx
                    .core
                    .call::<PreferencesValues>(json!({
                        "method": "preferences",
                        "request": { "action": "read" }
                    }))
                    .await?;
                prefs.compact_instance_cards = compact;
                ctx.core
                    .call::<serde_json::Value>(json!({
                        "method": "preferences",
                        "request": { "action": "save", "values": prefs }
                    }))
                    .await
            }
            .await;
            if let Err(err) = saved {
                ctx.show_error(&err);
            }
        });
    }

    pub fn set_filter(&self, query: &str) {
        *self.filter.borrow_mut() = query.trim().to_lowercase();
        self.render_profiles();
    }

    pub fn apply_preferences(&self, prefs: &PreferencesValues) {
        self.show_jump_in.set(prefs.show_jump_in);
        let has_quick = !self.last_quick_items.borrow().is_empty();
        self.quick_section.set_visible(prefs.show_jump_in && has_quick);
        self.show_play_time.set(prefs.show_play_time);
        if prefs.compact_instance_cards != self.compact_mode.get() {
            self.applying_preferences.set(true);
            if prefs.compact_instance_cards {
                self.list_btn.set_active(true);
            } else {
                self.cards_btn.set_active(true);
            }
            self.applying_preferences.set(false);
        } else {
            self.render_profiles();
        }
    }

    pub fn refresh(&self) {
        self.cover_cache.borrow_mut().clear();
        self.icon_cache.borrow_mut().clear();
        let generation = self.refresh_generation.get() + 1;
        self.refresh_generation.set(generation);
        let this = self.clone();
        glib::spawn_future_local(async move {
            let profiles_res = this.ctx.core.call::<Vec<Profile>>(json!({ "method": "library" })).await;
            if this.refresh_generation.get() != generation {
                return;
            }
            match profiles_res {
                Ok(mut profiles) => {
                    // «Профіль 3» має стояти перед «Профіль 30».
                    profiles.sort_by_cached_key(|p| glib::FilenameCollationKey::from(p.name.to_lowercase()));
                    *this.ctx.profiles.borrow_mut() = profiles.clone();
                    this.ctx.profiles_loaded(&profiles);
                    *this.all_profiles.borrow_mut() = profiles;
                    this.render_profiles();
                }
                Err(err) => this.ctx.show_error(&err),
            }

            if let Ok(groups) = this
                .ctx
                .core
                .call::<Vec<ProfileGroup>>(json!({ "method": "groups" }))
                .await
            {
                let prev_id = this.selected_group_id.borrow().clone();
                let mut labels = vec![tr("Усі групи")];
                for g in &groups {
                    labels.push(g.name.clone());
                }
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                this.group_model.splice(0, this.group_model.n_items(), &refs);
                this.group_drop.set_visible(!groups.is_empty());
                let next_idx = prev_id
                    .as_deref()
                    .and_then(|pid| groups.iter().position(|g| g.id == pid))
                    .map(|i| (i + 1) as u32)
                    .unwrap_or(0);
                *this.groups.borrow_mut() = groups;
                if next_idx == 0 {
                    *this.selected_group_id.borrow_mut() = None;
                }
                this.group_drop.set_selected(next_idx);
                this.render_profiles();
            }

            if let Ok(quick) = this
                .ctx
                .core
                .call::<Vec<QuickPlayItem>>(json!({ "method": "quick_play" }))
                .await
            {
                this.render_quick_play(&quick);
            }
        });
    }

    fn render_quick_play(&self, items: &[QuickPlayItem]) {
        *self.last_quick_items.borrow_mut() = items.to_vec();
        while let Some(child) = self.quick_box.first_child() {
            self.quick_box.remove(&child);
        }
        if items.is_empty() || !self.show_jump_in.get() {
            self.quick_section.set_visible(false);
            if items.is_empty() {
                return;
            }
        } else {
            self.quick_section.set_visible(true);
        }
        for item in items {
            let btn = gtk4::Button::new();
            btn.add_css_class("flat");
            btn.add_css_class("quick-card");

            let row = gtk4::Box::new(Orientation::Horizontal, 10);
            let icon = gtk4::Image::from_icon_name(if item.server {
                "network-server-symbolic"
            } else {
                "folder-saved-search-symbolic"
            });
            icon.set_pixel_size(20);
            row.append(&icon);

            let text_box = gtk4::Box::new(Orientation::Vertical, 2);
            let title = gtk4::Label::new(Some(&item.name));
            title.set_halign(Align::Start);
            title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            title.set_max_width_chars(24);
            title.add_css_class("heading");
            let kind = tr(if item.server { "Сервер" } else { "Світ" });
            let subtitle = self
                .ctx
                .profiles
                .borrow()
                .iter()
                .find(|profile| profile.id == item.profile)
                .map_or_else(|| kind.clone(), |profile| format!("{} · {kind}", profile.name));
            btn.set_tooltip_text(Some(&format!("{}\n{subtitle}", item.name)));
            let sub = gtk4::Label::new(Some(&subtitle));
            sub.set_halign(Align::Start);
            sub.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            sub.set_max_width_chars(28);
            sub.add_css_class("caption");
            sub.add_css_class("muted-label");
            text_box.append(&title);
            text_box.append(&sub);
            row.append(&text_box);

            btn.set_child(Some(&row));

            let ctx = self.ctx.clone();
            let profile_id = item.profile.clone();
            let item_id = item.id.clone();
            let is_server = item.server;
            btn.connect_clicked(move |_| {
                let ctx = ctx.clone();
                let profile_id = profile_id.clone();
                let item_id = item_id.clone();
                glib::spawn_future_local(async move {
                    let payload = if is_server {
                        json!({ "method": "join_server", "id": profile_id, "server": item_id })
                    } else {
                        json!({ "method": "open_world", "id": profile_id, "world": item_id })
                    };
                    if let Err(err) = ctx.core.call::<serde_json::Value>(payload).await {
                        ctx.show_error(&err);
                    } else {
                        ctx.refresh_library();
                    }
                });
            });

            self.quick_box.append(&btn);
        }
    }

    fn render_profiles(&self) {
        while let Some(child) = self.flow_box.first_child() {
            self.flow_box.remove(&child);
        }
        while let Some(child) = self.list_box.first_child() {
            self.list_box.remove(&child);
        }

        let query = self.filter.borrow().clone();
        let selected_group = self.selected_group_id.borrow().clone();
        let profiles = self.all_profiles.borrow();
        let filtered: Vec<_> = profiles
            .iter()
            .filter(|p| {
                let match_group = selected_group
                    .as_deref()
                    .is_none_or(|gid| p.group_ids.iter().any(|g| g == gid));
                let match_query = query.is_empty()
                    || p.name.to_lowercase().contains(&query)
                    || p.version.to_lowercase().contains(&query)
                    || p.loader.to_lowercase().contains(&query);
                match_group && match_query
            })
            .cloned()
            .collect();

        let is_completely_empty = profiles.is_empty();
        let no_matches = !is_completely_empty && filtered.is_empty();
        let compact = self.compact_mode.get();
        self.scroll.set_visible(!is_completely_empty);
        self.flow_box.set_visible(!no_matches && !compact);
        self.list_box.set_visible(!no_matches && compact);
        self.empty_state.set_visible(is_completely_empty);
        self.no_results_state.set_visible(no_matches);

        if compact {
            for profile in filtered {
                let row = self.build_profile_list_row(profile);
                self.list_box.append(&row);
            }
        } else {
            for profile in filtered {
                let card = self.build_profile_card(profile);
                self.flow_box.insert(&card, -1);
            }
        }
    }

    fn cached_icon_texture(&self, path: &str) -> Option<gdk::Texture> {
        if let Some(tex) = self.icon_cache.borrow().get(path) {
            return Some(tex.clone());
        }
        let tex = texture_from_path(path)?;
        self.icon_cache
            .borrow_mut()
            .insert(path.to_owned(), tex.clone());
        Some(tex)
    }

    fn build_profile_list_row(&self, profile: Profile) -> adw::ActionRow {
        let subtitle = format!("Minecraft {} · {}", profile.version, loader_display_name(&profile.loader));
        let row = adw::ActionRow::builder()
            .use_markup(false)
            .title(&profile.name)
            .subtitle(&subtitle)
            .activatable(true)
            .build();
        if let Some(tex) = profile
            .icon
            .as_deref()
            .and_then(|p| self.cached_icon_texture(p))
        {
            let pic = gtk4::Picture::for_paintable(&tex);
            pic.set_size_request(32, 32);
            pic.set_content_fit(gtk4::ContentFit::Cover);
            pic.add_css_class("avatar-image");
            row.add_prefix(&pic);
        } else {
            row.add_prefix(&gtk4::Image::from_icon_name("applications-games-symbolic"));
        }

        if profile.running {
            let running_pill = gtk4::Label::new(Some(&tr("Запущено")));
            running_pill.add_css_class("pill-badge");
            running_pill.add_css_class("badge-running");
            running_pill.set_valign(Align::Center);
            row.add_suffix(&running_pill);
        } else if profile.quarantined {
            let q_pill = gtk4::Label::new(Some(&tr("Карантин")));
            q_pill.add_css_class("pill-badge");
            q_pill.add_css_class("badge-offline");
            q_pill.set_valign(Align::Center);
            row.add_suffix(&q_pill);
        } else if let Some(last) = &profile.last_played {
            let formatted = crate::views::format_relative_date(last);
            let display = if self.show_play_time.get() {
                profile
                    .play_seconds
                    .filter(|&s| s >= 60)
                    .map(|s| format!("{formatted} · {}", format_play_time(s)))
                    .unwrap_or(formatted)
            } else {
                formatted
            };
            let last_lbl = gtk4::Label::new(Some(&display));
            last_lbl.set_tooltip_text(Some(last));
            last_lbl.add_css_class("caption");
            last_lbl.add_css_class("muted-label");
            last_lbl.set_valign(Align::Center);
            row.add_suffix(&last_lbl);
        } else if self.show_play_time.get() {
            if let Some(secs) = profile.play_seconds.filter(|&s| s >= 60) {
                let pt_lbl = gtk4::Label::new(Some(&format_play_time(secs)));
                pt_lbl.add_css_class("caption");
                pt_lbl.add_css_class("muted-label");
                pt_lbl.set_valign(Align::Center);
                row.add_suffix(&pt_lbl);
            }
        }

        let ctx_open = self.ctx.clone();
        let prof_open = profile.clone();
        row.connect_activated(move |_| {
            ctx_open.open_profile(prof_open.clone());
        });
        self.attach_profile_menu(&row, profile);
        row
    }

    /// Меню профілю: права кнопка миші, клавіша Menu або Shift+F10.
    fn attach_profile_menu(&self, widget: &impl IsA<gtk4::Widget>, profile: Profile) {
        let widget = widget.upcast_ref::<gtk4::Widget>();
        {
            let this = self.clone();
            let profile = profile.clone();
            let weak = widget.downgrade();
            let click = gtk4::GestureClick::new();
            click.set_button(gdk::BUTTON_SECONDARY);
            click.connect_pressed(move |gesture, _, x, y| {
                if let Some(widget) = weak.upgrade() {
                    gesture.set_state(gtk4::EventSequenceState::Claimed);
                    this.show_profile_menu(&widget, x, y, &profile);
                }
            });
            widget.add_controller(click);
        }
        let this = self.clone();
        let weak = widget.downgrade();
        let keys = gtk4::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, mods| {
            let requested = key == gdk::Key::Menu
                || (key == gdk::Key::F10 && mods.contains(gdk::ModifierType::SHIFT_MASK));
            match weak.upgrade() {
                Some(widget) if requested => {
                    let (x, y) = (widget.width() as f64 / 2.0, widget.height() as f64 / 2.0);
                    this.show_profile_menu(&widget, x, y, &profile);
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        widget.add_controller(keys);
    }

    fn show_profile_menu(&self, widget: &gtk4::Widget, x: f64, y: f64, profile: &Profile) {
        let point = gtk4::graphene::Point::new(x as f32, y as f32);
        let Some(point) = widget.compute_point(&self.root, &point) else {
            return;
        };
        let actions = gio::SimpleActionGroup::new();
        let add = |name: &str, enabled: bool, run: Box<dyn Fn()>| {
            let action = gio::SimpleAction::new(name, None);
            action.set_enabled(enabled);
            action.connect_activate(move |_, _| run());
            actions.add_action(&action);
        };
        {
            let (ctx, profile) = (self.ctx.clone(), profile.clone());
            add("open", true, Box::new(move || ctx.open_profile(profile.clone())));
        }
        {
            let (ctx, id, running) = (self.ctx.clone(), profile.id.clone(), profile.running);
            add(
                "play",
                !profile.quarantined,
                Box::new(move || {
                    let (ctx, id) = (ctx.clone(), id.clone());
                    glib::spawn_future_local(async move {
                        let method = if running { "stop" } else { "play" };
                        if let Err(err) = ctx
                            .core
                            .call::<serde_json::Value>(json!({ "method": method, "id": id }))
                            .await
                        {
                            ctx.show_error(&err);
                        }
                        ctx.refresh_library();
                    });
                }),
            );
        }
        {
            let (ctx, id) = (self.ctx.clone(), profile.id.clone());
            add("folder", true, Box::new(move || ctx.open_folder(&id)));
        }
        {
            let (ctx, id) = (self.ctx.clone(), profile.id.clone());
            add("duplicate", !profile.running, Box::new(move || ctx.duplicate_profile(&id)));
        }
        {
            let (ctx, profile_c) = (self.ctx.clone(), profile.clone());
            add(
                "remove",
                !profile.running,
                Box::new(move || ctx.confirm_remove_profile(&profile_c)),
            );
        }

        let menu = gio::Menu::new();
        let main = gio::Menu::new();
        main.append(
            Some(&tr(if profile.running { "Зупинити" } else { "Грати" })),
            Some("card.play"),
        );
        main.append(Some(&tr("Відкрити")), Some("card.open"));
        main.append(Some(&tr("Відкрити папку профілю")), Some("card.folder"));
        main.append(Some(&tr("Дублювати")), Some("card.duplicate"));
        menu.append_section(None, &main);
        let danger = gio::Menu::new();
        danger.append(Some(&tr("Видалити профіль")), Some("card.remove"));
        menu.append_section(None, &danger);

        // Меню тримається за сторінку, а не за картку: оновлення бібліотеки
        // перебудовує картки, поки меню відкрите.
        let popover = gtk4::PopoverMenu::from_model(Some(&menu));
        popover.insert_action_group("card", Some(&actions));
        popover.set_parent(&self.root);
        popover.set_has_arrow(false);
        popover.set_halign(Align::Start);
        popover.set_pointing_to(Some(&gdk::Rectangle::new(point.x() as i32, point.y() as i32, 1, 1)));
        popover.connect_closed(|popover| {
            // Дія пункту виконується після закриття, тому відчіплюємо вже потім.
            let popover = popover.clone();
            glib::idle_add_local_once(move || popover.unparent());
        });
        popover.popup();
    }

    fn build_profile_card(&self, profile: Profile) -> gtk4::Box {
        let card = gtk4::Box::new(Orientation::Vertical, 12);
        card.add_css_class("profile-card");
        card.set_width_request(230);

        let cover_pic = gtk4::Picture::new();
        cover_pic.set_size_request(-1, 108);
        cover_pic.set_content_fit(gtk4::ContentFit::Cover);
        cover_pic.add_css_class("screenshot-thumb");
        cover_pic.set_visible(false);
        card.append(&cover_pic);

        let cached_cover = self.cover_cache.borrow().get(&profile.id).cloned();
        match cached_cover {
            Some(Some(tex)) => {
                cover_pic.set_paintable(Some(&tex));
                cover_pic.set_visible(true);
            }
            Some(None) => {}
            None => {
                let ctx_cov = self.ctx.clone();
                let pid_cov = profile.id.clone();
                let pic_c = cover_pic.clone();
                let cache_c = self.cover_cache.clone();
                glib::spawn_future_local(async move {
                    let tex_opt = if let Ok(Some(path)) = ctx_cov
                        .core
                        .call::<Option<String>>(json!({ "method": "cover", "id": pid_cov }))
                        .await
                    {
                        texture_from_path(&path)
                    } else {
                        None
                    };
                    if let Some(ref tex) = tex_opt {
                        pic_c.set_paintable(Some(tex));
                        pic_c.set_visible(true);
                    }
                    cache_c.borrow_mut().insert(pid_cov, tex_opt);
                });
            }
        }

        let top = gtk4::Box::new(Orientation::Horizontal, 10);
        if let Some(tex) = profile
            .icon
            .as_deref()
            .and_then(|p| self.cached_icon_texture(p))
        {
            let pic = gtk4::Picture::for_paintable(&tex);
            pic.set_size_request(36, 36);
            pic.set_content_fit(gtk4::ContentFit::Cover);
            pic.add_css_class("avatar-image");
            top.append(&pic);
        } else {
            let icon = gtk4::Image::from_icon_name("applications-games-symbolic");
            icon.set_pixel_size(32);
            top.append(&icon);
        }

        let title_box = gtk4::Box::new(Orientation::Vertical, 2);
        title_box.set_hexpand(true);
        let name_lbl = gtk4::Label::new(Some(&profile.name));
        name_lbl.set_halign(Align::Start);
        name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        name_lbl.add_css_class("title-4");
        title_box.append(&name_lbl);

        let meta_lbl = gtk4::Label::new(Some(&format!(
            "{} · {}",
            profile.version,
            loader_display_name(&profile.loader)
        )));
        meta_lbl.set_halign(Align::Start);
        meta_lbl.add_css_class("caption");
        meta_lbl.add_css_class("muted-label");
        title_box.append(&meta_lbl);
        top.append(&title_box);
        card.append(&top);

        let badges = gtk4::Box::new(Orientation::Horizontal, 6);
        if profile.running {
            let running_pill = gtk4::Label::new(Some(&tr("Запущено")));
            running_pill.add_css_class("pill-badge");
            running_pill.add_css_class("badge-running");
            badges.append(&running_pill);
        } else if profile.quarantined {
            let q_pill = gtk4::Label::new(Some(&tr("Карантин")));
            q_pill.add_css_class("pill-badge");
            q_pill.add_css_class("badge-offline");
            badges.append(&q_pill);
        } else if let Some(last) = &profile.last_played {
            let formatted = crate::views::format_relative_date(last);
            let display = if self.show_play_time.get() {
                profile
                    .play_seconds
                    .filter(|&s| s >= 60)
                    .map(|s| format!("{formatted} · {}", format_play_time(s)))
                    .unwrap_or(formatted)
            } else {
                formatted
            };
            let last_lbl = gtk4::Label::new(Some(&display));
            last_lbl.set_tooltip_text(Some(last));
            last_lbl.add_css_class("caption");
            last_lbl.add_css_class("muted-label");
            badges.append(&last_lbl);
        } else if self.show_play_time.get() {
            if let Some(secs) = profile.play_seconds.filter(|&s| s >= 60) {
                let pt_lbl = gtk4::Label::new(Some(&format_play_time(secs)));
                pt_lbl.add_css_class("caption");
                pt_lbl.add_css_class("muted-label");
                badges.append(&pt_lbl);
            }
        }
        card.append(&badges);

        let actions = gtk4::Box::new(Orientation::Horizontal, 8);
        let open_btn = gtk4::Button::with_label(&tr("Відкрити"));
        open_btn.set_hexpand(true);
        let ctx_open = self.ctx.clone();
        let prof_open = profile.clone();
        open_btn.connect_clicked(move |_| {
            ctx_open.open_profile(prof_open.clone());
        });
        actions.append(&open_btn);

        let play_btn = gtk4::Button::with_label(&if profile.running {
            tr("Зупинити")
        } else {
            tr("Грати")
        });
        if profile.running {
            play_btn.add_css_class("destructive-action");
        } else {
            play_btn.add_css_class("suggested-action");
        }
        play_btn.set_sensitive(!profile.quarantined);
        let ctx_play = self.ctx.clone();
        let prof_id = profile.id.clone();
        let is_running = profile.running;
        play_btn.connect_clicked(move |btn| {
            btn.set_sensitive(false);
            let ctx = ctx_play.clone();
            let id = prof_id.clone();
            glib::spawn_future_local(async move {
                let method = if is_running { "stop" } else { "play" };
                if let Err(err) = ctx
                    .core
                    .call::<serde_json::Value>(json!({ "method": method, "id": id }))
                    .await
                {
                    ctx.show_error(&err);
                }
                ctx.refresh_library();
            });
        });
        actions.append(&play_btn);
        card.append(&actions);
        self.attach_profile_menu(&card, profile);

        card
    }
}

fn format_play_time(secs: u64) -> String {
    let mins = secs / 60;
    let hours = mins / 60;
    let rem_mins = mins % 60;
    if hours > 0 {
        if rem_mins > 0 {
            format!("{hours} {} {rem_mins} {}", tr("год"), tr("хв"))
        } else {
            format!("{hours} {}", tr("год"))
        }
    } else {
        format!("{mins} {}", tr("хв"))
    }
}

pub fn open_create_profile_dialog(ctx: &AppContext) {
    let dialog = adw::Window::builder()
        .title(&tr("Новий профіль"))
        .modal(true)
        .transient_for(&ctx.window)
        .default_width(440)
        .default_height(380)
        .build();
    attach_escape_close(&dialog);

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    toolbar.add_top_bar(&header);

    let body = gtk4::Box::new(Orientation::Vertical, 16);
    body.set_margin_top(16);
    body.set_margin_bottom(16);
    body.set_margin_start(16);
    body.set_margin_end(16);

    let group = adw::PreferencesGroup::new();
    let name_row = adw::EntryRow::builder().title(tr("Назва профілю")).build();
    group.add(&name_row);

    let snapshots_row = adw::SwitchRow::builder()
        .title(tr("Показувати знімки (Snapshots)"))
        .build();
    group.add(&snapshots_row);

    let version_model = gtk4::StringList::new(&[&tr("Завантаження...")]);
    let version_row = adw::ComboRow::builder()
        .title(tr("Версія Minecraft"))
        .model(&version_model)
        .build();
    group.add(&version_row);

    let loaders = ["vanilla", "fabric", "forge", "neoforge", "quilt", "horizon"];
    let loader_labels = ["Vanilla", "Fabric", "Forge", "NeoForge", "Quilt", "Horizon (Rust)"];
    let loader_model = gtk4::StringList::new(&loader_labels);
    let loader_row = adw::ComboRow::builder()
        .title(tr("Завантажувач"))
        .model(&loader_model)
        .build();
    group.add(&loader_row);

    let loader_ver_model = gtk4::StringList::new(&[&tr("Останній стабільний")]);
    let loader_ver_row = adw::ComboRow::builder()
        .title(tr("Версія завантажувача"))
        .model(&loader_ver_model)
        .sensitive(false)
        .build();
    group.add(&loader_ver_row);

    body.append(&group);

    let create_btn = gtk4::Button::with_label(&tr("Створити профіль"));
    create_btn.add_css_class("suggested-action");
    create_btn.add_css_class("pill");
    create_btn.set_halign(Align::End);
    body.append(&create_btn);

    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_child(Some(&body));
    toolbar.set_content(Some(&scroll));
    dialog.set_content(Some(&toolbar));

    let load_versions = {
        let ctx = ctx.clone();
        let version_model = version_model.clone();
        move |include_snapshots: bool| {
            let ctx = ctx.clone();
            let version_model = version_model.clone();
            glib::spawn_future_local(async move {
                match ctx
                    .core
                    .call::<Vec<String>>(json!({
                        "method": "game_versions",
                        "include_snapshots": include_snapshots
                    }))
                    .await
                {
                    Ok(versions) => {
                        let refs: Vec<&str> = versions.iter().map(String::as_str).collect();
                        version_model.splice(0, version_model.n_items(), &refs);
                    }
                    Err(err) => ctx.show_error(&err),
                }
            });
        }
    };

    let load_loader_versions = {
        let ctx = ctx.clone();
        let version_row = version_row.clone();
        let loader_row = loader_row.clone();
        let loader_ver_row = loader_ver_row.clone();
        let loader_ver_model = loader_ver_model.clone();
        move || {
            let loader_idx = loader_row.selected() as usize;
            let loader = loaders.get(loader_idx).copied().unwrap_or("vanilla");
            if loader == "vanilla" {
                loader_ver_row.set_sensitive(false);
                loader_ver_model.splice(0, loader_ver_model.n_items(), &[&tr("Не потрібно")]);
                return;
            }
            let Some(game_ver_obj) = version_row.selected_item() else {
                return;
            };
            let game_version = game_ver_obj
                .downcast::<gtk4::StringObject>()
                .map(|s| s.string().to_string())
                .unwrap_or_default();
            if game_version.is_empty() || game_version == tr("Завантаження...") {
                return;
            }
            let ctx = ctx.clone();
            let loader_ver_row = loader_ver_row.clone();
            let loader_ver_model = loader_ver_model.clone();
            let loader = loader.to_owned();
            glib::spawn_future_local(async move {
                match ctx
                    .core
                    .call::<Vec<String>>(json!({
                        "method": "loader_versions",
                        "loader": loader,
                        "game_version": game_version
                    }))
                    .await
                {
                    Ok(versions) if !versions.is_empty() => {
                        let refs: Vec<&str> = versions.iter().map(String::as_str).collect();
                        loader_ver_model.splice(0, loader_ver_model.n_items(), &refs);
                        loader_ver_row.set_sensitive(true);
                    }
                    _ => {
                        loader_ver_model.splice(0, loader_ver_model.n_items(), &[&tr("Автоматично")]);
                        loader_ver_row.set_sensitive(false);
                    }
                }
            });
        }
    };

    load_versions(false);

    let lv_snap = load_versions.clone();
    snapshots_row.connect_active_notify(move |row| {
        lv_snap(row.is_active());
    });

    let llv_loader = load_loader_versions.clone();
    loader_row.connect_selected_notify(move |_| llv_loader());
    let llv_ver = load_loader_versions.clone();
    version_row.connect_selected_notify(move |_| llv_ver());

    let ctx_submit = ctx.clone();
    let dialog_weak = dialog.downgrade();
    create_btn.connect_clicked(move |btn| {
        let name = name_row.text().to_string();
        if name.trim().is_empty() {
            ctx_submit.show_toast(&tr("Введіть назву профілю."));
            return;
        }
        let version = version_row
            .selected_item()
            .and_then(|o| o.downcast::<gtk4::StringObject>().ok())
            .map(|s| s.string().to_string())
            .unwrap_or_default();
        if version.is_empty() || version == tr("Завантаження...") {
            ctx_submit.show_toast(&tr("Оберіть версію Minecraft."));
            return;
        }
        let loader = loaders
            .get(loader_row.selected() as usize)
            .copied()
            .unwrap_or("vanilla")
            .to_owned();
        let loader_version = if loader == "vanilla" || !loader_ver_row.is_sensitive() {
            None
        } else {
            loader_ver_row
                .selected_item()
                .and_then(|o| o.downcast::<gtk4::StringObject>().ok())
                .map(|s| s.string().to_string())
        };

        btn.set_sensitive(false);
        let ctx = ctx_submit.clone();
        let dialog_weak = dialog_weak.clone();
        let btn = btn.clone();
        glib::spawn_future_local(async move {
            match ctx
                .core
                .call::<serde_json::Value>(json!({
                    "method": "create_profile",
                    "name": name,
                    "version": version,
                    "loader": loader,
                    "loader_version": loader_version,
                }))
                .await
            {
                Ok(_) => {
                    ctx.show_toast(&tr("Профіль створено."));
                    ctx.refresh_library();
                    if let Some(d) = dialog_weak.upgrade() {
                        d.close();
                    }
                }
                Err(err) => {
                    btn.set_sensitive(true);
                    ctx.show_error(&err);
                }
            }
        });
    });

    dialog.present();
}

pub fn open_import_mrpack_dialog(ctx: &AppContext) {
    let filter = gtk4::FileFilter::new();
    filter.set_name(Some("Modrinth Modpack (*.mrpack)"));
    filter.add_pattern("*.mrpack");

    let filters = gio::ListStore::new::<gtk4::FileFilter>();
    filters.append(&filter);

    let dialog = gtk4::FileDialog::builder()
        .title(tr("Імпортувати .mrpack"))
        .filters(&filters)
        .build();

    let ctx = ctx.clone();
    let window = ctx.window.clone();
    dialog.open(Some(&window), gio::Cancellable::NONE, move |res| {
        if let Ok(file) = res {
            if let Some(path) = file.path() {
                let ctx = ctx.clone();
                glib::spawn_future_local(async move {
                    match ctx
                        .core
                        .call::<serde_json::Value>(json!({
                            "method": "import",
                            "path": path
                        }))
                        .await
                    {
                        Ok(_) => {
                            ctx.show_toast(&tr("Імпорт модпаку розпочато."));
                            ctx.open_queue();
                            ctx.refresh_library();
                        }
                        Err(err) => ctx.show_error(&err),
                    }
                });
            }
        }
    });
}

pub fn open_add_profile_window(ctx: &AppContext) {
    let win = adw::Window::builder()
        .title(&tr("Додати профіль"))
        .modal(true)
        .transient_for(&ctx.window)
        .default_width(470)
        .build();
    attach_escape_close(&win);

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());

    let body = gtk4::Box::new(Orientation::Vertical, 12);
    body.set_margin_top(16);
    body.set_margin_bottom(18);
    body.set_margin_start(18);
    body.set_margin_end(18);

    let list = gtk4::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk4::SelectionMode::None);

    let make_row = |title: &str, subtitle: &str, icon_name: &str| {
        let row = adw::ActionRow::builder()
            .use_markup(false)
            .title(title)
            .subtitle(subtitle)
            .subtitle_lines(2)
            .activatable(true)
            .build();
        row.add_prefix(&gtk4::Image::from_icon_name(icon_name));
        let chevron = gtk4::Image::from_icon_name("go-next-symbolic");
        chevron.add_css_class("dim-label");
        row.add_suffix(&chevron);
        row
    };

    let row_new = make_row(
        &tr("Новий профіль"),
        &tr("Створіть чистий профіль Minecraft з вибором версії та завантажувача."),
        "list-add-symbolic",
    );
    let ctx_n = ctx.clone();
    let win_w1 = win.downgrade();
    row_new.connect_activated(move |_| {
        if let Some(w) = win_w1.upgrade() {
            w.close();
        }
        open_create_profile_dialog(&ctx_n);
    });
    list.append(&row_new);

    let row_mrpack = make_row(
        &tr("Імпорт .mrpack"),
        &tr("Виберіть файл або перетягніть .mrpack сюди"),
        "folder-download-symbolic",
    );
    let ctx_m = ctx.clone();
    let win_w2 = win.downgrade();
    row_mrpack.connect_activated(move |_| {
        if let Some(w) = win_w2.upgrade() {
            w.close();
        }
        open_import_mrpack_dialog(&ctx_m);
    });
    list.append(&row_mrpack);

    let row_launcher = make_row(
        &tr("З іншого лаунчера"),
        &tr("Перенесіть існуючі профілі з Prism Launcher, MultiMC, ATLauncher, GDLauncher або CurseForge."),
        "folder-open-symbolic",
    );
    let ctx_l = ctx.clone();
    let win_w3 = win.downgrade();
    row_launcher.connect_activated(move |_| {
        if let Some(w) = win_w3.upgrade() {
            w.close();
        }
        open_import_launcher_dialog(&ctx_l);
    });
    list.append(&row_launcher);

    body.append(&list);

    let drop_target = gtk4::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let ctx_drop = ctx.clone();
    let win_w_drop = win.downgrade();
    drop_target.connect_drop(move |_, value, _, _| {
        if let Ok(list) = value.get::<gdk::FileList>() {
            if let Some(path) = list.files().into_iter().filter_map(|f| f.path()).find(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("mrpack"))
            }) {
                if let Some(w) = win_w_drop.upgrade() {
                    w.close();
                }
                let ctx = ctx_drop.clone();
                glib::spawn_future_local(async move {
                    match ctx
                        .core
                        .call::<serde_json::Value>(json!({ "method": "import", "path": path }))
                        .await
                    {
                        Ok(_) => {
                            ctx.show_toast(&tr("Імпорт .mrpack розпочато."));
                            ctx.open_queue();
                            ctx.refresh_library();
                        }
                        Err(err) => ctx.show_error(&err),
                    }
                });
                return true;
            }
        }
        false
    });
    body.add_controller(drop_target);

    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_child(Some(&body));
    toolbar.set_content(Some(&scroll));
    win.set_content(Some(&toolbar));
    win.present();
}
