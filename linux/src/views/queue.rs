use std::cell::RefCell;
use std::rc::Rc;

use gtk4::{Align, Orientation, glib};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use serde_json::json;

use crate::i18n::{install_label, tr};
use crate::models::InstallJob;
use crate::views::{AppContext, friendly_install_error};

#[derive(Clone)]
pub struct QueueView {
    pub root: gtk4::Box,
    ctx: AppContext,
    list_box: gtk4::ListBox,
    empty_state: adw::StatusPage,
    scroll: gtk4::ScrolledWindow,
    jobs: Rc<RefCell<Vec<InstallJob>>>,
    rows: Rc<RefCell<Vec<JobRow>>>,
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
        refresh_btn.set_tooltip_text(Some(&tr("Оновити список")));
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
            rows: Rc::new(RefCell::new(Vec::new())),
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

    /// Рядки оновлюємо на місці: перебудова на кожну подію прогресу губила б
    /// натискання на кнопки між двома подіями.
    pub fn render(&self) {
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

        let mut rows = self.rows.borrow_mut();
        let same_tail = |rows: &[JobRow], jobs: &[InstallJob]| {
            rows.len() == jobs.len()
                && rows.iter().zip(jobs).all(|(row, job)| row.job.borrow().job_id == job.job_id)
        };
        if !same_tail(&rows, &jobs) {
            let added = jobs.len().saturating_sub(rows.len());
            if !same_tail(&rows, &jobs[added..]) {
                while let Some(child) = self.list_box.first_child() {
                    self.list_box.remove(&child);
                }
                rows.clear();
            }
            let added = jobs.len() - rows.len();
            for (index, job) in jobs[..added].iter().enumerate() {
                let row = JobRow::new(&self.ctx, job.clone());
                self.list_box.insert(&row.root, index as i32);
                rows.insert(index, row);
            }
        }

        let profiles = self.ctx.profiles.borrow();
        for (row, job) in rows.iter().zip(jobs.iter()) {
            let name = job
                .instance_id
                .as_deref()
                .and_then(|id| profiles.iter().find(|p| p.id == id))
                .map(|p| p.name.clone())
                .unwrap_or_else(|| tr("Завдання встановлення"));
            row.update(job, &name);
        }
    }
}

struct JobRow {
    root: gtk4::Box,
    job: Rc<RefCell<InstallJob>>,
    title: gtk4::Label,
    status: gtk4::Label,
    pause_btn: gtk4::Button,
    cancel_btn: gtk4::Button,
    retry_btn: gtk4::Button,
    diag_btn: gtk4::Button,
    bar: gtk4::ProgressBar,
    error: gtk4::Label,
    error_detail: gtk4::Label,
}

impl JobRow {
    fn new(ctx: &AppContext, job: InstallJob) -> Self {
        let job = Rc::new(RefCell::new(job));
        let root = gtk4::Box::new(Orientation::Vertical, 8);
        root.set_margin_top(10);
        root.set_margin_bottom(10);
        root.set_margin_start(14);
        root.set_margin_end(14);

        let top = gtk4::Box::new(Orientation::Horizontal, 10);
        let title = gtk4::Label::new(None);
        title.add_css_class("heading");
        title.set_halign(Align::Start);
        title.set_hexpand(true);
        title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        top.append(&title);

        let status = gtk4::Label::new(None);
        status.add_css_class("caption");
        status.add_css_class("muted-label");
        top.append(&status);

        let pause_btn = gtk4::Button::with_label(&tr("Пауза"));
        {
            let ctx = ctx.clone();
            let job = job.clone();
            pause_btn.connect_clicked(move |_| {
                let action = if job.borrow().paused { "resume" } else { "pause" };
                send_job_action(&ctx, &job, action);
            });
        }
        top.append(&pause_btn);

        let cancel_btn = gtk4::Button::from_icon_name("process-stop-symbolic");
        cancel_btn.set_tooltip_text(Some(&tr("Скасувати")));
        {
            let ctx = ctx.clone();
            let job = job.clone();
            cancel_btn.connect_clicked(move |_| send_job_action(&ctx, &job, "cancel"));
        }
        top.append(&cancel_btn);

        let retry_btn = gtk4::Button::with_label(&tr("Повторити"));
        {
            let ctx = ctx.clone();
            let job = job.clone();
            retry_btn.connect_clicked(move |_| send_job_action(&ctx, &job, "retry"));
        }
        top.append(&retry_btn);

        let diag_btn = gtk4::Button::with_label(&tr("Діагностика"));
        {
            let ctx = ctx.clone();
            let job = job.clone();
            diag_btn.connect_clicked(move |_| show_job_diagnostics(&ctx, &job));
        }
        top.append(&diag_btn);
        root.append(&top);

        let bar = gtk4::ProgressBar::new();
        root.append(&bar);

        let error = gtk4::Label::new(None);
        error.set_halign(Align::Start);
        error.add_css_class("error");
        error.set_wrap(true);
        error.set_selectable(true);
        root.append(&error);

        let error_detail = gtk4::Label::new(None);
        error_detail.set_halign(Align::Start);
        error_detail.set_xalign(0.0);
        error_detail.add_css_class("caption");
        error_detail.add_css_class("monospace");
        error_detail.add_css_class("muted-label");
        error_detail.set_wrap(true);
        error_detail.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        error_detail.set_selectable(true);
        root.append(&error_detail);

        Self {
            root,
            job,
            title,
            status,
            pause_btn,
            cancel_btn,
            retry_btn,
            diag_btn,
            bar,
            error,
            error_detail,
        }
    }

    fn update(&self, job: &InstallJob, name: &str) {
        *self.job.borrow_mut() = job.clone();
        self.title.set_text(name);

        let status = install_label(&job.status);
        let phase = job
            .phase
            .as_deref()
            .filter(|_| matches!(job.status.as_str(), "queued" | "running"))
            .map(install_label)
            .filter(|phase| !phase.is_empty() && *phase != status);
        let mut text = match phase {
            Some(phase) => format!("{status} · {phase}"),
            None => status,
        };
        if let Some(progress) = job.progress.filter(|_| job.status == "running") {
            text.push_str(&format!(" · {:.0}%", progress.clamp(0.0, 1.0) * 100.0));
        }
        self.status.set_text(&text);

        self.pause_btn.set_visible(job.can_pause);
        self.pause_btn
            .set_label(&tr(if job.paused { "Продовжити" } else { "Пауза" }));
        self.cancel_btn.set_visible(job.can_cancel);
        // Скасоване завдання ядро не повторює: його файли вже прибрано.
        self.retry_btn
            .set_visible(matches!(job.status.as_str(), "failed" | "interrupted"));
        self.diag_btn.set_visible(matches!(
            job.status.as_str(),
            "failed" | "interrupted" | "canceled"
        ));
        self.bar
            .set_visible(job.progress.is_some() && matches!(job.status.as_str(), "queued" | "running"));
        self.bar.set_fraction(job.progress.unwrap_or(0.0).clamp(0.0, 1.0));
        self.error.set_visible(job.error.is_some());
        self.error_detail.set_visible(job.error.is_some());
        let detail = job.error.as_deref().unwrap_or("");
        self.error.set_text(&friendly_install_error(detail));
        self.error_detail.set_text(detail);
    }
}

fn send_job_action(ctx: &AppContext, job: &Rc<RefCell<InstallJob>>, action: &'static str) {
    let ctx = ctx.clone();
    let job_id = job.borrow().job_id;
    glib::spawn_future_local(async move {
        if let Err(err) = ctx
            .core
            .call::<serde_json::Value>(json!({ "method": "job", "id": job_id, "action": action }))
            .await
        {
            ctx.show_error(&err);
        }
    });
}

fn show_job_diagnostics(ctx: &AppContext, job: &Rc<RefCell<InstallJob>>) {
    let ctx = ctx.clone();
    let job_id = job.borrow().job_id;
    glib::spawn_future_local(async move {
        match ctx
            .core
            .call::<serde_json::Value>(json!({ "method": "job_diagnostics", "id": job_id }))
            .await
        {
            Ok(val) => {
                let text = serde_json::to_string_pretty(&val).unwrap_or_else(|_| val.to_string());
                if let Some(display) = gtk4::gdk::Display::default() {
                    display.clipboard().set_text(&text);
                }
                let dlg = adw::MessageDialog::new(
                    Some(&ctx.window),
                    Some(&tr("Діагностика завдання (скопійовано)")),
                    Some(&text),
                );
                dlg.add_response("ok", &tr("Гаразд"));
                dlg.present();
            }
            Err(err) => ctx.show_error(&err),
        }
    });
}
