use std::os::windows::io::AsRawHandle;
use std::process::Child;

use windows::core::{Error, HRESULT, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_PROCESS_ABORTED, ERROR_TIMEOUT, HANDLE, WAIT_FAILED, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
use windows::Win32::System::Com::CoCreateGuid;
use windows::Win32::System::Threading::{
    CreateEventW, OpenEventW, SetEvent, WaitForMultipleObjects, EVENT_MODIFY_STATE,
};

use crate::windows::PlatformError;

const PREFIX: &str = "Local\\FastNote-Restart-";

/// 本机、当前用户权限的重启就绪事件；只确认新进程进入开库前的受控等待点。
pub struct RestoreReadiness {
    handle: HANDLE,
    name: String,
}

impl RestoreReadiness {
    /// 使用原生随机 GUID 创建一次性事件，不在磁盘生成标记文件。
    pub fn new() -> Result<Self, PlatformError> {
        // SAFETY: CoCreateGuid 无输入指针，不依赖已初始化的 COM apartment。
        let guid = unsafe { CoCreateGuid() }?;
        let name = format!("{PREFIX}{:032x}", guid.to_u128());
        let wide: Vec<_> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: 名称是本模块生成的 NUL 结尾字符串；默认当前账户 DACL，不继承句柄。
        let handle = unsafe { CreateEventW(None, true, false, PCWSTR(wide.as_ptr())) }?;
        Ok(Self { handle, name })
    }

    /// 传给恢复子进程的事件名；不是文件路径，也不是业务配置。
    pub fn name(&self) -> &str {
        &self.name
    }

    /// 最多等待 5 秒；子进程先退出、无法就绪或超时，都不退出旧进程。
    pub fn wait_for_child(&self, child: &Child) -> Result<(), PlatformError> {
        self.wait(HANDLE(child.as_raw_handle()), 5000)
    }

    fn wait(&self, child: HANDLE, timeout: u32) -> Result<(), PlatformError> {
        // SAFETY: 输入数组在等待期间有效；借用句柄由系统校验，API 不保留数组指针。
        match unsafe { WaitForMultipleObjects(&[self.handle, child], false, timeout) } {
            WAIT_OBJECT_0 => Ok(()),
            WAIT_FAILED => Err(Error::from_thread().into()),
            WAIT_TIMEOUT => Err(Error::from_hresult(HRESULT::from_win32(ERROR_TIMEOUT.0)).into()),
            _ => Err(Error::from_hresult(HRESULT::from_win32(ERROR_PROCESS_ABORTED.0)).into()),
        }
    }
}

impl Drop for RestoreReadiness {
    fn drop(&mut self) {
        // SAFETY: handle 来自本对象一次成功的 CreateEventW，只关闭一次。
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

fn valid_name(name: &str) -> bool {
    name.strip_prefix(PREFIX).is_some_and(|suffix| {
        suffix.len() == 32 && suffix.bytes().all(|byte| byte.is_ascii_hexdigit())
    })
}

pub(super) fn signal(name: &str) -> Result<(), PlatformError> {
    if !valid_name(name) {
        return Err(PlatformError::Native(Error::from_hresult(HRESULT(
            0x80070057u32 as i32,
        ))));
    }
    let name: Vec<_> = name.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: 已验证的本机事件名，申请最小设置权限；名称 NUL 结尾、不继承句柄。
    let event = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(name.as_ptr())) }?;
    // SAFETY: event 是本次获得的有效事件句柄，设置后无论成功与否都关闭一次。
    let result = unsafe {
        let result = SetEvent(event);
        let _ = CloseHandle(event);
        result
    };
    result.map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use windows::Win32::Foundation::ERROR_INVALID_HANDLE;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};

    use super::*;

    struct Process(HANDLE);

    impl Drop for Process {
        fn drop(&mut self) {
            // SAFETY: 测试自身 OpenProcess 返回的真实句柄，仅关闭一次。
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    #[test]
    fn test_local_readiness_is_explicit_and_does_not_succeed_before_signal() {
        let readiness = RestoreReadiness::new().unwrap();
        assert!(valid_name(readiness.name()));
        // SAFETY: 仅申请当前测试进程的同步权限；多对象等待不接受 GetCurrentProcess 伪句柄。
        let current = Process(
            unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, std::process::id()) }.unwrap(),
        );
        assert_eq!(
            readiness.wait(current.0, 0).unwrap_err().native_code(),
            HRESULT::from_win32(ERROR_TIMEOUT.0).0
        );
        signal(readiness.name()).unwrap();
        readiness.wait(current.0, 0).unwrap();
    }

    #[test]
    fn test_invalid_wait_handle_preserves_native_failure_instead_of_claiming_timeout() {
        let readiness = RestoreReadiness::new().unwrap();
        assert_eq!(
            readiness
                .wait(HANDLE::default(), 0)
                .unwrap_err()
                .native_code(),
            HRESULT::from_win32(ERROR_INVALID_HANDLE.0).0
        );
    }

    #[test]
    fn test_child_exit_wait_signal_without_readiness_reports_aborted_not_timeout() {
        let readiness = RestoreReadiness::new().unwrap();
        let child_wait_target = RestoreReadiness::new().unwrap();
        // 用本机等待对象覆盖子进程先退出分支，不启动程序、不操作窗口。
        signal(child_wait_target.name()).unwrap();
        assert_eq!(
            readiness
                .wait(child_wait_target.handle, 0)
                .unwrap_err()
                .native_code(),
            HRESULT::from_win32(ERROR_PROCESS_ABORTED.0).0
        );
    }

    #[test]
    fn test_readiness_names_cannot_address_an_arbitrary_or_remote_event() {
        for name in [
            "Global\\other",
            "Local\\other",
            "Local\\FastNote-Restart-",
            "\\\\fake.invalid\\event",
        ] {
            assert!(!valid_name(name));
            assert!(signal(name).is_err());
        }
    }
}
