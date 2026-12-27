use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use gtk4::{Align, Orientation, gdk, gio, glib};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use serde_json::json;

use crate::core_client::{CoreClient, is_core_locked_error};
use crate::i18n::{dismissed_update_version, set_dismissed_update_version, tr, tr_args};
use crate::models::{
    Account, CoreEvent, InstallJob, NetworkStatus, PreferencesValues, Profile, UpdateCheck,
};
use crate::updater::{UpdateOutcome, install_update};
use crate::views::accounts::{
    open_accounts_window, open_microsoft_login_dialog, open_offline_login_dialog,
};
use crate::views::command_palette::open_command_palette;
use crate::views::discover::DiscoverView;
use crate::views::library::{
    LibraryView, open_add_profile_window, open_create_profile_dialog, open_import_mrpack_dialog,
};
use crate::views::profile::ProfileView;
use crate::views::queue::QueueView;
use crate::views::settings::open_settings_window;
use crate::views::skins::SkinsView;
use crate::views::transfer::open_import_launcher_dialog;
use crate::views::whats_new::open_whats_new_window;
use crate::views::{AppContext, confirm_dialog, friendly_install_error, launch_web_url, texture_from_base64_png, texture_from_path};

#[derive(Clone)]
pub struct LauncherWindow {
    pub window: adw::ApplicationWindow,
    ctx: AppContext,
    reloading: Rc<Cell<bool>>,
}

impl LauncherWindow {
    pub fn new(app: &adw::Application) -> Self {
        let (core, event_rx) = CoreClient::new();

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Gradient Launcher")
            .default_width(1120)
            .default_height(740)
            .build();
        window.set_size_request(760, 560);

        let toast_overlay = adw::ToastOverlay::new();
        window.set_content(Some(&toast_overlay));

        let ctx = AppContext {
            core: core.clone(),
            window: window.clone(),
            toast_overlay: toast_overlay.clone(),
            toast_window: glib::WeakRef::new(),
            profiles: Rc::new(RefCell::new(Vec::new())),
            on_open_profile: Rc::new(RefCell::new(None)),
            on_back_library: Rc::new(RefCell::new(None)),
            on_refresh_library: Rc::new(RefCell::new(None)),
            on_profiles_loaded: Rc::new(RefCell::new(None)),
            on_refresh_accounts: Rc::new(RefCell::new(None)),
            on_open_queue: Rc::new(RefCell::new(None)),
            on_open_skins: Rc::new(RefCell::new(None)),
            on_open_discover: Rc::new(RefCell::new(None)),
            on_preferences_changed: Rc::new(RefCell::new(None)),
            on_language_changed: Rc::new(RefCell::new(None)),
        };

        // Саме OverlaySplitView має властивість show-sidebar: у NavigationSplitView її немає,
        // і прив'язка до неї нижче завершувала клієнт панікою ще до показу вікна.
        let split_view = adw::OverlaySplitView::new();
        split_view.set_min_sidebar_width(220.0);
        split_view.set_max_sidebar_width(280.0);
        let bp = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            800.0,
            adw::LengthUnit::Px,
        ));
        bp.add_setter(&split_view, "collapsed", Some(&true.to_value()));
        window.add_breakpoint(bp.clone());
        toast_overlay.set_child(Some(&split_view));

        // Sidebar
        let sidebar_toolbar = adw::ToolbarView::new();
        let sidebar_header = adw::HeaderBar::new();
        sidebar_header.set_show_end_title_buttons(false);

        let add_btn = gtk4::Button::from_icon_name("list-add-symbolic");
        add_btn.set_tooltip_text(Some(&tr("Додати профіль")));
        let ctx_add = ctx.clone();
        add_btn.connect_clicked(move |_| open_add_profile_window(&ctx_add));
        sidebar_header.pack_end(&add_btn);
        sidebar_toolbar.add_top_bar(&sidebar_header);

        let sidebar_box = gtk4::Box::new(Orientation::Vertical, 4);
        let sidebar_list = gtk4::ListBox::new();
        sidebar_list.add_css_class("navigation-sidebar");
        sidebar_list.set_selection_mode(gtk4::SelectionMode::Single);

        let lib_row = make_nav_row(&tr("Бібліотека"), "view-grid-symbolic", None);
        let disc_row = make_nav_row(&tr("Каталог"), "system-search-symbolic", None);
        let queue_badge = gtk4::Label::new(Some("0"));
        queue_badge.add_css_class("badge-count");
        queue_badge.set_visible(false);
        let queue_row = make_nav_row(&tr("Завантаження"), "folder-download-symbolic", Some(&queue_badge));
        let skins_row = make_nav_row(&tr("Скін Minecraft"), "avatar-default-symbolic", None);

        sidebar_list.append(&lib_row);
        sidebar_list.append(&disc_row);
        sidebar_list.append(&queue_row);
        sidebar_list.append(&skins_row);
        sidebar_list.select_row(Some(&lib_row));

        let sidebar_scroll = gtk4::ScrolledWindow::new();
        sidebar_scroll.set_vexpand(true);
        let sidebar_lists = gtk4::Box::new(Orientation::Vertical, 4);
        sidebar_lists.append(&sidebar_list);
        let profiles_heading = gtk4::Label::new(Some(&tr("Профілі")));
        profiles_heading.set_halign(Align::Start);
        profiles_heading.set_margin_start(18);
        profiles_heading.set_margin_top(6);
        profiles_heading.add_css_class("caption-heading");
        profiles_heading.add_css_class("muted-label");
        profiles_heading.set_visible(false);
        sidebar_lists.append(&profiles_heading);
        let profiles_list = gtk4::ListBox::new();
        profiles_list.add_css_class("navigation-sidebar");
        profiles_list.set_selection_mode(gtk4::SelectionMode::Single);
        sidebar_lists.append(&profiles_list);
        sidebar_scroll.set_child(Some(&sidebar_lists));
        sidebar_box.append(&sidebar_scroll);

        let update_sidebar_btn = gtk4::Button::new();
        update_sidebar_btn.add_css_class("suggested-action");
        let upd_row = gtk4::Box::new(Orientation::Horizontal, 10);
        upd_row.set_margin_top(6);
        upd_row.set_margin_bottom(6);
        upd_row.set_margin_start(8);
        upd_row.set_margin_end(8);
        upd_row.append(&gtk4::Image::from_icon_name("software-update-available-symbolic"));
        upd_row.append(&gtk4::Label::new(Some(&tr("Оновити Gradient"))));
        update_sidebar_btn.set_child(Some(&upd_row));
        update_sidebar_btn.set_margin_start(8);
        update_sidebar_btn.set_margin_end(8);
        update_sidebar_btn.set_visible(false);
        sidebar_box.append(&update_sidebar_btn);

        let whats_new_btn = gtk4::Button::new();
        whats_new_btn.add_css_class("flat");
        let wn_row = gtk4::Box::new(Orientation::Horizontal, 10);
        wn_row.set_margin_top(6);
        wn_row.set_margin_bottom(6);
        wn_row.set_margin_start(8);
        wn_row.set_margin_end(8);
        wn_row.append(&gtk4::Image::from_icon_name("dialog-information-symbolic"));
        wn_row.append(&gtk4::Label::new(Some(&tr("Що нового"))));
        whats_new_btn.set_child(Some(&wn_row));
        whats_new_btn.set_margin_start(8);
        whats_new_btn.set_margin_end(8);
        sidebar_box.append(&whats_new_btn);

        let settings_btn = gtk4::Button::new();
        settings_btn.add_css_class("flat");
        let settings_row = gtk4::Box::new(Orientation::Horizontal, 10);
        settings_row.set_margin_top(6);
        settings_row.set_margin_bottom(6);
        settings_row.set_margin_start(8);
        settings_row.set_margin_end(8);
        settings_row.append(&gtk4::Image::from_icon_name("emblem-system-symbolic"));
        settings_row.append(&gtk4::Label::new(Some(&tr("Налаштування"))));
        settings_btn.set_child(Some(&settings_row));
        settings_btn.set_margin_start(8);
        settings_btn.set_margin_end(8);
        settings_btn.set_margin_bottom(10);
        sidebar_box.append(&settings_btn);

        sidebar_toolbar.set_content(Some(&sidebar_box));
        let sidebar_page = adw::NavigationPage::new(&sidebar_toolbar, "Gradient");
        split_view.set_sidebar(Some(&sidebar_page));

        // Content area
        let content_toolbar = adw::ToolbarView::new();
        let content_header = adw::HeaderBar::new();

        let toggle_sidebar_btn = gtk4::ToggleButton::builder()
            .icon_name("sidebar-show-symbolic")
            .active(true)
            .tooltip_text(&tr("Бічне меню"))
            .build();
        split_view
            .bind_property("show-sidebar", &toggle_sidebar_btn, "active")
            .bidirectional()
            .sync_create()
            .build();
        split_view
            .bind_property("collapsed", &toggle_sidebar_btn, "visible")
            .sync_create()
            .build();
        content_header.pack_start(&toggle_sidebar_btn);

        let search_entry = gtk4::SearchEntry::builder()
            .placeholder_text(&tr("Пошук профілів (Ctrl+K)"))
            .build();
        search_entry.set_width_request(260);
        content_header.set_title_widget(Some(&search_entry));

        let offline_badge = gtk4::Label::new(Some(&tr("Офлайн")));
        offline_badge.add_css_class("pill-badge");
        offline_badge.add_css_class("badge-offline");
        offline_badge.set_visible(false);
        offline_badge.set_valign(Align::Center);
        content_header.pack_end(&offline_badge);

        let account_menu = gio::Menu::new();
        account_menu.append(Some(&tr("Керувати акаунтами")), Some("win.manage-accounts"));
        account_menu.append(Some(&tr("Увійти в Microsoft")), Some("win.ms-login"));
        account_menu.append(Some(&tr("Додати офлайн-акаунт")), Some("win.offline-login"));
        let account_avatar = gtk4::Image::from_icon_name("avatar-default-symbolic");
        account_avatar.set_pixel_size(22);
        account_avatar.add_css_class("avatar-image");
        let account_label = gtk4::Label::new(Some(&tr("Акаунт")));
        let account_btn_box = gtk4::Box::new(Orientation::Horizontal, 6);
        account_btn_box.append(&account_avatar);
        account_btn_box.append(&account_label);
        let account_btn = gtk4::MenuButton::builder()
            .child(&account_btn_box)
            .menu_model(&account_menu)
            .tooltip_text(&tr("Акаунти Minecraft"))
            .build();
        content_header.pack_end(&account_btn);

        content_toolbar.add_top_bar(&content_header);

        let core_locked_banner = adw::Banner::new(&tr("Ядро лаунчера заблоковано іншим екземпляром"));
        core_locked_banner.set_button_label(Some(&tr("Спробувати знову")));
        core_locked_banner.set_revealed(false);
        content_toolbar.add_top_bar(&core_locked_banner);

        let update_banner = adw::Banner::new(&tr("Доступно оновлення Gradient"));
        update_banner.set_button_label(Some(&tr("Оновити")));
        update_banner.set_revealed(false);
        content_toolbar.add_top_bar(&update_banner);

        let stack = gtk4::Stack::new();
        stack.set_transition_type(gtk4::StackTransitionType::Crossfade);
        stack.set_transition_duration(150);

        let library_view = LibraryView::new(ctx.clone());
        let profile_view = ProfileView::new(ctx.clone());
        bp.add_setter(&profile_view.switcher, "visible", Some(&false.to_value()));
        bp.add_setter(&profile_view.switcher_bar, "reveal", Some(&true.to_value()));
        let discover_view = DiscoverView::new(ctx.clone());
        let queue_view = QueueView::new(ctx.clone());
        let skins_view = SkinsView::new(ctx.clone());

        stack.add_named(&library_view.root, Some("library"));
        stack.add_named(&profile_view.root, Some("profile"));
        stack.add_named(&discover_view.root, Some("discover"));
        stack.add_named(&queue_view.root, Some("queue"));
        stack.add_named(&skins_view.root, Some("skins"));
        stack.set_visible_child_name("library");

        content_toolbar.set_content(Some(&stack));

        // Global bottom download bar
        let dl_bar = gtk4::Box::new(Orientation::Horizontal, 12);
        dl_bar.add_css_class("surface-card");
        dl_bar.set_margin_start(16);
        dl_bar.set_margin_end(16);
        dl_bar.set_margin_bottom(12);
        dl_bar.set_visible(false);
        let dl_spinner = gtk4::Spinner::new();
        dl_spinner.start();
        dl_bar.append(&dl_spinner);
        let dl_text_box = gtk4::Box::new(Orientation::Vertical, 4);
        dl_text_box.set_hexpand(true);
        let dl_title = gtk4::Label::new(Some(&tr("Завантаження...")));
        dl_title.set_halign(Align::Start);
        dl_title.add_css_class("heading");
        let dl_progress = gtk4::ProgressBar::new();
        dl_text_box.append(&dl_title);
        dl_text_box.append(&dl_progress);
        dl_bar.append(&dl_text_box);
        let dl_open_btn = gtk4::Button::with_label(&tr("Черга"));
        let ctx_dl = ctx.clone();
        dl_open_btn.connect_clicked(move |_| ctx_dl.open_queue());
        dl_bar.append(&dl_open_btn);
        content_toolbar.add_bottom_bar(&dl_bar);

        let content_page = adw::NavigationPage::new(&content_toolbar, "Gradient Launcher");
        split_view.set_content(Some(&content_page));

        // Профілі в бічному меню: відкритий профіль виділено тут, а не в розділах вище.
        let sidebar_profiles: Rc<RefCell<Vec<Profile>>> = Rc::new(RefCell::new(Vec::new()));
        {
            let ctx = ctx.clone();
            let sidebar_profiles = sidebar_profiles.clone();
            profiles_list.connect_row_activated(move |_, row| {
                let profile = sidebar_profiles.borrow().get(row.index() as usize).cloned();
                if let Some(profile) = profile {
                    ctx.open_profile(profile);
                }
            });
        }
        let opened_profile: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        {
            let profiles_list = profiles_list.clone();
            let opened_profile = opened_profile.clone();
            stack.connect_visible_child_name_notify(move |stack| {
                if stack.visible_child_name().as_deref() != Some("profile") {
                    *opened_profile.borrow_mut() = None;
                    profiles_list.unselect_all();
                }
            });
        }

        // Wire callbacks
        {
            let stack = stack.clone();
            let pv = profile_view.clone();
            let search = search_entry.clone();
            let sidebar_list = sidebar_list.clone();
            let profiles_list = profiles_list.clone();
            let sidebar_profiles = sidebar_profiles.clone();
            let opened_profile = opened_profile.clone();
            *ctx.on_open_profile.borrow_mut() = Some(Box::new(move |profile: Profile| {
                let index = sidebar_profiles.borrow().iter().position(|p| p.id == profile.id);
                *opened_profile.borrow_mut() = Some(profile.id.clone());
                sidebar_list.unselect_all();
                profiles_list.select_row(index.and_then(|i| profiles_list.row_at_index(i as i32)).as_ref());
                pv.load_profile(profile);
                search.set_visible(false);
                stack.set_visible_child_name("profile");
            }));
        }
        {
            let stack = stack.clone();
            let sidebar_list = sidebar_list.clone();
            let lib_row = lib_row.clone();
            let search = search_entry.clone();
            *ctx.on_back_library.borrow_mut() = Some(Box::new(move || {
                sidebar_list.select_row(Some(&lib_row));
                search.set_visible(true);
                stack.set_visible_child_name("library");
            }));
        }
        {
            let lv = library_view.clone();
            *ctx.on_refresh_library.borrow_mut() = Some(Box::new(move || {
                lv.refresh();
            }));
        }
        {
            let pv = profile_view.clone();
            let qv = queue_view.clone();
            *ctx.on_profiles_loaded.borrow_mut() = Some(Box::new(move |profiles| {
                let changed = {
                    let shown = sidebar_profiles.borrow();
                    shown.len() != profiles.len()
                        || shown.iter().zip(profiles).any(|(a, b)| {
                            a.id != b.id || a.name != b.name || a.icon != b.icon || a.running != b.running
                        })
                };
                *sidebar_profiles.borrow_mut() = profiles.to_vec();
                if changed {
                    while let Some(child) = profiles_list.first_child() {
                        profiles_list.remove(&child);
                    }
                    let opened = opened_profile.borrow().clone();
                    for profile in profiles {
                        let row = make_profile_row(profile);
                        profiles_list.append(&row);
                        if opened.as_deref() == Some(profile.id.as_str()) {
                            profiles_list.select_row(Some(&row));
                        }
                    }
                    profiles_heading.set_visible(!profiles.is_empty());
                }
                pv.sync_profile_state(profiles);
                qv.render(); // назви завдань беруться зі списку профілів
            }));
        }
        {
            let ctx_acc = ctx.clone();
            let lbl = account_label.clone();
            let avt = account_avatar.clone();
            *ctx.on_refresh_accounts.borrow_mut() = Some(Box::new(move || {
                refresh_active_account(&ctx_acc, &lbl, &avt);
            }));
        }
        {
            let stack = stack.clone();
            let sidebar_list = sidebar_list.clone();
            let queue_row = queue_row.clone();
            let qv = queue_view.clone();
            let search = search_entry.clone();
            *ctx.on_open_queue.borrow_mut() = Some(Box::new(move || {
                sidebar_list.select_row(Some(&queue_row));
                search.set_visible(false);
                qv.refresh();
                stack.set_visible_child_name("queue");
            }));
        }
        {
            let stack = stack.clone();
            let sidebar_list = sidebar_list.clone();
            let skins_row = skins_row.clone();
            let sv = skins_view.clone();
            let search = search_entry.clone();
            *ctx.on_open_skins.borrow_mut() = Some(Box::new(move || {
                sidebar_list.select_row(Some(&skins_row));
                search.set_visible(false);
                sv.ensure_loaded();
                stack.set_visible_child_name("skins");
            }));
        }
        {
            let stack = stack.clone();
            let sidebar_list = sidebar_list.clone();
            let disc_row = disc_row.clone();
            let dv = discover_view.clone();
            let search = search_entry.clone();
            *ctx.on_open_discover.borrow_mut() = Some(Box::new(move || {
                sidebar_list.select_row(Some(&disc_row));
                search.set_visible(false);
                dv.ensure_loaded();
                stack.set_visible_child_name("discover");
            }));
        }
        {
            let lv = library_view.clone();
            let pv = profile_view.clone();
            let skins_row = skins_row.clone();
            let stack = stack.clone();
            let sidebar_list = sidebar_list.clone();
            let lib_row = lib_row.clone();
            let search = search_entry.clone();
            *ctx.on_preferences_changed.borrow_mut() = Some(Box::new(move |prefs: PreferencesValues| {
                skins_row.set_visible(prefs.show_skin_selector_in_sidebar);
                if !prefs.show_skin_selector_in_sidebar
                    && stack.visible_child_name().as_deref() == Some("skins")
                {
                    sidebar_list.select_row(Some(&lib_row));
                    search.set_visible(true);
                    stack.set_visible_child_name("library");
                }
                lv.apply_preferences(&prefs);
                pv.apply_preferences(&prefs);
            }));
        }

        // Queue active count badge
        {
            let badge = queue_badge.clone();
            queue_view.set_active_count_callback(move |count| {
                badge.set_visible(count > 0);
                badge.set_text(&count.to_string());
            });
        }

        // Sidebar navigation
        {
            let stack_nav = stack.clone();
            let stack = stack.clone();
            let search = search_entry.clone();
            let dv = discover_view.clone();
            let qv = queue_view.clone();
            let lv = library_view.clone();
            let sv = skins_view.clone();
            let navigate = Rc::new(move |index: i32| {
                match index {
                    0 => {
                        search.set_visible(true);
                        lv.refresh();
                        stack.set_visible_child_name("library");
                    }
                    1 => {
                        search.set_visible(false);
                        dv.ensure_loaded();
                        stack.set_visible_child_name("discover");
                    }
                    2 => {
                        search.set_visible(false);
                        qv.refresh();
                        stack.set_visible_child_name("queue");
                    }
                    3 => {
                        search.set_visible(false);
                        sv.ensure_loaded();
                        stack.set_visible_child_name("skins");
                    }
                    _ => {}
                }
            });
            {
                let navigate = navigate.clone();
                sidebar_list.connect_row_selected(move |_, row| {
                    if let Some(row) = row {
                        navigate(row.index());
                    }
                });
            }
            // З профілю повертаємося в той самий розділ: його рядок уже вибраний,
            // тож row-selected не спрацьовує.
            sidebar_list.connect_row_activated(move |_, row| {
                if stack_nav.visible_child_name().as_deref() == Some("profile") {
                    navigate(row.index());
                }
            });
        }

        // Search filter
        {
            let search = search_entry.clone();
            library_view.set_reset_search(move || search.set_text(""));
        }
        {
            let lv = library_view.clone();
            search_entry.connect_search_changed(move |entry| {
                lv.set_filter(&entry.text());
            });
        }

        // What's new & Settings buttons
        {
            let ctx_wn = ctx.clone();
            whats_new_btn.connect_clicked(move |_| {
                open_whats_new_window(&ctx_wn);
            });
        }
        {
            let ctx_set = ctx.clone();
            settings_btn.connect_clicked(move |_| {
                open_settings_window(&ctx_set);
            });
        }

        // Window actions
        register_actions(&window, &ctx);

        // Ctrl+K shortcut -> Command Palette
        let key_ctrl = gtk4::EventControllerKey::new();
        let ctx_key = ctx.clone();
        key_ctrl.connect_key_pressed(move |_, key, _, mods| {
            if mods.contains(gdk::ModifierType::CONTROL_MASK)
                && matches!(
                    key,
                    gdk::Key::k
                        | gdk::Key::K
                        | gdk::Key::Cyrillic_el
                        | gdk::Key::Cyrillic_EL
                )
            {
                open_command_palette(&ctx_key);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        window.add_controller(key_ctrl);

        // Закриття вікна не перериває гру та встановлення: ядро завершиться саме
        let reloading = Rc::new(Cell::new(false));
        let core_close = core.clone();
        let reloading_close = reloading.clone();
        window.connect_close_request(move |_| {
            if !reloading_close.get() {
                core_close.detach();
            }
            glib::Propagation::Proceed
        });

        // Drag & Drop (.mrpack, .jar, .zip, .png)
        let drop_target = gtk4::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        let ctx_drop = ctx.clone();
        let stack_drop = stack.clone();
        let pv_drop = profile_view.clone();
        let sv_drop = skins_view.clone();
        drop_target.connect_drop(move |_, value, _, _| {
            if let Ok(list) = value.get::<gdk::FileList>() {
                for file in list.files() {
                    if let Some(path) = file.path() {
                        let ext = path
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(str::to_lowercase)
                            .unwrap_or_default();
                        match ext.as_str() {
                            "mrpack" => {
                                let ctx = ctx_drop.clone();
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
                                            ctx.show_toast(&tr("Імпорт .mrpack розпочато."));
                                            ctx.open_queue();
                                            ctx.refresh_library();
                                        }
                                        Err(err) => ctx.show_error(&err),
                                    }
                                });
                            }
                            "jar" | "zip" => {
                                if stack_drop.visible_child_name().as_deref() == Some("profile") {
                                    pv_drop.handle_dropped_file(path);
                                } else {
                                    ctx_drop.show_toast(&tr("Відкрийте профіль, щоб додати .jar або .zip."));
                                }
                            }
                            "png" => {
                                let file_name = path
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("skin.png")
                                    .to_owned();
                                let sv_c = sv_drop.clone();
                                let p_c = path.clone();
                                confirm_dialog(
                                    &ctx_drop.window,
                                    &tr("Завантажити скін Minecraft?"),
                                    &format!(
                                        "{} «{}»?",
                                        tr("Встановити цей PNG-файл як скін Minecraft:"),
                                        file_name
                                    ),
                                    &tr("Завантажити"),
                                    false,
                                    move || {
                                        sv_c.handle_dropped_skin(p_c.clone());
                                    },
                                );
                            }
                            _ => {}
                        }
                    }
                }
                return true;
            }
            false
        });
        window.add_controller(drop_target);

        // Initial data load
        library_view.refresh();
        queue_view.refresh();
        refresh_active_account(&ctx, &account_label, &account_avatar);
        check_network_status(&ctx, &offline_badge);
        load_and_apply_preferences(&ctx);

        // Background update check
        let pending_update_url: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let trigger_update = {
            let ctx_upd = ctx.clone();
            let url_holder = pending_update_url.clone();
            let banner = update_banner.clone();
            let side_btn = update_sidebar_btn.clone();
            move || {
                let Some(url) = url_holder.borrow().clone() else {
                    return;
                };
                banner.set_revealed(false);
                side_btn.set_sensitive(false);
                let ctx = ctx_upd.clone();
                let side_btn = side_btn.clone();
                glib::spawn_future_local(async move {
                    ctx.show_toast(&tr("Завантаження оновлення..."));
                    match install_update(&ctx.core, &url).await {
                        Ok(UpdateOutcome::Restarting) => {
                            ctx.show_toast(&tr("Оновлення встановлено, перезапуск..."));
                            ctx.window.close();
                        }
                        Ok(UpdateOutcome::OpenInBrowser(dl)) => {
                            side_btn.set_sensitive(true);
                            if let Err(err) = launch_web_url(&ctx.window, &dl) {
                                ctx.show_error(&err);
                            }
                        }
                        Err(err) => {
                            side_btn.set_sensitive(true);
                            ctx.show_error(&err);
                        }
                    }
                });
            }
        };

        {
            let ctx_upd = ctx.clone();
            let banner = update_banner.clone();
            let side_btn = update_sidebar_btn.clone();
            let url_holder = pending_update_url.clone();
            let trig = trigger_update.clone();
            glib::spawn_future_local(async move {
                if let Ok(check) = ctx_upd
                    .core
                    .call::<UpdateCheck>(json!({ "method": "check_update" }))
                    .await
                {
                    if let Some(avail) = check.available {
                        banner.set_title(&tr_args("Доступно оновлення Gradient {0}", &[&avail.version]));
                        *url_holder.borrow_mut() = Some(avail.download_url);
                        banner.set_revealed(true);
                        side_btn.set_visible(true);

                        if dismissed_update_version().as_deref() != Some(avail.version.as_str()) {
                            let dlg = adw::MessageDialog::new(
                                Some(&ctx_upd.window),
                                Some(&tr_args("Доступно оновлення Gradient {0}", &[&avail.version])),
                                Some(&tr("Нова версія готова до встановлення. Завантажити та перезапустити лаунчер?")),
                            );
                            dlg.add_response("later", &tr("Пізніше"));
                            dlg.add_response("update", &tr("Оновити"));
                            dlg.set_default_response(Some("update"));
                            dlg.set_response_appearance("update", adw::ResponseAppearance::Suggested);
                            let ver = avail.version.clone();
                            let trig_dlg = trig.clone();
                            dlg.connect_response(None, move |_, resp| {
                                if resp == "update" {
                                    trig_dlg();
                                } else {
                                    set_dismissed_update_version(&ver);
                                }
                            });
                            dlg.present();
                        }
                    }
                }
            });
        }
        {
            let trig = trigger_update.clone();
            update_banner.connect_button_clicked(move |_| trig());
        }
        {
            let trig = trigger_update.clone();
            update_sidebar_btn.connect_clicked(move |_| trig());
        }

        {
            let ctx_retry = ctx.clone();
            let lv_r = library_view.clone();
            let qv_r = queue_view.clone();
            let lbl_r = account_label.clone();
            let avt_r = account_avatar.clone();
            let badge_r = offline_badge.clone();
            core_locked_banner.connect_button_clicked(move |banner| {
                banner.set_revealed(false);
                let ctx = ctx_retry.clone();
                let banner = banner.clone();
                let lv = lv_r.clone();
                let qv = qv_r.clone();
                let lbl = lbl_r.clone();
                let avt = avt_r.clone();
                let badge = badge_r.clone();
                glib::spawn_future_local(async move {
                    match ctx.core.retry_start().await {
                        Ok(()) => {
                            lv.refresh();
                            qv.refresh();
                            refresh_active_account(&ctx, &lbl, &avt);
                            check_network_status(&ctx, &badge);
                            load_and_apply_preferences(&ctx);
                        }
                        Err(err) => {
                            if is_core_locked_error(&err) {
                                banner.set_revealed(true);
                            }
                            ctx.show_error(&err);
                        }
                    }
                });
            });
        }

        // Subscribe to CoreClient push events
        {
            let lv = library_view.clone();
            let pv = profile_view.clone();
            let qv = queue_view.clone();
            let ctx_evt = ctx.clone();
            let app_c = app.clone();
            let dl_bar_c = dl_bar.clone();
            let dl_title_c = dl_title.clone();
            let dl_progress_c = dl_progress.clone();
            let stack_c = stack.clone();
            let locked_banner_c = core_locked_banner.clone();
            let active_jobs: Rc<RefCell<HashMap<uuid::Uuid, InstallJob>>> =
                Rc::new(RefCell::new(HashMap::new()));
            glib::spawn_future_local(async move {
                while let Ok(event) = event_rx.recv().await {
                    match event {
                        CoreEvent::Job(job) => {
                            let active = matches!(job.status.as_str(), "queued" | "running");
                            {
                                let mut jobs_map = active_jobs.borrow_mut();
                                if active {
                                    jobs_map.insert(job.job_id, job.clone());
                                } else {
                                    jobs_map.remove(&job.job_id);
                                }
                            }
                            let on_queue = stack_c.visible_child_name().as_deref() == Some("queue");
                            let display_job = {
                                let jobs_map = active_jobs.borrow();
                                jobs_map
                                    .values()
                                    .find(|j| j.status == "running")
                                    .or_else(|| jobs_map.values().next())
                                    .cloned()
                            };
                            if let Some(ref djob) = display_job {
                                if !on_queue {
                                    let name = djob
                                        .instance_id
                                        .as_deref()
                                        .and_then(|id| {
                                            ctx_evt
                                                .profiles
                                                .borrow()
                                                .iter()
                                                .find(|p| p.id == id)
                                                .map(|p| p.name.clone())
                                        })
                                        .unwrap_or_else(|| tr("Модпак"));
                                    let pct = djob
                                        .progress
                                        .map(|p| format!(" · {:.0}%", (p * 100.0).clamp(0.0, 100.0)))
                                        .unwrap_or_default();
                                    dl_title_c.set_text(&format!(
                                        "{}: {name}{pct}",
                                        tr("Завантаження")
                                    ));
                                    if let Some(p) = djob.progress {
                                        dl_progress_c.set_fraction(p.clamp(0.0, 1.0));
                                    } else {
                                        dl_progress_c.pulse();
                                    }
                                    dl_bar_c.set_visible(true);
                                } else {
                                    dl_bar_c.set_visible(false);
                                }
                            } else {
                                dl_bar_c.set_visible(false);
                            }
                            if matches!(job.status.as_str(), "succeeded" | "completed" | "failed") {
                                let msg = if job.status == "failed" {
                                    friendly_install_error(job.error.as_deref().unwrap_or(""))
                                } else {
                                    tr("Встановлення завершено.")
                                };
                                if job.status == "failed" {
                                    ctx_evt.show_error(&msg);
                                } else {
                                    ctx_evt.show_toast(&msg);
                                }
                                if !ctx_evt.window.is_active() {
                                    let notif = gio::Notification::new("Gradient Launcher");
                                    notif.set_body(Some(&msg));
                                    app_c.send_notification(Some("gradient-job"), &notif);
                                }
                            }
                            qv.on_job_event(job);
                        }
                        CoreEvent::Instance { .. } | CoreEvent::Process { .. } => lv.refresh(),
                        CoreEvent::Log { instance_id } => pv.on_log_event(&instance_id),
                        CoreEvent::CoreExited(msg) => ctx_evt.show_error(&msg),
                        CoreEvent::CoreLocked(msg) => {
                            locked_banner_c.set_revealed(true);
                            ctx_evt.show_error(&msg);
                        }
                    }
                }
            });
        }

        Self {
            window,
            ctx,
            reloading,
        }
    }

    pub fn set_language_reload_callback(&self, cb: impl Fn() + 'static) {
        *self.ctx.on_language_changed.borrow_mut() = Some(Box::new(cb));
    }

    pub async fn prepare_reload(&self) {
        self.reloading.set(true);
        self.ctx.core.detach_async().await;
        self.window.close();
    }

    pub fn present(&self) {
        self.window.present();
    }

    pub fn handle_open_path(&self, path: PathBuf) {
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("mrpack"))
        {
            let ctx = self.ctx.clone();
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
        }
    }

    pub fn handle_open_uri(&self, uri: String) {
        if uri.starts_with("gradient-native://") {
            let ctx = self.ctx.clone();
            glib::spawn_future_local(async move {
                match ctx
                    .core
                    .call::<serde_json::Value>(json!({
                        "method": "resolve_profile_shortcut",
                        "url": uri
                    }))
                    .await
                {
                    Ok(val) => {
                        if let Some(id) = val.get("id").and_then(|v| v.as_str()) {
                            let profiles = ctx.profiles.borrow().clone();
                            if let Some(found) = profiles.into_iter().find(|p| p.id == id) {
                                ctx.open_profile(found);
                            }
                        }
                    }
                    Err(err) => ctx.show_error(&err),
                }
            });
        }
    }
}

fn make_profile_row(profile: &Profile) -> gtk4::ListBoxRow {
    let line = gtk4::Box::new(Orientation::Horizontal, 10);
    line.set_margin_top(4);
    line.set_margin_bottom(4);
    line.set_margin_start(6);
    line.set_margin_end(6);

    let avatar = adw::Avatar::new(22, Some(&profile.name), true);
    if let Some(texture) = profile.icon.as_deref().and_then(texture_from_path) {
        avatar.set_custom_image(Some(&texture));
    }
    line.append(&avatar);

    let name = gtk4::Label::new(Some(&profile.name));
    name.set_halign(Align::Start);
    name.set_hexpand(true);
    name.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    line.append(&name);
    if profile.running {
        let running = gtk4::Image::from_icon_name("media-playback-start-symbolic");
        running.add_css_class("success");
        running.set_tooltip_text(Some(&tr("Запущено")));
        line.append(&running);
    }

    let row = gtk4::ListBoxRow::new();
    row.set_tooltip_text(Some(&profile.name));
    row.set_child(Some(&line));
    row
}

fn make_nav_row(label: &str, icon_name: &str, badge: Option<&gtk4::Label>) -> gtk4::ListBoxRow {
    let box_row = gtk4::Box::new(Orientation::Horizontal, 10);
    box_row.set_margin_top(6);
    box_row.set_margin_bottom(6);
    box_row.set_margin_start(6);
    box_row.set_margin_end(6);

    box_row.append(&gtk4::Image::from_icon_name(icon_name));
    let lbl = gtk4::Label::new(Some(label));
    lbl.set_halign(Align::Start);
    lbl.set_hexpand(true);
    box_row.append(&lbl);

    if let Some(badge) = badge {
        box_row.append(badge);
    }

    let row = gtk4::ListBoxRow::new();
    row.set_child(Some(&box_row));
    row
}

fn register_actions(window: &adw::ApplicationWindow, ctx: &AppContext) {
    let act_new = gio::SimpleAction::new("new-profile", None);
    let ctx_new = ctx.clone();
    act_new.connect_activate(move |_, _| open_create_profile_dialog(&ctx_new));
    window.add_action(&act_new);

    let act_imp = gio::SimpleAction::new("import-mrpack", None);
    let ctx_imp = ctx.clone();
    act_imp.connect_activate(move |_, _| open_import_mrpack_dialog(&ctx_imp));
    window.add_action(&act_imp);

    let act_imp_lnch = gio::SimpleAction::new("import-launcher", None);
    let ctx_imp_lnch = ctx.clone();
    act_imp_lnch.connect_activate(move |_, _| open_import_launcher_dialog(&ctx_imp_lnch));
    window.add_action(&act_imp_lnch);

    let act_skins = gio::SimpleAction::new("skins", None);
    let ctx_skins = ctx.clone();
    act_skins.connect_activate(move |_, _| ctx_skins.open_skins());
    window.add_action(&act_skins);

    let act_acc = gio::SimpleAction::new("manage-accounts", None);
    let ctx_acc = ctx.clone();
    act_acc.connect_activate(move |_, _| open_accounts_window(&ctx_acc));
    window.add_action(&act_acc);

    let act_ms = gio::SimpleAction::new("ms-login", None);
    let ctx_ms = ctx.clone();
    act_ms.connect_activate(move |_, _| open_microsoft_login_dialog(&ctx_ms));
    window.add_action(&act_ms);

    let act_off = gio::SimpleAction::new("offline-login", None);
    let ctx_off = ctx.clone();
    act_off.connect_activate(move |_, _| open_offline_login_dialog(&ctx_off));
    window.add_action(&act_off);
}

fn refresh_active_account(ctx: &AppContext, label: &gtk4::Label, avatar: &gtk4::Image) {
    let ctx = ctx.clone();
    let label = label.clone();
    let avatar = avatar.clone();
    glib::spawn_future_local(async move {
        if let Ok(accounts) = ctx.core.call::<Vec<Account>>(json!({ "method": "accounts" })).await {
            if let Some(selected) = accounts.into_iter().find(|a| a.selected) {
                label.set_text(&selected.name);
                if let Some(tex) = selected.avatar_png.as_deref().and_then(texture_from_base64_png) {
                    avatar.set_paintable(Some(&tex));
                } else {
                    avatar.set_icon_name(Some("avatar-default-symbolic"));
                }
            } else {
                label.set_text(&tr("Акаунт"));
                avatar.set_icon_name(Some("avatar-default-symbolic"));
            }
        }
    });
}

fn load_and_apply_preferences(ctx: &AppContext) {
    let ctx = ctx.clone();
    glib::spawn_future_local(async move {
        if let Ok(prefs) = ctx
            .core
            .call::<PreferencesValues>(json!({
                "method": "preferences",
                "request": { "action": "read" }
            }))
            .await
        {
            ctx.apply_preferences(prefs);
        }
    });
}

fn check_network_status(ctx: &AppContext, badge: &gtk4::Label) {
    let ctx = ctx.clone();
    let badge = badge.clone();
    glib::spawn_future_local(async move {
        if let Ok(status) = ctx
            .core
            .call::<NetworkStatus>(json!({ "method": "network_status" }))
            .await
        {
            badge.set_visible(!status.online);
        }
    });
}
