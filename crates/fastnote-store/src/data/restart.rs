use fastnote_core::data::BackupKind;
use rusqlite::{Connection, TransactionBehavior};

use crate::{SqliteSettings, StoreError};

pub(crate) const KEY: &str = "data_restart_pending";

pub(crate) fn read(connection: &Connection) -> Result<Option<BackupKind>, StoreError> {
    match crate::revision::get(connection, KEY)?.as_deref() {
        None => Ok(None),
        Some("restore") => Ok(Some(BackupKind::PreRestore)),
        Some("import") => Ok(Some(BackupKind::PreImport)),
        _ => Err(StoreError::integrity()),
    }
}

impl SqliteSettings {
    /// 本次开库发现待完成的数据替换启动；普通手动启动也需重建提醒并保护回滚槽位。
    pub fn data_replaced_on_open(&self) -> bool {
        self.restart_on_open.is_some()
    }

    /// 本次待完成的启动来自完整导入，而非完整数据库恢复。
    pub fn imported_on_open(&self) -> bool {
        self.restart_on_open == Some(BackupKind::PreImport)
    }

    /// 提醒基线与设置读取成功后清除持久标记；内存启动标志保留供整个 session 抑制常规备份。
    pub fn complete_data_restart_startup(&mut self) -> Result<(), StoreError> {
        if self.restart_on_open.is_none() {
            return Ok(());
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        crate::database::check_write_version(&tx)?;
        tx.execute("DELETE FROM app_meta WHERE key=?1", [KEY])?;
        tx.commit()?;
        Ok(())
    }
}
