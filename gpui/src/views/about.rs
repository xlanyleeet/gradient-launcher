//! Версія лаунчера, перевірка випусків і нотатки до них.
//!
//! Пакет, про який повідомляє ядро, належить іншій оболонці (на Windows це WinUI). Тому тут його
//! не завантажують і не встановлюють: для цього вікна каналу оновлень ще немає.

use gpui_kit::component::text::TextView;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::json;

use super::{Launcher, heading, spinner};
use crate::models::{ReleaseNotes, UpdateCheck};
use crate::theme::TEXT;
use crate::{markdown, text};

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Default)]
enum Reply<T> {
    #[default]
    Idle,
    Waiting,
    Failed(String),
    Ready(T),
}

#[derive(Default)]
pub struct About {
    /// Номер новішого випуску, якщо він є.
    newer: Reply<Option<String>>,
    notes: Reply<ReleaseNotes>,
}

/// Чи новіший випуск за цю програму. Ядро порівнює з власною версією, а вона може бути іншою.
fn is_newer(release: &str, installed: &str) -> bool {
    let number = |version: &str| {
        version
            .split('.')
            .map(|part| part.parse::<u32>().ok())
            .collect::<Option<Vec<_>>>()
    };
    matches!((number(release), number(installed)), (Some(new), Some(old)) if new > old)
}

/// Журнал змін ведуть українською, а назви розділів у ньому стандартні англійські.
fn translate_headings(notes: &str) -> String {
    notes
        .lines()
        .map(|line| match line.trim_end() {
            "### Added" => "### Додано",
            "### Changed" => "### Змінено",
            "### Fixed" => "### Виправлено",
            "### Removed" => "### Прибрано",
            "### Security" => "### Безпека",
            _ => line,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl Launcher {
    fn check_release(&mut self, cx: &mut Context<Self>) {
        if matches!(self.about.newer, Reply::Waiting) {
            return;
        }
        self.about.newer = Reply::Waiting;
        self.request::<UpdateCheck>(json!({ "method": "check_update" }), cx, |this, reply, _| {
            this.about.newer = match reply {
                Ok(check) => Reply::Ready(
                    check
                        .available
                        .map(|release| release.version)
                        .filter(|version| is_newer(version, VERSION)),
                ),
                Err(error) => Reply::Failed(error),
            };
        });
        cx.notify();
    }

    fn toggle_notes(&mut self, cx: &mut Context<Self>) {
        match self.about.notes {
            Reply::Waiting => return,
            Reply::Ready(_) => self.about.notes = Reply::Idle,
            Reply::Idle | Reply::Failed(_) => {
                self.about.notes = Reply::Waiting;
                self.request::<ReleaseNotes>(
                    json!({ "method": "whats_new" }),
                    cx,
                    |this, reply, _| {
                        this.about.notes = match reply {
                            Ok(mut notes) => {
                                notes.body = translate_headings(&markdown::clean(&notes.body));
                                Reply::Ready(notes)
                            }
                            Err(error) => Reply::Failed(error),
                        };
                    },
                );
            }
        }
        cx.notify();
    }

    pub(super) fn about_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let about = &self.about;
        let status = match &about.newer {
            Reply::Idle => self.hint("Перевірка йде лише на твій запит."),
            Reply::Waiting => div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(spinner("update-wait", 14., TEXT))
                .child("Перевіряю…"),
            Reply::Failed(error) => self.failure("Не вдалося перевірити оновлення.", error),
            Reply::Ready(None) => div().child("Новіших випусків Gradient немає."),
            Reply::Ready(Some(version)) => div()
                .child(format!("Вийшов Gradient {version}."))
                .child(self.hint("Він для інших вікон лаунчера, сюди його не встановити.")),
        };
        div()
            .w_full()
            .pt(px(34.))
            .child(heading("Про лаунчер"))
            .child(
                self.setting("Версія")
                    .child(div().flex_1().child(format!("Gradient {VERSION}")))
                    .child(
                        self.link(
                            "whats-new",
                            match about.notes {
                                Reply::Ready(_) => "Сховати",
                                Reply::Waiting => "Читаю…",
                                _ => "Що нового",
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_notes(cx))),
                    ),
            )
            .map(|this| match &about.notes {
                Reply::Failed(error) => this.child(
                    self.failure("Не вдалося прочитати, що нового.", error)
                        .py(px(12.)),
                ),
                Reply::Ready(notes) => this.child(self.release_notes(notes)),
                _ => this,
            })
            .child(
                self.setting("Оновлення")
                    .child(status.flex_1().min_w_0())
                    .child(
                        self.link("check-update", "Перевірити")
                            .on_click(cx.listener(|this, _, _, cx| this.check_release(cx))),
                    ),
            )
            .child(
                self.hint("Каналу оновлень для цього вікна ще немає, тож сам Gradient тут не оновлюється.")
                    .pt(px(12.)),
            )
    }

    fn release_notes(&self, notes: &ReleaseNotes) -> impl IntoElement {
        let date = notes.date.as_deref().map(text::day).unwrap_or_default();
        let url = notes.url.clone();
        div()
            .py(px(16.))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(10.))
                    .child(heading(format!("Випуск {}", notes.version)))
                    .child(self.hint(date)),
            )
            .child(
                div().w_full().child(
                    TextView::markdown("release-notes", notes.body.clone())
                        .selectable(true)
                        .on_link_click(|url, _, _, cx| {
                            if url.starts_with("https://") {
                                cx.open_url(url);
                            }
                        }),
                ),
            )
            .when(url.starts_with("https://github.com/"), |this| {
                this.child(
                    self.link("release-page", "Усі випуски на GitHub")
                        .ml(px(-10.))
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{is_newer, translate_headings};

    #[test]
    fn versions_compare_as_numbers() {
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(!is_newer("0.8.5", "0.8.5"));
        assert!(!is_newer("0.8.4", "0.8.5"));
        assert!(!is_newer("nightly", "0.8.5"));
    }

    #[test]
    fn only_headings_are_translated() {
        let notes = "### Fixed\n- Fixed: рядок";
        assert_eq!(translate_headings(notes), "### Виправлено\n- Fixed: рядок");
    }
}
