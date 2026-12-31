//! Окреме вікно зі сторінкою входу Microsoft. Зверху завжди видно, чия це сторінка.

use gpui_kit::component::TitleBar;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{FONT, Launcher, control, icon, spinner};
use crate::login_page::{Guard, Refusal};
use crate::theme::{Palette, TEXT, tone};
use crate::webview::{PageEvent, WebView};

const HEADER: f32 = 46.;

enum Phase {
    Loading,
    Shown,
    Offline,
    /// Сторінка пішла на вузол, якого це вікно не відкриває.
    Strayed(String),
}

/// Чим закінчилося вікно. Без `Debug`: тут може бути код входу.
pub enum LoginOutcome {
    Finished(Result<String, Refusal>),
    UseBrowser,
    Broken,
    Closed,
}

pub struct LoginWindow {
    page: WebView,
    phase: Phase,
    host: String,
    palette: Palette,
    launcher: WeakEntity<Launcher>,
}

impl LoginWindow {
    pub fn open(
        url: &str,
        palette: Palette,
        launcher: WeakEntity<Launcher>,
        cx: &mut App,
    ) -> std::result::Result<AnyWindowHandle, String> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(size(px(500.), px(720.)), cx)),
            window_min_size: Some(size(px(420.), px(560.))),
            titlebar: Some(TitlebarOptions {
                title: Some("Вхід через Microsoft".into()),
                ..TitleBar::title_bar_options()
            }),
            ..TitleBar::window_options()
        };
        let (events, received) = async_channel::unbounded();
        let mut failure = None;
        let (window, _) = gpui_kit::open_window(options, cx, |window, cx| {
            let page = WebView::open(window, url, Guard::new(url), events)
                .map_err(|error| failure = Some(error))
                .ok();
            cx.new(|cx| Shell {
                content: page.map(|page| {
                    cx.new(|cx| Self::new(page, url, palette, launcher, received, window, cx))
                }),
            })
        })
        .map_err(|error| error.to_string())?;
        if let Some(error) = failure {
            let _ = window.update(cx, |_, window, _| window.remove_window());
            return Err(error);
        }
        Ok(window)
    }

    fn new(
        page: WebView,
        url: &str,
        palette: Palette,
        launcher: WeakEntity<Launcher>,
        events: async_channel::Receiver<PageEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this.update(cx, |this, cx| this.on_page(event, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
        cx.observe_window_activation(window, |this, window, _| {
            if window.is_window_active() {
                this.page.focus();
            }
        })
        .detach();
        cx.on_release(|this, cx| this.report(LoginOutcome::Closed, cx))
            .detach();
        Self {
            page,
            phase: Phase::Loading,
            host: url::Url::parse(url)
                .ok()
                .and_then(|url| url.host_str().map(str::to_owned))
                .unwrap_or_default(),
            palette,
            launcher,
        }
    }

    /// Каже лаунчеру, чим усе закінчилося. Зайві повідомлення він відкидає сам.
    fn report(&self, outcome: LoginOutcome, cx: &mut App) {
        let launcher = self.launcher.clone();
        cx.defer(move |cx| {
            let _ = launcher.update(cx, |launcher, cx| launcher.login_closed(outcome, cx));
        });
    }

    fn on_page(&mut self, event: PageEvent, cx: &mut Context<Self>) {
        match event {
            PageEvent::Opening(host) => {
                self.host = host;
                if !matches!(self.phase, Phase::Shown) {
                    self.phase = Phase::Loading;
                }
            }
            PageEvent::Shown => self.phase = Phase::Shown,
            PageEvent::Offline => self.phase = Phase::Offline,
            PageEvent::Strayed(host) => self.phase = Phase::Strayed(host),
            PageEvent::Outside(url) => cx.open_url(url.as_str()),
            PageEvent::Finished(result) => self.report(LoginOutcome::Finished(result), cx),
            PageEvent::Broken => self.report(LoginOutcome::Broken, cx),
        }
        self.page.show(matches!(self.phase, Phase::Shown));
        cx.notify();
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Loading;
        self.page.reload();
        cx.notify();
    }

    fn message(&self, text: String, hint: &'static str, cx: &mut Context<Self>) -> Div {
        let accent = rgb(self.palette.accent);
        div()
            .size_full()
            .p(px(32.))
            .flex()
            .flex_col()
            .justify_center()
            .items_start()
            .gap(px(12.))
            .child(
                div()
                    .text_size(px(20.))
                    .font_weight(FontWeight::BOLD)
                    .child(text),
            )
            .child(div().text_color(rgb(self.palette.muted)).child(hint))
            .child(
                control("login-retry")
                    .mt(px(8.))
                    .h(px(44.))
                    .px(px(22.))
                    .rounded_full()
                    .font_weight(FontWeight::SEMIBOLD)
                    .bg(accent)
                    .text_color(rgb(self.palette.on_accent))
                    .hover(|style| style.bg(accent.blend(rgba(0xFFFFFF2E))))
                    .active(|style| style.bg(accent.blend(rgba(0x00000033))))
                    .child("Спробувати ще раз")
                    .on_click(cx.listener(|this, _, _, cx| this.retry(cx))),
            )
            .child(
                control("login-browser")
                    .h(px(32.))
                    .rounded(px(6.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(accent)
                    .hover(|style| style.bg(tone(self.palette.accent, 0.14)))
                    .child("Увійти через браузер")
                    .on_click(
                        cx.listener(|this, _, _, cx| this.report(LoginOutcome::UseBrowser, cx)),
                    ),
            )
    }
}

impl Render for LoginWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette;
        let view = cx.entity().downgrade();
        let body = match &self.phase {
            Phase::Offline => Some(self.message(
                "Немає зв’язку з Microsoft".to_owned(),
                "Перевір інтернет і спробуй ще раз.",
                cx,
            )),
            Phase::Strayed(host) => Some(self.message(
                if host.is_empty() {
                    "Сторінка веде за межі Microsoft".to_owned()
                } else {
                    format!("Сторінка веде на {host}")
                },
                "Це вікно відкриває лише сторінки входу Microsoft. Решту зручніше зробити в браузері.",
                cx,
            )),
            Phase::Loading => Some(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(12.))
                    .child(spinner("login-page", 18., TEXT))
                    .child("Відкриваю сторінку Microsoft…"),
            ),
            Phase::Shown => None,
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(palette.gradient[1]))
            .text_color(rgb(TEXT))
            .text_size(px(14.))
            .font_family(FONT)
            .child(
                TitleBar::new()
                    .h(px(HEADER))
                    .bg(rgb(palette.sidebar))
                    .border_0()
                    .text_color(rgb(TEXT))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(icon("lock", 14., palette.muted))
                            .child(self.host.clone()),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        canvas(
                            move |bounds, window, cx| {
                                let scale = window.scale_factor();
                                let _ = view.update(cx, |this, _| this.page.place(bounds, scale));
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .children(body),
            )
    }
}

/// Корінь вікна. Порожній, якщо вбудованої сторінки на цій системі немає: тоді вікно закриється
/// ще до показу.
struct Shell {
    content: Option<Entity<LoginWindow>>,
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .when_some(self.content.clone(), |this, content| this.child(content))
    }
}
