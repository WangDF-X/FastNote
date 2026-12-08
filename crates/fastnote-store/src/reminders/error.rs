use fastnote_core::ReminderError;
use thiserror::Error;

use crate::StoreError;

/// 提醒仓储保留领域码、SQLite 源错误和日志 ID。
#[derive(Debug, Error)]
pub enum ReminderStoreError {
    /// 规则/时间/owner 校验失败。
    #[error("Reminder error: {0}")]
    Domain(#[from] ReminderError),
    /// 唯一约束或版本冲突。
    #[error("Reminder conflict: {source}")]
    Conflict {
        /// 只可按稳定数字码和日志 ID 记录的存储错误。
        #[source]
        source: StoreError,
    },
    /// IO/数据库错误。
    #[error("Reminder storage error: {0}")]
    Storage(#[from] StoreError),
}

impl ReminderStoreError {
    /// UI 映射使用的稳定领域错误。
    pub fn domain_error(&self) -> Option<ReminderError> {
        match self {
            Self::Domain(error) => Some(*error),
            Self::Conflict { .. } => Some(ReminderError::Conflict),
            Self::Storage(_) => None,
        }
    }

    /// 存储诊断使用安全日志流程。
    pub fn storage_error(&self) -> Option<&StoreError> {
        match self {
            Self::Storage(error) | Self::Conflict { source: error } => Some(error),
            Self::Domain(_) => None,
        }
    }
}

impl From<rusqlite::Error> for ReminderStoreError {
    fn from(error: rusqlite::Error) -> Self {
        if error.sqlite_error_code() == Some(rusqlite::ffi::ErrorCode::ConstraintViolation) {
            Self::Conflict {
                source: StoreError::from(error),
            }
        } else {
            Self::Storage(StoreError::from(error))
        }
    }
}
