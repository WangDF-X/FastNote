//! DATA-01/02：原生备份文件/目录选择器，取消与真正失败分开返回。

use std::path::PathBuf;

use windows::core::w;
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST,
    FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};

use super::{NativeWindowHandle, PlatformError};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: 仅在本线程 CoInitializeEx 成功后创建，准确配对一次。
        unsafe { CoUninitialize() };
    }
}

/// 选择本地 `.fnsbackup`；文件内容及路径类型由 store 再次核验。
pub fn pick_backup_file(
    owner: Option<NativeWindowHandle>,
) -> Result<Option<PathBuf>, PlatformError> {
    select(owner, false)
}

/// 选择手动备份目标文件夹；不修改应用设置，也不迁移文件。
pub fn pick_backup_directory(
    owner: Option<NativeWindowHandle>,
) -> Result<Option<PathBuf>, PlatformError> {
    select(owner, true)
}

fn select(
    owner: Option<NativeWindowHandle>,
    folder: bool,
) -> Result<Option<PathBuf>, PlatformError> {
    // SAFETY: 初始化当前线程 COM；成功才配对释放，不能改变已存在的其它 apartment。
    let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if initialized == RPC_E_CHANGED_MODE {
        return std::thread::Builder::new()
            .name("fastnote-file-dialog".to_owned())
            .spawn(move || select(owner, folder))
            .map_err(|_| {
                PlatformError::Native(windows::core::Error::from_hresult(windows::core::HRESULT(
                    0x80004005u32 as i32,
                )))
            })?
            .join()
            .map_err(|_| {
                PlatformError::Native(windows::core::Error::from_hresult(windows::core::HRESULT(
                    0x80004005u32 as i32,
                )))
            })?;
    }
    initialized.ok()?;
    let _apartment = Apartment;
    // SAFETY: 当前线程已是 STA，对象只在本次同步选择器调用中使用。
    let dialog: IFileOpenDialog =
        unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }?;
    // SAFETY: COM 接口及 owner HWND 在同步调用期间有效；所有字符串为静态 NUL 结尾宽字符串。
    unsafe {
        let mut options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST;
        if folder {
            options |= FOS_PICKFOLDERS;
            dialog.SetTitle(w!("选择手动备份目录"))?;
        } else {
            options |= FOS_FILEMUSTEXIST;
            dialog.SetTitle(w!("选择 FastNote 备份"))?;
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: w!("FastNote 备份 (*.fnsbackup)"),
                pszSpec: w!("*.fnsbackup"),
            }])?;
        }
        dialog.SetOptions(options)?;
        match dialog.Show(owner.map(|handle| handle.hwnd())) {
            Ok(()) => {}
            Err(error) if error.code().0 == 0x800704C7u32 as i32 => return Ok(None),
            Err(error) => return Err(error.into()),
        }
        let item = dialog.GetResult()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_string();
        CoTaskMemFree(Some(name.0 as *const _));
        Ok(Some(PathBuf::from(
            path.map_err(|_| PlatformError::InvalidPath)?,
        )))
    }
}
