//! Головна: назва збірки, запуск, характеристики, світи та оновлення.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Launcher, Library, MARGIN, Page, Retry, control, heading, icon, spinner};
use crate::models::{Profile, World};
use crate::text;
use crate::theme::{TEXT, tone};

/// На скільки характеристики заходять на сцену.
pub(super) const OVERLAP: f32 = 52.;
const STATS: f32 = 70.;
/// Найменше місце під світи та оновлення.
const LOWER: f32 = 250.;
const PILL: f32 = 129.;
/// Скільки світів видно, доки не натиснуто «Усі».
const WORLDS: usize = 2;

impl Launcher {
    pub(super) fn home(
        &self,
        build: &Profile,
        art_height: f32,
        window_height: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let top = (art_height - OVERLAP).min(window_height - STATS - LOWER);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_shrink_0()
                    .h(px(top))
                    .px(px(MARGIN))
                    .pb(px(40.))
                    .flex()
                    .flex_col()
                    .justify_end()
                    .gap(px(24.))
                    .child(title(&build.name, self.palette().shade))
                    .child(self.actions(build, cx)),
            )
            .child(self.stats(build))
            .child(
                div()
                    .id("lower")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(MARGIN))
                    .pt(px(30.))
                    .pb(px(20.))
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap(px(44.))
                            .child(self.worlds(build, cx))
                            .child(self.updates(build, cx)),
                    ),
            )
    }

    /// Збірок немає: або ядро ще відповідає, або не запустилося, або список справді порожній.
    pub(super) fn no_builds(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let column = div()
            .size_full()
            .px(px(MARGIN))
            // Місце для повідомлення внизу.
            .pb(px(132.))
            .flex()
            .flex_col()
            .justify_end()
            .items_start()
            .gap(px(20.));
        match &self.library {
            Library::Loading => column.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(spinner("core-wait", 20., TEXT))
                    .child("Запускаю ядро…"),
            ),
            Library::Failed(error) => column
                .child(title("Ядро не відповідає", self.palette().shade))
                .child(
                    self.failure("Лаунчер не зміг прочитати збірки.", error)
                        .max_w(px(760.)),
                )
                .child(
                    self.pill("core-retry")
                        .child("Спробувати ще раз")
                        .on_click(cx.listener(|this, _, _, cx| this.retry(Retry::Reload, cx))),
                ),
            Library::Ready(_) => {
                column
                    .child(title("Збірок поки немає", self.palette().shade))
                    .child("Створи першу: вибери версію Minecraft, а решту завантажить лаунчер.")
                    .child(self.pill("first-build").child("Нова збірка").on_click(
                        cx.listener(|this, _, window, cx| this.open_new_build(window, cx)),
                    ))
            }
        }
    }

    fn actions(&self, build: &Profile, cx: &mut Context<Self>) -> impl IntoElement {
        let id = build.id.clone();
        let job = self.job_of(&build.id);
        // Ядро вміє скасувати встановлення, але не запуск, який уже почався.
        let cancel = job
            .filter(|job| job.is_active() && job.can_cancel)
            .map(|job| job.job_id);
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(self.play_button(build, cx))
            .children((build.closing && !self.is_stopping(&build.id)).then(|| {
                let id = build.id.clone();
                round("kill", "x", "Завершити гру примусово")
                    .on_click(cx.listener(move |this, _, _, cx| this.stop(id.clone(), cx)))
            }))
            .children(cancel.map(|job| {
                round("cancel", "x", "Скасувати встановлення")
                    .on_click(cx.listener(move |this, _, _, cx| this.job_action(job, "cancel", cx)))
            }))
            .child(
                round("folder", "folder", "Відкрити папку збірки")
                    .on_click(cx.listener(move |this, _, _, cx| this.open_folder(&id, cx))),
            )
            .child(
                round("logs", "scroll-text", Page::Logs.label())
                    .on_click(cx.listener(|this, _, _, cx| this.open(Page::Logs, cx))),
            )
            .child(
                round("options", "ellipsis", Page::Options.label())
                    .on_click(cx.listener(|this, _, _, cx| this.open(Page::Options, cx))),
            )
            .children(self.status(build).map(|status| {
                // Тло потрібне, бо підпис лежить просто на картинці.
                div()
                    .h(px(48.))
                    .pl(px(20.))
                    .pr(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .rounded_full()
                    .bg(black().opacity(0.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(div().pr(px(8.)).child(status))
                    // Ядро вже повернуло збірку до робочого стану, тож у неї можна й просто грати.
                    .children(job.filter(|job| job.is_failed()).map(|job| {
                        let job = job.job_id;
                        self.link("job-retry", "Повторити").on_click(
                            cx.listener(move |this, _, _, cx| this.retry(Retry::Job(job), cx)),
                        )
                    }))
            }))
    }

    /// Пояснення поруч із кнопкою, коли збірка зайнята або її не можна запустити.
    fn status(&self, build: &Profile) -> Option<&'static str> {
        if build.quarantined {
            return Some("Збірка в карантині, запускати її не можна");
        }
        if self.is_updating(&build.id) {
            return Some("Оновлюю моди");
        }
        let job = self.job_of(&build.id)?;
        if job.is_failed() {
            Some("Встановлення не завершено")
        } else if job.paused {
            Some("Встановлення призупинено")
        } else if job.is_active() {
            Some(text::phase(job.phase.as_deref().unwrap_or_default()))
        } else {
            None
        }
    }

    fn play_button(&self, build: &Profile, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette();
        let id = build.id.clone();
        let job = self.job_of(&build.id);
        let waiting = |label: SharedString| self.still().min_w(px(PILL)).child(label);
        if let Some(job) = job.filter(|job| job.is_active()) {
            let Some(progress) = job.progress else {
                return waiting("Чекаю…".into()).into_any_element();
            };
            let progress = progress.clamp(0., 1.);
            return div()
                .relative()
                .h(px(48.))
                .w(px(PILL))
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .rounded_full()
                .text_size(px(17.))
                .font_weight(FontWeight::SEMIBOLD)
                .bg(black().opacity(0.6))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .h(px(48.))
                        // Вужча за власну висоту заливка вийшла б за край пігулки.
                        .w(px(48. + (PILL - 48.) * progress))
                        .rounded_full()
                        .bg(tone(palette.accent, 0.55)),
                )
                .child(div().relative().child(format!("{:.0}%", progress * 100.)))
                .into_any_element();
        }
        if self.is_stopping(&build.id) {
            return waiting("Зупиняю…".into()).into_any_element();
        }
        let pill = || self.pill("play").min_w(px(PILL));
        if build.closing {
            return waiting("Гра закривається…".into()).into_any_element();
        }
        if build.running {
            return pill()
                .child(
                    div()
                        .size(px(12.))
                        .rounded(px(2.))
                        .bg(rgb(palette.on_accent)),
                )
                .child("Зупинити")
                .on_click(cx.listener(move |this, _, _, cx| this.stop(id.clone(), cx)))
                .into_any_element();
        }
        if self.is_launching(&build.id) {
            return waiting("Запускаю…".into()).into_any_element();
        }
        let blocked = build.quarantined || self.is_updating(&build.id);
        pill()
            .when(blocked, |this| this.opacity(0.45).cursor_default())
            .child(triangle(palette.on_accent))
            .child("Грати")
            .on_click(cx.listener(|this, _, _, cx| this.play_selected(cx)))
            .into_any_element()
    }

    /// Показує лише те, що ядро справді знає про збірку.
    fn stats(&self, build: &Profile) -> impl IntoElement {
        let details = self.details_of(&build.id);
        let mods = details
            .filter(|details| matches!(details.content, Some(Ok(_))))
            .map(|details| {
                let mods = details.items().iter().filter(|item| item.kind == "mod");
                mods.count().to_string()
            });
        self.strip([
            ("Версія", Some(build.version.clone())),
            ("Завантажувач", Some(text::loader(&build.loader).to_owned())),
            ("Моди", mods),
            ("Награно", text::played(build.play_seconds)),
            ("Востаннє", build.last_played.as_deref().map(text::day)),
            (
                "Розмір",
                details.and_then(|details| text::size(details.size?)),
            ),
        ])
    }

    /// Рядок характеристик між двома лініями. Комірки без значення не показуються.
    pub(super) fn strip<const N: usize>(
        &self,
        cells: [(&'static str, Option<String>); N],
    ) -> impl IntoElement + use<N> {
        let palette = self.palette();
        let line = tone(palette.line, 0.4);
        div()
            .flex_shrink_0()
            .h(px(STATS))
            .mx(px(MARGIN))
            .flex()
            .flex_col()
            .child(div().h(px(1.5)).bg(rgb(palette.line)))
            .child(
                div().flex_1().flex().children(
                    cells
                        .into_iter()
                        .filter_map(|(name, value)| Some((name, value?)))
                        .enumerate()
                        .map(|(index, (name, value))| {
                            div()
                                .w(relative(1. / 6.))
                                .flex_shrink_0()
                                .flex()
                                .flex_col()
                                .justify_center()
                                .when(index > 0, |this| {
                                    this.border_l_1().border_color(line).pl(px(16.))
                                })
                                .child(self.hint(name).text_size(px(12.)).line_height(px(18.)))
                                .child(
                                    div()
                                        .text_size(px(17.))
                                        .line_height(px(25.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(value),
                                )
                        }),
                ),
            )
            .child(div().h(px(1.)).bg(line))
    }

    fn worlds(&self, build: &Profile, cx: &mut Context<Self>) -> impl IntoElement {
        const WIDTH: f32 = 214.;
        const GAP: f32 = 14.;
        let worlds = self
            .details_of(&build.id)
            .and_then(|details| details.worlds.as_ref());
        let column = div().flex_shrink_0().w(px(WIDTH * 2. + GAP));
        let header = div()
            .flex()
            .justify_between()
            .items_center()
            .h(px(20.))
            .child(heading("Світи"));
        let note = |note: Div| div().pt(px(12.)).child(note);
        match worlds {
            None => column.child(header).child(note(self.hint("Шукаю світи…"))),
            Some(Err(error)) => column
                .child(header)
                .child(note(self.failure("Не вдалося прочитати світи.", error))),
            Some(Ok(worlds)) if worlds.is_empty() => column.child(header).child(note(
                self.hint("Світів ще немає. Вони з’являться тут після першої гри."),
            )),
            Some(Ok(worlds)) => {
                let shown = if self.expanded_worlds {
                    worlds.len()
                } else {
                    WORLDS
                };
                column
                    .child(header.when(worlds.len() > WORLDS, |this| {
                        let label = if self.expanded_worlds {
                            "Згорнути".to_owned()
                        } else {
                            format!("Усі {}", worlds.len())
                        };
                        this.child(self.link("all-worlds", label).mr(px(-8.)).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.expanded_worlds = !this.expanded_worlds;
                                cx.notify();
                            }),
                        ))
                    }))
                    .child(div().pt(px(12.)).flex().flex_wrap().gap(px(GAP)).children(
                        worlds.iter().take(shown).enumerate().map(|(index, world)| {
                            self.world(build, index, world, cx)
                                .w(px(WIDTH + 4.))
                                .mx(px(-2.))
                        }),
                    ))
            }
        }
    }

    fn world(
        &self,
        build: &Profile,
        index: usize,
        world: &World,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (id, folder) = (build.id.clone(), world.entry.id.clone());
        let picture = div()
            .relative()
            .w_full()
            .h(px(122.))
            .child(
                img(self.art.world_for(&world.entry.id))
                    .size_full()
                    .rounded(px(9.))
                    .object_fit(ObjectFit::Cover),
            )
            // Іконка гри має лише 64 пікселі, тому розтягувати її на всю картку не варто.
            .children(world.icon.clone().map(|path| {
                img(path)
                    .absolute()
                    .left(px(10.))
                    .bottom(px(10.))
                    .size(px(48.))
                    .rounded(px(6.))
            }));
        control(("world", index))
            .aria_label(format!("Грати у світ {}", world.entry.name))
            .flex_col()
            .items_start()
            .rounded(px(11.))
            .hover(|style| style.opacity(0.85))
            .child(picture)
            .child(
                div()
                    .pt(px(8.))
                    .w_full()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(world.entry.name.clone()),
            )
            .children(world.entry.last_played.as_deref().map(|played| {
                self.hint(text::day(played))
                    .text_size(px(12.5))
                    .line_height(px(17.))
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_world(id.clone(), &folder, cx);
            }))
    }

    fn updates(&self, build: &Profile, cx: &mut Context<Self>) -> impl IntoElement {
        let details = self.details_of(&build.id);
        let content = details.and_then(|details| details.content.as_ref());
        let pending = details.map_or(0, |details| details.updates().count());
        let id = build.id.clone();
        let can_update = pending > 0 && !build.running && !self.is_updating(&build.id);
        div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .h(px(20.))
                    .mb(px(7.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(heading("Оновлення модів"))
                    .when(can_update, |this| {
                        this.child(self.link("update-all", "Оновити всі").mr(px(-8.)).on_click(
                            cx.listener(move |this, _, _, cx| this.update_all(id.clone(), cx)),
                        ))
                    }),
            )
            .map(|this| match content {
                None => this.child(self.hint("Перевіряю оновлення…").pt(px(5.))),
                Some(Err(error)) => this.child(
                    self.failure("Не вдалося перевірити оновлення.", error)
                        .pt(px(5.)),
                ),
                Some(Ok(items)) if items.is_empty() => {
                    this.child(self.hint("Модів немає").pt(px(5.)))
                }
                Some(Ok(items)) if pending == 0 && items.iter().all(|item| item.locked) => {
                    this.child(self.hint("Моди оновлюються разом із модпаком").pt(px(5.)))
                }
                Some(Ok(_)) if pending == 0 => {
                    this.child(self.hint("Нових версій немає").pt(px(5.)))
                }
                Some(Ok(items)) => this.children(
                    items
                        .iter()
                        .filter(|item| item.can_update())
                        .enumerate()
                        .map(|(index, item)| self.content_row(build, index, item, cx)),
                ),
            })
    }
}

pub(super) fn round(id: &'static str, glyph: &'static str, label: &'static str) -> Stateful<Div> {
    control(id)
        .aria_label(label)
        .size(px(48.))
        .justify_center()
        .rounded_full()
        .bg(black().opacity(0.36))
        .hover(|style| style.bg(black().opacity(0.55)))
        .active(|style| style.bg(black().opacity(0.7)))
        .child(icon(glyph, 19., TEXT))
}

/// Назва великими літерами. Що вона довша, то дрібніша, аби вміститися в один рядок.
pub(super) fn title(text: &str, shade: f32) -> impl IntoElement + use<> {
    let count = text.chars().count();
    let side = match count {
        0..=16 => 64.,
        17..=26 => 44.,
        _ => 32.,
    };
    // GPUI не вміє міжлітерного інтервалу, тому літери стоять окремо, трохи щільніше. Емодзі та
    // складені знаки так розпалися б, а довгу назву треба обрізати, тож їх виводимо цілим рядком.
    let simple = |letter: char| letter < '\u{0530}' && !('\u{0300}'..'\u{0370}').contains(&letter);
    let split = count <= 26 && text.chars().all(simple);
    div()
        .relative()
        .flex()
        .self_start()
        .max_w_full()
        .text_size(px(side))
        .line_height(px(side * if split { 1. } else { 1.2 }))
        .font_weight(FontWeight::BOLD)
        .child(div().absolute().inset(px(20.)).shadow(vec![BoxShadow {
            color: black().opacity(shade),
            offset: point(px(0.), px(2.)),
            blur_radius: px(32.),
            spread_radius: px(8.),
            inset: false,
        }]))
        .map(|this| {
            if split {
                this.children(
                    text.chars()
                        .map(|letter| div().mr(px(side * -0.043)).child(letter.to_string())),
                )
            } else {
                this.child(div().relative().min_w_0().truncate().child(text.to_owned()))
            }
        })
}

/// Суцільний трикутник: у наборі іконок є лише контурний.
fn triangle(color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |area, _, window, _| {
            let mut path = PathBuilder::fill();
            path.move_to(area.origin);
            path.line_to(area.origin + point(area.size.width, area.size.height / 2.));
            path.line_to(area.origin + point(px(0.), area.size.height));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, rgb(color));
            }
        },
    )
    .w(px(11.))
    .h(px(13.))
}
