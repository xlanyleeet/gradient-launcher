//! Моди: вміст збірки з оновленнями та каталог.

use gpui_kit::*;

use super::{Launcher, MARGIN, Page, icon, icon_button, spinner};
use crate::models::{ContentItem, Profile};
use crate::text;
use crate::theme::{TEXT, tone};

impl Launcher {
    pub(super) fn mods_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let catalogue = self.discover.open;
        div()
            .size_full()
            .pt(px(76.))
            .px(px(MARGIN))
            .flex()
            .flex_col()
            .child(self.page_title(Page::Mods.label()))
            .child(
                div()
                    .flex_shrink_0()
                    .h(px(40.))
                    .mt(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        self.choice("installed-tab", "У збірці", !catalogue)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.discover.open = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        self.choice("catalogue-tab", "Каталог", catalogue)
                            .on_click(cx.listener(|this, _, _, cx| this.open_catalogue(cx))),
                    )
                    .child(div().flex_1())
                    .children(self.selected().map(|build| self.build_menu(build, cx))),
            )
            .child(match self.selected() {
                _ if catalogue => self.catalogue(cx).into_any_element(),
                Some(build) => self.installed(build, cx).into_any_element(),
                None => self
                    .hint(
                        self.why_no_build(
                            "Збірок ще немає. Моди з’являться тут, коли створиш першу.",
                        ),
                    )
                    .pt(px(24.))
                    .into_any_element(),
            })
    }

    fn installed(&self, build: &Profile, cx: &mut Context<Self>) -> impl IntoElement {
        let details = self.details_of(&build.id);
        let content = details.and_then(|details| details.content.as_ref());
        let body = div().pt(px(12.)).pb(px(40.)).max_w(px(900.));
        div()
            .id("installed")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(match content {
                None => body.child(self.hint("Читаю папку збірки…")),
                Some(Err(error)) => body.child(self.failure("Не вдалося прочитати моди.", error)),
                Some(Ok(items)) if items.is_empty() => {
                    body.child(self.hint("Тут поки порожньо.")).child(
                        div().pt(px(18.)).flex().child(
                            self.pill("to-catalogue")
                                .child("Відкрити каталог")
                                .on_click(cx.listener(|this, _, _, cx| this.open_catalogue(cx))),
                        ),
                    )
                }
                Some(Ok(items)) => body.children(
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
