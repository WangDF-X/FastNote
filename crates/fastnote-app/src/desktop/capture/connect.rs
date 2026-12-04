use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use fastnote_core::ShortcutCommand;
use fastnote_ui::{QuickCaptureWindow, ToastKind};
use slint::winit_030::{
    winit::event::{Ime, WindowEvent},
    EventResult, WinitWindowAccessor,
};
use slint::{ComponentHandle, Timer};

use super::CaptureSession;
use crate::desktop::{runtime::Runtime, window::native_handle};

fn live_error(count: usize, failure: Option<&str>) -> String {
    if count > fastnote_core::MAX_NOTE_LENGTH {
        "小记不能超过 20,000 字符。".to_owned()
    } else {
        failure.unwrap_or_default().to_owned()
    }
}

impl Runtime {
    pub(in crate::desktop) fn show_capture(self: &Rc<Self>) {
        if self.finished.get() || self.closing.get() {
            return;
        }
        if self.capture.borrow().is_none() {
            if !self.ready.get() {
                return;
            }
            let window = match QuickCaptureWindow::new() {
                Ok(window) => window,
                Err(_) => {
                    self.notice(ToastKind::Error, "无法打开快速捕获窗口，请重试。");
                    return;
                }
            };
            self.connect_capture(&window);
            *self.capture.borrow_mut() = Some(CaptureSession {
                window,
                pending: None,
                exit_after: None,
                failure: None,
                saved: false,
            });
        }
        self.sync_capture_settings();
        let failed = self.capture.borrow().as_ref().is_some_and(|capture| {
            let monitors = fastnote_platform::monitors().ok();
            if let Some(monitor) = monitors.as_ref().and_then(|monitors| {
                monitors
                    .iter()
                    .find(|m| m.primary)
                    .or_else(|| monitors.first())
            }) {
                let (x, y) = monitor.to_physical(
                    monitor.work.x + (monitor.work.w - 480.0).max(0.0) / 2.0,
                    monitor.work.y + (monitor.work.h - 320.0).max(0.0) / 3.0,
                );
                capture
                    .window
                    .window()
                    .set_position(slint::PhysicalPosition::new(
                        x.round() as i32,
                        y.round() as i32,
                    ));
            }
            if capture.window.show().is_err() {
                return true;
            }
            capture.window.invoke_focus_editor();
            capture
                .window
                .window()
                .with_winit_window(|window| window.focus_window());
            false
        });
        if failed {
            self.notice(
                ToastKind::Error,
                "快速捕获窗口无法显示，草稿仍保留，请重试。",
            );
        }
    }

    fn connect_capture(self: &Rc<Self>, window: &QuickCaptureWindow) {
        window.on_edited({
            let weak = Rc::downgrade(self);
            move |content| {
                if let Some(runtime) = weak.upgrade() {
                    if let Some(capture) = runtime.capture.borrow().as_ref() {
                        let count = content.chars().count();
                        capture
                            .window
                            .set_count(count.min(i32::MAX as usize) as i32);
                        capture
                            .window
                            .set_error(live_error(count, capture.failure.as_deref()).into());
                    }
                }
            }
        });
        window.on_action({
            let weak = Rc::downgrade(self);
            move |action| {
                let weak = weak.clone();
                let action = action.to_string();
                Timer::single_shot(Duration::ZERO, move || {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.capture_action(&action);
                    }
                });
            }
        });
        window.on_resolve_shortcut({
            let weak = Rc::downgrade(self);
            move |text, control, alt, shift, meta| {
                weak.upgrade()
                    .and_then(|runtime| runtime.resolve_shortcut(&text, control, alt, shift, meta))
                    .filter(|command| *command == ShortcutCommand::SaveCurrent)
                    .map(|command| command.key().into())
                    .unwrap_or_default()
            }
        });
        window.window().on_close_requested({
            let weak = Rc::downgrade(self);
            move || {
                let weak = weak.clone();
                Timer::single_shot(Duration::ZERO, move || {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.capture_action("close");
                    }
                });
                slint::CloseRequestResponse::KeepWindowShown
            }
        });
        window.window().on_winit_window_event({
            let target = window.as_weak();
            let weak = Rc::downgrade(self);
            let icon = Rc::new(Cell::new(0));
            move |_, event| {
                let composing = match event {
                    WindowEvent::Ime(Ime::Preedit(text, _)) => Some(!text.is_empty()),
                    WindowEvent::Ime(Ime::Commit(_) | Ime::Disabled)
                    | WindowEvent::Focused(false) => Some(false),
                    _ => None,
                };
                if let (Some(composing), Some(window)) = (composing, target.upgrade()) {
                    window.set_ime_composing(composing);
                }
                if matches!(event, WindowEvent::Resized(_)) {
                    let target = target.clone();
                    let icon = icon.clone();
                    // 与主窗一致：原生事件结束后再读取 HWND，不嵌套借用 winit 窗口。
                    Timer::single_shot(Duration::ZERO, move || {
                        if let Some(window) = target.upgrade() {
                            window.window().with_winit_window(|window| {
                                if let Some(handle) =
                                    native_handle(window).filter(|handle| icon.get() != handle.0)
                                {
                                    if fastnote_platform::set_window_big_icon(handle).is_ok() {
                                        icon.set(handle.0);
                                    }
                                }
                            });
                        }
                    });
                }
                if matches!(
                    event,
                    WindowEvent::ThemeChanged(_) | WindowEvent::Focused(true)
                ) {
                    let weak = weak.clone();
                    Timer::single_shot(Duration::ZERO, move || {
                        if let Some(runtime) =
                            weak.upgrade().filter(|runtime| !runtime.finished.get())
                        {
                            runtime.check_ui_lease();
                            runtime.refresh_system_theme();
                        }
                    });
                }
                EventResult::Propagate
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_valid_editing_does_not_silently_clear_a_storage_failure() {
        assert_eq!(live_error(8, Some("保存失败")), "保存失败");
        assert_eq!(
            live_error(20_001, Some("保存失败")),
            "小记不能超过 20,000 字符。"
        );
        assert_eq!(live_error(0, None), "");
    }
}
