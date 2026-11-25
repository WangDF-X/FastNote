use windows::Win32::Foundation::{
    CloseHandle, ERROR_INVALID_PARAMETER, ERROR_TIMEOUT, WAIT_FAILED, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};

use super::PlatformError;

mod readiness;
pub use readiness::RestoreReadiness;

/// 恢复重启的子进程在打开 SQLite 前有界等待旧进程退出，不查询或模拟 UI。
pub fn wait_for_parent_exit(pid: u32) -> Result<(), PlatformError> {
    wait_parent(pid, None)
}

/// 先确认子进程已取得父进程等待权限，再等待旧进程退出；整个过程不打开数据库。
pub fn wait_for_restore_parent(pid: u32, readiness: &str) -> Result<(), PlatformError> {
    wait_parent(pid, Some(readiness))
}

fn wait_parent(pid: u32, readiness: Option<&str>) -> Result<(), PlatformError> {
    if pid == 0 || pid == std::process::id() {
        return Err(PlatformError::Native(windows::core::Error::from_hresult(
            windows::core::HRESULT(0x80070057u32 as i32),
        )));
    }
    // SAFETY: 只申请同步等待权限，不继承句柄，不读写其它进程内存。
    let process = match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
        Ok(process) => process,
        Err(error)
            if error.code().0
                == windows::core::HRESULT::from_win32(ERROR_INVALID_PARAMETER.0).0 =>
        {
            if let Some(readiness) = readiness {
                readiness::signal(readiness)?;
            }
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    };
    if let Some(readiness) = readiness {
        if let Err(error) = readiness::signal(readiness) {
            // SAFETY: process 来自本次成功的 OpenProcess，失败路径关闭一次。
            unsafe {
                let _ = CloseHandle(process);
            }
            return Err(error);
        }
    }
    // SAFETY: 有效同步进程句柄，最多等待 30 秒，随后无论结果都关闭一次。
    let result = unsafe {
        let status = WaitForSingleObject(process, 30_000);
        let result = if status == WAIT_OBJECT_0 {
            Ok(())
        } else if status == WAIT_FAILED {
            Err(windows::core::Error::from_thread())
        } else {
            Err(windows::core::Error::from_hresult(
                windows::core::HRESULT::from_win32(ERROR_TIMEOUT.0),
            ))
        };
        let _ = CloseHandle(process);
        result
    };
    result.map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parent_wait_rejects_zero_and_self_before_requesting_a_process_handle() {
        for pid in [0, std::process::id()] {
            assert_eq!(
                wait_for_parent_exit(pid).unwrap_err().native_code(),
                windows::core::HRESULT::from_win32(ERROR_INVALID_PARAMETER.0).0
            );
        }
    }
}
