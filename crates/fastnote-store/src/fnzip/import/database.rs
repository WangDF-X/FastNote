use std::path::Path;

use fastnote_core::data::{BackupInfo, DataPhase, ImportedImage};
use fastnote_core::{DateTime, Utc};
use rusqlite::{Connection, TransactionBehavior};

use crate::data::{DataError, DataTaskControl};

use super::super::{archive::FnzipArchiveReader, format::Bundle, invalid};

mod documents;
mod structural;

pub(super) fn estimate(bundle: &Bundle, payload: u64, thumbnails: u64) -> Result<u64, DataError> {
    let counts = &bundle.manifest.counts;
    let entities = [
        counts.plans,
        counts.tasks,
        counts.task_dependencies,
        counts.note_folders,
        counts.notes,
        counts.journals,
        counts.journal_attachments,
        counts.reminders,
        counts.reminder_deliveries,
    ]
    .into_iter()
    .try_fold(0u64, |sum, count| {
        sum.checked_add(count).ok_or_else(invalid)
    })?;
    entities
        .checked_mul(1024)
        .and_then(|overhead| overhead.checked_add(256 * 1024))
        .and_then(|overhead| overhead.checked_add(payload))
        .and_then(|total| total.checked_add(thumbnails))
        .ok_or_else(invalid)
}

pub(super) struct Request<'a> {
    pub current: &'a Connection,
    pub target: &'a Path,
    pub archive: &'a FnzipArchiveReader,
    pub bundle: &'a Bundle,
    pub safety: &'a BackupInfo,
    pub now: DateTime<Utc>,
}

pub(super) fn build(
    request: Request<'_>,
    processor: &mut impl FnMut(&[u8]) -> Result<ImportedImage, DataError>,
    control: &mut DataTaskControl,
) -> Result<(), DataError> {
    let Request {
        current,
        target,
        archive,
        bundle,
        safety,
        now,
    } = request;
    let mut connection = Connection::open(target)?;
    connection.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL;",
    )?;
    crate::migrations::migrate(&mut connection, now)?; // 全新 app_meta；从不恢复归档环境元数据。
    control.progress(DataPhase::Writing, 30, 0, 0)?;
    structural::entities(&mut connection, bundle, control)?;
    control.progress(DataPhase::Writing, 55, 0, 0)?;
    documents::write(&mut connection, archive, bundle, processor, control)?;
    structural::reminders(&mut connection, bundle, control)?;
    {
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        super::super::settings::install(&tx, &bundle.settings)?;
        super::super::settings::keep_device(current, &tx)?;
        let revision = safety.data_revision.checked_add(1).ok_or_else(invalid)?;
        crate::revision::set(&tx, "data_revision", &revision.to_string())?;
        crate::revision::set(&tx, crate::data::restart::KEY, "import")?;
        for key in ["managed_routine_day", "managed_backup_notice_day"] {
            if let Some(value) = crate::revision::get(current, key)? {
                crate::revision::set(&tx, key, &value)?;
            }
        }
        control.check()?;
        tx.commit()?;
    }
    crate::backup::mark_managed(&connection, safety, None)?;
    control.progress(DataPhase::Checking, 95, 0, 0)?;
    if crate::backup::write::counts(&connection, crate::migrations::CURRENT_VERSION)?
        != bundle.manifest.counts
    {
        return Err(invalid());
    }
    crate::database::inspect_metadata(&connection)?;
    crate::database::check_integrity(&connection, true)?;
    connection
        .close()
        .map_err(|(_, error)| DataError::from(error))?;
    control.progress(DataPhase::Checking, 97, 0, 0)
}
