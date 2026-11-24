use fastnote_core::data::DataPreferences;
use fastnote_core::{DateTime, Utc};
use rusqlite::{params, OptionalExtension, TransactionBehavior};

use crate::{SqliteSettings, StoreError};

impl SqliteSettings {
    /// 读取设备相关数据设置，失败不伪造默认快照；非法单项按注册表降级。
    pub fn data_preferences(&self) -> Result<DataPreferences, StoreError> {
        let mut result = DataPreferences::default();
        let mut statement = self.connection.prepare("SELECT key,CASE WHEN length(CAST(value AS BLOB))<=32768 THEN value ELSE char(0) END FROM app_settings WHERE key IN ('data.backup_dir','data.manual_backup_notice_ack','data.full_export_notice_ack')")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let key: String = row.get(0)?;
            let value: String = row.get(1)?;
            match key.as_str() {
                "data.backup_dir"
                    if value.is_empty()
                        || std::path::Path::new(&value).is_absolute() && !value.contains('\0') =>
                {
                    result.backup_dir = value
                }
                "data.manual_backup_notice_ack"
                    if crate::settings::parse_bool(&value).is_some() =>
                {
                    result.manual_backup_notice_ack = value == "true"
                }
                "data.full_export_notice_ack" if crate::settings::parse_bool(&value).is_some() => {
                    result.full_export_notice_ack = value == "true"
                }
                _ => tracing::warn!(setting_key = key, "invalid data setting, using default"),
            }
        }
        Ok(result)
    }

    /// 用户确认明文风险后持久化提示状态；不在取消时调用。
    pub fn acknowledge_data_notice(
        &mut self,
        export: bool,
        now: DateTime<Utc>,
    ) -> Result<(), StoreError> {
        self.save_data_setting(
            if export {
                "data.full_export_notice_ack"
            } else {
                "data.manual_backup_notice_ack"
            },
            "true",
            now,
        )
    }

    pub(crate) fn save_data_setting(
        &mut self,
        key: &str,
        value: &str,
        now: DateTime<Utc>,
    ) -> Result<(), StoreError> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        crate::database::check_write_version(&tx)?;
        let current: Option<String> = tx
            .query_row(
                "SELECT value FROM app_settings WHERE key=?1",
                [key],
                |row| row.get(0),
            )
            .optional()?;
        if current.as_deref() == Some(value) {
            return Ok(());
        }
        tx.execute("INSERT INTO app_settings(key,value,updated_at) VALUES(?1,?2,?3) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at", params![key, value, now.to_rfc3339()])?;
        crate::revision::bump(&tx)?;
        tx.commit()?;
        Ok(())
    }
}
