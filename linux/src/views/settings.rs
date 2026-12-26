use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::time::Duration;

use gtk4::{Align, Orientation, gdk, gio, glib};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use serde_json::json;

use crate::i18n::{current_language, set_language, set_saved_theme, tr, tr_args};
use crate::models::{JavaRuntime, LaunchSettings, PreferencesHooks, PreferencesValues, UpdateCheck};
use crate::updater::{UpdateOutcome, install_update};
use crate::views::whats_new::open_whats_new_window;
use crate::views::{AppContext, attach_escape_close, launch_web_url};

/// Автозбереження: чекає паузи у змінах і ніколи не веде двох збережень одночасно,
/// щоб старіші значення не записалися поверх новіших.
struct AutoSaver {
    save: Box<dyn Fn() -> Pin<Box<dyn Future<Output = ()>>>>,
    /// Поки значення не завантажено, зміни рядків — це заповнення форми, а не дії користувача.
    ready: Cell<bool>,
    dirty: Cell<bool>,
    busy: Cell<bool>,
    timer: Cell<Option<glib::SourceId>>,
}

impl AutoSaver {
    fn new<F: Future<Output = ()> + 'static>(save: impl Fn() -> F + 'static) -> Rc<Self> {
        Rc::new(Self {
            save: Box::new(move || Box::pin(save())),
            ready: Cell::new(false),
            dirty: Cell::new(false),
            busy: Cell::new(false),
            timer: Cell::new(None),
        })
    }

    fn schedule(self: &Rc<Self>) {
        if !self.ready.get() {
            return;
        }
        self.dirty.set(true);
        let this = self.clone();
        let timer = glib::timeout_add_local_once(Duration::from_millis(600), move || {
            this.timer.set(None);
            this.run();
        });
        if let Some(previous) = self.timer.replace(Some(timer)) {
            previous.remove();
        }
    }

    /// Зберігає одразу те, що ще чекає паузи: вікно закривається.
    fn flush(self: &Rc<Self>) {
        if let Some(timer) = self.timer.take() {
            timer.remove();
            self.run();
        }
    }

    fn run(self: &Rc<Self>) {
        if self.busy.replace(true) {
            return;
        }
        let this = self.clone();
        glib::spawn_future_local(async move {
            while this.dirty.replace(false) {
                (this.save)().await;
            }
            this.busy.set(false);
        });
    }
}

fn autosave_note() -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .use_markup(false)
        .title(tr("Зміни зберігаються автоматично."))
        .build();
    row.add_css_class("dim-label");
    row
}

pub fn open_settings_window(ctx: &AppContext) {
    let win = adw::PreferencesWindow::builder()
        .transient_for(&ctx.window)
        .modal(true)
        .title(&tr("Налаштування"))
        .default_width(660)
        .default_height(560)
        .build();
    attach_escape_close(&win);
    ctx.toast_window.set(Some(&win));

    // 1. General page
    let general_page = adw::PreferencesPage::builder()
        .title(&tr("Загальні"))
        .icon_name("preferences-system-symbolic")
        .build();

    let appearance_group = adw::PreferencesGroup::builder()
        .title(&tr("Зовнішній вигляд"))
        .build();

    let theme_model = gtk4::StringList::new(&[&tr("Системна"), &tr("Світла"), &tr("Темна")]);
    let theme_row = adw::ComboRow::builder()
        .title(&tr("Тема оформлення"))
        .model(&theme_model)
        .build();
    let style_mgr = adw::StyleManager::default();
    let current_scheme = match style_mgr.color_scheme() {
        adw::ColorScheme::ForceLight => 1,
        adw::ColorScheme::ForceDark => 2,
        _ => 0,
    };
    theme_row.set_selected(current_scheme);
    theme_row.connect_selected_notify(|row| {
        let (scheme, key) = match row.selected() {
            1 => (adw::ColorScheme::ForceLight, "light"),
            2 => (adw::ColorScheme::ForceDark, "dark"),
            _ => (adw::ColorScheme::Default, "system"),
        };
        set_saved_theme(key);
        adw::StyleManager::default().set_color_scheme(scheme);
    });
    appearance_group.add(&theme_row);

    let lang_model = gtk4::StringList::new(&["Українська", "English"]);
    let lang_row = adw::ComboRow::builder()
        .title(&tr("Мова інтерфейсу"))
        .subtitle(&tr("Застосовується миттєво"))
        .model(&lang_model)
        .build();
    lang_row.set_selected(if current_language() == "en" { 1 } else { 0 });
    let ctx_lang = ctx.clone();
    let win_weak = win.downgrade();
    lang_row.connect_selected_notify(move |row| {
        let next = if row.selected() == 1 { "en" } else { "uk" };
        if next == current_language() {
            return;
        }
        set_language(next);
        if let Some(w) = win_weak.upgrade() {
            w.close();
        }
        ctx_lang.reload_language();
    });
    appearance_group.add(&lang_row);

    let discord_row = adw::SwitchRow::builder()
        .title("Discord Rich Presence")
        .subtitle(&tr("Показувати активний профіль у Discord"))
        .build();
    let ctx_discord = ctx.clone();
    discord_row.connect_active_notify(move |row| {
        let ctx = ctx_discord.clone();
        let enabled = row.is_active();
        glib::spawn_future_local(async move {
            if let Err(err) = ctx
                .core
                .call::<serde_json::Value>(json!({
                    "method": "set_discord_presence",
                    "enabled": enabled
                }))
                .await
            {
                ctx.show_error(&err);
            }
        });
    });
    appearance_group.add(&discord_row);
    general_page.add(&appearance_group);

    let updates_group = adw::PreferencesGroup::builder()
        .title(&tr("Про програму"))
        .build();
    let about_expander = adw::ExpanderRow::builder()
        .title("Gradient Launcher")
        .subtitle("Gradient Native")
        .build();
    about_expander.add_prefix(&gtk4::Image::from_icon_name("applications-games-symbolic"));
    let version_lbl = gtk4::Label::new(Some(&format!("{} {}", tr("Версія"), env!("CARGO_PKG_VERSION"))));
    version_lbl.add_css_class("caption");
    version_lbl.add_css_class("muted-label");
    version_lbl.set_valign(Align::Center);
    about_expander.add_suffix(&version_lbl);

    let update_row = adw::ActionRow::builder()
        .use_markup(false)
        .title(tr("Перевірити оновлення Gradient"))
        .build();
    let check_btn = gtk4::Button::with_label(&tr("Перевірити"));
    check_btn.set_valign(Align::Center);
    let ctx_upd = ctx.clone();
    let version_lbl_c = version_lbl.clone();
    check_btn.connect_clicked(move |btn| {
        btn.set_sensitive(false);
        let ctx = ctx_upd.clone();
        let btn = btn.clone();
        let v_lbl = version_lbl_c.clone();
        glib::spawn_future_local(async move {
            match ctx
                .core
                .call::<UpdateCheck>(json!({ "method": "check_update" }))
                .await
            {
                Ok(check) => {
                    v_lbl.set_text(&tr_args("Версія {0}", &[&check.installed]));
                    if let Some(avail) = check.available {
                        ctx.show_toast(&tr_args("Завантаження оновлення {0}...", &[&avail.version]));
                        match install_update(&ctx.core, &avail.download_url).await {
                            Ok(UpdateOutcome::Restarting) => {
                                ctx.show_toast(&tr("Оновлення встановлено, перезапуск..."));
                                ctx.window.close();
                            }
                            Ok(UpdateOutcome::OpenInBrowser(url)) => {
                                if let Err(err) = launch_web_url(&ctx.window, &url) {
                                    ctx.show_error(&err);
                                }
                            }
                            Err(err) => ctx.show_error(&err),
                        }
                    } else {
                        ctx.show_toast(&tr("Ви використовуєте останню версію."));
                    }
                }
                Err(err) => ctx.show_error(&err),
            }
            btn.set_sensitive(true);
        });
    });
    update_row.add_suffix(&check_btn);
    about_expander.add_row(&update_row);

    let wn_row = adw::ActionRow::builder()
        .use_markup(false)
        .title(tr("Що нового"))
        .activatable(true)
        .build();
    let ctx_wn = ctx.clone();
    wn_row.connect_activated(move |_| open_whats_new_window(&ctx_wn));
    about_expander.add_row(&wn_row);

    let repo_row = adw::ActionRow::builder()
        .use_markup(false)
        .title(&tr("Репозиторій GitHub"))
        .activatable(true)
        .build();
    let ctx_repo = ctx.clone();
    repo_row.connect_activated(move |_| {
        if let Err(err) = launch_web_url(&ctx_repo.window, "https://github.com/xlanyleeet/gradient-launcher") {
            ctx_repo.show_error(&err);
        }
    });
    about_expander.add_row(&repo_row);

    updates_group.add(&about_expander);
    general_page.add(&updates_group);

    let projects_group = adw::PreferencesGroup::builder()
        .title(tr("Інші проєкти"))
        .build();

    let make_project_icon = |bytes: &'static [u8]| -> Option<gtk4::Image> {
        let glib_bytes = glib::Bytes::from_static(bytes);
        let tex = gdk::Texture::from_bytes(&glib_bytes).ok()?;
        let img = gtk4::Image::from_paintable(Some(&tex));
        img.set_pixel_size(28);
        Some(img)
    };

    let mc_row = adw::ActionRow::builder()
        .use_markup(false)
        .title("gradient-mc")
        .subtitle(tr("Сервер мініігор · gg.gradient-mc.com"))
        .build();
    if let Some(icon) = make_project_icon(include_bytes!("../../resources/GradientMC.png")) {
        mc_row.add_prefix(&icon);
    }
    let copy_ip_btn = gtk4::Button::with_label(&tr("Копіювати IP"));
    copy_ip_btn.set_valign(Align::Center);
    let ctx_ip = ctx.clone();
    copy_ip_btn.connect_clicked(move |_| {
        if let Some(display) = gdk::Display::default() {
            display.clipboard().set_text("gg.gradient-mc.com");
            ctx_ip.show_toast(&tr("Адресу сервера скопійовано: gg.gradient-mc.com"));
        }
    });
    mc_row.add_suffix(&copy_ip_btn);
    let mc_site_btn = gtk4::Button::with_label(&tr("Сайт"));
    mc_site_btn.set_valign(Align::Center);
    let ctx_mc = ctx.clone();
    mc_site_btn.connect_clicked(move |_| {
        if let Err(err) = launch_web_url(&ctx_mc.window, "https://gradient-mc.com/") {
            ctx_mc.show_error(&err);
        }
    });
    mc_row.add_suffix(&mc_site_btn);
    projects_group.add(&mc_row);

    let mon_row = adw::ActionRow::builder()
        .use_markup(false)
        .title("Gradient Monitoring")
        .subtitle(&tr("Моніторинг майнкрафт проєктів"))
        .activatable(true)
        .build();
    if let Some(icon) = make_project_icon(include_bytes!("../../resources/GradientMonitoring.png")) {
        mon_row.add_prefix(&icon);
    }
    let mon_btn = gtk4::Button::with_label(&tr("Відкрити"));
    mon_btn.set_valign(Align::Center);
    let ctx_mon = ctx.clone();
    let open_mon = move || {
        if let Err(err) = launch_web_url(&ctx_mon.window, "https://monitoring.gradient-mc.com/") {
            ctx_mon.show_error(&err);
        }
    };
    let open_mon_btn = open_mon.clone();
    mon_btn.connect_clicked(move |_| open_mon_btn());
    mon_row.connect_activated(move |_| open_mon());
    mon_row.add_suffix(&mon_btn);
    projects_group.add(&mon_row);

    general_page.add(&projects_group);
    win.add(&general_page);

    // 2. Launch & Java page
    let launch_page = adw::PreferencesPage::builder()
        .title(tr("Запуск та Java"))
        .icon_name("utilities-terminal-symbolic")
        .build();

    let launch_group = adw::PreferencesGroup::builder()
        .title(tr("Параметри Minecraft за замовчуванням"))
        .build();

    let mem_row = adw::SpinRow::with_range(512.0, 65536.0, 256.0);
    mem_row.set_title(&tr("Максимум пам’яті (МіБ)"));
    launch_group.add(&mem_row);

    let width_row = adw::SpinRow::with_range(320.0, 7680.0, 10.0);
    width_row.set_title(&tr("Ширина вікна"));
    launch_group.add(&width_row);

    let height_row = adw::SpinRow::with_range(240.0, 4320.0, 10.0);
    height_row.set_title(&tr("Висота вікна"));
    launch_group.add(&height_row);

    let fullscreen_row = adw::SwitchRow::builder()
        .title(tr("Повноекранний режим"))
        .build();
    launch_group.add(&fullscreen_row);

    let args_row = adw::EntryRow::builder()
        .title(tr("Додаткові аргументи JVM"))
        .build();
    launch_group.add(&args_row);

    launch_group.add(&autosave_note());
    launch_page.add(&launch_group);

    let java_group = adw::PreferencesGroup::builder()
        .title(tr("Інсталяції Java"))
        .description(tr("Автоматичний пошук або завантаження Java 8, 17, 21 або 25."))
        .build();

    let java_actions = gtk4::Box::new(Orientation::Horizontal, 8);
    let detect_btn = gtk4::Button::with_label(&tr("Знайти Java"));
    let dl17_btn = gtk4::Button::with_label(&tr("Завантажити Java 17"));
    let dl21_btn = gtk4::Button::with_label(&tr("Завантажити Java 21"));
    java_actions.append(&detect_btn);
    java_actions.append(&dl17_btn);
    java_actions.append(&dl21_btn);
    java_group.set_header_suffix(Some(&java_actions));

    let java_list_row = adw::ActionRow::builder()
        .use_markup(false)
        .title(tr("Завантаження списку Java..."))
        .build();
    java_group.add(&java_list_row);
    launch_page.add(&java_group);
    win.add(&launch_page);

    // 3. Advanced & Storage page
    let adv_page = adw::PreferencesPage::builder()
        .title(&tr("Розширені"))
        .icon_name("drive-harddisk-symbolic")
        .build();

    let ui_prefs_group = adw::PreferencesGroup::builder()
        .title(&tr("Інтерфейс та бібліотека"))
        .build();
    let compact_cards_row = adw::SwitchRow::builder()
        .title(&tr("Компактні картки профілів"))
        .build();
    let show_play_time_row = adw::SwitchRow::builder()
        .title(&tr("Показувати час у грі"))
        .build();
    let show_jump_in_row = adw::SwitchRow::builder()
        .title(&tr("Показувати «Швидкий перехід»"))
        .build();
    let hide_installed_row = adw::SwitchRow::builder()
        .title(&tr("Приховувати встановлені модпаки в каталозі"))
        .build();
    let show_worlds_tab_row = adw::SwitchRow::builder()
        .title(&tr("Показувати вкладку «Світи»"))
        .build();
    let show_files_tab_row = adw::SwitchRow::builder()
        .title(&tr("Показувати вкладку «Файли»"))
        .build();
    let show_shots_tab_row = adw::SwitchRow::builder()
        .title(&tr("Показувати вкладку «Скриншоти»"))
        .build();
    let show_skin_sidebar_row = adw::SwitchRow::builder()
        .title(&tr("Показувати скін у бічному меню"))
        .build();
    for w in [
        compact_cards_row.upcast_ref::<gtk4::Widget>(),
        show_play_time_row.upcast_ref(),
        show_jump_in_row.upcast_ref(),
        hide_installed_row.upcast_ref(),
        show_worlds_tab_row.upcast_ref(),
        show_files_tab_row.upcast_ref(),
        show_shots_tab_row.upcast_ref(),
        show_skin_sidebar_row.upcast_ref(),
    ] {
        ui_prefs_group.add(w);
    }
    adv_page.add(&ui_prefs_group);

    let behavior_group = adw::PreferencesGroup::builder()
        .title(&tr("Поведінка та ліміти"))
        .build();
    let hide_on_start_row = adw::SwitchRow::builder()
        .title(&tr("Приховувати активність при запуску гри"))
        .build();
    let refocus_on_close_row = adw::SwitchRow::builder()
        .title(&tr("Повертати фокус після закриття гри"))
        .build();
    let warn_unknown_row = adw::SwitchRow::builder()
        .title(&tr("Попереджати про невідомі модпаки"))
        .build();
    let always_copy_details_row = adw::SwitchRow::builder()
        .title(&tr("Завжди показувати деталі копіювання"))
        .build();
    let downloads_row = adw::SpinRow::with_range(1.0, 32.0, 1.0);
    downloads_row.set_title(&tr("Одночасні завантаження"));
    let writes_row = adw::SpinRow::with_range(1.0, 32.0, 1.0);
    writes_row.set_title(&tr("Одночасні записи файлів"));
    let hook_pre_row = adw::EntryRow::builder().title(&tr("Команда перед запуском")).build();
    let hook_wrap_row = adw::EntryRow::builder().title(&tr("Команда-обгортка (wrapper)")).build();
    let hook_post_row = adw::EntryRow::builder().title(&tr("Команда після виходу")).build();
    let pref_note = autosave_note();

    for w in [
        hide_on_start_row.upcast_ref::<gtk4::Widget>(),
        refocus_on_close_row.upcast_ref(),
        warn_unknown_row.upcast_ref(),
        always_copy_details_row.upcast_ref(),
        downloads_row.upcast_ref(),
        writes_row.upcast_ref(),
        hook_pre_row.upcast_ref(),
        hook_wrap_row.upcast_ref(),
        hook_post_row.upcast_ref(),
        pref_note.upcast_ref(),
    ] {
        behavior_group.add(w);
    }
    adv_page.add(&behavior_group);

    let storage_group = adw::PreferencesGroup::builder()
        .title(tr("Сховище й діагностика"))
        .build();
    let clear_cache_row = adw::ActionRow::builder()
        .use_markup(false)
        .title(tr("Очистити кеш метаданих"))
        .build();
    let clear_cache_btn = gtk4::Button::with_label(&tr("Очистити"));
    clear_cache_btn.set_valign(Align::Center);
    clear_cache_row.add_suffix(&clear_cache_btn);
    storage_group.add(&clear_cache_row);

    let export_diag_row = adw::ActionRow::builder()
        .use_markup(false)
        .title(tr("Експортувати діагностичний архів"))
        .build();
    let export_diag_btn = gtk4::Button::with_label(&tr("Експортувати"));
    export_diag_btn.set_valign(Align::Center);
    export_diag_row.add_suffix(&export_diag_btn);
    storage_group.add(&export_diag_row);
    adv_page.add(&storage_group);
    win.add(&adv_page);

    // Save launch settings
    let launch_saver = {
        let ctx = ctx.clone();
        let mem_row = mem_row.clone();
        let width_row = width_row.clone();
        let height_row = height_row.clone();
        let fullscreen_row = fullscreen_row.clone();
        let args_row = args_row.clone();
        AutoSaver::new(move || {
            let ctx = ctx.clone();
            let args: Vec<String> = args_row
                .text()
                .split_whitespace()
                .map(str::to_owned)
                .collect();
            let payload = json!({
                "method": "save_launch_settings",
                "values": {
                    "memory_mib": mem_row.value() as u32,
                    "fullscreen": fullscreen_row.is_active(),
                    "width": width_row.value() as u16,
                    "height": height_row.value() as u16,
                    "arguments": args,
                }
            });
            async move {
                if let Err(err) = ctx.core.call::<serde_json::Value>(payload).await {
                    ctx.show_error(&err);
                }
            }
        })
    };
    for row in [&mem_row, &width_row, &height_row] {
        let saver = launch_saver.clone();
        row.connect_value_notify(move |_| saver.schedule());
    }
    {
        let saver = launch_saver.clone();
        fullscreen_row.connect_active_notify(move |_| saver.schedule());
        let saver = launch_saver.clone();
        args_row.connect_changed(move |_| saver.schedule());
    }

    // Load initial launch settings
    launch_group.set_sensitive(false); // доки не відомі поточні значення, зберігати нічого
    {
        let launch_saver = launch_saver.clone();
        let ctx = ctx.clone();
        let mem_row = mem_row.clone();
        let width_row = width_row.clone();
        let height_row = height_row.clone();
        let fullscreen_row = fullscreen_row.clone();
        let args_row = args_row.clone();
        let discord_row = discord_row.clone();
        let launch_group = launch_group.clone();
        glib::spawn_future_local(async move {
            let settings = match ctx
                .core
                .call::<LaunchSettings>(json!({ "method": "launch_settings" }))
                .await
            {
                Ok(settings) => settings,
                Err(err) => {
                    ctx.show_error(&err);
                    return;
                }
            };
            mem_row.set_value(settings.memory_mib as f64);
            width_row.set_value(settings.width as f64);
            height_row.set_value(settings.height as f64);
            fullscreen_row.set_active(settings.fullscreen);
            args_row.set_text(&settings.arguments.join(" "));
            launch_saver.ready.set(true);
            launch_group.set_sensitive(true);
            if let Some(rpc) = settings.discord_rpc {
                discord_row.set_active(rpc);
            }
            if let (Some(sys), Some(rec)) =
                (settings.system_memory_mib, settings.recommended_memory_mib)
            {
                launch_group.set_description(Some(&tr_args("ОЗП системи: {0} МіБ · Рекомендовано: {1} МіБ", &[&sys, &rec])));
            }
        });
    }

    // Load preferences
    let loaded_prefs: Rc<RefCell<Option<PreferencesValues>>> = Rc::new(RefCell::new(None));
    let pref_saver = {
        let ctx = ctx.clone();
        let loaded_prefs = loaded_prefs.clone();
        let compact_cards_row = compact_cards_row.clone();
        let show_play_time_row = show_play_time_row.clone();
        let show_jump_in_row = show_jump_in_row.clone();
        let hide_installed_row = hide_installed_row.clone();
        let show_worlds_tab_row = show_worlds_tab_row.clone();
        let show_files_tab_row = show_files_tab_row.clone();
        let show_shots_tab_row = show_shots_tab_row.clone();
        let show_skin_sidebar_row = show_skin_sidebar_row.clone();
        let hide_on_start_row = hide_on_start_row.clone();
        let refocus_on_close_row = refocus_on_close_row.clone();
        let warn_unknown_row = warn_unknown_row.clone();
        let always_copy_details_row = always_copy_details_row.clone();
        let downloads_row = downloads_row.clone();
        let writes_row = writes_row.clone();
        let hook_pre_row = hook_pre_row.clone();
        let hook_wrap_row = hook_wrap_row.clone();
        let hook_post_row = hook_post_row.clone();
        AutoSaver::new(move || {
            let ctx = ctx.clone();
            let loaded_prefs = loaded_prefs.clone();
            // Без завантажених значень збереження затерло б їх стандартними.
            let next = loaded_prefs.borrow().clone().map(|mut prefs| {
                prefs.compact_instance_cards = compact_cards_row.is_active();
                prefs.show_play_time = show_play_time_row.is_active();
                prefs.show_jump_in = show_jump_in_row.is_active();
                prefs.hide_installed_modpacks = hide_installed_row.is_active();
                prefs.show_worlds_tab_in_instances = show_worlds_tab_row.is_active();
                prefs.show_files_tab_in_instances = show_files_tab_row.is_active();
                prefs.show_screenshots_tab_in_instances = show_shots_tab_row.is_active();
                prefs.show_skin_selector_in_sidebar = show_skin_sidebar_row.is_active();
                prefs.hide_on_process_start = hide_on_start_row.is_active();
                prefs.refocus_on_game_close = refocus_on_close_row.is_active();
                prefs.warn_on_unknown_modpacks = warn_unknown_row.is_active();
                prefs.always_show_copy_details = always_copy_details_row.is_active();
                prefs.max_concurrent_downloads = downloads_row.value() as usize;
                prefs.max_concurrent_writes = writes_row.value() as usize;
                let opt_str = |s: String| {
                    let t = s.trim().to_owned();
                    if t.is_empty() { None } else { Some(t) }
                };
                prefs.hooks = PreferencesHooks {
                    pre_launch: opt_str(hook_pre_row.text().to_string()),
                    wrapper: opt_str(hook_wrap_row.text().to_string()),
                    post_exit: opt_str(hook_post_row.text().to_string()),
                };
                prefs
            });
            async move {
                let Some(prefs) = next else { return };
                match ctx
                    .core
                    .call::<serde_json::Value>(json!({
                        "method": "preferences",
                        "request": { "action": "save", "values": prefs }
                    }))
                    .await
                {
                    Ok(_) => {
                        *loaded_prefs.borrow_mut() = Some(prefs.clone());
                        ctx.apply_preferences(prefs);
                    }
                    Err(err) => ctx.show_error(&err),
                }
            }
        })
    };
    for row in [
        &compact_cards_row,
        &show_play_time_row,
        &show_jump_in_row,
        &hide_installed_row,
        &show_worlds_tab_row,
        &show_files_tab_row,
        &show_shots_tab_row,
        &show_skin_sidebar_row,
        &hide_on_start_row,
        &refocus_on_close_row,
        &warn_unknown_row,
        &always_copy_details_row,
    ] {
        let saver = pref_saver.clone();
        row.connect_active_notify(move |_| saver.schedule());
    }
    for row in [&downloads_row, &writes_row] {
        let saver = pref_saver.clone();
        row.connect_value_notify(move |_| saver.schedule());
    }
    for row in [&hook_pre_row, &hook_wrap_row, &hook_post_row] {
        let saver = pref_saver.clone();
        row.connect_changed(move |_| saver.schedule());
    }
    {
        let launch_saver = launch_saver.clone();
        let pref_saver = pref_saver.clone();
        let spins = [&mem_row, &width_row, &height_row, &downloads_row, &writes_row].map(Clone::clone);
        win.connect_close_request(move |_| {
            // Щойно введене з клавіатури число рядок приймає лише після втрати фокуса.
            for row in &spins {
                row.update();
            }
            launch_saver.flush();
            pref_saver.flush();
            glib::Propagation::Proceed
        });
    }
    ui_prefs_group.set_sensitive(false);
    behavior_group.set_sensitive(false);
    {
        let pref_saver = pref_saver.clone();
        let ui_prefs_group = ui_prefs_group.clone();
        let behavior_group = behavior_group.clone();
        let ctx = ctx.clone();
        let compact_cards_row = compact_cards_row.clone();
        let show_play_time_row = show_play_time_row.clone();
        let show_jump_in_row = show_jump_in_row.clone();
        let hide_installed_row = hide_installed_row.clone();
        let show_worlds_tab_row = show_worlds_tab_row.clone();
        let show_files_tab_row = show_files_tab_row.clone();
        let show_shots_tab_row = show_shots_tab_row.clone();
        let show_skin_sidebar_row = show_skin_sidebar_row.clone();
        let hide_on_start_row = hide_on_start_row.clone();
        let refocus_on_close_row = refocus_on_close_row.clone();
        let warn_unknown_row = warn_unknown_row.clone();
        let always_copy_details_row = always_copy_details_row.clone();
        let downloads_row = downloads_row.clone();
        let writes_row = writes_row.clone();
        let hook_pre_row = hook_pre_row.clone();
        let hook_wrap_row = hook_wrap_row.clone();
        let hook_post_row = hook_post_row.clone();
        let loaded_prefs = loaded_prefs.clone();
        glib::spawn_future_local(async move {
            let loaded = ctx
                .core
                .call::<PreferencesValues>(json!({
                    "method": "preferences",
                    "request": { "action": "read" }
                }))
                .await;
            match loaded {
                Err(err) => ctx.show_error(&err),
                Ok(p) => {
                    compact_cards_row.set_active(p.compact_instance_cards);
                    show_play_time_row.set_active(p.show_play_time);
                    show_jump_in_row.set_active(p.show_jump_in);
                    hide_installed_row.set_active(p.hide_installed_modpacks);
                    show_worlds_tab_row.set_active(p.show_worlds_tab_in_instances);
                    show_files_tab_row.set_active(p.show_files_tab_in_instances);
                    show_shots_tab_row.set_active(p.show_screenshots_tab_in_instances);
                    show_skin_sidebar_row.set_active(p.show_skin_selector_in_sidebar);
                    hide_on_start_row.set_active(p.hide_on_process_start);
                    refocus_on_close_row.set_active(p.refocus_on_game_close);
                    warn_unknown_row.set_active(p.warn_on_unknown_modpacks);
                    always_copy_details_row.set_active(p.always_show_copy_details);
                    downloads_row.set_value(p.max_concurrent_downloads as f64);
                    writes_row.set_value(p.max_concurrent_writes.max(1) as f64);
                    hook_pre_row.set_text(p.hooks.pre_launch.as_deref().unwrap_or(""));
                    hook_wrap_row.set_text(p.hooks.wrapper.as_deref().unwrap_or(""));
                    hook_post_row.set_text(p.hooks.post_exit.as_deref().unwrap_or(""));
                    *loaded_prefs.borrow_mut() = Some(p);
                    pref_saver.ready.set(true);
                    ui_prefs_group.set_sensitive(true);
                    behavior_group.set_sensitive(true);
                }
            }
        });
    }

    // Clear cache & export diagnostics
    {
        let ctx = ctx.clone();
        clear_cache_btn.connect_clicked(move |_| {
            let ctx = ctx.clone();
            glib::spawn_future_local(async move {
                match ctx
                    .core
                    .call::<serde_json::Value>(json!({
                        "method": "preferences",
                        "request": { "action": "clear_cache" }
                    }))
                    .await
                {
                    Ok(_) => ctx.show_toast(&tr("Кеш очищено.")),
                    Err(err) => ctx.show_error(&err),
                }
            });
        });
    }
    {
        let ctx = ctx.clone();
        export_diag_btn.connect_clicked(move |_| {
            let dlg = gtk4::FileDialog::builder()
                .title(tr("Експортувати діагностику"))
                .initial_name("gradient-diagnostics.zip")
                .build();
            let ctx_s = ctx.clone();
            dlg.save(Some(&ctx.window), gio::Cancellable::NONE, move |res| {
                if let Ok(file) = res {
                    if let Some(path) = file.path() {
                        let ctx = ctx_s.clone();
                        glib::spawn_future_local(async move {
                            match ctx
                                .core
                                .call::<serde_json::Value>(json!({
                                    "method": "preferences",
                                    "request": { "action": "export_debug", "path": path }
                                }))
                                .await
                            {
                                Ok(_) => ctx.show_toast(&tr("Діагностику експортовано.")),
                                Err(err) => ctx.show_error(&err),
                            }
                        });
                    }
                }
            });
        });
    }

    // Load Java runtimes
    let reload_java_list = {
        let ctx = ctx.clone();
        let java_list_row = java_list_row.clone();
        move || {
            let ctx = ctx.clone();
            let java_list_row = java_list_row.clone();
            glib::spawn_future_local(async move {
                match ctx
                    .core
                    .call::<Vec<JavaRuntime>>(json!({ "method": "java_runtimes" }))
                    .await
                {
                    Ok(runtimes) if !runtimes.is_empty() => {
                        let summary: Vec<_> = runtimes
                            .iter()
                            .map(|j| format!("Java {} — {}", j.parsed_version, j.path))
                            .collect();
                        java_list_row.set_title(&tr("Збережені інсталяції Java"));
                        java_list_row.set_subtitle(&summary.join("\n"));
                    }
                    Ok(_) => {
                        java_list_row.set_title(&tr("Інсталяції Java не налаштовані"));
                        java_list_row.set_subtitle(&tr("Натисніть «Завантажити Java 21» або «Знайти Java»."));
                    }
                    Err(err) => {
                        java_list_row.set_title(&tr("Помилка читання Java"));
                        java_list_row.set_subtitle(&err);
                    }
                }
            });
        }
    };
    reload_java_list();

    // Java actions
    {
        let ctx = ctx.clone();
        let java_list_row = java_list_row.clone();
        detect_btn.connect_clicked(move |btn| {
            btn.set_sensitive(false);
            let ctx = ctx.clone();
            let java_list_row = java_list_row.clone();
            let btn = btn.clone();
            glib::spawn_future_local(async move {
                let mut found: Vec<JavaRuntime> = Vec::new();
                let mut seen_paths = std::collections::HashSet::new();
                let mut last_err: Option<String> = None;
                for major in ["8", "17", "21", "25"] {
                    match ctx
                        .core
                        .call::<Vec<JavaRuntime>>(json!({ "method": "detect_java", "major": major }))
                        .await
                    {
                        Ok(list) => {
                            for j in list {
                                if seen_paths.insert(j.path.clone()) {
                                    found.push(j);
                                }
                            }
                        }
                        Err(err) => last_err = Some(err),
                    }
                }
                if found.is_empty() {
                    if let Some(err) = last_err {
                        ctx.show_error(&err);
                    } else {
                        ctx.show_toast(&tr("Інсталяції Java не знайдено в системі."));
                    }
                } else {
                    let lines: Vec<_> = found
                        .iter()
                        .map(|j| format!("Java {} — {}", j.parsed_version, j.path))
                        .collect();
                    java_list_row.set_title(&tr("Знайдені інсталяції Java"));
                    java_list_row.set_subtitle(&lines.join("\n"));
                    ctx.show_toast(&format!("{} {}", tr("Знайдено інсталяцій:"), found.len()));
                }
                btn.set_sensitive(true);
            });
        });
    }

    for (btn, major) in [(dl17_btn, "17"), (dl21_btn, "21")] {
        let ctx = ctx.clone();
        let reload_java = reload_java_list.clone();
        btn.connect_clicked(move |b| {
            b.set_sensitive(false);
            let ctx = ctx.clone();
            let b = b.clone();
            let major = major.to_owned();
            let reload_java = reload_java.clone();
            glib::spawn_future_local(async move {
                ctx.show_toast(&format!("{} Java {major}...", tr("Завантаження")));
                match ctx
                    .core
                    .call::<serde_json::Value>(json!({
                        "method": "download_java_runtime",
                        "major": major
                    }))
                    .await
                {
                    Ok(_) => {
                        ctx.show_toast(&format!("Java {major} {}.", tr("успішно встановлено")));
                        reload_java();
                    }
                    Err(err) => ctx.show_error(&err),
                }
                b.set_sensitive(true);
            });
        });
    }

    win.present();
}
