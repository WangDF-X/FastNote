use std::fs::File;
use std::path::Path;

use fastnote_core::data::{DataPhase, ImportedImage, TransferInfo};
use fastnote_core::{DateTime, Utc};
use tempfile::TempPath;

use crate::data::{files, paths, DataError, DataErrorCode, DataTaskControl};
use crate::SqliteSettings;

use super::archive::{export_error, json_size, FnzipArchiveReader, FnzipArchiveWriter};
use super::format::Bundle;
use super::{format, invalid, limits, mapping, records, staging, validate};

/// DATA-03：确认前冻结的一致性快照；后续业务写入不会改变这个导出包。
pub struct PreparedExport {
    /// 保存路径、数量与未压缩量预览；同名目标自动选择新的序号，不覆盖既有文件。
    pub info: TransferInfo,
    pin: File,
    source: TempPath,
}

impl PreparedExport {
    /// 放弃预览并释放快照；清理失败返回仅供界面展示的残留路径。
    pub fn discard(self) -> Result<(), DataError> {
        staging::discard(self.source, self.pin)
    }
}

impl SqliteSettings {
    /// 已取得明文风险确认后，冻结当前数据并核验导出边界，尚不生成最终归档。
    pub fn prepare_export(
        &mut self,
        destination: &Path,
        now: DateTime<Utc>,
        mut processor: impl FnMut(&[u8]) -> Result<ImportedImage, DataError>,
        control: &mut DataTaskControl,
    ) -> Result<PreparedExport, DataError> {
        control.check()?;
        let destination = staging::target(destination)?;
        let directory = self
            .path
            .parent()
            .ok_or_else(|| DataError::new(DataErrorCode::PathInvalid))?
            .to_path_buf();
        let physical = crate::data::usage::physical_bytes(&self.path)?;
        paths::require_space(&directory, physical, limits::DISK_RESERVE)?;
        self.acknowledge_data_notice(true, now)?;
        let (source, ()) = files::checked_temp(&directory, |target| {
            control.within_progress(0, 20, |control| {
                crate::backup::write::copy_database(&self.connection, target, control)
            })
        })?;
        let result = (|| {
            let pin = staging::pin(&source)?;
            let snapshot = SqliteSettings::open_read_only(&source)?;
            let bundle = records::load(&snapshot.connection, now, control)?;
            validate::bundle(&bundle, control)?;
            control.progress(DataPhase::Reading, 25, 0, 0)?;
            let payload =
                records::payloads::check(&snapshot.connection, &bundle, &mut processor, control)?;
            let (files, directories) = mapping::expected(&bundle.manifest, control)?;
            let entries = (files.len() as u64)
                .checked_add(directories.len() as u64)
                .ok_or_else(invalid)?;
            if entries > limits::ENTRIES {
                return Err(DataError::new(DataErrorCode::ExportTooLarge));
            }
            let mut budget = limits::Budget::default();
            for bytes in json_sizes(&bundle)? {
                budget.add(bytes, true)?;
            }
            budget.add(payload, false)?;
            let overhead = files
                .iter()
                .chain(directories.iter())
                .try_fold(102u64, |sum, path| {
                    sum.checked_add((path.len() as u64).checked_mul(2)?.checked_add(92)?)
                })
                .ok_or_else(invalid)?;
            let expected = budget
                .total
                .checked_add(overhead)
                .and_then(|size| size.checked_add(size / 100 + 4096))
                .ok_or_else(invalid)?;
            paths::require_space(
                destination.parent().ok_or_else(invalid)?,
                expected,
                limits::DISK_RESERVE,
            )?;
            paths::require_space(&directory, expected, limits::DISK_RESERVE)?;
            let info = bundle.info(destination, entries, budget.total, None)?;
            control.progress(DataPhase::Checking, 100, entries, entries)?;
            Ok((pin, bundle, info))
        })()
        .map_err(export_error);
        match result {
            Ok((pin, _bundle, info)) => Ok(PreparedExport { info, source, pin }),
            Err(error) => Err(files::cleanup(source, error)),
        }
    }

    /// 将已确认快照逐条写出、重新读取核验，然后原子发布；失败/取消不留下半成品。
    pub fn finish_export(
        &self,
        prepared: PreparedExport,
        mut processor: impl FnMut(&[u8]) -> Result<ImportedImage, DataError>,
        control: &mut DataTaskControl,
    ) -> Result<TransferInfo, DataError> {
        let result = (|| {
            paths::validate_local_path(&prepared.info.path)?;
            let directory = prepared.info.path.parent().ok_or_else(invalid)?;
            let snapshot = SqliteSettings::open_read_only(&prepared.source)?;
            let bundle = records::load(&snapshot.connection, prepared.info.exported_at, control)?;
            validate::bundle(&bundle, control)?;
            let (target, mut info) = files::checked_temp(directory, |target| {
                let mut writer = FnzipArchiveWriter::new(target, control)?;
                let (_, directories) = mapping::expected(&bundle.manifest, control)?;
                for directory in directories {
                    control.check()?;
                    writer.directory(&directory)?;
                }
                control.progress(DataPhase::Writing, 5, 0, prepared.info.entries)?;
                jsons(&mut writer, &bundle, control)?;
                payloads(&mut writer, &snapshot, &bundle, control)?;
                let (entries, bytes, size) = writer.finish()?;
                if entries != prepared.info.entries || bytes != prepared.info.uncompressed_bytes {
                    return Err(invalid());
                }
                control.progress(DataPhase::Checking, 90, 0, size)?;
                let archive = FnzipArchiveReader::open(target, control)?;
                let (bundle, mut budget) = format::read(&archive, control)?;
                validate::bundle(&bundle, control)?;
                mapping::whitelist(&archive, &bundle.manifest, control)?;
                control.within_progress(90, 97, |control| {
                    super::import::payloads::check(
                        &archive,
                        &bundle,
                        &mut budget,
                        &mut processor,
                        control,
                    )
                })?;
                if budget.total != bytes || bundle.manifest.counts != prepared.info.counts {
                    return Err(invalid());
                }
                let info = bundle.info(prepared.info.path.clone(), entries, bytes, Some(size))?;
                control.commit()?;
                Ok(info)
            })?;
            files::publish(target, &prepared.info.path, false)?;
            info.path.clone_from(&prepared.info.path);
            control.progress(DataPhase::Complete, 100, info.entries, info.entries)?;
            Ok(info)
        })()
        .map_err(export_error);
        drop(prepared.pin);
        files::discard(prepared.source, control);
        result
    }
}

fn json_sizes(bundle: &Bundle) -> Result<[u64; 6], DataError> {
    Ok([
        json_size(&bundle.manifest)?,
        json_size(&bundle.plans)?,
        json_size(&bundle.tasks)?,
        json_size(&bundle.dependencies)?,
        json_size(&bundle.reminders)?,
        json_size(&bundle.settings)?,
    ])
}

fn jsons(
    writer: &mut FnzipArchiveWriter,
    bundle: &Bundle,
    control: &mut DataTaskControl,
) -> Result<(), DataError> {
    writer.json("manifest.json", &bundle.manifest, control)?;
    writer.json("data/plans.json", &bundle.plans, control)?;
    writer.json("data/tasks.json", &bundle.tasks, control)?;
    writer.json("data/dependencies.json", &bundle.dependencies, control)?;
    writer.json("data/reminders.json", &bundle.reminders, control)?;
    writer.json("data/settings.json", &bundle.settings, control)
}

fn payloads(
    writer: &mut FnzipArchiveWriter,
    snapshot: &SqliteSettings,
    bundle: &Bundle,
    control: &mut DataTaskControl,
) -> Result<(), DataError> {
    let total = bundle.manifest.notes.len()
        + bundle.manifest.journals.len()
        + bundle.manifest.attachments.len();
    let mut complete = 0usize;
    for note in &bundle.manifest.notes {
        let content = records::payloads::text(&snapshot.connection, "notes", &note.id)?;
        writer.payload(&note.path, &mut content.as_bytes(), false, control)?;
        complete += 1;
        progress(complete, total, control)?;
    }
    for journal in &bundle.manifest.journals {
        let content =
            records::payloads::text(&snapshot.connection, "journal_entries", &journal.id)?;
        writer.payload(&journal.path, &mut content.as_bytes(), false, control)?;
        complete += 1;
        progress(complete, total, control)?;
    }
    for record in &bundle.manifest.attachments {
        let bytes = records::payloads::image(&snapshot.connection, &record.id)?;
        writer.payload(&record.path, &mut &bytes[..], true, control)?;
        complete += 1;
        progress(complete, total, control)?;
    }
    Ok(())
}

fn progress(complete: usize, total: usize, control: &mut DataTaskControl) -> Result<(), DataError> {
    control.progress(
        DataPhase::Writing,
        10 + (complete as u64 * 75 / total.max(1) as u64) as u8,
        complete as u64,
        total as u64,
    )
}
