use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use tempfile::{Builder, TempPath};

use super::{DataError, DataErrorCode, DataTaskControl};

pub(crate) const BUFFER_BYTES: usize = 64 * 1024;

pub(crate) fn temporary(directory: &Path) -> Result<TempPath, DataError> {
    Ok(Builder::new()
        .prefix(".fastnote-")
        .suffix(".tmp")
        .tempfile_in(directory)?
        .into_temp_path())
}

pub(crate) fn checked_temp<T>(
    directory: &Path,
    write: impl FnOnce(&Path) -> Result<T, DataError>,
) -> Result<(TempPath, T), DataError> {
    let temp = temporary(directory)?;
    match write(&temp) {
        Ok(result) => Ok((temp, result)),
        Err(error) => Err(cleanup(temp, error)),
    }
}

pub(crate) fn cleanup(temp: TempPath, error: DataError) -> DataError {
    let path = temp.to_path_buf();
    match temp.close() {
        Ok(()) => error,
        Err(failure) => {
            tracing::warn!(
                phase = "data_temp_cleanup",
                native_code = failure.raw_os_error().unwrap_or(0),
                "temporary cleanup failed"
            );
            error.residual(&path)
        }
    }
}

pub(crate) fn discard(temp: TempPath, control: &mut DataTaskControl) {
    let path = temp.to_path_buf();
    if let Err(error) = temp.close() {
        tracing::warn!(
            phase = "data_temp_cleanup",
            native_code = error.raw_os_error().unwrap_or(0),
            "temporary cleanup failed"
        );
        control.residual(path);
    }
}

pub(crate) fn retain(temp: TempPath) -> PathBuf {
    let path = temp.to_path_buf();
    if let Err(error) = temp.keep() {
        // 不能删除唯一回滚副本，即使解除自动清理标记也失败。
        std::mem::forget(error.path);
    }
    path
}

pub(crate) fn rollback(temp: TempPath, destination: &Path) -> Result<(), DataError> {
    temp.persist(destination).map_err(|error| {
        let path = retain(error.path);
        DataError::from(error.error).residual(&path)
    })
}

pub(crate) fn sync(path: &Path) -> Result<(), DataError> {
    File::options()
        .read(true)
        .write(true)
        .open(path)?
        .sync_all()?;
    Ok(())
}

pub(crate) fn publish(temp: TempPath, destination: &Path, replace: bool) -> Result<(), DataError> {
    if let Err(error) = sync(&temp) {
        return Err(cleanup(temp, error));
    }
    let result = if replace {
        temp.persist(destination)
    } else {
        temp.persist_noclobber(destination)
    };
    result.map_err(|error| cleanup(error.path, DataError::from(error.error)))
}

pub(crate) fn unique_path(
    directory: &Path,
    stem: &str,
    extension: &str,
) -> Result<PathBuf, DataError> {
    for number in 1u64.. {
        let name = if number == 1 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem}-{number}.{extension}")
        };
        let path = directory.join(name);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(path),
            Err(error) => return Err(error.into()),
            Ok(_) => {}
        }
    }
    Err(DataError::new(DataErrorCode::BackupFailed))
}

pub(crate) fn copy(
    source: &Path,
    destination: &Path,
    control: &mut DataTaskControl,
) -> Result<u64, DataError> {
    super::paths::validate_local_path(source)?;
    let mut input = File::open(source)?;
    let mut output = File::options()
        .write(true)
        .truncate(true)
        .open(destination)?;
    let mut buffer = [0; BUFFER_BYTES];
    let mut total = 0u64;
    loop {
        control.check()?;
        let bytes = input.read(&mut buffer)?;
        if bytes == 0 {
            break;
        }
        output.write_all(&buffer[..bytes])?;
        total = total
            .checked_add(bytes as u64)
            .ok_or_else(|| DataError::new(DataErrorCode::Full))?;
    }
    output.sync_all()?;
    Ok(total)
}

pub(crate) fn equal(left: &Path, right: &Path) -> Result<bool, DataError> {
    super::paths::validate_local_path(left)?;
    super::paths::validate_local_path(right)?;
    if fs::metadata(left)?.len() != fs::metadata(right)?.len() {
        return Ok(false);
    }
    let mut left = File::open(left)?;
    let mut right = File::open(right)?;
    let mut a = [0; BUFFER_BYTES];
    let mut b = [0; BUFFER_BYTES];
    loop {
        let bytes = left.read(&mut a)?;
        if bytes == 0 {
            return Ok(right.read(&mut b)? == 0);
        }
        right.read_exact(&mut b[..bytes])?;
        if a[..bytes] != b[..bytes] {
            return Ok(false);
        }
    }
}
