//! Сторінка проєкту з каталогу: обкладинка, опис, галерея та версії.

use gpui_kit::component::text::TextView;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::json;

use super::discover::{Kind, icon_key, preferred};
use super::home::{OVERLAP, round, title};
use super::{Launcher, MARGIN, Page, heading, icon, spinner};
use crate::markdown;
use crate::models::{Hit, ProjectInfo, ProjectVersion};
use crate::pictures::{Fit, Key, Source};
use crate::text;
use crate::theme::{TEXT, tone};

const SHOT: (f32, f32) = (214., 122.);

pub struct Project {
    pub hit: Hit,
    pub kind: Kind,
    info: Option<Result<ProjectInfo, String>>,
    body: SharedString,
    versions: Option<Result<Vec<ProjectVersion>, String>>,
    version: Option<String>,
    all_versions: bool,
}

impl Project {
    fn details(&self) -> Option<&ProjectInfo> {
        self.info.as_ref()?.as_ref().ok()
    }

    /// Обкладинка: головне зображення галереї.
    pub fn scene(&self) -> Option<Key> {
        let url = self.details()?.gallery.clone()?;
        Some((Source::Url(url), Fit::Scene))
    }
}

fn shot(url: &str) -> Key {
    let (width, height) = SHOT;
    let fit = Fit::Cover(width as u32 * 2, height as u32 * 2);
    (Source::Url(url.to_owned()), fit)
}

impl Launcher {
    pub(super) fn open_project(&mut self, hit: Hit, cx: &mut Context<Self>) {
        let kind = self.discover.kind;
        if let Some(url) = &hit.icon {
            self.want_picture(icon_key(url), cx);
        }
        self.discover.project = Some(Project {
            hit,
            kind,
            info: None,
            body: SharedString::default(),
            versions: None,
            version: None,
            all_versions: false,
        });
        self.notice = None;
        self.open(Page::Project, cx);
        self.load_project(cx);
    }

    fn load_project(&mut self, cx: &mut Context<Self>) {
        let Some(project) = &mut self.discover.project else {
            return;
        };
        let (id, kind) = (project.hit.id.clone(), project.kind);
        project.info = None;
        let request =
            json!({ "method": "discover", "action": "project", "project": id, "kind": kind.id() });
        self.request::<ProjectInfo>(request, cx, move |this, reply, cx| {
            let Some(project) = this.opened(&id) else {
                return;
            };
            let mut pictures = Vec::new();
            if let Ok(info) = &reply {
                project.body = markdown::clean(&info.body).into();
                pictures.extend(info.gallery_images.iter().map(|url| shot(url)));
            }
            project.info = Some(reply);
            pictures.extend(project.scene());
            for picture in pictures {
                this.want_picture(picture, cx);
            }
        });
        self.load_project_versions(cx);
    }

    /// Версії залежать від збірки, тож після її зміни список потрібен новий.
    pub(super) fn load_project_versions(&mut self, cx: &mut Context<Self>) {
        let build = self.selected().map(|build| build.id.clone());
        let Some(project) = &mut self.discover.project else {
            return;
        };
        let (id, kind) = (project.hit.id.clone(), project.kind);
        project.versions = None;
        project.version = None;
        let build = build.filter(|_| kind != Kind::Modpack);
        let request = json!({
            "method": "discover", "action": "versions",
            "project": id, "kind": kind.id(), "profile": build,
        });
        self.request::<Vec<ProjectVersion>>(request, cx, move |this, reply, _| {
            let current = this.selected().map(|build| build.id.clone());
            let Some(project) = this.opened(&id) else {
                return;
            };
            if kind != Kind::Modpack && current != build {
                return;
            }
            project.version = reply
                .as_ref()
                .ok()
                .and_then(|versions| Some(preferred(versions)?.id.clone()));
            project.versions = Some(reply);
        });
    }

    fn opened(&mut self, id: &str) -> Option<&mut Project> {
        self.discover
            .project
            .as_mut()
            .filter(|project| project.hit.id == id)
    }

    pub(super) fn project_page(
        &self,
        project: &Project,
        art_height: f32,
        window_height: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // Без обкладинки вгорі лишилося б порожнє місце.
        let top = if project.scene().is_some() {
            (art_height - OVERLAP).min(window_height * 0.5)
        } else {
            300.
        };
        let info = project.details();
        let license = info.and_then(|info| {
            [&info.license_id, &info.license]
                .into_iter()
                .find(|name| !name.is_empty() && !name.starts_with("LicenseRef"))
                .cloned()
        });
        let version = project.version.as_ref().and_then(|id| {
            let versions = project.versions.as_ref()?.as_ref().ok()?;
            versions.iter().find(|version| version.id == *id)
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_shrink_0()
                    .h(px(top))
                    .px(px(MARGIN))
                    .pt(px(64.))
                    .pb(px(32.))
                    .flex()
                    .flex_col()
                    .items_start()
                    .child(
                        super::control("project-back")
                            .h(px(32.))
                            .pl(px(8.))
                            .pr(px(14.))
                            .rounded_full()
                            .font_weight(FontWeight::SEMIBOLD)
                            .hover(|style| style.bg(black().opacity(0.5)))
                            .child(icon("chevron-left", 16., TEXT))
                            .child("До каталогу")
                            .ml(px(-10.))
                            .bg(black().opacity(0.3))
                            .gap(px(6.))
                            .text_color(rgb(TEXT))
                            .on_click(cx.listener(|this, _, _, cx| this.open_catalogue(cx))),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(18.))
                            .child(self.project_icon(project.hit.icon.as_deref(), 64.))
                            .child(
                                div()
                                    .min_w_0()
                                    .child(title(&project.hit.name, self.palette().shade)),
                            ),
                    )
                    .child(
                        div()
                            .pt(px(22.))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(self.project_action(project, cx))
                            .children(info.map(|info| {
                                let url = info.url.clone();
                                round("project-site", "external-link", "Відкрити на Modrinth")
                                    .on_click(move |_, _, cx| cx.open_url(&url))
                            })),
                    ),
            )
            .child(
                self.strip([
                    (
                        "Завантажень",
                        (project.hit.downloads > 0).then(|| text::count(project.hit.downloads)),
                    ),
                    ("Версія", version.map(|version| version.name.clone())),
                    (
                        "Оновлено",
                        info.map(|info| text::day(&info.updated))
                            .filter(|day| !day.is_empty()),
                    ),
                    ("Ліцензія", license),
                    (
                        "Автор",
                        Some(project.hit.author.clone()).filter(|name| !name.is_empty()),
                    ),
                ]),
            )
            .child(
                div()
                    .id("project-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(MARGIN))
                    .pt(px(26.))
                    .pb(px(40.))
                    .flex()
                    .items_start()
                    .gap(px(44.))
                    .child(self.project_text(project, cx))
                    .child(self.project_versions(project, cx)),
            )
    }

    fn project_action(&self, project: &Project, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette();
        let (kind, id) = (project.kind, project.hit.id.clone());
        if self.is_installing(kind, &id) {
            return self
                .still()
                .child(spinner("project-wait", 18., TEXT))
                .child("Встановлюю…")
                .into_any_element();
        }
        // Модпак можна поставити ще раз: вийде друга збірка.
        if kind != Kind::Modpack && self.is_installed(kind, &id) {
            return self
                .still()
                .child(icon("check", 18., palette.accent))
                .child("Встановлено")
                .into_any_element();
        }
        let ready = project.version.is_some();
        let version = project.version.clone();
        let label = match (kind, self.selected()) {
            (Kind::Modpack, _) => "Створити збірку".to_owned(),
            (_, Some(build)) if build.name.chars().count() <= 24 => {
                format!("Встановити в «{}»", build.name)
            }
            _ => "Встановити".to_owned(),
        };
        self.pill("project-install")
            .when(!ready, |this| this.opacity(0.45).cursor_default())
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                if version.is_some() {
                    this.install_project(kind, id.clone(), version.clone(), cx);
                }
            }))
            .into_any_element()
    }

    fn project_text(&self, project: &Project, cx: &mut Context<Self>) -> impl IntoElement {
        let column = div().flex_1().min_w_0().flex().flex_col().gap(px(18.));
        match &project.info {
            None => column
                .child(project.hit.description.clone())
                .child(self.hint("Завантажую опис…")),
            Some(Err(error)) => column
                .child(project.hit.description.clone())
                .child(self.failure("Не вдалося завантажити опис.", error))
                .child(
                    div().flex().child(
                        self.link("project-retry", "Спробувати ще раз")
                            .ml(px(-10.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.load_project(cx);
                                cx.notify();
                            })),
                    ),
                ),
            Some(Ok(info)) => column
                .when(!info.gallery_images.is_empty(), |this| {
                    this.child(self.project_gallery(info, cx))
                })
                .child(
                    TextView::markdown(
                        SharedString::from(format!("body-{}", project.hit.id)),
                        if project.body.trim().is_empty() {
                            info.description.clone().into()
                        } else {
                            project.body.clone()
                        },
                    )
                    .selectable(true)
                    // Адреси пише автор проєкту, тож відкриваються лише звичайні вебсторінки.
                    .on_link_click(|url, _, _, cx| {
                        if url.starts_with("https://") || url.starts_with("http://") {
                            cx.open_url(url);
                        }
                    }),
                ),
        }
    }

    fn project_gallery(&self, info: &ProjectInfo, cx: &mut Context<Self>) -> impl IntoElement {
        let (width, height) = SHOT;
        div()
            .id("project-gallery")
            .w_full()
            .overflow_x_scroll()
            .flex()
            .gap(px(12.))
            .children(info.gallery_images.iter().enumerate().map(|(index, url)| {
                let originals: Vec<_> = info
                    .gallery_originals
                    .iter()
                    .map(|url| Source::Url(url.clone()))
                    .collect();
                super::control(("project-shot", index))
                    .aria_label("Збільшити зображення")
                    .w(px(width + 4.))
                    .h(px(height + 4.))
                    .rounded(px(11.))
                    .bg(tone(TEXT, 0.06))
                    .hover(|style| style.opacity(0.85))
                    .children(self.pictures.get(&shot(url)).map(|picture| {
                        img(ImageSource::Render(picture))
                            .size_full()
                            .rounded(px(9.))
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.view_pictures(originals.clone(), index, cx);
                    }))
            }))
    }

    fn project_versions(&self, project: &Project, cx: &mut Context<Self>) -> impl IntoElement {
        const SHOWN: usize = 8;
        let palette = self.palette();
        let column = div().flex_shrink_0().w(px(290.));
        let note = |note: Div| div().pt(px(12.)).child(note);
        let header = div()
            .h(px(20.))
            .flex()
            .items_center()
            .justify_between()
            .child(heading("Версії"));
        let versions = match &project.versions {
            None => return column.child(header).child(note(self.hint("Шукаю версії…"))),
            Some(Err(error)) => {
                return column
                    .child(header)
                    .child(note(self.failure("Не вдалося отримати версії.", error)));
            }
            Some(Ok(versions)) => versions,
        };
        if versions.is_empty() {
            let text = match self.selected() {
                Some(build) if project.kind != Kind::Modpack => format!(
                    "Для збірки «{}» ({}, Minecraft {}) версій немає.",
                    build.name,
                    text::loader(&build.loader),
                    build.version
                ),
                _ => "Версій немає.".to_owned(),
            };
            return column.child(header).child(note(self.hint(text)));
        }
        let shown = if project.all_versions {
            versions.len().min(200)
        } else {
            SHOWN
        };
        column
            .child(
                header.when(versions.len() > SHOWN && !project.all_versions, |this| {
                    this.child(
                        self.link("all-versions", "Усі")
                            .mr(px(-8.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(project) = &mut this.discover.project {
                                    project.all_versions = true;
                                }
                                cx.notify();
                            })),
                    )
                }),
            )
            .child(div().h(px(8.)))
            .children(
                versions
                    .iter()
                    .take(shown)
                    .enumerate()
                    .map(|(index, version)| {
                        let id = version.id.clone();
                        let selected = project.version.as_ref() == Some(&version.id);
                        let channel = match version.channel.as_str() {
                            "beta" => Some("бета"),
                            "alpha" => Some("альфа"),
                            _ => None,
                        };
                        let games = version.game_versions.last().cloned().unwrap_or_default();
                        super::control(("version", index))
                            .w_full()
                            .h(px(42.))
                            .px(px(8.))
                            .mx(px(-10.))
                            .gap(px(10.))
                            .rounded(px(8.))
                            .map(|this| {
                                if selected {
                                    this.bg(tone(palette.accent, 0.18))
                                } else {
                                    this.hover(|style| style.bg(tone(TEXT, 0.06)))
                                }
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(version.name.clone()),
                            )
                            .children(channel.map(|channel| self.hint(channel).text_size(px(12.5))))
                            .child(self.hint(games).flex_shrink_0().text_size(px(12.5)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(project) = &mut this.discover.project {
                                    project.version = Some(id.clone());
                                }
                                cx.notify();
                            }))
                    }),
            )
    }
}
