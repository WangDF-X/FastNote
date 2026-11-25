use std::path::{Path, PathBuf};

use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetFileAttributesW, GetVolumeInformationW,
    GetVolumePathNameW, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
    FILE_ATTRIBUTE_RECALL_ON_OPEN, INVALID_FILE_ATTRIBUTES,
};

use super::{DataError, DataErrorCode};

mod sync_roots;

fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub(super) fn reject_nonlocal_drive(path: &Path) -> Result<(), DataError> {
    use std::path::{Component, Prefix};
    let drive = match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => drive,
            _ => return Err(DataError::new(DataErrorCode::PathInvalid)),
        },
        _ => return Err(DataError::new(DataErrorCode::PathInvalid)),
    };
    let root = [u16::from(drive), b':' as u16, b'\\' as u16, 0];
    // SAFETY: NUL 结尾盘符根路径，查询驱动器类型，不读取远程文件。
    let kind = unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) };
    if matches!(kind, 2 | 3) {
        Ok(())
    } else {
        Err(DataError::new(DataErrorCode::PathInvalid))
    }
}

pub(super) fn existing_ancestor(path: &Path) -> Result<PathBuf, DataError> {
    reject_nonlocal_drive(path)?;
    // 逐组件读取自身属性；不能先 try_exists/canonicalize 穿过 junction 探测远程目标。
    let ancestors: Vec<_> = path.ancestors().collect();
    let mut existing = None;
    for ancestor in ancestors.into_iter().rev() {
        let input = wide(ancestor);
        // SAFETY: 只读 NUL 结尾宽路径，不修改文件，不跟随已识别的重解析点。
        let attributes = unsafe { GetFileAttributesW(PCWSTR(input.as_ptr())) };
        if attributes == INVALID_FILE_ATTRIBUTES {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::NotFound {
                break;
            }
            return Err(DataError::source(DataErrorCode::PathInvalid, error));
        }
        if attributes
            & (windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT.0
                | FILE_ATTRIBUTE_OFFLINE.0
                | FILE_ATTRIBUTE_RECALL_ON_OPEN.0
                | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0)
            != 0
        {
            return Err(DataError::new(DataErrorCode::PathInvalid));
        }
        existing = Some(ancestor);
    }
    let existing = existing.ok_or_else(|| DataError::new(DataErrorCode::PathInvalid))?;
    Ok(std::fs::canonicalize(existing)?)
}

pub(super) fn validate(existing: &Path, requested: &Path) -> Result<(), DataError> {
    let input = wide(existing);
    let mut volume = [0; 32768];
    // SAFETY: 输入是 NUL 结尾宽字符串，输出数组在调用期间有效，API 不持有指针。
    unsafe {
        GetVolumePathNameW(PCWSTR(input.as_ptr()), &mut volume)
            .map_err(|_| DataError::new(DataErrorCode::PathInvalid))?;
        if !matches!(GetDriveTypeW(PCWSTR(volume.as_ptr())), 2 | 3) {
            return Err(DataError::new(DataErrorCode::PathInvalid));
        }
        let mut filesystem = [0; 64];
        GetVolumeInformationW(
            PCWSTR(volume.as_ptr()),
            None,
            None,
            None,
            None,
            Some(&mut filesystem),
        )
        .map_err(|_| DataError::new(DataErrorCode::PathInvalid))?;
        let name = String::from_utf16_lossy(
            &filesystem[..filesystem
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(filesystem.len())],
        );
        if !matches!(
            name.to_ascii_uppercase().as_str(),
            "NTFS" | "REFS" | "FAT" | "FAT32" | "EXFAT"
        ) {
            return Err(DataError::new(DataErrorCode::PathInvalid));
        }
    }
    let mut roots = sync_roots::registered()?;
    for key in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
        if let Some(root) = std::env::var_os(key).filter(|value| !value.is_empty()) {
            roots.push(PathBuf::from(root));
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let info = PathBuf::from(appdata).join("Dropbox").join("info.json");
        existing_ancestor(&info)?;
        if std::fs::symlink_metadata(&info).is_ok() {
            let metadata = std::fs::metadata(&info)?;
            if metadata.len() > 65536 {
                return Err(DataError::new(DataErrorCode::PathInvalid));
            }
            use std::io::Read;
            let mut bytes = Vec::new();
            std::fs::File::open(info)?
                .take(65537)
                .read_to_end(&mut bytes)?;
            if bytes.len() > 65536 {
                return Err(DataError::new(DataErrorCode::PathInvalid));
            }
            let data: serde_json::Value = serde_json::from_slice(&bytes)
                .map_err(|_| DataError::new(DataErrorCode::PathInvalid))?;
            if let Some(accounts) = data.as_object() {
                for account in accounts.values() {
                    if let Some(path) = account.get("path").and_then(|value| value.as_str()) {
                        roots.push(PathBuf::from(path));
                    }
                }
            }
        }
    }
    for root in roots {
        if inside(existing, &root) || inside(requested, &root) {
            return Err(DataError::new(DataErrorCode::PathInvalid));
        }
        // 只规范化已经确认本地的同步根，避免探测网络共享。
        if let Ok(canonical) = existing_ancestor(&root) {
            if std::fs::symlink_metadata(&root).is_ok() && inside(existing, &canonical) {
                return Err(DataError::new(DataErrorCode::PathInvalid));
            }
        }
    }
    for path in existing.ancestors() {
        let input = wide(path);
        // SAFETY: input 存活至返回，宽字符串 NUL 结尾；仅查询属性。
        let attributes = unsafe { GetFileAttributesW(PCWSTR(input.as_ptr())) };
        if attributes == INVALID_FILE_ATTRIBUTES
            || attributes
                & (FILE_ATTRIBUTE_OFFLINE.0
                    | FILE_ATTRIBUTE_RECALL_ON_OPEN.0
                    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0)
                != 0
        {
            return Err(DataError::new(DataErrorCode::PathInvalid));
        }
    }
    Ok(())
}

fn inside(path: &Path, root: &Path) -> bool {
    let trim = |path: &Path| {
        path.to_string_lossy()
            .trim_start_matches("\\\\?\\")
            .trim_end_matches(['\\', '/'])
            .replace('/', "\\")
    };
    let path = trim(path);
    let root = trim(root);
    path.get(..root.len())
        .is_some_and(|prefix| crate::notes::names::same_name(prefix, &root))
        && (path.len() == root.len() || path.as_bytes().get(root.len()) == Some(&b'\\'))
}

pub(super) fn available(path: &Path) -> Result<u64, DataError> {
    let input = wide(path);
    let mut free = 0;
    // SAFETY: 只读 NUL 结尾路径与有效 u64 输出，不持有指针。
    unsafe { GetDiskFreeSpaceExW(PCWSTR(input.as_ptr()), Some(&mut free), None, None) }.map_err(
        |error| {
            DataError::source(
                DataErrorCode::PathInvalid,
                std::io::Error::from_raw_os_error(error.code().0),
            )
        },
    )?;
    Ok(free)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_sync_roots_match_complete_components_and_extended_paths() {
        assert!(inside(
            Path::new("\\\\?\\C:\\Users\\fake\\OneDrive\\备份"),
            Path::new("c:\\users\\FAKE\\onedrive")
        ));
        assert!(!inside(
            Path::new("C:\\OneDrive-copy"),
            Path::new("C:\\OneDrive")
        ));
    }
}
