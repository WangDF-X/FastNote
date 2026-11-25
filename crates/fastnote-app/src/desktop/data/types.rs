use std::path::PathBuf;

use fastnote_core::data::{BackupInfo, DataPreferences, StorageUsage, TransferInfo};
use fastnote_store::data::{BackupInventory, DataError, DirectoryMoveReport};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::desktop) enum TaskKind {
    Routine,
    ManualBackup,
    MoveDirectory,
    InspectBackup,
    Restore,
    DeleteBackup,
    PrepareExport,
    Export,
    InspectImport,
    Import,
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
            Self::PrepareExport => "准备导出预览",
            Self::Export => "导出完整数据",
            Self::InspectImport => "检查导入数据包",
            Self::Import => "完整替换并导入",
        }
    }
    pub(in crate::desktop) fn blocking(self) -> bool {
        matches!(self, Self::Restore | Self::Import)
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
    PrepareExport(PathBuf),
    Export { preparation: u64 },
    InspectImport(PathBuf),
    Import { preparation: u64 },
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
            Self::PrepareExport(_) => TaskKind::PrepareExport,
            Self::Export { .. } => TaskKind::Export,
            Self::InspectImport(_) => TaskKind::InspectImport,
            Self::Import { .. } => TaskKind::Import,
        }
    }

    pub(in crate::desktop) fn preparation(&self) -> Option<u64> {
        match self {
            Self::Restore { preparation }
            | Self::Export { preparation }
            | Self::Import { preparation } => Some(*preparation),
            _ => None,
        }
    }

    pub(in crate::desktop) fn prepares(&self) -> bool {
        matches!(
            self,
            Self::InspectBackup(_) | Self::PrepareExport(_) | Self::InspectImport(_)
        )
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
    ExportPreview(TransferInfo),
    ImportPreview(TransferInfo),
    Exported(TransferInfo),
    Imported,
}

#[derive(Clone)]
pub(in crate::desktop) struct TransferPreview {
    pub id: u64,
    pub info: TransferInfo,
    pub importing: bool,
}
