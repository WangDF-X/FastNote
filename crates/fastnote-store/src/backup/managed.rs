use std::fs;
use std::path::Path;

use fastnote_core::data::{BackupInfo, BackupKind, DataPhase};
use fastnote_core::{DateTime, NaiveDate, Utc};
use rusqlite::{Connection, Transaction, TransactionBehavior};
use tempfile::TempPath;

use crate::data::{files, paths, DataError, DataErrorCode, DataTaskControl};
use crate::{revision, StoreError};

pub(super) struct Request {
    pub version: i64,
    pub kind: BackupKind,
    pub now: DateTime<Utc>,
    pub routine_day: Option<NaiveDate>,
}

pub(crate) fn pre_migration_backup(
    source: &Connection,
    path: &Path,
    version: i64,
    now: DateTime<Utc>,
) -> Result<(), StoreError> {
    create(
        source,
        path,
        Request {
            version,
            kind: BackupKind::PreMigration,
            now,
            routine_day: None,
        },
        &mut DataTaskControl::silent(),
    )
    .map(|_| ())
    .map_err(DataError::into_storage)
}

pub(crate) fn mark_managed(
    connection: &Connection,
    info: &BackupInfo,
    routine_day: Option<NaiveDate>,
) -> Result<(), StoreError> {
    let tx = Transaction::new_unchecked(connection, TransactionBehavior::Immediate)?;
    if let Some(day) = routine_day {
        if let Some(last) = revision::get(&tx, "managed_routine_day")? {
            let last: NaiveDate = last.parse().map_err(|_| StoreError::integrity())?;
            if last >= day {
                return Err(StoreError::integrity());
            }
        }
    }
    for (key, value) in [
        ("managed_backup_revision", info.data_revision.to_string()),
        ("managed_backup_at", info.created_at.to_rfc3339()),
        ("managed_backup_kind", info.kind.as_str().to_owned()),
    ] {
        revision::set(&tx, key, &value)?;
    }
    if let Some(day) = routine_day {
        revision::set(&tx, "managed_routine_day", &day.to_string())?;
    }
    tx.commit()?;
    Ok(())
}

pub(super) fn create(
    source: &Connection,
    database: &Path,
    request: Request,
    control: &mut DataTaskControl,
) -> Result<BackupInfo, DataError> {
    if request.kind == BackupKind::Manual
        || (request.kind == BackupKind::Routine) != request.routine_day.is_some()
    {
        return Err(DataError::new(DataErrorCode::BackupInvalid));
    }
    let destination = super::managed_backup_path(database);
    let directory = destination
        .parent()
        .ok_or_else(|| DataError::new(DataErrorCode::PathInvalid))?;
    paths::directory(directory)?;
    paths::validate_local_path(&destination)?;
    let old_bytes = if destination.try_exists()? {
        fs::metadata(&destination)?.len()
    } else {
        0
    };
    let size = crate::data::usage::physical_bytes(database)?
        .checked_add(old_bytes)
        .ok_or_else(|| DataError::new(DataErrorCode::Full))?;
    paths::require_space(directory, size, 0)?;
    control.progress(DataPhase::Preparing, 0, 0, size)?;
    let old = if destination.try_exists()? {
        let (path, _) =
            files::checked_temp(directory, |path| files::copy(&destination, path, control))?;
        Some(path)
    } else {
        None
    };
    let output = files::checked_temp(directory, |temp| {
        super::write::backup(
            source,
            temp,
            request.version,
            request.kind,
            request.now,
            control,
        )?;
        control.progress(DataPhase::Checking, 90, 0, 0)?;
        let info = super::inspect::inspect_controlled(temp, true)?;
        if request.kind == BackupKind::Routine {
            control.commit()?;
        } else {
            control.check()?;
        }
        Ok(info)
    })
    .and_then(|(temp, info)| files::publish(temp, &destination, true).map(|()| info));
    let mut info = match output {
        Ok(info) => info,
        Err(error) => {
            return Err(match old {
                Some(old) => files::cleanup(old, error),
                None => error,
            })
        }
    };
    if let Err(error) = mark_managed(source, &info, request.routine_day) {
        return Err(restore_previous(old, &destination)
            .err()
            .unwrap_or_else(|| DataError::from(error)));
    }
    if let Some(old) = old {
        files::discard(old, control);
    }
    info.path = destination;
    Ok(info)
}

fn restore_previous(old: Option<TempPath>, destination: &Path) -> Result<(), DataError> {
    if let Some(old) = old {
        files::rollback(old, destination)?;
    } else {
        fs::remove_file(destination)?;
    }
    Ok(())
}
