use std::fs;
use std::path::{Path, PathBuf};

use fastnote_core::data::{BackupInfo, DataPhase};
use fastnote_core::{DateTime, Utc};

use crate::data::{files, paths, DataError, DataErrorCode, DataTaskControl};
use crate::SqliteSettings;

/// 列表中的独立检查结果；一个坏文件不会阻断其它文件。
#[derive(Clone, Debug)]
pub struct BackupEntry {
    /// 实际路径。
    pub path: PathBuf,
    /// 通过元数据检查的备份。
    pub info: Option<BackupInfo>,
    /// 单项错误，不包含底层错误字符串。
    pub error: Option<DataErrorCode>,
}

/// 当前真实槽位与用户永久手动备份目录。
#[derive(Clone, Debug)]
pub struct BackupInventory {
    /// 固定单槽位，不允许删除。
    pub managed: Option<BackupEntry>,
    /// 当前手动目录。
    pub directory: PathBuf,
    /// 手动文件，按元数据创建时间倒序。
    pub manual: Vec<BackupEntry>,
    /// 外部盘离线或目录读取失败时只标记该列表错误。
    pub directory_error: Option<DataErrorCode>,
}

/// 安全目录迁移完成后的详情，供 UI 提示非致命清理事项。
#[derive(Clone, Debug)]
pub struct DirectoryMoveReport {
    /// 实际迁移数量。
    pub moved: u64,
    /// 来源目录是否因无法证明所有权/非空而保留。
    pub retained_source: bool,
}

fn entry(path: PathBuf) -> BackupEntry {
    match paths::validate_local_path(&path)
        .and_then(|()| super::inspect::inspect_controlled(&path, false))
    {
        Ok(info) => BackupEntry {
            path,
            info: Some(info),
            error: None,
        },
        Err(error) => BackupEntry {
            path,
            info: None,
            error: Some(error.code()),
        },
    }
}

pub(super) fn validate_manual_directory(
    directory: &Path,
    database: &Path,
) -> Result<(), DataError> {
    paths::validate_local_path(directory)?;
    let managed = super::managed_backup_path(database);
    let managed = managed
        .parent()
        .ok_or_else(|| DataError::new(DataErrorCode::PathInvalid))?;
    paths::validate_local_path(managed)?;
    if directory.try_exists()?
        && managed.try_exists()?
        && fs::canonicalize(directory)? == fs::canonicalize(managed)?
    {
        return Err(DataError::new(DataErrorCode::PathInvalid));
    }
    Ok(())
}

impl SqliteSettings {
    /// 不静默切换离线手动目录；按每个文件独立展示错误。
    pub fn backup_inventory(&self) -> Result<BackupInventory, DataError> {
        let preferences = self.data_preferences()?;
        let directory = if preferences.backup_dir.is_empty() {
            paths::default_backup_directory()?
        } else {
            PathBuf::from(preferences.backup_dir)
        };
        let slot = super::managed_backup_path(&self.path);
        let managed = match paths::validate_local_path(&slot) {
            Ok(()) if slot.try_exists()? => Some(entry(slot)),
            Ok(()) => None,
            Err(error) => Some(BackupEntry {
                path: slot,
                info: None,
                error: Some(error.code()),
            }),
        };
        let mut inventory = BackupInventory {
            managed,
            directory: directory.clone(),
            manual: Vec::new(),
            directory_error: None,
        };
        if let Err(error) = validate_manual_directory(&directory, &self.path) {
            inventory.directory_error = Some(error.code());
            return Ok(inventory);
        }
        if !directory.try_exists()? {
            return Ok(inventory);
        }
        let listing = match fs::read_dir(&directory) {
            Ok(listing) => listing,
            Err(_) => {
                inventory.directory_error = Some(DataErrorCode::PathInvalid);
                return Ok(inventory);
            }
        };
        for file in listing {
            match file {
                Ok(file)
                    if file
                        .path()
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("fnsbackup")) =>
                {
                    inventory.manual.push(entry(file.path()))
                }
                Ok(_) => {}
                Err(_) => inventory.directory_error = Some(DataErrorCode::PathInvalid),
            }
        }
        inventory.manual.sort_by(|left, right| {
            right
                .info
                .as_ref()
                .map(|info| info.created_at)
                .cmp(&left.info.as_ref().map(|info| info.created_at))
                .then_with(|| left.path.cmp(&right.path))
        });
        Ok(inventory)
    }

    /// 只允许删除当前目录中用户确认的单个手动备份，不允许删除 managed 槽位。
    pub fn delete_manual_backup(&self, path: &Path) -> Result<(), DataError> {
        let preferences = self.data_preferences()?;
        let directory = if preferences.backup_dir.is_empty() {
            paths::default_backup_directory()?
        } else {
            PathBuf::from(preferences.backup_dir)
        };
        validate_manual_directory(&directory, &self.path)?;
        paths::validate_local_path(path)?;
        let managed = super::managed_backup_path(&self.path);
        paths::validate_local_path(&managed)?;
        let parent = path
            .parent()
            .ok_or_else(|| DataError::new(DataErrorCode::PathInvalid))?;
        if fs::canonicalize(parent)? != fs::canonicalize(directory)?
            || fs::canonicalize(path)? == fs::canonicalize(managed).unwrap_or_default()
            || !path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("fnsbackup"))
        {
            return Err(DataError::new(DataErrorCode::BackupInvalid));
        }
        fs::remove_file(path)?;
        Ok(())
    }

    /// DATA-02 §4.1：复制并核验全部备份后才切换设置；取消/失败保留源文件。
    pub fn move_backup_directory(
        &mut self,
        target: &Path,
        use_default: bool,
        now: DateTime<Utc>,
        control: &mut DataTaskControl,
    ) -> Result<DirectoryMoveReport, DataError> {
        control.check()?;
        let preferences = self.data_preferences()?;
        let source = if preferences.backup_dir.is_empty() {
            paths::default_backup_directory()?
        } else {
            PathBuf::from(&preferences.backup_dir)
        };
        paths::directory(target)?;
        if use_default {
            let default = paths::default_backup_directory()?;
            paths::validate_local_path(&default)?;
            if fs::canonicalize(target)? != fs::canonicalize(default)? {
                return Err(DataError::new(DataErrorCode::PathInvalid));
            }
        }
        validate_manual_directory(target, &self.path)?;
        validate_manual_directory(&source, &self.path)?;
        if source.try_exists()? && fs::canonicalize(&source)? == fs::canonicalize(target)? {
            if use_default {
                control.commit()?;
                self.save_data_setting("data.backup_dir", "", now)?;
            }
            return Ok(DirectoryMoveReport {
                moved: 0,
                retained_source: true,
            });
        }
        paths::validate_local_path(&source)?;
        // 缺省目录从未创建可直接切换；已选择的外部盘离线绝不当成空目录。
        if !source.try_exists()? && !preferences.backup_dir.is_empty() {
            return Err(DataError::new(DataErrorCode::PathInvalid));
        }
        let mut sources = Vec::new();
        if source.try_exists()? {
            for file in fs::read_dir(&source)? {
                let path = file?.path();
                if path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("fnsbackup"))
                {
                    paths::validate_local_path(&path)?;
                    sources.push(path);
                }
            }
        }
        sources.sort();
        let bytes = sources.iter().try_fold(0u64, |size, path| {
            size.checked_add(fs::metadata(path)?.len())
                .ok_or_else(|| std::io::Error::other("backup size overflow"))
        })?;
        paths::require_space(target, bytes, 0)?;
        let mut copied: Vec<(PathBuf, PathBuf)> = Vec::new();
        let result = (|| {
            for (index, path) in sources.iter().enumerate() {
                control.progress(
                    DataPhase::Writing,
                    (index as u64 * 90 / (sources.len() as u64).max(1)) as u8,
                    index as u64,
                    sources.len() as u64,
                )?;
                super::inspect::inspect_backup(path)?;
                let stem = path
                    .file_stem()
                    .and_then(|value| value.to_str())
                    .ok_or_else(|| DataError::new(DataErrorCode::PathInvalid))?;
                let destination = files::unique_path(target, stem, "fnsbackup")?;
                let (temp, ()) = files::checked_temp(target, |temp| {
                    files::copy(path, temp, control)?;
                    super::inspect::inspect_controlled(temp, true)?;
                    if !files::equal(path, temp)? {
                        return Err(DataError::new(DataErrorCode::BackupCorrupt));
                    }
                    control.check()
                })?;
                files::publish(temp, &destination, false)?;
                copied.push((path.clone(), destination));
            }
            // 防止源或目标在长复制期间被外部修改；切换前再次逐字节比较。
            control.progress(
                DataPhase::Checking,
                95,
                copied.len() as u64,
                copied.len() as u64,
            )?;
            for (source, target) in &copied {
                if !files::equal(source, target)? {
                    return Err(DataError::new(DataErrorCode::BackupCorrupt));
                }
            }
            control.commit()?;
            self.save_data_setting(
                "data.backup_dir",
                if use_default {
                    ""
                } else {
                    target
                        .to_str()
                        .ok_or_else(|| DataError::new(DataErrorCode::PathInvalid))?
                },
                now,
            )?;
            Ok(())
        })();
        if let Err(mut error) = result {
            for (source, target) in &copied {
                if files::equal(source, target).unwrap_or(false) {
                    if fs::remove_file(target).is_err() {
                        error = error.residual(target);
                    }
                } else {
                    error = error.residual(target);
                }
            }
            return Err(error);
        }
        let mut deleted: Vec<(PathBuf, PathBuf)> = Vec::new();
        for (source_path, target_path) in &copied {
            if !files::equal(source_path, target_path).unwrap_or(false)
                || fs::remove_file(source_path).is_err()
            {
                // 提交后删除中途失败：重建本次已删源文件，再回退设置，不丢任一备份。
                let mut error = DataError::new(DataErrorCode::BackupFailed);
                for (old, new) in &deleted {
                    let restore = (|| {
                        let (temp, _) = files::checked_temp(&source, |temp| {
                            files::copy(new, temp, &mut DataTaskControl::silent())
                        })?;
                        files::publish(temp, old, false)
                    })();
                    if restore.is_err() {
                        error = error.residual(new);
                    }
                }
                if self
                    .save_data_setting("data.backup_dir", &preferences.backup_dir, now)
                    .is_err()
                {
                    // 设置无法回退时保留全部目标副本，不能把仍被配置引用的目录清空。
                    for (_, new) in &copied {
                        error = error.residual(new);
                    }
                    return Err(error.residual(&source).residual(target));
                }
                for (old, new) in &copied {
                    if files::equal(old, new).unwrap_or(false) {
                        if fs::remove_file(new).is_err() {
                            error = error.residual(new);
                        }
                    } else {
                        error = error.residual(new);
                    }
                }
                return Err(error);
            }
            deleted.push((source_path.clone(), target_path.clone()));
        }
        // 未持久化目录所有权；来源不明时即使为空也保留，不递归删除用户目录。
        Ok(DirectoryMoveReport {
            moved: copied.len() as u64,
            retained_source: source.try_exists()?,
        })
    }
}
