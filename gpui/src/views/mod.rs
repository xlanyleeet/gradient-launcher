//! Вікно: тло, клавіатура, повідомлення та спільні дрібні елементи.

mod about;
mod account;
mod create;
mod discover;
mod home;
mod import;
mod installed;
mod login_window;
mod logs;
mod mods;
mod project;
mod screenshots;
mod settings;
mod sidebar;
mod skins;
mod state;
mod viewer;

use std::rc::Rc;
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
        let key = event.keystroke.key.as_str();
        if self.viewer.is_some() {
            match key {
                "escape" if self.viewer.as_ref().is_some_and(|viewer| viewer.confirming) => {
                    self.confirm_deleting(false, cx);
                }
                "escape" => self.viewer = None,
                "left" => self.turn_picture(-1, cx),
                "right" => self.turn_picture(1, cx),
                _ => return,
            }
            cx.notify();
            return;
        }
        if key == "escape" && self.open_menu.take().is_some() {
            cx.notify();
            return;
        }
        // Якщо фокус на кнопці чи в полі, клавіші належать їм.
        if self.page != Page::Home || !self.focus.is_focused(window) {
            return;
        }
        match key {
            "up" => self.select_next(-1, cx),
            "down" => self.select_next(1, cx),
            "enter" => self.play_selected(cx),
            _ => {}
        }
    }

    /// Градієнт теми, а на головній ще й сцена збірки.
    fn backdrop(&self, look: usize, art_height: f32) -> Div {
        let look = &self.art.looks[look];
        let scene = match self.page {
            Page::Home => Some(look.scene.clone()),
            Page::Project => self
                .discover
                .project
                .as_ref()
                .and_then(|project| self.pictures.get(&project.scene()?))
                .map(ImageSource::Render),
            _ => None,
        };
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
            .children(scene.map(|scene| {
                div()
                    .absolute()
                    .top_0()
                    .left(px(SIDEBAR))
                    .right_0()
                    .h(px(art_height))
                    .child(img(scene).size_full().object_fit(ObjectFit::Fill))
            }))
    }

    /// Сторінка із заголовком, що гортається.
    fn page(&self, content: impl IntoElement) -> Div {
        self.page_under(None, content)
    }

    /// Те саме з посиланням назад над заголовком.
    fn page_under(&self, back: Option<AnyElement>, content: impl IntoElement) -> Div {
        let scroll = div()
            .id(self.page.label())
            .size_full()
            .overflow_y_scroll()
            .pt(px(30.))
            .pb(px(40.))
            .px(px(MARGIN))
            .children(back.map(|back| div().h(px(38.)).flex().child(back)))
            .child(self.page_title(self.page.label()))
            .child(content);
        // Щоб уміст не заїжджав під кнопки вікна.
        div().size_full().pt(px(46.)).child(scroll)
    }

    fn page_title(&self, text: &'static str) -> Div {
        div()
            .flex_shrink_0()
            .text_size(px(40.))
            .line_height(px(52.))
            .font_weight(FontWeight::BOLD)
            .child(text)
    }

    /// Випадний список.
    #[allow(clippy::too_many_arguments)]
    fn menu(
        &self,
        id: &'static str,
        options: Vec<SharedString>,
        selected: usize,
        width: f32,
        cx: &mut Context<Self>,
        pick: impl Fn(&mut Self, usize, &mut Window, &mut Context<Self>) + 'static,
    ) -> Div {
        let palette = self.palette();
        let pick = Rc::new(pick);
        let label = options.get(selected).cloned().unwrap_or_default();
        let list = |options: Vec<SharedString>, cx: &mut Context<Self>| {
            div()
                .id("menu-list")
                .absolute()
                .top(px(44.))
                .right_0()
                .min_w(px(width))
                .max_w(px(360.))
                .max_h(px(320.))
                .overflow_y_scroll()
                .occlude()
                .p(px(5.))
                .rounded(px(12.))
                .bg(rgb(palette.sidebar))
                .border_1()
                .border_color(tone(palette.line, 0.4))
                .shadow_lg()
                .children(options.into_iter().enumerate().map(|(index, option)| {
                    let pick = pick.clone();
                    control(("option", index))
                        .h(px(36.))
                        .px(px(10.))
                        .gap(px(10.))
                        .rounded(px(8.))
                        .hover(|style| style.bg(tone(TEXT, 0.08)))
                        .when(index == selected, |this| {
                            this.font_weight(FontWeight::SEMIBOLD)
                                .bg(tone(palette.accent, 0.18))
                        })
                        .child(div().min_w_0().truncate().child(option))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_menu = None;
                            pick(this, index, window, cx);
                            cx.notify();
                        }))
                }))
        };
        div()
            .relative()
            .flex_shrink_0()
            .w(px(width))
            .child(
                control(id)
                    .w_full()
                    .h(px(40.))
                    .pl(px(14.))
                    .pr(px(10.))
                    .gap(px(8.))
                    .rounded(px(10.))
                    .bg(tone(TEXT, 0.07))
                    .hover(|style| style.bg(tone(TEXT, 0.13)))
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .child(icon("chevron-down", 15., palette.muted))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_menu = Some(id);
                        cx.notify();
                    })),
            )
            .when(self.open_menu == Some(id), |this| {
                let shield = div()
                    .id("menu-shield")
                    .size_full()
                    .occlude()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_menu = None;
                        cx.notify();
                    }));
                // Прозорий шар на все вікно закриває список, коли клацнути деінде.
                let size = self.view_size;
                this.child(
                    deferred(
                        anchored()
                            .position(point(px(0.), px(0.)))
                            .child(div().w(size.width).h(size.height).child(shield)),
                    )
                    .with_priority(1),
                )
                .child(deferred(list(options, cx)).with_priority(2))
            })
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

    /// Напис на місці головної кнопки, поки натискати нема чого.
    fn still(&self) -> Div {
        div()
            .h(px(48.))
            .px(px(22.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .rounded_full()
            .text_size(px(17.))
            .font_weight(FontWeight::SEMIBOLD)
            .bg(black().opacity(0.6))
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
        self.view_size = view;
        let art_height = (f32::from(view.width) - SIDEBAR) * art::RATIO;
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, _| {
                this.note_click(event.position);
            }))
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
                    (Page::Import, _) => this.child(self.import_page(cx)),
                    (Page::Account, _) => this.child(self.account_page(cx)),
                    (Page::Skins, _) => this.child(self.skins_page(cx)),
                    (Page::Screenshots, _) => this.child(self.screenshots_page(cx)),
                    (Page::Settings, _) => this.child(self.settings_page(cx)),
                    (Page::Options, Some(_)) => this.child(self.options_page(cx)),
                    (Page::Logs, Some(_)) => this.child(self.logs_page(cx)),
                    (Page::Home, Some(build)) => {
                        this.child(self.home(build, art_height, view.height.into(), cx))
                    }
                    (Page::Home, None) => this.child(self.no_builds(cx)),
                    (Page::Mods, _) => this.child(self.mods_page(cx)),
                    (Page::Project, _) if let Some(project) = &self.discover.project => {
                        this.child(self.project_page(project, art_height, view.height.into(), cx))
                    }
                    _ => this.child(self.placeholder()),
                }
            }))
            .children(self.viewer.as_ref().map(|viewer| self.viewer(viewer, cx)))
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

fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}
