use std::rc::Rc;

use fastnote_ui::ToastKind;

use crate::desktop::runtime::Runtime;

use super::DataOperation;

impl Runtime {
    pub(in crate::desktop) fn handle_data_action(self: &Rc<Self>, action: &str) -> bool {
        if !action.starts_with("data:") {
            return false;
        }
        if let Some(token) = action.strip_prefix("data:confirm:") {
            let _ = token;
            self.confirm_data_operation(action);
            return true;
        }
        if let Some(index) = action
            .strip_prefix("data:restore-row:")
            .and_then(|value| value.parse().ok())
        {
            self.request_backup_row(index, false);
            return true;
        }
        if let Some(index) = action
            .strip_prefix("data:delete-row:")
            .and_then(|value| value.parse().ok())
        {
            self.request_backup_row(index, true);
            return true;
        }
        match action {
            "data:refresh" => {
                self.data.borrow_mut().dirty = true;
                self.data.borrow_mut().inventory_dirty = true;
                self.request_data_snapshot();
            }
            "data:copy-directory" => self.copy_data_path(false),
            "data:copy-database" => self.copy_data_path(true),
            "data:open-directory" => self.open_data_path(false, false),
            "data:open-manual-directory" => self.open_data_path(true, false),
            "data:open-result" => self.open_data_path(false, true),
            "data:manual-backup" => self.request_manual_backup(),
            "data:choose-directory" => self.choose_backup_directory(false),
            "data:default-directory" => self.choose_backup_directory(true),
            "data:choose-backup" => self.choose_backup_file(),
            "data:choose-export" => self.choose_fnzip_export(),
            "data:choose-import" => self.choose_fnzip_import(),
            "data:export-prepared" => self.confirm_transfer_preview(false),
            "data:import-prepared" => self.confirm_transfer_preview(true),
            "data:discard-transfer" => self.discard_transfer_preview(),
            "data:restore-managed" => {
                let path = self
                    .data
                    .borrow()
                    .inventory
                    .as_ref()
                    .and_then(|inventory| inventory.managed.as_ref())
                    .map(|entry| entry.path.clone());
                if let Some(path) = path {
                    self.begin_data_task(DataOperation::InspectBackup(path));
                }
            }
            "data:restore-prepared" => {
                let prepared = self.data.borrow().prepared.clone();
                if let Some((id, info)) = prepared {
                    self.show_restore_confirmation(id, &info);
                }
            }
            "data:cancel" => {
                self.cancel_data_task();
            }
            "data:cancel-quit" => {
                let allowed = self.data.borrow_mut().take_quit_permission();
                if allowed {
                    if !self.data.borrow().busy() {
                        self.request_close(true);
                    } else if self.cancel_data_task() {
                        self.data.borrow_mut().quit_after_cancel = true;
                    }
                }
            }
            "data:previous" => {
                let mut session = self.data.borrow_mut();
                session.backup_page = session.backup_page.saturating_sub(1);
                drop(session);
                self.paint_data();
            }
            "data:next" => {
                let mut session = self.data.borrow_mut();
                let count = session
                    .inventory
                    .as_ref()
                    .map_or(0, |inventory| inventory.manual.len());
                if (session.backup_page + 1) * 20 < count {
                    session.backup_page += 1;
                }
                drop(session);
                self.paint_data();
            }
            _ => self.notice(ToastKind::Error, "数据管理操作无效，请重新选择。"),
        }
        true
    }
}
