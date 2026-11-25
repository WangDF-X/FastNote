use std::rc::Rc;

use fastnote_core::data::BackupInfo;
use fastnote_ui::{DialogKind, DialogOutcome, DialogRequest, ToastKind};

use crate::desktop::{effects::UiEffect, runtime::Runtime};

use super::DataOperation;

impl Runtime {
    pub(super) fn ask_data_confirmation(
        &self,
        title: &str,
        body: &str,
        detail: &str,
        label: &str,
        token: String,
        operation: Option<DataOperation>,
    ) {
        if self.dialog_blocked() {
            return;
        }
        let request = DialogRequest::new(title, body, label, DialogKind::Destructive)
            .with_detail(detail)
            .with_command(token.clone());
        if self.emit_ui(UiEffect::Dialog(request)) {
            self.data.borrow_mut().register_decision(token, operation);
        }
    }

    pub(in crate::desktop) fn data_dialog_resolved(&self, command: &str, outcome: DialogOutcome) {
        if !command.starts_with("data:confirm:") && command != "data:cancel-quit" {
            return;
        }
        let discard = self
            .data
            .borrow_mut()
            .resolve_decision(command, outcome == DialogOutcome::Confirmed);
        if let Some(id) = discard {
            self.discard_data_preparation(id);
            self.paint_data();
        }
    }

    pub(super) fn confirm_data_operation(self: &Rc<Self>, token: &str) {
        let operation = self.data.borrow_mut().take_data_operation(token);
        if let Some(operation) = operation {
            self.begin_data_task(operation);
        }
    }

    pub(super) fn show_restore_confirmation(&self, id: u64, info: &BackupInfo) {
        let time = info
            .created_at
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M:%S");
        let detail = format!(
            "来源：{}\n创建时间：{}\n{}\n完整性检查：通过",
            info.path.display(),
            time,
            fastnote_ui::backup_summary(info)
        );
        self.ask_data_confirmation(
            "从这份备份恢复？",
            "当前数据会先保存为恢复前安全备份。恢复成功后应用将自动重启，旧提醒不会补发。",
            &detail,
            "备份当前数据并恢复",
            format!("data:confirm:restore:{id}"),
            Some(DataOperation::Restore { preparation: id }),
        );
    }

    pub(super) fn request_manual_backup(&self) {
        if self.data.borrow().busy() || !self.ready.get() {
            return;
        }
        let session = self.data.borrow();
        let Some(snapshot) = session.snapshot.as_ref() else {
            return;
        };
        let directory = if snapshot.preferences.backup_dir.is_empty() {
            fastnote_store::data::default_backup_directory().ok()
        } else {
            Some(std::path::PathBuf::from(&snapshot.preferences.backup_dir))
        };
        let Some(directory) = directory else {
            drop(session);
            self.notice(
                ToastKind::Error,
                "无法确定默认备份目录，请选择其他本机目录。",
            );
            return;
        };
        let first = !snapshot.preferences.manual_backup_notice_ack;
        let detail = format!(
            "目标目录：{}\n预计大小：{}",
            directory.display(),
            fastnote_ui::data_size(snapshot.usage.database_bytes)
        );
        drop(session);
        let Some(id) = self.data_request_id() else {
            return;
        };
        self.ask_data_confirmation(
            "创建手动备份？",
            if first {
                "备份文件包含正文和图片且未加密，请妥善保管。"
            } else {
                "创建完整数据库副本，包含设置与图片。手动备份不会被应用自动删除。"
            },
            &detail,
            "创建备份",
            format!("data:confirm:manual:{id}"),
            Some(DataOperation::ManualBackup(directory)),
        );
    }
}
