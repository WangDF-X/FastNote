//! DATA-02：SQLite Backup API、唯一 managed 槽位及安全恢复。

use std::path::{Path, PathBuf};

use fastnote_core::data::{BackupInfo, BackupKind, DataPhase, RoutineBackupState};
use fastnote_core::{DateTime, NaiveDate, Utc};
use rusqlite::Connection;

use crate::data::{files, paths, DataError, DataErrorCode, DataTaskControl};
use crate::{revision, SqliteSettings, StoreError};

mod directory;
mod inspect;
mod managed;
pub(crate) mod restore;
pub(crate) mod write;

pub use directory::{BackupEntry, BackupInventory, DirectoryMoveReport};
pub use inspect::inspect_backup;
pub(crate) use managed::{mark_managed, pre_migration_backup};
pub use restore::PreparedRestore;

/// DATA-02 §3：常规/迁移/恢复/导入共用的唯一备份文件。
pub fn managed_backup_path(database: &Path) -> PathBuf {
    database
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("backups")
        .join("fastnote-managed.fnsbackup")
}

impl SqliteSettings {
    /// 当前已提交修订，等大小修改/删除也会变化。
    pub fn data_revision(&self) -> Result<u64, StoreError> {
        revision::current(&self.connection)
    }

    /// 开库时是否进行了迁移；该次启动保留预迁移回滚点。
    pub fn migrated_on_open(&self) -> bool {
        self.migrated
    }

    /// 查询常规备份资格；槽位被外部删除时不伪造存在状态。
    pub fn routine_backup_state(&self) -> Result<RoutineBackupState, StoreError> {
        let slot = managed_backup_path(&self.path);
        paths::validate_local_path(&slot).map_err(DataError::into_storage)?;
        let revision = self.data_revision()?;
        let backup_revision = revision::get(&self.connection, "managed_backup_revision")?
            .map(|value| value.parse().map_err(|_| StoreError::integrity()))
            .transpose()?;
        let routine_day = revision::get(&self.connection, "managed_routine_day")?
            .map(|value| value.parse().map_err(|_| StoreError::integrity()))
            .transpose()?;
        Ok(RoutineBackupState {
            revision,
            backup_revision,
            routine_day,
            slot_exists: slot.try_exists()?,
        })
    }

    /// 创建唯一 managed 备份；失败不替换旧文件，也不推进成功标记。
    pub fn create_managed_backup(
        &mut self,
        kind: BackupKind,
        now: DateTime<Utc>,
        routine_day: Option<NaiveDate>,
        control: &mut DataTaskControl,
    ) -> Result<BackupInfo, DataError> {
        managed::create(
            &self.connection,
            &self.path,
            managed::Request {
                version: crate::migrations::CURRENT_VERSION,
                kind,
                now,
                routine_day,
            },
            control,
        )
    }

    /// 自动备份失败提示每天最多一次；这项元数据不被视为业务写入。
    pub fn claim_backup_failure_notice(&self, day: NaiveDate) -> Result<bool, StoreError> {
        let tx = rusqlite::Transaction::new_unchecked(
            &self.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if let Some(last) = revision::get(&tx, "managed_backup_notice_day")? {
            let last: NaiveDate = last.parse().map_err(|_| StoreError::integrity())?;
            if last >= day {
                return Ok(false);
            }
        }
        revision::set(&tx, "managed_backup_notice_day", &day.to_string())?;
        tx.commit()?;
        Ok(true)
    }

    /// 用户确认明文提示后创建永久保留的手动备份，不覆盖同名文件。
    pub fn create_manual_backup(
        &mut self,
        directory: &Path,
        now: DateTime<Utc>,
        control: &mut DataTaskControl,
    ) -> Result<BackupInfo, DataError> {
        paths::directory(directory)?;
        directory::validate_manual_directory(directory, &self.path)?;
        if !self.data_preferences()?.manual_backup_notice_ack {
            self.acknowledge_data_notice(false, now)?;
        }
        let destination = files::unique_path(
            directory,
            &format!("fastnote-backup-{}", now.format("%Y%m%d-%H%M%S")),
            "fnsbackup",
        )?;
        self.backup_to(&destination, BackupKind::Manual, now, false, control)
    }

    fn backup_to(
        &self,
        destination: &Path,
        kind: BackupKind,
        now: DateTime<Utc>,
        replace: bool,
        control: &mut DataTaskControl,
    ) -> Result<BackupInfo, DataError> {
        let directory = destination
            .parent()
            .ok_or_else(|| DataError::new(DataErrorCode::PathInvalid))?;
        paths::directory(directory)?;
        let size = crate::data::usage::physical_bytes(&self.path)?;
        paths::require_space(directory, size, 0)?;
        control.progress(DataPhase::Preparing, 0, 0, size)?;
        let (temp, mut info) = files::checked_temp(directory, |temp| {
            write::backup(
                &self.connection,
                temp,
                crate::migrations::CURRENT_VERSION,
                kind,
                now,
                control,
            )?;
            control.progress(DataPhase::Checking, 90, 0, 0)?;
            let info = inspect::inspect_controlled(temp, true)?;
            control.commit()?;
            Ok(info)
        })?;
        files::publish(temp, destination, replace)?;
        info.path = destination.to_path_buf();
        Ok(info)
    }

    /// 从独立只读连接服务长任务期间的读取，不进行迁移/设置修复。
    pub fn open_read_only(path: &Path) -> Result<Self, StoreError> {
        let connection = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        connection.execute_batch("PRAGMA foreign_keys=ON; PRAGMA query_only=ON;")?;
        connection.busy_timeout(std::time::Duration::from_secs(5))?;
        Ok(Self {
            connection,
            path: path.to_path_buf(),
            migrated: false,
            restart_on_open: None,
        })
    }
}
