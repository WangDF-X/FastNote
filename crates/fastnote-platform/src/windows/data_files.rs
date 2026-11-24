use std::path::Path;

use windows::core::{w, PCWSTR};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// 只打开用户主动选择的本地文件夹，不解释 shell 命令或数据库路径。
pub fn open_data_directory(path: &Path) -> bool {
    if !path.is_absolute() || !path.is_dir() || path.to_string_lossy().contains('\0') {
        return false;
    }
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: path 的宽字符串 NUL 结尾，调用期间有效；参数和工作目录均为空，不执行拼接命令。
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    result.0 as isize > 32
}
