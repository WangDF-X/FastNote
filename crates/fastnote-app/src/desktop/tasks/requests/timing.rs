use std::cell::Cell;
use std::rc::Rc;

use fastnote_core::{NaiveDate, TaskClock};

use crate::clock::{ClockCheck, ClockTracker, SystemClock};
use crate::desktop::runtime::Runtime;
use crate::tasks::{DetailPurpose, TaskSession};

/// 时间检查只更新轻量内核状态，不调用窗口；已失效的期限不会每次 tick 重复触发。
fn observe_invalidation(
    tracker: &mut ClockTracker,
    clock: &impl TaskClock,
    tasks: &mut TaskSession,
    today_dirty: &Cell<bool>,
    detail_dirty: &Cell<bool>,
) -> ClockCheck {
    let mut check = tracker.observe(clock);
    check.changed |= !today_dirty.get() && tasks.needs_clock_refresh(check.sample.local);
    if check.changed {
        today_dirty.set(true);
        detail_dirty.set(true);
        tasks.invalidate_today_read();
    }
    check
}

impl Runtime {
    /// SHELL-03 T2.4：隐藏期间仍观察日期/时区，必要读取由可见页入口另行决定。
    pub(in crate::desktop) fn observe_task_clock(&self) -> ClockCheck {
        observe_invalidation(
            &mut self.task_clock.borrow_mut(),
            &SystemClock,
            &mut self.tasks.borrow_mut(),
            &self.today_dirty,
            &self.detail_dirty,
        )
    }

    /// 内核 tick 不向不可见页面请求或投影；可见今日页失效时只安排必要补读。
    pub(in crate::desktop) fn refresh_task_clock(self: &Rc<Self>) {
        if self.finished.get() {
            return;
        }
        let check = self.observe_task_clock();
        self.sync_shell_date(check.sample.local.date());
        if check.changed {
            // 时钟/时区变化后立即复核提醒计时器，不复用旧采样。
            self.resync_reminders();
            self.schedule_reminder_wakeup();
        }
        if self.board_page_visible()
            && self.ready.get()
            && !self.closing.get()
            && !self
                .with_ui(|ui| {
                    ui.shell.component().get_board_modal_open()
                        || ui.shell.component().get_task_detail_visible()
                })
                .unwrap_or(true)
        {
            self.board_send(fastnote_store::board::BoardCommand::Load);
        }
        if !check.changed || !self.ready.get() || self.closing.get() || !self.today_page_visible() {
            return;
        }
        self.request_today();
        let selected = self
            .tasks
            .borrow()
            .editor
            .as_ref()
            .filter(|editor| editor.in_flight.is_none())
            .map(|editor| editor.detail.task.id);
        if let Some(id) = selected {
            self.request_task_detail(DetailPurpose::Refresh(id));
        }
    }

    /// D-SHELL-02：共享日期先于业务页门控刷新；隐藏不投影、不创建会话或查询。
    pub(in crate::desktop) fn sync_shell_date(&self, date: NaiveDate) {
        if !self.main_content_visible() {
            return;
        }
        let _ = self.with_ui(|ui| ui.shell.set_local_date(date));
    }
}

#[cfg(test)]
mod tests;
