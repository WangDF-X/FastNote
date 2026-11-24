use std::path::PathBuf;

use fastnote_core::data::{BackupInfo, DataPreferences, StorageUsage};
use fastnote_store::data::{BackupInventory, DataError, DirectoryMoveReport};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::desktop) enum TaskKind {
    Routine,
    ManualBackup,
    MoveDirectory,
    InspectBackup,
    Restore,
    DeleteBackup,
}

impl TaskKind {
    pub(in crate::desktop) fn label(self) -> &'static str {
        match self {
            Self::Routine => "创建自动备份",
            Self::ManualBackup => "创建手动备份",
            Self::MoveDirectory => "迁移手动备份目录",
            Self::InspectBackup => "检查备份文件",
            Self::Restore => "从备份恢复",
            Self::DeleteBackup => "删除手动备份",
        }
    }
    pub(in crate::desktop) fn blocking(self) -> bool {
        self == Self::Restore
    }
}

#[derive(Clone, Debug)]
pub(in crate::desktop) enum DataOperation {
    Routine,
    ManualBackup(PathBuf),
    MoveDirectory { target: PathBuf, use_default: bool },
    InspectBackup(PathBuf),
    Restore { preparation: u64 },
    DeleteBackup(PathBuf),
}

impl DataOperation {
    pub(in crate::desktop) fn kind(&self) -> TaskKind {
        match self {
            Self::Routine => TaskKind::Routine,
            Self::ManualBackup(_) => TaskKind::ManualBackup,
            Self::MoveDirectory { .. } => TaskKind::MoveDirectory,
            Self::InspectBackup(_) => TaskKind::InspectBackup,
            Self::Restore { .. } => TaskKind::Restore,
            Self::DeleteBackup(_) => TaskKind::DeleteBackup,
        }
    }
}

pub(in crate::desktop) struct DataSnapshot {
    pub usage: StorageUsage,
    pub preferences: DataPreferences,
    pub inventory: Option<Result<BackupInventory, DataError>>,
}

pub(in crate::desktop) enum DataResult {
    Created(BackupInfo),
    Moved(DirectoryMoveReport),
    Inspected(BackupInfo),
    Restored,
    Deleted,
}
