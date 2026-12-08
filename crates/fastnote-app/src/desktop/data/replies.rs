use std::rc::Rc;

use fastnote_core::data::{DataErrorCode, DataProgress};
use fastnote_store::data::DataError;
use fastnote_ui::{ToastAction, ToastKind, ToastRequest};

use crate::desktop::{effects::UiEffect, runtime::Runtime};

use super::{DataResult, DataSnapshot, TaskKind, TransferPreview};

impl Runtime {
    pub(in crate::desktop) fn data_snapshot_read(
        &self,
        id: u64,
        result: Result<Box<DataSnapshot>, DataError>,
    ) {
        let pending = self.data.borrow_mut().reading.take();
        let Some((expected, backups, version)) = pending else {
            return;
        };
        if expected != id {
            self.data.borrow_mut().reading = pending;
            return;
        }
        let retry_newer = match result {
            Ok(mut snapshot) => {
                let visible = self.data_page_visible();
                let mut session = self.data.borrow_mut();
                if let Some(inventory) = snapshot.inventory.take() {
                    match inventory {
                        Ok(inventory) if visible => {
                            session.backup_page = session
                                .backup_page
                                .min(inventory.manual.len().saturating_sub(1) / 20);
                            session.inventory = Some(inventory);
                            session.errors.remove("manual-directory");
                        }
                        Ok(_) => {}
                        Err(error) => {
                            session.errors.insert(
                                "manual-directory",
                                fastnote_ui::data_error_message(error.code()).to_owned(),
                            );
                        }
                    }
                }
                session.snapshot = Some(snapshot);
                session.errors.remove("load");
                session.dirty = !visible || version != session.version;
                if backups && visible && version == session.version {
                    session.inventory_dirty = false;
                }
                session.dirty
            }
            Err(error) => {
                self.data.borrow_mut().errors.insert(
                    "load",
                    fastnote_ui::data_error_message(error.code()).to_owned(),
                );
                false
            }
        };
        self.paint_data();
        if retry_newer {
            self.request_data_snapshot();
        }
    }

    pub(in crate::desktop) fn data_started(
        &self,
        id: u64,
        kind: TaskKind,
        cancel: crossbeam_channel::Sender<()>,
    ) {
        self.data.borrow_mut().start(id, kind, cancel);
        self.paint_data();
    }

    pub(in crate::desktop) fn data_progressed(&self, id: u64, progress: DataProgress) {
        if self.data.borrow_mut().progress(id, progress) {
            self.paint_data();
        }
    }

    pub(in crate::desktop) fn data_finished(
        self: &Rc<Self>,
        id: u64,
        kind: TaskKind,
        result: Result<DataResult, DataError>,
        notify: bool,
        residuals: Vec<std::path::PathBuf>,
    ) {
        let canceled = self
            .data
            .borrow()
            .task()
            .is_some_and(|task| task.id == id && task.cancel_requested);
        if !self.data.borrow_mut().complete(id) {
            if matches!(
                result,
                Ok(DataResult::Inspected(_)
                    | DataResult::ExportPreview(_)
                    | DataResult::ImportPreview(_))
            ) {
                self.discard_data_preparation(id);
            }
            return;
        }
        if result.is_ok() {
            self.data.borrow_mut().last_error.clear();
        }
        let restart = result
            .as_ref()
            .err()
            .is_some_and(DataError::requires_restart);
        if restart {
            self.ready.set(false);
            self.data.borrow_mut().reopen_failed = true;
        }
        if kind.blocking() {
            self.set_busy(false);
            if !restart && !matches!(result, Ok(DataResult::Restored | DataResult::Imported)) {
                self.resume_reminder_dispatcher();
                self.start_kernel_tasks();
            }
        }
        let mut inspected = None;
        let mut transfer = None;
        match result {
            Ok(DataResult::Created(info)) => {
                self.data.borrow_mut().last_result = format!(
                    "{}已创建 · {}",
                    fastnote_ui::backup_kind_label(info.kind),
                    fastnote_ui::data_size(Some(info.bytes))
                );
                self.data.borrow_mut().last_file = Some(info.path);
                if kind != TaskKind::Routine {
                    self.emit_ui(UiEffect::Toast(ToastRequest {
                        kind: ToastKind::Success,
                        message: "备份已创建。".to_owned(),
                        action: Some(ToastAction {
                            label: "打开文件夹".to_owned(),
                            command: "data:open-manual-directory".to_owned(),
                        }),
                    }));
                }
            }
            Ok(DataResult::Moved(report)) => {
                self.data.borrow_mut().last_file = None;
                let message = format!(
                    "已迁移 {} 份备份。{}",
                    report.moved,
                    if report.retained_source {
                        "旧目录已保留，未删除其它内容。"
                    } else {
                        ""
                    }
                );
                self.data.borrow_mut().last_result = message.clone();
                self.notice(ToastKind::Success, message);
            }
            Ok(DataResult::Inspected(info)) => {
                if canceled {
                    self.discard_data_preparation(id);
                    self.data.borrow_mut().last_result =
                        "备份检查已取消，当前数据未改变。".to_owned();
                } else {
                    self.data.borrow_mut().prepared = Some((id, info.clone()));
                    inspected = Some(info);
                }
            }
            Ok(DataResult::Deleted) => {
                self.data.borrow_mut().last_result = "所选手动备份已删除。".to_owned();
                self.notice(ToastKind::Success, "手动备份已删除。");
            }
            Ok(DataResult::Restored) => {
                self.restart_after_restore(residuals, false);
                return;
            }
            Ok(DataResult::Imported) => {
                self.restart_after_restore(residuals, true);
                return;
            }
            Ok(DataResult::ExportPreview(info) | DataResult::ImportPreview(info)) => {
                if canceled {
                    self.discard_data_preparation(id);
                    self.data.borrow_mut().last_result =
                        "数据包预览已取消，当前业务数据未改变。".to_owned();
                } else {
                    let importing = kind == TaskKind::InspectImport;
                    self.data.borrow_mut().transfer = Some(TransferPreview {
                        id,
                        info: info.clone(),
                        importing,
                    });
                    transfer = Some((info, importing));
                }
            }
            Ok(DataResult::Exported(info)) => {
                self.data.borrow_mut().last_result = format!(
                    "完整数据已导出 · {}",
                    fastnote_ui::data_size(info.archive_bytes)
                );
                self.data.borrow_mut().last_file = Some(info.path);
                self.emit_ui(UiEffect::Toast(ToastRequest {
                    kind: ToastKind::Success,
                    message: "完整数据已导出。".to_owned(),
                    action: Some(ToastAction {
                        label: "打开文件夹".to_owned(),
                        command: "data:open-result".to_owned(),
                    }),
                }));
            }
            Err(error) => {
                let mut message = fastnote_ui::data_error_message(error.code()).to_owned();
                if let Some((entity, id)) = error.validation_location() {
                    message.push_str(&format!(
                        "\n校验位置：{entity}{}",
                        if id.is_empty() {
                            String::new()
                        } else {
                            format!(" · {id}")
                        }
                    ));
                }
                if !error.residual_paths().is_empty() {
                    message.push_str("\n以下残留文件需要手动处理：\n");
                    message.push_str(
                        &error
                            .residual_paths()
                            .iter()
                            .map(|path| path.to_string_lossy())
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
                }
                self.data.borrow_mut().last_error = message.clone();
                if notify {
                    self.notice(
                        if error.code() == DataErrorCode::Canceled {
                            ToastKind::Info
                        } else {
                            ToastKind::Error
                        },
                        fastnote_ui::data_error_message(error.code()),
                    );
                }
            }
        }
        self.data_cleanup_failed(residuals);
        self.data.borrow_mut().errors.remove("operation");
        self.invalidate_data();
        self.paint_data();
        let quit = {
            let mut session = self.data.borrow_mut();
            if !session.busy() {
                std::mem::take(&mut session.quit_after_cancel)
            } else {
                false
            }
        };
        if quit {
            self.discard_data_preparation(id);
            self.data.borrow_mut().prepared.take();
            self.data.borrow_mut().transfer.take();
            self.request_close(true);
        } else if let Some(info) = inspected {
            self.show_restore_confirmation(id, &info);
        } else if let Some((info, importing)) = transfer {
            self.show_transfer_confirmation(id, &info, importing);
        }
    }

    pub(in crate::desktop) fn data_cleanup_failed(&self, residuals: Vec<std::path::PathBuf>) {
        if residuals.is_empty() {
            return;
        }
        let paths = residuals
            .iter()
            .map(|path| path.to_string_lossy())
            .collect::<Vec<_>>()
            .join("\n");
        self.data.borrow_mut().last_error.push_str(&format!(
            "\n以下临时文件未能清理，请手动检查（不要删除安全回滚副本）：\n{paths}"
        ));
        self.emit_ui(UiEffect::Toast(ToastRequest {
            kind: ToastKind::Warning,
            message: "临时文件未能全部清理，可在备份与恢复页查看残留位置。".to_owned(),
            action: Some(ToastAction {
                label: "查看详情".to_owned(),
                command: "data:details".to_owned(),
            }),
        }));
        self.paint_data();
    }

    fn restart_after_restore(self: &Rc<Self>, residuals: Vec<std::path::PathBuf>, imported: bool) {
        self.ready.set(false);
        self.task_day_timer.stop();
        self.pause_reminder_dispatcher();
        if !residuals.is_empty() {
            self.data.borrow_mut().last_error =
                super::state::DataSession::after_startup(residuals.clone()).last_error;
        }
        let restarted = std::env::current_exe().and_then(|executable| {
            let readiness =
                fastnote_platform::RestoreReadiness::new().map_err(std::io::Error::other)?;
            let mut command = std::process::Command::new(executable);
            command
                .arg("--restored")
                .arg(format!("--wait-parent={}", std::process::id()));
            if imported {
                command.arg("--imported");
            }
            command.arg(format!("--restart-ready={}", readiness.name()));
            for path in &residuals {
                command.arg(format!("--restore-residual={}", path.display()));
            }
            let mut child = command.spawn()?;
            if let Err(error) = readiness.wait_for_child(&child) {
                if child.try_wait()?.is_none() {
                    let _ = child.kill();
                }
                return Err(std::io::Error::other(error));
            }
            Ok(())
        });
        if restarted.is_ok() {
            self.finish_exit();
        } else {
            tracing::error!(
                phase = "restore_restart_failed",
                "restored database preserved, manual restart required"
            );
            self.data.borrow_mut().restart_failed = true;
            self.set_busy(false);
            self.paint_data();
        }
    }
}
