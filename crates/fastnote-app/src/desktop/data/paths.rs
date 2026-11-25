use std::path::PathBuf;
use std::rc::Rc;

use fastnote_platform::{
    copy_path_text, open_data_directory, pick_backup_directory, pick_backup_file,
};

use crate::desktop::runtime::Runtime;

use super::DataOperation;

impl Runtime {
    pub(super) fn copy_data_path(&self, database: bool) {
        let path = self.data.borrow().snapshot.as_ref().map(|snapshot| {
            if database {
                snapshot.usage.database.clone()
            } else {
                snapshot.usage.directory.clone()
            }
        });
        let key = if database { "database" } else { "directory" };
        let error = path
            .as_ref()
            .is_none_or(|path| !copy_path_text(self.main_native.get(), &path.to_string_lossy()));
        let mut session = self.data.borrow_mut();
        if error {
            session.errors.insert(
                key,
                "复制失败，请重试；也可选中上方路径按 Ctrl+C。".to_owned(),
            );
        } else {
            session.errors.remove(key);
        }
        drop(session);
        self.paint_data();
    }

    pub(super) fn open_data_path(&self, manual: bool, result: bool) {
        let path = if result {
            self.data
                .borrow()
                .last_file
                .as_ref()
                .and_then(|path| path.parent().map(|path| path.to_path_buf()))
        } else if manual {
            self.current_manual_directory()
        } else {
            self.data
                .borrow()
                .snapshot
                .as_ref()
                .map(|snapshot| snapshot.usage.directory.clone())
        };
        let key = if manual {
            "manual-directory"
        } else {
            "directory"
        };
        let error = path.as_ref().is_none_or(|path| {
            fastnote_store::data::validate_local_path(path).is_err() || !open_data_directory(path)
        });
        let mut session = self.data.borrow_mut();
        if error {
            session.errors.insert(
                key,
                "无法打开文件夹，请检查目录是否存在、外部盘连接与权限后重试。".to_owned(),
            );
        } else {
            session.errors.remove(key);
        }
        drop(session);
        self.paint_data();
    }

    pub(super) fn current_manual_directory(&self) -> Option<PathBuf> {
        let session = self.data.borrow();
        let snapshot = session.snapshot.as_ref()?;
        if snapshot.preferences.backup_dir.is_empty() {
            fastnote_store::data::default_backup_directory().ok()
        } else {
            Some(PathBuf::from(&snapshot.preferences.backup_dir))
        }
    }

    pub(super) fn choose_backup_file(self: &Rc<Self>) {
        if self.data.borrow().busy() || self.dialog_blocked() || !self.ready.get() {
            return;
        }
        match pick_backup_file(self.main_native.get()) {
            Ok(Some(path)) => self.begin_data_task(DataOperation::InspectBackup(path)),
            Ok(None) => {}
            Err(_) => {
                self.data
                    .borrow_mut()
                    .errors
                    .insert("operation", "无法打开备份选择器，请重试。".to_owned());
                self.paint_data();
            }
        }
    }

    pub(super) fn choose_backup_directory(&self, use_default: bool) {
        if self.data.borrow().busy() || self.dialog_blocked() || !self.ready.get() {
            return;
        }
        let target = if use_default {
            fastnote_store::data::default_backup_directory()
                .map(Some)
                .map_err(|_| ())
        } else {
            pick_backup_directory(self.main_native.get()).map_err(|_| ())
        };
        match target {
            Ok(Some(target)) => {
                let Some(source) = self.current_manual_directory() else {
                    return;
                };
                let Some(id) = self.data_request_id() else {
                    return;
                };
                let detail = format!(
                    "当前目录：{}\n目标目录：{}",
                    source.display(),
                    target.display()
                );
                self.ask_data_confirmation(if use_default { "迁移备份并恢复默认目录？" } else { "迁移手动备份目录？" }, "全部备份会先复制并校验，同名文件自动改名，成功后才切换目录并删除源副本。其它文件和来源不明的目录不会删除。", &detail, "迁移备份", format!("data:confirm:directory:{id}"), Some(DataOperation::MoveDirectory { target, use_default }));
            }
            Ok(None) => {}
            Err(()) => {
                self.data.borrow_mut().errors.insert(
                    "manual-directory",
                    "无法选择备份目录，请检查本机目录后重试。".to_owned(),
                );
                self.paint_data();
            }
        }
    }

    pub(super) fn request_backup_row(self: &Rc<Self>, index: usize, delete: bool) {
        if self.data.borrow().busy() {
            return;
        }
        let path = self
            .data
            .borrow()
            .inventory
            .as_ref()
            .and_then(|inventory| inventory.manual.get(index))
            .map(|entry| entry.path.clone());
        let Some(path) = path else {
            return;
        };
        if delete {
            let Some(id) = self.data_request_id() else {
                return;
            };
            let detail = path.to_string_lossy().into_owned();
            self.ask_data_confirmation(
                "删除这份手动备份？",
                "仅删除所选文件，不影响当前数据库、自动备份槽位或其它手动备份。删除后不可撤销。",
                &detail,
                "删除备份",
                format!("data:confirm:delete:{id}"),
                Some(DataOperation::DeleteBackup(path)),
            );
        } else {
            self.begin_data_task(DataOperation::InspectBackup(path));
        }
    }
}
