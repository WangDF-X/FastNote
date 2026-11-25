use std::path::Path;

use chrono::{Local, LocalResult, TimeZone};
use fastnote_core::data::BackupKind;
use fastnote_core::{NaiveDateTime, TaskClock};
use fastnote_store::data::{
    install_database, prepare_restore_baseline, DataError, DataErrorCode, DataTaskControl,
};
use fastnote_store::SqliteSettings;

use crate::clock::SystemClock;
use crate::desktop::data::{DataOperation, DataResult};

use super::preparation::Prepared;

pub(super) fn execute(
    store: &mut Option<SqliteSettings>,
    path: &Path,
    operation: DataOperation,
    prepared: Option<Prepared>,
    control: &mut DataTaskControl,
) -> Result<(DataResult, Option<Prepared>), DataError> {
    let now = SystemClock.now();
    let current = store
        .as_mut()
        .ok_or_else(|| DataError::new(DataErrorCode::BackupFailed))?;
    let result = match operation {
        DataOperation::Routine => DataResult::Created(current.create_managed_backup(
            BackupKind::Routine,
            now,
            Some(SystemClock.local_datetime(now).date()),
            control,
        )?),
        DataOperation::ManualBackup(directory) => {
            DataResult::Created(current.create_manual_backup(&directory, now, control)?)
        }
        DataOperation::MoveDirectory {
            target,
            use_default,
        } => {
            DataResult::Moved(current.move_backup_directory(&target, use_default, now, control)?)
        }
        DataOperation::InspectBackup(path) => {
            let prepared = current.prepare_restore(&path, control)?;
            return Ok((
                DataResult::Inspected(prepared.info.clone()),
                Some(Prepared::Restore(prepared)),
            ));
        }
        DataOperation::Restore { .. } => {
            let Some(Prepared::Restore(prepared)) = prepared else {
                return Err(DataError::new(DataErrorCode::BackupInvalid));
            };
            let target = current.build_restore(prepared, now, control)?;
            let now = SystemClock.now();
            let target = prepare_restore_baseline(
                target,
                now,
                SystemClock.local_datetime(now),
                resolve_local,
                control,
            )?;
            install_database(store, target, path, now, control)?;
            DataResult::Restored
        }
        DataOperation::DeleteBackup(path) => {
            control.commit()?;
            current.delete_manual_backup(&path)?;
            DataResult::Deleted
        }
        DataOperation::PrepareExport(destination) => {
            let prepared = current.prepare_export(&destination, now, image, control)?;
            return Ok((
                DataResult::ExportPreview(prepared.info.clone()),
                Some(Prepared::Export(prepared)),
            ));
        }
        DataOperation::Export { .. } => {
            let Some(Prepared::Export(prepared)) = prepared else {
                return Err(DataError::new(DataErrorCode::ExportFailed));
            };
            DataResult::Exported(current.finish_export(prepared, image, control)?)
        }
        DataOperation::InspectImport(source) => {
            let prepared = current.prepare_import(&source, image, control)?;
            return Ok((
                DataResult::ImportPreview(prepared.info.clone()),
                Some(Prepared::Import(prepared)),
            ));
        }
        DataOperation::Import { .. } => {
            let Some(Prepared::Import(prepared)) = prepared else {
                return Err(DataError::new(DataErrorCode::ImportFormat));
            };
            let target = current.build_import(prepared, now, image, control)?;
            let now = SystemClock.now();
            let target = fastnote_store::fnzip::prepare_import_baseline(
                target,
                now,
                SystemClock.local_datetime(now),
                resolve_local,
                control,
            )?;
            fastnote_store::fnzip::install_import(store, target, path, now, control)?;
            DataResult::Imported
        }
    };
    Ok((result, None))
}

fn image(bytes: &[u8]) -> Result<fastnote_core::data::ImportedImage, DataError> {
    crate::journal::prepare_import_image(bytes)
        .map_err(|_| DataError::new(DataErrorCode::ImportValidation))
}

pub(in crate::desktop::worker) fn resolve_local(
    mut local: NaiveDateTime,
) -> Option<fastnote_core::DateTime<fastnote_core::Utc>> {
    // REM-01：重复时刻只采用较早一次，缺失时刻顺延至当天首个有效分钟。
    for _ in 0..=1440 {
        match Local.from_local_datetime(&local) {
            LocalResult::Single(at) => return Some(at.with_timezone(&chrono::Utc)),
            LocalResult::Ambiguous(a, b) => return Some(a.min(b).with_timezone(&chrono::Utc)),
            LocalResult::None => local = local.checked_add_signed(chrono::Duration::minutes(1))?,
        }
    }
    None
}
