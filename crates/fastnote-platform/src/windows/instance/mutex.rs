//! 命名互斥量与进程存活判断；内核对象在进程退出时自动释放，锁文件残留不会阻塞启动。

use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_INVALID_PARAMETER, FILETIME, HANDLE,
    WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, GetProcessTimes, OpenProcess, ReleaseMutex,
    WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};

use crate::windows::PlatformError;

/// ARCH-06 §8：会话内唯一的实例互斥量名称；数据目录按用户隔离，不跨会话共享。
const NAME: &str = "Local\\FastNote-SingleInstance";

/// 等待互斥量的结果。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Ownership {
    /// 本进程拥有互斥量（含接管已放弃的互斥量）。
    Acquired,
    /// 另一个存活进程仍持有互斥量。
    Held,
}

/// 锁文件记录的进程是否仍是写入时的那个进程。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Liveness {
    /// 进程已不存在。
    NotRunning,
    /// 同一进程仍在运行。
    Running,
    /// PID 已被其它进程重用，不能视为原实例。
    Reused,
}

/// 进程创建时间（100ns，自 1601 起）；用于识别 PID 重用。
pub(super) fn current_start_time() -> Option<u64> {
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: GetCurrentProcess 返回无需关闭的伪句柄；四个输出指针均指向本函数栈上的有效 FILETIME。
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    }
    .ok()?;
    Some(filetime_value(creation))
}

/// 判断锁文件记录的进程状态；无法确认时保守视为仍在运行。
pub(super) fn liveness(pid: u32, started: u64) -> Liveness {
    if pid == 0 || pid == std::process::id() {
        return Liveness::Reused;
    }
    // SAFETY: 只申请查询与同步权限，不继承句柄，不读写其它进程内存。
    let process = match unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            false,
            pid,
        )
    } {
        Ok(process) => process,
        Err(error)
            if error.code().0
                == windows::core::HRESULT::from_win32(ERROR_INVALID_PARAMETER.0).0 =>
        {
            return Liveness::NotRunning;
        }
        // 权限不足时不能判定进程已退出，避免误判后接管仍在运行的实例。
        Err(_) => return Liveness::Running,
    };
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: process 来自本次成功的 OpenProcess；四个输出指针均指向本函数栈上的有效 FILETIME。
    let times = unsafe {
        let times = GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user);
        let status = WaitForSingleObject(process, 0);
        let _ = CloseHandle(process);
        (times, status)
    };
    match times {
        (Ok(()), status) => {
            if filetime_value(creation) != started {
                Liveness::Reused
            } else if status == WAIT_TIMEOUT {
                Liveness::Running
            } else {
                Liveness::NotRunning
            }
        }
        // 查询失败时不猜测进程状态。
        (Err(_), _) => Liveness::Running,
    }
}

fn filetime_value(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

/// 单实例互斥量；Drop 释放拥有权并关闭句柄。
pub(super) struct InstanceMutex {
    handle: HANDLE,
    owned: bool,
}

impl InstanceMutex {
    /// 打开或创建互斥量；已存在时仍返回可用句柄，由 `acquire` 判定拥有权。
    pub(super) fn open() -> Result<Self, PlatformError> {
        let name: Vec<u16> = NAME.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: 名称以 NUL 结尾并在调用期间保持有效；不继承句柄，不指定初始拥有者。
        let handle = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }?;
        // SAFETY: 读取线程最近一次错误码，不涉及其它状态。
        let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        tracing::debug!(existed, "instance mutex opened");
        Ok(Self {
            handle,
            owned: false,
        })
    }

    /// 等待互斥量；`timeout_ms == 0` 为立即判定，已放弃的互斥量视为可接管。
    pub(super) fn acquire(&mut self, timeout_ms: u32) -> Result<Ownership, PlatformError> {
        // SAFETY: handle 来自本结构成功的 CreateMutexW，在本调用期间不会被关闭。
        let status = unsafe { WaitForSingleObject(self.handle, timeout_ms) };
        match status {
            WAIT_OBJECT_0 | WAIT_ABANDONED => {
                self.owned = true;
                Ok(Ownership::Acquired)
            }
            WAIT_TIMEOUT => Ok(Ownership::Held),
            _ => Err(windows::core::Error::from_thread().into()),
        }
    }
}

impl Drop for InstanceMutex {
    fn drop(&mut self) {
        // SAFETY: handle 由本结构独占；先释放拥有的互斥量再关闭句柄，各执行一次。
        unsafe {
            if self.owned {
                let _ = ReleaseMutex(self.handle);
            }
            let _ = CloseHandle(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 命名互斥量的所有权场景由 instance/mod.rs 串行覆盖，这里只测不触碰命名对象的纯逻辑。
    #[test]
    fn test_own_process_and_zero_pid_are_never_treated_as_a_foreign_lock_owner() {
        let started = current_start_time().expect("process start time");
        assert_eq!(liveness(std::process::id(), started), Liveness::Reused);
        assert_eq!(liveness(0, started), Liveness::Reused);
    }

    #[test]
    fn test_filetime_value_keeps_the_high_word_order() {
        let time = FILETIME {
            dwLowDateTime: 0x0000_0001,
            dwHighDateTime: 0x0000_0002,
        };
        assert_eq!(filetime_value(time), 0x0000_0002_0000_0001);
    }
}
