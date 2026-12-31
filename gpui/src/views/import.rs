//! Імпорт: файл модпака або збірки з іншого лаунчера. Ядро копіює, оригінал лишається на місці.

use std::collections::HashMap;
use std::path::PathBuf;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use super::{Launcher, Page, control, heading, icon, spinner};
use crate::theme::{TEXT, tone};

/// Назва в протоколі, назва на екрані й підказка, яку теку шукати.
const LAUNCHERS: [(&str, &str, &str); 5] = [
    (
        "PrismLauncher",
        "Prism Launcher",
        "Вибери теку Prism Launcher: у ній лежить prismlauncher.cfg.",
    ),
    (
        "MultiMC",
        "MultiMC",
        "Вибери теку MultiMC: у ній лежить multimc.cfg.",
    ),
    (
        "ATLauncher",
        "ATLauncher",
        "Вибери теку ATLauncher: у ній є тека instances.",
    ),
    (
        "GDLauncher",
        "GDLauncher",
        "Вибери теку GDLauncher: у ній є тека instances.",
    ),
    (
        "Curseforge",
        "CurseForge",
        "Вибери теку minecraft із CurseForge: у ній є тека Instances.",
    ),
];

#[derive(PartialEq)]
enum Copy {
    Running,
    Done,
}

#[derive(Default)]
pub struct Import {
    launcher: usize,
    base: Option<PathBuf>,
    /// Збірки, які ядро знайшло у вибраній теці.
    found: Option<Result<Vec<String>, String>>,
    copies: HashMap<String, Copy>,
    file_busy: bool,
    /// Відповідь про попередню теку вже не потрібна.
    generation: u64,
}

impl Launcher {
    fn choose_launcher(&mut self, launcher: usize, base: Option<PathBuf>, cx: &mut Context<Self>) {
        let generation = self.import.generation + 1;
        self.import = Import {
            launcher,
            base: base.clone(),
            generation,
            file_busy: self.import.file_busy,
            ..Import::default()
        };
        if let Some(base) = base {
            let request = json!({
                "method": "import_sources", "launcher": LAUNCHERS[launcher].0, "base": base,
            });
            self.request::<Vec<String>>(request, cx, move |this, reply, _| {
                if this.import.generation == generation {
                    this.import.found = Some(reply);
                }
            });
        }
        cx.notify();
    }

    fn import_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let is_pack = path
            .extension()
            .is_some_and(|kind| kind.eq_ignore_ascii_case("mrpack"));
        if !is_pack {
            return self.show_error("Потрібен файл із розширенням .mrpack.", String::new());
        }
        self.notice = None;
        self.import.file_busy = true;
        self.expect_new_build();
        self.request::<Value>(
            json!({ "method": "import", "path": path }),
            cx,
            |this, reply, cx| {
                this.import.file_busy = false;
                if let Err(error) = reply {
                    this.new_build.forget_expected();
                    this.show_error("Не вдалося встановити модпак із файлу.", error);
                }
                this.refresh_library(cx);
            },
        );
    }

    fn import_build(&mut self, folder: String, cx: &mut Context<Self>) {
        let Some(base) = self.import.base.clone() else {
            return;
        };
        if self.import.copies.contains_key(&folder) {
            return;
        }
        self.notice = None;
        self.import.copies.insert(folder.clone(), Copy::Running);
        let generation = self.import.generation;
        let request = json!({
            "method": "import_profile",
            "launcher": LAUNCHERS[self.import.launcher].0,
            "base": base,
            "folder": folder,
        });
        self.request::<Value>(request, cx, move |this, reply, cx| {
            let same = this.import.generation == generation;
            match reply {
                Ok(_) if same => {
                    this.import.copies.insert(folder, Copy::Done);
                }
                Ok(_) => {}
                Err(error) => {
                    if same {
                        this.import.copies.remove(&folder);
                    }
                    this.show_error("Не вдалося імпортувати збірку.", error);
                }
            }
            this.refresh_library(cx);
        });
        cx.notify();
    }

    pub(super) fn import_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let import = &self.import;
        let back = control("back-new-build")
            .h(px(32.))
            .ml(px(-10.))
            .px(px(8.))
            .gap(px(6.))
            .rounded(px(8.))
            .hover(|style| style.bg(tone(TEXT, 0.08)))
            .child(icon("chevron-left", 16., TEXT))
            .child(Page::NewBuild.label())
            .on_click(cx.listener(|this, _, window, cx| this.open_new_build(window, cx)));
        let body =
            div()
                .pt(px(20.))
                .max_w(px(820.))
                .flex()
                .flex_col()
                .items_start()
                .gap(px(12.))
                .child(heading("Модпак із файлу"))
                .child(self.hint("Файл .mrpack стане новою збіркою."))
                .child(if import.file_busy {
                    self.still()
                        .child(spinner("import-file-wait", 18., TEXT))
                        .child("Читаю файл…")
                        .into_any_element()
                } else {
                    self.pill("import-file")
                        .child("Вибрати файл")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.pick_path("Вибрати", false, cx, |this, path, cx| {
                                this.import_file(path, cx);
                            });
                        }))
                        .into_any_element()
                })
                .child(heading("З іншого лаунчера").pt(px(20.)))
                .child(self.hint("Збірка копіюється, а в тому лаунчері нічого не змінюється."))
                .child(div().flex().flex_wrap().gap(px(8.)).children(
                    LAUNCHERS.iter().enumerate().map(|(index, launcher)| {
                        self.choice(("launcher", index), launcher.1, index == import.launcher)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.choose_launcher(index, None, cx);
                            }))
                    }),
                ))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(
                            self.hint(match &import.base {
                                Some(base) => base.to_string_lossy().into_owned(),
                                None => LAUNCHERS[import.launcher].2.to_owned(),
                            })
                            .min_w_0()
                            .truncate(),
                        )
                        .child(
                            self.link("import-folder", "Вибрати теку")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let launcher = this.import.launcher;
                                    this.pick_path(
                                        "Вибрати",
                                        true,
                                        cx,
                                        move |this, path, cx| {
                                            this.choose_launcher(launcher, Some(path), cx);
                                        },
                                    );
                                })),
                        ),
                )
                .children(import.base.as_ref().map(|_| self.import_list(cx)));
        self.page_under(Some(back.into_any_element()), body)
    }

    fn import_list(&self, cx: &mut Context<Self>) -> Div {
        let list = div().w_full();
        match &self.import.found {
            None => list.child(self.hint("Шукаю збірки…")),
            Some(Err(error)) => list.child(self.failure("У цій теці збірок не знайдено.", error)),
            Some(Ok(found)) if found.is_empty() => {
                list.child(self.hint("У цій теці немає збірок, які можна імпортувати."))
            }
            Some(Ok(found)) => list.children(found.iter().enumerate().map(|(index, folder)| {
                let name = folder.clone();
                div()
                    .h(px(52.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .border_b_1()
                    .border_color(tone(self.palette().line, 0.25))
                    .child(div().flex_1().min_w_0().truncate().child(folder.clone()))
                    .map(|this| match self.import.copies.get(folder) {
                        Some(Copy::Running) => this
                            .child(spinner(("import-wait", index), 14., TEXT))
                            .child("Копіюю…"),
                        Some(Copy::Done) => this
                            .child(icon("check", 15., self.palette().accent))
                            .child(self.hint("Додано")),
                        None => this.child(
                            self.link(("import", index), "Імпортувати")
                                .aria_label(format!("Імпортувати {folder}"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.import_build(name.clone(), cx);
                                })),
                        ),
                    })
            })),
        }
    }
}
