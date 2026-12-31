//! Файли збірки: пошук, вимкнення та видалення по одному або кілька разом.

use std::collections::HashSet;
use std::ops::Range;

use gpui_kit::component::Disableable as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use super::discover::icon_key;
use super::{Launcher, control, icon, icon_button, spinner};
use crate::models::{ContentItem, Profile};
use crate::pictures::{Fit, Key, Source};
use crate::theme::{TEXT, tone};

const ROW: f32 = 58.;
const ICON: f32 = 36.;

/// Типи файлів у порядку меню. `None` означає всі.
const KINDS: [(Option<&str>, &str); 5] = [
    (None, "Усі файли"),
    (Some("mod"), "Моди"),
    (Some("resourcepack"), "Пакети ресурсів"),
    (Some("shaderpack"), "Шейдери"),
    (Some("datapack"), "Пакети даних"),
];

#[derive(Clone, Copy, PartialEq)]
pub enum Change {
    Enable,
    Disable,
    Remove,
}

/// Дія, яка чекає на підтвердження.
struct Question {
    change: Change,
    paths: Vec<String>,
}

pub struct Installed {
    pub query: Entity<InputState>,
    kind: usize,
    picked: HashSet<String>,
    question: Option<Question>,
}

impl Installed {
    pub fn new(query: Entity<InputState>) -> Self {
        Self {
            query,
            kind: 0,
            picked: HashSet::new(),
            question: None,
        }
    }

    /// Вибране стосується однієї збірки.
    pub fn forget(&mut self) {
        self.picked.clear();
        self.question = None;
    }
}

/// Увімкнені файли, яким потрібен хоча б один із `paths` і які самі до цього списку не входять.
fn dependents<'a>(items: &'a [ContentItem], paths: &[String]) -> Vec<&'a ContentItem> {
    let going: HashSet<&str> = items
        .iter()
        .filter(|item| paths.contains(&item.path))
        .filter_map(|item| item.project_id.as_deref())
        .collect();
    items
        .iter()
        .filter(|item| item.enabled && !item.path.is_empty() && !paths.contains(&item.path))
        .filter(|item| {
            item.requires
                .iter()
                .any(|project| going.contains(project.as_str()))
        })
        .collect()
}

fn names(items: &[&ContentItem]) -> String {
    const SHOWN: usize = 3;
    let mut text = items
        .iter()
        .take(SHOWN)
        .map(|item| item.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    if items.len() > SHOWN {
        text.push_str(&format!(" та ще {}", items.len() - SHOWN));
    }
    text
}

fn picture(item: &ContentItem) -> Option<Key> {
    if let Some(url) = &item.icon {
        return Some(icon_key(url));
    }
    let side = ICON as u32 * 2;
    let path = item.icon_path.clone()?;
    Some((Source::File(path), Fit::Cover(side, side)))
}

fn source(item: &ContentItem) -> &'static str {
    if item.pack_default || item.locked {
        "Із модпака"
    } else if item.synced {
        "Спільний для збірок"
    } else if item.project_id.is_some() {
        "Modrinth"
    } else {
        "Свій файл"
    }
}

impl Launcher {
    /// Файли, які відповідають пошуку й типу.
    fn shown_items<'a>(&self, items: &'a [ContentItem], cx: &App) -> Vec<&'a ContentItem> {
        let query = self.installed.query.read(cx).value().trim().to_lowercase();
        let kind = KINDS[self.installed.kind].0;
        items
            .iter()
            .filter(|item| kind.is_none_or(|kind| item.kind == kind))
            .filter(|item| {
                query.is_empty()
                    || item.name.to_lowercase().contains(&query)
                    || item.file.to_lowercase().contains(&query)
            })
            .collect()
    }

    /// Чому файли цієї збірки зараз не можна змінювати.
    fn content_lock(&self, build: &Profile) -> Option<&'static str> {
        if build.running || self.is_launching(&build.id) {
            Some("Гру запущено. Змінити файли можна, коли закриєш її.")
        } else if build.quarantined {
            Some("Збірку заблоковано, тому її файли змінити не можна.")
        } else if self.job_of(&build.id).is_some_and(|job| job.is_active()) {
            Some("Збірка ще встановлюється. Змінити файли можна буде після цього.")
        } else {
            None
        }
    }

    /// Питає підтвердження, якщо дія незворотна або щось зламає.
    fn ask_change(&mut self, change: Change, paths: Vec<String>, cx: &mut Context<Self>) {
        let Some(build) = self.selected() else { return };
        if paths.is_empty() || self.content_lock(build).is_some() {
            return;
        }
        let items = self
            .details_of(&build.id)
            .map_or(&[][..], |all| all.items());
        let risky = change == Change::Remove
            || items
                .iter()
                .any(|item| item.pack_default && paths.contains(&item.path))
            || change == Change::Disable && !dependents(items, &paths).is_empty();
        if risky {
            self.installed.question = Some(Question { change, paths });
            cx.notify();
        } else {
            self.change_items(change, paths, cx);
        }
    }

    fn change_items(&mut self, change: Change, paths: Vec<String>, cx: &mut Context<Self>) {
        self.installed.forget();
        self.notice = None;
        let Some(id) = self.selected().map(|build| build.id.clone()) else {
            return;
        };
        self.set_items_busy(&id, &paths, true);
        let core = self.core.clone();
        let build = id.clone();
        let requests = async move {
            let mut done = Vec::new();
            let mut failed = Vec::new();
            for path in paths {
                let request = match change {
                    Change::Remove => {
                        json!({ "method": "remove_content", "id": build, "path": path })
                    }
                    _ => json!({
                        "method": "set_content_enabled", "id": build, "path": path,
                        "action": if change == Change::Enable { "enable" } else { "disable" },
                    }),
                };
                match core.call::<Value>(request).await {
                    Ok(_) => done.push(path),
                    Err(error) => failed.push((path, error)),
                }
            }
            (done, failed)
        };
        Self::receive(requests, cx, move |this, (done, failed), cx| {
            this.set_items_busy(&id, &done, false);
            for (path, _) in &failed {
                this.set_items_busy(&id, std::slice::from_ref(path), false);
            }
            // Повний список ядро перечитує довше, тож відоме показуємо одразу.
            this.patch_items(&id, |items| match change {
                Change::Remove => items.retain(|item| !done.contains(&item.path)),
                _ => {
                    for item in items.iter_mut().filter(|item| done.contains(&item.path)) {
                        item.enabled = change == Change::Enable;
                        // Так ядро називає вимкнені файли.
                        let name = item.path.trim_end_matches(".disabled").to_owned();
                        item.path = if item.enabled {
                            name
                        } else {
                            name + ".disabled"
                        };
                    }
                }
            });
            if let Some((path, error)) = failed.into_iter().next() {
                let what = match change {
                    Change::Enable => "Не вдалося ввімкнути файл.",
                    Change::Disable => "Не вдалося вимкнути файл.",
                    Change::Remove => "Не вдалося видалити файл.",
                };
                this.show_error(what, format!("{path}: {error}"));
            }
            this.refresh_content(id, cx);
        });
        cx.notify();
    }

    pub(super) fn installed(&self, build: &Profile, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self
            .details_of(&build.id)
            .and_then(|details| details.content.as_ref());
        let body = div()
            .flex_1()
            .min_h_0()
            .pt(px(16.))
            .max_w(px(900.))
            .flex()
            .flex_col();
        match content {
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
            Some(Ok(items)) => {
                let shown = self.shown_items(items, cx).len();
                let why = self.content_lock(build).or_else(|| {
                    let from_pack = items.iter().any(|item| item.locked);
                    from_pack
                        .then_some("Файли модпака оновлюються й прибираються лише разом із ним.")
                });
                body.child(self.installed_bar(items, cx))
                    .children(why.map(|why| self.hint(why).flex_shrink_0().pt(px(12.))))
                    .child(if shown == 0 {
                        self.hint("Нічого не знайдено.")
                            .pt(px(20.))
                            .into_any_element()
                    } else {
                        uniform_list(
                            "installed",
                            shown,
                            cx.processor(|this, range: Range<usize>, _, cx| {
                                this.installed_rows(range, cx)
                            }),
                        )
                        .flex_1()
                        .min_h_0()
                        .mt(px(6.))
                        .pb(px(24.))
                        .into_any_element()
                    })
            }
        }
    }

    /// Над списком: пошук, дії з вибраним або запитання.
    fn installed_bar(&self, items: &[ContentItem], cx: &mut Context<Self>) -> Div {
        let bar = div()
            .flex_shrink_0()
            .min_h(px(44.))
            .flex()
            .items_center()
            .gap(px(10.));
        if let Some(question) = &self.installed.question {
            return self.installed_question(bar, question, items, cx);
        }
        let picked = &self.installed.picked;
        if !picked.is_empty() {
            let act = |id: &'static str, label: &'static str, change: Change| {
                self.link(id, label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let paths = this.picked_paths(change);
                        this.ask_change(change, paths, cx);
                    }))
            };
            return bar
                .child(
                    div()
                        .flex_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("Вибрано: {}", picked.len())),
                )
                .child(act("picked-enable", "Увімкнути", Change::Enable))
                .child(act("picked-disable", "Вимкнути", Change::Disable))
                .child(act("picked-remove", "Видалити", Change::Remove))
                .child(
                    self.link("picked-clear", "Скасувати вибір")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.installed.forget();
                            cx.notify();
                        })),
                );
        }
        let kinds = KINDS.map(|(_, label)| label.into()).to_vec();
        bar.child(
            self.field(Input::new(&self.installed.query).appearance(false))
                .flex_1()
                .min_w_0()
                .h(px(40.))
                .pl(px(14.))
                .child(icon("search", 17., self.palette().muted)),
        )
        .child(self.menu(
            "installed-kind",
            kinds,
            self.installed.kind,
            200.,
            cx,
            |this, index, _, _| this.installed.kind = index,
        ))
    }

    /// Вибрані файли, яких дія справді стосується.
    fn picked_paths(&self, change: Change) -> Vec<String> {
        let items = self
            .selected()
            .and_then(|build| self.details_of(&build.id))
            .map_or(&[][..], |details| details.items());
        items
            .iter()
            .filter(|item| self.installed.picked.contains(&item.path))
            .filter(|item| match change {
                Change::Enable => !item.enabled,
                Change::Disable => item.enabled,
                Change::Remove => true,
            })
            .map(|item| item.path.clone())
            .collect()
    }

    fn installed_question(
        &self,
        bar: Div,
        question: &Question,
        items: &[ContentItem],
        cx: &mut Context<Self>,
    ) -> Div {
        let chosen: Vec<_> = items
            .iter()
            .filter(|item| question.paths.contains(&item.path))
            .collect();
        let removing = question.change == Change::Remove;
        let (verb, action) = match question.change {
            Change::Enable => ("Увімкнути", "Увімкнути"),
            Change::Disable => ("Вимкнути", "Вимкнути"),
            Change::Remove => ("Видалити назавжди", "Видалити"),
        };
        let mut notes = Vec::new();
        let needed = dependents(items, &question.paths);
        if question.change != Change::Enable && !needed.is_empty() {
            notes.push(format!("Без цього не працюватимуть: {}.", names(&needed)));
        }
        if chosen.iter().any(|item| item.pack_default) {
            notes.push("Це частина модпака, без неї він може зламатися.".to_owned());
        }
        if removing {
            notes.push(if chosen.iter().all(|item| item.project_id.is_some()) {
                "У кошик файл не потрапить, але його можна знову встановити з каталогу.".to_owned()
            } else {
                "У кошик файл не потрапить, і в каталозі його немає.".to_owned()
            });
        }
        bar.py(px(6.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{verb}: {}?", names(&chosen))),
                    )
                    .children(notes.into_iter().map(|note| self.hint(note))),
            )
            .child(
                self.pill("change-confirm")
                    .h(px(40.))
                    .px(px(18.))
                    .text_size(px(15.))
                    .child(action)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(question) = this.installed.question.take() {
                            this.change_items(question.change, question.paths, cx);
                        }
                    })),
            )
            .child(
                self.link("change-cancel", "Скасувати")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.installed.question = None;
                        cx.notify();
                    })),
            )
    }

    fn installed_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(build) = self.selected().cloned() else {
            return Vec::new();
        };
        let items: Vec<ContentItem> = self
            .details_of(&build.id)
            .map(|details| self.shown_items(details.items(), cx))
            .unwrap_or_default()
            .into_iter()
            .skip(range.start)
            .take(range.len())
            .cloned()
            .collect();
        for key in items.iter().filter_map(picture) {
            self.want_picture(key, cx);
        }
        items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                self.installed_row(&build, range.start + index, item, cx)
                    .into_any_element()
            })
            .collect()
    }

    fn installed_row(
        &self,
        build: &Profile,
        index: usize,
        item: &ContentItem,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = self.palette();
        let busy = self.is_item_updating(&build.id, &item.path);
        // Файли модпака ядро віддає без шляху: змінювати їх окремо не можна.
        let open = self.content_lock(build).is_none() && !item.path.is_empty() && !busy;
        let picked = self.installed.picked.contains(&item.path);
        let kind = match item.kind.as_str() {
            "resourcepack" => Some("Пакет ресурсів"),
            "shaderpack" => Some("Шейдер"),
            "datapack" => Some("Пакет даних"),
            _ => None,
        };
        let state = (!item.enabled).then_some("Вимкнено");
        let about = [Some(source(item)), kind, state]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
        let path = item.path.clone();
        let pick = control(("pick", index))
            .role(Role::CheckBox)
            .aria_label(format!("Вибрати {}", item.name))
            .size(px(24.))
            .justify_center()
            .rounded(px(7.))
            .when(!open, |this| this.opacity(0.35).cursor_default())
            .child(
                div()
                    .size(px(18.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(tone(palette.line, 0.7))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(picked, |this| {
                        this.bg(rgb(palette.accent))
                            .border_color(rgb(palette.accent))
                            .child(icon("check", 13., palette.on_accent))
                    }),
            )
            .when(open, |this| {
                let path = path.clone();
                this.on_click(cx.listener(move |this, _, _, cx| {
                    this.installed.question = None;
                    if !this.installed.picked.remove(&path) {
                        this.installed.picked.insert(path.clone());
                    }
                    cx.notify();
                }))
            });
        let update = (item.can_update() && open).then(|| {
            let (id, path) = (build.id.clone(), path.clone());
            icon_button(
                ("item-update", index),
                "download",
                format!("Оновити {}", item.name),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.update_item(id.clone(), path.clone(), cx);
            }))
        });
        let toggle = {
            let path = path.clone();
            Switch::new(("item-enabled", index))
                .checked(item.enabled)
                .disabled(!open)
                .accessibility_label(format!("{}: увімкнено", item.name))
                .color(rgb(palette.accent))
                .on_change(cx.listener(move |this, on: &bool, _, cx| {
                    let change = if *on { Change::Enable } else { Change::Disable };
                    this.ask_change(change, vec![path.clone()], cx);
                }))
        };
        let remove = icon_button(
            ("item-remove", index),
            "trash",
            format!("Видалити {}", item.name),
        )
        .when(!open, |this| this.opacity(0.35).cursor_default())
        .when(open, |this| {
            this.on_click(cx.listener(move |this, _, _, cx| {
                this.ask_change(Change::Remove, vec![path.clone()], cx);
            }))
        });
        let glyph = match picture(item).and_then(|key| self.pictures.get(&key)) {
            Some(picture) => img(ImageSource::Render(picture))
                .size(px(ICON))
                .flex_shrink_0()
                .rounded(px(8.))
                .into_any_element(),
            None => self.project_icon(None, ICON),
        };
        div()
            .w_full()
            .h(px(ROW))
            .flex()
            .items_center()
            .gap(px(12.))
            .border_b_1()
            .border_color(tone(palette.line, 0.25))
            .child(pick)
            .child(
                div()
                    .opacity(if item.enabled { 1. } else { 0.5 })
                    .child(glyph),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tone(TEXT, if item.enabled { 1. } else { 0.6 }))
                            .child(item.name.clone()),
                    )
                    .child(self.hint(about).text_size(px(12.5)).truncate()),
            )
            .child(
                self.hint(item.version.clone().unwrap_or_default())
                    .max_w(px(180.))
                    .text_size(px(12.5))
                    .truncate(),
            )
            .children(update)
            .child(if busy {
                div()
                    .w(px(36.))
                    .flex()
                    .justify_center()
                    .child(spinner(("item-busy", index), 16., palette.accent))
                    .into_any_element()
            } else {
                toggle.into_any_element()
            })
            .child(remove)
    }
}

#[cfg(test)]
mod tests {
    use super::{dependents, names};
    use crate::models::ContentItem;

    fn item(name: &str, requires: &[&str], enabled: bool) -> ContentItem {
        serde_json::from_value(serde_json::json!({
            "path": format!("mods/{name}.jar"), "name": name, "project_id": name,
            "requires": requires, "enabled": enabled,
        }))
        .unwrap()
    }

    #[test]
    fn finds_enabled_mods_that_need_the_removed_one() {
        let items = [
            item("api", &[], true),
            item("menu", &["api"], true),
            item("off", &["api"], false),
            item("other", &[], true),
        ];
        let needed = dependents(&items, &["mods/api.jar".into()]);
        assert_eq!(names(&needed), "menu");
        // Якщо прибирають обидва, попереджати нема про що.
        assert!(dependents(&items, &["mods/api.jar".into(), "mods/menu.jar".into()]).is_empty());
    }

    #[test]
    fn long_lists_are_shortened() {
        let items = ["a", "b", "c", "d", "e"].map(|name| item(name, &[], true));
        assert_eq!(names(&items.iter().collect::<Vec<_>>()), "a, b, c та ще 2");
    }
}
