//! Вікно: тло, клавіатура, повідомлення та спільні дрібні елементи.

mod account;
mod create;
mod home;
mod mods;
mod sidebar;
mod state;

use std::time::Duration;

use gpui_kit::component::TitleBar;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

pub use state::Launcher;
use state::{Library, Notice, Page, Retry};

use crate::art;
use crate::theme::{Palette, TEXT, tone};

const SIDEBAR: f32 = 236.;
const MARGIN: f32 = 40.;
const FONT: &str = "Geologica";
const FADE: Duration = Duration::from_millis(220);

impl Launcher {
    fn palette(&self) -> &Palette {
        &self.art.looks[self.look].palette
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Якщо фокус на кнопці чи в полі, клавіші належать їм.
        if self.page != Page::Home || !self.focus.is_focused(window) {
            return;
        }
        match event.keystroke.key.as_str() {
            "up" => self.select_next(-1, cx),
            "down" => self.select_next(1, cx),
            "enter" => self.play_selected(cx),
            _ => {}
        }
    }

    /// Градієнт теми, а на головній ще й сцена збірки.
    fn backdrop(&self, look: usize, art_height: f32) -> Div {
        let look = &self.art.looks[look];
        let [from, middle, to] = look.palette.gradient;
        let layer = || div().absolute().inset_0();
        layer()
            .bg(linear_gradient(
                160.,
                linear_color_stop(rgb(from), 0.),
                linear_color_stop(rgb(middle), 0.55),
            ))
            // GPUI вміє лише два кольори, тому третій накладено окремо.
            .child(layer().bg(linear_gradient(
                160.,
                linear_color_stop(tone(to, 0.), 0.55),
                linear_color_stop(tone(to, 1.), 1.),
            )))
            .when(self.page == Page::Home, |this| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .left(px(SIDEBAR))
                        .right_0()
                        .h(px(art_height))
                        .child(
                            img(look.scene.clone())
                                .size_full()
                                .object_fit(ObjectFit::Fill),
                        ),
                )
            })
    }

    /// Сторінка із заголовком, що гортається.
    fn page(&self, content: impl IntoElement) -> Stateful<Div> {
        div()
            .id(self.page.label())
            .size_full()
            .overflow_y_scroll()
            .pt(px(76.))
            .pb(px(40.))
            .px(px(MARGIN))
            .child(
                div()
                    .text_size(px(40.))
                    .line_height(px(52.))
                    .font_weight(FontWeight::BOLD)
                    .child(self.page.label()),
            )
            .child(content)
    }

    fn placeholder(&self) -> impl IntoElement {
        self.page(self.hint("Цей розділ ще не під’єднано до ядра.").pt(px(8.)))
    }

    fn hint(&self, text: impl Into<SharedString>) -> Div {
        div()
            .text_color(rgb(self.palette().muted))
            .child(text.into())
    }

    /// Смуга знизу: що сталося, технічні подробиці та дія.
    fn notice(&self, notice: &Notice, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let palette = self.palette();
        div()
            .absolute()
            .left(px(SIDEBAR + MARGIN))
            .right(px(MARGIN))
            .bottom(px(24.))
            .occlude()
            .flex()
            .items_center()
            .gap(px(14.))
            .pl(px(18.))
            .pr(px(10.))
            .py(px(12.))
            .rounded(px(12.))
            .bg(rgb(palette.sidebar))
            .border_1()
            .border_color(tone(palette.line, 0.4))
            .child(icon("triangle-alert", 20., palette.accent))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(notice.text.clone()),
                    )
                    .children(notice.detail.clone().map(|detail| {
                        self.hint(detail)
                            .text_size(px(12.5))
                            .line_height(px(18.))
                            .line_clamp(3)
                    })),
            )
            .children(notice.retry.clone().map(|retry| {
                self.link("notice-retry", "Повторити")
                    .on_click(cx.listener(move |this, _, _, cx| this.retry(retry.clone(), cx)))
            }))
            .child(
                icon_button("notice-close", "x", "Закрити повідомлення").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.notice = None;
                        cx.notify();
                    },
                )),
            )
    }

    /// Текстова кнопка кольору теми.
    fn link(&self, id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
        let accent = self.palette().accent;
        control(id)
            .h(px(28.))
            .px(px(8.))
            .rounded(px(6.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(accent))
            .hover(|style| style.bg(tone(accent, 0.14)))
            .active(|style| style.bg(tone(accent, 0.26)))
            .child(label.into())
    }

    /// Головна кнопка сторінки.
    fn pill(&self, id: impl Into<ElementId>) -> Stateful<Div> {
        let palette = self.palette();
        let accent = rgb(palette.accent);
        control(id)
            .h(px(48.))
            .px(px(24.))
            .justify_center()
            .gap(px(12.))
            .rounded_full()
            .text_size(px(17.))
            .font_weight(FontWeight::SEMIBOLD)
            .bg(accent)
            .hover(|style| style.bg(accent.blend(rgba(0xFFFFFF2E))))
            .active(|style| style.bg(accent.blend(rgba(0x00000033))))
            .text_color(rgb(palette.on_accent))
    }

    /// Рамка навколо текстового поля.
    fn field(&self, input: impl IntoElement) -> Div {
        let palette = self.palette();
        div()
            .h(px(46.))
            .px(px(8.))
            .flex()
            .items_center()
            .rounded(px(10.))
            .bg(black().opacity(0.28))
            .border_1()
            .border_color(tone(palette.line, 0.4))
            .child(input)
    }
}

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = window.viewport_size();
        let art_height = (f32::from(view.width) - SIDEBAR) * art::RATIO;
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .size_full()
            .flex()
            .text_color(rgb(TEXT))
            .font_family(FONT)
            .text_size(px(14.))
            .line_height(px(20.))
            .child(self.backdrop(self.previous_look, art_height))
            .child(self.backdrop(self.look, art_height).with_animation(
                ("backdrop", self.look),
                Animation::new(FADE),
                |layer, progress| layer.opacity(progress),
            ))
            .child(self.sidebar(cx))
            .child(div().relative().flex_1().min_w_0().h_full().map(|this| {
                match (self.page, self.selected()) {
                    (Page::NewBuild, _) => this.child(self.create_page(cx)),
                    (Page::Account, _) => this.child(self.account_page(cx)),
                    (Page::Home, Some(build)) => {
                        this.child(self.home(build, art_height, view.height.into(), cx))
                    }
                    (Page::Home, None) => this.child(self.no_builds(cx)),
                    (Page::Mods, Some(build)) => this.child(self.mods_page(build, cx)),
                    _ => this.child(self.placeholder()),
                }
            }))
            .children(self.notice.as_ref().map(|notice| self.notice(notice, cx)))
            .child(
                div().absolute().top_0().left_0().w_full().child(
                    TitleBar::new()
                        .h(px(46.))
                        .pr(px(9.))
                        .bg(transparent_black())
                        .border_0()
                        .text_color(rgb(TEXT)),
                ),
            )
    }
}

/// Основа кожного елемента керування: роль, фокус із клавіатури, курсор.
fn control(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .tab_index(0)
        .flex()
        .items_center()
        .flex_shrink_0()
        .border_2()
        .border_color(transparent_black())
        .focus_visible(|style| style.border_color(rgb(TEXT)))
        .cursor_pointer()
}

fn icon_button(
    id: impl Into<ElementId>,
    glyph: &'static str,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    control(id)
        .aria_label(label.into())
        .size(px(32.))
        .justify_center()
        .rounded(px(8.))
        .hover(|style| style.bg(tone(TEXT, 0.1)))
        .active(|style| style.bg(tone(TEXT, 0.2)))
        .child(icon(glyph, 16., TEXT))
}

fn icon(name: &'static str, side: f32, color: u32) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(px(side))
        .flex_shrink_0()
        .text_color(rgb(color))
}

/// Коло, що обертається, поки відсоток невідомий.
fn spinner(id: impl Into<ElementId>, side: f32, color: u32) -> impl IntoElement {
    icon("loader-circle", side, color).with_animation(
        id,
        Animation::new(Duration::from_millis(900)).repeat(),
        |icon, progress| icon.with_transformation(Transformation::rotate(percentage(progress))),
    )
}

fn heading(text: &'static str) -> Div {
    div()
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}
