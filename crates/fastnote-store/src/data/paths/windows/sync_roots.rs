//! Windows 注册的同步根；缺失键视为无注册，无法读取则保守拒绝。

use std::path::PathBuf;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    REG_SZ,
};

use super::{DataError, DataErrorCode};

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: 句柄由本模块 RegOpenKeyExW 成功返回，只关闭一次。
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn open(parent: HKEY, name: &str) -> Result<Option<Key>, DataError> {
    let name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut key = HKEY::default();
    // SAFETY: 只读注册表，输入 NUL 结尾，输出句柄有效。
    let status = unsafe { RegOpenKeyExW(parent, PCWSTR(name.as_ptr()), None, KEY_READ, &mut key) };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(DataError::new(DataErrorCode::PathInvalid));
    }
    Ok(Some(Key(key)))
}

pub(super) fn registered() -> Result<Vec<PathBuf>, DataError> {
    let Some(root) = open(
        HKEY_CURRENT_USER,
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\SyncRootManager",
    )?
    else {
        return Ok(Vec::new());
    };
    let mut roots = Vec::new();
    for index in 0..1024u32 {
        let mut name = [0; 2048];
        let mut length = name.len() as u32;
        // SAFETY: 输出数组与长度指针有效，读取枚举索引，不改注册表。
        let status = unsafe {
            RegEnumKeyExW(
                root.0,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &mut length,
                None,
                None,
                None,
                None,
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            return Ok(roots);
        }
        if status != ERROR_SUCCESS {
            return Err(DataError::new(DataErrorCode::PathInvalid));
        }
        let provider = String::from_utf16(&name[..length as usize])
            .map_err(|_| DataError::new(DataErrorCode::PathInvalid))?;
        let Some(key) = open(root.0, &format!("{provider}\\UserSyncRoots"))? else {
            continue;
        };
        for value_index in 0..1024u32 {
            let mut name = [0; 2048];
            let mut length = name.len() as u32;
            let mut bytes = [0u8; 65536];
            let mut size = bytes.len() as u32;
            let mut kind = 0;
            // SAFETY: 缓冲区及容量有效，只读取同步根的路径值。
            let status = unsafe {
                RegEnumValueW(
                    key.0,
                    value_index,
                    Some(PWSTR(name.as_mut_ptr())),
                    &mut length,
                    None,
                    Some(&mut kind),
                    Some(bytes.as_mut_ptr()),
                    Some(&mut size),
                )
            };
            if status == ERROR_NO_MORE_ITEMS {
                break;
            }
            if status != ERROR_SUCCESS || kind != REG_SZ.0 || !size.is_multiple_of(2) {
                return Err(DataError::new(DataErrorCode::PathInvalid));
            }
            let wide: Vec<u16> = bytes[..size as usize]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .take_while(|value| *value != 0)
                .collect();
            let path = String::from_utf16(&wide)
                .map_err(|_| DataError::new(DataErrorCode::PathInvalid))?;
            roots.push(PathBuf::from(path));
            if value_index == 1023 {
                return Err(DataError::new(DataErrorCode::PathInvalid));
            }
        }
    }
    Err(DataError::new(DataErrorCode::PathInvalid))
}
