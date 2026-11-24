/// ARCH-03 §10：数据管理稳定错误分类，界面不接触文件/SQL 错误源。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DataErrorCode {
    /// 用户取消未提交任务。
    Canceled,
    /// E_DATA_TASK_BUSY。
    Busy,
    /// E_STORAGE_PATH_INVALID。
    PathInvalid,
    /// E_STORAGE_FULL。
    Full,
    /// E_BACKUP_INVALID。
    BackupInvalid,
    /// E_BACKUP_VERSION。
    BackupVersion,
    /// E_BACKUP_CORRUPT。
    BackupCorrupt,
    /// E_BACKUP_FAILED。
    BackupFailed,
    /// E_RESTORE_FAILED。
    RestoreFailed,
    /// E_IMPORT_FORMAT（DATA-03 尚未接入）。
    ImportFormat,
    /// E_IMPORT_VERSION。
    ImportVersion,
    /// E_IMPORT_VALIDATION。
    ImportValidation,
    /// E_IMPORT_TOO_LARGE。
    ImportTooLarge,
    /// E_IMPORT_FAILED。
    ImportFailed,
    /// E_EXPORT_TOO_LARGE。
    ExportTooLarge,
    /// E_EXPORT_FAILED。
    ExportFailed,
}
