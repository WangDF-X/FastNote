//! DATA-01–04：文件边界、完整数据库备份与 `.fnzip` 适配层。

mod baseline;
mod control;
mod error;
pub(crate) mod files;
pub(crate) mod paths;
mod preferences;
pub(crate) mod restart;
pub(crate) mod usage;

pub use crate::backup::restore::install_database;
pub use crate::backup::{
    inspect_backup, managed_backup_path, BackupEntry, BackupInventory, DirectoryMoveReport,
    PreparedRestore,
};
pub use baseline::{prepare_restore_baseline, reset_reminder_baseline};
pub use control::DataTaskControl;
pub use error::{DataError, DataErrorCode};
pub use paths::{available_space, default_backup_directory, validate_local_path};
