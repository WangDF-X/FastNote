use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use fastnote_core::{DateTime, DesktopSetting, DesktopSettings, SettingsRepository, Utc};
use rusqlite::{params, Connection, TransactionBehavior};

use crate::{database, StoreError};

mod load;

/// SQLite 设置与任务仓储；实例及其唯一写连接只在 DB 工作线程使用。
pub struct SqliteSettings {
    pub(crate) connection: Connection,
    pub(crate) path: PathBuf,
    pub(crate) migrated: bool,
    pub(crate) restart_on_open: Option<fastnote_core::data::BackupKind>,
}

impl SqliteSettings {
    /// 安全打开/初始化正式 schema；旧库先备份，高版本/损坏库拒绝写入。
    pub fn open(path: &Path, now: DateTime<Utc>) -> Result<Self, StoreError> {
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()?.join(path)
        };
        let (connection, migrated) = database::open(&path, now)?;
        let restart_on_open = crate::data::restart::read(&connection)?;
        Ok(Self {
            connection,
            path,
            migrated,
            restart_on_open,
        })
    }

    /// 退出前将 WAL 合并入主库；外部占用时返回错误，不谎称持久化完成。
    pub fn checkpoint(&self) -> Result<(), StoreError> {
        let busy: i64 =
            self.connection
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
        if busy != 0 {
            return Err(StoreError::sqlite(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY),
                None,
            )));
        }
        Ok(())
    }
}

impl SettingsRepository for SqliteSettings {
    type Error = StoreError;

    fn load_desktop(&self) -> Result<DesktopSettings, StoreError> {
        load::settings(&self.connection)
    }

    fn save_desktop(
        &mut self,
        changes: &[DesktopSetting],
        now: DateTime<Utc>,
    ) -> Result<(), StoreError> {
        let mut keys = HashSet::new();
        let mut values = Vec::with_capacity(changes.len());
        for change in changes {
            if !keys.insert(change.key()) {
                return Err(StoreError::invalid(change.key()));
            }
            values.push((change.key(), encode(change)?));
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        database::check_write_version(&tx)?;
        if changes
            .iter()
            .any(|change| matches!(change, DesktopSetting::Shortcut(_, _)))
        {
            // SET-03：在同一写事务内核验最终组合，避免其它写入造成重复绑定。
            let mut candidate = load::settings(&tx)?;
            for change in changes {
                candidate.apply(change);
            }
            for change in changes {
                if let DesktopSetting::Shortcut(command, value) = change {
                    fastnote_core::validate_shortcut(&candidate, *command, value)
                        .map_err(|_| StoreError::invalid(command.key()))?;
                }
            }
        }
        for (key, value) in values {
            tx.execute("INSERT INTO app_settings(key, value, updated_at) VALUES (?1, ?2, ?3)
                ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
                params![key, value, now.to_rfc3339()])?;
        }
        if !changes.is_empty() {
            crate::revision::bump(&tx)?;
        }
        tx.commit()?;
        Ok(())
    }
}

pub(crate) fn parse_bool(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

pub(crate) fn read<T>(
    values: &HashMap<String, String>,
    key: &'static str,
    default: T,
    parse: impl FnOnce(&str) -> Option<T>,
) -> T {
    match values.get(key) {
        Some(value) => match parse(value) {
            Some(value) => value,
            None => {
                tracing::warn!(setting_key = key, "invalid setting, using default");
                default
            }
        },
        None => {
            tracing::warn!(setting_key = key, "missing setting, using default");
            default
        }
    }
}

fn encode(change: &DesktopSetting) -> Result<String, StoreError> {
    let value = match change {
        DesktopSetting::EntryMode(value) => value.as_str().to_owned(),
        DesktopSetting::Theme(value) => value.as_str().to_owned(),
        DesktopSetting::ThemeId(value) => value.as_str().to_owned(),
        DesktopSetting::WeekStart(value) => value.as_str().to_owned(),
        DesktopSetting::Density(value) => value.as_str().to_owned(),
        DesktopSetting::BallSize(value) => {
            if !fastnote_core::is_valid_ball_size(*value) {
                return Err(StoreError::invalid(change.key()));
            }
            value.to_string()
        }
        DesktopSetting::BallOpacity(value) => {
            if !fastnote_core::is_valid_ball_opacity(*value) {
                return Err(StoreError::invalid(change.key()));
            }
            value.to_string()
        }
        DesktopSetting::Shortcut(command, value) => {
            if !fastnote_core::is_valid_shortcut(*command, value) {
                return Err(StoreError::invalid(change.key()));
            }
            value.clone()
        }
        DesktopSetting::TodaySort(value) => value.as_str().to_owned(),
        DesktopSetting::CloseBehavior(value) => value.as_str().to_owned(),
        DesktopSetting::FirstRunDone(value)
        | DesktopSetting::Autostart(value)
        | DesktopSetting::HotkeysEnabled(value)
        | DesktopSetting::TodayLaterCollapsed(value)
        | DesktopSetting::TodayShowUnscheduled(value)
        | DesktopSetting::TodayShowCompleted(value) => value.to_string(),
        DesktopSetting::MainGeometry(Some(value)) => {
            if !value.is_valid() {
                return Err(StoreError::invalid(change.key()));
            }
            serde_json::to_string(value).map_err(|_| StoreError::invalid(change.key()))?
        }
        DesktopSetting::BallPosition(Some(value)) => {
            if !value.is_valid() {
                return Err(StoreError::invalid(change.key()));
            }
            serde_json::to_string(value).map_err(|_| StoreError::invalid(change.key()))?
        }
        DesktopSetting::MainGeometry(None) | DesktopSetting::BallPosition(None) => String::new(),
    };
    Ok(value)
}
