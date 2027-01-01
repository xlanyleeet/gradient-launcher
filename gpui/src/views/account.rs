//! Акаунти: який вибрано і вхід через Microsoft.

use std::time::Duration;

use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use super::login_window::{LoginOutcome, LoginWindow};
use super::{Launcher, Notice, control, heading, icon, spinner};
use crate::core_client::check_login_url;
use crate::login_page::{Guard, MIN_CODE, PasteError, Refusal};
use crate::text;
use crate::theme::{TEXT, tone};

/// Ядро забуває початий вхід через 10 хвилин.
const LOGIN_TIME: Duration = Duration::from_secs(590);

pub enum Login {
    Idle,
    Starting,
    /// Сторінка Microsoft відкрита в окремому вікні лаунчера.
    Window {
        window: AnyWindowHandle,
        url: String,
    },
    /// Запасний спосіб: вхід у браузері за адресою, яку дало ядро.
    Browser(String),
    Finishing,
    /// Вводять ім'я локального акаунта.
    Offline,
    AddingOffline,
}

/// Такі імена приймає ядро й сама гра.
fn is_player_name(name: &str) -> bool {
    (3..=16).contains(&name.len())
        && name
            .bytes()
            .all(|letter| letter.is_ascii_alphanumeric() || letter == b'_')
}

impl Launcher {
    pub(super) fn account_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        self.page(
            div()
                .pt(px(20.))
                .max_w(px(640.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .when(self.accounts.is_empty(), |this| {
                    this.child(self.hint("Збережених акаунтів немає."))
                })
                .children((0..self.accounts.len()).map(|index| self.account_row(index, cx)))
                .child(self.login_panel(cx)),
        )
    }

    fn account_row(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let account = &self.accounts[index];
        let palette = self.palette();
        let id = account.id;
        let removing = self.removing_account == Some(id);
        let choose = control(("account", index))
            .aria_label(format!("Вибрати {}", account.name))
            .flex_1()
            .min_w_0()
            .h(px(56.))
            .px(px(12.))
            .gap(px(14.))
            .rounded(px(10.))
            .when(account.selected, |this| this.bg(tone(palette.accent, 0.16)))
            .when(!account.selected, |this| {
                this.hover(|style| style.bg(tone(TEXT, 0.06)))
            })
            .child(self.avatar(account.selected, 32.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(account.name.clone()),
                    )
                    .when(account.needs_reauth || account.selected, |this| {
                        this.child(
                            self.hint(if account.needs_reauth {
                                "Потрібно ввійти ще раз"
                            } else {
                                "Для гри вибрано цей акаунт"
                            })
                            .text_size(px(12.5)),
                        )
                    }),
            )
            .when(account.selected, |this| {
                this.child(icon("check", 18., palette.accent))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.request::<Value>(
                    json!({ "method": "use_account", "id": id }),
                    cx,
                    |this, reply, cx| {
                        if let Err(error) = reply {
                            this.show_error("Не вдалося вибрати акаунт.", error);
                        }
                        this.refresh_accounts(cx);
                    },
                );
            }));
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(choose)
            .map(|this| {
                if removing {
                    this.child(
                        self.link(("account-remove", index), "Прибрати назавжди")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.remove_account(id, cx);
                            })),
                    )
                    .child(
                        self.link(("account-keep", index), "Залишити")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.removing_account = None;
                                cx.notify();
                            })),
                    )
                } else {
                    this.child(
                        self.link(("account-remove", index), "Прибрати")
                            .aria_label(format!("Прибрати {} з лаунчера", account.name))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.removing_account = Some(id);
                                cx.notify();
                            })),
                    )
                }
            })
    }

    fn remove_account(&mut self, id: uuid::Uuid, cx: &mut Context<Self>) {
        self.removing_account = None;
        self.request::<Value>(
            json!({ "method": "remove_account", "id": id }),
            cx,
            |this, reply, cx| {
                if let Err(error) = reply {
                    this.show_error("Не вдалося прибрати акаунт.", error);
                }
                this.refresh_accounts(cx);
            },
        );
        cx.notify();
    }

    /// Обличчя гравця, якщо ядро його дало.
    pub(super) fn avatar(&self, selected: bool, side: f32) -> AnyElement {
        match self.avatar.clone().filter(|_| selected) {
            Some(avatar) => img(avatar)
                .size(px(side))
                .flex_shrink_0()
                .rounded(px(side * 0.23))
                .into_any_element(),
            None => div()
                .size(px(side))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(side * 0.23))
                .bg(tone(TEXT, 0.1))
                .child(icon("user", side * 0.6, TEXT))
                .into_any_element(),
        }
    }

    fn login_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = div()
            .pt(px(20.))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(14.));
        match &self.login {
            Login::Idle => {
                let again = self.accounts.iter().any(|account| account.needs_reauth);
                panel.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(
                            self.pill("login")
                                .child(if self.accounts.is_empty() || again {
                                    "Увійти через Microsoft"
                                } else {
                                    "Додати акаунт Microsoft"
                                })
                                .on_click(cx.listener(|this, _, _, cx| this.begin_login(cx))),
                        )
                        .child(self.link("login-offline", "Локальний акаунт").on_click(
                            cx.listener(|this, _, window, cx| {
                                this.login = Login::Offline;
                                this.offline_input.update(cx, |input, cx| {
                                    input.set_value("", window, cx);
                                    input.focus(window, cx);
                                });
                                cx.notify();
                            }),
                        )),
                )
            }
            Login::Offline | Login::AddingOffline => {
                let name = self.offline_input.read(cx).value();
                let name = name.trim();
                let wrong = !name.is_empty() && !is_player_name(name);
                let adding = matches!(self.login, Login::AddingOffline);
                panel
                    .child(heading("Локальний акаунт"))
                    .child(self.hint(
                        "Для гри на самоті. Сервери, які перевіряють акаунти Microsoft, з ним не пустять.",
                    ))
                    .child(
                        self.field(Input::new(&self.offline_input).appearance(false))
                            .w(px(320.)),
                    )
                    .when(wrong, |this| {
                        this.child("Від 3 до 16 знаків: латинські літери, цифри та підкреслення.")
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(
                                self.pill("offline-add")
                                    .when(adding || !is_player_name(name), |this| {
                                        this.opacity(0.45).cursor_default()
                                    })
                                    .child(if adding { "Додаю…" } else { "Додати" })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.add_offline_account(cx);
                                    })),
                            )
                            .child(self.link("offline-cancel", "Скасувати").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.login = Login::Idle;
                                    cx.notify();
                                }),
                            )),
                    )
            }
            Login::Starting | Login::Finishing => panel.child(
                div()
                    .h(px(48.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(spinner("login-wait", 18., TEXT))
                    .child(if matches!(self.login, Login::Starting) {
                        "Готую вхід…"
                    } else {
                        "Завершую вхід…"
                    })
                    .when(matches!(self.login, Login::Starting), |this| {
                        this.child(
                            self.link("login-stop", "Скасувати")
                                .on_click(cx.listener(|this, _, _, cx| this.cancel_login(cx))),
                        )
                    }),
            ),
            Login::Window { .. } => panel
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(spinner("login-window", 18., TEXT))
                        .child("Чекаю, поки ти ввійдеш у вікні Microsoft"),
                )
                .child(self.hint("Пароль бачить лише Microsoft. Вікно закриється саме."))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            self.link("login-front", "Показати вікно")
                                .on_click(cx.listener(|this, _, _, cx| this.show_login_window(cx))),
                        )
                        .child(
                            self.link("login-in-browser", "Увійти через браузер")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.login_closed(LoginOutcome::UseBrowser, cx);
                                })),
                        )
                        .child(
                            self.link("login-stop", "Скасувати")
                                .on_click(cx.listener(|this, _, _, cx| this.cancel_login(cx))),
                        ),
                ),
            Login::Browser(url) => {
                let url = url.clone();
                let typed = !self.login_input.read(cx).value().trim().is_empty();
                panel
                    .child(heading("1. Увійди в браузері"))
                    .child(
                        self.hint(
                            "Пароль бачить лише Microsoft. Наприкінці сторінка буде порожня.",
                        ),
                    )
                    .child(
                        self.pill("login-open")
                            .child("Відкрити сторінку входу")
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                    )
                    .child(heading("2. Скопіюй адресу порожньої сторінки").pt(px(10.)))
                    .child(heading("3. Встав її сюди").pt(px(10.)))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                self.field(Input::new(&self.login_input).appearance(false))
                                    .flex_1()
                                    .min_w_0(),
                            )
                            .child(
                                self.pill("login-paste")
                                    .h(px(46.))
                                    .child("Вставити")
                                    .on_click(cx.listener(|this, _, _, cx| this.paste_login(cx))),
                            ),
                    )
                    .child(
                        self.hint("Підійде й сам код з адреси. Далі вхід завершиться автоматично."),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .when(typed, |this| {
                                this.child(
                                    self.link("login-finish", "Завершити вхід").on_click(
                                        cx.listener(|this, _, _, cx| this.finish_login(cx)),
                                    ),
                                )
                            })
                            .child(
                                self.link("login-cancel", "Скасувати")
                                    .on_click(cx.listener(|this, _, _, cx| this.cancel_login(cx))),
                            ),
                    )
            }
        }
    }

    pub(super) fn add_offline_account(&mut self, cx: &mut Context<Self>) {
        let name = self.offline_input.read(cx).value().trim().to_owned();
        if !matches!(self.login, Login::Offline) || !is_player_name(&name) {
            return;
        }
        self.login = Login::AddingOffline;
        self.notice = None;
        self.request::<Value>(
            json!({ "method": "offline_login", "name": name }),
            cx,
            |this, reply, cx| match reply {
                Ok(_) => {
                    this.login = Login::Idle;
                    this.refresh_accounts(cx);
                }
                Err(error) => {
                    this.login = Login::Offline;
                    this.show_error("Не вдалося додати акаунт.", error);
                }
            },
        );
        cx.notify();
    }

    fn begin_login(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.login, Login::Idle) {
            return;
        }
        self.login = Login::Starting;
        self.login_attempt += 1;
        self.notice = None;
        let attempt = self.login_attempt;
        self.request::<String>(
            json!({ "method": "begin_login" }),
            cx,
            move |this, reply, cx| {
                if this.login_attempt != attempt {
                    return;
                }
                match reply.and_then(|url| check_login_url(&url).map(|()| url)) {
                    Ok(url) => this.open_login_window(url, cx),
                    Err(error) => {
                        this.login = Login::Idle;
                        this.show_login_error("Не вдалося почати вхід.", &error);
                    }
                }
            },
        );
        cx.notify();
    }

    fn open_login_window(&mut self, url: String, cx: &mut Context<Self>) {
        let palette = *self.palette();
        self.login = match LoginWindow::open(&url, palette, cx.weak_entity(), cx) {
            Ok(window) => Login::Window { window, url },
            // Вбудованої сторінки немає: лишається браузер.
            Err(_) => Login::Browser(url),
        };
        let attempt = self.login_attempt;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LOGIN_TIME).await;
            let _ = this.update(cx, |this, cx| {
                let waiting = matches!(this.login, Login::Window { .. } | Login::Browser(_));
                if this.login_attempt == attempt && waiting {
                    this.cancel_login(cx);
                    this.say("Час на вхід минув. Почни ще раз.", None);
                }
            });
        })
        .detach();
    }

    fn show_login_window(&mut self, cx: &mut Context<Self>) {
        if let Login::Window { window, .. } = self.login {
            let _ = window.update(cx, |_, window, _| window.activate_window());
        }
    }

    pub(super) fn close_login_window(&self, cx: &mut App) {
        if let Login::Window { window, .. } = self.login {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, _| window.remove_window());
            });
        }
    }

    /// Вікно входу закінчило роботу. Після першого підсумку решта вже нічого не означає.
    pub(super) fn login_closed(&mut self, outcome: LoginOutcome, cx: &mut Context<Self>) {
        let Login::Window { url, .. } = &self.login else {
            return;
        };
        let url = url.clone();
        self.close_login_window(cx);
        match outcome {
            LoginOutcome::Finished(Ok(code)) => {
                self.send_login_code(code, cx);
                let main = self.window;
                cx.defer(move |cx| {
                    let _ = main.update(cx, |_, window, _| window.activate_window());
                });
            }
            LoginOutcome::Finished(Err(refusal)) => {
                self.cancel_login(cx);
                self.explain_refusal(refusal);
            }
            LoginOutcome::UseBrowser => self.login = Login::Browser(url),
            LoginOutcome::Broken => {
                self.login = Login::Browser(url);
                self.say("Вікно входу не відкрилося. Увійди через браузер.", None);
            }
            LoginOutcome::Closed => self.cancel_login(cx),
        }
        cx.notify();
    }

    fn explain_refusal(&mut self, refusal: Refusal) {
        match refusal {
            Refusal::Cancelled => {}
            Refusal::Mismatch => self.say(
                "Відповідь Microsoft не від цього входу, тому її відхилено. Почни ще раз.",
                None,
            ),
            Refusal::Microsoft(reason) => {
                self.say("Microsoft відхилила вхід.", Some(reason));
            }
        }
    }

    fn say(&mut self, text: &'static str, detail: Option<String>) {
        self.notice = Some(Notice {
            text: text.into(),
            detail: detail.map(Into::into),
            retry: None,
        });
    }

    /// Текст ядра може містити відповідь сервера, тож людині показуємо лише пояснення.
    fn show_login_error(&mut self, what: &'static str, error: &str) {
        self.say(
            text::explain_login(error)
                .or_else(|| text::explain(error))
                .unwrap_or(what),
            None,
        );
    }

    /// Код із поля або буфера. Про негодящий текст кажемо, але сам текст не показуємо.
    fn accept_login(&mut self, input: &str, cx: &mut Context<Self>) {
        let Login::Browser(url) = &self.login else {
            return;
        };
        match Guard::new(url).paste(input) {
            Ok(code) => self.send_login_code(code, cx),
            Err(PasteError::Refused(refusal)) => {
                self.cancel_login(cx);
                self.explain_refusal(refusal);
            }
            Err(PasteError::Empty) => {
                self.say("Спершу скопіюй адресу порожньої сторінки.", None);
            }
            Err(PasteError::WrongPage) => self.say(
                "Це адреса іншої сторінки. Потрібна та, що починається з https://login.live.com/oauth20_desktop.srf.",
                None,
            ),
            Err(PasteError::NotACode) => self.say(
                "Це не схоже на код входу. Скопіюй адресу порожньої сторінки повністю.",
                None,
            ),
        }
        cx.notify();
    }

    pub(super) fn finish_login(&mut self, cx: &mut Context<Self>) {
        let input = self.login_input.read(cx).value();
        self.accept_login(&input, cx);
    }

    fn paste_login(&mut self, cx: &mut Context<Self>) {
        let input = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        self.accept_login(&input, cx);
    }

    /// Вставлене завершує вхід саме. Те, що набирають руками, чекає на Enter.
    pub(super) fn login_input_changed(&mut self, cx: &mut Context<Self>) {
        let length = self.login_input.read(cx).value().len();
        let before = std::mem::replace(&mut self.login_typed, length);
        if matches!(self.login, Login::Browser(_)) && length >= before + MIN_CODE {
            self.finish_login(cx);
        }
        cx.notify();
    }

    /// Одноразовий код не має лишатися на екрані.
    fn clear_login_input(&self, cx: &mut Context<Self>) {
        let (main, input) = (self.window, self.login_input.clone());
        cx.defer(move |cx| {
            let _ = main.update(cx, |_, window, cx| {
                input.update(cx, |input, cx| input.set_value("", window, cx));
            });
        });
    }

    fn send_login_code(&mut self, code: String, cx: &mut Context<Self>) {
        self.login = Login::Finishing;
        self.notice = None;
        self.clear_login_input(cx);
        self.request::<Value>(
            json!({ "method": "finish_login", "code": code }),
            cx,
            |this, reply, cx| {
                // Код одноразовий: після невдачі вхід треба почати спочатку.
                this.login = Login::Idle;
                match reply {
                    Ok(_) => this.refresh_accounts(cx),
                    Err(error) => this.show_login_error("Не вдалося завершити вхід.", &error),
                }
            },
        );
        cx.notify();
    }

    fn cancel_login(&mut self, cx: &mut Context<Self>) {
        self.close_login_window(cx);
        self.clear_login_input(cx);
        self.login = Login::Idle;
        self.login_attempt += 1;
        self.request::<Value>(json!({ "method": "cancel_login" }), cx, |_, _, _| {});
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::is_player_name;

    #[test]
    fn player_names_follow_the_game_rules() {
        assert!(is_player_name("Steve_123"));
        for name in ["", "ab", "a b c", "Олена", "abcdefghijklmnopq", "no-dash"] {
            assert!(!is_player_name(name));
        }
    }
}
