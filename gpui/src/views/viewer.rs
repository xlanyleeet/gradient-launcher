//! Перегляд картинки на все вікно.

use std::path::Path;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::home::round;
use super::{Launcher, spinner};
use crate::pictures::{Fit, Key, Source};
use crate::theme::TEXT;

pub struct Viewer {
    pictures: Vec<Source>,
    index: usize,
    /// Чи питаємо зараз, видаляти знімок чи ні.
    pub confirming: bool,
    pub copied: bool,
}

impl Viewer {
    /// Знімок, якщо відкрито саме його, а не картинку з каталогу.
    fn file(&self) -> Option<&Path> {
        match self.pictures.get(self.index)? {
            Source::File(path) => Some(path),
            Source::Url(_) => None,
        }
    }

    pub fn shows(&self, path: &Path) -> bool {
        self.file() == Some(path)
    }

    /// Прибирає видалений знімок. `false`: показувати більше нічого.
    pub fn remove(&mut self, path: &Path) -> bool {
        let gone = |source: &Source| matches!(source, Source::File(file) if file == path);
        if let Some(position) = self.pictures.iter().position(gone) {
            self.pictures.remove(position);
            if position < self.index || self.index == self.pictures.len() {
                self.index = self.index.saturating_sub(1);
            }
        }
        !self.pictures.is_empty()
    }

    fn key(&self) -> Option<Key> {
        Some((
            self.pictures.get(self.index)?.clone(),
            Fit::Within(2560, 1440),
        ))
    }
}

impl Launcher {
    pub(super) fn view_pictures(
        &mut self,
        pictures: Vec<Source>,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        self.viewer = Some(Viewer {
            pictures,
            index,
            confirming: false,
            copied: false,
        });
        self.turn_picture(0, cx);
    }

    pub(super) fn turn_picture(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        if let Some(index) = viewer.index.checked_add_signed(step)
            && index < viewer.pictures.len()
        {
            viewer.index = index;
            viewer.confirming = false;
            viewer.copied = false;
        }
        if let Some(key) = viewer.key() {
            self.want_picture(key, cx);
        }
        cx.notify();
    }

    pub(super) fn confirm_deleting(&mut self, confirming: bool, cx: &mut Context<Self>) {
        if let Some(viewer) = &mut self.viewer {
            viewer.confirming = confirming;
        }
        cx.notify();
    }

    pub(super) fn viewer(&self, viewer: &Viewer, cx: &mut Context<Self>) -> impl IntoElement {
        let key = viewer.key();
        let picture = key.as_ref().and_then(|key| self.pictures.get(key));
        let failed = key.is_some_and(|key| self.pictures.is_failed(&key));
        let last = viewer.index + 1 >= viewer.pictures.len();
        div()
            .id("viewer")
            .absolute()
            .inset_0()
            .occlude()
            .bg(black().opacity(0.88))
            .flex()
            .items_center()
            .justify_center()
            .px(px(88.))
            .pt(px(56.))
            .pb(px(if viewer.file().is_some() { 72. } else { 56. }))
            .on_click(cx.listener(|this, _, _, cx| {
                this.viewer = None;
                cx.notify();
            }))
            .map(|this| match picture {
                Some(picture) => this.child(
                    img(ImageSource::Render(picture))
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                ),
                None if failed => this.child("Не вдалося відкрити зображення."),
                None => this.child(spinner("viewer-wait", 24., TEXT)),
            })
            .children(viewer.file().map(|path| self.shot_tools(path, viewer, cx)))
            .when(viewer.index > 0, |this| {
                this.child(
                    round("viewer-back", "chevron-left", "Попереднє зображення")
                        .absolute()
                        .left(px(20.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.turn_picture(-1, cx);
                        })),
                )
            })
            .when(!last, |this| {
                this.child(
                    round("viewer-next", "chevron-right", "Наступне зображення")
                        .absolute()
                        .right(px(20.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.turn_picture(1, cx);
                        })),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Source, Viewer};

    #[test]
    fn the_next_picture_replaces_a_removed_one() {
        let mut viewer = Viewer {
            pictures: ["a", "b", "c"]
                .map(|name| Source::File(name.into()))
                .to_vec(),
            index: 1,
            confirming: false,
            copied: false,
        };
        assert!(viewer.remove("b".as_ref()) && viewer.shows("c".as_ref()));
        assert!(viewer.remove("c".as_ref()) && viewer.shows("a".as_ref()));
        assert!(!viewer.remove("a".as_ref()));
    }
}
