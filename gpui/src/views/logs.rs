//! Логи збірки: поточна гра, попередні запуски та звіти про збої.
//!
//! Токени й ключі прибирає ядро ще до того, як текст потрапляє сюди, тож копіюється вже чистий.

use std::ops::Range;
use std::time::Duration;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::*;
use serde_json::json;

use super::{Launcher, MARGIN, Page, icon, icon_button};
use crate::log_text::{Level, LogText};
use crate::models::{CrashReport, LogFile};
use crate::theme::{TEXT, tone};

const LINE: f32 = 20.;
/// Гра пише рядки пачками, частіше оновлювати екран немає сенсу.
const LIVE_PAUSE: Duration = Duration::from_millis(400);
const WARNING: u32 = 0xFFD479;
const ERROR: u32 = 0xFF9A8F;
const LEVELS: [(Level, &str); 3] = [
    (Level::Info, "Усі рядки"),
    (Level::Warning, "Попередження й помилки"),
    (Level::Error, "Лише помилки"),
];

#[derive(Clone, PartialEq)]
enum Source {
    Live,
    File(LogFile),
}

enum Status {
    Loading,
    Failed(String),
    Ready,
}

pub struct Logs {
    pub query: Entity<InputState>,
    build: Option<String>,
    files: Vec<LogFile>,
    source: Source,
    status: Status,
    text: LogText,
    level: usize,
    /// Номери рядків, які пройшли пошук і рівень.
    shown: Vec<usize>,
    longest: Option<usize>,
    crash: Option<CrashReport>,
    copied: bool,
    /// Відповідь про інший файл чи збірку вже не потрібна.
    generation: u64,
    live_busy: bool,
    live_stale: bool,
    scroll: UniformListScrollHandle,
}

impl Logs {
    pub fn new(query: Entity<InputState>) -> Self {
        Self {
            query,
            build: None,
            files: Vec::new(),
            source: Source::Live,
            status: Status::Loading,
            text: LogText::default(),
            level: 0,
            shown: Vec::new(),
            longest: None,
            crash: None,
            copied: false,
            generation: 0,
            live_busy: false,
            live_stale: false,
            scroll: UniformListScrollHandle::new(),
        }
    }

    fn filter(&mut self, query: &str) {
        self.shown = self.text.find(query, LEVELS[self.level].0);
        self.longest = self.text.longest(&self.shown);
        self.copied = false;
    }
}

impl Launcher {
    /// Відкриває логи вибраної збірки: наживо, якщо гра працює, інакше останній запуск.
    pub(super) fn load_logs(&mut self, cx: &mut Context<Self>) {
        let Some((id, running)) = self
            .selected()
            .map(|build| (build.id.clone(), build.running))
        else {
            return;
        };
        self.logs.build = Some(id.clone());
        self.logs.files.clear();
        self.logs.generation += 1;
        self.logs.status = Status::Loading;
        self.logs.text = LogText::default();
        self.logs.shown.clear();
        self.logs.crash = None;
        self.logs.source = Source::Live;
        let generation = self.logs.generation;
        self.request::<Vec<LogFile>>(
            json!({ "method": "log_history", "id": id }),
            cx,
            move |this, reply, cx| {
                if this.logs.generation != generation {
                    return;
                }
                match reply {
                    Ok(files) => {
                        let last = files.iter().find(|file| file.is_latest()).or(files.first());
                        let source = match last {
                            Some(file) if !running => Source::File(file.clone()),
                            _ => Source::Live,
                        };
                        this.logs.files = files;
                        this.open_log(source, cx);
                    }
                    Err(error) => this.logs.status = Status::Failed(error),
                }
            },
        );
        cx.notify();
    }

    fn open_log(&mut self, source: Source, cx: &mut Context<Self>) {
        let Some(id) = self.logs.build.clone() else {
            return;
        };
        let logs = &mut self.logs;
        logs.generation += 1;
        logs.source = source.clone();
        logs.status = Status::Loading;
        logs.text = LogText::default();
        logs.shown.clear();
        logs.crash = None;
        logs.live_busy = false;
        logs.live_stale = false;
        let generation = logs.generation;
        cx.notify();
        let Source::File(file) = source else {
            return self.load_live(cx);
        };
        let text = self.core.call::<String>(json!({
            "method": "read_log", "id": id, "kind": file.log_type, "filename": file.filename,
        }));
        let text = cx.background_spawn(async move { text.await.map(LogText::new) });
        Self::receive(text, cx, move |this, reply, cx| {
            if this.logs.generation == generation {
                this.show_log(reply, cx);
            }
        });
        if file.is_crash() {
            self.request::<CrashReport>(
                json!({
                    "method": "analyze_crash", "id": id,
                    "kind": file.log_type, "filename": file.filename,
                }),
                cx,
                move |this, reply, _| {
                    if this.logs.generation == generation {
                        // Без підказки звіт однаково видно повністю.
                        this.logs.crash = reply.ok().filter(|crash| crash.detected);
                    }
                },
            );
        }
    }

    fn show_log(&mut self, reply: Result<LogText, String>, cx: &mut Context<Self>) {
        match reply {
            Ok(text) => {
                let first = !matches!(self.logs.status, Status::Ready);
                self.logs.status = Status::Ready;
                if !first && self.logs.text == text {
                    return;
                }
                // Хто відгорнув угору, той читає: за новими рядками не тягнемо.
                let follow = first || self.logs.scroll.is_scrolled_to_end() != Some(false);
                self.logs.text = text;
                self.filter_log(cx);
                if matches!(&self.logs.source, Source::File(file) if file.is_crash()) {
                    // Причина збою написана на початку звіту.
                    self.logs.scroll.scroll_to_item(0, ScrollStrategy::Top);
                } else if follow {
                    self.logs.scroll.scroll_to_bottom();
                }
            }
            Err(error) => self.logs.status = Status::Failed(error),
        }
    }

    pub(super) fn filter_log(&mut self, cx: &mut Context<Self>) {
        let query = self.logs.query.read(cx).value();
        self.logs.filter(&query);
        cx.notify();
    }

    fn load_live(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.logs.build.clone() else {
            return;
        };
        if self.logs.live_busy {
            self.logs.live_stale = true;
            return;
        }
        self.logs.live_busy = true;
        let generation = self.logs.generation;
        let live = self
            .core
            .call::<String>(json!({ "method": "log", "id": id }));
        let live = cx.background_spawn(async move { live.await.map(LogText::new) });
        cx.spawn(async move |this, cx| {
            let reply = live.await;
            let current = this
                .update(cx, |this, cx| {
                    let current = this.logs.generation == generation;
                    if current {
                        this.show_log(reply, cx);
                        cx.notify();
                    }
                    current
                })
                .unwrap_or(false);
            if !current {
                return;
            }
            cx.background_executor().timer(LIVE_PAUSE).await;
            this.update(cx, |this, cx| {
                if this.logs.generation != generation {
                    return;
                }
                this.logs.live_busy = false;
                if std::mem::take(&mut this.logs.live_stale) && this.page == Page::Logs {
                    this.load_live(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Гра дописала рядки.
    pub(super) fn on_log(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.page == Page::Logs
            && self.logs.build.as_deref() == Some(id)
            && self.logs.source == Source::Live
        {
            self.load_live(cx);
        }
    }

    /// Гра запустилася або завершилася: з'явилися нові файли.
    pub(super) fn refresh_log_files(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.page != Page::Logs || self.logs.build.as_deref() != Some(id) {
            return;
        }
        let id = id.to_owned();
        self.request::<Vec<LogFile>>(
            json!({ "method": "log_history", "id": id }),
            cx,
            move |this, reply, _| {
                if let Ok(files) = reply
                    && this.logs.build.as_ref() == Some(&id)
                {
                    this.logs.files = files;
                }
            },
        );
    }

    fn copy_log(&mut self, cx: &mut Context<Self>) {
        let text = self.logs.text.copy(&self.logs.shown);
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.logs.copied = true;
        cx.notify();
    }

    fn open_log_folder(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.logs.build.clone() else {
            return;
        };
        let folder = match &self.logs.source {
            Source::File(file) if file.is_crash() => "crash-reports",
            _ => "logs",
        };
        self.request::<std::path::PathBuf>(
            json!({ "method": "profile_folder", "id": id }),
            cx,
            move |this, reply, cx| match reply {
                Ok(path) => this.open_directory(&path.join(folder), cx),
                Err(error) => this.show_error("Не вдалося відкрити папку збірки.", error),
            },
        );
    }

    pub(super) fn logs_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let logs = &self.logs;
        let running = self.selected().is_some_and(|build| build.running);
        let live = if running {
            "Гра зараз"
        } else {
            "Після запуску лаунчера"
        };
        let sources = std::iter::once(live.into())
            .chain(logs.files.iter().map(|file| file.label().into()))
            .collect();
        let chosen = match &logs.source {
            Source::Live => 0,
            Source::File(file) => logs
                .files
                .iter()
                .position(|known| known == file)
                .map_or(0, |index| index + 1),
        };
        let tools = div()
            .flex_shrink_0()
            .pt(px(14.))
            .flex()
            .gap(px(10.))
            .child(
                self.field(Input::new(&logs.query).appearance(false))
                    .flex_1()
                    .min_w_0()
                    .h(px(40.))
                    .pl(px(14.))
                    .child(icon("search", 17., self.palette().muted)),
            )
            .child(self.menu(
                "log-level",
                LEVELS.map(|(_, label)| label.into()).to_vec(),
                logs.level,
                230.,
                cx,
                |this, index, _, cx| {
                    this.logs.level = index;
                    this.filter_log(cx);
                },
            ))
            .child(
                icon_button(
                    "log-copy",
                    if logs.copied { "check" } else { "copy" },
                    "Скопіювати показані рядки",
                )
                .size(px(40.))
                .on_click(cx.listener(|this, _, _, cx| this.copy_log(cx))),
            )
            .child(
                icon_button("log-folder", "folder", "Відкрити теку логів")
                    .size(px(40.))
                    .on_click(cx.listener(|this, _, _, cx| this.open_log_folder(cx))),
            );
        div()
            .size_full()
            .pt(px(76.))
            .px(px(MARGIN))
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(38.))
                    .flex_shrink_0()
                    .flex()
                    .child(self.back_home(cx)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .child(self.page_title(Page::Logs.label()).flex_1())
                    .child(self.menu(
                        "log-source",
                        sources,
                        chosen,
                        260.,
                        cx,
                        |this, index, _, cx| {
                            let source = match index.checked_sub(1) {
                                None => Source::Live,
                                Some(index) => match this.logs.files.get(index) {
                                    Some(file) => Source::File(file.clone()),
                                    None => return,
                                },
                            };
                            // Фільтр для одного запуску сховав би звіт про збій чи інший запуск.
                            this.logs.level = 0;
                            this.set_input(&this.logs.query, String::new(), cx);
                            this.open_log(source, cx);
                        },
                    )),
            )
            .child(tools)
            .children(logs.crash.as_ref().map(|crash| {
                div()
                    .flex_shrink_0()
                    .pt(px(14.))
                    .max_w(px(900.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crash.summary.clone()),
                    )
                    .child(self.hint(crash.suggestion.clone()))
            }))
            .child(self.log_lines(running, cx))
    }

    fn log_lines(&self, running: bool, cx: &mut Context<Self>) -> AnyElement {
        let logs = &self.logs;
        let note = |text: &'static str| self.hint(text).pt(px(20.)).into_any_element();
        match &logs.status {
            Status::Loading => return note("Читаю лог…"),
            Status::Failed(error) => {
                return div()
                    .pt(px(20.))
                    .child(self.failure("Не вдалося прочитати лог.", error))
                    .into_any_element();
            }
            Status::Ready if logs.text.is_empty() => {
                return note(match (&logs.source, running) {
                    (Source::Live, true) => "Гра ще нічого не написала.",
                    (Source::Live, false) if logs.files.is_empty() => {
                        "Логів ще немає. Вони з’являться після першої гри."
                    }
                    (Source::Live, false) => {
                        "Відколи відкрито лаунчер, цю збірку не запускали. Попередні запуски є у списку вгорі."
                    }
                    _ => "Файл порожній.",
                });
            }
            Status::Ready if logs.shown.is_empty() => {
                return note("Таких рядків немає. Зміни пошук або рівень.");
            }
            Status::Ready => {}
        }
        div()
            .flex_1()
            .min_h_0()
            .mt(px(14.))
            .mb(px(20.))
            .p(px(12.))
            .rounded(px(12.))
            .bg(black().opacity(0.3))
            .child(
                uniform_list(
                    "log",
                    logs.shown.len(),
                    cx.processor(|this, range: Range<usize>, _, _| this.log_rows(range)),
                )
                .track_scroll(&logs.scroll)
                .with_width_from_item(logs.longest)
                .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                .size_full(),
            )
            .into_any_element()
    }

    fn log_rows(&self, range: Range<usize>) -> Vec<AnyElement> {
        range
            .filter_map(|row| self.logs.shown.get(row))
            .map(|&index| {
                let (line, level) = self.logs.text.line(index);
                let color = match level {
                    Level::Info => tone(TEXT, 0.82),
                    Level::Warning => tone(WARNING, 1.),
                    Level::Error => tone(ERROR, 1.),
                };
                div()
                    .h(px(LINE))
                    .line_height(px(LINE))
                    .whitespace_nowrap()
                    .font_family("Consolas")
                    .text_size(px(13.))
                    .text_color(color)
                    // Табуляція не має власної ширини.
                    .child(line.replace('\t', "    "))
                    .into_any_element()
            })
            .collect()
    }
}
