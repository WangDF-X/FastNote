mod recovery;

use std::rc::Rc;

use fastnote_core::{restore_main, DesktopSettings, EntryMode};
use fastnote_platform::monitors;
use fastnote_store::StoreError;
use fastnote_ui::{storage_message, ToastKind};
use slint::ComponentHandle;

use super::presentation::Presentation;
use super::runtime::{Completion, Runtime};

impl Runtime {
    pub(super) fn loaded(self: &Rc<Self>, result: Result<DesktopSettings, StoreError>) {
        if self.finished.get() {
            return;
        }
        self.set_busy(false);
        match result {
            Ok(settings) => {
                self.ready.set(true);
                self.set_desktop_state(1);
                self.geometry.set(settings.geometry);
                *self.ball_position.borrow_mut() = settings.ball_position.clone();
                let mode = settings.entry_mode;
                *self.settings.borrow_mut() = settings;
                self.sync_settings();
                self.calibrate_autostart();
                self.restore_settings_scroll(
                    &self.controller.borrow().shell_view().settings_section,
                );
                match monitors() {
                    Ok(monitors) => {
                        let restore = restore_main(self.geometry.get(), &monitors);
                        if restore.is_some_and(|restore| restore.corrected) {
                            self.notice(ToastKind::Info, "窗口位置已调整到当前可见屏幕。");
                        }
                        self.restore.set(restore);
                    }
                    Err(_) => self.notice(
                        ToastKind::Warning,
                        "无法读取屏幕信息，将使用系统默认窗口位置。",
                    ),
                }
                let first = !self.initialized.replace(true);
                self.start_kernel_tasks();
                if !first || !self.hidden_start || self.restored_notice.get() {
                    // 先确定主窗呈现，再配置入口；手动启动不能先闪现球。
                    self.show_main();
                }
                if self.finished.get() {
                    return;
                }
                self.register_hotkey();
                if self.change_entry(mode).is_err() {
                    let fallback = if mode == EntryMode::Ball {
                        EntryMode::Tray
                    } else {
                        EntryMode::Ball
                    };
                    if self.change_entry(fallback).is_ok() {
                        self.notice(
                            ToastKind::Warning,
                            "所选入口暂不可用，已临时使用另一种入口；原配置未改动。",
                        );
                    } else {
                        self.entry.set(None);
                        self.notice(
                            ToastKind::Error,
                            "桌面入口不可用，主窗口将保持显示，关闭时退出应用。",
                        );
                    }
                }
                if self.entry.get().is_none() {
                    self.show_recovery_main("startup_entry_recovery");
                    if self.finished.get() {
                        return;
                    }
                }
                if first {
                    if self.restored_notice.replace(false) {
                        self.notice(
                            ToastKind::Success,
                            if self.imported_notice.get() {
                                "数据已导入。"
                            } else {
                                "已从备份恢复。"
                            },
                        );
                        if !self.data.borrow().last_error.is_empty() {
                            self.emit_ui(super::effects::UiEffect::Toast(
                                fastnote_ui::ToastRequest {
                                    kind: ToastKind::Warning,
                                    message: "部分临时文件未能清理，可在备份与恢复页查看残留位置。"
                                        .to_owned(),
                                    action: Some(fastnote_ui::ToastAction {
                                        label: "查看详情".to_owned(),
                                        command: "data:details".to_owned(),
                                    }),
                                },
                            ));
                        }
                    }
                    tracing::info!(
                        phase = "desktop_initialized",
                        elapsed_ms = self.started.elapsed().as_millis() as u64
                    );
                }
            }
            Err(error) => {
                self.ready.set(false);
                let message = if matches!(error, StoreError::NewerSchema { .. }) {
                    "数据由更高版本创建，请升级应用。"
                } else {
                    storage_message(error.code())
                };
                self.set_storage_error(message, error.log_id());
                // 不能隐藏启动错误；不创建/覆盖另一份库，不显示伪可用的设置。
                self.show_recovery_main("storage_error_recovery");
            }
        }
    }

    fn register_hotkey(&self) {
        self.hotkeys
            .borrow_mut()
            .initialize(&self.settings.borrow());
        let status = self
            .hotkeys
            .borrow()
            .status(fastnote_core::ShortcutCommand::ShowApp);
        self.set_hotkey_status(status.label().to_owned());
        if self.hotkeys.borrow().all_failed() {
            self.notice(
                ToastKind::Warning,
                "全局快捷键均不可用，请在设置中修改或重试。",
            );
        } else if fastnote_core::ShortcutCommand::GLOBAL
            .iter()
            .any(|command| !self.hotkeys.borrow().status(*command).error().is_empty())
        {
            self.notice(
                ToastKind::Warning,
                "部分全局快捷键不可用，请在设置中修改或重试。",
            );
        }
        self.sync_settings();
    }

    pub(super) fn saved(self: &Rc<Self>, id: u64, result: Result<(), StoreError>) {
        let Some(pending) = self.pending.borrow_mut().remove(&id) else {
            return;
        };
        if let Err(error) = result {
            match pending.completion {
                Completion::Background => {
                    if !self.save_failed.replace(true) {
                        self.notice(ToastKind::Error, storage_message(error.code()));
                    }
                }
                Completion::Close { exit } => {
                    self.closing.set(false);
                    self.set_busy(false);
                    self.close_failed(exit, storage_message(error.code()), error.log_id());
                }
            }
            return;
        }
        self.save_failed.set(false);
        for change in &pending.changes {
            self.settings.borrow_mut().apply(change);
        }
        self.clear_setting_repairs(&pending.changes);
        self.settle_theme(&pending.changes);
        self.sync_settings();
        match pending.completion {
            Completion::Background => {}
            Completion::Close { exit } => {
                self.complete_close(exit, &pending.changes);
            }
        }
    }

    pub(super) fn finish_exit(&self) {
        if self.finished.replace(true) {
            return;
        }
        self.cleanup();
        if slint::quit_event_loop().is_err() {
            tracing::error!("failed to quit UI event loop");
        }
    }

    pub(super) fn cleanup(&self) {
        super::wakeup::unregister(self);
        // 先释放单实例守卫：停止唤醒监听并删除本进程写入的锁文件。
        self.instance.borrow_mut().take();
        self.pending_effects.borrow_mut().clear();
        self.theme_monitor.borrow_mut().take();
        self.geometry_timer.stop();
        self.ball_idle_timer.stop();
        self.task_day_timer.stop();
        let _ = self.with_ui(|ui| {
            ui.task_save_timer.stop();
            ui.task_feedback_timer.stop();
            ui.shell.pause_timers();
        });
        self.hide_menu();
        // 退出时不播放淡出，直接释放窗口并取消尚未触发的隐藏计时。
        self.ball_fade_timer.stop();
        self.ball_fading_out.set(false);
        if self.ball.hide().is_err() {
            tracing::warn!("floating ball hide failed during exit");
        }
        self.tray.borrow_mut().take();
        self.hotkeys.borrow_mut().stop();
        self.capture.borrow_mut().take();
        self.entry.set(None);
        let _ = self.with_ui(|ui| {
            ui.shell.component().set_entry_available(false);
            if ui.shell.hide().is_err() {
                tracing::warn!("main window hide failed during exit");
            }
        });
        self.presentation.set(Presentation::Hidden);
        self.exit_ui_resources();
    }
}
