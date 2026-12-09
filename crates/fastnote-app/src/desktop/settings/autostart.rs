//! ARCH-06 §7 / SET-02 §3.6：开机启动的系统状态校准、一次性路径修复与托盘同步。

use std::rc::Rc;

use fastnote_core::DesktopSetting;
use fastnote_platform::{AutostartStatus, RepairOutcome};
use fastnote_ui::ToastKind;

use crate::desktop::runtime::{Completion, Runtime};

impl Runtime {
    /// 设置页与托盘勾选项都读取同一份系统实际状态。
    pub(in crate::desktop) fn sync_autostart(&self) {
        if let Some(tray) = self.tray.borrow().as_ref() {
            tray.set_autostart(
                self.autostart_available.get(),
                self.settings.borrow().autostart,
            );
        }
    }

    /// 启动时按系统实际状态校准数据库；安装路径变化后每次运行最多修复一次。
    pub(in crate::desktop) fn calibrate_autostart(self: &Rc<Self>) {
        if self.autostart_checked.replace(true) {
            return;
        }
        let available = fastnote_platform::autostart_available();
        self.autostart_available.set(available);
        if !available {
            // 便携/未安装运行不写系统启动项，也不修改数据库值。
            self.sync_autostart();
            return;
        }
        let actual = match fastnote_platform::autostart_status() {
            Ok(AutostartStatus::Disabled) => false,
            Ok(AutostartStatus::Enabled) => true,
            Ok(AutostartStatus::Mismatched) => {
                let repaired = fastnote_platform::repair_autostart();
                if let Err(error) = &repaired {
                    tracing::warn!(
                        phase = "autostart_repair",
                        kind = error.diagnostic_kind(),
                        native_code = error.native_code(),
                        "autostart repair failed"
                    );
                }
                let enabled = matches!(
                    fastnote_platform::autostart_status(),
                    Ok(AutostartStatus::Enabled)
                );
                if !enabled || matches!(repaired, Ok(RepairOutcome::Removed)) {
                    self.notice(
                        ToastKind::Warning,
                        "系统启动项修复失败，已关闭开机启动；可在设置中重新开启。",
                    );
                }
                enabled
            }
            Err(error) => {
                tracing::warn!(
                    phase = "autostart_status",
                    kind = error.diagnostic_kind(),
                    native_code = error.native_code(),
                    "autostart status unavailable"
                );
                self.settings_session.borrow_mut().flow.set_error(
                    "general.autostart",
                    "无法读取系统自启状态，请重试。".to_owned(),
                );
                self.sync_settings();
                return;
            }
        };
        if actual != self.settings.borrow().autostart {
            self.queue(
                vec![DesktopSetting::Autostart(actual)],
                Completion::Background,
                false,
            );
        }
        self.sync_settings();
    }
}
