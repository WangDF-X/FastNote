use std::path::Path;

use fastnote_core::data::{BackupKind, DataCounts, DataPhase};
use fastnote_core::{DateTime, Utc};
use rusqlite::{
    backup::{Backup, StepResult},
    Connection, TransactionBehavior,
};

use crate::data::{DataError, DataErrorCode, DataTaskControl};
use crate::{database::check_integrity, revision};

pub(crate) fn copy_database(
    source: &Connection,
    path: &Path,
    control: &mut DataTaskControl,
) -> Result<(), DataError> {
    let mut target = Connection::open(path)?;
    target.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL;")?;
    {
        let backup = Backup::new(source, &mut target)?;
        loop {
            control.check()?;
            match backup.step(128)? {
                StepResult::Done => {
                    let total = u64::try_from(backup.progress().pagecount)
                        .map_err(|_| DataError::new(DataErrorCode::BackupCorrupt))?;
                    control.progress(DataPhase::Writing, 80, total, total)?;
                    break;
                }
                StepResult::More => {
                    let progress = backup.progress();
                    let total = u64::try_from(progress.pagecount)
                        .map_err(|_| DataError::new(DataErrorCode::BackupCorrupt))?;
                    let complete = total.saturating_sub(progress.remaining as u64);
                    let percent = (complete.saturating_mul(80) / total.max(1)) as u8;
                    control.progress(DataPhase::Writing, percent, complete, total)?;
                }
                _ => return Err(DataError::new(DataErrorCode::BackupFailed)),
            }
        }
    }
    // Backup API 复制了源 journal mode；强制将独立快照收束成单文件。
    target.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL;")?;
    target
        .close()
        .map_err(|(_, error)| DataError::from(error))?;
    Ok(())
}

pub(crate) fn counts(connection: &Connection, version: i64) -> Result<DataCounts, DataError> {
    let count = |name: &str| -> Result<u64, DataError> {
        let count: i64 =
            connection.query_row(&format!("SELECT count(*) FROM {name}"), [], |row| {
                row.get(0)
            })?;
        u64::try_from(count).map_err(|_| DataError::new(DataErrorCode::BackupCorrupt))
    };
    Ok(DataCounts {
        plans: count("plans")?,
        tasks: count("tasks")?,
        task_dependencies: count("task_dependencies")?,
        note_folders: if version >= 5 {
            count("note_folders")?
        } else {
            0
        },
        notes: count("notes")?,
        journals: count("journal_entries")?,
        journal_attachments: if version >= 6 {
            count("journal_attachments")?
        } else {
            0
        },
        reminders: if version >= 2 { count("reminders")? } else { 0 },
        reminder_deliveries: if version >= 2 {
            count("reminder_deliveries")?
        } else {
            0
        },
    })
}

pub(crate) fn backup(
    source: &Connection,
    path: &Path,
    version: i64,
    kind: BackupKind,
    now: DateTime<Utc>,
    control: &mut DataTaskControl,
) -> Result<(), DataError> {
    copy_database(source, path, control)?;
    let mut target = Connection::open(path)?;
    check_integrity(&target, true)?;
    let counts = serde_json::to_string(&counts(&target, version)?)
        .map_err(|_| DataError::new(DataErrorCode::BackupCorrupt))?;
    let data_revision = revision::current(&target)?.to_string();
    let tx = target.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for (key, value) in [
        ("backup_created_at", now.to_rfc3339()),
        ("backup_kind", kind.as_str().to_owned()),
        ("backup_app_version", env!("CARGO_PKG_VERSION").to_owned()),
        ("backup_schema_version", version.to_string()),
        ("backup_data_revision", data_revision),
        ("backup_counts", counts),
    ] {
        revision::set(&tx, key, &value)?;
    }
    tx.commit()?;
    target
        .close()
        .map_err(|(_, error)| DataError::from(error))?;
    Ok(())
}
