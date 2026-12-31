//! Бічна панель: розділи, збірки та акаунт.

use std::path::PathBuf;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Launcher, Page, SIDEBAR, control, icon, spinner};
use crate::text;
use crate::theme::{TEXT, tone};

impl Launcher {
    pub(super) fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette();
        let details = self.selected().and_then(|build| self.details_of(&build.id));
        let count = |number: usize| (number > 0).then(|| number.to_string().into());
        let updates = details.and_then(|details| count(details.updates().count()));
        let screenshots =
            details.and_then(|details| count(details.screenshots.as_ref()?.as_ref().ok()?.len()));
        div()
            .relative()
            .flex_shrink_0()
            .w(px(SIDEBAR))
            .h_full()
            .px(px(14.))
            .pt(px(22.))
            .pb(px(18.))
            .flex()
            .flex_col()
            .bg(tone(palette.sidebar, 0.79))
            .child(
                div()
                    .h(px(24.))
                    .flex_shrink_0()
                    .mb(px(22.))
                    .pl(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(logo())
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(FontWeight::BOLD)
                            .child("Gradient"),
                    ),
            )
            .child(self.section(Page::Home, "house", None, cx))
            .child(self.section(Page::Mods, "puzzle", updates, cx))
            .child(self.section(Page::Skins, "shirt", None, cx))
            .child(self.section(Page::Screenshots, "image", screenshots, cx))
            .child(
                div()
                    .flex_shrink_0()
                    .pt(px(22.))
                    .pb(px(6.))
                    .pl(px(10.))
                    .text_size(px(12.5))
                    .text_color(rgb(palette.muted))
                    .child("Збірки"),
            )
            .child(
                div()
                    .id("builds")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children((0..self.profiles().len()).map(|index| self.build_row(index, cx)))
                    .child(
                        self.row(
                            "new-build",
                            matches!(self.page, Page::NewBuild | Page::Import),
                        )
                        .text_color(rgb(palette.muted))
                        .child(div().w(px(26.)).flex().justify_center().child(icon(
                            "plus",
                            16.,
                            palette.muted,
                        )))
                        .child("Нова збірка")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_new_build(window, cx);
                        })),
                    ),
            )
            .child(div().h(px(8.)).flex_shrink_0())
            .child(self.account_row_small(cx))
            .child(self.section(Page::Settings, "settings", None, cx))
    }

    fn row(&self, id: impl Into<ElementId>, selected: bool) -> Stateful<Div> {
        let color = self.palette().selected;
        control(id)
            .h(px(38.))
            .px(px(8.))
            .text_color(tone(TEXT, 0.82))
            .gap(px(11.))
            .rounded(px(9.))
            .map(|this| {
                if selected {
                    this.bg(tone(color, 0.18))
                        .text_color(rgb(TEXT))
                        .font_weight(FontWeight::SEMIBOLD)
                } else {
                    this.hover(|style| style.bg(tone(TEXT, 0.06)))
                }
            })
            .active(|style| style.bg(tone(color, 0.28)))
    }

    fn section(
        &self,
        page: Page,
        glyph: &'static str,
        count: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // На головній виділено вибрану збірку, а не сам розділ.
        let current = match self.page {
            Page::Project => Page::Mods,
            page => page,
        };
        let selected = current == page && (page != Page::Home || self.selected().is_none());
        self.row(page.label(), selected)
            .child(icon(glyph, 17., TEXT).opacity(0.85))
            .child(div().flex_1().child(page.label()))
            .children(count.map(|count| self.detail(count)))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open(page, cx);
                this.focus.focus(window, cx);
            }))
    }

    fn build_row(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let build = &self.profiles()[index];
        let selected = self.page == Page::Home
            && self
                .selected()
                .is_some_and(|current| current.id == build.id);
        let thumb = self.art.looks[self.art.look_for(&build.id)].thumb.clone();
        let own_icon = build.icon.as_ref().filter(|path| !path.is_empty());
        let picture = match own_icon {
            Some(path) => img(PathBuf::from(path)).with_fallback(move || {
                img(thumb.clone())
                    .size_full()
                    .rounded(px(6.))
                    .into_any_element()
            }),
            None => img(thumb),
        };
        let job = self.job_of(&build.id).filter(|job| job.is_active());
        let status = match job {
            _ if self.is_launching(&build.id) => {
                Some(spinner(("row-wait", index), 14., TEXT).into_any_element())
            }
            Some(job) => Some(match job.progress {
                Some(progress) => self
                    .detail(format!("{:.0}%", progress * 100.).into())
                    .into_any_element(),
                None => spinner(("row-wait", index), 14., TEXT).into_any_element(),
            }),
            None if build.running => Some(
                self.detail(
                    if build.closing {
                        "Закривається"
                    } else {
                        "У грі"
                    }
                    .into(),
                )
                .text_color(rgb(self.palette().accent))
                .into_any_element(),
            ),
            None => text::played(build.play_seconds)
                .map(|played| self.detail(played.into()).into_any_element()),
        };
        let id = build.id.clone();
        self.row(SharedString::from(format!("build-{id}")), selected)
            .child(picture.size(px(26.)).flex_shrink_0().rounded(px(6.)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(build.name.clone()),
            )
            .children(status)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select(id.clone(), cx);
                this.focus.focus(window, cx);
            }))
    }

    fn account_row_small(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let account = self.accounts.iter().find(|account| account.selected);
        let name = account.map_or("Увійти".into(), |account| {
            SharedString::from(account.name.clone())
        });
        self.row("account", self.page == Page::Account)
            .child(self.avatar(account.is_some(), 22.).into_any_element())
            .child(div().flex_1().min_w_0().truncate().child(name))
            .when(
                account.is_some_and(|account| account.needs_reauth),
                |this| this.child(icon("triangle-alert", 15., self.palette().accent)),
            )
            .on_click(cx.listener(|this, _, _, cx| this.open(Page::Account, cx)))
    }

    fn detail(&self, text: SharedString) -> Div {
        div()
            .flex_shrink_0()
            .text_size(px(12.))
            .font_weight(FontWeight::NORMAL)
            .text_color(rgb(self.palette().muted))
            .child(text)
    }
}

/// Літера G на сітці чотири на чотири: x, y, ширина, висота.
const LOGO: [(u32, [f32; 4]); 7] = [
    (0xE2401B, [0., 0., 2., 1.]),
    (0xE2401B, [0., 1., 1., 1.]),
    (0xFF7A1A, [2., 0., 2., 1.]),
    (0xFF7A1A, [0., 2., 1., 1.]),
    (0xFF7A1A, [0., 3., 2., 1.]),
    (0xFFC04D, [2., 3., 2., 1.]),
    (0xFFC04D, [3., 2., 1., 1.]),
];

fn logo() -> impl IntoElement {
    const SIDE: f32 = 21.;
    canvas(
        |_, _, _| (),
        |area, _, window, _| {
            for (color, part) in LOGO {
                let [x, y, width, height] = part.map(|value| px(value * SIDE / 4.));
                let bounds = Bounds::new(area.origin + point(x, y), size(width, height));
                window.paint_quad(fill(bounds, rgb(color)));
            }
        },
    )
    .size(px(SIDE))
    .flex_shrink_0()
}
