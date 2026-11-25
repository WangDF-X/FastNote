//! DATA-01–04：存储统计、备份及完整交换的跨层只读契约。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{DateTime, NaiveDate, Utc};

mod error_code;
mod reminder_baseline;
mod transfer;
pub use error_code::DataErrorCode;
pub use reminder_baseline::RestoredReminderSchedule;
pub use transfer::{ImportedImage, TransferInfo};

/// ARCH-04 §6：完整数据库与交换包中的集合数量。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataCounts {
    /// 计划，包含归档项。
    pub plans: u64,
    /// 任务及阶段。
    pub tasks: u64,
    /// 任务依赖边。
    pub task_dependencies: u64,
    /// 小记虚拟文件夹。
    pub note_folders: u64,
    /// 小记文件。
    pub notes: u64,
    /// 日记条目。
    pub journals: u64,
    /// 日记原图。
    pub journal_attachments: u64,
    /// 提醒规则。
    pub reminders: u64,
    /// 提醒投递账本。
    pub reminder_deliveries: u64,
}

/// DATA-02：手动备份之外的四种备份共用唯一槽位。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupKind {
    /// 安全空闲时的每日备份。
    Routine,
    /// 数据库迁移前。
    PreMigration,
    /// 恢复前。
    PreRestore,
    /// 完整导入前。
    PreImport,
    /// 用户主动创建，应用不自动删除。
    Manual,
}

impl BackupKind {
    /// 持久化元数据值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Routine => "routine",
            Self::PreMigration => "pre_migration",
            Self::PreRestore => "pre_restore",
            Self::PreImport => "pre_import",
            Self::Manual => "manual",
        }
    }

    /// 严格解析备份类型。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "routine" => Some(Self::Routine),
            "pre_migration" => Some(Self::PreMigration),
            "pre_restore" => Some(Self::PreRestore),
            "pre_import" => Some(Self::PreImport),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }
}

/// 已核验的备份元数据；用户路径只供界面显示，不写日志。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BackupInfo {
    /// 实际文件路径。
    pub path: PathBuf,
    /// UTC 创建时间。
    pub created_at: DateTime<Utc>,
    /// 创建应用版本。
    pub app_version: String,
    /// SQLite Schema 版本。
    pub schema_version: i64,
    /// 备份时的已提交修订。
    pub data_revision: u64,
    /// 创建原因。
    pub kind: BackupKind,
    /// 当前实际物理字节数。
    pub bytes: u64,
    /// 集合数量。
    pub counts: DataCounts,
}

/// DATA-01：统计可部分成功，不因为展示失败而关闭业务数据库。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StorageUsage {
    /// 数据目录。
    pub directory: PathBuf,
    /// 主数据库文件。
    pub database: PathBuf,
    /// 主库、WAL、SHM 物理大小之和。
    pub database_bytes: Option<u64>,
    /// 图片张数。
    pub image_count: Option<u64>,
    /// 图片原图与缩略图逻辑字节数。
    pub image_bytes: Option<u64>,
    /// 任务文字、小记/日记正文与计划描述的 UTF-8 字节数。
    pub text_bytes: Option<u64>,
    /// 物理大小减去逻辑大小，最小为零。
    pub other_bytes: Option<u64>,
    /// 数据分区当前可用字节数。
    pub available_bytes: Option<u64>,
}

/// DATA-02/03：设备相关的数据偏好，不随交换包迁移。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DataPreferences {
    /// 空值表示平台默认手动备份目录。
    pub backup_dir: String,
    /// 已确认手动备份明文风险。
    pub manual_backup_notice_ack: bool,
    /// 已确认完整导出明文风险。
    pub full_export_notice_ack: bool,
}

/// 数据长任务的可测试阶段；提交阶段不允许取消。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DataPhase {
    /// 路径、容量及快照准备。
    #[default]
    Preparing,
    /// 读取源数据。
    Reading,
    /// 备份、复制、压缩或写入临时数据库。
    Writing,
    /// 完整性与领域校验。
    Checking,
    /// 原子提交；此后禁止取消和退出。
    Committing,
    /// 最终结果。
    Complete,
}

/// 全局任务进度；只包含数量，不含正文或用户文件名。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DataProgress {
    /// 当前阶段。
    pub phase: DataPhase,
    /// 0–100 的进度。
    pub percent: u8,
    /// 当前已处理数量。
    pub completed: u64,
    /// 当前阶段总数量，未知时为零。
    pub total: u64,
}

/// 常规备份判定输入；自然日由应用时钟注入，不依赖文件大小。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RoutineBackupState {
    /// 当前已提交修订。
    pub revision: u64,
    /// 最近成功备份修订。
    pub backup_revision: Option<u64>,
    /// 最近成功创建常规备份的本地日期。
    pub routine_day: Option<NaiveDate>,
    /// 应用管理槽位是否真实存在。
    pub slot_exists: bool,
}

impl RoutineBackupState {
    /// DATA-02 §3.2：安全空闲、有新提交、每日最多一次；外部删槽允许重建。
    pub fn due(self, today: NaiveDate, suppressed: bool, idle: bool) -> bool {
        if suppressed || !idle {
            return false;
        }
        self.routine_day.is_none_or(|last| last < today)
            && (self.revision > self.backup_revision.unwrap_or(0)
                || !self.slot_exists && self.backup_revision.is_some())
    }
}

/// DATA-01/02：目标分区必须大于 50 MB 且容纳完整输出；求和溢出时保守拒绝。
pub fn backup_space_allowed(available: u64, expected: u64, reserve: u64) -> bool {
    available > 50_000_000
        && expected
            .checked_add(reserve)
            .is_some_and(|needed| available >= needed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_routine_backup_requires_committed_changes_and_safe_idle() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 24).unwrap();
        let state = RoutineBackupState {
            revision: 2,
            backup_revision: Some(1),
            routine_day: None,
            slot_exists: true,
        };
        assert!(state.due(day, false, true));
        assert!(!state.due(day, true, true));
        assert!(!state.due(day, false, false));
        assert!(!RoutineBackupState {
            routine_day: Some(day),
            ..state
        }
        .due(day, false, true));
        assert!(!RoutineBackupState {
            revision: 1,
            ..state
        }
        .due(day, false, true));
        assert!(!RoutineBackupState {
            slot_exists: false,
            revision: 1,
            routine_day: Some(day),
            ..state
        }
        .due(day, false, true));
        assert!(!RoutineBackupState {
            revision: 0,
            backup_revision: None,
            slot_exists: false,
            ..state
        }
        .due(day, false, true));
        let tomorrow = day.succ_opt().unwrap();
        assert!(!RoutineBackupState {
            routine_day: Some(tomorrow),
            ..state
        }
        .due(day, false, true));
        assert!(RoutineBackupState {
            slot_exists: false,
            revision: 1,
            routine_day: Some(day),
            ..state
        }
        .due(tomorrow, false, true));
        assert!(RoutineBackupState {
            routine_day: Some(day),
            ..state
        }
        .due(tomorrow, false, true));
    }

    #[test]
    fn test_backup_space_rejects_threshold_shortfall_and_overflow() {
        assert!(!backup_space_allowed(50_000_000, 0, 0));
        assert!(backup_space_allowed(50_000_001, 50_000_001, 0));
        assert!(!backup_space_allowed(200_000_000, 150_000_000, 50_000_001));
        assert!(backup_space_allowed(200_000_000, 150_000_000, 50_000_000));
        assert!(!backup_space_allowed(u64::MAX, u64::MAX, 1));
    }

    #[test]
    fn test_backup_kind_has_strict_metadata_roundtrip() {
        for kind in [
            BackupKind::Routine,
            BackupKind::PreMigration,
            BackupKind::PreRestore,
            BackupKind::PreImport,
            BackupKind::Manual,
        ] {
            assert_eq!(BackupKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(BackupKind::parse("Routine"), None);
        assert_eq!(BackupKind::parse(""), None);
    }
}
