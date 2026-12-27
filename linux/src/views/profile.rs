use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use gtk4::{Align, Orientation, gdk, gio, glib};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use serde_json::json;

use crate::core_client::runtime;
use crate::i18n::{tr, tr_args};
use crate::models::{
    ContentItem, CrashAnalysis, InstalledModVersionsResponse, LogHistoryEntry,
    ModpackVersionsResponse, PreferencesValues, ProcessMemoryInfo, Profile, ProfileFileEntry,
    ProfileLaunchSettings, ProfileSizeInfo, ScreenshotEntry, ServerEntry, ServerPing,
    UpdateAllResult, UploadLogResponse, WorldEntry,
};
use crate::views::transfer::{open_export_profile_dialog, open_groups_dialog};
use crate::views::{
    AppContext, attach_escape_close, confirm_dialog, loader_display_name,
};

#[derive(Clone)]
pub struct ProfileView {
    pub root: gtk4::Box,
    pub switcher: adw::ViewSwitcher,
    pub switcher_bar: adw::ViewSwitcherBar,
    ctx: AppContext,
    current_profile: Rc<RefCell<Option<Profile>>>,
    preparing_profile_id: Rc<RefCell<Option<String>>>,
    stopping_profile_id: Rc<RefCell<Option<String>>>,
    title_label: gtk4::Label,
    subtitle_label: gtk4::Label,
    ram_badge: gtk4::Label,
    play_btn: gtk4::Button,
    tab_stack: adw::ViewStack,
    worlds_page: adw::ViewStackPage,
    shots_page: adw::ViewStackPage,
    files_page: adw::ViewStackPage,
    loaded_tabs: Rc<RefCell<std::collections::HashSet<String>>>,
    content_list: gtk4::ListBox,
    content_items: Rc<RefCell<Vec<ContentItem>>>,
    content_search: gtk4::SearchEntry,
    content_kind_drop: gtk4::DropDown,
    worlds_list: gtk4::ListBox,
    servers_list: gtk4::ListBox,
    screenshots_flow: gtk4::FlowBox,
    screenshot_cache: Rc<RefCell<HashMap<String, gdk::Texture>>>,
    files_list: gtk4::ListBox,
    files_breadcrumbs: gtk4::Box,
    files_search_entry: gtk4::SearchEntry,
    files_up_btn: gtk4::Button,
    current_files_dir: Rc<RefCell<String>>,
    loaded_files: Rc<RefCell<Vec<ProfileFileEntry>>>,
    log_buffer: gtk4::TextBuffer,
    log_text_view: gtk4::TextView,
    raw_log_text: Rc<RefCell<String>>,
    log_search_entry: gtk4::SearchEntry,
    log_level_drop: gtk4::DropDown,
    log_autoscroll: gtk4::CheckButton,
    log_history_drop: gtk4::DropDown,
    log_history_items: Rc<RefCell<Vec<LogHistoryEntry>>>,
    // Per-profile settings fields
    cfg_memory: adw::EntryRow,
    cfg_java: adw::EntryRow,
    cfg_args: adw::EntryRow,
    cfg_width: adw::EntryRow,
    cfg_height: adw::EntryRow,
    cfg_fullscreen: adw::ComboRow,
    cfg_game_ver: adw::ComboRow,
    cfg_game_ver_model: gtk4::StringList,
    cfg_loader: adw::ComboRow,
    cfg_loader_ver: adw::ComboRow,
    cfg_loader_ver_model: gtk4::StringList,
    cfg_show_pack_content: adw::SwitchRow,
    cfg_allow_pack_edit: adw::SwitchRow,
    show_pack_content: std::rc::Rc<std::cell::Cell<bool>>,
    allow_pack_edit: std::rc::Rc<std::cell::Cell<bool>>,
    loading_cfg: std::rc::Rc<std::cell::Cell<bool>>,
    /// Профіль, чиї значення зараз показує форма налаштувань. `None`, поки форма завантажується.
    cfg_profile: Rc<RefCell<Option<String>>>,
    /// Змінюється з кожним завантаженням форми чи списку версій, щоб відкидати застарілі відповіді.
    cfg_generation: Rc<std::cell::Cell<u64>>,
    /// Зміна версії гри чи завантажувача, яка ще чекає на список версій завантажувача.
    cfg_pending: Rc<RefCell<Option<serde_json::Value>>>,
    log_debounce_pending: std::rc::Rc<std::cell::Cell<bool>>,
}

impl ProfileView {
    pub fn new(ctx: AppContext) -> Self {
        let root = gtk4::Box::new(Orientation::Vertical, 0);

        // Top profile banner
        let top_bar = gtk4::Box::new(Orientation::Horizontal, 12);
        top_bar.set_margin_top(16);
        top_bar.set_margin_bottom(12);
        top_bar.set_margin_start(20);
        top_bar.set_margin_end(20);

        let back_btn = gtk4::Button::from_icon_name("go-previous-symbolic");
        back_btn.set_tooltip_text(Some(&tr("Назад до бібліотеки")));
        let ctx_back = ctx.clone();
        back_btn.connect_clicked(move |_| ctx_back.back_to_library());
        top_bar.append(&back_btn);

        let title_box = gtk4::Box::new(Orientation::Vertical, 2);
        title_box.set_hexpand(true);
        let title_label = gtk4::Label::new(Some(&tr("Профіль")));
        title_label.set_halign(Align::Start);
        title_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        title_label.add_css_class("title-2");
        let subtitle_label = gtk4::Label::new(None);
        subtitle_label.set_halign(Align::Start);
        subtitle_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        subtitle_label.add_css_class("caption");
        subtitle_label.add_css_class("muted-label");
        title_box.append(&title_label);
        title_box.append(&subtitle_label);
        top_bar.append(&title_box);

        let ram_badge = gtk4::Label::new(None);
        ram_badge.add_css_class("pill-badge");
        ram_badge.add_css_class("ram-badge");
        ram_badge.set_valign(Align::Center);
        ram_badge.set_visible(false);
        top_bar.append(&ram_badge);

        let folder_btn = gtk4::Button::from_icon_name("folder-open-symbolic");
        folder_btn.set_tooltip_text(Some(&tr("Відкрити папку профілю")));
        top_bar.append(&folder_btn);

        let play_btn = gtk4::Button::with_label(&tr("Грати"));
        play_btn.add_css_class("suggested-action");
        play_btn.add_css_class("pill");
        top_bar.append(&play_btn);

        let more_menu = gio::Menu::new();
        more_menu.append(Some(&tr("Змінити іконку")), Some("profile.icon"));
        more_menu.append(Some(&tr("Групи")), Some("profile.groups"));
        more_menu.append(Some(&tr("Оновити модпак")), Some("profile.update-modpack"));
        more_menu.append(Some(&tr("Експортувати .mrpack")), Some("profile.export"));
        more_menu.append(Some(&tr("Створити ярлик (.desktop)")), Some("profile.shortcut"));
        more_menu.append(Some(&tr("Перейменувати")), Some("profile.rename"));
        more_menu.append(Some(&tr("Дублювати")), Some("profile.duplicate"));
        more_menu.append(Some(&tr("Видалити профіль")), Some("profile.remove"));
        let more_btn = gtk4::MenuButton::builder()
            .icon_name("view-more-symbolic")
            .menu_model(&more_menu)
            .tooltip_text(tr("Дії профілю"))
            .build();
        top_bar.append(&more_btn);

        root.append(&top_bar);

        // ViewSwitcher + ViewStack
        let stack = adw::ViewStack::new();
        stack.set_vexpand(true);

        let switcher = adw::ViewSwitcher::builder()
            .stack(&stack)
            .policy(adw::ViewSwitcherPolicy::Wide)
            .build();
        switcher.set_halign(Align::Center);
        switcher.set_margin_bottom(8);
        let switcher_bar = adw::ViewSwitcherBar::builder()
            .stack(&stack)
            .reveal(false)
            .build();
        root.append(&switcher);
        root.append(&gtk4::Separator::new(Orientation::Horizontal));
        root.append(&stack);
        root.append(&switcher_bar);

        // 1. Content Tab
        let content_tab = gtk4::Box::new(Orientation::Vertical, 12);
        content_tab.set_margin_top(14);
        content_tab.set_margin_bottom(16);
        content_tab.set_margin_start(20);
        content_tab.set_margin_end(20);

        let content_toolbar = gtk4::Box::new(Orientation::Horizontal, 8);
        let content_search = gtk4::SearchEntry::new();
        content_search.set_placeholder_text(Some(&tr("Пошук контенту")));
        content_search.set_hexpand(true);
        let content_kind_drop = gtk4::DropDown::from_strings(&[
            &tr("Усі"),
            &tr("Моди"),
            &tr("Пакети ресурсів"),
            &tr("Шейдери"),
            &tr("Пакети даних"),
            &tr("Є оновлення"),
        ]);
        content_kind_drop.set_tooltip_text(Some(&tr("Фільтр контенту")));
        // Тип вибирають разом із файлом: окремий список поруч не пояснював, що стосується лише ZIP.
        let add_menu = gio::Menu::new();
        for (label, kind) in [
            ("Мод (.jar)", "mod"),
            ("Пакет ресурсів (.zip)", "resourcepack"),
            ("Шейдер (.zip)", "shader"),
            ("Пакет даних (.zip)", "datapack"),
        ] {
            let item = gio::MenuItem::new(Some(&tr(label)), None);
            item.set_action_and_target_value(Some("content.add"), Some(&kind.to_variant()));
            add_menu.append_item(&item);
        }
        let add_mod_btn = gtk4::MenuButton::builder()
            .label(tr("Додати файл"))
            .menu_model(&add_menu)
            .build();
        let update_all_btn = gtk4::Button::with_label(&tr("Оновити все"));
        update_all_btn.add_css_class("suggested-action");
        let refresh_content_btn = gtk4::Button::from_icon_name("view-refresh-symbolic");
        refresh_content_btn.set_tooltip_text(Some(&tr("Оновити список")));
        content_toolbar.append(&content_search);
        content_toolbar.append(&content_kind_drop);
        content_toolbar.append(&add_mod_btn);
        content_toolbar.append(&update_all_btn);
        content_toolbar.append(&refresh_content_btn);
        content_tab.append(&content_toolbar);

        let content_list = gtk4::ListBox::new();
        content_list.add_css_class("boxed-list");
        content_list.set_selection_mode(gtk4::SelectionMode::None);
        let content_scroll = gtk4::ScrolledWindow::new();
        content_scroll.set_vexpand(true);
        content_scroll.set_child(Some(&content_list));
        content_tab.append(&content_scroll);
        stack.add_titled_with_icon(&content_tab, Some("content"), &tr("Контент"), "application-x-addon-symbolic");

        // 2. Worlds Tab
        let worlds_tab = gtk4::Box::new(Orientation::Vertical, 12);
        worlds_tab.set_margin_top(14);
        worlds_tab.set_margin_bottom(16);
        worlds_tab.set_margin_start(20);
        worlds_tab.set_margin_end(20);
        let worlds_list = gtk4::ListBox::new();
        worlds_list.add_css_class("boxed-list");
        worlds_list.set_selection_mode(gtk4::SelectionMode::None);
        let worlds_scroll = gtk4::ScrolledWindow::new();
        worlds_scroll.set_vexpand(true);
        worlds_scroll.set_child(Some(&worlds_list));
        worlds_tab.append(&worlds_scroll);
        let worlds_page = stack.add_titled_with_icon(&worlds_tab, Some("worlds"), &tr("Світи"), "folder-saved-search-symbolic");

        // 3. Servers Tab
        let servers_tab = gtk4::Box::new(Orientation::Vertical, 12);
        servers_tab.set_margin_top(14);
        servers_tab.set_margin_bottom(16);
        servers_tab.set_margin_start(20);
        servers_tab.set_margin_end(20);
        let servers_toolbar = gtk4::Box::new(Orientation::Horizontal, 8);
        let add_server_btn = gtk4::Button::with_label(&tr("Додати сервер"));
        add_server_btn.add_css_class("suggested-action");
        servers_toolbar.append(&add_server_btn);
        servers_tab.append(&servers_toolbar);

        let servers_list = gtk4::ListBox::new();
        servers_list.add_css_class("boxed-list");
        servers_list.set_selection_mode(gtk4::SelectionMode::None);
        let servers_scroll = gtk4::ScrolledWindow::new();
        servers_scroll.set_vexpand(true);
        servers_scroll.set_child(Some(&servers_list));
        servers_tab.append(&servers_scroll);
        stack.add_titled_with_icon(&servers_tab, Some("servers"), &tr("Сервери"), "network-server-symbolic");

        // 4. Screenshots Tab
        let shots_tab = gtk4::Box::new(Orientation::Vertical, 12);
        shots_tab.set_margin_top(14);
        shots_tab.set_margin_bottom(16);
        shots_tab.set_margin_start(20);
        shots_tab.set_margin_end(20);
        let shots_toolbar = gtk4::Box::new(Orientation::Horizontal, 8);
        let export_shots_btn = gtk4::Button::with_label(&tr("Експортувати ZIP"));
        let refresh_shots_btn = gtk4::Button::from_icon_name("view-refresh-symbolic");
        refresh_shots_btn.set_tooltip_text(Some(&tr("Оновити список")));
        shots_toolbar.append(&export_shots_btn);
        shots_toolbar.append(&refresh_shots_btn);
        shots_tab.append(&shots_toolbar);

        let screenshots_flow = gtk4::FlowBox::new();
        screenshots_flow.set_selection_mode(gtk4::SelectionMode::None);
        screenshots_flow.set_max_children_per_line(4);
        screenshots_flow.set_min_children_per_line(1);
        screenshots_flow.set_column_spacing(12);
        screenshots_flow.set_row_spacing(12);
        let shots_scroll = gtk4::ScrolledWindow::new();
        shots_scroll.set_vexpand(true);
        shots_scroll.set_child(Some(&screenshots_flow));
        shots_tab.append(&shots_scroll);
        let shots_page = stack.add_titled_with_icon(&shots_tab, Some("screenshots"), &tr("Скриншоти"), "camera-photo-symbolic");

        // 5. Files Tab
        let files_tab = gtk4::Box::new(Orientation::Vertical, 12);
        files_tab.set_margin_top(14);
        files_tab.set_margin_bottom(16);
        files_tab.set_margin_start(20);
        files_tab.set_margin_end(20);
        let files_toolbar = gtk4::Box::new(Orientation::Horizontal, 8);
        let files_up_btn = gtk4::Button::from_icon_name("go-up-symbolic");
        files_up_btn.set_tooltip_text(Some(&tr("На рівень вище")));
        let files_breadcrumbs = gtk4::Box::new(Orientation::Horizontal, 2);
        files_breadcrumbs.set_valign(Align::Center);
        let files_bc_scroll = gtk4::ScrolledWindow::new();
        files_bc_scroll.set_hexpand(true);
        files_bc_scroll.set_policy(gtk4::PolicyType::Automatic, gtk4::PolicyType::Never);
        files_bc_scroll.set_child(Some(&files_breadcrumbs));
        let files_search_entry = gtk4::SearchEntry::new();
        files_search_entry.set_placeholder_text(Some(&tr("Пошук файлів")));
        files_search_entry.set_width_chars(22);
        let files_folder_btn = gtk4::Button::from_icon_name("folder-open-symbolic");
        files_folder_btn.set_tooltip_text(Some(&tr("Відкрити папку профілю")));
        let refresh_files_btn = gtk4::Button::from_icon_name("view-refresh-symbolic");
        refresh_files_btn.set_tooltip_text(Some(&tr("Оновити список")));
        files_toolbar.append(&files_up_btn);
        files_toolbar.append(&files_bc_scroll);
        files_toolbar.append(&files_search_entry);
        files_toolbar.append(&files_folder_btn);
        files_toolbar.append(&refresh_files_btn);
        files_tab.append(&files_toolbar);

        let files_list = gtk4::ListBox::new();
        files_list.add_css_class("boxed-list");
        files_list.set_selection_mode(gtk4::SelectionMode::None);
        let files_scroll = gtk4::ScrolledWindow::new();
        files_scroll.set_vexpand(true);
        files_scroll.set_child(Some(&files_list));
        files_tab.append(&files_scroll);
        let files_page = stack.add_titled_with_icon(&files_tab, Some("files"), &tr("Файли"), "folder-symbolic");

        // 6. Logs Tab
        let logs_tab = gtk4::Box::new(Orientation::Vertical, 12);
        logs_tab.set_margin_top(14);
        logs_tab.set_margin_bottom(16);
        logs_tab.set_margin_start(20);
        logs_tab.set_margin_end(20);

        let logs_toolbar = gtk4::Box::new(Orientation::Vertical, 8);
        let logs_row_top = gtk4::Box::new(Orientation::Horizontal, 8);
        let log_history_drop = gtk4::DropDown::from_strings(&[&tr("Поточний лог (Live)")]);
        let log_search_entry = gtk4::SearchEntry::builder()
            .placeholder_text(&tr("Пошук у логах..."))
            .hexpand(true)
            .build();
        let log_level_drop = gtk4::DropDown::from_strings(&[&tr("Усі рівні"), "INFO", "WARN", "ERROR"]);
        logs_row_top.append(&log_history_drop);
        logs_row_top.append(&log_search_entry);
        logs_row_top.append(&log_level_drop);

        let logs_row_actions = gtk4::Box::new(Orientation::Horizontal, 8);
        let log_autoscroll = gtk4::CheckButton::with_label(&tr("Автопрокрутка"));
        log_autoscroll.set_active(true);
        log_autoscroll.set_hexpand(true);
        let analyze_btn = gtk4::Button::with_label(&tr("Аналіз збою"));
        let upload_log_btn = gtk4::Button::with_label(&tr("Завантажити на mclo.gs"));
        let clear_logs_btn = gtk4::Button::with_label(&tr("Очистити логи"));
        let refresh_log_btn = gtk4::Button::from_icon_name("view-refresh-symbolic");
        refresh_log_btn.set_tooltip_text(Some(&tr("Оновити лог")));
        logs_row_actions.append(&log_autoscroll);
        logs_row_actions.append(&analyze_btn);
        logs_row_actions.append(&upload_log_btn);
        logs_row_actions.append(&clear_logs_btn);
        logs_row_actions.append(&refresh_log_btn);

        logs_toolbar.append(&logs_row_top);
        logs_toolbar.append(&logs_row_actions);
        logs_tab.append(&logs_toolbar);

        let log_buffer = gtk4::TextBuffer::new(None);
        let log_text_view = gtk4::TextView::with_buffer(&log_buffer);
        log_text_view.set_editable(false);
        log_text_view.set_cursor_visible(false);
        log_text_view.set_wrap_mode(gtk4::WrapMode::WordChar);
        log_text_view.add_css_class("log-view");
        let log_scroll = gtk4::ScrolledWindow::new();
        log_scroll.set_vexpand(true);
        log_scroll.set_child(Some(&log_text_view));
        logs_tab.append(&log_scroll);
        stack.add_titled_with_icon(&logs_tab, Some("logs"), &tr("Логи"), "utilities-terminal-symbolic");

        // 7. Profile Settings Tab
        let cfg_tab = gtk4::Box::new(Orientation::Vertical, 14);
        cfg_tab.set_margin_top(14);
        cfg_tab.set_margin_bottom(16);
        cfg_tab.set_margin_start(20);
        cfg_tab.set_margin_end(20);

        let cfg_group = adw::PreferencesGroup::builder()
            .title(tr("Перевизначення запуску профілю"))
            .description(tr("Порожні поля використовують глобальні налаштування."))
            .build();
        let cfg_memory = adw::EntryRow::builder()
            .title(&tr("Пам’ять (МіБ)"))
            .show_apply_button(true)
            .build();
        let cfg_java = adw::EntryRow::builder()
            .title(&tr("Шлях до Java"))
            .show_apply_button(true)
            .build();
        let cfg_java_pick_btn = gtk4::Button::from_icon_name("folder-open-symbolic");
        cfg_java_pick_btn.add_css_class("flat");
        cfg_java_pick_btn.set_valign(Align::Center);
        cfg_java_pick_btn.set_tooltip_text(Some(&tr("Вибрати файл Java")));
        cfg_java.add_suffix(&cfg_java_pick_btn);
        let cfg_args = adw::EntryRow::builder()
            .title(&tr("Аргументи JVM"))
            .show_apply_button(true)
            .build();
        let cfg_width = adw::EntryRow::builder()
            .title(&tr("Ширина вікна"))
            .show_apply_button(true)
            .build();
        let cfg_height = adw::EntryRow::builder()
            .title(&tr("Висота вікна"))
            .show_apply_button(true)
            .build();
        let fs_model = gtk4::StringList::new(&[&tr("За замовчуванням"), &tr("Увімкнено"), &tr("Вимкнено")]);
        let cfg_fullscreen = adw::ComboRow::builder()
            .title(&tr("Повноекранний режим"))
            .model(&fs_model)
            .build();
        let cfg_game_ver_model = gtk4::StringList::new(&[""]);
        let cfg_game_ver = adw::ComboRow::builder()
            .title(&tr("Версія Minecraft"))
            .model(&cfg_game_ver_model)
            .build();
        let ldr_model = gtk4::StringList::new(&["Vanilla", "Fabric", "Forge", "NeoForge", "Quilt", "Horizon (Rust)"]);
        let cfg_loader = adw::ComboRow::builder()
            .title(&tr("Завантажувач"))
            .model(&ldr_model)
            .build();
        let cfg_loader_ver_model = gtk4::StringList::new(&[&tr("Автоматично")]);
        let cfg_loader_ver = adw::ComboRow::builder()
            .title(&tr("Версія завантажувача"))
            .model(&cfg_loader_ver_model)
            .sensitive(false)
            .build();
        let cfg_show_pack_content = adw::SwitchRow::builder()
            .title(tr("Показати вбудований контент"))
            .visible(false)
            .build();
        let cfg_allow_pack_edit = adw::SwitchRow::builder()
            .title(tr("Дозволити зміну стандартного контенту"))
            .visible(false)
            .build();

        for w in [
            cfg_memory.upcast_ref::<gtk4::Widget>(),
            cfg_java.upcast_ref(),
            cfg_args.upcast_ref(),
            cfg_width.upcast_ref(),
            cfg_height.upcast_ref(),
            cfg_fullscreen.upcast_ref(),
            cfg_game_ver.upcast_ref(),
            cfg_loader.upcast_ref(),
            cfg_loader_ver.upcast_ref(),
            cfg_show_pack_content.upcast_ref(),
            cfg_allow_pack_edit.upcast_ref(),
        ] {
            cfg_group.add(w);
        }
        cfg_tab.append(&cfg_group);

        let auto_lbl = gtk4::Label::new(Some(&tr("Зміни зберігаються автоматично.")));
        auto_lbl.set_halign(Align::Start);
        auto_lbl.add_css_class("caption");
        auto_lbl.add_css_class("muted-label");
        cfg_tab.append(&auto_lbl);

        let cfg_scroll = gtk4::ScrolledWindow::new();
        cfg_scroll.set_vexpand(true);
        cfg_scroll.set_child(Some(&cfg_tab));
        stack.add_titled_with_icon(&cfg_scroll, Some("settings"), &tr("Параметри"), "emblem-system-symbolic");

        let view = Self {
            root,
            switcher,
            switcher_bar,
            ctx,
            current_profile: Rc::new(RefCell::new(None)),
            preparing_profile_id: Rc::new(RefCell::new(None)),
            stopping_profile_id: Rc::new(RefCell::new(None)),
            title_label,
            subtitle_label,
            ram_badge,
            play_btn,
            tab_stack: stack,
            worlds_page,
            shots_page,
            files_page,
            loaded_tabs: Rc::new(RefCell::new(std::collections::HashSet::new())),
            content_list,
            content_items: Rc::new(RefCell::new(Vec::new())),
            content_search: content_search.clone(),
            content_kind_drop: content_kind_drop.clone(),
            worlds_list,
            servers_list,
            screenshots_flow,
            screenshot_cache: Rc::new(RefCell::new(HashMap::new())),
            files_list,
            files_breadcrumbs,
            files_search_entry,
            files_up_btn,
            current_files_dir: Rc::new(RefCell::new(String::new())),
            loaded_files: Rc::new(RefCell::new(Vec::new())),
            log_buffer,
            log_text_view,
            raw_log_text: Rc::new(RefCell::new(String::new())),
            log_search_entry,
            log_level_drop,
            log_autoscroll,
            log_history_drop,
            log_history_items: Rc::new(RefCell::new(Vec::new())),
            cfg_memory,
            cfg_java,
            cfg_args,
            cfg_width,
            cfg_height,
            cfg_fullscreen,
            cfg_game_ver,
            cfg_game_ver_model,
            cfg_loader,
            cfg_loader_ver,
            cfg_loader_ver_model,
            cfg_show_pack_content,
            cfg_allow_pack_edit,
            show_pack_content: std::rc::Rc::new(std::cell::Cell::new(false)),
            allow_pack_edit: std::rc::Rc::new(std::cell::Cell::new(false)),
            loading_cfg: std::rc::Rc::new(std::cell::Cell::new(false)),
            cfg_profile: Rc::new(RefCell::new(None)),
            cfg_generation: Rc::new(std::cell::Cell::new(0)),
            cfg_pending: Rc::new(RefCell::new(None)),
            log_debounce_pending: std::rc::Rc::new(std::cell::Cell::new(false)),
        };

        // Wire buttons
        {
            let v = view.clone();
            folder_btn.connect_clicked(move |_| v.open_folder());
        }
        {
            let v = view.clone();
            view.play_btn.connect_clicked(move |_| v.toggle_play());
        }
        {
            let v = view.clone();
            view.tab_stack.connect_visible_child_name_notify(move |stack| {
                if let Some(name) = stack.visible_child_name() {
                    v.ensure_tab_loaded(name.as_str());
                }
            });
        }
        {
            let v = view.clone();
            let add = gio::SimpleAction::new("add", Some(glib::VariantTy::STRING));
            add.connect_activate(move |_, kind| {
                if let Some(kind) = kind.and_then(|kind| kind.str()) {
                    v.add_local_content(kind);
                }
            });
            let actions = gio::SimpleActionGroup::new();
            actions.add_action(&add);
            add_mod_btn.insert_action_group("content", Some(&actions));
        }
        {
            let v = view.clone();
            content_search.connect_search_changed(move |_| v.show_content());
        }
        {
            let v = view.clone();
            content_kind_drop.connect_selected_notify(move |_| v.show_content());
        }
        {
            let v = view.clone();
            update_all_btn.connect_clicked(move |_| v.update_all_content());
        }
        {
            let v = view.clone();
            refresh_content_btn.connect_clicked(move |_| v.refresh_content());
        }
        {
            let v = view.clone();
            add_server_btn.connect_clicked(move |_| v.open_server_dialog(None));
        }
        {
            let v = view.clone();
            refresh_shots_btn.connect_clicked(move |_| v.refresh_screenshots());
        }
        {
            let v = view.clone();
            export_shots_btn.connect_clicked(move |_| v.export_screenshots());
        }
        {
            let v = view.clone();
            files_folder_btn.connect_clicked(move |_| v.open_folder());
        }
        {
            let v = view.clone();
            view.files_search_entry.connect_search_changed(move |_| v.render_files());
        }
        {
            let v = view.clone();
            refresh_files_btn.connect_clicked(move |_| {
                let dir = v.current_files_dir.borrow().clone();
                v.load_files(&dir);
            });
        }
        {
            let v = view.clone();
            view.files_up_btn.connect_clicked(move |_| {
                let current = v.current_files_dir.borrow().clone();
                let parent = current
                    .rsplit_once('/')
                    .map(|(p, _)| p.to_owned())
                    .unwrap_or_default();
                v.load_files(&parent);
            });
        }
        {
            let v = view.clone();
            refresh_log_btn.connect_clicked(move |_| v.refresh_logs());
        }
        {
            let v = view.clone();
            view.log_history_drop.connect_selected_notify(move |_| v.load_selected_log());
        }
        {
            let v = view.clone();
            view.log_search_entry.connect_search_changed(move |_| v.apply_log_filter());
        }
        {
            let v = view.clone();
            view.log_level_drop.connect_selected_notify(move |_| v.apply_log_filter());
        }
        {
            let v = view.clone();
            analyze_btn.connect_clicked(move |_| v.analyze_crash());
        }
        {
            let v = view.clone();
            upload_log_btn.connect_clicked(move |_| v.upload_log());
        }
        {
            let v = view.clone();
            clear_logs_btn.connect_clicked(move |_| v.clear_logs());
        }
        {
            let v = view.clone();
            view.cfg_show_pack_content.connect_active_notify(move |row| {
                v.show_pack_content.set(row.is_active());
                v.refresh_content();
            });
        }
        {
            let v = view.clone();
            view.cfg_allow_pack_edit.connect_active_notify(move |row| {
                v.allow_pack_edit.set(row.is_active());
                v.refresh_content();
            });
        }
        {
            let v = view.clone();
            view.cfg_fullscreen.connect_selected_notify(move |_| {
                if !v.loading_cfg.get() {
                    v.save_profile_settings();
                }
            });
        }
        {
            let v = view.clone();
            view.cfg_game_ver.connect_selected_notify(move |_| {
                if !v.loading_cfg.get() {
                    v.refresh_loader_versions(None, true);
                }
            });
        }
        {
            let v = view.clone();
            view.cfg_loader.connect_selected_notify(move |_| {
                if !v.loading_cfg.get() {
                    v.refresh_loader_versions(None, true);
                }
            });
        }
        {
            let v = view.clone();
            view.cfg_loader_ver.connect_selected_notify(move |_| {
                if !v.loading_cfg.get() {
                    v.save_profile_settings();
                }
            });
        }
        {
            let v = view.clone();
            cfg_java_pick_btn.connect_clicked(move |_| {
                let dlg = gtk4::FileDialog::builder()
                    .title(&tr("Виберіть виконуваний файл Java"))
                    .build();
                let v = v.clone();
                let parent_win = v.ctx.window.clone();
                let target = v.cfg_profile.borrow().clone();
                dlg.open(Some(&parent_win), gio::Cancellable::NONE, move |res| {
                    if target.is_none() || *v.cfg_profile.borrow() != target {
                        return;
                    }
                    if let Ok(file) = res {
                        if let Some(path) = file.path() {
                            v.cfg_java.set_text(&path.display().to_string());
                            if !v.loading_cfg.get() {
                                v.save_profile_settings();
                            }
                        }
                    }
                });
            });
        }
        for entry_row in [
            &view.cfg_memory,
            &view.cfg_java,
            &view.cfg_args,
            &view.cfg_width,
            &view.cfg_height,
        ] {
            let v = view.clone();
            entry_row.connect_apply(move |_| {
                if !v.loading_cfg.get() {
                    v.save_profile_settings();
                }
            });
        }

        // Poll live RAM usage while current profile is running
        {
            let v = view.clone();
            glib::timeout_add_local(std::time::Duration::from_secs(3), move || {
                v.poll_process_memory();
                glib::ControlFlow::Continue
            });
        }

        // Profile action group
        let group = gio::SimpleActionGroup::new();
        {
            let v = view.clone();
            let act = gio::SimpleAction::new("icon", None);
            act.connect_activate(move |_, _| v.change_icon());
            group.add_action(&act);
        }
        {
            let v = view.clone();
            let act = gio::SimpleAction::new("groups", None);
            act.connect_activate(move |_, _| {
                if let Some(id) = v.profile_id() {
                    open_groups_dialog(&v.ctx, &id);
                }
            });
            group.add_action(&act);
        }
        {
            let v = view.clone();
            let act = gio::SimpleAction::new("update-modpack", None);
            act.connect_activate(move |_, _| v.open_modpack_versions_dialog());
            group.add_action(&act);
        }
        {
            let v = view.clone();
            let act = gio::SimpleAction::new("export", None);
            act.connect_activate(move |_, _| {
                if let Some(id) = v.profile_id() {
                    open_export_profile_dialog(&v.ctx, &id);
                }
            });
            group.add_action(&act);
        }
        {
            let v = view.clone();
            let act = gio::SimpleAction::new("shortcut", None);
            act.connect_activate(move |_, _| v.create_shortcut());
            group.add_action(&act);
        }
        {
            let v = view.clone();
            let act = gio::SimpleAction::new("rename", None);
            act.connect_activate(move |_, _| v.rename_profile());
            group.add_action(&act);
        }
        {
            let v = view.clone();
            let act = gio::SimpleAction::new("duplicate", None);
            act.connect_activate(move |_, _| v.duplicate_profile());
            group.add_action(&act);
        }
        {
            let v = view.clone();
            let act = gio::SimpleAction::new("remove", None);
            act.connect_activate(move |_, _| v.remove_profile());
            group.add_action(&act);
        }
        view.root.insert_action_group("profile", Some(&group));

        view
    }

    pub fn apply_preferences(&self, prefs: &PreferencesValues) {
        self.worlds_page
            .set_visible(prefs.show_worlds_tab_in_instances);
        self.files_page
            .set_visible(prefs.show_files_tab_in_instances);
        self.shots_page
            .set_visible(prefs.show_screenshots_tab_in_instances);
        if let Some(active) = self.tab_stack.visible_child_name() {
            let hidden = (active == "worlds" && !prefs.show_worlds_tab_in_instances)
                || (active == "files" && !prefs.show_files_tab_in_instances)
                || (active == "screenshots" && !prefs.show_screenshots_tab_in_instances);
            if hidden {
                self.tab_stack.set_visible_child_name("content");
            }
        }
    }

    pub fn load_profile(&self, profile: Profile) {
        self.title_label.set_text(&profile.name);
        self.subtitle_label.set_text(&format!(
            "Minecraft {} · {}",
            profile.version,
            loader_display_name(&profile.loader)
        ));
        self.update_play_button(&profile.id, profile.running, profile.quarantined);
        self.show_pack_content.set(false);
        self.cfg_show_pack_content.set_active(false);
        self.cfg_show_pack_content
            .set_visible(profile.is_modpack == Some(true));
        self.allow_pack_edit.set(false);
        self.cfg_allow_pack_edit.set_active(false);
        self.cfg_allow_pack_edit
            .set_visible(profile.is_modpack == Some(true));
        self.release_profile_settings();
        *self.current_profile.borrow_mut() = Some(profile.clone());
        self.content_items.borrow_mut().clear();
        self.content_search.set_text("");
        self.content_kind_drop.set_selected(0);
        if !profile.running {
            self.ram_badge.set_visible(false);
        } else {
            self.poll_process_memory();
        }

        self.loaded_tabs.borrow_mut().clear();
        self.refresh_profile_size(&profile);
        let active_tab = self
            .tab_stack
            .visible_child_name()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "content".to_owned());
        self.ensure_tab_loaded(&active_tab);
    }

    fn ensure_tab_loaded(&self, tab: &str) {
        if self.current_profile.borrow().is_none() {
            return;
        }
        if !self.loaded_tabs.borrow_mut().insert(tab.to_owned()) {
            return;
        }
        match tab {
            "content" => self.refresh_content(),
            "worlds" => self.refresh_worlds(),
            "servers" => self.refresh_servers(),
            "screenshots" => self.refresh_screenshots(),
            "files" => self.load_files(""),
            "logs" => {
                self.refresh_logs();
                self.refresh_log_history();
            }
            "settings" => self.load_profile_settings(),
            _ => {}
        }
    }

    pub fn sync_profile_state(&self, profiles: &[Profile]) {
        let Some(current_id) = self.current_profile.borrow().as_ref().map(|p| p.id.clone()) else {
            return;
        };
        if let Some(updated) = profiles.iter().find(|p| p.id == current_id) {
            self.title_label.set_text(&updated.name);
            self.update_play_button(&updated.id, updated.running, updated.quarantined);
            if !updated.running {
                self.ram_badge.set_visible(false);
            }
            *self.current_profile.borrow_mut() = Some(updated.clone());
        }
    }

    fn poll_process_memory(&self) {
        let Some((id, running)) = self
            .current_profile
            .borrow()
            .as_ref()
            .map(|p| (p.id.clone(), p.running))
        else {
            self.ram_badge.set_visible(false);
            return;
        };
        if !running {
            self.ram_badge.set_visible(false);
            return;
        }
        let this = self.clone();
        glib::spawn_future_local(async move {
            match this
                .ctx
                .core
                .call::<ProcessMemoryInfo>(json!({ "method": "process_memory", "id": id }))
                .await
            {
                Ok(mem) => {
                    if this.profile_id().as_deref() != Some(id.as_str()) {
                        return;
                    }
                    if let Some(used) = mem.used_mib {
                        this.ram_badge.set_text(&format!(
                            "RAM {used} / {} {}",
                            mem.max_mib,
                            tr("МіБ")
                        ));
                        this.ram_badge.set_visible(true);
                    } else {
                        this.ram_badge.set_visible(false);
                    }
                }
                Err(_) => {
                    if this.profile_id().as_deref() == Some(id.as_str()) {
                        this.ram_badge.set_visible(false);
                    }
                }
            }
        });
    }

    pub fn on_log_event(&self, instance_id: &str) {
        if self.profile_id().as_deref() == Some(instance_id)
            && self.log_history_drop.selected() == 0
        {
            if self.log_debounce_pending.get() {
                return;
            }
            self.log_debounce_pending.set(true);
            let this = self.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || {
                this.log_debounce_pending.set(false);
                if this.log_history_drop.selected() == 0 {
                    this.refresh_logs();
                }
            });
        }
    }

    pub fn handle_dropped_file(&self, path: PathBuf) {
        let Some(id) = self.profile_id() else {
            return;
        };
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_lowercase)
            .unwrap_or_default();
        if ext != "jar" && ext != "zip" {
            return;
        }
        if ext == "jar" {
            self.add_content_file(id, path, "mod");
            return;
        }
        // За самим ZIP тип не видно, тож питаємо.
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dialog = adw::MessageDialog::new(Some(&self.ctx.window), Some(&tr("Що додати в профіль?")), Some(&name));
        dialog.add_response("cancel", &tr("Скасувати"));
        dialog.add_response("resourcepack", &tr("Пакет ресурсів"));
        dialog.add_response("shader", &tr("Шейдер"));
        dialog.add_response("datapack", &tr("Пакет даних"));
        dialog.set_close_response("cancel");
        let this = self.clone();
        dialog.connect_response(None, move |_, kind| {
            if kind != "cancel" {
                this.add_content_file(id.clone(), path.clone(), kind);
            }
        });
        dialog.present();
    }

    /// Файл змінився на диску: оновлюємо і збережений список, з якого малює фільтр.
    fn patch_content(&self, path: &str, change: impl FnOnce(&mut ContentItem)) {
        if let Some(item) = self.content_items.borrow_mut().iter_mut().find(|item| item.path == path) {
            change(item);
        }
    }

    fn refresh_profile_size(&self, profile: &Profile) {
        let this = self.clone();
        let pid = profile.id.clone();
        let base_sub = format!(
            "Minecraft {} · {}",
            profile.version,
            loader_display_name(&profile.loader)
        );
        glib::spawn_future_local(async move {
            if let Ok(info) = this
                .ctx
                .core
                .call::<ProfileSizeInfo>(json!({ "method": "profile_size", "id": pid }))
                .await
            {
                if this
                    .current_profile
                    .borrow()
                    .as_ref()
                    .is_some_and(|p| p.id == pid)
                {
                    let size_str = format_file_bytes(info.bytes);
                    this.subtitle_label
                        .set_text(&format!("{base_sub} · {size_str}"));
                }
            }
        });
    }

    fn update_play_button(&self, profile_id: &str, running: bool, quarantined: bool) {
        let is_preparing = self
            .preparing_profile_id
            .borrow()
            .as_deref()
            == Some(profile_id);
        let is_stopping = self
            .stopping_profile_id
            .borrow()
            .as_deref()
            == Some(profile_id);

        if is_stopping {
            self.play_btn.set_label(&tr("Зупиняємо…"));
            self.play_btn.remove_css_class("suggested-action");
            self.play_btn.add_css_class("destructive-action");
            self.play_btn.set_sensitive(false);
        } else if is_preparing {
            self.play_btn.set_label(&tr("Підготовка…"));
            self.play_btn.remove_css_class("destructive-action");
            self.play_btn.add_css_class("suggested-action");
            self.play_btn.set_sensitive(false);
        } else if running {
            self.play_btn.set_label(&tr("Зупинити"));
            self.play_btn.remove_css_class("suggested-action");
            self.play_btn.add_css_class("destructive-action");
            self.play_btn.set_sensitive(!quarantined);
        } else {
            self.play_btn.set_label(&tr("Грати"));
            self.play_btn.remove_css_class("destructive-action");
            self.play_btn.add_css_class("suggested-action");
            self.play_btn.set_sensitive(!quarantined);
        }
    }

    fn profile_id(&self) -> Option<String> {
        self.current_profile.borrow().as_ref().map(|p| p.id.clone())
    }

    fn toggle_play(&self) {
        let Some(profile) = self.current_profile.borrow().clone() else {
            return;
        };
        let this = self.clone();
        if profile.running {
            *this.stopping_profile_id.borrow_mut() = Some(profile.id.clone());
        } else {
            *this.preparing_profile_id.borrow_mut() = Some(profile.id.clone());
        }
        this.update_play_button(&profile.id, profile.running, profile.quarantined);
        glib::spawn_future_local(async move {
            let method = if profile.running { "stop" } else { "play" };
            let result = this
                .ctx
                .core
                .call::<serde_json::Value>(json!({ "method": method, "id": profile.id }))
                .await;
            if this.preparing_profile_id.borrow().as_deref() == Some(profile.id.as_str()) {
                *this.preparing_profile_id.borrow_mut() = None;
            }
            if this.stopping_profile_id.borrow().as_deref() == Some(profile.id.as_str()) {
                *this.stopping_profile_id.borrow_mut() = None;
            }
            if let Err(err) = result {
                this.ctx.show_error(&err);
                this.update_play_button(&profile.id, profile.running, profile.quarantined);
            }
            this.ctx.refresh_library();
        });
    }

    fn open_folder(&self) {
        if let Some(id) = self.profile_id() {
            self.ctx.open_folder(&id);
        }
    }

    fn refresh_content(&self) {
        let Some(id) = self.profile_id() else {
            return;
        };
        let include_pack = self
            .current_profile
            .borrow()
            .as_ref()
            .is_some_and(|p| p.is_modpack == Some(true))
            && self.show_pack_content.get();
        let this = self.clone();
        glib::spawn_future_local(async move {
            match this
                .ctx
                .core
                .call::<Vec<ContentItem>>(json!({ "method": "content", "id": id, "include_pack": include_pack }))
                .await
            {
                Ok(items) => {
                    if this.profile_id().as_deref() != Some(id.as_str()) {
                        return;
                    }
                    *this.content_items.borrow_mut() = items;
                    this.show_content();
                }
                Err(err) => this.ctx.show_error(&err),
            }
        });
    }

    fn show_content(&self) {
        let query = self.content_search.text().trim().to_lowercase();
        let kind = self.content_kind_drop.selected();
        let all = self.content_items.borrow().clone();
        let shown: Vec<_> = all
            .iter()
            .filter(|item| match kind {
                1 => item.kind == "mod",
                2 => item.kind == "resourcepack",
                3 => item.kind == "shaderpack",
                4 => item.kind == "datapack",
                5 => item.has_update,
                _ => true,
            })
            .filter(|item| {
                query.is_empty()
                    || item.name.to_lowercase().contains(&query)
                    || item.file.to_lowercase().contains(&query)
            })
            .cloned()
            .collect();
        self.render_content(&shown, !all.is_empty());
    }

    fn render_content(&self, items: &[ContentItem], filtered: bool) {
        while let Some(child) = self.content_list.first_child() {
            self.content_list.remove(&child);
        }
        if items.is_empty() {
            let empty = adw::ActionRow::builder()
                .use_markup(false)
                .title(tr(if filtered { "Нічого не знайдено" } else { "Контент відсутній" }))
                .subtitle(tr(if filtered {
                    "Спробуйте змінити пошуковий запит або фільтри."
                } else {
                    "Додайте моди .jar або пакети ресурсів .zip"
                }))
                .build();
            self.content_list.append(&empty);
            return;
        }
        let Some(profile) = self.current_profile.borrow().clone() else {
            return;
        };
        let id = profile.id;
        let unlocked = self.allow_pack_edit.get();

        for item in items {
            let subtitle = item
                .version
                .as_deref()
                .map(|v| format!("{} · {}", item.file, v))
                .unwrap_or_else(|| item.file.clone());
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(&item.name)
                .subtitle(&subtitle)
                .build();

            let icon_name = match item.kind.as_str() {
                "resourcepack" => "image-x-generic-symbolic",
                "shaderpack" => "weather-clear-symbolic",
                "datapack" => "application-x-addon-symbolic",
                _ => "application-x-executable-symbolic",
            };
            row.add_prefix(&gtk4::Image::from_icon_name(icon_name));

            let is_managed = item.locked || item.pack_default;
            let has_path = !item.path.is_empty();
            let can_edit = !profile.running && !profile.quarantined && has_path && (!is_managed || unlocked);
            let can_update = can_edit && item.has_update;

            if is_managed {
                let managed = gtk4::Label::new(Some(&tr("Керований")));
                managed.add_css_class("pill-badge");
                managed.add_css_class("badge-loader");
                managed.set_valign(Align::Center);
                row.add_suffix(&managed);
            }

            let current_path = Rc::new(RefCell::new(item.path.clone()));

            let upd_btn = gtk4::Button::from_icon_name("software-update-available-symbolic");
            upd_btn.add_css_class("flat");
            upd_btn.set_valign(Align::Center);
            upd_btn.set_visible(item.has_update);
            upd_btn.set_sensitive(can_update);
            upd_btn.set_tooltip_text(Some(&tr("Оновити до сумісної версії")));
            if can_update {
                upd_btn.add_css_class("suggested-action");
                let this = self.clone();
                let pid = id.clone();
                let path_ref = current_path.clone();
                upd_btn.connect_clicked(move |btn| {
                    btn.set_sensitive(false);
                    let this = this.clone();
                    let ctx = this.ctx.clone();
                    let pid = pid.clone();
                    let path_ref = path_ref.clone();
                    let path = path_ref.borrow().clone();
                    let btn_c = btn.clone();
                    glib::spawn_future_local(async move {
                        match ctx
                            .core
                            .call::<String>(json!({
                                "method": "update_content",
                                "id": pid,
                                "path": path
                            }))
                            .await
                        {
                            Ok(new_path) => {
                                // Оновлений файл зазвичай має іншу назву: старий шлях більше не існує.
                                let old_path = path_ref.replace(new_path.clone());
                                this.patch_content(&old_path, |item| {
                                    item.file = new_path.rsplit('/').next().unwrap_or(&new_path).to_owned();
                                    item.path = new_path;
                                    item.has_update = false;
                                });
                                btn_c.set_visible(false);
                                ctx.show_toast(&tr("Контент оновлено."));
                            }
                            Err(err) => {
                                btn_c.set_sensitive(true);
                                ctx.show_error(&err);
                            }
                        }
                    });
                });
            }
            row.add_suffix(&upd_btn);

            if item.can_choose_version && has_path {
                let ver_btn = gtk4::Button::with_label(&tr("Версія"));
                ver_btn.set_valign(Align::Center);
                ver_btn.set_sensitive(can_edit);
                let this = self.clone();
                let pid = id.clone();
                let path_ref = current_path.clone();
                let name = item.name.clone();
                ver_btn.connect_clicked(move |_| {
                    let path = path_ref.borrow().clone();
                    this.open_mod_version_dialog(&pid, &path, &name);
                });
                row.add_suffix(&ver_btn);
            }

            let toggle = gtk4::Switch::new();
            toggle.set_active(item.enabled);
            toggle.set_valign(Align::Center);
            toggle.set_sensitive(can_edit);
            if can_edit {
                let this = self.clone();
                let pid = id.clone();
                let path_ref = current_path.clone();
                let reverting = std::rc::Rc::new(std::cell::Cell::new(false));
                toggle.connect_state_set(move |sw, active| {
                    if reverting.get() {
                        return glib::Propagation::Proceed;
                    }
                    let this = this.clone();
                    let ctx = this.ctx.clone();
                    let pid = pid.clone();
                    let path_ref = path_ref.clone();
                    let path = path_ref.borrow().clone();
                    let sw_c = sw.clone();
                    let rev_c = reverting.clone();
                    glib::spawn_future_local(async move {
                        let action = if active { "enable" } else { "disable" };
                        if let Err(err) = ctx
                            .core
                            .call::<serde_json::Value>(json!({
                                "method": "set_content_enabled",
                                "id": pid,
                                "path": path,
                                "action": action
                            }))
                            .await
                        {
                            rev_c.set(true);
                            sw_c.set_active(!active);
                            rev_c.set(false);
                            ctx.show_error(&err);
                        } else {
                            let mut p = path_ref.borrow_mut();
                            if !active {
                                if !p.to_ascii_lowercase().ends_with(".disabled") {
                                    p.push_str(".disabled");
                                }
                            } else if p.to_ascii_lowercase().ends_with(".disabled") {
                                let new_len = p.len() - ".disabled".len();
                                p.truncate(new_len);
                            }
                            this.patch_content(&path, |item| {
                                item.enabled = active;
                                item.path = p.clone();
                            });
                        }
                    });
                    glib::Propagation::Proceed
                });
            }
            row.add_suffix(&toggle);

            let del_btn = gtk4::Button::from_icon_name("user-trash-symbolic");
            del_btn.add_css_class("flat");
            del_btn.set_tooltip_text(Some(&tr("Видалити")));
            del_btn.set_valign(Align::Center);
            del_btn.set_sensitive(can_edit);
            if can_edit {
                let this = self.clone();
                let pid = id.clone();
                let path_ref = current_path.clone();
                let row_ref = row.clone();
                let item_name = item.name.clone();
                del_btn.connect_clicked(move |btn| {
                    let this_c = this.clone();
                    let pid_c = pid.clone();
                    let path = path_ref.borrow().clone();
                    let row_c = row_ref.clone();
                    let btn_c = btn.clone();
                    confirm_dialog(
                        &this.ctx.window,
                        &tr("Видалити файл?"),
                        &format!("{} «{}»?", tr("Видалити"), item_name),
                        &tr("Видалити"),
                        true,
                        move || {
                            btn_c.set_sensitive(false);
                            let this = this_c.clone();
                            let pid = pid_c.clone();
                            let path = path.clone();
                            let row_c = row_c.clone();
                            let btn_c = btn_c.clone();
                            glib::spawn_future_local(async move {
                                if let Err(err) = this
                                    .ctx
                                    .core
                                    .call::<serde_json::Value>(json!({
                                        "method": "remove_content",
                                        "id": pid,
                                        "path": path
                                    }))
                                    .await
                                {
                                    btn_c.set_sensitive(true);
                                    this.ctx.show_error(&err);
                                } else {
                                    this.content_items.borrow_mut().retain(|item| item.path != path);
                                    this.content_list.remove(&row_c);
                                }
                            });
                        },
                    );
                });
            }
            row.add_suffix(&del_btn);
            self.content_list.append(&row);
        }
    }

    fn open_mod_version_dialog(&self, profile_id: &str, path: &str, mod_name: &str) {
        let this = self.clone();
        let pid = profile_id.to_owned();
        let path = path.to_owned();
        let mod_name = mod_name.to_owned();
        glib::spawn_future_local(async move {
            match this
                .ctx
                .core
                .call::<InstalledModVersionsResponse>(json!({
                    "method": "installed_mod_versions",
                    "id": pid,
                    "path": path
                }))
                .await
            {
                Ok(resp) if !resp.options.is_empty() => {
                    let dlg = adw::Window::builder()
                        .title(&format!("{}: {mod_name}", tr("Версія")))
                        .modal(true)
                        .transient_for(&this.ctx.window)
                        .default_width(400)
                        .default_height(380)
                        .build();
                    attach_escape_close(&dlg);
                    let toolbar = adw::ToolbarView::new();
                    toolbar.add_top_bar(&adw::HeaderBar::new());
                    let list = gtk4::ListBox::new();
                    list.add_css_class("boxed-list");
                    list.set_margin_top(12);
                    list.set_margin_bottom(12);
                    list.set_margin_start(12);
                    list.set_margin_end(12);
                    for opt in resp.options {
                        let is_curr = resp.current_id.as_deref() == Some(opt.id.as_str());
                        let row = adw::ActionRow::builder()
                            .use_markup(false)
                            .title(&opt.name)
                            .subtitle(&opt.channel)
                            .build();
                        let btn = gtk4::Button::with_label(&tr(if is_curr { "Поточна" } else { "Обрати" }));
                        btn.set_valign(Align::Center);
                        btn.set_sensitive(!is_curr);
                        let v_clone = this.clone();
                        let pid_c = pid.clone();
                        let path_c = path.clone();
                        let ver_id = opt.id.clone();
                        let dlg_weak = dlg.downgrade();
                        btn.connect_clicked(move |_| {
                            let v = v_clone.clone();
                            let pid = pid_c.clone();
                            let path = path_c.clone();
                            let ver_id = ver_id.clone();
                            let dlg_weak = dlg_weak.clone();
                            glib::spawn_future_local(async move {
                                match v
                                    .ctx
                                    .core
                                    .call::<serde_json::Value>(json!({
                                        "method": "switch_mod_version",
                                        "id": pid,
                                        "path": path,
                                        "version": ver_id
                                    }))
                                    .await
                                {
                                    Ok(_) => {
                                        v.ctx.show_toast(&tr("Версію мода змінено."));
                                        v.refresh_content();
                                        if let Some(d) = dlg_weak.upgrade() {
                                            d.close();
                                        }
                                    }
                                    Err(err) => v.ctx.show_error(&err),
                                }
                            });
                        });
                        row.add_suffix(&btn);
                        list.append(&row);
                    }
                    let scroll = gtk4::ScrolledWindow::new();
                    scroll.set_vexpand(true);
                    scroll.set_child(Some(&list));
                    toolbar.set_content(Some(&scroll));
                    dlg.set_content(Some(&toolbar));
                    dlg.present();
                }
                Ok(_) => this.ctx.show_toast(&tr("Інші сумісні версії не знайдено.")),
                Err(err) => this.ctx.show_error(&err),
            }
        });
    }

    fn add_local_content(&self, kind: &str) {
        let Some(id) = self.profile_id() else {
            return;
        };
        let filter = gtk4::FileFilter::new();
        let pattern = if kind == "mod" { "*.jar" } else { "*.zip" };
        filter.set_name(Some(pattern));
        filter.add_pattern(pattern);

        let filters = gio::ListStore::new::<gtk4::FileFilter>();
        filters.append(&filter);

        let dialog = gtk4::FileDialog::builder()
            .title(tr("Додати контент у профіль"))
            .filters(&filters)
            .build();

        let this = self.clone();
        let kind = kind.to_owned();
        dialog.open(Some(&self.ctx.window), gio::Cancellable::NONE, move |res| {
            if let Ok(file) = res {
                if let Some(path) = file.path() {
                    this.add_content_file(id.clone(), path, &kind);
                }
            }
        });
    }

    fn add_content_file(&self, id: String, path: PathBuf, kind: &str) {
        let this = self.clone();
        let kind = kind.to_owned();
        glib::spawn_future_local(async move {
            let payload = if kind == "mod" {
                json!({ "method": "add_mod", "id": id, "path": path })
            } else {
                json!({ "method": "add_content", "id": id, "path": path, "kind": kind })
            };
            match this.ctx.core.call::<serde_json::Value>(payload).await {
                Ok(_) => {
                    this.ctx.show_toast(&tr("Файл додано."));
                    this.refresh_content();
                }
                Err(err) => this.ctx.show_error(&err),
            }
        });
    }

    fn update_all_content(&self) {
        let Some(id) = self.profile_id() else {
            return;
        };
        let this = self.clone();
        glib::spawn_future_local(async move {
            match this
                .ctx
                .core
                .call::<UpdateAllResult>(json!({
                    "method": "update_all_content",
                    "id": id,
                    "include_pack": this.allow_pack_edit.get()
                }))
                .await
            {
                Ok(res) => {
                    this.ctx.show_toast(&tr_args("Оновлено: {0}, з помилками: {1}", &[&res.updated, &res.failed]));
                    this.refresh_content();
                }
                Err(err) => this.ctx.show_error(&err),
            }
        });
    }

    fn refresh_worlds(&self) {
        let Some(id) = self.profile_id() else {
            return;
        };
        let this = self.clone();
        glib::spawn_future_local(async move {
            if let Ok(worlds) = this
                .ctx
                .core
                .call::<Vec<WorldEntry>>(json!({ "method": "worlds", "id": id }))
                .await
            {
                if this.profile_id().as_deref() != Some(id.as_str()) {
                    return;
                }
                while let Some(child) = this.worlds_list.first_child() {
                    this.worlds_list.remove(&child);
                }
                let (running, quarantined) = this
                    .current_profile
                    .borrow()
                    .as_ref()
                    .map(|p| (p.running, p.quarantined))
                    .unwrap_or((false, false));
                if worlds.is_empty() {
                    let empty_box = gtk4::Box::new(Orientation::Vertical, 8);
                    empty_box.set_margin_top(28);
                    empty_box.set_margin_bottom(28);
                    empty_box.set_margin_start(20);
                    empty_box.set_margin_end(20);
                    empty_box.set_halign(Align::Center);

                    let icon = gtk4::Image::from_icon_name("folder-saved-search-symbolic");
                    icon.set_pixel_size(32);
                    icon.set_opacity(0.7);
                    empty_box.append(&icon);

                    let title = gtk4::Label::new(Some(&tr("Світів ще немає.")));
                    title.add_css_class("title-4");
                    empty_box.append(&title);

                    let desc = gtk4::Label::new(Some(
                        &tr("Запустіть Minecraft і створіть одиночний світ, щоб він з’явився тут."),
                    ));
                    desc.add_css_class("muted-label");
                    desc.set_wrap(true);
                    desc.set_justify(gtk4::Justification::Center);
                    desc.set_max_width_chars(52);
                    empty_box.append(&desc);

                    let btn_box = gtk4::Box::new(Orientation::Horizontal, 8);
                    btn_box.set_halign(Align::Center);
                    btn_box.set_margin_top(4);

                    let play_btn = gtk4::Button::with_label(&tr("Грати"));
                    play_btn.add_css_class("suggested-action");
                    play_btn.set_sensitive(!running && !quarantined);
                    let v_play = this.clone();
                    play_btn.connect_clicked(move |_| v_play.toggle_play());
                    btn_box.append(&play_btn);

                    let folder_btn = gtk4::Button::with_label(&tr("Відкрити папку профілю"));
                    let v_folder = this.clone();
                    folder_btn.connect_clicked(move |_| v_folder.open_folder());
                    btn_box.append(&folder_btn);

                    empty_box.append(&btn_box);
                    let empty_row = gtk4::ListBoxRow::new();
                    empty_row.set_activatable(false);
                    empty_row.set_selectable(false);
                    empty_row.set_child(Some(&empty_box));
                    this.worlds_list.append(&empty_row);
                    return;
                }
                for world in worlds {
                    let last_text = world
                        .last_played
                        .as_deref()
                        .map(crate::views::format_relative_date)
                        .unwrap_or_default();
                    let subtitle = tr_args(
                        "Остання гра · {0}",
                        &[if last_text.is_empty() { &"—" } else { &last_text }],
                    );
                    let row = adw::ActionRow::builder()
                        .use_markup(false)
                        .title(&world.name)
                        .subtitle(&subtitle)
                        .build();
                    let open_btn = gtk4::Button::with_label(&tr("Відкрити світ"));
                    open_btn.add_css_class("suggested-action");
                    open_btn.set_valign(Align::Center);
                    open_btn.set_sensitive(!running && !quarantined);
                    let ctx = this.ctx.clone();
                    let pid = id.clone();
                    let wid = world.id.clone();
                    open_btn.connect_clicked(move |_| {
                        let ctx = ctx.clone();
                        let pid = pid.clone();
                        let wid = wid.clone();
                        glib::spawn_future_local(async move {
                            if let Err(err) = ctx
                                .core
                                .call::<serde_json::Value>(json!({
                                    "method": "open_world",
                                    "id": pid,
                                    "world": wid
                                }))
                                .await
                            {
                                ctx.show_error(&err);
                            } else {
                                ctx.refresh_library();
                            }
                        });
                    });
                    row.add_suffix(&open_btn);

                    let backup_btn = gtk4::Button::with_label(&tr("Резервна копія"));
                    backup_btn.set_valign(Align::Center);
                    backup_btn.set_sensitive(!running && !quarantined);
                    let ctx_b = this.ctx.clone();
                    let pid_b = id.clone();
                    let wid_b = world.id.clone();
                    backup_btn.connect_clicked(move |_| {
                        let ctx = ctx_b.clone();
                        let pid = pid_b.clone();
                        let wid = wid_b.clone();
                        glib::spawn_future_local(async move {
                            match ctx
                                .core
                                .call::<serde_json::Value>(json!({
                                    "method": "backup_world",
                                    "id": pid,
                                    "world": wid
                                }))
                                .await
                            {
                                Ok(_) => ctx.show_toast(&tr("Резервну копію світу створено.")),
                                Err(err) => ctx.show_error(&err),
                            }
                        });
                    });
                    row.add_suffix(&backup_btn);
                    this.worlds_list.append(&row);
                }
            }
        });
    }

    fn refresh_servers(&self) {
        let Some(id) = self.profile_id() else {
            return;
        };
        let this = self.clone();
        glib::spawn_future_local(async move {
            if let Ok(servers) = this
                .ctx
                .core
                .call::<Vec<ServerEntry>>(json!({ "method": "servers", "id": id }))
                .await
            {
                if this.profile_id().as_deref() != Some(id.as_str()) {
                    return;
                }
                while let Some(child) = this.servers_list.first_child() {
                    this.servers_list.remove(&child);
                }
                if servers.is_empty() {
                    let empty = adw::ActionRow::builder()
                        .use_markup(false)
                        .title(tr("Сервери відсутні"))
                        .build();
                    this.servers_list.append(&empty);
                    return;
                }
                for server in servers {
                    let row = adw::ActionRow::builder()
                        .use_markup(false)
                        .title(&server.name)
                        .subtitle(&server.address)
                        .build();

                    let ping_lbl = gtk4::Label::new(None);
                    ping_lbl.add_css_class("caption");
                    ping_lbl.add_css_class("muted-label");
                    row.add_suffix(&ping_lbl);

                    let ping_btn = gtk4::Button::from_icon_name("network-transmit-receive-symbolic");
                    ping_btn.add_css_class("flat");
                    ping_btn.set_valign(Align::Center);
                    ping_btn.set_tooltip_text(Some(&tr("Перевірити пінг")));
                    let ctx_p = this.ctx.clone();
                    let addr = server.address.clone();
                    let ping_lbl_clone = ping_lbl.clone();
                    ping_btn.connect_clicked(move |_| {
                        let ctx = ctx_p.clone();
                        let addr = addr.clone();
                        let lbl = ping_lbl_clone.clone();
                        lbl.set_text("...");
                        glib::spawn_future_local(async move {
                            match ctx
                                .core
                                .call::<ServerPing>(json!({ "method": "ping_server", "address": addr }))
                                .await
                            {
                                Ok(p) => {
                                    let online = p.online.unwrap_or(0);
                                    let max = p.max.unwrap_or(0);
                                    let ms = p.ping.unwrap_or(0);
                                    lbl.set_text(&tr_args("{0}/{1} · {2} мс", &[&online, &max, &ms]));
                                }
                                Err(_) => lbl.set_text(&tr("Недоступний")),
                            }
                        });
                    });
                    row.add_suffix(&ping_btn);

                    if server.editable {
                        let edit_btn = gtk4::Button::from_icon_name("document-edit-symbolic");
                        edit_btn.add_css_class("flat");
                        edit_btn.set_valign(Align::Center);
                        let this_e = this.clone();
                        let srv_e = server.clone();
                        edit_btn.connect_clicked(move |_| this_e.open_server_dialog(Some(srv_e.clone())));
                        row.add_suffix(&edit_btn);

                        let del_btn = gtk4::Button::from_icon_name("user-trash-symbolic");
                        del_btn.add_css_class("flat");
                        del_btn.set_valign(Align::Center);
                        let this_d = this.clone();
                        let pid = id.clone();
                        let sid = server.id.clone();
                        let server_name = server.name.clone();
                        del_btn.set_tooltip_text(Some(&tr("Видалити")));
                        del_btn.connect_clicked(move |_| {
                            let this_inner = this_d.clone();
                            let pid_inner = pid.clone();
                            let sid_inner = sid.clone();
                            confirm_dialog(
                                &this_d.ctx.window,
                                &tr("Видалити сервер?"),
                                &format!("{} «{}»?", tr("Видалити сервер"), server_name),
                                &tr("Видалити"),
                                true,
                                move || {
                                    let this = this_inner.clone();
                                    let pid = pid_inner.clone();
                                    let sid = sid_inner.clone();
                                    glib::spawn_future_local(async move {
                                        match this
                                            .ctx
                                            .core
                                            .call::<serde_json::Value>(json!({
                                                "method": "remove_server",
                                                "id": pid,
                                                "server": sid
                                            }))
                                            .await
                                        {
                                            Ok(_) => this.refresh_servers(),
                                            Err(err) => this.ctx.show_error(&err),
                                        }
                                    });
                                },
                            );
                        });
                        row.add_suffix(&del_btn);
                    }

                    let join_btn = gtk4::Button::with_label(&tr("Підключитися"));
                    join_btn.set_valign(Align::Center);
                    let ctx_j = this.ctx.clone();
                    let pid = id.clone();
                    let sid = server.id.clone();
                    join_btn.connect_clicked(move |_| {
                        let ctx = ctx_j.clone();
                        let pid = pid.clone();
                        let sid = sid.clone();
                        glib::spawn_future_local(async move {
                            if let Err(err) = ctx
                                .core
                                .call::<serde_json::Value>(json!({
                                    "method": "join_server",
                                    "id": pid,
                                    "server": sid
                                }))
                                .await
                            {
                                ctx.show_error(&err);
                            } else {
                                ctx.refresh_library();
                            }
                        });
                    });
                    row.add_suffix(&join_btn);
                    this.servers_list.append(&row);
                }
            }
        });
    }

    fn open_server_dialog(&self, existing: Option<ServerEntry>) {
        let Some(id) = self.profile_id() else {
            return;
        };
        let title = if existing.is_some() { tr("Редагувати сервер") } else { tr("Додати сервер") };
        let dlg = adw::MessageDialog::new(Some(&self.ctx.window), Some(&title), None);
        let box_fields = gtk4::Box::new(Orientation::Vertical, 8);
        let name_entry = gtk4::Entry::builder()
            .placeholder_text(&tr("Назва сервера"))
            .activates_default(true)
            .build();
        let addr_entry = gtk4::Entry::builder()
            .placeholder_text("play.example.com")
            .activates_default(true)
            .build();
        if let Some(s) = &existing {
            name_entry.set_text(&s.name);
            addr_entry.set_text(&s.address);
        }
        box_fields.append(&name_entry);
        box_fields.append(&addr_entry);
        dlg.set_extra_child(Some(&box_fields));
        dlg.add_response("cancel", &tr("Скасувати"));
        dlg.add_response("save", &tr("Зберегти"));
        dlg.set_default_response(Some("save"));
        dlg.set_close_response("cancel");
        dlg.set_response_appearance("save", adw::ResponseAppearance::Suggested);

        let this = self.clone();
        let server_id = existing.map(|s| s.id);
        dlg.connect_response(None, move |_, resp| {
            if resp == "save" {
                let name = name_entry.text().to_string();
                let address = addr_entry.text().to_string();
                let this = this.clone();
                let pid = id.clone();
                let sid = server_id.clone();
                glib::spawn_future_local(async move {
                    match this
                        .ctx
                        .core
                        .call::<serde_json::Value>(json!({
                            "method": "save_server",
                            "id": pid,
                            "server": sid,
                            "name": name,
                            "address": address
                        }))
                        .await
                    {
                        Ok(_) => this.refresh_servers(),
                        Err(err) => this.ctx.show_error(&err),
                    }
                });
            }
        });
        dlg.present();
    }

    fn refresh_screenshots(&self) {
        let Some(id) = self.profile_id() else {
            return;
        };
        let this = self.clone();
        glib::spawn_future_local(async move {
            while let Some(child) = this.screenshots_flow.first_child() {
                this.screenshots_flow.remove(&child);
            }
            if let Ok(shots) = this
                .ctx
                .core
                .call::<Vec<ScreenshotEntry>>(json!({ "method": "screenshots", "id": id }))
                .await
            {
                if this.profile_id().as_deref() != Some(id.as_str()) {
                    return;
                }
                if shots.is_empty() {
                    let lbl = gtk4::Label::new(Some(&tr("Скриншоти відсутні.")));
                    lbl.add_css_class("muted-label");
                    this.screenshots_flow.insert(&lbl, -1);
                    return;
                }
                for (idx, shot) in shots.iter().enumerate() {
                    let btn = gtk4::Button::new();
                    btn.add_css_class("flat");
                    btn.add_css_class("screenshot-thumb");
                    let card = gtk4::Box::new(Orientation::Vertical, 6);
                    let pic = gtk4::Picture::new();
                    pic.set_size_request(200, 120);
                    pic.set_content_fit(gtk4::ContentFit::Cover);
                    card.append(&pic);
                    if let Some(tex) = this.screenshot_cache.borrow().get(&shot.path).cloned() {
                        pic.set_paintable(Some(&tex));
                    } else {
                        let path_c = shot.path.clone();
                        let pic_c = pic.clone();
                        let cache_c = this.screenshot_cache.clone();
                        glib::spawn_future_local(async move {
                            if let Some(tex) = load_texture_async(path_c.clone()).await {
                                pic_c.set_paintable(Some(&tex));
                                cache_c.borrow_mut().insert(path_c, tex);
                            }
                        });
                    }
                    let lbl = gtk4::Label::new(Some(&shot.filename));
                    lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                    lbl.add_css_class("caption");
                    card.append(&lbl);
                    btn.set_child(Some(&card));

                    let ctx = this.ctx.clone();
                    let shots_clone = shots.clone();
                    let cache_clone = this.screenshot_cache.clone();
                    btn.connect_clicked(move |_| {
                        open_screenshot_lightbox(&ctx, shots_clone.clone(), idx, cache_clone.clone());
                    });
                    this.screenshots_flow.insert(&btn, -1);
                }
            }
        });
    }

    fn export_screenshots(&self) {
        let Some(id) = self.profile_id() else {
            return;
        };
        let dlg = gtk4::FileDialog::builder()
            .title(tr("Експортувати скриншоти"))
            .initial_name("screenshots.zip")
            .build();
        let ctx = self.ctx.clone();
        dlg.save(Some(&self.ctx.window), gio::Cancellable::NONE, move |res| {
            if let Ok(file) = res {
                if let Some(path) = file.path() {
                    let ctx = ctx.clone();
                    let id = id.clone();
                    glib::spawn_future_local(async move {
                        match ctx
                            .core
                            .call::<serde_json::Value>(json!({
                                "method": "export_screenshots",
                                "id": id,
                                "path": path
                            }))
                            .await
                        {
                            Ok(_) => ctx.show_toast(&tr("Скриншоти експортовано в ZIP.")),
                            Err(err) => ctx.show_error(&err),
                        }
                    });
                }
            }
        });
    }

    fn load_files(&self, dir: &str) {
        let Some(id) = self.profile_id() else {
            return;
        };
        let dir_owned = dir.to_owned();
        let navigated = *self.current_files_dir.borrow() != dir_owned;
        *self.current_files_dir.borrow_mut() = dir_owned.clone();
        if navigated && !self.files_search_entry.text().is_empty() {
            self.files_search_entry.set_text("");
        }
        self.files_up_btn.set_sensitive(!dir_owned.is_empty());
        self.render_file_breadcrumbs(&dir_owned);

        let this = self.clone();
        glib::spawn_future_local(async move {
            match this
                .ctx
                .core
                .call::<Vec<ProfileFileEntry>>(json!({
                    "method": "files",
                    "id": id,
                    "path": dir_owned
                }))
                .await
            {
                Ok(mut entries) => {
                    if this.profile_id().as_deref() != Some(id.as_str()) {
                        return;
                    }
                    entries.sort_by(|a, b| {
                        (b.kind == "directory")
                            .cmp(&(a.kind == "directory"))
                            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                    });
                    *this.loaded_files.borrow_mut() = entries;
                    this.render_files();
                }
                Err(err) => this.ctx.show_error(&err),
            }
        });
    }

    fn render_file_breadcrumbs(&self, dir: &str) {
        while let Some(child) = self.files_breadcrumbs.first_child() {
            self.files_breadcrumbs.remove(&child);
        }
        let add_crumb = |label: &str, target: String, is_current: bool| {
            let btn = gtk4::Button::with_label(label);
            btn.add_css_class("flat");
            if is_current {
                btn.set_sensitive(false);
            } else {
                let this = self.clone();
                btn.connect_clicked(move |_| this.load_files(&target));
            }
            self.files_breadcrumbs.append(&btn);
        };

        add_crumb(&tr("Корінь"), String::new(), dir.is_empty());
        if dir.is_empty() {
            return;
        }
        let parts: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
        let mut current = String::new();
        for (i, part) in parts.iter().enumerate() {
            if !current.is_empty() {
                current.push('/');
            }
            current.push_str(part);
            let sep = gtk4::Image::from_icon_name("go-next-symbolic");
            sep.set_pixel_size(12);
            sep.add_css_class("dim-label");
            self.files_breadcrumbs.append(&sep);
            add_crumb(part, current.clone(), i + 1 == parts.len());
        }
    }

    fn render_files(&self) {
        while let Some(child) = self.files_list.first_child() {
            self.files_list.remove(&child);
        }
        let all_entries = self.loaded_files.borrow();
        let query = self.files_search_entry.text().trim().to_lowercase();
        let filtered: Vec<ProfileFileEntry> = all_entries
            .iter()
            .filter(|e| query.is_empty() || e.name.to_lowercase().contains(&query))
            .cloned()
            .collect();

        if filtered.is_empty() {
            let has_any = !all_entries.is_empty();
            let box_empty = gtk4::Box::new(Orientation::Vertical, 8);
            box_empty.set_halign(Align::Center);
            box_empty.set_margin_top(24);
            box_empty.set_margin_bottom(24);
            let icon = gtk4::Image::from_icon_name(if has_any {
                "edit-find-symbolic"
            } else {
                "folder-symbolic"
            });
            icon.set_pixel_size(28);
            icon.add_css_class("dim-label");
            let title = gtk4::Label::new(Some(&tr(if has_any { "Нічого не знайдено." } else { "Порожня папка." })));
            title.add_css_class("heading");
            box_empty.append(&icon);
            box_empty.append(&title);
            if has_any {
                let reset = gtk4::Button::with_label(&tr("Скинути фільтри"));
                reset.set_halign(Align::Center);
                let this = self.clone();
                reset.connect_clicked(move |_| this.files_search_entry.set_text(""));
                box_empty.append(&reset);
            } else {
                let sub = gtk4::Label::new(Some(&tr("У цій папці немає файлів або підпапок.")));
                sub.add_css_class("dim-label");
                box_empty.append(&sub);
                if !self.current_files_dir.borrow().is_empty() {
                    let up = gtk4::Button::with_label(&tr("На рівень вище"));
                    up.set_halign(Align::Center);
                    let this = self.clone();
                    up.connect_clicked(move |_| {
                        let current = this.current_files_dir.borrow().clone();
                        let parent = current
                            .rsplit_once('/')
                            .map(|(p, _)| p.to_owned())
                            .unwrap_or_default();
                        this.load_files(&parent);
                    });
                    box_empty.append(&up);
                }
            }
            self.files_list.append(&box_empty);
            return;
        }

        for entry in filtered {
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(&entry.name)
                .activatable(entry.kind != "symlink")
                .build();
            let icon = gtk4::Image::from_icon_name(file_icon_name(&entry));
            row.add_prefix(&icon);

            if entry.kind == "directory" {
                let chevron = gtk4::Image::from_icon_name("go-next-symbolic");
                chevron.add_css_class("dim-label");
                row.add_suffix(&chevron);
            } else {
                if entry.read_only {
                    let ro = gtk4::Label::new(Some(&tr("Тільки читання")));
                    ro.add_css_class("pill-badge");
                    ro.set_valign(Align::Center);
                    row.add_suffix(&ro);
                }
                if let Some(bytes) = entry.size {
                    let size_lbl = gtk4::Label::new(Some(&format_file_bytes(bytes)));
                    size_lbl.add_css_class("dim-label");
                    size_lbl.set_valign(Align::Center);
                    row.add_suffix(&size_lbl);
                }
            }

            let this_c = self.clone();
            let entry_c = entry.clone();
            row.connect_activated(move |_| {
                if entry_c.kind == "directory" {
                    this_c.load_files(&entry_c.path);
                } else {
                    this_c.open_file_editor(&entry_c);
                }
            });
            self.files_list.append(&row);
        }
    }

    fn open_file_editor(&self, entry: &ProfileFileEntry) {
        let Some(id) = self.profile_id() else {
            return;
        };
        let this = self.clone();
        let entry = entry.clone();
        glib::spawn_future_local(async move {
            let preview_res = this
                .ctx
                .core
                .call::<String>(json!({
                    "method": "preview_file",
                    "id": id,
                    "path": entry.path
                }))
                .await;

            let dlg = adw::Window::builder()
                .title(&entry.name)
                .modal(true)
                .transient_for(&this.ctx.window)
                .default_width(620)
                .default_height(480)
                .build();
            attach_escape_close(&dlg);
            let toolbar = adw::ToolbarView::new();
            let header = adw::HeaderBar::new();

            let copy_btn = gtk4::Button::with_label(&tr("Зберегти копію"));
            header.pack_start(&copy_btn);
            {
                let ctx = this.ctx.clone();
                let pid = id.clone();
                let fpath = entry.path.clone();
                let fname = entry.name.clone();
                copy_btn.connect_clicked(move |_| {
                    let save_dlg = gtk4::FileDialog::builder()
                        .title(tr("Зберегти копію файлу"))
                        .initial_name(&fname)
                        .build();
                    let ctx = ctx.clone();
                    let window = ctx.window.clone();
                    let pid = pid.clone();
                    let fpath = fpath.clone();
                    save_dlg.save(Some(&window), gio::Cancellable::NONE, move |res| {
                        if let Ok(file) = res {
                            if let Some(dest) = file.path() {
                                let ctx = ctx.clone();
                                let pid = pid.clone();
                                let fpath = fpath.clone();
                                glib::spawn_future_local(async move {
                                    match ctx
                                        .core
                                        .call::<serde_json::Value>(json!({
                                            "method": "copy_file",
                                            "id": pid,
                                            "path": fpath,
                                            "destination": dest
                                        }))
                                        .await
                                    {
                                        Ok(_) => ctx.show_toast(&tr("Копію файлу збережено.")),
                                        Err(err) => ctx.show_error(&err),
                                    }
                                });
                            }
                        }
                    });
                });
            }

            let body = gtk4::Box::new(Orientation::Vertical, 8);
            body.set_margin_top(12);
            body.set_margin_bottom(12);
            body.set_margin_start(12);
            body.set_margin_end(12);

            match preview_res {
                Ok(text) => {
                    let buf = gtk4::TextBuffer::new(None);
                    buf.set_text(&text);
                    let tv = gtk4::TextView::with_buffer(&buf);
                    tv.set_editable(!entry.read_only);
                    tv.add_css_class("log-view");
                    let scroll = gtk4::ScrolledWindow::new();
                    scroll.set_vexpand(true);
                    scroll.set_child(Some(&tv));
                    body.append(&scroll);

                    if !entry.read_only {
                        let save_btn = gtk4::Button::with_label(&tr("Зберегти"));
                        save_btn.add_css_class("suggested-action");
                        header.pack_end(&save_btn);

                        let ctx = this.ctx.clone();
                        let pid = id.clone();
                        let fpath = entry.path.clone();
                        let before = text.clone();
                        let dlg_weak = dlg.downgrade();
                        save_btn.connect_clicked(move |_| {
                            let (start, end) = buf.bounds();
                            let updated = buf.text(&start, &end, false).to_string();
                            let ctx = ctx.clone();
                            let pid = pid.clone();
                            let fpath = fpath.clone();
                            let before = before.clone();
                            let dlg_weak = dlg_weak.clone();
                            glib::spawn_future_local(async move {
                                match ctx
                                    .core
                                    .call::<serde_json::Value>(json!({
                                        "method": "save_profile_text",
                                        "id": pid,
                                        "path": fpath,
                                        "before": before,
                                        "text": updated
                                    }))
                                    .await
                                {
                                    Ok(_) => {
                                        ctx.show_toast(&tr("Файл збережено."));
                                        if let Some(d) = dlg_weak.upgrade() {
                                            d.close();
                                        }
                                    }
                                    Err(err) => ctx.show_error(&err),
                                }
                            });
                        });
                    }
                }
                Err(err) => {
                    let lbl = gtk4::Label::new(Some(&err));
                    lbl.set_wrap(true);
                    body.append(&lbl);
                }
            }

            toolbar.add_top_bar(&header);
            toolbar.set_content(Some(&body));
            dlg.set_content(Some(&toolbar));
            dlg.present();
        });
    }

    fn refresh_logs(&self) {
        let Some(id) = self.profile_id() else {
            return;
        };
        let this = self.clone();
        glib::spawn_future_local(async move {
            if let Ok(text) = this
                .ctx
                .core
                .call::<String>(json!({ "method": "log", "id": id }))
                .await
            {
                if this.profile_id().as_deref() != Some(id.as_str()) {
                    return;
                }
                *this.raw_log_text.borrow_mut() = text;
                this.apply_log_filter();
            }
        });
    }

    fn apply_log_filter(&self) {
        let raw = self.raw_log_text.borrow();
        let query = self.log_search_entry.text().to_string().to_lowercase();
        let level_idx = self.log_level_drop.selected();
        let level_token = match level_idx {
            1 => Some("INFO"),
            2 => Some("WARN"),
            3 => Some("ERROR"),
            _ => None,
        };

        let filtered: String = if query.is_empty() && level_token.is_none() {
            raw.clone()
        } else {
            raw.lines()
                .filter(|line| {
                    let match_level = level_token.is_none_or(|tok| line.contains(tok));
                    let match_query =
                        query.is_empty() || line.to_lowercase().contains(&query);
                    match_level && match_query
                })
                .collect::<Vec<_>>()
                .join("\n")
        };

        self.log_buffer.set_text(&filtered);
        if self.log_autoscroll.is_active() {
            let mut end_iter = self.log_buffer.end_iter();
            self.log_text_view
                .scroll_to_iter(&mut end_iter, 0.0, false, 0.0, 1.0);
        }
    }

    fn refresh_log_history(&self) {
        let Some(id) = self.profile_id() else {
            return;
        };
        let this = self.clone();
        glib::spawn_future_local(async move {
            if let Ok(history) = this
                .ctx
                .core
                .call::<Vec<LogHistoryEntry>>(json!({ "method": "log_history", "id": id }))
                .await
            {
                if this.profile_id().as_deref() != Some(id.as_str()) {
                    return;
                }
                let mut labels = vec![tr("Поточний лог (Live)")];
                for h in &history {
                    labels.push(h.filename.clone());
                }
                *this.log_history_items.borrow_mut() = history;
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                if let Some(model) = this
                    .log_history_drop
                    .model()
                    .and_then(|m| m.downcast::<gtk4::StringList>().ok())
                {
                    model.splice(0, model.n_items(), &refs);
                }
            }
        });
    }

    fn load_selected_log(&self) {
        let idx = self.log_history_drop.selected();
        if idx == 0 {
            self.refresh_logs();
            return;
        }
        let Some(id) = self.profile_id() else {
            return;
        };
        let item = self
            .log_history_items
            .borrow()
            .get((idx - 1) as usize)
            .cloned();
        let Some(entry) = item else {
            return;
        };
        let this = self.clone();
        glib::spawn_future_local(async move {
            match this
                .ctx
                .core
                .call::<String>(json!({
                    "method": "read_log",
                    "id": id,
                    "kind": entry.kind,
                    "filename": entry.filename
                }))
                .await
            {
                Ok(text) => {
                    *this.raw_log_text.borrow_mut() = text;
                    this.apply_log_filter();
                }
                Err(err) => this.ctx.show_error(&err),
            }
        });
    }

    fn clear_logs(&self) {
        let Some(id) = self.profile_id() else {
            return;
        };
        let this = self.clone();
        confirm_dialog(
            &self.ctx.window,
            &tr("Очистити логи?"),
            &tr("Усі збережені файли логів цього профілю буде видалено."),
            &tr("Очистити"),
            true,
            move || {
                let this = this.clone();
                let id = id.clone();
                glib::spawn_future_local(async move {
                    match this
                        .ctx
                        .core
                        .call::<serde_json::Value>(json!({ "method": "clear_logs", "id": id }))
                        .await
                    {
                        Ok(_) => {
                            this.ctx.show_toast(&tr("Збережені логи очищено."));
                            this.refresh_log_history();
                            this.refresh_logs();
                        }
                        Err(err) => this.ctx.show_error(&err),
                    }
                });
            },
        );
    }

    fn analyze_crash(&self) {
        let Some(id) = self.profile_id() else {
            return;
        };
        let ctx = self.ctx.clone();
        glib::spawn_future_local(async move {
            match ctx
                .core
                .call::<CrashAnalysis>(json!({ "method": "analyze_crash", "id": id }))
                .await
            {
                Ok(analysis) => {
                    let title = analysis.title.unwrap_or_else(|| tr("Аналіз збою"));
                    let mut body = analysis.summary.unwrap_or_default();
                    if !analysis.recommendations.is_empty() {
                        body.push_str(&format!("\n\n{}\n• ", tr("Рекомендації:")));
                        body.push_str(&analysis.recommendations.join("\n• "));
                    }
                    if body.trim().is_empty() {
                        body = tr("Критичних помилок у поточному лозі не виявлено.");
                    }
                    let dlg = adw::MessageDialog::new(Some(&ctx.window), Some(&title), Some(&body));
                    dlg.add_response("ok", &tr("Гаразд"));
                    dlg.present();
                }
                Err(err) => ctx.show_error(&err),
            }
        });
    }

    fn upload_log(&self) {
        let Some(id) = self.profile_id() else {
            return;
        };
        let ctx = self.ctx.clone();
        glib::spawn_future_local(async move {
            match ctx
                .core
                .call::<UploadLogResponse>(json!({ "method": "upload_log", "id": id }))
                .await
            {
                Ok(res) => {
                    if let Some(display) = gtk4::gdk::Display::default() {
                        display.clipboard().set_text(&res.url);
                    }
                    ctx.show_toast(&tr_args("Посилання скопійовано: {0}", &[&res.url]));
                }
                Err(err) => ctx.show_error(&err),
            }
        });
    }

    fn next_cfg_generation(&self) -> u64 {
        let next = self.cfg_generation.get().wrapping_add(1);
        self.cfg_generation.set(next);
        next
    }

    fn set_cfg_profile(&self, id: Option<String>) {
        let editable = id.is_some();
        *self.cfg_profile.borrow_mut() = id;
        self.cfg_memory.set_sensitive(editable);
        self.cfg_java.set_sensitive(editable);
        self.cfg_args.set_sensitive(editable);
        self.cfg_width.set_sensitive(editable);
        self.cfg_height.set_sensitive(editable);
        self.cfg_fullscreen.set_sensitive(editable);
        self.cfg_game_ver.set_sensitive(editable);
        self.cfg_loader.set_sensitive(editable);
        if !editable {
            self.cfg_loader_ver.set_sensitive(false);
        }
    }

    /// Від'єднує форму від попереднього профілю: незбережена зміна йде саме в нього,
    /// а поля блокуються, доки не завантажаться значення нового профілю.
    fn release_profile_settings(&self) {
        self.next_cfg_generation();
        let pending = self.cfg_pending.borrow_mut().take();
        if let Some(payload) = pending {
            self.send_profile_settings(payload);
        }
        self.set_cfg_profile(None);
    }

    fn load_profile_settings(&self) {
        let Some(id) = self.profile_id() else {
            return;
        };
        self.release_profile_settings();
        let generation = self.cfg_generation.get();
        let this = self.clone();
        glib::spawn_future_local(async move {
            let settings_res = this
                .ctx
                .core
                .call::<ProfileLaunchSettings>(json!({
                    "method": "profile_launch_settings",
                    "id": id
                }))
                .await;
            if this.cfg_generation.get() != generation {
                return;
            }
            let s = match settings_res {
                Ok(s) => s,
                Err(err) => {
                    // Повторне відкриття вкладки спробує завантажити налаштування знову.
                    this.loaded_tabs.borrow_mut().remove("settings");
                    this.ctx.show_error(&err);
                    return;
                }
            };
            let current_game_ver = s.game_version.clone().unwrap_or_default();
            let mut game_versions = this
                .ctx
                .core
                .call::<Vec<String>>(json!({
                    "method": "game_versions",
                    "include_snapshots": false
                }))
                .await
                .unwrap_or_default();
            if !current_game_ver.is_empty() && !game_versions.contains(&current_game_ver) {
                game_versions.insert(0, current_game_ver.clone());
            }
            if game_versions.is_empty() {
                game_versions.push(String::new());
            }

            if this.cfg_generation.get() != generation {
                return;
            }
            this.loading_cfg.set(true);
            this.cfg_memory.set_text(s.memory.as_deref().unwrap_or(""));
            this.cfg_java.set_text(s.java.as_deref().unwrap_or(""));
            this.cfg_args.set_text(s.arguments.as_deref().unwrap_or(""));
            this.cfg_width.set_text(s.width.as_deref().unwrap_or(""));
            this.cfg_height.set_text(s.height.as_deref().unwrap_or(""));
            this.cfg_fullscreen.set_selected(match s.fullscreen.as_deref() {
                Some("true") => 1,
                Some("false") => 2,
                _ => 0,
            });
            let gv_refs: Vec<&str> = game_versions.iter().map(String::as_str).collect();
            this.cfg_game_ver_model
                .splice(0, this.cfg_game_ver_model.n_items(), &gv_refs);
            let gv_idx = game_versions
                .iter()
                .position(|v| v == &current_game_ver)
                .unwrap_or(0) as u32;
            this.cfg_game_ver.set_selected(gv_idx);

            let ldr_idx = match s.loader.as_deref() {
                Some("fabric") => 1,
                Some("forge") => 2,
                Some("neoforge") => 3,
                Some("quilt") => 4,
                Some("horizon") => 5,
                _ => 0,
            };
            this.cfg_loader.set_selected(ldr_idx);
            this.loading_cfg.set(false);
            this.refresh_loader_versions(s.loader_version, false);
        });
    }

    fn selected_loader_key(&self) -> &'static str {
        match self.cfg_loader.selected() {
            1 => "fabric",
            2 => "forge",
            3 => "neoforge",
            4 => "quilt",
            5 => "horizon",
            _ => "vanilla",
        }
    }

    fn selected_game_version(&self) -> String {
        self.cfg_game_ver
            .selected_item()
            .and_then(|o| o.downcast::<gtk4::StringObject>().ok())
            .map(|s| s.string().to_string())
            .unwrap_or_default()
    }

    fn finish_loader_refresh(&self, save_after: bool) {
        if save_after {
            self.save_profile_settings();
        } else {
            self.set_cfg_profile(self.profile_id());
        }
    }

    fn refresh_loader_versions(&self, desired_ver: Option<String>, save_after: bool) {
        let generation = self.next_cfg_generation();
        let loader = self.selected_loader_key();
        if loader == "vanilla" {
            self.loading_cfg.set(true);
            self.cfg_loader_ver.set_sensitive(false);
            self.cfg_loader_ver_model.splice(
                0,
                self.cfg_loader_ver_model.n_items(),
                &[&tr("Не потрібно")],
            );
            self.cfg_loader_ver.set_selected(0);
            self.loading_cfg.set(false);
            self.finish_loader_refresh(save_after);
            return;
        }
        // Поки список не оновився, стара версія не належить до нового вибору.
        self.cfg_loader_ver.set_sensitive(false);
        let game_version = self.selected_game_version();
        if game_version.is_empty() {
            if !save_after {
                self.finish_loader_refresh(false);
            }
            return;
        }
        if save_after {
            *self.cfg_pending.borrow_mut() = self.profile_settings_payload();
        }
        let this = self.clone();
        let loader_owned = loader.to_owned();
        glib::spawn_future_local(async move {
            let mut versions = this
                .ctx
                .core
                .call::<Vec<String>>(json!({
                    "method": "loader_versions",
                    "loader": loader_owned,
                    "game_version": game_version
                }))
                .await
                .unwrap_or_default();
            if this.cfg_generation.get() != generation {
                return;
            }
            if let Some(ref d) = desired_ver {
                if !d.is_empty() && !versions.contains(d) {
                    versions.insert(0, d.clone());
                }
            }
            this.loading_cfg.set(true);
            // Перший пункт завжди «Автоматично»: без явного вибору версія не закріплюється.
            let automatic = tr("Автоматично");
            let mut labels: Vec<&str> = vec![&automatic];
            labels.extend(versions.iter().map(String::as_str));
            this.cfg_loader_ver_model
                .splice(0, this.cfg_loader_ver_model.n_items(), &labels);
            this.cfg_loader_ver.set_sensitive(!versions.is_empty());
            let sel_idx = desired_ver
                .as_deref()
                .and_then(|d| versions.iter().position(|v| v == d))
                .map_or(0, |index| index as u32 + 1);
            this.cfg_loader_ver.set_selected(sel_idx);
            this.loading_cfg.set(false);
            this.finish_loader_refresh(save_after);
        });
    }

    /// Поточні значення форми для профілю, якому вона належить.
    fn profile_settings_payload(&self) -> Option<serde_json::Value> {
        let id = self.cfg_profile.borrow().clone()?;
        let fullscreen = match self.cfg_fullscreen.selected() {
            1 => "true",
            2 => "false",
            _ => "",
        };
        let loader = self.selected_loader_key();
        let game_version = self.selected_game_version();
        let loader_version = if loader == "vanilla"
            || !self.cfg_loader_ver.is_sensitive()
            || self.cfg_loader_ver.selected() == 0
        {
            String::new()
        } else {
            self.cfg_loader_ver
                .selected_item()
                .and_then(|o| o.downcast::<gtk4::StringObject>().ok())
                .map(|s| s.string().to_string())
                .unwrap_or_default()
        };
        Some(json!({
            "method": "save_profile_launch_settings",
            "id": id,
            "memory": self.cfg_memory.text().to_string(),
            "java": self.cfg_java.text().to_string(),
            "arguments": self.cfg_args.text().to_string(),
            "width": self.cfg_width.text().to_string(),
            "height": self.cfg_height.text().to_string(),
            "fullscreen": fullscreen,
            "game_version": game_version,
            "loader": loader,
            "loader_version": loader_version,
        }))
    }

    fn save_profile_settings(&self) {
        let Some(payload) = self.profile_settings_payload() else {
            return;
        };
        self.cfg_pending.borrow_mut().take();
        self.send_profile_settings(payload);
    }

    fn send_profile_settings(&self, payload: serde_json::Value) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            match this.ctx.core.call::<serde_json::Value>(payload).await {
                Ok(_) => {
                    this.ctx.show_toast(&tr("Параметри профілю збережено."));
                    this.ctx.refresh_library();
                }
                Err(err) => this.ctx.show_error(&err),
            }
        });
    }

    fn change_icon(&self) {
        let Some(id) = self.profile_id() else {
            return;
        };
        let filter = gtk4::FileFilter::new();
        filter.set_name(Some(&tr("Зображення (*.png, *.jpg, *.webp)")));
        filter.add_pattern("*.png");
        filter.add_pattern("*.jpg");
        filter.add_pattern("*.jpeg");
        filter.add_pattern("*.webp");
        let filters = gio::ListStore::new::<gtk4::FileFilter>();
        filters.append(&filter);

        let dlg = gtk4::FileDialog::builder()
            .title(tr("Виберіть іконку профілю"))
            .filters(&filters)
            .build();
        let ctx = self.ctx.clone();
        dlg.open(Some(&self.ctx.window), gio::Cancellable::NONE, move |res| {
            if let Ok(file) = res {
                if let Some(path) = file.path() {
                    let ctx = ctx.clone();
                    let id = id.clone();
                    glib::spawn_future_local(async move {
                        match ctx
                            .core
                            .call::<serde_json::Value>(json!({
                                "method": "profile_icon",
                                "id": id,
                                "path": path
                            }))
                            .await
                        {
                            Ok(_) => {
                                ctx.show_toast(&tr("Іконку профілю оновлено."));
                                ctx.refresh_library();
                            }
                            Err(err) => ctx.show_error(&err),
                        }
                    });
                }
            }
        });
    }

    fn open_modpack_versions_dialog(&self) {
        let Some(id) = self.profile_id() else {
            return;
        };
        let this = self.clone();
        glib::spawn_future_local(async move {
            match this
                .ctx
                .core
                .call::<ModpackVersionsResponse>(json!({
                    "method": "modpack_versions",
                    "id": id
                }))
                .await
            {
                Ok(resp) if !resp.options.is_empty() => {
                    let dlg = adw::Window::builder()
                        .title(&tr("Оновити модпак"))
                        .modal(true)
                        .transient_for(&this.ctx.window)
                        .default_width(440)
                        .default_height(400)
                        .build();
                    attach_escape_close(&dlg);
                    let toolbar = adw::ToolbarView::new();
                    toolbar.add_top_bar(&adw::HeaderBar::new());
                    let list = gtk4::ListBox::new();
                    list.add_css_class("boxed-list");
                    list.set_margin_top(12);
                    list.set_margin_bottom(12);
                    list.set_margin_start(12);
                    list.set_margin_end(12);
                    for opt in resp.options {
                        let is_curr = resp.current_id.as_deref() == Some(opt.id.as_str());
                        let sub = if opt.game_versions.is_empty() {
                            opt.channel.clone()
                        } else {
                            format!("{} · MC {}", opt.channel, opt.game_versions.join(", "))
                        };
                        let row = adw::ActionRow::builder()
                            .use_markup(false)
                            .title(&opt.name)
                            .subtitle(&sub)
                            .build();
                        let btn = gtk4::Button::with_label(&tr(if is_curr { "Поточна" } else { "Встановити" }));
                        btn.set_valign(Align::Center);
                        btn.set_sensitive(!is_curr);
                        let v_clone = this.clone();
                        let pid_c = id.clone();
                        let ver_id = opt.id.clone();
                        let dlg_weak = dlg.downgrade();
                        btn.connect_clicked(move |_| {
                            let v = v_clone.clone();
                            let pid = pid_c.clone();
                            let ver_id = ver_id.clone();
                            let dlg_weak = dlg_weak.clone();
                            glib::spawn_future_local(async move {
                                match v
                                    .ctx
                                    .core
                                    .call::<serde_json::Value>(json!({
                                        "method": "update_modpack",
                                        "id": pid,
                                        "version": ver_id
                                    }))
                                    .await
                                {
                                    Ok(_) => {
                                        v.ctx.show_toast(&tr("Оновлення модпаку завершено."));
                                        v.ctx.refresh_library();
                                        if let Some(d) = dlg_weak.upgrade() {
                                            d.close();
                                        }
                                    }
                                    Err(err) => v.ctx.show_error(&err),
                                }
                            });
                        });
                        row.add_suffix(&btn);
                        list.append(&row);
                    }
                    let scroll = gtk4::ScrolledWindow::new();
                    scroll.set_vexpand(true);
                    scroll.set_child(Some(&list));
                    toolbar.set_content(Some(&scroll));
                    dlg.set_content(Some(&toolbar));
                    dlg.present();
                }
                Ok(_) => this.ctx.show_toast(&tr("Доступних версій модпаку не знайдено.")),
                Err(err) => this.ctx.show_error(&err),
            }
        });
    }

    fn create_shortcut(&self) {
        let Some(profile) = self.current_profile.borrow().clone() else {
            return;
        };
        let ctx = self.ctx.clone();
        glib::spawn_future_local(async move {
            match ctx
                .core
                .call::<String>(json!({
                    "method": "create_profile_shortcut",
                    "id": profile.id
                }))
                .await
            {
                Ok(uri) => {
                    let clean_uri = sanitize_desktop_value(&uri);
                    if !clean_uri.starts_with("gradient-native://")
                        || url::Url::parse(&clean_uri).is_err()
                    {
                        ctx.show_toast(&tr("Некоректний URI ярлика профілю."));
                        return;
                    }
                    let clean_name = sanitize_desktop_value(&profile.name);
                    let escaped_uri = escape_desktop_exec_arg(&clean_uri);
                    let launcher = escape_desktop_exec_arg(&sanitize_desktop_value(&launcher_executable()));
                    let save_dlg = gtk4::FileDialog::builder()
                        .title(&tr("Зберегти ярлик профілю"))
                        .initial_name(&format!("{clean_name}.desktop"))
                        .build();
                    let ctx_s = ctx.clone();
                    save_dlg.save(Some(&ctx.window), gio::Cancellable::NONE, move |res| {
                        if let Ok(file) = res {
                            if let Some(path) = file.path() {
                                let desktop = format!(
                                    "[Desktop Entry]\nType=Application\nName={clean_name}\nExec=\"{launcher}\" \"{escaped_uri}\"\nIcon=com.gradient.launcher.native\nTerminal=false\nCategories=Game;\n"
                                );
                                match std::fs::write(&path, desktop) {
                                    Ok(_) => ctx_s.show_toast(&tr("Ярлик .desktop збережено.")),
                                    Err(err) => ctx_s.show_toast(&err.to_string()),
                                }
                            }
                        }
                    });
                }
                Err(err) => ctx.show_error(&err),
            }
        });
    }

    fn rename_profile(&self) {
        let Some(profile) = self.current_profile.borrow().clone() else {
            return;
        };
        let dialog = adw::MessageDialog::new(
            Some(&self.ctx.window),
            Some(&tr("Перейменувати профіль")),
            None,
        );
        let entry = gtk4::Entry::builder()
            .text(&profile.name)
            .activates_default(true)
            .build();
        dialog.set_extra_child(Some(&entry));
        dialog.add_response("cancel", &tr("Скасувати"));
        dialog.add_response("save", &tr("Зберегти"));
        dialog.set_default_response(Some("save"));
        dialog.set_close_response("cancel");
        dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
        let this = self.clone();
        dialog.connect_response(None, move |_, resp| {
            if resp == "save" {
                let new_name = entry.text().to_string();
                let this = this.clone();
                let id = profile.id.clone();
                glib::spawn_future_local(async move {
                    match this
                        .ctx
                        .core
                        .call::<serde_json::Value>(json!({
                            "method": "rename_profile",
                            "id": id,
                            "name": new_name
                        }))
                        .await
                    {
                        Ok(_) => this.ctx.refresh_library(),
                        Err(err) => this.ctx.show_error(&err),
                    }
                });
            }
        });
        dialog.present();
    }

    fn duplicate_profile(&self) {
        if let Some(id) = self.profile_id() {
            self.ctx.duplicate_profile(&id);
        }
    }

    fn remove_profile(&self) {
        if let Some(profile) = self.current_profile.borrow().as_ref() {
            self.ctx.confirm_remove_profile(profile);
        }
    }
}

async fn load_texture_async(path: String) -> Option<gdk::Texture> {
    if path.trim().is_empty() {
        return None;
    }
    let bytes = runtime()
        .spawn_blocking(move || std::fs::read(&path))
        .await
        .ok()
        .and_then(Result::ok)?;
    let gbytes = glib::Bytes::from_owned(bytes);
    gdk::Texture::from_bytes(&gbytes).ok()
}

fn open_screenshot_lightbox(
    ctx: &AppContext,
    shots: Vec<ScreenshotEntry>,
    initial_idx: usize,
    cache: Rc<RefCell<HashMap<String, gdk::Texture>>>,
) {
    if shots.is_empty() {
        return;
    }
    let idx = Rc::new(RefCell::new(initial_idx.min(shots.len() - 1)));
    let dlg = adw::Window::builder()
        .title(&tr("Перегляд скриншотів"))
        .modal(true)
        .transient_for(&ctx.window)
        .default_width(900)
        .default_height(620)
        .build();
    attach_escape_close(&dlg);

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();

    let counter_lbl = gtk4::Label::new(None);
    counter_lbl.add_css_class("caption");
    header.pack_start(&counter_lbl);

    let open_ext_btn = gtk4::Button::with_label(&tr("Відкрити у переглядачі"));
    header.pack_end(&open_ext_btn);
    toolbar.add_top_bar(&header);

    let body = gtk4::Box::new(Orientation::Vertical, 10);
    body.set_margin_top(12);
    body.set_margin_bottom(12);
    body.set_margin_start(14);
    body.set_margin_end(14);

    let main_row = gtk4::Box::new(Orientation::Horizontal, 8);
    main_row.set_vexpand(true);
    let prev_btn = gtk4::Button::from_icon_name("go-previous-symbolic");
    prev_btn.set_valign(Align::Center);
    let next_btn = gtk4::Button::from_icon_name("go-next-symbolic");
    next_btn.set_valign(Align::Center);

    let picture = gtk4::Picture::new();
    picture.set_hexpand(true);
    picture.set_vexpand(true);
    picture.set_content_fit(gtk4::ContentFit::Contain);

    main_row.append(&prev_btn);
    main_row.append(&picture);
    main_row.append(&next_btn);
    body.append(&main_row);

    let strip_scroll = gtk4::ScrolledWindow::new();
    strip_scroll.set_policy(gtk4::PolicyType::Automatic, gtk4::PolicyType::Never);
    let strip_box = gtk4::Box::new(Orientation::Horizontal, 8);
    strip_scroll.set_child(Some(&strip_box));
    body.append(&strip_scroll);

    toolbar.set_content(Some(&body));
    dlg.set_content(Some(&toolbar));

    let show_idx = {
        let shots = shots.clone();
        let idx = idx.clone();
        let picture = picture.clone();
        let counter_lbl = counter_lbl.clone();
        let dlg = dlg.clone();
        let prev_btn = prev_btn.clone();
        let next_btn = next_btn.clone();
        let cache = cache.clone();
        move |new_idx: usize| {
            let clamped = new_idx.min(shots.len() - 1);
            *idx.borrow_mut() = clamped;
            let shot = &shots[clamped];
            dlg.set_title(Some(&shot.filename));
            counter_lbl.set_text(&format!("{} {} {}", clamped + 1, tr("із"), shots.len()));
            prev_btn.set_sensitive(clamped > 0);
            next_btn.set_sensitive(clamped + 1 < shots.len());
            if let Some(tex) = cache.borrow().get(&shot.path).cloned() {
                picture.set_paintable(Some(&tex));
            } else {
                let path_c = shot.path.clone();
                let pic_c = picture.clone();
                let cache_c = cache.clone();
                let expected_idx = clamped;
                let idx_c = idx.clone();
                glib::spawn_future_local(async move {
                    if let Some(tex) = load_texture_async(path_c.clone()).await {
                        cache_c.borrow_mut().insert(path_c, tex.clone());
                        if *idx_c.borrow() == expected_idx {
                            pic_c.set_paintable(Some(&tex));
                        }
                    }
                });
            }
        }
    };

    for (i, shot) in shots.iter().enumerate() {
        let thumb_btn = gtk4::Button::new();
        thumb_btn.add_css_class("flat");
        let pic = gtk4::Picture::new();
        pic.set_size_request(96, 54);
        pic.set_content_fit(gtk4::ContentFit::Cover);
        thumb_btn.set_child(Some(&pic));
        if let Some(tex) = cache.borrow().get(&shot.path).cloned() {
            pic.set_paintable(Some(&tex));
        } else {
            let path_c = shot.path.clone();
            let pic_c = pic.clone();
            let cache_c = cache.clone();
            glib::spawn_future_local(async move {
                if let Some(tex) = load_texture_async(path_c.clone()).await {
                    pic_c.set_paintable(Some(&tex));
                    cache_c.borrow_mut().insert(path_c, tex);
                }
            });
        }
        let show = show_idx.clone();
        thumb_btn.connect_clicked(move |_| show(i));
        strip_box.append(&thumb_btn);
    }

    {
        let show = show_idx.clone();
        let idx = idx.clone();
        prev_btn.connect_clicked(move |_| {
            let cur = *idx.borrow();
            if cur > 0 {
                show(cur - 1);
            }
        });
    }
    {
        let show = show_idx.clone();
        let idx = idx.clone();
        let len = shots.len();
        next_btn.connect_clicked(move |_| {
            let cur = *idx.borrow();
            if cur + 1 < len {
                show(cur + 1);
            }
        });
    }
    {
        let shots = shots.clone();
        let idx = idx.clone();
        let win_c = ctx.window.clone();
        open_ext_btn.connect_clicked(move |_| {
            let shot = &shots[*idx.borrow()];
            let uri = gio::File::for_path(&shot.path).uri();
            gtk4::UriLauncher::new(&uri).launch(Some(&win_c), gio::Cancellable::NONE, |_| {});
        });
    }

    let key_ctrl = gtk4::EventControllerKey::new();
    let show_k = show_idx.clone();
    let idx_k = idx.clone();
    let len_k = shots.len();
    let dlg_k = dlg.downgrade();
    key_ctrl.connect_key_pressed(move |_, key, _, _| {
        if key == gtk4::gdk::Key::Left {
            let cur = *idx_k.borrow();
            if cur > 0 {
                show_k(cur - 1);
            }
            return glib::Propagation::Stop;
        }
        if key == gtk4::gdk::Key::Right {
            let cur = *idx_k.borrow();
            if cur + 1 < len_k {
                show_k(cur + 1);
            }
            return glib::Propagation::Stop;
        }
        if key == gtk4::gdk::Key::Escape {
            if let Some(d) = dlg_k.upgrade() {
                d.close();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    dlg.add_controller(key_ctrl);

    show_idx(*idx.borrow());
    dlg.present();
}

fn file_icon_name(entry: &ProfileFileEntry) -> &'static str {
    if entry.kind == "directory" {
        return "folder-symbolic";
    }
    let ext = std::path::Path::new(&entry.name)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());
    match ext.as_deref() {
        Some("json" | "json5" | "toml" | "cfg" | "conf" | "properties" | "yml" | "yaml" | "ini") => {
            "text-x-script-symbolic"
        }
        Some("log" | "txt" | "md") => "text-x-generic-symbolic",
        Some("jar" | "zip" | "gz" | "tar" | "mrpack") => "package-x-generic-symbolic",
        Some("png" | "jpg" | "jpeg" | "webp" | "gif") => "image-x-generic-symbolic",
        _ => "application-x-generic-symbolic",
    }
}

fn format_file_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} {}", tr("Б"))
    } else if bytes < 1024 * 1024 {
        format!("{:.1} {}", bytes as f64 / 1024.0, tr("КБ"))
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} {}", bytes as f64 / (1024.0 * 1024.0), tr("МБ"))
    } else {
        format!("{:.2} {}", bytes as f64 / (1024.0 * 1024.0 * 1024.0), tr("ГБ"))
    }
}

/// Шлях для ярлика. В AppImage бінарник лежить у тимчасовій точці монтування,
/// тому ярлик має вказувати на сам файл AppImage.
fn launcher_executable() -> String {
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "gradient-linux".to_owned())
}

fn sanitize_desktop_value(s: &str) -> String {
    s.chars()
        .filter(|&c| c != '\r' && c != '\n' && c != '\0')
        .collect()
}

fn escape_desktop_exec_arg(arg: &str) -> String {
    let mut out = String::with_capacity(arg.len() + 8);
    for ch in arg.chars() {
        match ch {
            '\\' | '"' | '`' | '$' => {
                out.push('\\');
                out.push(ch);
            }
            '%' => out.push_str("%%"),
            _ => out.push(ch),
        }
    }
    out
}
