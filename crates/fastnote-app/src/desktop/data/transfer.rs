use std::rc::Rc;

use fastnote_core::{data::TransferInfo, TaskClock};
use fastnote_ui::{DialogKind, DialogRequest, ToastKind};

use crate::desktop::{effects::UiEffect, runtime::Runtime};

use super::DataOperation;

impl Runtime {
    pub(super) fn choose_fnzip_export(self: &Rc<Self>) {
        if !self.ready.get() || self.data.borrow().busy() || self.dialog_blocked() {
            return;
        }
        let name = format!(
            "fastnote-export-{}.fnzip",
            crate::clock::SystemClock
                .now()
                .with_timezone(&chrono::Local)
                .format("%Y%m%d-%H%M%S")
        );
        let path = match fastnote_platform::save_fnzip_file(self.main_native.get(), &name) {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(_) => {
                self.notice(ToastKind::Error, "无法打开导出文件选择器，请重试。");
                return;
            }
        };
        let acknowledged = self
            .data
            .borrow()
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.preferences.full_export_notice_ack);
        if acknowledged {
            self.begin_data_task(DataOperation::PrepareExport(path));
        } else if let Some(id) = self.data_request_id() {
            self.ask_data_confirmation("导出包含未加密的正文与图片", "数据包包含全部业务数据、Markdown 源码和图片原图，请妥善保管。接下来先准备快照并显示数量预览，确认前不会生成最终文件。", &format!("目标：{}", path.display()), "了解风险并预览", format!("data:confirm:export-notice:{id}"), Some(DataOperation::PrepareExport(path)));
        }
    }

    pub(super) fn choose_fnzip_import(self: &Rc<Self>) {
        if !self.ready.get() || self.data.borrow().busy() || self.dialog_blocked() {
            return;
        }
        match fastnote_platform::pick_fnzip_file(self.main_native.get()) {
            Ok(Some(path)) => self.begin_data_task(DataOperation::InspectImport(path)),
            Ok(None) => {}
            Err(_) => self.notice(ToastKind::Error, "无法打开数据包选择器，请重试。"),
        }
    }

    pub(super) fn show_transfer_confirmation(&self, id: u64, info: &TransferInfo, importing: bool) {
        if self.dialog_blocked() {
            return;
        }
        let detail = format!(
            "{}：{}\n{}",
            if importing { "来源" } else { "目标" },
            info.path.display(),
            fastnote_ui::transfer_summary(info)
        );
        let (title, body, label, kind, operation, token) = if importing {
            ("完整替换当前数据？", "这不是追加或合并。业务数据与可移植设置将被替换；本机自启、窗口位置和备份目录等设备设置保留。先创建导入前安全备份，成功后自动重启；旧提醒不会补发，系统占用的全局快捷键会在重启后提示。", "备份当前数据并导入", DialogKind::Destructive, DataOperation::Import { preparation: id }, format!("data:confirm:import:{id}"))
        } else {
            ("导出这份完整快照？", "按预览时刻生成未加密的 .fnzip 数据包，不替换当前数据库。同名文件不会覆盖；执行期间可离开设置页，通过全局进度查看或取消。", "开始导出", DialogKind::Normal, DataOperation::Export { preparation: id }, format!("data:confirm:export:{id}"))
        };
        let request = DialogRequest::new(title, body, label, kind)
            .with_detail(detail)
            .with_command(token.clone());
        if self.emit_ui(UiEffect::Dialog(request)) {
            self.data
                .borrow_mut()
                .register_decision(token, Some(operation));
        }
    }

    pub(super) fn confirm_transfer_preview(&self, importing: bool) {
        let preview = self.data.borrow().transfer.clone();
        if let Some(preview) = preview.filter(|preview| preview.importing == importing) {
            self.show_transfer_confirmation(preview.id, &preview.info, importing);
        }
    }

    pub(super) fn discard_transfer_preview(&self) {
        if self.data.borrow().busy() || self.dialog_blocked() {
            return;
        }
        let preview = self.data.borrow_mut().transfer.take();
        if let Some(preview) = preview {
            let mut session = self.data.borrow_mut();
            if session
                .decision
                .as_ref()
                .and_then(|(_, operation)| operation.as_ref())
                .and_then(DataOperation::preparation)
                == Some(preview.id)
            {
                session.decision.take();
                session.permission.take();
            }
            drop(session);
            self.discard_data_preparation(preview.id);
            self.paint_data();
        }
    }
}
