//! Знімки вибраної збірки: сітка, копіювання та видалення в кошик.

use std::ops::Range;
use std::path::{Path, PathBuf};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::viewer::Viewer;
use super::{Launcher, MARGIN, Page, SIDEBAR, control, icon};
use crate::core_client::background;
use crate::models::Screenshot;
use crate::pictures::{Fit, Key, Source};
use crate::recycle::recycle;
use crate::theme::{TEXT, tone};

const GAP: f32 = 12.;

fn thumb(path: &Path) -> Key {
    (Source::File(path.to_owned()), Fit::Cover(800, 450))
}

impl Launcher {
    pub(super) fn screenshots_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let shots = self
            .selected()
            .and_then(|build| self.details_of(&build.id))
            .and_then(|details| details.screenshots.as_ref());
        div()
            .size_full()
            .pt(px(76.))
            .px(px(MARGIN))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(self.page_title(Page::Screenshots.label()).flex_1())
                    .when(
                        matches!(shots, Some(Ok(shots)) if !shots.is_empty()),
                        |this| {
                            this.child(self.link("shots-folder", "Відкрити теку").on_click(
                                cx.listener(|this, _, _, cx| {
                                    if let Some(folder) = this.shots_folder() {
                                        this.open_directory(&folder, cx);
                                    }
                                }),
                            ))
                        },
                    )
                    .children(self.selected().map(|build| self.build_menu(build, cx))),
            )
            .child(match (self.selected(), shots) {
                (None, _) => self
                    .hint(
                        self.why_no_build("Збірок ще немає. Створи першу, і її знімки будуть тут."),
                    )
                    .pt(px(20.))
                    .into_any_element(),
                (_, None) => self.hint("Читаю знімки…").pt(px(20.)).into_any_element(),
                (_, Some(Err(error))) => div()
                    .pt(px(20.))
                    .child(self.failure("Не вдалося прочитати знімки.", error))
                    .into_any_element(),
                (_, Some(Ok(shots))) if shots.is_empty() => self
                    .hint("Знімків ще немає. У грі їх робить клавіша F2.")
                    .pt(px(20.))
                    .into_any_element(),
                (_, Some(Ok(shots))) => self.shots_grid(shots.len(), cx).into_any_element(),
            })
    }

    fn shots(&self) -> &[Screenshot] {
        self.selected()
            .and_then(|build| self.details_of(&build.id))
            .and_then(|details| details.screenshots.as_ref()?.as_ref().ok())
            .map_or(&[], Vec::as_slice)
    }

    fn shots_folder(&self) -> Option<PathBuf> {
        Some(self.shots().first()?.path.parent()?.to_owned())
    }

    fn shots_grid(&self, count: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let width = f32::from(self.view_size.width) - SIDEBAR - MARGIN * 2.;
        let columns = if width > 1000. { 3 } else { 2 };
        let side = (width - GAP * (columns - 1) as f32) / columns as f32;
        let height = side * 9. / 16.;
        uniform_list(
            "shots",
            count.div_ceil(columns),
            cx.processor(move |this, rows: Range<usize>, _, cx| {
                rows.map(|row| {
                    let cells = row * columns..((row + 1) * columns).min(this.shots().len());
                    div()
                        .h(px(height + GAP))
                        .flex()
                        .gap(px(GAP))
                        .children(cells.map(|index| {
                            this.shot(index, cx)
                                .w(px(side))
                                .h(px(height))
                                .into_any_element()
                        }))
                })
                .collect()
            }),
        )
        .flex_1()
        .min_h_0()
        .mt(px(18.))
    }

    fn shot(&mut self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let Some(shot) = self.shots().get(index) else {
            return control(("shot", index));
        };
        let name = shot.filename.clone();
        let key = thumb(&shot.path);
        self.want_picture(key.clone(), cx);
        control(("shot", index))
            .aria_label(format!("Відкрити знімок {name}"))
            .justify_center()
            .rounded(px(10.))
            .bg(tone(TEXT, 0.06))
            .hover(|style| style.opacity(0.85))
            .map(|this| match self.pictures.get(&key) {
                Some(picture) => this.child(
                    img(ImageSource::Render(picture))
                        .size_full()
                        .rounded(px(8.)),
                ),
                None if self.pictures.is_failed(&key) => {
                    this.child(icon("image", 28., self.palette().muted))
                }
                None => this,
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                let pictures = this
                    .shots()
                    .iter()
                    .map(|shot| Source::File(shot.path.clone()))
                    .collect();
                this.view_pictures(pictures, index, cx);
            }))
    }

    /// Дії під відкритим знімком.
    pub(super) fn shot_tools(
        &self,
        path: &Path,
        viewer: &Viewer,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let row = div()
            .id("shot-tools")
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(16.))
            .h(px(40.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(8.))
            // Клацання повз кнопку не має закривати знімок.
            .on_click(|_, _, cx| cx.stop_propagation());
        let (copied, shown, deleted) = (path.to_owned(), path.to_owned(), path.to_owned());
        if viewer.confirming {
            return row
                .child(div().pr(px(8.)).child("Перемістити цей знімок у кошик?"))
                .child(
                    self.link("shot-delete-yes", "У кошик")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.delete_shot(deleted.clone(), cx);
                        })),
                )
                .child(
                    self.link("shot-delete-no", "Скасувати")
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.confirm_deleting(false, cx);
                        })),
                );
        }
        row.child(self.hint(name).pr(px(8.)))
            .child(
                self.link(
                    "shot-copy",
                    if viewer.copied {
                        "Скопійовано"
                    } else {
                        "Копіювати"
                    },
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.copy_shot(copied.clone(), cx);
                })),
            )
            .child(
                self.link("shot-show", "Показати в теці")
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        cx.reveal_path(&shown);
                    }),
            )
            .child(
                self.link("shot-delete", "Видалити")
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.confirm_deleting(true, cx);
                    })),
            )
    }

    fn copy_shot(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let bytes = background({
            let path = path.clone();
            async move {
                tokio::fs::read(path)
                    .await
                    .map_err(|error| error.to_string())
            }
        });
        Self::receive(bytes, cx, move |this, bytes, cx| {
            let bytes = match bytes.unwrap_or_else(|| Err(String::new())) {
                Ok(bytes) => bytes,
                Err(error) => return this.show_error("Не вдалося скопіювати знімок.", error),
            };
            let jpeg = path
                .extension()
                .is_some_and(|kind| !kind.eq_ignore_ascii_case("png"));
            let format = if jpeg {
                ImageFormat::Jpeg
            } else {
                ImageFormat::Png
            };
            let image = Image::from_bytes(format, bytes);
            cx.write_to_clipboard(ClipboardItem::new_image(&image));
            if let Some(viewer) = &mut this.viewer {
                viewer.copied = viewer.shows(&path);
            }
        });
    }

    fn delete_shot(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        // Видаляємо лише те, що ядро назвало знімком цієї збірки.
        if !self.shots().iter().any(|shot| shot.path == path) {
            return;
        }
        let Some(build) = self.selected().map(|build| build.id.clone()) else {
            return;
        };
        self.confirm_deleting(false, cx);
        let removal = background({
            let path = path.clone();
            async move {
                tokio::task::spawn_blocking(move || recycle(&path))
                    .await
                    .unwrap_or_else(|error| Err(error.to_string()))
            }
        });
        Self::receive(removal, cx, move |this, reply, cx| {
            match reply.unwrap_or_else(|| Err(String::new())) {
                Ok(()) => {
                    if let Some(viewer) = &mut this.viewer
                        && !viewer.remove(&path)
                    {
                        this.viewer = None;
                    }
                    this.turn_picture(0, cx);
                }
                Err(error) => this.show_error("Не вдалося видалити знімок.", error),
            }
            this.refresh_content(build, cx);
        });
    }
}
