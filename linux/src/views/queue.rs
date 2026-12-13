use std::cell::RefCell;
use std::rc::Rc;

use gtk4::{Align, Orientation, glib};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use serde_json::json;

use crate::i18n::tr;
use crate::models::InstallJob;
use crate::views::AppContext;

#[derive(Clone)]
pub struct QueueView {
    pub root: gtk4::Box,
    ctx: AppContext,
    list_box: gtk4::ListBox,
    empty_state: adw::StatusPage,
    scroll: gtk4::ScrolledWindow,
    jobs: Rc<RefCell<Vec<InstallJob>>>,
    on_active_count_changed: Rc<RefCell<Option<Box<dyn Fn(usize)>>>>,
}

impl QueueView {
    pub fn new(ctx: AppContext) -> Self {
        let root = gtk4::Box::new(Orientation::Vertical, 12);
        root.set_margin_top(16);
        root.set_margin_bottom(20);
        root.set_margin_start(24);
        root.set_margin_end(24);

        let header = gtk4::Box::new(Orientation::Horizontal, 12);
        let title = gtk4::Label::new(Some(&tr("Черга завантажень")));
        title.add_css_class("title-2");
        title.set_halign(Align::Start);
        title.set_hexpand(true);
        header.append(&title);

        let refresh_btn = gtk4::Button::from_icon_name("view-refresh-symbolic");
        refresh_btn.set_tooltip_text(Some(&tr("Оновити")));
        header.append(&refresh_btn);
        root.append(&header);

        let list_box = gtk4::ListBox::new();
        list_box.add_css_class("boxed-list");
        list_box.set_selection_mode(gtk4::SelectionMode::None);

        let scroll = gtk4::ScrolledWindow::new();
        scroll.set_vexpand(true);
        scroll.set_child(Some(&list_box));

        let empty_state = adw::StatusPage::builder()
            .icon_name("folder-download-symbolic")
            .title(&tr("Черга порожня"))
            .description(&tr("Активні завантаження модпаків, модів і Java відображатимуться тут."))
            .build();
        empty_state.set_vexpand(true);
        empty_state.set_visible(true);
        scroll.set_visible(false);

        root.append(&scroll);
        root.append(&empty_state);

        let view = Self {
            root,
            ctx,
            list_box,
            empty_state,
            scroll,
            jobs: Rc::new(RefCell::new(Vec::new())),
            on_active_count_changed: Rc::new(RefCell::new(None)),
        };

        let v = view.clone();
        refresh_btn.connect_clicked(move |_| v.refresh());
        view
    }

    pub fn set_active_count_callback(&self, cb: impl Fn(usize) + 'static) {
        *self.on_active_count_changed.borrow_mut() = Some(Box::new(cb));
    }

    pub fn refresh(&self) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            if let Ok(jobs) = this
                .ctx
                .core
                .call::<Vec<InstallJob>>(json!({ "method": "queue" }))
                .await
            {
                *this.jobs.borrow_mut() = jobs;
                this.render();
            }
        });
    }

    pub fn on_job_event(&self, job: InstallJob) {
        {
            let mut jobs = self.jobs.borrow_mut();
            if let Some(existing) = jobs.iter_mut().find(|j| j.job_id == job.job_id) {
                *existing = job;
            } else {
                jobs.insert(0, job);
            }
        }
        self.render();
    }

    fn render(&self) {
        while let Some(child) = self.list_box.first_child() {
            self.list_box.remove(&child);
        }

        let jobs = self.jobs.borrow();
        let active_count = jobs
            .iter()
            .filter(|j| matches!(j.status.as_str(), "queued" | "running"))
            .count();
        if let Some(cb) = self.on_active_count_changed.borrow().as_ref() {
            cb(active_count);
        }

        let is_empty = jobs.is_empty();
        self.scroll.set_visible(!is_empty);
        self.empty_state.set_visible(is_empty);

        for job in jobs.iter() {
            let row_box = gtk4::Box::new(Orientation::Vertical, 8);
            row_box.set_margin_top(10);
            row_box.set_margin_bottom(10);
            row_box.set_margin_start(14);
            row_box.set_margin_end(14);

            let top = gtk4::Box::new(Orientation::Horizontal, 10);
            let profiles = self.ctx.profiles.borrow();
            let title = job
                .instance_id
                .as_deref()
                .map(|id| {
                    profiles
                        .iter()
                        .find(|p| p.id == id)
                        .map(|p| p.name.as_str())
                        .unwrap_or(id)
                })
                .map(str::to_owned)
                .unwrap_or_else(|| tr("Завдання встановлення"));
            let title_lbl = gtk4::Label::new(Some(&title));
            title_lbl.add_css_class("heading");
            title_lbl.set_halign(Align::Start);
            title_lbl.set_hexpand(true);
            top.append(&title_lbl);

            let status_text = job.phase.as_deref().unwrap_or(&job.status);
            let status_lbl = gtk4::Label::new(Some(status_text));
            status_lbl.add_css_class("caption");
            status_lbl.add_css_class("muted-label");
            top.append(&status_lbl);

            if job.can_pause {
                let action = if job.paused { "resume" } else { "pause" };
                let label = if job.paused { "Продовжити" } else { "Пауза" };
                let btn = gtk4::Button::with_label(label);
                let ctx = self.ctx.clone();
                let job_id = job.job_id;
                btn.connect_clicked(move |_| {
                    let ctx = ctx.clone();
                    glib::spawn_future_local(async move {
                        if let Err(err) = ctx
                            .core
                            .call::<serde_json::Value>(json!({
                                "method": "job",
                                "id": job_id,
                                "action": action
                            }))
                            .await
                        {
                            ctx.show_toast(&err);
                        }
                    });
                });
                top.append(&btn);
            }

            if job.can_cancel {
                let btn = gtk4::Button::from_icon_name("process-stop-symbolic");
                btn.set_tooltip_text(Some("Скасувати"));
                let ctx = self.ctx.clone();
                let job_id = job.job_id;
                btn.connect_clicked(move |_| {
                    let ctx = ctx.clone();
                    glib::spawn_future_local(async move {
                        if let Err(err) = ctx
                            .core
                            .call::<serde_json::Value>(json!({
                                "method": "job",
                                "id": job_id,
                                "action": "cancel"
                            }))
                            .await
                        {
                            ctx.show_toast(&err);
                        }
                    });
                });
                top.append(&btn);
            }

            if matches!(job.status.as_str(), "failed" | "cancelled") {
                let retry_btn = gtk4::Button::with_label("Повторити");
                let ctx = self.ctx.clone();
                let job_id = job.job_id;
                retry_btn.connect_clicked(move |_| {
                    let ctx = ctx.clone();
                    glib::spawn_future_local(async move {
                        if let Err(err) = ctx
                            .core
                            .call::<serde_json::Value>(json!({
                                "method": "job",
                                "id": job_id,
                                "action": "retry"
                            }))
                            .await
                        {
                            ctx.show_toast(&err);
                        }
                    });
                });
                top.append(&retry_btn);

                let diag_btn = gtk4::Button::with_label("Діагностика");
                let ctx_d = self.ctx.clone();
                let job_id_d = job.job_id;
                diag_btn.connect_clicked(move |_| {
                    let ctx = ctx_d.clone();
                    glib::spawn_future_local(async move {
                        match ctx
                            .core
                            .call::<serde_json::Value>(json!({
                                "method": "job_diagnostics",
                                "id": job_id_d
                            }))
                            .await
                        {
                            Ok(val) => {
                                let text = serde_json::to_string_pretty(&val)
                                    .unwrap_or_else(|_| val.to_string());
                                if let Some(display) = gtk4::gdk::Display::default() {
                                    display.clipboard().set_text(&text);
                                }
                                let dlg = adw::MessageDialog::new(
                                    Some(&ctx.window),
                                    Some("Діагностика завдання (скопійовано)"),
                                    Some(&text),
                                );
                                dlg.add_response("ok", "Гаразд");
                                dlg.present();
                            }
                            Err(err) => ctx.show_toast(&err),
                        }
                    });
                });
                top.append(&diag_btn);
            }

            row_box.append(&top);

            if let Some(progress) = job.progress {
                let bar = gtk4::ProgressBar::new();
                bar.set_fraction(progress.clamp(0.0, 1.0));
                row_box.append(&bar);
            }

            if let Some(err) = &job.error {
                let err_lbl = gtk4::Label::new(Some(err));
                err_lbl.set_halign(Align::Start);
                err_lbl.add_css_class("error");
                err_lbl.set_wrap(true);
                row_box.append(&err_lbl);
            }

            self.list_box.append(&row_box);
        }
    }
}
