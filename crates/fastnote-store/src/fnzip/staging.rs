use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use tempfile::TempPath;

use crate::data::{files, paths, DataError, DataErrorCode, DataTaskControl};

use super::{invalid, limits};

pub(super) fn pin(path: &Path) -> Result<File, DataError> {
    paths::validate_local_path(path)?;
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1); // FILE_SHARE_READ：源保持只读，预览后不能被改写/删除。
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid());
    }
    Ok(file)
}

pub(super) fn source(
    source: &Path,
    directory: &Path,
    control: &mut DataTaskControl,
) -> Result<(TempPath, File), DataError> {
    if !source
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("fnzip"))
    {
        return Err(DataError::new(DataErrorCode::ImportFormat));
    }
    let input = pin(source)?;
    let size = input.metadata()?.len();
    if size > limits::ARCHIVE_BYTES {
        return Err(DataError::new(DataErrorCode::ImportTooLarge));
    }
    paths::require_space(directory, size, limits::DISK_RESERVE)?;
    let (staged, ()) = files::checked_temp(directory, |target| {
        let mut input = input.take(limits::ARCHIVE_BYTES + 1);
        let mut output = File::options().write(true).truncate(true).open(target)?;
        let mut buffer = [0; files::BUFFER_BYTES];
        let mut count = 0;
        loop {
            control.check()?;
            let read = match input.read(&mut buffer) {
                Ok(read) => read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error.into()),
            };
            if read == 0 {
                break;
            }
            limits::add(&mut count, read as u64, limits::ARCHIVE_BYTES)?;
            output.write_all(&buffer[..read])?;
        }
        if count != size {
            return Err(invalid());
        }
        output.sync_all()?;
        Ok(())
    })?;
    match pin(&staged) {
        Ok(file) => Ok((staged, file)),
        Err(error) => Err(files::cleanup(staged, error)),
    }
}

pub(super) fn target(target: &Path) -> Result<PathBuf, DataError> {
    let mut target = target.to_path_buf();
    if target.extension().is_none() {
        target.set_extension("fnzip");
    }
    if !target
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("fnzip"))
    {
        return Err(DataError::new(DataErrorCode::PathInvalid));
    }
    paths::validate_local_path(&target)?;
    let directory = target
        .parent()
        .ok_or_else(|| DataError::new(DataErrorCode::PathInvalid))?;
    paths::directory(directory)?;
    if target.try_exists()? {
        let stem = target
            .file_stem()
            .and_then(|name| name.to_str())
            .ok_or_else(|| DataError::new(DataErrorCode::PathInvalid))?;
        target = files::unique_path(directory, stem, "fnzip")?;
    }
    Ok(target)
}

pub(super) fn discard(path: TempPath, pin: File) -> Result<(), DataError> {
    drop(pin);
    let residual = path.to_path_buf();
    path.close()
        .map_err(|error| DataError::from(error).residual(&residual))
}
