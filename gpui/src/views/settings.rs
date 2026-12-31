//! Налаштування гри: спільні для всіх збірок і власні для вибраної.

use std::path::PathBuf;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use super::{Launcher, Page, control, heading, icon, spinner};
use crate::arguments;
use crate::models::{BuildSettings, JavaRuntime, LaunchSettings, Locations};
use crate::text;
use crate::theme::{TEXT, tone};

const LABEL: f32 = 150.;
const STEP: u32 = 512;
/// Менше гра однаково не запуститься.
const LEAST: u32 = 1024;
/// Скільки показувати на повзунку, якщо ядро не знає обсягу пам'яті.
const UNKNOWN_MEMORY: u32 = 16 * 1024;
const JAVA: [u32; 4] = [25, 21, 17, 8];

/// Значення з екрана. Порожнє поле чи `None` у збірці означає спільне налаштування.
#[derive(Clone, Default, PartialEq)]
struct Draft {
    name: String,
    memory: Option<u32>,
    java: Option<String>,
    width: String,
    height: String,
    fullscreen: Option<bool>,
    arguments: String,
}

#[derive(Default)]
enum Status {
    #[default]
    Loading,
    Failed(String),
    Ready,
    Saving,
}

pub struct Settings {
    /// `None`: спільні налаштування, інакше ідентифікатор збірки.
    build: Option<String>,
    status: Status,
    saved: Draft,
    just_saved: bool,
    memory: Option<u32>,
    java: Option<String>,
    fullscreen: Option<bool>,
    slider: Option<(Entity<SliderState>, Subscription)>,
    name: Entity<InputState>,
    width: Entity<InputState>,
    height: Entity<InputState>,
    arguments: Entity<InputState>,
    common: Option<LaunchSettings>,
    locations: Option<Locations>,
    runtimes: Vec<JavaRuntime>,
    /// Версія Java, з якою зараз щось відбувається.
    java_busy: Option<u32>,
    found: Option<(u32, Vec<JavaRuntime>)>,
}

impl Settings {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let mut input =
            |hint: &'static str| cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        Self {
            build: None,
            status: Status::default(),
            saved: Draft::default(),
            just_saved: false,
            memory: None,
            java: None,
            fullscreen: None,
            slider: None,
            name: input("Назва збірки"),
            width: input("Ширина"),
            height: input("Висота"),
            arguments: input("Наприклад, -XX:+UseZGC"),
            common: None,
            locations: None,
            runtimes: Vec::new(),
            java_busy: None,
            found: None,
        }
    }

    pub fn inputs(&self) -> [&Entity<InputState>; 4] {
        [&self.name, &self.width, &self.height, &self.arguments]
    }

    fn draft(&self, cx: &App) -> Draft {
        let text = |input: &Entity<InputState>| input.read(cx).value().trim().to_owned();
        Draft {
            name: text(&self.name),
            memory: self.memory,
            java: self.java.clone(),
            width: text(&self.width),
            height: text(&self.height),
            fullscreen: self.fullscreen,
            arguments: text(&self.arguments),
        }
    }
}

/// Ширина й висота вікна. Для збірки можна лишити обидва поля порожніми.
fn window_size(draft: &Draft, optional: bool) -> Result<Option<(u16, u16)>, &'static str> {
    if optional && draft.width.is_empty() && draft.height.is_empty() {
        return Ok(None);
    }
    let side = |text: &str| text.parse::<u16>().ok().filter(|side| *side > 0);
    match (side(&draft.width), side(&draft.height)) {
        (Some(width), Some(height)) => Ok(Some((width, height))),
        _ if optional => Err("Розмір вікна: два цілі числа від 1 до 65535 або порожні поля."),
        _ => Err("Розмір вікна: два цілі числа від 1 до 65535."),
    }
}

fn problem(draft: &Draft, build: bool) -> Option<&'static str> {
    if build && draft.name.is_empty() {
        return Some("Збірці потрібна назва.");
    }
    if let Err(problem) = window_size(draft, build) {
        return Some(problem);
    }
    (!arguments::is_complete(&draft.arguments)).then_some("В аргументах Java не закрито лапки.")
}

impl Launcher {
    /// Читає налаштування для сторінки, яку щойно відкрито.
    pub(super) fn load_settings(&mut self, cx: &mut Context<Self>) {
        let build = match self.page {
            Page::Options => match self.selected() {
                Some(build) => Some(build.id.clone()),
                None => return,
            },
            _ => None,
        };
        let form = &mut self.settings;
        form.build = build.clone();
        form.status = Status::Loading;
        form.just_saved = false;
        form.found = None;
        self.request::<LaunchSettings>(
            json!({ "method": "launch_settings" }),
            cx,
            move |this, reply, cx| {
                if this.settings.build != build {
                    return;
                }
                let common = match reply {
                    Ok(common) => common,
                    Err(error) => return this.settings.status = Status::Failed(error),
                };
                this.settings.common = Some(common.clone());
                match build {
                    None => {
                        let draft = Draft {
                            memory: Some(common.memory_mib),
                            width: common.width.to_string(),
                            height: common.height.to_string(),
                            fullscreen: Some(common.fullscreen),
                            arguments: arguments::join(&common.arguments),
                            ..Draft::default()
                        };
                        this.fill_settings(draft, cx);
                    }
                    Some(id) => this.load_build_settings(id, cx),
                }
            },
        );
        self.load_runtimes(cx);
        if self.settings.locations.is_none() {
            self.request::<Locations>(
                json!({ "method": "preferences", "request": { "action": "locations" } }),
                cx,
                |this, reply, _| this.settings.locations = reply.ok(),
            );
        }
        cx.notify();
    }

    fn load_build_settings(&mut self, id: String, cx: &mut Context<Self>) {
        let request = json!({ "method": "profile_launch_settings", "id": id });
        self.request::<BuildSettings>(request, cx, move |this, reply, cx| {
            if this.settings.build.as_ref() != Some(&id) {
                return;
            }
            let values = match reply {
                Ok(values) => values,
                Err(error) => return this.settings.status = Status::Failed(error),
            };
            let name = this
                .profile(&id)
                .map(|build| build.name.clone())
                .unwrap_or_default();
            let draft = Draft {
                name,
                memory: values.memory.and_then(|memory| memory.parse().ok()),
                java: values.java,
                width: values.width.unwrap_or_default(),
                height: values.height.unwrap_or_default(),
                fullscreen: values.fullscreen.map(|value| value == "true"),
                arguments: values.arguments.unwrap_or_default(),
            };
            this.fill_settings(draft, cx);
        });
    }

    fn load_runtimes(&mut self, cx: &mut Context<Self>) {
        self.request::<Vec<JavaRuntime>>(
            json!({ "method": "java_runtimes" }),
            cx,
            |this, reply, _| match reply {
                Ok(runtimes) => this.settings.runtimes = runtimes,
                Err(error) => this.show_error("Не вдалося прочитати список Java.", error),
            },
        );
    }

    fn fill_settings(&mut self, draft: Draft, cx: &mut Context<Self>) {
        let form = &self.settings;
        for (input, value) in [
            (&form.name, &draft.name),
            (&form.width, &draft.width),
            (&form.height, &draft.height),
            (&form.arguments, &draft.arguments),
        ] {
            self.set_input(input, value.clone(), cx);
        }
        let form = &mut self.settings;
        form.memory = draft.memory;
        form.java = draft.java.clone();
        form.fullscreen = draft.fullscreen;
        form.saved = draft;
        form.status = Status::Ready;
        self.place_slider(cx);
    }

    /// Межі повзунка залежать від комп'ютера, тож він з'являється після відповіді ядра.
    fn place_slider(&mut self, cx: &mut Context<Self>) {
        let form = &mut self.settings;
        let common = form.common.as_ref();
        let most = common
            .and_then(|common| common.system_memory_mib)
            .map_or(UNKNOWN_MEMORY, |memory| memory / STEP * STEP)
            .max(LEAST + STEP);
        let value = form
            .memory
            .or(common.map(|common| common.memory_mib))
            .unwrap_or(LEAST);
        let state = cx.new(|_| {
            SliderState::new()
                .min(LEAST as f32)
                .max(most as f32)
                .step(STEP as f32)
                .default_value(value.clamp(LEAST, most) as f32)
        });
        let subscription = cx.subscribe(&state, |this, _, event, cx| {
            if let SliderEvent::Change(value) = event {
                this.settings.memory = Some(value.end() as u32);
                cx.notify();
            }
        });
        form.slider = Some((state, subscription));
    }

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        let form = &mut self.settings;
        let draft = form.draft(cx);
        if !matches!(form.status, Status::Ready) || problem(&draft, form.build.is_some()).is_some()
        {
            return;
        }
        form.status = Status::Saving;
        self.notice = None;
        match self.settings.build.clone() {
            None => {
                let size = window_size(&draft, false)
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                let request = json!({
                    "method": "save_launch_settings",
                    "values": {
                        "memory_mib": draft.memory,
                        "fullscreen": draft.fullscreen.unwrap_or_default(),
                        "width": size.0,
                        "height": size.1,
                        "arguments": arguments::split(&draft.arguments),
                    },
                });
                self.finish_saving(request, None, draft, cx);
            }
            Some(id) if draft.name != self.settings.saved.name => {
                let request = json!({ "method": "rename_profile", "id": id, "name": draft.name });
                self.request::<Value>(request, cx, move |this, reply, cx| {
                    if let Err(error) = reply {
                        this.settings.status = Status::Ready;
                        return this.show_error("Не вдалося перейменувати збірку.", error);
                    }
                    if this.settings.build.as_ref() == Some(&id) {
                        this.settings.saved.name = draft.name.clone();
                    }
                    this.refresh_library(cx);
                    this.save_build_settings(id, draft, cx);
                });
            }
            Some(id) => self.save_build_settings(id, draft, cx),
        }
        cx.notify();
    }

    fn save_build_settings(&mut self, id: String, draft: Draft, cx: &mut Context<Self>) {
        let request = json!({
            "method": "save_profile_launch_settings",
            "id": id,
            "memory": draft.memory.map(|memory| memory.to_string()).unwrap_or_default(),
            "java": draft.java.clone().unwrap_or_default(),
            "arguments": draft.arguments,
            "width": draft.width,
            "height": draft.height,
            "fullscreen": draft.fullscreen.map_or("", |on| if on { "true" } else { "false" }),
        });
        self.finish_saving(request, Some(id), draft, cx);
    }

    fn finish_saving(
        &mut self,
        request: Value,
        build: Option<String>,
        draft: Draft,
        cx: &mut Context<Self>,
    ) {
        self.request::<Value>(request, cx, move |this, reply, _| {
            let same = this.settings.build == build;
            if same {
                this.settings.status = Status::Ready;
            }
            match reply {
                Ok(_) if same => {
                    this.settings.saved = draft;
                    this.settings.just_saved = true;
                }
                Ok(_) => {}
                Err(error) => this.show_error("Не вдалося зберегти налаштування.", error),
            }
        });
    }

    pub(super) fn settings_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        self.page(
            self.settings_body(cx)
                .when(self.settings.is_ready(), |this| {
                    this.child(self.java_section(cx))
                        .child(self.other_section(cx))
                })
                .child(self.about_section(cx)),
        )
    }

    pub(super) fn options_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        self.page_under(
            Some(self.back_home(cx).into_any_element()),
            self.settings_body(cx),
        )
    }

    fn settings_body(&self, cx: &mut Context<Self>) -> Div {
        let body = div().pt(px(14.)).max_w(px(820.)).flex().flex_col();
        match &self.settings.status {
            Status::Loading => body.child(self.hint("Читаю налаштування…")),
            Status::Failed(error) => body
                .items_start()
                .gap(px(8.))
                .child(self.failure("Не вдалося прочитати налаштування.", error))
                .child(
                    self.link("settings-retry", "Спробувати ще раз")
                        .ml(px(-10.))
                        .on_click(cx.listener(|this, _, _, cx| this.load_settings(cx))),
                ),
            Status::Ready | Status::Saving => body.child(self.launch_section(cx)),
        }
    }

    /// Рядок налаштування: назва ліворуч, елемент керування праворуч.
    pub(super) fn setting(&self, label: impl Into<SharedString>) -> Div {
        div()
            .w_full()
            .min_h(px(58.))
            .py(px(8.))
            .flex()
            .items_center()
            .gap(px(20.))
            .border_b_1()
            .border_color(tone(self.palette().line, 0.25))
            .child(div().w(px(LABEL)).flex_shrink_0().child(label.into()))
    }

    fn launch_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let form = &self.settings;
        let build = form.build.is_some();
        let draft = form.draft(cx);
        let problem = problem(&draft, build);
        let changed = draft != form.saved;
        let saving = matches!(form.status, Status::Saving);
        div()
            .when(build, |this| {
                this.child(
                    self.setting("Назва").child(
                        self.field(Input::new(&form.name).appearance(false))
                            .flex_1()
                            .h(px(40.)),
                    ),
                )
            })
            .child(self.memory_setting(cx))
            .when(build, |this| this.child(self.build_java_setting(cx)))
            .child(self.window_setting(cx))
            .child(
                self.setting("Аргументи Java").child(
                    self.field(Input::new(&form.arguments).appearance(false))
                        .flex_1()
                        .h(px(40.)),
                ),
            )
            .child(
                div()
                    .h(px(76.))
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .child(
                        self.pill("settings-save")
                            .when(!changed || problem.is_some() || saving, |this| {
                                this.opacity(0.45).cursor_default()
                            })
                            .child(if saving {
                                "Зберігаю…"
                            } else {
                                "Зберегти"
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.save_settings(cx))),
                    )
                    .map(|this| match problem {
                        Some(problem) => this.child(problem),
                        None if form.just_saved && !changed => this.child(self.hint("Збережено")),
                        None => this,
                    }),
            )
    }

    fn memory_setting(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let form = &self.settings;
        let common = form.common.as_ref().map_or(0, |common| common.memory_mib);
        let recommended = form
            .common
            .as_ref()
            .and_then(|common| common.recommended_memory_mib)
            .filter(|memory| form.memory != Some(*memory));
        self.setting("Пам’ять для гри")
            .when(form.build.is_some(), |this| {
                this.child(
                    self.choice("memory-common", "Спільна", form.memory.is_none())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings.memory = None;
                            this.place_slider(cx);
                            cx.notify();
                        })),
                )
            })
            .children(form.slider.as_ref().map(|(slider, _)| {
                div()
                    .flex_1()
                    .min_w(px(120.))
                    .px(px(8.))
                    .child(Slider::new(slider).accessibility_label("Пам’ять для гри"))
            }))
            .child(
                div()
                    .w(px(76.))
                    .flex_shrink_0()
                    .text_right()
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(form.memory.is_none(), |this| {
                        this.text_color(rgb(self.palette().muted))
                    })
                    .child(text::gigabytes(form.memory.unwrap_or(common))),
            )
            .children(
                recommended
                    .filter(|_| form.build.is_none())
                    .map(|recommended| {
                        self.link(
                            "memory-recommended",
                            format!("Радимо {}", text::gigabytes(recommended)),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.settings.memory = Some(recommended);
                            this.place_slider(cx);
                            cx.notify();
                        }))
                    }),
            )
    }

    fn window_setting(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let form = &self.settings;
        let side = |input| {
            self.field(Input::new(input).appearance(false))
                .w(px(92.))
                .h(px(40.))
        };
        let modes = [
            ("mode-common", "Спільний", None),
            ("mode-window", "У вікні", Some(false)),
            ("mode-full", "На весь екран", Some(true)),
        ];
        let skipped = usize::from(form.build.is_none());
        self.setting("Вікно гри")
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .children(modes.into_iter().skip(skipped).map(|(id, label, mode)| {
                        self.choice(id, label, form.fullscreen == mode)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settings.fullscreen = mode;
                                cx.notify();
                            }))
                    })),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(side(&form.width))
                    .child(self.hint("×"))
                    .child(side(&form.height)),
            )
    }

    fn build_java_setting(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let java = self.settings.java.clone();
        self.setting("Java")
            .child(
                self.choice("java-common", "Спільна", java.is_none())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings.java = None;
                        cx.notify();
                    })),
            )
            .child(self.path_text(java.unwrap_or_default()))
            .child(
                self.link("java-own", "Вибрати файл")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.pick_path("Вибрати", false, cx, |this, path, _| {
                            this.settings.java = Some(path.to_string_lossy().into_owned());
                        });
                    })),
            )
    }

    fn path_text(&self, path: String) -> Div {
        self.hint(path).flex_1().min_w_0().truncate()
    }

    fn java_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .pt(px(18.))
            .child(heading("Java"))
            .child(
                self.hint("Лаунчер сам завантажить потрібну версію, коли вона знадобиться грі.")
                    .pt(px(4.)),
            )
            .children(JAVA.map(|major| self.java_row(major, cx)))
    }

    fn java_row(&self, major: u32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let form = &self.settings;
        let runtime = form
            .runtimes
            .iter()
            .find(|runtime| runtime.parsed_version == major);
        let found = form
            .found
            .as_ref()
            .filter(|(found, _)| *found == major)
            .map(|(_, runtimes)| runtimes);
        let id = major as usize;
        div()
            .child(
                self.setting(format!("Java {major}"))
                    .child(self.path_text(match runtime {
                        Some(runtime) => runtime.path.clone(),
                        None => "Не вибрано".to_owned(),
                    }))
                    .map(|this| {
                        if form.java_busy == Some(major) {
                            return this.child(spinner(("java-wait", id), 16., TEXT));
                        }
                        this.child(
                            div()
                                .flex()
                                .flex_shrink_0()
                                .child(self.link(("java-find", id), "Знайти").on_click(
                                    cx.listener(move |this, _, _, cx| this.find_java(major, cx)),
                                ))
                                .child(self.link(("java-pick", id), "Вибрати файл").on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.pick_path(
                                            "Вибрати",
                                            false,
                                            cx,
                                            move |this, path, cx| {
                                                this.use_java(major, path, cx);
                                            },
                                        );
                                    }),
                                ))
                                .child(self.link(("java-get", id), "Завантажити").on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        let request = json!({
                                            "method": "download_java_runtime",
                                            "major": major.to_string(),
                                        });
                                        this.change_java(major, request, cx);
                                    }),
                                )),
                        )
                    }),
            )
            .children(found.map(|runtimes| {
                div()
                    .py(px(8.))
                    .pl(px(LABEL + 8.))
                    .when(runtimes.is_empty(), |this| {
                        this.child(self.hint(format!("Java {major} на комп’ютері не знайдено.")))
                    })
                    .children(runtimes.iter().enumerate().map(|(index, runtime)| {
                        let path = PathBuf::from(&runtime.path);
                        control(SharedString::from(format!("java-{major}-{index}")))
                            .min_h(px(36.))
                            .px(px(10.))
                            .gap(px(12.))
                            .rounded(px(8.))
                            .hover(|style| style.bg(tone(TEXT, 0.06)))
                            .child(div().flex_shrink_0().child(runtime.version.clone()))
                            .child(self.path_text(runtime.path.clone()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.use_java(major, path.clone(), cx);
                            }))
                    }))
            }))
    }

    fn find_java(&mut self, major: u32, cx: &mut Context<Self>) {
        if self.settings.java_busy.is_some() {
            return;
        }
        self.settings.java_busy = Some(major);
        self.settings.found = None;
        let request = json!({ "method": "detect_java", "major": major.to_string() });
        self.request::<Vec<JavaRuntime>>(request, cx, move |this, reply, _| {
            this.settings.java_busy = None;
            match reply {
                Ok(runtimes) => this.settings.found = Some((major, runtimes)),
                Err(error) => this.show_error("Не вдалося пошукати Java.", error),
            }
        });
        cx.notify();
    }

    fn use_java(&mut self, major: u32, path: PathBuf, cx: &mut Context<Self>) {
        let request = json!({
            "method": "set_java_runtime", "major": major.to_string(), "path": path,
        });
        self.change_java(major, request, cx);
    }

    fn change_java(&mut self, major: u32, request: Value, cx: &mut Context<Self>) {
        if self.settings.java_busy.is_some() {
            return;
        }
        self.settings.java_busy = Some(major);
        self.notice = None;
        self.request::<Value>(request, cx, move |this, reply, cx| {
            this.settings.java_busy = None;
            match reply {
                Ok(_) => this.settings.found = None,
                Err(error) => this.show_error("Не вдалося змінити Java.", error),
            }
            this.load_runtimes(cx);
        });
        cx.notify();
    }

    fn other_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let form = &self.settings;
        let discord = form.common.as_ref().and_then(|common| common.discord_rpc);
        let folders = form.locations.iter().flat_map(|locations| {
            [
                ("Дані лаунчера", locations.data.clone()),
                ("Резервні копії бази", locations.backups.clone()),
            ]
        });
        div()
            .pt(px(34.))
            .child(heading("Інше"))
            .children(discord.map(|on| {
                self.setting("Статус у Discord")
                    .child(self.hint("Друзі бачать, у що ти граєш.").flex_1())
                    .child(
                        Switch::new("discord")
                            .checked(on)
                            .accessibility_label("Статус у Discord")
                            .color(rgb(self.palette().accent))
                            .on_change(cx.listener(|this, on: &bool, _, cx| {
                                this.set_discord(*on, cx);
                            })),
                    )
            }))
            .children(folders.enumerate().map(|(index, (label, path))| {
                let folder = PathBuf::from(&path);
                self.setting(label).child(self.path_text(path)).child(
                    self.link(("folder", index), "Відкрити")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_directory(&folder, cx);
                        })),
                )
            }))
    }

    fn set_discord(&mut self, on: bool, cx: &mut Context<Self>) {
        let store = move |this: &mut Self, on| {
            if let Some(common) = &mut this.settings.common {
                common.discord_rpc = Some(on);
            }
        };
        store(self, on);
        let request = json!({ "method": "set_discord_presence", "enabled": on });
        self.request::<Value>(request, cx, move |this, reply, _| {
            if let Err(error) = reply {
                store(this, !on);
                this.show_error("Не вдалося змінити статус у Discord.", error);
            }
        });
        cx.notify();
    }

    /// Назад до збірки, параметри якої відкрито.
    pub(super) fn back_home(&self, cx: &mut Context<Self>) -> impl IntoElement {
        control("back-home")
            .h(px(32.))
            .ml(px(-10.))
            .px(px(8.))
            .gap(px(6.))
            .rounded(px(8.))
            .hover(|style| style.bg(tone(TEXT, 0.08)))
            .child(icon("chevron-left", 16., TEXT))
            .child(
                self.selected()
                    .map(|build| build.name.clone())
                    .unwrap_or_default(),
            )
            .on_click(cx.listener(|this, _, _, cx| this.open(Page::Home, cx)))
    }
}

impl Settings {
    fn is_ready(&self) -> bool {
        matches!(self.status, Status::Ready | Status::Saving)
    }
}

#[cfg(test)]
mod tests {
    // `super::*` приніс би макрос `test` від GPUI.
    use super::{Draft, problem, window_size};

    fn sized(width: &str, height: &str) -> Draft {
        Draft {
            name: "Збірка".into(),
            width: width.into(),
            height: height.into(),
            ..Draft::default()
        }
    }

    #[test]
    fn window_size_is_validated() {
        assert_eq!(
            window_size(&sized("854", "480"), false),
            Ok(Some((854, 480)))
        );
        assert_eq!(window_size(&sized("", ""), true), Ok(None));
        for (width, height) in [
            ("", ""),
            ("0", "480"),
            ("854", ""),
            ("70000", "1"),
            ("a", "1"),
        ] {
            assert!(window_size(&sized(width, height), false).is_err());
        }
        assert!(window_size(&sized("854", ""), true).is_err());
    }

    #[test]
    fn a_build_needs_a_name_and_closed_quotes() {
        let mut draft = sized("", "");
        assert_eq!(problem(&draft, true), None);
        draft.arguments = "-a \"b".into();
        assert!(problem(&draft, true).is_some());
        draft = sized("", "");
        draft.name.clear();
        assert!(problem(&draft, true).is_some());
    }
}
