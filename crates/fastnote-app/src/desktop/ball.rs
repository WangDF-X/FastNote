mod idle;

use std::rc::Rc;
use std::time::Duration;

use fastnote_core::{restore_ball, snap_ball, DesktopSetting, EntryMode};
use fastnote_platform::{
    configure_ball_window, configure_menu_window, cursor_position, monitor_at_point, monitors,
    WindowsTray,
};
use fastnote_ui::ToastKind;
use slint::winit_030::winit::{platform::windows::WindowExtWindows, window::WindowLevel};
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, TimerMode};

use super::gesture::BallDrag;
use super::presentation::activation::native_configuration;
use super::presentation::{entry_view, Presentation};
use super::runtime::{Completion, Runtime};
use super::window::native_handle;

/// ENTRY-01 §3.1：淡出完成后等待的 150ms 与出现时让首帧先绘制的延迟。
const BALL_FADE_OUT: Duration = Duration::from_millis(150);
const BALL_REVEAL_TICK: Duration = Duration::from_millis(16);

impl Runtime {
    pub(super) fn change_entry(&self, mode: EntryMode) -> Result<(), ()> {
        if self.entry.get() == Some(mode) {
            return Ok(());
        }
        let previous = self.entry.get();
        let result = match mode {
            EntryMode::Tray => {
                if previous == Some(EntryMode::Ball) {
                    let target = entry_view(self.presentation.get(), mode);
                    self.switch_presentation(target).map_err(|_| ())?;
                }
                match WindowsTray::new() {
                    Ok(tray) => {
                        tray.set_autostart(
                            self.autostart_available.get(),
                            self.settings.borrow().autostart,
                        );
                        *self.tray.borrow_mut() = Some(tray);
                        Ok(())
                    }
                    Err(error) => {
                        tracing::warn!(
                            error_kind = error.diagnostic_kind(),
                            native_code = error.native_code(),
                            "tray creation failed"
                        );
                        Err(())
                    }
                }
            }
            EntryMode::Ball => {
                // 不在 Drop 前手动隐藏图标：set_visible(false) 已删除一次，
                // tray-icon 的 Drop 会再次删除并打印 “Error removing system tray icon”。
                let target = entry_view(self.presentation.get(), mode);
                self.switch_presentation(target).map_err(|_| ())
            }
        };
        if result.is_ok() {
            self.entry.set(Some(mode));
            self.sync_entry_availability();
            if mode == EntryMode::Ball {
                self.tray.borrow_mut().take();
            }
            return Ok(());
        }
        // 保留旧句柄直到目标入口成功；失败不修改内存设置，仓储提交另行回滚。
        let restored = match previous {
            Some(EntryMode::Ball) => self
                .switch_presentation(entry_view(self.presentation.get(), EntryMode::Ball))
                .is_ok(),
            Some(EntryMode::Tray) => self
                .switch_presentation(entry_view(self.presentation.get(), EntryMode::Tray))
                .is_ok(),
            None => false,
        };
        if !restored {
            self.entry.set(None);
        }
        self.sync_entry_availability();
        Err(())
    }

    pub(super) fn show_ball_window(&self) -> Result<(), ()> {
        self.ball_fade_timer.stop();
        self.ball_fading_out.set(false);
        if !self.ball.window().is_visible() {
            self.reset_ball_interaction();
            // 隐藏时先立即归零，show 后下一帧再按 200ms 升到 1，避免残留动画。
            self.ball.set_reveal_mode(0);
            self.ball.set_reveal(0.0);
        } else if self.ball.get_reveal() < 1.0 {
            // 淡出途中又被要求显示：从当前值直接反向淡入。
            self.ball.set_reveal_mode(1);
            self.ball.set_reveal(1.0);
        }
        self.refresh_system_theme();
        let diameter = self.settings.borrow().ball_size as f64;
        self.ball.set_diameter(diameter as f32);
        self.ball
            .set_idle_opacity(self.settings.borrow().ball_opacity as f32 / 100.0);
        self.ball_interacted();
        self.ball
            .window()
            .set_size(slint::LogicalSize::new(diameter as f32, diameter as f32));
        let monitors = monitors().map_err(|_| ())?;
        let saved = self.ball_position.borrow();
        let (position, _) = restore_ball(saved.as_ref(), &monitors, diameter).ok_or(())?;
        let monitor = monitors
            .iter()
            .find(|monitor| monitor.name == position.monitor)
            .ok_or(())?;
        let (x, y) = monitor.to_physical(position.x, position.y);
        self.ball
            .window()
            .set_position(slint::PhysicalPosition::new(
                x.round() as i32,
                y.round() as i32,
            ));
        self.ball_native_pending.set(true);
        self.ball.show().map_err(|error| {
            self.ball_native_pending.set(false);
            tracing::warn!(phase = "ball_show", error_kind = ?error);
        })?;
        // show 可能只是将已销毁的原生窗口登记到下一轮创建队列，None 不是配置失败。
        let ready = native_configuration(self.configure_ball_native())?;
        self.ball_native_pending.set(!ready);
        drop(saved);
        *self.ball_position.borrow_mut() = Some(position);
        self.start_ball_idle();
        self.reveal_ball();
        Ok(())
    }

    /// 等原生窗口绘制首帧后再升到 1，避免窗口创建开销吞掉淡入。
    fn reveal_ball(&self) {
        let target = self.ball.as_weak();
        self.ball_fade_timer
            .start(TimerMode::SingleShot, BALL_REVEAL_TICK, move || {
                if let Some(ball) = target.upgrade() {
                    if ball.window().is_visible() && ball.get_reveal_mode() == 0 {
                        ball.set_reveal_mode(1);
                        ball.set_reveal(1.0);
                    }
                }
            });
    }

    /// ENTRY-01 §3.1：先淡出 150ms，再释放原生窗口；期间忽略指针。
    pub(super) fn hide_ball_window(&self) -> Result<(), ()> {
        // 用淡出标记而不是当前透明度判断：淡入首帧前透明时也必须能正常收起。
        if !self.ball.window().is_visible() || self.ball_fading_out.get() {
            return Ok(());
        }
        self.ball_idle_timer.stop();
        self.ball_fading_out.set(true);
        self.ball.set_reveal_mode(2);
        self.ball.set_reveal(0.0);
        let target = self.ball.as_weak();
        self.ball_fade_timer
            .start(TimerMode::SingleShot, BALL_FADE_OUT, move || {
                let Some(ball) = target.upgrade() else {
                    return;
                };
                if ball.hide().is_err() {
                    tracing::warn!(phase = "ball_hide", "floating ball hide failed after fade");
                }
            });
        Ok(())
    }

    fn configure_ball_native(&self) -> Option<Result<(), ()>> {
        self.ball.window().with_winit_window(|window| {
            window.set_skip_taskbar(true);
            window.set_resizable(false);
            window.set_window_level(WindowLevel::AlwaysOnTop);
            native_handle(window).ok_or(()).and_then(|handle| {
                configure_ball_window(handle).map_err(|error| {
                    tracing::warn!(
                        phase = "ball_native_configure",
                        native_code = error.native_code(),
                        error_kind = error.diagnostic_kind()
                    );
                })
            })
        })
    }

    pub(super) fn complete_entry_native(self: &Rc<Self>) {
        if self.finished.get() {
            return;
        }
        if self.ball_native_pending.get() && self.presentation.get() == Presentation::Ball {
            if let Some(result) = self.configure_ball_native() {
                self.ball_native_pending.set(false);
                if result.is_err() {
                    self.show_recovery_main("ball_native_recovery");
                    self.notice(
                        ToastKind::Error,
                        "无法恢复悬浮球，已保留主窗口，请重试切换入口。",
                    );
                } else {
                    tracing::info!(phase = "ball_native_ready");
                }
            }
        }
        if self.menu_native_pending.get() && self.menu_open.get() {
            if let Some(result) = self.configure_menu_native() {
                self.menu_native_pending.set(false);
                if result.is_err() {
                    self.hide_menu();
                    self.notice(
                        ToastKind::Error,
                        "无法创建入口菜单，请点击悬浮球进入主窗口。",
                    );
                } else {
                    self.menu.invoke_focus_menu();
                    self.menu
                        .window()
                        .with_winit_window(|window| window.focus_window());
                }
            }
        }
    }

    pub(super) fn ball_pointer(self: &Rc<Self>, phase: i32) {
        self.check_ui_lease();
        if self.presentation.get() != Presentation::Ball
            || !self.ball.window().is_visible()
            || self.ball_fading_out.get()
            || self.finished.get()
            || self.closing.get()
        {
            return;
        }
        let Ok(pointer) = cursor_position() else {
            return;
        };
        self.ball_interacted();
        match phase {
            0 => {
                self.hide_menu();
                if let Some(Some((position, scale))) =
                    self.ball.window().with_winit_window(|window| {
                        window
                            .outer_position()
                            .ok()
                            .map(|position| ((position.x, position.y), window.scale_factor()))
                    })
                {
                    *self.drag.borrow_mut() = Some(BallDrag::new(pointer, position, scale));
                }
            }
            1 => self.move_ball(pointer),
            2 | 3 => {
                self.start_ball_idle();
                self.move_ball(pointer);
                let moved = self
                    .drag
                    .borrow_mut()
                    .take()
                    .is_some_and(|drag| drag.moved());
                if moved {
                    if self.capture_ball_position_at(Some(pointer)).is_err() {
                        self.notice(ToastKind::Error, "入口位置暂未保存，请重新拖动后重试。");
                        return;
                    }
                    if let Some(position) = self.ball_position.borrow().clone() {
                        self.queue(
                            vec![DesktopSetting::BallPosition(Some(position))],
                            Completion::Background,
                            false,
                        );
                    }
                } else if phase == 2 {
                    self.defer_show_main();
                }
            }
            _ => {}
        }
    }

    fn move_ball(&self, pointer: (i32, i32)) {
        if let Some(position) = self
            .drag
            .borrow_mut()
            .as_mut()
            .and_then(|drag| drag.update(pointer))
        {
            self.ball
                .window()
                .set_position(slint::PhysicalPosition::new(position.0, position.1));
        }
    }

    pub(super) fn capture_ball_position(&self) -> Result<(), ()> {
        self.capture_ball_position_at(None)
    }

    fn capture_ball_position_at(&self, pointer: Option<(i32, i32)>) -> Result<(), ()> {
        if self.presentation.get() != Presentation::Ball {
            return Ok(());
        }
        let position = self
            .ball
            .window()
            .with_winit_window(|window| window.outer_position().ok())
            .flatten()
            .ok_or(())?;
        let size = self.ball.window().size();
        let point = pointer.unwrap_or((
            position.x.saturating_add((size.width / 2) as i32),
            position.y.saturating_add((size.height / 2) as i32),
        ));
        let monitor = monitor_at_point(point.0, point.1).map_err(|_| ())?;
        let (x, y) = monitor.to_logical(f64::from(position.x), f64::from(position.y));
        let saved = snap_ball(x, y, self.settings.borrow().ball_size as f64, &monitor).ok_or(())?;
        let (x, y) = monitor.to_physical(saved.x, saved.y);
        self.ball
            .window()
            .set_position(slint::PhysicalPosition::new(
                x.round() as i32,
                y.round() as i32,
            ));
        *self.ball_position.borrow_mut() = Some(saved);
        Ok(())
    }

    pub(super) fn show_menu(self: &Rc<Self>) {
        self.check_ui_lease();
        if self.presentation.get() != Presentation::Ball || self.finished.get() {
            return;
        }
        self.refresh_system_theme();
        let position = self.ball.window().position();
        let size = self.ball.window().size();
        let Ok(monitor) = monitor_at_point(
            position.x.saturating_add((size.width / 2) as i32),
            position.y.saturating_add((size.height / 2) as i32),
        ) else {
            return;
        };
        let (x, y) = monitor.to_logical(f64::from(position.x), f64::from(position.y));
        let diameter = self.settings.borrow().ball_size as f64;
        let (width, height) = (
            f64::from(self.menu.get_logical_menu_width()),
            f64::from(self.menu.get_logical_menu_height()),
        );
        self.menu
            .window()
            .set_size(slint::LogicalSize::new(width as f32, height as f32));
        let work = monitor.work;
        let menu_x = if x + diameter + width <= work.x + work.w {
            x + diameter
        } else {
            x - width
        };
        let menu_y = if y + height <= work.y + work.h {
            y
        } else {
            y + diameter - height
        };
        let menu_x = menu_x.clamp(work.x, (work.x + work.w - width).max(work.x));
        let menu_y = menu_y.clamp(work.y, (work.y + work.h - height).max(work.y));
        let (x, y) = monitor.to_physical(menu_x, menu_y);
        self.menu
            .window()
            .set_position(slint::PhysicalPosition::new(
                x.round() as i32,
                y.round() as i32,
            ));
        self.menu_open.set(true);
        self.menu_native_pending.set(true);
        if self.menu.show().is_err() {
            self.menu_open.set(false);
            self.menu_native_pending.set(false);
            self.notice(
                ToastKind::Error,
                "入口菜单无法打开，请点击悬浮球进入主窗口。",
            );
            return;
        }
        self.complete_entry_native();
    }

    fn configure_menu_native(&self) -> Option<Result<(), ()>> {
        self.menu.window().with_winit_window(|window| {
            window.set_skip_taskbar(true);
            window.set_resizable(false);
            window.set_window_level(WindowLevel::AlwaysOnTop);
            native_handle(window)
                .ok_or(())
                .and_then(|handle| configure_menu_window(handle).map_err(|_| ()))
        })
    }

    pub(super) fn hide_menu(&self) {
        self.menu_native_pending.set(false);
        if self.menu_open.replace(false) && self.menu.hide().is_err() {
            tracing::warn!("ball menu hide failed");
        }
    }
}
