use std::fs::File;
use std::path::Path;

use fastnote_core::data::{BackupKind, DataPhase, ImportedImage, TransferInfo};
use fastnote_core::{DateTime, NaiveDateTime, Utc};
use tempfile::TempPath;

use crate::data::{files, paths, DataError, DataErrorCode, DataTaskControl};
use crate::SqliteSettings;

use super::archive::FnzipArchiveReader;
use super::{format, invalid, limits, mapping, staging, validate};

mod database;
pub(super) mod payloads;

/// DATA-03：已全量验证的受控导入源；不能凭任意外部路径跳过检查进行替换。
pub struct PreparedImport {
    /// 供完整替换确认对话框展示的安全摘要。
    pub info: TransferInfo,
    pin: File,
    source: TempPath,
    database_bytes: u64,
}

impl PreparedImport {
    /// 用户取消预览时释放受控源；清理失败返回仅供界面展示的残留路径。
    pub fn discard(self) -> Result<(), DataError> {
        staging::discard(self.source, self.pin)
    }
}

impl SqliteSettings {
    /// 只读验证全部字段、关系、Markdown 与实际图片；不创建安全备份或修改当前库。
    pub fn prepare_import(
        &self,
        source: &Path,
        mut processor: impl FnMut(&[u8]) -> Result<ImportedImage, DataError>,
        control: &mut DataTaskControl,
    ) -> Result<PreparedImport, DataError> {
        let directory = self
            .path
            .parent()
            .ok_or_else(|| DataError::new(DataErrorCode::PathInvalid))?;
        control.progress(DataPhase::Reading, 0, 0, 0)?;
        let (staged, pin) = control
            .within_progress(0, 10, |control| staging::source(source, directory, control))
            .map_err(import_error)?;
        let result = (|| {
            let archive = FnzipArchiveReader::open(&staged, control)?;
            let (bundle, mut budget) = format::read(&archive, control)?;
            validate::bundle(&bundle, control)?;
            mapping::whitelist(&archive, &bundle.manifest, control)?;
            control.progress(DataPhase::Checking, 20, 0, archive.declared.total)?;
            let thumbnail_bytes =
                payloads::check(&archive, &bundle, &mut budget, &mut processor, control)?;
            if budget.total != archive.declared.total {
                return Err(invalid());
            }
            let database_bytes = database::estimate(&bundle, budget.total, thumbnail_bytes)?;
            paths::require_space(directory, database_bytes, limits::DISK_RESERVE)?;
            let info = bundle.info(
                source.to_path_buf(),
                archive.entries.len() as u64,
                budget.total,
                Some(archive.bytes),
            )?;
            control.progress(DataPhase::Checking, 100, budget.total, budget.total)?;
            Ok((info, bundle, database_bytes))
        })();
        match result {
            Ok((info, _bundle, database_bytes)) => Ok(PreparedImport {
                info,
                source: staged,
                pin,
                database_bytes,
            }),
            Err(error) => {
                drop(pin);
                Err(files::cleanup(staged, import_error(error)))
            }
        }
    }

    /// 用户确认后先创建 pre_import，再构建全新临时库；最终安装由已有原子替换闸门执行。
    pub fn build_import(
        &mut self,
        prepared: PreparedImport,
        now: DateTime<Utc>,
        mut processor: impl FnMut(&[u8]) -> Result<ImportedImage, DataError>,
        control: &mut DataTaskControl,
    ) -> Result<TempPath, DataError> {
        let directory = self
            .path
            .parent()
            .ok_or_else(|| DataError::new(DataErrorCode::PathInvalid))?
            .to_path_buf();
        let result = files::checked_temp(&directory, |target| {
            control.check()?;
            let archive = FnzipArchiveReader::open(&prepared.source, control)?;
            let (bundle, mut budget) = format::read(&archive, control)?;
            validate::bundle(&bundle, control)?;
            mapping::whitelist(&archive, &bundle.manifest, control)?;
            // 再次核验固定受控源；任何问题都在 pre_import 之前失败。
            control.within_progress(0, 20, |control| {
                payloads::check(&archive, &bundle, &mut budget, &mut processor, control)
            })?;
            if budget.total != archive.declared.total
                || bundle.manifest.counts != prepared.info.counts
            {
                return Err(invalid());
            }
            let safety_bytes = crate::data::usage::physical_bytes(&self.path)?
                .checked_mul(2)
                .ok_or_else(|| DataError::new(DataErrorCode::Full))?;
            paths::require_space(
                &directory,
                prepared.database_bytes,
                safety_bytes
                    .checked_add(limits::DISK_RESERVE)
                    .ok_or_else(|| DataError::new(DataErrorCode::Full))?,
            )?;
            let safety = control.within_progress(20, 30, |control| {
                self.create_managed_backup(BackupKind::PreImport, now, None, control)
            })?;
            database::build(
                database::Request {
                    current: &self.connection,
                    target,
                    archive: &archive,
                    bundle: &bundle,
                    safety: &safety,
                    now,
                },
                &mut processor,
                control,
            )?;
            control.check()
        })
        .map(|(target, ())| target)
        .map_err(import_error);
        drop(prepared.pin);
        files::discard(prepared.source, control);
        result
    }
}

fn import_error(error: DataError) -> DataError {
    match error.code() {
        DataErrorCode::BackupCorrupt
        | DataErrorCode::BackupFailed
        | DataErrorCode::RestoreFailed => error.recode(DataErrorCode::ImportFailed),
        _ => error,
    }
}

/// 重建完整导入的提醒基线；保留导入错误分类和受控输出清理详情。
pub fn prepare_import_baseline(
    target: TempPath,
    now: DateTime<Utc>,
    local_now: NaiveDateTime,
    resolve: impl Fn(NaiveDateTime) -> Option<DateTime<Utc>>,
    control: &mut DataTaskControl,
) -> Result<TempPath, DataError> {
    crate::data::prepare_restore_baseline(target, now, local_now, resolve, control)
        .map_err(import_error)
}

/// 安装完整导入输出，复用安全恢复的原子提交/回滚机制并保留导入错误分类。
pub fn install_import(
    store: &mut Option<SqliteSettings>,
    target: TempPath,
    path: &Path,
    now: DateTime<Utc>,
    control: &mut DataTaskControl,
) -> Result<(), DataError> {
    crate::data::install_database(store, target, path, now, control).map_err(import_error)
}
