//! DATA-01/02/03：原生备份与交换文件/目录选择器，取消与真正失败分开返回。

use std::path::PathBuf;

use windows::core::{w, Interface, HSTRING};
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog,
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOTESTFILECREATE, FOS_OVERWRITEPROMPT,
    FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};

use super::{NativeWindowHandle, PlatformError};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: 仅在本线程 CoInitializeEx 成功后创建，准确配对一次。
        unsafe { CoUninitialize() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_invalid_default_export_names_are_rejected_before_opening_a_native_dialog() {
        for name in ["", "bad\0name.fnzip"] {
            assert!(matches!(
                save_fnzip_file(None, name),
                Err(PlatformError::InvalidPath)
            ));
        }
    }
}

/// 选择本地 `.fnsbackup`；文件内容及路径类型由 store 再次核验。
pub fn pick_backup_file(
    owner: Option<NativeWindowHandle>,
) -> Result<Option<PathBuf>, PlatformError> {
    select(owner, Purpose::BackupFile, None)
}

/// 选择手动备份目标文件夹；不修改应用设置，也不迁移文件。
pub fn pick_backup_directory(
    owner: Option<NativeWindowHandle>,
) -> Result<Option<PathBuf>, PlatformError> {
    select(owner, Purpose::BackupDirectory, None)
}

/// 选择完整 `.fnzip` 数据包；安全路径与实际内容由 store 再次校验。
pub fn pick_fnzip_file(
    owner: Option<NativeWindowHandle>,
) -> Result<Option<PathBuf>, PlatformError> {
    select(owner, Purpose::Import, None)
}

/// 选择导出文件位置；只选择路径，不创建文件，也不覆盖既有目标。
pub fn save_fnzip_file(
    owner: Option<NativeWindowHandle>,
    default_name: &str,
) -> Result<Option<PathBuf>, PlatformError> {
    if default_name.is_empty() || default_name.contains('\0') {
        return Err(PlatformError::InvalidPath);
    }
    select(owner, Purpose::Export, Some(default_name.to_owned()))
}

#[derive(Clone, Copy)]
enum Purpose {
    BackupFile,
    BackupDirectory,
    Import,
    Export,
}

fn select(
    owner: Option<NativeWindowHandle>,
    purpose: Purpose,
    default_name: Option<String>,
) -> Result<Option<PathBuf>, PlatformError> {
    // SAFETY: 初始化当前线程 COM；成功才配对释放，不能改变已存在的其它 apartment。
    let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if initialized == RPC_E_CHANGED_MODE {
        return std::thread::Builder::new()
            .name("fastnote-file-dialog".to_owned())
            .spawn(move || select(owner, purpose, default_name))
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
    let dialog: IFileDialog = if matches!(purpose, Purpose::Export) {
        // SAFETY: 已初始化本线程 STA；接口只在这个同步用户操作中使用。
        let save: IFileSaveDialog =
            unsafe { CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER) }?;
        save.cast()?
    } else {
        // SAFETY: 已初始化本线程 STA；接口只在这个同步用户操作中使用。
        let open: IFileOpenDialog =
            unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }?;
        open.cast()?
    };
    // SAFETY: COM 接口、owner HWND 及所有宽字符串在同步调用期间有效，API 不保存借用。
    unsafe {
        let mut options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST;
        if matches!(purpose, Purpose::BackupDirectory) {
            options |= FOS_PICKFOLDERS;
            dialog.SetTitle(w!("选择手动备份目录"))?;
        } else if matches!(purpose, Purpose::BackupFile) {
            options |= FOS_FILEMUSTEXIST;
            dialog.SetTitle(w!("选择 FastNote 备份"))?;
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: w!("FastNote 备份 (*.fnsbackup)"),
                pszSpec: w!("*.fnsbackup"),
            }])?;
        } else {
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: w!("FastNote 完整数据 (*.fnzip)"),
                pszSpec: w!("*.fnzip"),
            }])?;
            dialog.SetDefaultExtension(w!("fnzip"))?;
            if matches!(purpose, Purpose::Export) {
                options = (options | FOS_NOTESTFILECREATE) & !FOS_OVERWRITEPROMPT;
                dialog.SetTitle(w!("导出 FastNote 完整数据"))?;
                if let Some(name) = &default_name {
                    dialog.SetFileName(&HSTRING::from(name))?;
                }
            } else {
                options |= FOS_FILEMUSTEXIST;
                dialog.SetTitle(w!("选择 FastNote 完整数据包"))?;
            }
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
