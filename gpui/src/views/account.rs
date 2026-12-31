//! Акаунти: який вибрано і вхід через Microsoft.

use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use super::{Launcher, control, heading, icon, spinner};
use crate::core_client::{check_login_url, extract_oauth_code};
use crate::theme::{TEXT, tone};

pub enum Login {
    Idle,
    Starting,
    /// Адреса сторінки входу, яку дало ядро.
    Waiting(String),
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
                    .when(account.needs_reauth, |this| {
                        this.child(self.hint("Потрібно ввійти ще раз").text_size(px(12.5)))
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
                panel.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(self.pill("login").child("Увійти через Microsoft").on_click(
                            cx.listener(|this, _, window, cx| this.begin_login(window, cx)),
                        ))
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
                    }),
            ),
            Login::Waiting(url) => {
                let url = url.clone();
                panel
                    .child(heading("Крок 1. Увійди в браузері"))
                    .child(self.hint(
                        "Пароль вводиш лише на сторінці Microsoft. Після входу відкриється порожня сторінка.",
                    ))
                    .child(
                        self.pill("login-open")
                            .child("Відкрити сторінку входу")
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                    )
                    .child(heading("Крок 2. Встав адресу порожньої сторінки").pt(px(10.)))
                    .child(
                        self.field(Input::new(&self.login_input).appearance(false))
                            .w_full(),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(
                                self.link("login-finish", "Завершити вхід")
                                    .on_click(cx.listener(|this, _, _, cx| this.finish_login(cx))),
                            )
                            .child(
                                self.link("login-cancel", "Скасувати")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.cancel_login(window, cx);
                                    })),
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

    fn begin_login(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.login = Login::Starting;
        // Адреса з попередньої спроби вже не підійде.
        self.login_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.request::<String>(
            json!({ "method": "begin_login" }),
            cx,
            |this, reply, _| match reply.and_then(|url| check_login_url(&url).map(|()| url)) {
                Ok(url) => this.login = Login::Waiting(url),
                Err(error) => {
                    this.login = Login::Idle;
                    this.show_error("Не вдалося почати вхід.", error);
                }
            },
        );
        cx.notify();
    }

    pub(super) fn finish_login(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.login, Login::Waiting(_)) {
            return;
        }
        let code = match extract_oauth_code(&self.login_input.read(cx).value()) {
            Ok(code) => code,
            Err(error) => {
                self.notice = Some(super::Notice {
                    text: error.into(),
                    detail: None,
                    retry: None,
                });
                cx.notify();
                return;
            }
        };
        self.login = Login::Finishing;
        self.notice = None;
        self.request::<Value>(
            json!({ "method": "finish_login", "code": code }),
            cx,
            |this, reply, cx| {
                // Код одноразовий: після невдачі вхід треба почати спочатку.
                this.login = Login::Idle;
                match reply {
                    Ok(_) => this.refresh_accounts(cx),
                    Err(error) => this.show_error("Не вдалося завершити вхід.", error),
                }
            },
        );
        cx.notify();
    }

    fn cancel_login(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.login = Login::Idle;
        self.login_input
            .update(cx, |input, cx| input.set_value("", window, cx));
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
