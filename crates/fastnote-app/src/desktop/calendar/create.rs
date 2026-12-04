use std::rc::Rc;

use fastnote_core::{Command, CommandResult, NaiveDate, Task, TaskClock, TaskId};
use fastnote_store::TaskStoreError;
use fastnote_ui::{task_error_message, ShellFocus, ToastKind};
use slint::ComponentHandle;

use crate::clock::SystemClock;
use crate::desktop::runtime::Runtime;

pub(super) struct CalendarCreation {
    request: u64,
    title: String,
    date: NaiveDate,
    dialog: bool,
}

fn creation_date(value: &str) -> Result<NaiveDate, String> {
    fastnote_core::parse_task_date(value)
        .map_err(|error| task_error_message(error).to_owned())?
        .ok_or_else(|| "请填写开始日期。".to_owned())
}

fn may_restore_creation_focus(dialog: bool, form_open: bool, anchor: &str) -> bool {
    if dialog {
        form_open && anchor.starts_with("calendar:form:")
    } else {
        anchor == "calendar:quick"
    }
}

impl Runtime {
    pub(super) fn connect_calendar_creation(self: &Rc<Self>) {
        let _ = self.with_ui(|ui| {
            ui.shell.component().on_calendar_create({
                let target = self.ui_target();
                move |title, date, dialog| {
                    if let Some(runtime) = target.upgrade() {
                        runtime.create_calendar_task(title.to_string(), date.to_string(), dialog);
                    }
                }
            });
        });
    }

    /// SHELL-02 §7.3：无选中日时用今天；只为当前日历打开日面板和快速添加。
    pub(super) fn focus_calendar_create(&self, dialog: bool) {
        if !self.task_kernel_available()
            || !self.calendar_page_visible()
            || self.dialog_blocked()
            || self.calendar.borrow().creation.is_some()
        {
            return;
        }
        let date = {
            let mut state = self.calendar.borrow_mut();
            state.panel = true;
            *state
                .selected
                .get_or_insert_with(|| fastnote_core::Clock::today(&SystemClock))
        };
        let _ = self.with_ui(|ui| {
            let window = ui.shell.component();
            window.global::<ShellFocus>().set_anchor(
                if dialog {
                    "calendar:form:title"
                } else {
                    "calendar:quick"
                }
                .into(),
            );
            window.set_calendar_panel_open(true);
            if dialog {
                window.set_calendar_create_title("".into());
                window.set_calendar_create_date(date.to_string().into());
                window.set_calendar_create_error("".into());
                window.set_calendar_create_open(true);
            }
            window.invoke_restore_task_focus();
        });
        self.load_calendar();
    }

    pub(super) fn cancel_calendar_create(&self) {
        if self.calendar.borrow().creation.is_some() {
            return;
        }
        let _ = self.with_ui(|ui| {
            let window = ui.shell.component();
            window.set_calendar_create_open(false);
            window.set_calendar_create_title("".into());
            window.set_calendar_create_error("".into());
            window
                .global::<ShellFocus>()
                .set_anchor("calendar:new".into());
            window.invoke_restore_task_focus();
        });
    }

    fn create_calendar_task(self: &Rc<Self>, title: String, date: String, dialog: bool) {
        if !self.task_kernel_available()
            || !self.calendar_page_visible()
            || self.dialog_blocked()
            || self.calendar.borrow().creation.is_some()
        {
            return;
        }
        let date = if dialog {
            date
        } else {
            self.calendar
                .borrow()
                .selected
                .unwrap_or_else(|| fastnote_core::Clock::today(&SystemClock))
                .to_string()
        };
        let Ok(id) = TaskId::try_from(uuid::Uuid::now_v7()) else {
            self.calendar_creation_error("无法生成任务标识，请重试。".to_owned(), dialog);
            return;
        };
        if let Err(error) = Task::new(id, title.clone(), SystemClock.now()) {
            self.calendar_creation_error(task_error_message(error).to_owned(), dialog);
            return;
        }
        let date = match creation_date(&date) {
            Ok(date) => date,
            Err(error) => {
                self.calendar_creation_error(error, dialog);
                return;
            }
        };
        let request = self.next_id.get();
        let Some(next) = request.checked_add(1) else {
            self.calendar_creation_error("请求编号已用尽，请重启应用。".to_owned(), dialog);
            return;
        };
        self.next_id.set(next);
        if self
            .worker
            .execute(
                request,
                Command::CreateCalendarTask {
                    id,
                    title: title.clone(),
                    date,
                },
                "calendar",
            )
            .is_err()
        {
            self.calendar_creation_error("保存队列不可用，输入已保留，请重试。".to_owned(), dialog);
            return;
        }
        self.calendar.borrow_mut().creation = Some(CalendarCreation {
            request,
            title,
            date,
            dialog,
        });
        let _ = self.with_ui(|ui| {
            ui.shell.component().set_calendar_create_busy(true);
            ui.shell.component().set_calendar_create_error("".into());
            ui.shell.component().set_calendar_quick_error("".into());
        });
    }

    fn calendar_creation_error(&self, message: String, dialog: bool) {
        let _ = self.with_ui(|ui| {
            let window = ui.shell.component();
            if dialog {
                ui.shell
                    .component()
                    .set_calendar_create_error(message.clone().into());
            } else {
                ui.shell
                    .component()
                    .set_calendar_quick_error(message.clone().into());
            }
            if self.calendar_page_visible()
                && may_restore_creation_focus(
                    dialog,
                    window.get_calendar_create_open(),
                    window.global::<ShellFocus>().get_anchor().as_str(),
                )
            {
                window.invoke_restore_task_focus();
            }
        });
        self.notice(ToastKind::Error, message);
    }

    pub(in crate::desktop) fn calendar_created_reply(
        self: &Rc<Self>,
        id: u64,
        result: &Result<CommandResult, TaskStoreError>,
    ) -> bool {
        if !self
            .calendar
            .borrow()
            .creation
            .as_ref()
            .is_some_and(|creation| creation.request == id)
        {
            return false;
        }
        let Some(creation) = self.calendar.borrow_mut().creation.take() else {
            return false;
        };
        let _ = self.with_ui(|ui| ui.shell.component().set_calendar_create_busy(false));
        match result {
            Ok(_) => {
                let _ = self.with_ui(|ui| {
                    let window = ui.shell.component();
                    if creation.dialog {
                        window.set_calendar_create_open(false);
                        window.set_calendar_create_title("".into());
                    } else if window.get_calendar_quick_title() == creation.title {
                        window.set_calendar_quick_title("".into());
                    }
                    window.set_calendar_create_error("".into());
                    window.set_calendar_quick_error("".into());
                    if self.calendar_page_visible()
                        && self.calendar.borrow().selected == Some(creation.date)
                    {
                        window
                            .global::<ShellFocus>()
                            .set_anchor("calendar:quick".into());
                        window.invoke_restore_task_focus();
                    }
                });
                self.today_dirty.set(true);
                self.tasks.borrow_mut().invalidate_today_read();
                self.release_calendar();
                self.load_calendar();
                self.notice(ToastKind::Success, "任务已创建。");
            }
            Err(error) => self.calendar_creation_error(
                super::super::tasks::view::error_message(error),
                creation.dialog,
            ),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_calendar_save_failure_restores_only_the_still_related_input_focus() {
        assert!(may_restore_creation_focus(
            true,
            true,
            "calendar:form:title"
        ));
        assert!(may_restore_creation_focus(
            true,
            true,
            "calendar:form:create"
        ));
        assert!(may_restore_creation_focus(false, false, "calendar:quick"));
        assert!(!may_restore_creation_focus(
            true,
            false,
            "calendar:form:title"
        ));
        assert!(!may_restore_creation_focus(true, true, "nav:设置"));
        assert!(!may_restore_creation_focus(false, false, "task:fake"));
    }
    #[test]
    fn test_calendar_creation_requires_a_valid_start_date_without_guessing() {
        assert_eq!(
            creation_date("2026-11-22").unwrap(),
            "2026-11-22".parse::<NaiveDate>().unwrap()
        );
        for value in [
            "",
            "2026-02-30",
            "22/11/2026",
            "2026-11-22T09:00",
            "1899-01-01",
        ] {
            assert!(creation_date(value).is_err());
        }
    }
}
