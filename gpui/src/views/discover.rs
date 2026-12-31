//! Каталог: пошук у Modrinth із встановленням і пошук у CurseForge, який веде на його сайт.

use std::collections::HashSet;
use std::ops::Range;
use std::time::Duration;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use super::project::Project;
use super::{Launcher, Page, icon, spinner};
use crate::models::{Hit, Profile, ProjectVersion, SearchPage};
use crate::pictures::{Fit, Source as Picture};
use crate::text;
use crate::theme::{TEXT, tone};

const ROW: f32 = 84.;
const ICON: f32 = 52.;
/// Пауза після останньої літери, щоб не шукати кожну окремо.
const DEBOUNCE: Duration = Duration::from_millis(350);
const LOADERS: [Option<&str>; 5] = [
    None,
    Some("fabric"),
    Some("forge"),
    Some("neoforge"),
    Some("quilt"),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Mod,
    Modpack,
    ResourcePack,
    Shader,
}

impl Kind {
    const ALL: [Self; 4] = [Self::Mod, Self::Modpack, Self::ResourcePack, Self::Shader];

    /// Назва типу в протоколі ядра.
    pub fn id(self) -> &'static str {
        match self {
            Self::Mod => "mod",
            Self::Modpack => "modpack",
            Self::ResourcePack => "resourcepack",
            Self::Shader => "shader",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Mod => "Моди",
            Self::Modpack => "Модпаки",
            Self::ResourcePack => "Пакети ресурсів",
            Self::Shader => "Шейдери",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Site {
    Modrinth,
    CurseForge,
}

impl Site {
    const ALL: [Self; 2] = [Self::Modrinth, Self::CurseForge];

    fn id(self) -> &'static str {
        match self {
            Self::Modrinth => "modrinth",
            Self::CurseForge => "curseforge",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Modrinth => "Modrinth",
            Self::CurseForge => "CurseForge",
        }
    }

    /// У CurseForge ядро шукає лише моди й модпаки.
    fn kinds(self) -> &'static [Kind] {
        match self {
            Self::Modrinth => &Kind::ALL,
            Self::CurseForge => &[Kind::Mod, Kind::Modpack],
        }
    }
}

/// Адреса надходить із мережі, тож у браузері відкривається тільки сайт CurseForge.
fn is_curseforge_page(address: &str) -> bool {
    url::Url::parse(address).is_ok_and(|url| {
        url.scheme() == "https"
            && matches!(
                url.host_str(),
                Some("www.curseforge.com" | "curseforge.com")
            )
    })
}

#[derive(Clone, Copy, PartialEq)]
pub enum Sort {
    Relevance,
    Downloads,
    Newest,
    Updated,
}

impl Sort {
    const ALL: [Self; 4] = [
        Self::Relevance,
        Self::Downloads,
        Self::Newest,
        Self::Updated,
    ];

    fn id(self) -> &'static str {
        match self {
            Self::Relevance => "relevance",
            Self::Downloads => "downloads",
            Self::Newest => "newest",
            Self::Updated => "updated",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Relevance => "Найкращий збіг",
            Self::Downloads => "Найпопулярніші",
            Self::Newest => "Найновіші",
            Self::Updated => "Нещодавно оновлені",
        }
    }
}

enum Status {
    Idle,
    Loading,
    Failed(String),
}

/// За якими умовами отримано результати на екрані.
#[derive(Clone, PartialEq)]
struct Filters {
    site: Site,
    query: String,
    kind: Kind,
    sort: Sort,
    /// Збірка разом із версією та завантажувачем, бо їх можуть змінити.
    build: Option<(String, String, String)>,
    game_version: Option<String>,
    loader: Option<&'static str>,
}

pub struct Discover {
    pub open: bool,
    pub kind: Kind,
    pub query: Entity<InputState>,
    site: Site,
    sort: Sort,
    game_version: Option<String>,
    loader: usize,
    hits: Vec<Hit>,
    next: Option<u32>,
    status: Status,
    shown: Option<Filters>,
    /// Номер останнього запиту: відповіді на попередні вже нікому не потрібні.
    generation: u64,
    /// Що зараз встановлюється: збірка (порожня для модпаків) і проєкт.
    installing: HashSet<(String, String)>,
    pub project: Option<Project>,
    scroll: UniformListScrollHandle,
}

impl Discover {
    pub fn new(query: Entity<InputState>) -> Self {
        Self {
            open: false,
            kind: Kind::Mod,
            query,
            site: Site::Modrinth,
            sort: Sort::Relevance,
            game_version: None,
            loader: 0,
            hits: Vec::new(),
            next: None,
            status: Status::Idle,
            shown: None,
            generation: 0,
            installing: HashSet::new(),
            project: None,
            scroll: UniformListScrollHandle::default(),
        }
    }
}

impl Discover {
    /// Модпаки встановлюються тільки з Modrinth.
    pub fn show_modpacks(&mut self) {
        if self.kind != Kind::Modpack || self.site != Site::Modrinth {
            self.site = Site::Modrinth;
            self.kind = Kind::Modpack;
            self.next = None;
            self.hits.clear();
            self.shown = None;
        }
    }
}

/// Перша стабільна версія, а якщо таких немає, то найновіша з решти.
pub fn preferred(versions: &[ProjectVersion]) -> Option<&ProjectVersion> {
    versions
        .iter()
        .find(|version| version.channel == "release")
        .or_else(|| versions.first())
}

/// Файли з CurseForge ядро не встановлює, тож проєкт відкривається на сайті.
fn open_on_site(hit: &Hit, cx: &mut App) {
    if let Some(url) = hit.url.as_deref().filter(|url| is_curseforge_page(url)) {
        cx.open_url(url);
    }
}

pub fn icon_key(url: &str) -> crate::pictures::Key {
    let side = ICON as u32 * 2;
    (Picture::Url(url.to_owned()), Fit::Cover(side, side))
}

impl Launcher {
    fn filters(&self, cx: &App) -> Filters {
        let catalogue = &self.discover;
        let modpacks = catalogue.kind == Kind::Modpack;
        Filters {
            site: catalogue.site,
            query: catalogue.query.read(cx).value().trim().to_owned(),
            kind: catalogue.kind,
            sort: catalogue.sort,
            build: self.selected().filter(|_| !modpacks).map(|build| {
                (
                    build.id.clone(),
                    build.version.clone(),
                    build.loader.clone(),
                )
            }),
            game_version: catalogue.game_version.clone().filter(|_| modpacks),
            loader: LOADERS[catalogue.loader].filter(|_| modpacks),
        }
    }

    /// Чому в каталозі зараз нічого шукати. Ядро підбирає файли до конкретної збірки.
    fn catalogue_obstacle(&self) -> Option<&'static str> {
        if self.discover.kind == Kind::Modpack {
            return None;
        }
        let Some(build) = self.selected() else {
            return Some(
                self.why_no_build("Спершу створи збірку: файли встановлюються саме в неї."),
            );
        };
        let loader = build.loader.as_str();
        (self.discover.kind == Kind::Mod && matches!(loader, "vanilla" | "horizon")).then_some(
            "У цій збірці немає завантажувача модів. Вибери збірку з Fabric, Forge, NeoForge або Quilt.",
        )
    }

    pub(super) fn open_catalogue(&mut self, cx: &mut Context<Self>) {
        self.discover.open = true;
        self.open(Page::Mods, cx);
        self.load_versions(cx);
        self.sync_catalogue(cx);
    }

    /// Шукає знову, якщо умови відрізняються від показаних.
    pub(super) fn sync_catalogue(&mut self, cx: &mut Context<Self>) {
        if self.page != Page::Mods || !self.discover.open || self.catalogue_obstacle().is_some() {
            return;
        }
        let filters = self.filters(cx);
        if self.discover.shown.as_ref() != Some(&filters) {
            self.search(filters, 0, cx);
        }
    }

    pub(super) fn query_changed(&mut self, cx: &mut Context<Self>) {
        self.discover.generation += 1;
        let generation = self.discover.generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            this.update(cx, |this, cx| {
                if this.discover.generation == generation {
                    // Попередній пошук, який перервала нова літера, теж треба повторити.
                    if matches!(this.discover.status, Status::Loading) {
                        this.discover.shown = None;
                    }
                    this.sync_catalogue(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn search(&mut self, filters: Filters, offset: u32, cx: &mut Context<Self>) {
        self.discover.generation += 1;
        self.discover.status = Status::Loading;
        let generation = self.discover.generation;
        // Для порожнього запиту «найкращого збігу» немає: ядро саме візьме популярні.
        let sort = (filters.sort != Sort::Relevance || !filters.query.is_empty())
            .then_some(filters.sort.id());
        // Збірку для пошуку ядро враховує лише в Modrinth, тому CurseForge отримує умови прямо.
        let (version, loader) = match (&filters.build, filters.site, filters.kind) {
            (Some((_, version, loader)), Site::CurseForge, Kind::Mod) => {
                (Some(version.as_str()), Some(loader.as_str()))
            }
            _ => (filters.game_version.as_deref(), filters.loader),
        };
        let request = json!({
            "method": "discover",
            "action": "search",
            "source": filters.site.id(),
            "query": filters.query,
            "kind": filters.kind.id(),
            "profile": filters.build.as_ref().map(|(id, ..)| id),
            "offset": offset.to_string(),
            "sort": sort,
            "game_version": version,
            "loader": loader,
        });
        self.discover.shown = Some(filters);
        self.request::<SearchPage>(request, cx, move |this, reply, _| {
            let catalogue = &mut this.discover;
            if catalogue.generation != generation {
                return;
            }
            if offset == 0 {
                catalogue.hits.clear();
                catalogue.next = None;
                catalogue.scroll.scroll_to_item(0, ScrollStrategy::Top);
            }
            match reply {
                Ok(page) => {
                    catalogue.status = Status::Idle;
                    catalogue.next = page.next_offset;
                    // Поки гортали, порядок на сервері міг зсунутися.
                    let known: HashSet<String> =
                        catalogue.hits.iter().map(|hit| hit.id.clone()).collect();
                    let fresh = page.hits.into_iter().filter(|hit| !known.contains(&hit.id));
                    catalogue.hits.extend(fresh);
                }
                Err(error) => catalogue.status = Status::Failed(error),
            }
        });
        cx.notify();
    }

    fn choose_site(&mut self, site: Site, cx: &mut Context<Self>) {
        let catalogue = &mut self.discover;
        if catalogue.site == site {
            return;
        }
        catalogue.site = site;
        if !site.kinds().contains(&catalogue.kind) {
            catalogue.kind = Kind::Mod;
        }
        catalogue.hits.clear();
        catalogue.next = None;
        catalogue.shown = None;
        self.sync_catalogue(cx);
        cx.notify();
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        if let (Some(offset), Some(filters)) = (self.discover.next, self.discover.shown.clone()) {
            self.search(filters, offset, cx);
        }
    }

    fn retry_search(&mut self, cx: &mut Context<Self>) {
        if self.discover.hits.is_empty() {
            self.discover.shown = None;
            self.sync_catalogue(cx);
        } else {
            self.load_more(cx);
        }
    }

    fn install_key(&self, kind: Kind, project: &str) -> (String, String) {
        let build = match kind {
            Kind::Modpack => String::new(),
            _ => self
                .selected()
                .map(|build| build.id.clone())
                .unwrap_or_default(),
        };
        (build, project.to_owned())
    }

    pub(super) fn is_installing(&self, kind: Kind, project: &str) -> bool {
        self.discover
            .installing
            .contains(&self.install_key(kind, project))
    }

    pub(super) fn is_installed(&self, kind: Kind, project: &str) -> bool {
        if kind == Kind::Modpack {
            return self
                .profiles()
                .iter()
                .any(|build| build.modpack_project_id.as_deref() == Some(project));
        }
        self.selected()
            .and_then(|build| self.details_of(&build.id))
            .is_some_and(|details| {
                details
                    .items()
                    .iter()
                    .any(|item| item.project_id.as_deref() == Some(project))
            })
    }

    /// Без `version` сама вибирає версію, яка підходить до збірки.
    pub(super) fn install_project(
        &mut self,
        kind: Kind,
        project: String,
        version: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let key = self.install_key(kind, &project);
        if !self.discover.installing.insert(key.clone()) {
            return;
        }
        self.notice = None;
        let build = (kind != Kind::Modpack).then(|| key.0.clone());
        match version {
            Some(version) => self.install_version(kind, key, build, version, cx),
            None => {
                let request = json!({
                    "method": "discover", "action": "versions",
                    "project": project, "kind": kind.id(), "profile": build,
                });
                self.request::<Vec<ProjectVersion>>(request, cx, move |this, reply, cx| {
                    let error = match reply {
                        Ok(versions) => match preferred(&versions) {
                            Some(version) => {
                                let version = version.id.clone();
                                return this.install_version(kind, key, build, version, cx);
                            }
                            None => String::new(),
                        },
                        Err(error) => error,
                    };
                    this.discover.installing.remove(&key);
                    this.show_error("Не знайшлося версії, яка підходить до збірки.", error);
                });
            }
        }
        cx.notify();
    }

    fn install_version(
        &mut self,
        kind: Kind,
        key: (String, String),
        build: Option<String>,
        version: String,
        cx: &mut Context<Self>,
    ) {
        if build.is_none() {
            self.expect_new_build();
        }
        let request = json!({
            "method": "discover", "action": "install",
            "project": key.1, "version": version, "kind": kind.id(), "profile": build,
        });
        self.request::<Value>(request, cx, move |this, reply, cx| {
            this.discover.installing.remove(&key);
            if let Err(error) = reply {
                if build.is_none() {
                    this.new_build.forget_expected();
                }
                this.show_error("Не вдалося встановити.", error);
            }
            match build {
                Some(id) => this.refresh_content(id, cx),
                None => this.refresh_library(cx),
            }
        });
    }

    pub(super) fn catalogue(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.catalogue_filters(cx))
            .child(match self.catalogue_obstacle() {
                Some(obstacle) => self.hint(obstacle).pt(px(24.)).into_any_element(),
                None => self.results(cx),
            })
    }

    fn catalogue_filters(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let catalogue = &self.discover;
        let sorts = Sort::ALL.map(|sort| sort.label().into()).to_vec();
        let sort = Sort::ALL.iter().position(|sort| *sort == catalogue.sort);
        div()
            .flex_shrink_0()
            .pt(px(16.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(
                        self.field(Input::new(&catalogue.query).appearance(false))
                            .flex_1()
                            .min_w_0()
                            .h(px(40.))
                            .pl(px(14.))
                            .child(icon("search", 17., self.palette().muted)),
                    )
                    .child(self.menu(
                        "catalogue-site",
                        Site::ALL.map(|site| site.label().into()).to_vec(),
                        catalogue.site as usize,
                        140.,
                        cx,
                        |this, index, _, cx| this.choose_site(Site::ALL[index], cx),
                    ))
                    .child(self.menu(
                        "catalogue-sort",
                        sorts,
                        sort.unwrap_or(0),
                        220.,
                        cx,
                        |this, index, _, cx| {
                            this.discover.sort = Sort::ALL[index];
                            this.sync_catalogue(cx);
                        },
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .children(catalogue.site.kinds().iter().map(|&kind| {
                        self.choice(kind.id(), kind.label(), kind == catalogue.kind)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.discover.kind = kind;
                                this.discover.hits.clear();
                                this.discover.shown = None;
                                this.sync_catalogue(cx);
                                cx.notify();
                            }))
                    }))
                    .child(div().flex_1())
                    .when(catalogue.kind == Kind::Modpack, |this| {
                        this.child(self.version_menu(cx)).child(
                            self.menu(
                                "catalogue-loader",
                                LOADERS
                                    .map(|loader| {
                                        loader
                                            .map_or("Усі завантажувачі", text::loader)
                                            .to_owned()
                                            .into()
                                    })
                                    .to_vec(),
                                catalogue.loader,
                                180.,
                                cx,
                                |this, index, _, cx| {
                                    this.discover.loader = index;
                                    this.sync_catalogue(cx);
                                },
                            ),
                        )
                    }),
            )
    }

    fn version_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let known = self.new_build.known_versions();
        let selected = self
            .discover
            .game_version
            .as_ref()
            .and_then(|version| known.iter().position(|known| known == version))
            .map_or(0, |index| index + 1);
        let options = std::iter::once("Усі версії".into())
            .chain(known.iter().map(|version| version.clone().into()))
            .collect();
        self.menu(
            "catalogue-version",
            options,
            selected,
            130.,
            cx,
            |this, index, _, cx| {
                this.discover.game_version = index
                    .checked_sub(1)
                    .and_then(|index| this.new_build.known_versions().get(index).cloned());
                this.sync_catalogue(cx);
            },
        )
    }

    fn results(&self, cx: &mut Context<Self>) -> AnyElement {
        let catalogue = &self.discover;
        let count = catalogue.hits.len();
        if count == 0 {
            let body = div()
                .pt(px(24.))
                .flex()
                .flex_col()
                .items_start()
                .gap(px(8.));
            return match &catalogue.status {
                Status::Loading => body
                    .flex_row()
                    .items_center()
                    .child(spinner("search-wait", 16., TEXT))
                    .child("Шукаю…"),
                Status::Failed(error) if error.contains("CURSEFORGE_API_KEY") => {
                    self.curseforge_setup(body)
                }
                Status::Failed(error) if error.starts_with("CurseForge rejected") => {
                    body.child(self.failure("CurseForge не прийняв ключ API.", error))
                        .child(self.hint(
                            "Перевір ключ у змінній CURSEFORGE_API_KEY і перезапусти Gradient.",
                        ))
                }
                Status::Failed(error) => body
                    .child(self.failure("Каталог не відповів.", error))
                    .child(self.search_retry(cx)),
                Status::Idle if catalogue.shown.is_none() => body,
                Status::Idle => {
                    body.child(self.hint("Нічого не знайдено. Спробуй інший запит або інший тип."))
                }
            }
            .into_any_element();
        }
        let searching = matches!(catalogue.status, Status::Loading) && catalogue.next.is_none();
        let tail = usize::from(catalogue.next.is_some());
        uniform_list(
            "results",
            count + tail,
            cx.processor(|this, range: Range<usize>, _, cx| this.result_rows(range, cx)),
        )
        .track_scroll(&catalogue.scroll)
        .flex_1()
        .min_h_0()
        .mt(px(12.))
        .when(searching, |this| this.opacity(0.5))
        .into_any_element()
    }

    fn curseforge_setup(&self, body: Div) -> Div {
        body.child(super::heading("CurseForge не налаштовано"))
            .child(
                self.hint(
                    "CurseForge дає шукати лише з ключем API. Запиши свій ключ у змінну середовища CURSEFORGE_API_KEY і перезапусти Gradient.",
                )
                .max_w(px(560.)),
            )
            .child(
                self.link("curseforge-key", "Отримати ключ на сайті CurseForge")
                    .ml(px(-10.))
                    .on_click(|_, _, cx| cx.open_url("https://console.curseforge.com/")),
            )
    }

    fn search_retry(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.link("search-retry", "Спробувати ще раз")
            .ml(px(-10.))
            .on_click(cx.listener(|this, _, _, cx| this.retry_search(cx)))
    }

    fn result_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let count = self.discover.hits.len();
        let near_end = range.end + 4 >= count;
        if near_end && self.discover.next.is_some() && matches!(self.discover.status, Status::Idle)
        {
            self.load_more(cx);
        }
        for index in range.clone() {
            let picture = self.discover.hits.get(index);
            if let Some(url) = picture.and_then(|hit| hit.icon.clone()) {
                self.want_picture(icon_key(&url), cx);
            }
        }
        range
            .map(|index| match self.discover.hits.get(index) {
                Some(hit) => self.result_row(index, hit, cx).into_any_element(),
                None => self.tail_row(cx).into_any_element(),
            })
            .collect()
    }

    fn tail_row(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let row = div().h(px(ROW)).flex().items_center().gap(px(12.));
        match &self.discover.status {
            Status::Failed(error) => row
                .child(
                    self.failure("Не вдалося завантажити продовження.", error)
                        .min_w_0()
                        .line_clamp(2),
                )
                .child(self.search_retry(cx)),
            _ => row
                .child(spinner("more-wait", 16., TEXT))
                .child(self.hint("Завантажую ще…")),
        }
    }

    /// Іконка проєкту, а поки її немає, нейтральна заміна.
    pub(super) fn project_icon(&self, url: Option<&str>, side: f32) -> AnyElement {
        let frame = div().flex_shrink_0().size(px(side)).rounded(px(side * 0.2));
        match url.and_then(|url| self.pictures.get(&icon_key(url))) {
            Some(picture) => img(ImageSource::Render(picture))
                .flex_shrink_0()
                .size(px(side))
                .rounded(px(side * 0.2))
                .into_any_element(),
            None => frame
                .bg(tone(TEXT, 0.08))
                .flex()
                .items_center()
                .justify_center()
                .child(icon("package", side * 0.45, self.palette().muted))
                .into_any_element(),
        }
    }

    fn result_row(
        &self,
        index: usize,
        hit: &Hit,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = self.palette();
        let project = hit.clone();
        let small = |text: String| self.hint(text).flex_shrink_0().text_size(px(12.5));
        div()
            .w_full()
            .h(px(ROW))
            .pr(px(4.))
            .flex()
            .items_center()
            .gap(px(14.))
            .border_b_1()
            .border_color(tone(palette.line, 0.25))
            .child(
                super::control(("hit", index))
                    .aria_label(format!("Відкрити {}", hit.name))
                    .flex_1()
                    .min_w_0()
                    .h(px(ROW - 12.))
                    .ml(px(-8.))
                    .px(px(6.))
                    .gap(px(16.))
                    .rounded(px(10.))
                    .hover(|style| style.bg(tone(TEXT, 0.05)))
                    .child(self.project_icon(hit.icon.as_deref(), ICON))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_baseline()
                                    .gap(px(10.))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(15.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(hit.name.clone()),
                                    )
                                    .when(!hit.author.is_empty(), |this| {
                                        this.child(small(hit.author.clone()))
                                    }),
                            )
                            .child(
                                div()
                                    .pt(px(2.))
                                    .truncate()
                                    .text_color(tone(TEXT, 0.75))
                                    .child(hit.description.replace('\n', " ")),
                            ),
                    )
                    .when(hit.downloads > 0, |this| {
                        this.child(
                            div()
                                .w(px(92.))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap(px(6.))
                                .child(icon("download", 13., palette.muted))
                                .child(small(text::count(hit.downloads))),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| match this.discover.site {
                        Site::Modrinth => this.open_project(project.clone(), cx),
                        Site::CurseForge => open_on_site(&project, cx),
                    })),
            )
            .child(
                div()
                    .w(px(124.))
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .child(self.install_link(index, hit, cx)),
            )
    }

    fn install_link(&self, index: usize, hit: &Hit, cx: &mut Context<Self>) -> AnyElement {
        if self.discover.site == Site::CurseForge {
            let page = hit.clone();
            return self
                .link(("site", index), "Відкрити")
                .aria_label(format!("Відкрити {} на CurseForge", hit.name))
                .h(px(32.))
                .gap(px(6.))
                .child(icon("external-link", 14., self.palette().accent))
                .on_click(move |_, _, cx| open_on_site(&page, cx))
                .into_any_element();
        }
        let kind = self.discover.kind;
        let palette = self.palette();
        let state = |glyph: AnyElement, label: &'static str| {
            div()
                .h(px(32.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_color(rgb(palette.muted))
                .child(glyph)
                .child(label)
                .into_any_element()
        };
        if self.is_installing(kind, &hit.id) {
            let wait = spinner(("installing", index), 14., palette.accent);
            return state(wait.into_any_element(), "Чекаю…");
        }
        if self.is_installed(kind, &hit.id) {
            let done = icon("check", 15., palette.accent);
            return state(done.into_any_element(), "Встановлено");
        }
        let project = hit.id.clone();
        self.link(("install", index), "Встановити")
            .aria_label(format!("Встановити {}", hit.name))
            .h(px(32.))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.install_project(kind, project.clone(), None, cx);
            }))
            .into_any_element()
    }

    /// Вибір збірки, з якою працює сторінка.
    pub(super) fn build_menu(&self, build: &Profile, cx: &mut Context<Self>) -> impl IntoElement {
        let options = self
            .profiles()
            .iter()
            .map(|profile| profile.name.clone().into())
            .collect();
        let selected = self
            .profiles()
            .iter()
            .position(|profile| profile.id == build.id)
            .unwrap_or(0);
        self.menu(
            "page-build",
            options,
            selected,
            230.,
            cx,
            |this, index, _, cx| {
                if let Some(id) = this.profiles().get(index).map(|build| build.id.clone()) {
                    this.switch_build(id, cx);
                }
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{is_curseforge_page, preferred};
    use crate::models::ProjectVersion;

    #[test]
    fn stable_versions_come_first() {
        let version = |id: &str, channel: &str| ProjectVersion {
            id: id.into(),
            name: id.into(),
            channel: channel.into(),
            game_versions: Vec::new(),
        };
        let versions = [version("a", "beta"), version("b", "release")];
        assert_eq!(preferred(&versions).unwrap().id, "b");
        assert_eq!(preferred(&versions[..1]).unwrap().id, "a");
        assert!(preferred(&[]).is_none());
    }

    #[test]
    fn only_curseforge_pages_open() {
        assert!(is_curseforge_page(
            "https://www.curseforge.com/minecraft/mc-mods/jei"
        ));
        assert!(!is_curseforge_page("http://www.curseforge.com/minecraft"));
        assert!(!is_curseforge_page("https://curseforge.com.example.com/"));
        assert!(!is_curseforge_page("file:///C:/Windows"));
    }
}
