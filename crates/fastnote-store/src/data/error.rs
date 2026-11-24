use std::path::{Path, PathBuf};

use thiserror::Error;
use uuid::Uuid;

use crate::StoreError;

pub use fastnote_core::data::DataErrorCode;

/// 可追溯的数据管理错误；Display 只包含分类与关联 ID。
#[derive(Debug, Error)]
#[error("Data operation {code:?} (log_id={log_id})")]
pub struct DataError {
    code: DataErrorCode,
    log_id: String,
    #[source]
    source: Option<Box<StoreError>>,
    residual_paths: Vec<PathBuf>,
    restart_required: bool,
    validation: Option<(&'static str, String)>,
}

impl DataError {
    /// 创建不含用户内容的拒绝结果；底层错误由仓储适配器追加诊断链。
    pub fn new(code: DataErrorCode) -> Self {
        Self {
            code,
            log_id: Uuid::now_v7().to_string(),
            source: None,
            residual_paths: Vec::new(),
            restart_required: false,
            validation: None,
        }
    }

    pub(crate) fn source(code: DataErrorCode, source: impl Into<StoreError>) -> Self {
        Self {
            source: Some(Box::new(source.into())),
            ..Self::new(code)
        }
    }

    /// 调整当前操作的稳定分类，保留原诊断链、关联 ID、残留位置与重启保护。
    pub fn recode(mut self, code: DataErrorCode) -> Self {
        self.code = code;
        self
    }

    pub(crate) fn at(mut self, entity: &'static str, id: &str) -> Self {
        let safe_id = uuid::Uuid::parse_str(id)
            .ok()
            .map(|id| id.to_string())
            .unwrap_or_default();
        self.validation = Some((entity, safe_id));
        self
    }

    /// 可安全展示的实体分类与规范匿名 ID；从不包含标题、正文或非法输入。
    pub fn validation_location(&self) -> Option<(&'static str, &str)> {
        self.validation
            .as_ref()
            .map(|(entity, id)| (*entity, id.as_str()))
    }

    pub(crate) fn residual(mut self, path: &Path) -> Self {
        self.residual_paths.push(path.to_path_buf());
        self
    }

    /// 稳定错误分类，供 UI 映射中文。
    pub fn code(&self) -> DataErrorCode {
        self.code
    }

    /// 可安全记录的关联 ID。
    pub fn log_id(&self) -> &str {
        &self.log_id
    }

    /// 底层存储诊断；不要向用户直接展示错误源。
    pub fn storage_error(&self) -> Option<&StoreError> {
        self.source.as_deref()
    }

    /// 清理失败的本机残留位置，仅供 UI 展示，不写日志。
    pub fn residual_paths(&self) -> &[PathBuf] {
        &self.residual_paths
    }

    /// 原连接无法安全恢复时禁止旧进程继续写入，要求退出并重新打开。
    pub fn requires_restart(&self) -> bool {
        self.restart_required
    }

    pub(crate) fn require_restart(mut self) -> Self {
        self.restart_required = true;
        self
    }

    pub(crate) fn into_storage(self) -> StoreError {
        if let Some(source) = self.source {
            return *source;
        }
        if matches!(
            self.code,
            DataErrorCode::BackupCorrupt | DataErrorCode::BackupInvalid
        ) {
            return StoreError::Integrity {
                log_id: self.log_id,
            };
        }
        let kind = if self.code == DataErrorCode::Full {
            std::io::ErrorKind::StorageFull
        } else {
            std::io::ErrorKind::Other
        };
        StoreError::file(std::io::Error::new(
            kind,
            format!("data operation {:?} (log_id={})", self.code, self.log_id),
        ))
    }
}

impl From<StoreError> for DataError {
    fn from(value: StoreError) -> Self {
        let code = match value.code() {
            fastnote_core::StorageErrorCode::Full => DataErrorCode::Full,
            fastnote_core::StorageErrorCode::PathInvalid => DataErrorCode::PathInvalid,
            fastnote_core::StorageErrorCode::Corrupt => DataErrorCode::BackupCorrupt,
            _ => DataErrorCode::BackupFailed,
        };
        Self::source(code, value)
    }
}
impl From<std::io::Error> for DataError {
    fn from(value: std::io::Error) -> Self {
        Self::from(StoreError::from(value))
    }
}
impl From<rusqlite::Error> for DataError {
    fn from(value: rusqlite::Error) -> Self {
        Self::from(StoreError::from(value))
    }
}
