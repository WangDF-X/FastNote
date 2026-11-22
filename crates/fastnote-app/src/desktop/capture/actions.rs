use std::rc::Rc;

use fastnote_core::{NoteCommand, NoteId};

use super::{close_plan, CloseCapture};
use crate::desktop::runtime::Runtime;

fn content_error(content: &str) -> Option<&'static str> {
    if content.trim().is_empty() {
        Some("请输入小记正文。")
    } else if fastnote_core::validate_note_content(content).is_err() {
        Some("小记不能超过 20,000 字符。")
    } else {
        None
    }
}

fn failure_message(message: String, cancelled_exit: bool) -> String {
    if cancelled_exit {
        format!("{message}\n退出已取消。")
    } else {
        message
    }
}

impl Runtime {
    pub(super) fn capture_action(self: &Rc<Self>, action: &str) {
        if self.finished.get() {
            return;
        }
        match action {
            "save" => self.save_capture(),
            "discard" => self.close_capture(),
            "cancel-close" => {
                if let Some(capture) = self.capture.borrow_mut().as_mut() {
                    capture.exit_after = None;
                    capture.window.set_confirm_close(false);
                    capture.window.invoke_focus_editor();
                }
            }
            "close" => {
                let plan = self.capture.borrow().as_ref().map(|capture| {
                    close_plan(
                        &capture.window.get_content(),
                        capture.pending.is_some(),
                        capture.saved,
                    )
                });
                match plan {
                    Some(CloseCapture::Close) => self.close_capture(),
                    Some(CloseCapture::Confirm) => {
                        if let Some(capture) = self.capture.borrow().as_ref() {
                            capture.window.set_confirm_close(true);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn save_capture(self: &Rc<Self>) {
        // DB 已确认而原生 hide 失败时只重试关闭，不能再次创建同一条小记。
        if self
            .capture
            .borrow()
            .as_ref()
            .is_some_and(|capture| capture.saved)
        {
            self.close_capture();
            return;
        }
        let content = self
            .capture
            .borrow()
            .as_ref()
            .filter(|capture| capture.pending.is_none())
            .map(|capture| capture.window.get_content().to_string());
        let Some(content) = content else {
            return;
        };
        if let Some(message) = content_error(&content) {
            if let Some(capture) = self.capture.borrow_mut().as_mut() {
                let message =
                    failure_message(message.to_owned(), capture.exit_after.take().is_some());
                capture.window.set_confirm_close(false);
                capture.window.set_error(message.into());
                capture.window.invoke_focus_editor();
            }
            return;
        }
        let Ok(id) = NoteId::try_from(uuid::Uuid::now_v7()) else {
            self.capture_save_failed("无法生成小记标识，请重试。".to_owned());
            return;
        };
        let request = self.next_id.get();
        let Some(next) = request.checked_add(1) else {
            self.capture_save_failed("请求编号已用尽，请重启应用。".to_owned());
            return;
        };
        self.next_id.set(next);
        if self
            .worker
            .note_execute(request, NoteCommand::Create { id, content })
            .is_err()
        {
            self.capture_save_failed("保存队列不可用，草稿已保留，请重试。".to_owned());
            return;
        }
        if let Some(capture) = self.capture.borrow_mut().as_mut() {
            capture.pending = Some(request);
            capture.failure = None;
            capture.window.set_busy(true);
            capture.window.set_error("".into());
            capture.window.set_confirm_close(false);
        }
    }

    pub(super) fn capture_save_failed(&self, message: String) {
        let message = if let Some(capture) = self.capture.borrow_mut().as_mut() {
            let message = failure_message(message, capture.exit_after.take().is_some());
            capture.pending = None;
            capture.failure = Some(message.clone());
            capture.window.set_busy(false);
            capture.window.set_confirm_close(false);
            capture.window.set_error(message.clone().into());
            capture.window.invoke_focus_editor();
            message
        } else {
            message
        };
        self.notice(fastnote_ui::ToastKind::Error, message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_capture_requires_nonblank_content_and_counts_unicode_without_truncating() {
        assert_eq!(content_error(" \n\t"), Some("请输入小记正文。"));
        let accepted = "假".repeat(20_000);
        assert_eq!(content_error(&accepted), None);
        let rejected = format!("{accepted}文");
        assert_eq!(content_error(&rejected), Some("小记不能超过 20,000 字符。"));
        assert_eq!(rejected.chars().count(), 20_001);
    }

    #[test]
    fn test_capture_failure_only_reports_cancelled_exit_when_exit_was_requested() {
        assert_eq!(
            failure_message("保存失败，草稿已保留。".to_owned(), false),
            "保存失败，草稿已保留。"
        );
        assert_eq!(
            failure_message("保存失败，草稿已保留。".to_owned(), true),
            "保存失败，草稿已保留。\n退出已取消。"
        );
    }
}
