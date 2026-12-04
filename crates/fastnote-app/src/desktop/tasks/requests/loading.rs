use std::rc::Rc;
use std::time::Duration;

use slint::{Timer, TimerMode};

use crate::desktop::runtime::Runtime;
use crate::tasks::DetailPurpose;

use super::super::policy::{needs_page_load, today_page_visible};

impl Runtime {
    /// 内核装配即启动同一个日期检测，DB 就绪时的重复调用不重启计时或读取业务页。
    pub(in crate::desktop) fn start_kernel_tasks(self: &Rc<Self>) {
        if self.finished.get() || self.task_day_timer.running() {
            return;
        }
        self.observe_task_clock();
        let weak = Rc::downgrade(self);
        self.task_day_timer
            .start(TimerMode::Repeated, Duration::from_secs(30), move || {
                if let Some(runtime) = weak.upgrade() {
                    runtime.sample_ui_resources();
                    runtime.refresh_task_clock();
                }
            });
    }

    /// 当前页面真正可见后才补读；重复显示和原生恢复共用同一在途门控。
    pub(in crate::desktop) fn start_page_tasks(self: &Rc<Self>) {
        if !self.ready.get()
            || self.finished.get()
            || self.closing.get()
            || !self.main_content_visible()
        {
            return;
        }
        let check = self.observe_task_clock();
        self.sync_shell_date(check.sample.local.date());
        self.ensure_current_page_resources();
        let page = self.controller.borrow().shell_view().page_label;
        if page == "计划板" {
            self.board_send(fastnote_store::board::BoardCommand::Load);
            return;
        }
        if page == "日记" {
            self.load_journal();
            return;
        }
        if self.controller.borrow().shell_view().page_label == "小记" {
            self.load_notes();
            return;
        }
        if self.calendar_page_visible() {
            self.load_calendar();
            return;
        }
        if !self.today_page_visible() {
            return;
        }
        let needed = {
            let tasks = self.tasks.borrow();
            needs_page_load(
                self.today_dirty.get(),
                tasks.today.is_some(),
                tasks.latest_today,
            )
        };
        if needed {
            self.request_today();
        }
        self.sync_task_editor();
        self.restore_selected_task();
        self.defer_task_resume();
        let selected = self
            .tasks
            .borrow()
            .editor
            .as_ref()
            .filter(|editor| editor.in_flight.is_none())
            .map(|editor| editor.detail.task.id);
        if self.detail_dirty.get() {
            if let Some(id) = selected {
                self.request_task_detail(DetailPurpose::Refresh(id));
            }
        }
    }

    /// 外壳会在动作返回后投影路由，不能在旧页面仍显示时提前读取新页面。
    pub(in crate::desktop) fn defer_page_tasks(self: &Rc<Self>) {
        let weak = self.page_target();
        Timer::single_shot(Duration::ZERO, move || {
            if let Some(runtime) = weak.upgrade() {
                runtime.start_page_tasks();
            }
        });
    }

    pub(in crate::desktop) fn today_page_visible(&self) -> bool {
        let page = self.controller.borrow().shell_view().page_label;
        self.with_ui(|ui| {
            today_page_visible(
                self.main_content_visible(),
                page,
                ui.shell.component().get_current_page().as_str(),
            ) && ui.today_presenter.borrow().is_some()
        })
        .unwrap_or(false)
    }

    /// 隐藏只失效、取消普通打开/刷新意图；必要保存/删除确认读仍由内核接收。
    pub(in crate::desktop) fn task_page_hidden(&self) {
        self.journal_shortcut.set(Default::default());
        self.release_notes();
        self.release_journal();
        self.release_calendar();
        self.release_data_page();
        self.pending_effects.borrow_mut().discard_page_effects();
        self.capture_task_resume();
        let mut epoch = self.ui_epoch.get();
        epoch.invalidate_page();
        self.ui_epoch.set(epoch);
        self.today_dirty.set(true);
        self.detail_dirty.set(true);
        {
            let mut tasks = self.tasks.borrow_mut();
            tasks.invalidate_today_read();
            tasks.cancel_page_reads();
        }
        let _ = self.with_ui(|ui| {
            ui.content_active.set(false);
            ui.task_feedback_timer.stop();
            ui.task_saving_visible.set(false);
        });
    }
}

#[cfg(test)]
mod tests;
