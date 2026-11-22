use std::rc::Rc;
use std::time::Duration;

use fastnote_core::NaiveDate;
use slint::{ComponentHandle, Timer};

use crate::routing::Route;

use super::super::runtime::Runtime;

/// SET-03：全局日记只保留一个轻量打开/焦点意图，不持有正文或 UI 句柄。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::desktop) struct JournalShortcut {
    open: Option<NaiveDate>,
    focus: Option<NaiveDate>,
}

impl JournalShortcut {
    fn request(&mut self, date: NaiveDate) {
        self.open = Some(date);
        self.focus = Some(date);
    }

    fn pending(&self) -> bool {
        self.open.is_some() || self.focus.is_some()
    }

    /// 用户的后续导航替换旧意图；原保存保护恢复同一规范动作时保留。
    pub(in crate::desktop) fn retain_navigation(&mut self, action: &str) {
        if self
            .focus
            .or(self.open)
            .is_some_and(|date| action != Route::Journal { date }.to_action())
        {
            *self = Self::default();
        }
    }

    fn take_open(&mut self, route: Route, visible: bool, blocked: bool) -> Option<NaiveDate> {
        let date = self.open?;
        if !ready(route, date, visible, blocked) {
            return None;
        }
        self.open.take()
    }

    fn take_focus(
        &mut self,
        route: Route,
        visible: bool,
        blocked: bool,
        editor_date: Option<NaiveDate>,
    ) -> Option<NaiveDate> {
        let date = self.focus?;
        if self.open.is_some() || editor_date != Some(date) || !ready(route, date, visible, blocked)
        {
            return None;
        }
        self.focus.take()
    }

    fn fail(&mut self, date: NaiveDate) {
        if self.open == Some(date) || self.focus == Some(date) {
            *self = Self::default();
        }
    }
}

fn ready(route: Route, date: NaiveDate, visible: bool, blocked: bool) -> bool {
    route == Route::Journal { date } && visible && !blocked
}

impl Runtime {
    /// 先确认今日路由再显式显示主窗，不为冷恢复读取上次的历史正文。
    pub(in crate::desktop) fn new_journal_shortcut(self: &Rc<Self>) {
        if self.dialog_blocked() || self.transient_input_blocks_close() {
            self.journal_shortcut.set(JournalShortcut::default());
            self.show_main();
            return;
        }
        let date = self.observe_task_clock().sample.local.date();
        let mut request = JournalShortcut::default();
        request.request(date);
        self.journal_shortcut.set(request);
        self.dispatch_action(Route::Journal { date }.to_action());
        self.show_main();
        if !self.main_visible() {
            self.journal_shortcut.set(JournalShortcut::default());
        }
    }

    /// 日记可见后复用既有打开/保存保护；同日期在途读取不重复提交。
    pub(super) fn apply_requested_journal(self: &Rc<Self>) {
        let mut request = self.journal_shortcut.get();
        let route = self.controller.borrow().route();
        let date = request.take_open(
            route,
            self.journal_visible(),
            self.dialog_blocked() || self.ime_composing() || self.closing.get(),
        );
        self.journal_shortcut.set(request);
        if let Some(date) = date {
            let reading = {
                let session = self.journal.borrow();
                session.entry_request != 0 && session.pending_date == Some(date)
            };
            if !reading {
                self.open_journal(date);
            }
            let accepted = {
                let session = self.journal.borrow();
                session.editor_date() == Some(date)
                    || (session.entry_request != 0 && session.pending_date == Some(date))
                    || session.after_save.as_deref()
                        == Some(format!("journal-date:{date}").as_str())
            };
            if !accepted {
                self.fail_requested_journal(date);
            }
        }
        self.defer_requested_journal_focus();
    }

    /// 读取失败取消当前意图，旧日期失败不能取消新请求。
    pub(super) fn fail_requested_journal(&self, date: NaiveDate) {
        let mut request = self.journal_shortcut.get();
        request.fail(date);
        self.journal_shortcut.set(request);
    }

    /// 等正文就绪后聚焦；只借用当前窗口代次，不建窗、不轮询、不抢模态焦点。
    pub(super) fn defer_requested_journal_focus(self: &Rc<Self>) {
        if !self.journal_shortcut.get().pending() {
            return;
        }
        let target = self.ui_target();
        Timer::single_shot(Duration::ZERO, move || {
            let Some(runtime) = target.upgrade() else {
                return;
            };
            let mut request = runtime.journal_shortcut.get();
            let date = request.take_focus(
                runtime.controller.borrow().route(),
                runtime.journal_visible(),
                runtime.dialog_blocked() || runtime.ime_composing() || runtime.closing.get(),
                runtime.journal.borrow().editor_date(),
            );
            runtime.journal_shortcut.set(request);
            if date.is_some() {
                runtime.journal.borrow_mut().preview = false;
                runtime.sync_journal();
                let _ = runtime.with_ui(|ui| {
                    ui.shell
                        .component()
                        .global::<fastnote_ui::ShellFocus>()
                        .set_anchor("journal:content".into());
                    ui.shell.component().invoke_restore_task_focus();
                });
            }
        });
    }
}

#[cfg(test)]
mod tests;
