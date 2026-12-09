//! ARCH-06 §7 / SET-02 §3.6：HKCU Run 开机启动注册、状态查询与升级修复。
//!
//! 只写当前用户的 Run 键，值固定为「当前可执行文件 + --hidden」；每次写入后都读回校验，
//! 失败时恢复原值。便携/未安装运行（不在用户程序目录下）不提供自启。

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use ::windows::core::{HRESULT, PCWSTR};
use ::windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use ::windows::Win32::System::Com::CoTaskMemFree;
use ::windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
};
use ::windows::Win32::UI::Shell::{
    FOLDERID_UserProgramFiles, SHGetKnownFolderPath, KF_FLAG_DEFAULT,
};

use super::PlatformError;

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "FastNote";
const INSTALL_DIRECTORY: &str = "FastNote";

/// 系统 Run 项相对当前可执行文件的状态。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AutostartStatus {
    /// 系统项不存在。
    Disabled,
    /// 系统项存在且命令与当前可执行文件一致。
    Enabled,
    /// 系统项存在但命令指向其它路径（升级/移动后需要修复）。
    Mismatched,
}

/// 启动时的一次性修复结果。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RepairOutcome {
    /// 无需修复。
    NoChange,
    /// 已改写为当前可执行文件。
    Repaired,
    /// 改写失败，已删除失效项；有效状态为关闭。
    Removed,
}

/// 便携/未安装运行不提供自启：可执行文件必须位于用户程序目录下的 FastNote。
pub fn autostart_available() -> bool {
    let Ok(executable) = std::env::current_exe() else {
        return false;
    };
    let Ok(install) = install_directory() else {
        return false;
    };
    let Some(parent) = executable.parent() else {
        return false;
    };
    same_directory(parent, &install)
}

/// 查询系统实际自启状态；不读取也不修改数据库。
pub fn autostart_status() -> Result<AutostartStatus, PlatformError> {
    status_for(VALUE_NAME)
}

/// 当前 Run 项命令原文；`None` 表示未注册。仅用于失败回滚与状态诊断。
pub fn autostart_command() -> Result<Option<String>, PlatformError> {
    read_value(VALUE_NAME)
}

/// 恢复调用前的命令原文；`None` 表示删除。
pub fn restore_autostart(previous: Option<&str>) -> Result<(), PlatformError> {
    restore_value(VALUE_NAME, previous)
}

/// 注册或注销自启；写入后读回校验，失败时尽量恢复原值。
pub fn set_autostart(enabled: bool) -> Result<(), PlatformError> {
    set_for(VALUE_NAME, enabled)
}

/// 升级或安装路径变化后的一次性修复；修复失败会移除失效项。
pub fn repair_autostart() -> Result<RepairOutcome, PlatformError> {
    repair_for(VALUE_NAME)
}

fn expected_command() -> Result<String, PlatformError> {
    let executable = std::env::current_exe()?;
    Ok(format!("\"{}\" --hidden", executable.display()))
}

fn status_for(name: &str) -> Result<AutostartStatus, PlatformError> {
    let Some(stored) = read_value(name)? else {
        return Ok(AutostartStatus::Disabled);
    };
    if stored == expected_command()? {
        Ok(AutostartStatus::Enabled)
    } else {
        Ok(AutostartStatus::Mismatched)
    }
}

fn set_for(name: &str, enabled: bool) -> Result<(), PlatformError> {
    let previous = read_value(name)?;
    if enabled {
        let expected = expected_command()?;
        if write_value(name, &expected).is_err() {
            restore_value(name, previous.as_deref())?;
            return Err(PlatformError::AutostartVerify);
        }
        if read_value(name)?.as_deref() == Some(expected.as_str()) {
            return Ok(());
        }
        restore_value(name, previous.as_deref())?;
        return Err(PlatformError::AutostartVerify);
    }
    delete_value(name)?;
    if read_value(name)?.is_none() {
        return Ok(());
    }
    restore_value(name, previous.as_deref())?;
    Err(PlatformError::AutostartVerify)
}

fn repair_for(name: &str) -> Result<RepairOutcome, PlatformError> {
    if status_for(name)? != AutostartStatus::Mismatched {
        return Ok(RepairOutcome::NoChange);
    }
    let expected = expected_command()?;
    if write_value(name, &expected).is_ok()
        && read_value(name)?.as_deref() == Some(expected.as_str())
    {
        return Ok(RepairOutcome::Repaired);
    }
    // 无法修复时删除已知失效项，避免每次登录运行错误命令。
    let _ = delete_value(name);
    Ok(RepairOutcome::Removed)
}

fn restore_value(name: &str, previous: Option<&str>) -> Result<(), PlatformError> {
    match previous {
        Some(value) => write_value(name, value),
        None => delete_value(name),
    }
}

fn read_value(name: &str) -> Result<Option<String>, PlatformError> {
    let key = wide(RUN_KEY);
    let value = wide(name);
    let mut size = 0_u32;
    // SAFETY: 先只查询字符串字节数；键、值名以 NUL 结尾且在本调用期间有效。
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    check(status)?;
    // 注册表字符串以 UTF-16 NUL 结尾；额外预留一个单元，避免尺寸变化时越界。
    let mut buffer = vec![0_u16; (size as usize).div_ceil(2) + 1];
    let mut read_size = (buffer.len() * 2) as u32;
    // SAFETY: buffer 容量按上一次查询的字节数分配，并多留一个单元；只写入该缓冲区。
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut read_size),
        )
    };
    check(status)?;
    let length = (read_size as usize / 2).saturating_sub(1).min(buffer.len());
    Ok(Some(String::from_utf16_lossy(&buffer[..length])))
}

fn write_value(name: &str, value: &str) -> Result<(), PlatformError> {
    let key = wide(RUN_KEY);
    let value_name = wide(name);
    let data: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: data 以 NUL 结尾并在调用期间保持有效；REG_SZ 长度按字节计。
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(value_name.as_ptr()),
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            (data.len() * 2) as u32,
        )
    };
    check(status)
}

fn delete_value(name: &str) -> Result<(), PlatformError> {
    let key = wide(RUN_KEY);
    let value = wide(name);
    // SAFETY: 键与值名以 NUL 结尾且在本调用期间有效；只删除指定值。
    let status = unsafe {
        RegDeleteKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(value.as_ptr()),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    check(status)
}

fn check(status: WIN32_ERROR) -> Result<(), PlatformError> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(PlatformError::Native(::windows::core::Error::from_hresult(
            HRESULT::from_win32(status.0),
        )))
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn install_directory() -> Result<PathBuf, PlatformError> {
    // SAFETY: 固定 Known Folder ID，不传访问令牌；返回的字符串由 CoTaskMem 分配。
    let path = unsafe { SHGetKnownFolderPath(&FOLDERID_UserProgramFiles, KF_FLAG_DEFAULT, None)? };
    // SAFETY: PWSTR 由 SHGetKnownFolderPath 返回，读取后立即释放一次。
    let text = unsafe { path.to_string() };
    // SAFETY: 指针来自 SHGetKnownFolderPath，按 API 约定用 CoTaskMemFree 释放一次。
    unsafe { CoTaskMemFree(Some(path.0 as *const c_void)) };
    Ok(PathBuf::from(text.map_err(|_| PlatformError::InvalidPath)?).join(INSTALL_DIRECTORY))
}

fn same_directory(left: &Path, right: &Path) -> bool {
    let normalize = |path: &Path| {
        path.canonicalize()
            .unwrap_or_else(|_| path.to_path_buf())
            .to_string_lossy()
            .into_owned()
    };
    normalize(left).eq_ignore_ascii_case(&normalize(right))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn unique_name(label: &str) -> String {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        format!(
            "FastNote-Test-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )
    }

    #[test]
    fn test_directory_comparison_is_case_insensitive_and_rejects_other_paths() {
        assert!(same_directory(
            Path::new("C:\\Users\\Example\\Programs\\FastNote"),
            Path::new("c:\\users\\example\\programs\\fastnote")
        ));
        assert!(!same_directory(
            Path::new("C:\\Users\\Example\\Programs\\FastNote"),
            Path::new("C:\\Users\\Example\\Programs\\FastNote-dev")
        ));
    }

    #[test]
    fn test_expected_command_quotes_the_executable_and_appends_hidden() {
        let command = expected_command().expect("current executable");
        assert!(
            command.starts_with('"') && command.ends_with("\" --hidden"),
            "{command}"
        );
        assert!(command.contains("fastnote"), "{command}");
    }

    #[test]
    fn test_registry_round_trip_reports_disabled_enabled_and_mismatch() {
        let name = unique_name("round-trip");
        assert_eq!(status_for(&name).unwrap(), AutostartStatus::Disabled);
        let expected = expected_command().unwrap();
        write_value(&name, &expected).unwrap();
        assert_eq!(status_for(&name).unwrap(), AutostartStatus::Enabled);
        write_value(&name, "\"C:\\stale\\FastNote.exe\" --hidden").unwrap();
        assert_eq!(status_for(&name).unwrap(), AutostartStatus::Mismatched);
        delete_value(&name).unwrap();
        assert_eq!(status_for(&name).unwrap(), AutostartStatus::Disabled);
        // 删除不存在项是幂等的。
        delete_value(&name).unwrap();
    }

    #[test]
    fn test_set_and_repair_verify_the_stored_command() {
        let name = unique_name("set");
        set_for(&name, true).unwrap();
        assert_eq!(status_for(&name).unwrap(), AutostartStatus::Enabled);
        assert_eq!(repair_for(&name).unwrap(), RepairOutcome::NoChange);

        write_value(&name, "\"C:\\stale\\FastNote.exe\" --hidden").unwrap();
        assert_eq!(repair_for(&name).unwrap(), RepairOutcome::Repaired);
        assert_eq!(status_for(&name).unwrap(), AutostartStatus::Enabled);

        set_for(&name, false).unwrap();
        assert_eq!(status_for(&name).unwrap(), AutostartStatus::Disabled);
        assert_eq!(repair_for(&name).unwrap(), RepairOutcome::NoChange);
        delete_value(&name).unwrap();
    }

    #[test]
    fn test_restore_value_returns_to_the_exact_previous_command_or_absence() {
        let name = unique_name("restore");
        write_value(&name, "\"C:\\old\\FastNote.exe\" --hidden").unwrap();
        restore_value(&name, Some("\"C:\\new\\FastNote.exe\" --hidden")).unwrap();
        assert_eq!(
            read_value(&name).unwrap().as_deref(),
            Some("\"C:\\new\\FastNote.exe\" --hidden")
        );
        restore_value(&name, None).unwrap();
        assert_eq!(read_value(&name).unwrap(), None);
        delete_value(&name).unwrap();
    }

    #[test]
    fn test_reading_a_non_string_value_is_an_error_not_a_guess() {
        let name = unique_name("wrong-type");
        let key = wide(RUN_KEY);
        let value = wide(&name);
        let data = 1_u32;
        // SAFETY: 写入一个 REG_DWORD 到唯一测试值名，用于确认类型校验。
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                PCWSTR(value.as_ptr()),
                ::windows::Win32::System::Registry::REG_DWORD.0,
                Some(std::ptr::from_ref(&data).cast()),
                std::mem::size_of::<u32>() as u32,
            )
        };
        assert_eq!(status, ERROR_SUCCESS);
        assert!(read_value(&name).is_err());
        delete_value(&name).unwrap();
    }
}
