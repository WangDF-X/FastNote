//! DATA-01：复制路径失败只影响当前行，不切换数据库状态。

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

use super::NativeWindowHandle;

struct Memory(HGLOBAL);
impl Drop for Memory {
    fn drop(&mut self) {
        // SAFETY: 只有尚未移交剪贴板的本模块分配句柄会进入 Drop。
        unsafe {
            let _ = GlobalFree(Some(self.0));
        }
    }
}
struct Clipboard;
impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: 只有 OpenClipboard 成功才创建守卫，准确配对关闭。
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// 将完整路径复制为 Unicode 文本，返回 false 时 UI 在对应行显示重试。
pub fn copy_path_text(owner: Option<NativeWindowHandle>, text: &str) -> bool {
    if text.contains('\0') {
        return false;
    }
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let Some(size) = wide.len().checked_mul(2) else {
        return false;
    };
    // SAFETY: 用可移动全局内存满足 CF_UNICODETEXT 契约；初始化所有字节再移交所有权。
    unsafe {
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, size) else {
            return false;
        };
        let memory = Memory(memory);
        let destination = GlobalLock(memory.0);
        if destination.is_null() {
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), destination.cast::<u16>(), wide.len());
        let _ = GlobalUnlock(memory.0);
        if OpenClipboard(owner.map(|owner| owner.hwnd())).is_err() {
            return false;
        }
        let _clipboard = Clipboard;
        if EmptyClipboard().is_err() {
            return false;
        }
        // CF_UNICODETEXT = 13；成功后系统拥有 HGLOBAL，应用不再释放。
        if SetClipboardData(13, Some(HANDLE(memory.0 .0))).is_err() {
            return false;
        }
        std::mem::forget(memory);
    }
    true
}
