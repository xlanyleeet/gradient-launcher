//! Нова збірка: назва, завантажувач модів і версія Minecraft.

use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use super::{Launcher, Page, control, heading, spinner};
use crate::models::Profile;
use crate::text;
use crate::theme::{TEXT, tone};

const LOADERS: [&str; 5] = ["vanilla", "fabric", "forge", "neoforge", "quilt"];

#[derive(Default)]
pub struct NewBuild {
    versions: Option<Result<Vec<String>, String>>,
    version: Option<String>,
    loader: usize,
    /// Найновіша версія завантажувача; `Some(None)`: для цієї версії гри його немає.
    loader_version: Option<Option<String>>,
    busy: bool,
    /// Збірки, які існували до створення: за ними видно, яка з них нова.
    before: Option<Vec<String>>,
    /// Назву вже використано, тож наступного разу поле має бути порожнім.
    name_used: bool,
}

impl NewBuild {
    pub fn take_created(&mut self, profiles: &[Profile]) -> Option<String> {
        let before = self.before.as_ref()?;
        let created = profiles
            .iter()
            .find(|profile| !before.contains(&profile.id))?
            .id
            .clone();
        self.before = None;
        self.name_used = true;
        Some(created)
    }

    /// Після зміни списку збірок треба відкрити ту, якої в ньому ще не було.
    fn expect(&mut self, profiles: &[Profile]) {
        self.before = Some(profiles.iter().map(|profile| profile.id.clone()).collect());
    }

    pub fn forget_expected(&mut self) {
        self.before = None;
    }

    pub fn known_versions(&self) -> &[String] {
        match &self.versions {
            Some(Ok(versions)) => versions,
            _ => &[],
        }
    }

    fn loader_id(&self) -> &'static str {
        LOADERS[self.loader]
    }

    fn is_ready(&self) -> bool {
        !self.busy
            && self.version.is_some()
            && (self.loader == 0 || matches!(self.loader_version, Some(Some(_))))
    }
}

impl Launcher {
    pub(super) fn open_new_build(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open(Page::NewBuild, cx);
        let clear = std::mem::take(&mut self.new_build.name_used);
        self.name_input.update(cx, |input, cx| {
            if clear {
                input.set_value("", window, cx);
            }
            input.focus(window, cx);
        });
        self.load_versions(cx);
    }

    pub(super) fn expect_new_build(&mut self) {
        let mut form = std::mem::take(&mut self.new_build);
        form.expect(self.profiles());
        self.new_build = form;
    }

    pub(super) fn load_versions(&mut self, cx: &mut Context<Self>) {
        if matches!(self.new_build.versions, Some(Ok(_))) {
            return;
        }
        self.new_build.versions = None;
        self.request::<Vec<String>>(
            json!({ "method": "game_versions" }),
            cx,
            |this, reply, cx| {
                if this.new_build.version.is_none() {
                    this.new_build.version =
                        reply.as_ref().ok().and_then(|all| all.first().cloned());
                }
                this.new_build.versions = Some(reply);
                this.check_loader(cx);
            },
        );
    }

    fn check_loader(&mut self, cx: &mut Context<Self>) {
        self.new_build.loader_version = None;
        let loader = self.new_build.loader_id();
        let Some(version) = self
            .new_build
            .version
            .clone()
            .filter(|_| loader != "vanilla")
        else {
            return;
        };
        self.request::<Vec<String>>(
            json!({ "method": "loader_versions", "loader": loader, "game_version": version }),
            cx,
            move |this, reply, _| {
                // Поки ядро відповідало, могли вибрати інше.
                let form = &mut this.new_build;
                if form.loader_id() != loader || form.version.as_ref() != Some(&version) {
                    return;
                }
                match reply {
                    Ok(versions) => form.loader_version = Some(versions.into_iter().next()),
                    Err(error) => {
                        this.show_error("Не вдалося отримати версії завантажувача.", error);
                    }
                }
            },
        );
    }

    pub(super) fn create_build(&mut self, cx: &mut Context<Self>) {
        if !self.new_build.is_ready() {
            return;
        }
        let name = self.name_input.read(cx).value().trim().to_owned();
        if name.is_empty() {
            self.show_error("Введи назву збірки.", String::new());
            cx.notify();
            return;
        }
        self.notice = None;
        self.new_build.busy = true;
        self.expect_new_build();
        self.request::<Value>(
            json!({
                "method": "create_profile",
                "name": name,
                "version": self.new_build.version,
                "loader": self.new_build.loader_id(),
                "loader_version": self.new_build.loader_version.clone().flatten(),
            }),
            cx,
            |this, reply, cx| {
                this.new_build.busy = false;
                if let Err(error) = reply {
                    this.new_build.forget_expected();
                    this.show_error("Не вдалося створити збірку.", error);
                }
                this.refresh_library(cx);
            },
        );
        cx.notify();
    }

    pub(super) fn create_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let form = &self.new_build;
        let ready = form.is_ready() && !self.name_input.read(cx).value().trim().is_empty();
        self.page(
            div()
                .pt(px(24.))
                .max_w(px(820.))
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(heading("Назва"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(16.))
                        .child(
                            self.field(Input::new(&self.name_input).appearance(false))
                                .flex_1(),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_shrink_0()
                                .gap(px(8.))
                                .child(self.link("from-modpack", "Модпак із каталогу").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.discover.show_modpacks();
                                        this.open_catalogue(cx);
                                    }),
                                ))
                                .child(self.link("from-import", "Імпорт").on_click(
                                    cx.listener(|this, _, _, cx| this.open(Page::Import, cx)),
                                )),
                        ),
                )
                .child(heading("Завантажувач модів").pt(px(14.)))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .children((0..LOADERS.len()).map(|index| {
                            self.choice(
                                ("loader", index),
                                text::loader(LOADERS[index]),
                                index == form.loader,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.new_build.loader = index;
                                    this.check_loader(cx);
                                    cx.notify();
                                },
                            ))
                        })),
                )
                .child(self.loader_note())
                .child(heading("Версія Minecraft").pt(px(14.)))
                .child(self.versions(cx))
                .child(
                    div().pt(px(18.)).flex().child(
                        self.pill("create")
                            .when(!ready, |this| this.opacity(0.45).cursor_default())
                            .when(form.busy, |this| {
                                this.child(spinner("create-wait", 18., self.palette().on_accent))
                            })
                            .child(if form.busy {
                                "Створюю…"
                            } else {
                                "Створити"
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.create_build(cx))),
                    ),
                ),
        )
    }

    fn loader_note(&self) -> Div {
        let form = &self.new_build;
        let name = text::loader(form.loader_id());
        let version = form.version.as_deref().unwrap_or_default();
        self.hint(match &form.loader_version {
            _ if form.loader == 0 => "Гра без модів.".to_owned(),
            Some(Some(loader)) => format!("Встановиться {name} {loader}."),
            Some(None) => format!("{name} не підтримує Minecraft {version}. Вибери іншу версію."),
            None => format!("Шукаю {name} для Minecraft {version}…"),
        })
    }

    fn versions(&self, cx: &mut Context<Self>) -> AnyElement {
        match &self.new_build.versions {
            None => self.hint("Завантажую список версій…").into_any_element(),
            Some(Err(error)) => div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(6.))
                .child(text::explain(error).unwrap_or("Не вдалося отримати список версій."))
                .child(self.hint(error.clone()).text_size(px(12.5)).line_clamp(3))
                .child(
                    self.link("versions-retry", "Спробувати ще раз")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.load_versions(cx);
                            cx.notify();
                        })),
                )
                .into_any_element(),
            Some(Ok(versions)) => div()
                .id("versions")
                .max_h(px(208.))
                .overflow_y_scroll()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .children(versions.iter().enumerate().map(|(index, version)| {
                    let selected = self.new_build.version.as_ref() == Some(version);
                    let value = version.clone();
                    self.choice(("version", index), version.clone(), selected)
                        .w(px(84.))
                        .justify_center()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.new_build.version = Some(value.clone());
                            this.check_loader(cx);
                            cx.notify();
                        }))
                }))
                .into_any_element(),
        }
    }

    pub(super) fn choice(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        selected: bool,
    ) -> Stateful<Div> {
        let accent = self.palette().accent;
        control(id)
            .h(px(36.))
            .px(px(14.))
            .rounded(px(9.))
            .map(|this| {
                if selected {
                    this.bg(tone(accent, 0.3)).font_weight(FontWeight::SEMIBOLD)
                } else {
                    this.bg(tone(TEXT, 0.07))
                        .hover(|style| style.bg(tone(TEXT, 0.13)))
                }
            })
            .child(label.into())
    }
}
