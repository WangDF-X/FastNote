use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use fastnote_core::data::{BackupInfo, BackupKind, DataCounts};
use fastnote_core::{DateTime, Utc};
use rusqlite::{Connection, OpenFlags};

use crate::data::{paths, DataError, DataErrorCode};
use crate::{database, revision, StoreError};

/// 只读检查外部备份的路径、文件头、版本、必要元数据、外键及完整性。
pub fn inspect_backup(path: &Path) -> Result<BackupInfo, DataError> {
    paths::validate_local_path(path)?;
    if !path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("fnsbackup"))
    {
        return Err(DataError::new(DataErrorCode::BackupInvalid));
    }
    inspect_controlled(path, true)
}

pub(crate) fn inspect_controlled(path: &Path, full: bool) -> Result<BackupInfo, DataError> {
    let mut header = [0; 20];
    File::open(path)?
        .read_exact(&mut header)
        .map_err(|error| DataError::source(DataErrorCode::BackupInvalid, error))?;
    // DATA-02 §2：备份是独立的单文件快照，不接受依赖 WAL/SHM 的活动数据库。
    if &header[..16] != b"SQLite format 3\0" || header[18] != 1 || header[19] != 1 {
        return Err(DataError::new(DataErrorCode::BackupInvalid));
    }
    let connection = open_snapshot(path)?;
    let version = database::inspect_metadata(&connection).map_err(|error| {
        let code = if matches!(error, StoreError::NewerSchema { .. }) {
            DataErrorCode::BackupVersion
        } else {
            DataErrorCode::BackupCorrupt
        };
        DataError::source(code, error)
    })?;
    if version == 0 {
        return Err(DataError::new(DataErrorCode::BackupInvalid));
    }
    if full {
        database::check_integrity(&connection, true)
            .map_err(|error| DataError::source(DataErrorCode::BackupCorrupt, error))?;
    }
    let value = |key| -> Result<String, DataError> {
        revision::get(&connection, key)?
            .filter(|value| value.len() <= 8192)
            .ok_or_else(|| DataError::new(DataErrorCode::BackupInvalid))
    };
    let created_at: DateTime<Utc> = value("backup_created_at")?
        .parse()
        .map_err(|_| DataError::new(DataErrorCode::BackupCorrupt))?;
    let app_version = value("backup_app_version")?;
    if app_version.is_empty()
        || app_version.len() > 100
        || app_version.chars().any(char::is_control)
    {
        return Err(DataError::new(DataErrorCode::BackupCorrupt));
    }
    let schema_version: i64 = value("backup_schema_version")?
        .parse()
        .map_err(|_| DataError::new(DataErrorCode::BackupCorrupt))?;
    let data_revision = value("backup_data_revision")?
        .parse()
        .map_err(|_| DataError::new(DataErrorCode::BackupCorrupt))?;
    let kind = BackupKind::parse(&value("backup_kind")?)
        .ok_or_else(|| DataError::new(DataErrorCode::BackupInvalid))?;
    let counts: DataCounts = serde_json::from_str(&value("backup_counts")?)
        .map_err(|_| DataError::new(DataErrorCode::BackupCorrupt))?;
    if schema_version != version
        || data_revision != revision::current(&connection)?
        || counts != super::write::counts(&connection, version)?
    {
        return Err(DataError::new(DataErrorCode::BackupCorrupt));
    }
    Ok(BackupInfo {
        path: path.to_path_buf(),
        created_at,
        app_version,
        schema_version,
        data_revision,
        kind,
        bytes: fs::metadata(path)?.len(),
        counts,
    })
}

pub(super) fn open_snapshot(path: &Path) -> Result<Connection, DataError> {
    paths::validate_local_path(path)?;
    let path = path
        .to_str()
        .ok_or_else(|| DataError::new(DataErrorCode::PathInvalid))?;
    let path = path
        .strip_prefix("\\\\?\\")
        .unwrap_or(path)
        .replace('\\', "/");
    let mut uri = String::from("file:");
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b':' | b'-' | b'_' | b'.') {
            uri.push(char::from(byte));
        } else {
            uri.push('%');
            uri.push(char::from(HEX[usize::from(byte >> 4)]));
            uri.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
    // immutable 禁止 SQLite 探测或创建用户备份旁的 journal/WAL/SHM；路径参数已逐字节转义。
    uri.push_str("?immutable=1");
    Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|error| DataError::source(DataErrorCode::BackupCorrupt, error))
}
