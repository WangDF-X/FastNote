//! SET-03：关于页只打开本机资源，不接入更新网络或安装流程。

use std::path::{Path, PathBuf};

use fastnote_platform::{open_data_directory, open_text_document};
use fastnote_ui::ToastKind;

use crate::logging::log_directory;
use crate::update_version::Version;

use super::Runtime;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const _: () = assert!(
    Version::parse(VERSION).is_some(),
    "SET-04: invalid MSI version"
);

const PROJECT_LICENSE: &str = "LICENSE";
const THIRD_PARTY_LICENSES: &str = "THIRD-PARTY-LICENSES.txt";

fn is_local_file(path: &Path) -> bool {
    fastnote_store::data::validate_local_path(path).is_ok() && path.is_file()
}

fn distributed_file(name: &str) -> Option<PathBuf> {
    let path = std::env::current_exe().ok()?.parent()?.join(name);
    is_local_file(&path).then_some(path)
}

fn project_license() -> Option<PathBuf> {
    distributed_file(PROJECT_LICENSE).or_else(|| {
        // cargo run 使用源码树中的许可证；发布版只认随程序分发的文件。
        #[cfg(debug_assertions)]
        {
            let path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../LICENSE"));
            let path = path.canonicalize().ok()?;
            is_local_file(&path).then_some(path)
        }
        #[cfg(not(debug_assertions))]
        None
    })
}

impl Runtime {
    pub(super) fn paint_about(&self) {
        let _ = self.with_ui(|ui| {
            let window = ui.shell.component();
            window.set_about_version(VERSION.into());
            window.set_about_build(option_env!("FASTNOTE_BUILD_ID").unwrap_or("").trim().into());
            window.set_about_license(env!("CARGO_PKG_LICENSE").into());
            window
                .set_about_third_party_available(distributed_file(THIRD_PARTY_LICENSES).is_some());
        });
    }

    pub(super) fn handle_about_action(&self, action: &str) -> bool {
        let error = match action {
            "about:license" => "无法打开许可证，请检查本地许可证文件后重试。",
            "about:third-party" => "无法打开第三方开源许可清单。",
            "about:logs" => "无法打开日志文件夹，请检查目录是否存在及访问权限。",
            _ => return false,
        };
        let view = self.controller.borrow().shell_view();
        if view.page_label != "设置"
            || view.settings_section != "about"
            || !self.ready.get()
            || self.dialog_blocked()
        {
            return true;
        }

        let opened = match action {
            "about:license" => project_license().is_some_and(|path| open_text_document(&path)),
            "about:third-party" => {
                let opened = distributed_file(THIRD_PARTY_LICENSES)
                    .is_some_and(|path| open_text_document(&path));
                self.paint_about();
                opened
            }
            "about:logs" => log_directory().is_some_and(|path| {
                fastnote_store::data::validate_local_path(&path).is_ok()
                    && open_data_directory(&path)
            }),
            _ => false,
        };
        if !opened {
            self.notice(ToastKind::Error, error);
        }
        true
    }
}
