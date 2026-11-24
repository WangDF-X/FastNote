use std::fs;
use std::path::{Component, Path, PathBuf};

use super::{DataError, DataErrorCode};

#[cfg(windows)]
mod windows;

/// ARCH-04：v1 使用用户 Documents 下的默认手动备份目录。
pub fn default_backup_directory() -> Result<PathBuf, DataError> {
    std::env::var_os("USERPROFILE")
        .filter(|value| !value.is_empty())
        .map(|value| {
            PathBuf::from(value)
                .join("Documents")
                .join("FastNote")
                .join("Backups")
        })
        .ok_or_else(|| DataError::new(DataErrorCode::PathInvalid))
}

/// 只允许可靠确认的本机固定盘/可移动盘；不发起网络探测，不静默回退路径。
pub fn validate_local_path(path: &Path) -> Result<(), DataError> {
    let text = path.to_string_lossy();
    if !path.is_absolute()
        || text.contains('\0')
        || text.starts_with("\\\\") && !text.starts_with("\\\\?\\")
        || text.to_ascii_lowercase().starts_with("\\\\?\\unc\\")
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(DataError::new(DataErrorCode::PathInvalid));
    }
    #[cfg(windows)]
    windows::reject_nonlocal_drive(path)?;
    let existing = existing_ancestor(path)?;
    #[cfg(windows)]
    windows::validate(&existing, path)?;
    #[cfg(not(windows))]
    {
        let _ = existing;
        return Err(DataError::new(DataErrorCode::PathInvalid));
    }
    Ok(())
}

pub(crate) fn existing_ancestor(path: &Path) -> Result<PathBuf, DataError> {
    #[cfg(windows)]
    {
        windows::existing_ancestor(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err(DataError::new(DataErrorCode::PathInvalid))
    }
}

/// 所在分区对当前用户可用的容量；无法查询时明确返回错误。
pub fn available_space(path: &Path) -> Result<u64, DataError> {
    validate_local_path(path)?;
    let existing = existing_ancestor(path)?;
    #[cfg(windows)]
    {
        windows::available(&existing)
    }
    #[cfg(not(windows))]
    {
        let _ = existing;
        Err(DataError::new(DataErrorCode::PathInvalid))
    }
}

pub(crate) fn require_space(path: &Path, expected: u64, reserve: u64) -> Result<(), DataError> {
    let available = available_space(path)?;
    if !fastnote_core::data::backup_space_allowed(available, expected, reserve) {
        Err(DataError::new(DataErrorCode::Full))
    } else {
        Ok(())
    }
}

pub(crate) fn directory(path: &Path) -> Result<(), DataError> {
    validate_local_path(path)?;
    fs::create_dir_all(path)?;
    if !fs::metadata(path)?.is_dir() {
        return Err(DataError::new(DataErrorCode::PathInvalid));
    }
    let probe = tempfile::NamedTempFile::new_in(path)?;
    probe.as_file().sync_all()?;
    probe.close()?;
    fs::read_dir(path)?;
    Ok(())
}
