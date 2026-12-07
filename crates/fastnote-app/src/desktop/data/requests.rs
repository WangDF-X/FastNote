use std::rc::Rc;

use fastnote_core::data::DataProgress;
use fastnote_ui::ToastKind;

use crate::desktop::runtime::Runtime;

use super::state::TaskState;
use super::DataOperation;

impl Runtime {
    pub(super) fn discard_data_preparation(&self, id: u64) {
        self.data.borrow_mut().pending_discard = Some(id);
        self.flush_data_discard();
    }

    pub(in crate::desktop) fn flush_data_discard(&self) {
        let Some(id) = self.data.borrow().pending_discard else {
            return;
        };
        // 满队列只保留一个待释放的恢复源 ID；由后续 DB 回包重试，不阻塞 UI、不轮询。
        if !matches!(
            self.worker.data_discard(id),
            Err(crate::desktop::worker::SendError::Full)
        ) {
            self.data.borrow_mut().pending_discard = None;
        }
    }

    pub(in crate::desktop) fn data_page_visible(&self) -> bool {
        let view = self.controller.borrow().shell_view();
        self.main_content_visible()
            && view.page_label == "设置"
            && matches!(
                view.settings_section.as_str(),
                "storage" | "backup" | "import-export"
            )
    }

    pub(in crate::desktop) fn invalidate_data(&self) {
        self.data.borrow_mut().invalidate();
        self.request_data_snapshot();
    }

    pub(in crate::desktop) fn release_data_page(&self) {
        if !self.data_page_visible() {
            let mut session = self.data.borrow_mut();
            session.inventory.take();
            session.dirty = true;
            session.inventory_dirty = true;
        }
    }

    pub(in crate::desktop) fn request_data_snapshot(&self) {
        if !self.ready.get() || !self.data_page_visible() || self.data.borrow().blocks() {
            return;
        }
        let backups = self.controller.borrow().shell_view().settings_section == "backup";
        let session = self.data.borrow();
        if session.reading.is_some() || (!session.dirty && (!backups || !session.inventory_dirty)) {
            return;
        }
        drop(session);
        let Some(id) = self.data_request_id() else {
            return;
        };
        if self.worker.data_read(id, backups).is_err() {
            self.data
                .borrow_mut()
                .errors
                .insert("load", "读取队列不可用，请刷新重试。".to_owned());
            self.paint_data();
            return;
        }
        let version = self.data.borrow().version;
        self.data.borrow_mut().reading = Some((id, backups, version));
        self.paint_data();
    }

    pub(super) fn data_request_id(&self) -> Option<u64> {
        let id = self.next_id.get();
        let next = id.checked_add(1)?;
        self.next_id.set(next);
        Some(id)
    }

    pub(super) fn begin_data_task(self: &Rc<Self>, operation: DataOperation) {
        if !self.ready.get() || self.finished.get() || self.closing.get() {
            return;
        }
        if self.data.borrow().busy() {
            self.notice(ToastKind::Info, "已有数据任务运行，请完成或取消后重试。");
            return;
        }
        let kind = operation.kind();
        let preparation_changed = operation.prepares() || operation.preparation().is_some();
        if kind.blocking()
            && (self.settings_session.borrow().pending()
                || !self.pending.borrow().is_empty()
                || self.ui_resource_protected()
                || self.capture.borrow().is_some())
        {
            self.notice(
                ToastKind::Info,
                "请先完成保存、处理未提交输入并关闭快速捕获窗口，再导入或恢复数据。",
            );
            return;
        }
        let Some(id) = self.data_request_id() else {
            self.notice(ToastKind::Error, "任务编号已用尽，请重启应用。");
            return;
        };
        if kind.blocking() {
            self.geometry_timer.stop();
            self.task_day_timer.stop();
            self.pause_reminder_dispatcher();
        }
        let (cancel, receiver) = crossbeam_channel::bounded(256);
        if self
            .worker
            .data_run(id, operation, receiver, cancel.clone())
            .is_err()
        {
            self.notice(ToastKind::Error, "数据任务队列不可用，请重试。");
            if kind.blocking() {
                self.resume_reminder_dispatcher();
                self.start_kernel_tasks();
            }
            return;
        }
        {
            let mut session = self.data.borrow_mut();
            session.pending_start = Some(TaskState {
                id,
                kind,
                progress: DataProgress::default(),
                cancel,
                cancel_requested: false,
            });
            session.last_error.clear();
            session.last_result.clear();
            if preparation_changed {
                session.prepared.take();
                session.transfer.take();
            }
        }
        if kind.blocking() {
            self.set_busy(true);
        }
        self.paint_data();
    }

    pub(super) fn cancel_data_task(&self) -> bool {
        let canceled = {
            let mut session = self.data.borrow_mut();
            if session.active.is_some() {
                session.active.as_mut().is_some_and(|task| task.cancel())
            } else {
                session
                    .pending_start
                    .as_mut()
                    .is_some_and(|task| task.cancel())
            }
        };
        if !canceled {
            self.notice(ToastKind::Info, "已进入提交阶段，不能取消，请等待完成。");
        }
        self.paint_data();
        canceled
    }

    pub(in crate::desktop) fn guard_data_exit(self: &Rc<Self>, exit: bool) -> bool {
        let session = self.data.borrow();
        if session.restart_failed || session.reopen_failed {
            return false;
        }
        let Some(task) = session.task() else {
            return false;
        };
        if !exit && !task.kind.blocking() {
            return false;
        }
        if !task.cancelable() {
            drop(session);
            self.notice(ToastKind::Info, "数据任务正在提交，暂不能取消或退出。");
            return true;
        }
        drop(session);
        if !self.dialog_blocked() {
            self.ask_data_confirmation(
                "取消数据任务并退出？",
                "未提交工作会先安全取消并清理临时文件，完成后再退出应用。",
                "",
                "取消任务并退出",
                "data:cancel-quit".to_owned(),
                None,
            );
        }
        true
    }
}
