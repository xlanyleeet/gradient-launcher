//! Уміст збірки: моди, пакети ресурсів, шейдери та їхні оновлення.

use gpui_kit::*;

use super::{Launcher, icon, icon_button, spinner};
use crate::models::{ContentItem, Profile};
use crate::text;
use crate::theme::{TEXT, tone};

impl Launcher {
    pub(super) fn mods_page(&self, build: &Profile, cx: &mut Context<Self>) -> impl IntoElement {
        let details = self.details_of(&build.id);
        let content = details.and_then(|details| details.content.as_ref());
        let body = div().pt(px(8.)).max_w(px(900.));
        self.page(match content {
            None => body.child(self.hint("Читаю папку збірки…")),
            Some(Err(error)) => body.child(self.failure("Не вдалося прочитати моди.", error)),
            Some(Ok(items)) if items.is_empty() => body.child(self.hint(format!(
                "У збірці «{}» поки немає модів. Додавати їх звідси ще не можна.",
                build.name
            ))),
            Some(Ok(items)) => body
                .child(self.hint(format!("Збірка «{}»", build.name)).pb(px(12.)))
                .children(
                    items
                        .iter()
                        .enumerate()
                        .map(|(index, item)| self.content_row(build, index, item, cx)),
                ),
        })
    }

    pub(super) fn failure(&self, what: &'static str, error: &str) -> Div {
        div().child(text::explain(error).unwrap_or(what)).child(
            self.hint(error.to_owned())
                .text_size(px(12.5))
                .line_clamp(3),
        )
    }

    /// Один файл. Ядро повідомляє, що оновлення є, але не каже, яка версія нова, тож тут установлена.
    pub(super) fn content_row(
        &self,
        build: &Profile,
        index: usize,
        item: &ContentItem,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = self.palette();
        let note = match (item.enabled, item.kind.as_str()) {
            (false, _) => "Вимкнено",
            (_, "resourcepack") => "Пакет ресурсів",
            (_, "shaderpack") => "Шейдер",
            (_, "datapack") => "Пакет даних",
            _ => "",
        };
        let action = if !item.can_update() {
            div().w(px(24.)).into_any_element()
        } else if self.is_item_updating(&build.id, &item.path) {
            div()
                .size(px(32.))
                .mr(px(-8.))
                .flex()
                .items_center()
                .justify_center()
                .child(spinner(("updating", index), 16., palette.accent))
                .into_any_element()
        } else if build.running {
            // Під час гри ядро не дає змінювати файли.
            div()
                .w(px(24.))
                .flex()
                .justify_end()
                .child(icon("download", 16., palette.muted).opacity(0.5))
                .into_any_element()
        } else {
            let (id, path) = (build.id.clone(), item.path.clone());
            icon_button(
                ("update", index),
                "download",
                format!("Оновити {}", item.name),
            )
            .mr(px(-8.))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.update_item(id.clone(), path.clone(), cx);
            }))
            .into_any_element()
        };
        let small = |text: String| self.hint(text).flex_shrink_0().text_size(px(12.5));
        div()
            .h(px(46.))
            .flex()
            .items_center()
            .gap(px(12.))
            .border_b_1()
            .border_color(tone(palette.line, 0.25))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tone(TEXT, if item.enabled { 1. } else { 0.6 }))
                    .child(item.name.clone()),
            )
            .child(small(note.to_owned()).flex_1())
            .child(
                small(item.version.clone().unwrap_or_default())
                    .max_w(px(180.))
                    .truncate(),
            )
            .child(action)
    }
}
