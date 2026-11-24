use std::path::Path;

use fastnote_core::data::{BackupInfo, BackupKind, DataPhase};
use fastnote_core::{DateTime, Utc};
use rusqlite::{Connection, OpenFlags};
use tempfile::TempPath;

use crate::data::{files, paths, DataError, DataErrorCode, DataTaskControl};
use crate::{database, migrations, SqliteSettings};

/// 受控恢复源；源文件先暂存，避免 managed 槽位随后被安全备份覆盖。
pub struct PreparedRestore {
    /// 用户选择的备份摘要。
    pub info: BackupInfo,
    pub(crate) source: TempPath,
}

impl PreparedRestore {
    /// 放弃已暂存的恢复源；清理失败保留路径供用户处理，不写日志路径。
    pub fn discard(self) -> Result<(), DataError> {
        let path = self.source.to_path_buf();
        self.source
            .close()
            .map_err(|error| DataError::from(error).residual(&path))
    }
}

impl SqliteSettings {
    /// 创建只读检查后的受控副本；尚不创建安全备份或修改当前业务数据。
    pub fn prepare_restore(
        &self,
        source: &Path,
        control: &mut DataTaskControl,
    ) -> Result<PreparedRestore, DataError> {
        let info = super::inspect::inspect_backup(source)?;
        let directory = self
            .path
            .parent()
            .ok_or_else(|| DataError::new(DataErrorCode::PathInvalid))?;
        paths::require_space(
            directory,
            info.bytes
                .checked_mul(2)
                .ok_or_else(|| DataError::new(DataErrorCode::Full))?,
            crate::data::usage::physical_bytes(&self.path)?
                .checked_mul(2)
                .ok_or_else(|| DataError::new(DataErrorCode::Full))?,
        )?;
        control.progress(DataPhase::Reading, 5, 0, info.bytes)?;
        let (staged, ()) = files::checked_temp(directory, |staged| {
            files::copy(source, staged, control)?;
            control.progress(DataPhase::Checking, 80, info.bytes, info.bytes)?;
            let mut check = super::inspect::inspect_controlled(staged, true)?;
            check.path.clone_from(&info.path);
            if check != info || !files::equal(source, staged)? {
                return Err(DataError::new(DataErrorCode::BackupCorrupt));
            }
            control.check()
        })?;
        Ok(PreparedRestore {
            info,
            source: staged,
        })
    }

    /// 用户确认后先创建 pre_restore，再在临时数据库迁移，当前数据库尚不替换。
    pub fn build_restore(
        &mut self,
        prepared: PreparedRestore,
        now: DateTime<Utc>,
        control: &mut DataTaskControl,
    ) -> Result<TempPath, DataError> {
        let directory = self
            .path
            .parent()
            .ok_or_else(|| DataError::new(DataErrorCode::PathInvalid))?
            .to_path_buf();
        let result = files::checked_temp(&directory, |target| {
            control.check()?;
            super::inspect::inspect_controlled(&prepared.source, true)?;
            let safety = self.create_managed_backup(BackupKind::PreRestore, now, None, control)?;
            let source = super::inspect::open_snapshot(&prepared.source)?;
            super::write::copy_database(&source, target, control)?;
            drop(source);
            let mut connection = Connection::open(target)?;
            connection.execute_batch(
                "PRAGMA foreign_keys=ON; PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL;",
            )?;
            control.progress(DataPhase::Checking, 90, 0, 0)?;
            // 不调用正式 open：临时迁移不能覆盖刚创建的 pre_restore 槽位。
            migrations::migrate(&mut connection, now)?;
            let revision = safety
                .data_revision
                .checked_add(1)
                .ok_or_else(|| DataError::new(DataErrorCode::BackupCorrupt))?
                .max(crate::revision::current(&connection)?);
            crate::revision::set(&connection, "data_revision", &revision.to_string())?;
            crate::revision::set(&connection, crate::data::restart::KEY, "restore")?;
            super::mark_managed(&connection, &safety, None)?;
            for key in ["managed_routine_day", "managed_backup_notice_day"] {
                if let Some(value) = crate::revision::get(&self.connection, key)? {
                    crate::revision::set(&connection, key, &value)?;
                } else {
                    connection.execute("DELETE FROM app_meta WHERE key=?1", [key])?;
                }
            }
            database::inspect_metadata(&connection)?;
            database::check_integrity(&connection, true)?;
            connection
                .close()
                .map_err(|(_, error)| DataError::from(error))?;
            control.check()
        })
        .map(|(target, ())| target);
        files::discard(prepared.source, control);
        result
    }
}

/// 原子安装已核验的临时数据库；失败重新打开原库，成功后不再允许旧进程写入。
pub fn install_database(
    store: &mut Option<SqliteSettings>,
    target: TempPath,
    path: &Path,
    now: DateTime<Utc>,
    control: &mut DataTaskControl,
) -> Result<(), DataError> {
    let mut target = Some(target);
    let result = install(store, &mut target, path, now, control);
    match (result, target) {
        (Err(error), Some(target)) => Err(files::cleanup(target, error)),
        (result, _) => result,
    }
}

fn install(
    store: &mut Option<SqliteSettings>,
    target: &mut Option<TempPath>,
    path: &Path,
    now: DateTime<Utc>,
    control: &mut DataTaskControl,
) -> Result<(), DataError> {
    let current = store
        .as_ref()
        .ok_or_else(|| DataError::new(DataErrorCode::RestoreFailed))?;
    control.check()?;
    paths::validate_local_path(path)?;
    if std::fs::canonicalize(path)? != std::fs::canonicalize(&current.path)? {
        return Err(DataError::new(DataErrorCode::PathInvalid));
    }
    let temp = target
        .as_ref()
        .ok_or_else(|| DataError::new(DataErrorCode::RestoreFailed))?;
    paths::validate_local_path(temp)?;
    {
        let check = Connection::open_with_flags(temp, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        if database::inspect_metadata(&check)? != migrations::CURRENT_VERSION {
            return Err(DataError::new(DataErrorCode::BackupVersion));
        }
        database::check_integrity(&check, true)?;
    }
    current.checkpoint()?;
    let directory = path
        .parent()
        .ok_or_else(|| DataError::new(DataErrorCode::PathInvalid))?;
    let (rollback, ()) = files::checked_temp(directory, |rollback| {
        files::copy(path, rollback, control)?;
        control.commit()
    })?;
    store.take();
    let result = (|| {
        for suffix in ["-wal", "-shm"] {
            let mut sidecar = path.as_os_str().to_os_string();
            sidecar.push(suffix);
            match std::fs::remove_file(Path::new(&sidecar)) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(DataError::from(error)),
            }
        }
        files::publish(
            target
                .take()
                .ok_or_else(|| DataError::new(DataErrorCode::RestoreFailed))?,
            path,
            true,
        )
    })();
    if let Err(error) = result {
        return Err(reopen_original(store, path, now, rollback, error, control));
    }
    // 复验打开能力后即关闭；不让旧设置/窗口收尾写入新数据。
    if let Err(error) = SqliteSettings::open_read_only(path)
        .and_then(|store| database::inspect(&store.connection).map(|_| ()))
    {
        if let Err(error) = files::rollback(rollback, path) {
            return Err(error.residual(path).require_restart());
        }
        *store = Some(SqliteSettings::open(path, now).map_err(|error| {
            DataError::source(DataErrorCode::RestoreFailed, error)
                .residual(path)
                .require_restart()
        })?);
        return Err(DataError::source(DataErrorCode::RestoreFailed, error));
    }
    files::discard(rollback, control);
    Ok(())
}

fn reopen_original(
    store: &mut Option<SqliteSettings>,
    path: &Path,
    now: DateTime<Utc>,
    rollback: TempPath,
    cause: DataError,
    control: &mut DataTaskControl,
) -> DataError {
    match SqliteSettings::open(path, now) {
        Ok(current) => {
            *store = Some(current);
            files::discard(rollback, control);
            cause
        }
        Err(error) => {
            tracing::error!(phase = "restore_reopen_original", error_code = ?error.code(), log_id = error.log_id(), cause_log_id = cause.log_id());
            let recovery = files::retain(rollback);
            let mut error = DataError::source(DataErrorCode::RestoreFailed, error)
                .residual(path)
                .residual(&recovery);
            for residual in cause.residual_paths() {
                error = error.residual(residual);
            }
            error.require_restart()
        }
    }
}
