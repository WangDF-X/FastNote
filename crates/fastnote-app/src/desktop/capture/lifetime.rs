use std::rc::Rc;
use std::time::Duration;

use fastnote_ui::ToastKind;
use slint::{ComponentHandle, Timer};

use super::CaptureExit;
use crate::desktop::runtime::Runtime;

impl Runtime {
    pub(super) fn close_capture(self: &Rc<Self>) {
        if self
            .capture
            .borrow()
            .as_ref()
            .is_some_and(|capture| capture.pending.is_some())
        {
            return;
        }
        let capture = self.capture.borrow_mut().take();
        if let Some(mut capture) = capture {
            let exit_after = capture.exit_after;
            if capture.window.hide().is_err() {
                let error = if capture.saved {
                    "小记已保存，窗口关闭失败，请重试关闭。"
                } else {
                    "捕获窗口关闭失败，草稿仍保留，请重试。"
                };
                capture.failure = Some(error.to_owned());
                capture.window.set_error(error.into());
                *self.capture.borrow_mut() = Some(capture);
                self.notice(ToastKind::Warning, error);
                return;
            }
            drop(capture);
            if let Some(exit) = exit_after {
                let weak = Rc::downgrade(self);
                Timer::single_shot(Duration::ZERO, move || {
                    if let Some(runtime) = weak.upgrade() {
                        match exit {
                            CaptureExit::Requested(exit) => runtime.request_close(exit),
                            CaptureExit::Forced => runtime.finish_exit(),
                        }
                    }
                });
            } else {
                self.exit_if_unreachable("capture_closed");
            }
        }
    }

    pub(in crate::desktop) fn defer_capture_exit(self: &Rc<Self>, explicit_exit: bool) -> bool {
        self.defer_capture(CaptureExit::Requested(explicit_exit))
    }

    pub(in crate::desktop) fn defer_force_capture_exit(self: &Rc<Self>) -> bool {
        self.defer_capture(CaptureExit::Forced)
    }

    fn defer_capture(self: &Rc<Self>, exit: CaptureExit) -> bool {
        let protected = self.capture.borrow().as_ref().is_some_and(|capture| {
            (!capture.saved && !capture.window.get_content().trim().is_empty())
                || capture.pending.is_some()
        });
        if protected {
            if let Some(capture) = self.capture.borrow_mut().as_mut() {
                capture.exit_after = Some(exit);
            }
            self.capture_action("close");
            self.show_capture();
        }
        protected
    }
}
