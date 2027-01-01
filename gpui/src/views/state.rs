//! Стан вікна й обмін із ядром. Усі запити виконуються поза потоком інтерфейсу.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use uuid::Uuid;

use super::about::About;
use super::account::Login;
use super::create::NewBuild;
use super::discover::Discover;
use super::import::Import;
use super::installed::Installed;
use super::logs::Logs;
use super::settings::Settings;
use super::skins::Skins;
use super::viewer::Viewer;
use crate::art::Art;
use crate::core_client::{CoreClient, background};
use crate::models::{
    Account, ContentItem, CoreEvent, InstallJob, Profile, ProfileSize, Screenshot, UpdateAllResult,
    World,
};
use crate::pictures::{self, Pictures};
use crate::{diagnostics, text};

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Home,
    Mods,
    Project,
    Skins,
    Screenshots,
    Settings,
    NewBuild,
    Import,
    Options,
    Logs,
    Account,
}

impl Page {
    pub fn label(self) -> &'static str {
        match self {
            Page::Home => "Головна",
            Page::Mods => "Моди",
            Page::Project => "Проєкт",
            Page::Skins => "Скіни",
            Page::Screenshots => "Знімки",
            Page::Settings => "Налаштування",
            Page::NewBuild => "Нова збірка",
            Page::Import => "Імпорт",
            Page::Options => "Параметри збірки",
            Page::Logs => "Логи",
            Page::Account => "Акаунт",
        }
    }
}

pub enum Library {
    Loading,
    Failed(String),
    Ready(Vec<Profile>),
}

/// Відповіді ядра про одну збірку. `None` означає, що відповіді ще немає.
#[derive(Default)]
pub struct Details {
    pub content: Option<Result<Vec<ContentItem>, String>>,
    pub worlds: Option<Result<Vec<World>, String>>,
    pub size: Option<u64>,
    pub screenshots: Option<Result<Vec<Screenshot>, String>>,
    waiting: usize,
    stale: bool,
}

impl Details {
    pub fn items(&self) -> &[ContentItem] {
        match &self.content {
            Some(Ok(items)) => items,
            _ => &[],
        }
    }

    pub fn updates(&self) -> impl Iterator<Item = &ContentItem> {
        self.items().iter().filter(|item| item.can_update())
    }
}

#[derive(Clone)]
pub enum Retry {
    Job(Uuid),
    Reload,
}

pub struct Notice {
    pub text: SharedString,
    pub detail: Option<SharedString>,
    pub retry: Option<Retry>,
}

#[derive(Default)]
struct Refresh {
    busy: bool,
    stale: bool,
}

pub struct Launcher {
    pub core: CoreClient,
    pub page: Page,
    pub library: Library,
    refresh: Refresh,
    selected: Option<String>,
    details: HashMap<String, Details>,
    /// Від найстарішого до найновішого, як їх віддає ядро.
    jobs: Vec<InstallJob>,
    /// Збірки, для яких «Грати» вже натиснуто, а гра ще не запустилася.
    launching: HashSet<String>,
    stopping: HashSet<String>,
    /// Файли, які зараз оновлюються: збірка та шлях.
    updating: HashSet<(String, String)>,
    updating_all: HashSet<String>,
    pub expanded_worlds: bool,
    pub accounts: Vec<Account>,
    pub avatar: Option<Arc<Image>>,
    pub login: Login,
    /// Номер спроби: відповіді на скасований вхід нічого не змінюють.
    pub login_attempt: u64,
    pub login_input: Entity<InputState>,
    /// Скільки знаків було в полі: вставлення видно зі стрибка довжини.
    pub login_typed: usize,
    /// Акаунт, який просять прибрати: чекаємо підтвердження.
    pub removing_account: Option<uuid::Uuid>,
    /// Ім'я для локального акаунта.
    pub offline_input: Entity<InputState>,
    pub new_build: NewBuild,
    pub name_input: Entity<InputState>,
    pub discover: Discover,
    pub installed: Installed,
    pub logs: Logs,
    pub settings: Settings,
    pub skins: Skins,
    pub import: Import,
    pub about: About,
    pub pictures: Pictures,
    pub viewer: Option<Viewer>,
    /// Відкритий випадний список.
    pub open_menu: Option<&'static str>,
    pub notice: Option<Notice>,
    pub art: Art,
    pub look: usize,
    /// Попередня тема: її видно, поки проступає нова.
    pub previous_look: usize,
    pub focus: FocusHandle,
    pub(super) window: AnyWindowHandle,
    pub view_size: Size<Pixels>,
    /// Скільки натискань уже потрапило в журнал.
    pub noted_clicks: u8,
    _subscriptions: [Subscription; 4],
}

impl Launcher {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Наприклад, Виживання"));
        let login_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://login.live.com/oauth20_desktop.srf?code=…")
        });
        let offline_input = cx.new(|cx| InputState::new(window, cx).placeholder("Ім’я гравця"));
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Пошук за назвою"));
        let installed_query =
            cx.new(|cx| InputState::new(window, cx).placeholder("Пошук у збірці"));
        cx.observe(&installed_query, |_, _, cx| cx.notify())
            .detach();
        let logs_query = cx.new(|cx| InputState::new(window, cx).placeholder("Пошук у лозі"));
        cx.subscribe(&logs_query, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.filter_log(cx);
            }
        })
        .detach();
        let settings = Settings::new(window, cx);
        for input in settings.inputs() {
            // Кнопка «Зберегти» залежить від того, що введено.
            cx.observe(input, |_, _, cx| cx.notify()).detach();
        }
        let subscriptions = [
            cx.subscribe(&query, |this, _, event, cx| match event {
                InputEvent::PressEnter { .. } => this.sync_catalogue(cx),
                InputEvent::Change => this.query_changed(cx),
                _ => {}
            }),
            cx.subscribe(&name_input, |this, _, event, cx| match event {
                InputEvent::PressEnter { .. } => this.create_build(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
            cx.subscribe(&offline_input, |this, _, event, cx| match event {
                InputEvent::PressEnter { .. } => this.add_offline_account(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
            cx.subscribe(&login_input, |this, _, event, cx| match event {
                InputEvent::PressEnter { .. } => this.finish_login(cx),
                InputEvent::Change => this.login_input_changed(cx),
                _ => {}
            }),
        ];

        let (core, events) = CoreClient::new();
        cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this
                    .update(cx, |this, cx| this.on_event(event, cx))
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();

        let mut this = Self {
            core,
            page: Page::Home,
            library: Library::Loading,
            refresh: Refresh::default(),
            selected: None,
            details: HashMap::new(),
            jobs: Vec::new(),
            launching: HashSet::new(),
            stopping: HashSet::new(),
            updating: HashSet::new(),
            updating_all: HashSet::new(),
            expanded_worlds: false,
            accounts: Vec::new(),
            avatar: None,
            login: Login::Idle,
            login_attempt: 0,
            login_input,
            login_typed: 0,
            new_build: NewBuild::default(),
            name_input,
            discover: Discover::new(query),
            installed: Installed::new(installed_query),
            logs: Logs::new(logs_query),
            settings,
            skins: Skins::default(),
            import: Import::default(),
            about: About::default(),
            offline_input,
            removing_account: None,
            pictures: Pictures::default(),
            viewer: None,
            open_menu: None,
            notice: None,
            art: Art::load(),
            look: 0,
            previous_look: 0,
            focus,
            window: window.window_handle(),
            view_size: Size::default(),
            noted_clicks: 0,
            _subscriptions: subscriptions,
        };
        // Без лаунчера вікно входу нікому не потрібне.
        cx.on_release(|this, cx| this.close_login_window(cx))
            .detach();
        this.reload(cx);
        this.watch_window(window, cx);
        this.watch_games(cx);
        this
    }

    /// Записує в журнал усе, що може пояснити вікно, яке не реагує.
    fn watch_window(&self, window: &mut Window, cx: &mut Context<Self>) {
        cx.on_next_frame(window, |_, window, _| {
            let size = window.viewport_size();
            diagnostics::note(&format!(
                "перший кадр {}×{}, масштаб {}",
                f32::from(size.width),
                f32::from(size.height),
                window.scale_factor(),
            ));
        });
        cx.observe_window_activation(window, |this, window, cx| {
            let state = if window.is_window_active() {
                "активне"
            } else {
                "неактивне"
            };
            diagnostics::note(&format!("вікно {state}"));
            if window.is_window_active() {
                this.reconcile(cx);
            }
        })
        .detach();
        cx.observe_window_visibility(window, |_, visibility, _, _| {
            diagnostics::note(&format!("видимість: {visibility:?}"));
        })
        .detach();
    }

    /// Поки гра працює, час від часу звіряє стан із ядром: подія про вихід могла загубитися.
    fn watch_games(&self, cx: &mut Context<Self>) {
        const INTERVAL: Duration = Duration::from_secs(5);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(INTERVAL).await;
                let alive = this.update(cx, |this, cx| {
                    if this.profiles().iter().any(|profile| profile.running) {
                        this.reconcile(cx);
                    }
                });
                if alive.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Тихо перечитує список збірок. Про справжні збої скаже звичайне оновлення.
    fn reconcile(&mut self, cx: &mut Context<Self>) {
        let core_is_down = matches!(
            &self.notice,
            Some(Notice {
                retry: Some(Retry::Reload),
                ..
            })
        );
        if self.refresh.busy || core_is_down || !matches!(self.library, Library::Ready(_)) {
            return;
        }
        self.refresh.busy = true;
        self.request(json!({ "method": "library" }), cx, |this, reply, cx| {
            this.refresh.busy = false;
            if let Ok(profiles) = reply {
                this.set_library(profiles, cx);
            }
            if std::mem::take(&mut this.refresh.stale) {
                this.refresh_library(cx);
            }
        });
    }

    /// Чи натискання взагалі дійшло до вікна й що його могло перехопити.
    pub fn note_click(&mut self, position: Point<Pixels>) {
        const LIMIT: u8 = 20;
        if self.noted_clicks >= LIMIT {
            return;
        }
        self.noted_clicks += 1;
        diagnostics::note(&format!(
            "натискання {:.0},{:.0}, сторінка «{}», меню {}, знімок {}, повідомлення {}",
            f32::from(position.x),
            f32::from(position.y),
            self.page.label(),
            self.open_menu.unwrap_or("немає"),
            if self.viewer.is_some() {
                "відкрито"
            } else {
                "немає"
            },
            if self.notice.is_some() {
                "є"
            } else {
                "немає"
            },
        ));
    }

    /// Надсилає запит ядру й передає відповідь у `then` уже в потоці інтерфейсу.
    pub fn request<T: DeserializeOwned + Send + 'static>(
        &self,
        payload: Value,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Result<T, String>, &mut Context<Self>) + 'static,
    ) {
        let reply = self.core.call::<T>(payload);
        Self::receive(reply, cx, then);
    }

    pub fn receive<T: 'static>(
        reply: impl Future<Output = T> + 'static,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        cx.spawn(async move |this, cx| {
            let reply = reply.await;
            this.update(cx, |this, cx| {
                then(this, reply, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.refresh_library(cx);
        self.refresh_accounts(cx);
        self.request(json!({ "method": "queue" }), cx, |this, jobs, _| {
            // Про недоступне ядро вже повідомить бібліотека.
            this.jobs = jobs.unwrap_or_default();
        });
    }

    fn on_event(&mut self, event: CoreEvent, cx: &mut Context<Self>) {
        match event {
            CoreEvent::Job(job) => self.on_job(job, cx),
            CoreEvent::Log { instance_id } => self.on_log(&instance_id, cx),
            CoreEvent::Instance { instance_id } => {
                self.refresh_library(cx);
                self.refresh_log_files(&instance_id, cx);
                self.on_log(&instance_id, cx);
                if self.selected.as_deref() == Some(&instance_id) {
                    self.refresh_details(instance_id, cx);
                } else {
                    self.details.remove(&instance_id);
                }
            }
            CoreEvent::CoreExited(reason) => {
                self.notice = Some(Notice {
                    text: "Ядро лаунчера несподівано завершило роботу.".into(),
                    detail: (!reason.is_empty()).then(|| reason.into()),
                    retry: Some(Retry::Reload),
                });
            }
        }
        cx.notify();
    }

    fn on_job(&mut self, job: InstallJob, cx: &mut Context<Self>) {
        let known = self
            .jobs
            .iter_mut()
            .find(|known| known.job_id == job.job_id);
        let was_active = known.as_ref().is_none_or(|known| known.is_active());
        if was_active && !job.is_active() {
            self.refresh_library(cx);
            if let Some(id) = &job.instance_id
                && self.selected.as_ref() == Some(id)
            {
                self.refresh_details(id.clone(), cx);
            }
            if job.is_failed() {
                self.show_job_error(&job);
            }
        } else if job
            .instance_id
            .as_ref()
            .is_some_and(|id| self.profile(id).is_none())
        {
            self.refresh_library(cx);
        }
        match self
            .jobs
            .iter_mut()
            .find(|known| known.job_id == job.job_id)
        {
            Some(known) => *known = job,
            None => self.jobs.push(job),
        }
    }

    fn show_job_error(&mut self, job: &InstallJob) {
        let error = job.error.clone().unwrap_or_default();
        self.notice = Some(Notice {
            text: text::explain(&error)
                .unwrap_or("Не вдалося завершити встановлення.")
                .into(),
            detail: (!error.is_empty()).then(|| error.into()),
            retry: Some(Retry::Job(job.job_id)),
        });
    }

    /// Показує помилку: причину звичайними словами, а нижче оригінальний текст.
    pub fn show_error(&mut self, what: &'static str, error: String) {
        self.notice = Some(Notice {
            text: text::explain(&error).unwrap_or(what).into(),
            detail: (!error.is_empty()).then(|| error.into()),
            retry: None,
        });
    }

    pub fn retry(&mut self, retry: Retry, cx: &mut Context<Self>) {
        self.notice = None;
        match retry {
            Retry::Reload => {
                if !matches!(self.library, Library::Ready(_)) {
                    self.library = Library::Loading;
                }
                self.reload(cx);
            }
            Retry::Job(id) => self.job_action(id, "retry", cx),
        }
        cx.notify();
    }

    pub fn job_action(&mut self, id: Uuid, action: &'static str, cx: &mut Context<Self>) {
        self.request::<Value>(
            json!({ "method": "job", "id": id, "action": action }),
            cx,
            |this, reply, _| {
                if let Err(error) = reply {
                    this.show_error("Ядро не виконало цю дію.", error);
                }
            },
        );
    }

    pub fn refresh_library(&mut self, cx: &mut Context<Self>) {
        // Події приходять пачками: доки відповіді немає, достатньо запам'ятати, що потрібна ще одна.
        if self.refresh.busy {
            self.refresh.stale = true;
            return;
        }
        self.refresh.busy = true;
        self.request(json!({ "method": "library" }), cx, |this, reply, cx| {
            this.refresh.busy = false;
            match reply {
                Ok(profiles) => this.set_library(profiles, cx),
                Err(error) if matches!(this.library, Library::Ready(_)) => {
                    this.show_error("Не вдалося оновити список збірок.", error);
                }
                Err(error) => this.library = Library::Failed(error),
            }
            if std::mem::take(&mut this.refresh.stale) {
                this.refresh_library(cx);
            }
        });
    }

    fn set_library(&mut self, mut profiles: Vec<Profile>, cx: &mut Context<Self>) {
        // Спершу ті, у які грали останніми.
        profiles.sort_by(|a, b| {
            b.last_played
                .cmp(&a.last_played)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        let created = self.new_build.take_created(&profiles);
        if created.is_some() {
            self.page = Page::Home;
        }
        let selected = created
            .or_else(|| self.selected.clone())
            .filter(|id| profiles.iter().any(|profile| profile.id == *id))
            .or_else(|| profiles.first().map(|profile| profile.id.clone()));
        self.stopping
            .retain(|id| profiles.iter().any(|item| item.id == *id && item.running));
        let finished = finished(self.profiles(), &profiles);
        self.library = Library::Ready(profiles);
        self.set_selected(selected, cx);
        for id in finished {
            diagnostics::note("гра завершилася");
            // Після гри змінюються світи, знімки, моди й логи.
            self.refresh_log_files(&id, cx);
            self.refresh_content(id, cx);
        }
    }

    fn set_selected(&mut self, selected: Option<String>, cx: &mut Context<Self>) {
        let look = selected.as_deref().map_or(0, |id| self.art.look_for(id));
        if look != self.look {
            self.previous_look = self.look;
            self.look = look;
        }
        if selected != self.selected {
            self.expanded_worlds = false;
            self.installed.forget();
            self.selected = selected;
        }
        if let Some(id) = self.selected.clone()
            && self
                .details
                .get(&id)
                .is_none_or(|details| matches!(details.content, Some(Err(_))))
        {
            self.refresh_details(id, cx);
        }
    }

    pub fn select(&mut self, id: String, cx: &mut Context<Self>) {
        if self.selected.as_ref() != Some(&id) {
            // Повідомлення стосувалося попередньої збірки.
            self.notice = None;
        }
        self.set_selected(Some(id), cx);
        self.open(Page::Home, cx);
    }

    /// Змінює збірку, не полишаючи сторінки.
    pub fn switch_build(&mut self, id: String, cx: &mut Context<Self>) {
        self.set_selected(Some(id), cx);
        self.sync_catalogue(cx);
        cx.notify();
    }

    pub fn want_picture(&mut self, key: pictures::Key, cx: &mut Context<Self>) {
        if !self.pictures.start(&key) {
            return;
        }
        let image = background(pictures::load(key.clone()));
        Self::receive(image, cx, move |this, image, cx| {
            for old in this.pictures.finish(key, image.flatten()) {
                cx.drop_image(old, None);
            }
        });
    }

    /// Перечитує вміст збірки після встановлення.
    pub fn refresh_content(&mut self, id: String, cx: &mut Context<Self>) {
        if self.selected.as_ref() == Some(&id) {
            self.refresh_details(id, cx);
        } else {
            self.details.remove(&id);
        }
    }

    pub fn select_next(&mut self, step: isize, cx: &mut Context<Self>) {
        let profiles = self.profiles();
        let current = profiles
            .iter()
            .position(|profile| Some(&profile.id) == self.selected.as_ref());
        let next = current
            .and_then(|index| index.checked_add_signed(step))
            .and_then(|index| profiles.get(index))
            .map(|profile| profile.id.clone());
        if let Some(id) = next {
            self.select(id, cx);
        }
    }

    pub fn open(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        match page {
            Page::Mods => self.sync_catalogue(cx),
            Page::Settings | Page::Options => self.load_settings(cx),
            Page::Skins => self.load_skins(cx),
            Page::Logs => self.load_logs(cx),
            // Поки сторінку не бачили, у грі могли зробити нові.
            Page::Screenshots => {
                if let Some(id) = self.selected.clone() {
                    self.refresh_details(id, cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    /// Поле вводу змінюється лише разом із вікном, а відповідь ядра приходить без нього.
    pub fn set_input(&self, input: &Entity<InputState>, value: String, cx: &mut Context<Self>) {
        let input = input.clone();
        self.window
            .update(cx, |_, window, cx| {
                input.update(cx, |input, cx| input.set_value(value, window, cx));
            })
            .ok();
    }

    /// Системне вікно вибору файлу або теки.
    pub fn pick_path(
        &self,
        label: &'static str,
        folder: bool,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, PathBuf, &mut Context<Self>) + 'static,
    ) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: false,
            prompt: Some(label.into()),
        });
        Self::receive(picked, cx, |this, picked, cx| match picked {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    then(this, path, cx);
                }
            }
            Ok(Err(error)) => {
                this.show_error("Не вдалося відкрити вікно вибору.", error.to_string());
            }
            _ => {}
        });
    }

    pub fn open_directory(&mut self, path: &Path, cx: &mut Context<Self>) {
        if path.is_dir() {
            cx.open_with_system(path);
        } else {
            self.show_error("Такої теки ще немає.", String::new());
            cx.notify();
        }
    }

    fn refresh_details(&mut self, id: String, cx: &mut Context<Self>) {
        const REQUESTS: usize = 4;
        let details = self.details.entry(id.clone()).or_default();
        if details.waiting > 0 {
            details.stale = true;
            return;
        }
        details.waiting = REQUESTS;

        let content = self.core.call(json!({
            "method": "content", "id": id, "include_pack": true,
        }));
        self.receive_detail(id.clone(), content, cx, |details, reply| {
            details.content = Some(reply);
        });
        let worlds = self.core.worlds(id.clone());
        self.receive_detail(id.clone(), worlds, cx, |details, reply| {
            details.worlds = Some(reply);
        });
        // Без розміру можна обійтися, тож помилка просто ховає число.
        let size = self
            .core
            .call(json!({ "method": "profile_size", "id": id }));
        self.receive_detail(id.clone(), size, cx, |details, reply| {
            details.size = reply.ok().map(|size: ProfileSize| size.bytes);
        });
        let screenshots = self.core.call(json!({ "method": "screenshots", "id": id }));
        self.receive_detail(id, screenshots, cx, |details, reply| {
            details.screenshots = Some(reply);
        });
    }

    fn receive_detail<T: 'static>(
        &self,
        id: String,
        reply: impl Future<Output = Result<T, String>> + 'static,
        cx: &mut Context<Self>,
        store: impl FnOnce(&mut Details, Result<T, String>) + 'static,
    ) {
        Self::receive(reply, cx, move |this, reply, cx| {
            // Збірку могли прибрати зі списку, поки ядро відповідало.
            let Some(details) = this.details.get_mut(&id) else {
                return;
            };
            store(details, reply);
            details.waiting = details.waiting.saturating_sub(1);
            if details.waiting == 0 && std::mem::take(&mut details.stale) {
                this.refresh_details(id, cx);
            }
        });
    }

    pub fn profiles(&self) -> &[Profile] {
        match &self.library {
            Library::Ready(profiles) => profiles,
            _ => &[],
        }
    }

    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles().iter().find(|profile| profile.id == id)
    }

    pub fn selected(&self) -> Option<&Profile> {
        self.profile(self.selected.as_deref()?)
    }

    /// Пояснення для сторінок, яким потрібна збірка.
    pub fn why_no_build(&self, empty: &'static str) -> &'static str {
        match self.library {
            Library::Ready(_) => empty,
            Library::Loading => "Читаю список збірок…",
            Library::Failed(_) => "Ядро не відповідає. Причина на сторінці «Головна».",
        }
    }

    pub fn details_of(&self, id: &str) -> Option<&Details> {
        self.details.get(id)
    }

    pub fn job_of(&self, id: &str) -> Option<&InstallJob> {
        self.jobs
            .iter()
            .rfind(|job| job.instance_id.as_deref() == Some(id))
    }

    pub fn is_launching(&self, id: &str) -> bool {
        self.launching.contains(id)
    }

    pub fn is_stopping(&self, id: &str) -> bool {
        self.stopping.contains(id)
    }

    /// Поки щось оновлюється, гру запускати не можна, і навпаки.
    pub fn is_updating(&self, id: &str) -> bool {
        self.updating_all.contains(id) || self.updating.iter().any(|(build, _)| build == id)
    }

    pub fn is_item_updating(&self, id: &str, path: &str) -> bool {
        self.updating_all.contains(id)
            || self
                .updating
                .iter()
                .any(|(build, item)| build == id && item == path)
    }

    pub fn set_items_busy(&mut self, id: &str, paths: &[String], busy: bool) {
        for path in paths {
            let key = (id.to_owned(), path.clone());
            if busy {
                self.updating.insert(key);
            } else {
                self.updating.remove(&key);
            }
        }
    }

    pub fn patch_items(&mut self, id: &str, change: impl FnOnce(&mut Vec<ContentItem>)) {
        if let Some(Ok(items)) = self
            .details
            .get_mut(id)
            .and_then(|details| details.content.as_mut())
        {
            change(items);
        }
    }

    fn can_play(&self, profile: &Profile) -> bool {
        let id = &profile.id;
        !(profile.running
            || profile.quarantined
            || self.is_launching(id)
            || self.is_updating(id)
            || self.job_of(id).is_some_and(|job| job.is_active()))
    }

    pub fn play_selected(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.selected() else {
            return;
        };
        if self.can_play(profile) {
            let id = profile.id.clone();
            self.launch(id.clone(), json!({ "method": "play", "id": id }), cx);
        }
    }

    pub fn open_world(&mut self, id: String, world: &str, cx: &mut Context<Self>) {
        if self
            .profile(&id)
            .is_some_and(|profile| self.can_play(profile))
        {
            let request = json!({ "method": "open_world", "id": id, "world": world });
            self.launch(id, request, cx);
        }
    }

    fn launch(&mut self, id: String, request: Value, cx: &mut Context<Self>) {
        self.notice = None;
        self.launching.insert(id.clone());
        self.request::<Value>(request, cx, move |this, reply, cx| {
            this.launching.remove(&id);
            if let Err(error) = reply {
                this.show_error("Не вдалося запустити гру.", error);
            }
            this.refresh_library(cx);
        });
        cx.notify();
    }

    pub fn stop(&mut self, id: String, cx: &mut Context<Self>) {
        self.stopping.insert(id.clone());
        self.request::<Value>(
            json!({ "method": "stop", "id": id }),
            cx,
            move |this, reply, cx| {
                if let Err(error) = reply {
                    this.stopping.remove(&id);
                    this.show_error("Не вдалося зупинити гру.", error);
                }
                this.refresh_library(cx);
            },
        );
        cx.notify();
    }

    pub fn open_folder(&mut self, id: &str, cx: &mut Context<Self>) {
        self.request::<std::path::PathBuf>(
            json!({ "method": "profile_folder", "id": id }),
            cx,
            |this, reply, cx| match reply {
                Ok(path) => cx.open_with_system(&path),
                Err(error) => this.show_error("Не вдалося відкрити папку збірки.", error),
            },
        );
    }

    pub fn update_item(&mut self, id: String, path: String, cx: &mut Context<Self>) {
        if !self.updating.insert((id.clone(), path.clone())) {
            return;
        }
        self.request::<Value>(
            json!({ "method": "update_content", "id": id, "path": path }),
            cx,
            move |this, reply, cx| {
                this.updating.remove(&(id.clone(), path));
                if let Err(error) = reply {
                    this.show_error("Не вдалося оновити мод.", error);
                }
                this.refresh_details(id, cx);
            },
        );
        cx.notify();
    }

    pub fn update_all(&mut self, id: String, cx: &mut Context<Self>) {
        if !self.updating_all.insert(id.clone()) {
            return;
        }
        self.request::<UpdateAllResult>(
            json!({ "method": "update_all_content", "id": id }),
            cx,
            move |this, reply, cx| {
                this.updating_all.remove(&id);
                match reply {
                    Ok(result) if result.failed > 0 => {
                        this.notice = Some(Notice {
                            text: format!(
                                "Оновлено: {}. Не вдалося оновити: {}.",
                                result.updated, result.failed
                            )
                            .into(),
                            detail: result
                                .errors
                                .first()
                                .map(|first| format!("{}: {}", first.path, first.error).into()),
                            retry: None,
                        });
                    }
                    Ok(_) => {}
                    Err(error) => this.show_error("Не вдалося оновити моди.", error),
                }
                this.refresh_details(id, cx);
            },
        );
        cx.notify();
    }

    pub fn refresh_accounts(&mut self, cx: &mut Context<Self>) {
        self.request::<Vec<Account>>(json!({ "method": "accounts" }), cx, |this, reply, cx| {
            let Ok(accounts) = reply else { return };
            this.avatar = accounts
                .iter()
                .find(|account| account.selected)
                .and_then(|account| account.avatar_png.as_ref())
                .and_then(|png| base64::engine::general_purpose::STANDARD.decode(png).ok())
                .map(|png| Arc::new(Image::from_bytes(ImageFormat::Png, png)));
            let first = this.accounts.is_empty();
            this.accounts = accounts;
            if first && this.page == Page::Skins {
                this.load_skins(cx);
            }
        });
    }
}

/// Збірки, гра яких працювала в попередньому списку, а в новому вже ні.
fn finished(before: &[Profile], now: &[Profile]) -> Vec<String> {
    let runs = |profile: &&Profile| profile.running;
    before
        .iter()
        .filter(runs)
        .filter(|old| !now.iter().filter(runs).any(|new| new.id == old.id))
        .map(|old| old.id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::finished;
    use crate::models::Profile;

    fn build(id: &str, running: bool, closing: bool) -> Profile {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": id, "version": "1", "loader": "fabric",
            "running": running, "closing": closing,
        }))
        .unwrap()
    }

    #[test]
    fn exit_is_noticed_without_an_event() {
        let before = [
            build("a", true, false),
            build("b", true, false),
            build("c", false, false),
        ];
        let now = [
            build("a", false, false),
            build("b", true, true),
            build("c", false, false),
        ];
        // «b» лише закривається: її процес ще живий.
        assert_eq!(finished(&before, &now), ["a"]);
        assert_eq!(finished(&before, &now[2..]), ["a", "b"]);
        assert!(finished(&now, &before).is_empty());
    }
}
