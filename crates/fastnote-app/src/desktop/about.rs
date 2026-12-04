//! SET-03：关于页只读取本机资源；更新区当前使用明确标注的演示状态。

use std::io::Read;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use fastnote_platform::{copy_path_text, open_data_directory, open_web_link};
use fastnote_ui::ToastKind;
use slint::TimerMode;

use crate::logging::log_directory;
use crate::update_version::Version;

use super::about_update::Phase;
use super::Runtime;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const _: () = assert!(
    Version::parse(VERSION).is_some(),
    "SET-04: invalid MSI version"
);

const PROJECT_LICENSE: &str = "LICENSE";
const MAX_LICENSE_BYTES: u64 = 512 * 1024;
/// 介绍主页尚未上线，先指向预留的 GitHub Pages 地址。
const HOMEPAGE: &str = "https://wangdf-x.github.io/FastNote/";
const REPOSITORY: &str = "https://github.com/WangDF-X/FastNote";
const RELEASES: &str = "https://github.com/WangDF-X/FastNote/releases";
const AUTHOR: &str = "https://github.com/WangDF-X";

fn is_local_file(path: &Path) -> bool {
    fastnote_store::data::validate_local_path(path).is_ok() && path.is_file()
}

fn project_license() -> Option<PathBuf> {
    let path = std::env::current_exe()
        .ok()?
        .parent()?
        .join(PROJECT_LICENSE);
    if is_local_file(&path) {
        return Some(path);
    }
    // cargo run 使用源码树中的许可证；发布版只认随程序分发的文件。
    #[cfg(debug_assertions)]
    {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../LICENSE"))
            .canonicalize()
            .ok()
            .filter(|path| is_local_file(path))
    }
    #[cfg(not(debug_assertions))]
    {
        None
    }
}

/// 只读取 UTF-8 且有大小上限的许可证正文，避免把异常文件整个载入内存。
fn read_license_text(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_LICENSE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_LICENSE_BYTES {
        return None;
    }
    String::from_utf8(bytes).ok()
}

impl Runtime {
    pub(super) fn paint_about(&self) {
        let update = self.about_update.borrow().view();
        let _ = self.with_ui(|ui| {
            let window = ui.shell.component();
            window.set_about_version(VERSION.into());
            window.set_about_build(option_env!("FASTNOTE_BUILD_ID").unwrap_or("").trim().into());
            window.set_about_license(env!("CARGO_PKG_LICENSE").into());
            window.set_about_update(update);
        });
    }

    fn show_license(&self, text: String) {
        let _ = self.with_ui(|ui| {
            let window = ui.shell.component();
            window.set_about_license_text(text.into());
            window.set_about_license_open(true);
        });
    }

    fn close_license(&self) {
        let _ = self.with_ui(|ui| ui.shell.component().set_about_license_open(false));
    }

    fn about_visible(&self) -> bool {
        let view = self.controller.borrow().shell_view();
        view.page_label == "设置" && view.settings_section == "about"
    }

    fn copy_license(&self) {
        let text = self
            .with_ui(|ui| ui.shell.component().get_about_license_text().to_string())
            .unwrap_or_default();
        if text.is_empty() {
            self.notice(ToastKind::Error, "许可证内容尚未读取，无法复制。");
            return;
        }
        if copy_path_text(self.main_native.get(), &text) {
            self.notice(ToastKind::Info, "已复制许可证内容");
        } else {
            self.notice(ToastKind::Error, "复制失败，请重试。");
        }
    }

    fn copy_version_info(&self) {
        let build = option_env!("FASTNOTE_BUILD_ID").unwrap_or("").trim();
        let text = if build.is_empty() {
            format!("FastNote v{VERSION} (Windows x64) | Rust · Slint · SQLite")
        } else {
            format!("FastNote v{VERSION} (build {build}, Windows x64) | Rust · Slint · SQLite")
        };
        if copy_path_text(self.main_native.get(), &text) {
            self.notice(ToastKind::Info, "已复制版本与环境信息");
        } else {
            self.notice(ToastKind::Error, "复制失败，请重试。");
        }
    }

    fn start_update_check(self: &Rc<Self>) {
        if !self.about_update.borrow_mut().start_check() {
            return;
        }
        self.paint_about();
        let weak = Rc::downgrade(self);
        self.about_check_timer.start(
            TimerMode::SingleShot,
            Duration::from_millis(900),
            move || {
                let Some(runtime) = weak.upgrade() else {
                    return;
                };
                runtime.about_check_timer.stop();
                let phase = runtime.about_update.borrow_mut().finish_check();
                runtime.paint_about();
                if !runtime.about_visible() {
                    return;
                }
                match phase {
                    Phase::Available => {
                        runtime.notice(ToastKind::Info, "演示：检测到新版本 v0.2.0");
                    }
                    Phase::Latest => {
                        runtime.notice(
                            ToastKind::Info,
                            format!("演示：当前已是最新版本 v{VERSION}"),
                        );
                    }
                    Phase::Failed => {
                        runtime.notice(ToastKind::Info, "演示：检查失败，可再次点击重试");
                    }
                    _ => {}
                }
            },
        );
    }

    fn start_update_download(self: &Rc<Self>) {
        if self.about_update.borrow().is_download_ready() {
            self.notice(
                ToastKind::Info,
                "演示模式：安装程序尚未接入，当前仅展示更新界面。",
            );
            return;
        }
        if !self.about_update.borrow_mut().start_download() {
            return;
        }
        self.paint_about();
        if self.about_download_timer.running() {
            return;
        }
        let weak = Rc::downgrade(self);
        self.about_download_timer.start(
            TimerMode::Repeated,
            Duration::from_millis(180),
            move || {
                let Some(runtime) = weak.upgrade() else {
                    return;
                };
                let done = runtime.about_update.borrow_mut().tick_download();
                runtime.paint_about();
                if done {
                    runtime.about_download_timer.stop();
                    if runtime.about_visible() {
                        runtime.notice(
                            ToastKind::Info,
                            "演示：安装包已就绪，点击「重启并安装更新」查看后续流程。",
                        );
                    }
                }
            },
        );
    }

    pub(super) fn handle_about_action(self: &Rc<Self>, action: &str) -> bool {
        if action == "about:license-close" {
            self.close_license();
            return true;
        }

        let error = match action {
            "about:license" => "无法打开许可证，请检查本地许可证文件后重试。",
            "about:homepage" => "无法打开项目主页，请稍后重试。",
            "about:github" => "无法打开 GitHub 仓库，请稍后重试。",
            "about:releases" => "无法打开更新日志，请稍后重试。",
            "about:author" => "无法打开作者主页，请稍后重试。",
            "about:logs" => "无法打开日志文件夹，请检查目录是否存在及访问权限。",
            "about:check" => "",
            "about:update-download" => "",
            "about:copy-version" | "about:license-copy" => "",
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

        match action {
            "about:check" => {
                self.start_update_check();
                return true;
            }
            "about:update-download" => {
                self.start_update_download();
                return true;
            }
            "about:copy-version" => {
                self.copy_version_info();
                return true;
            }
            "about:license-copy" => {
                self.copy_license();
                return true;
            }
            _ => {}
        }

        let opened = match action {
            "about:license" => match project_license().and_then(|path| read_license_text(&path)) {
                Some(text) => {
                    self.show_license(text);
                    true
                }
                None => false,
            },
            "about:homepage" => open_web_link(HOMEPAGE),
            "about:github" => open_web_link(REPOSITORY),
            "about:releases" => open_web_link(RELEASES),
            "about:author" => open_web_link(AUTHOR),
            "about:logs" => log_directory().is_some_and(|path| {
                fastnote_store::data::validate_local_path(&path).is_ok()
                    && open_data_directory(&path)
            }),
            _ => false,
        };
        if !opened && !error.is_empty() {
            self.notice(ToastKind::Error, error);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_license_text_requires_utf8_and_stays_within_the_size_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("LICENSE");
        std::fs::write(&path, "GPL-3.0-only\n").unwrap();
        assert_eq!(read_license_text(&path).as_deref(), Some("GPL-3.0-only\n"));

        std::fs::write(&path, [0xff, 0xfe]).unwrap();
        assert_eq!(read_license_text(&path), None);

        let file = std::fs::File::create(&path).unwrap();
        file.set_len(MAX_LICENSE_BYTES + 1).unwrap();
        assert_eq!(read_license_text(&path), None);

        assert_eq!(read_license_text(&dir.path().join("missing")), None);
    }

    #[test]
    fn test_about_external_links_stay_on_https() {
        assert!(HOMEPAGE.starts_with("https://"));
        assert!(REPOSITORY.starts_with("https://"));
        assert!(RELEASES.starts_with(REPOSITORY));
        assert!(AUTHOR.starts_with("https://"));
    }
}
