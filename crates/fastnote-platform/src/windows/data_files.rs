use std::path::Path;

use windows::core::{w, PCWSTR};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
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

/// 使用系统记事本打开本地纯文本（包括无扩展名的 LICENSE），不经 shell 或 PATH。
pub fn open_text_document(path: &Path) -> bool {
    if !path.is_absolute() || path.to_string_lossy().contains(['\0', '"']) || !path.is_file() {
        return false;
    }
    let mut buffer = [0u16; 260];
    // SAFETY: buffer 是有效且独占的可写缓冲区，绑定会同时传入其长度。
    let len = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if len == 0 || len >= buffer.len() {
        return false;
    }
    use std::os::windows::ffi::OsStringExt;
    let notepad = Path::new(&std::ffi::OsString::from_wide(&buffer[..len])).join("notepad.exe");
    // 记事本是独立的用户可见程序，不等待用户关闭其窗口。
    std::process::Command::new(notepad)
        .arg(path)
        .spawn()
        .is_ok()
}
