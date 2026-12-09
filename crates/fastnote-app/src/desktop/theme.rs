use fastnote_core::{DesktopSetting, ThemeId, ThemeMode};
use slint::winit_030::{winit::window::Theme, WinitWindowAccessor};
use slint::ComponentHandle;

use super::runtime::Runtime;
use super::window::native_handle;

/// 只在 UI 线程持有的纯状态：已提交偏好留在 DesktopSettings，预览可独立回滚。
pub(super) struct ThemeState {
    preview_mode: Option<ThemeMode>,
    preview_id: Option<ThemeId>,
    system_dark: bool,
    system_available: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ThemeSnapshot {
    mode: ThemeMode,
    id: ThemeId,
    system_dark: bool,
    system_available: bool,
    dark: bool,
}

impl Default for ThemeState {
    fn default() -> Self {
        Self {
            preview_mode: None,
            preview_id: None,
            system_dark: false,
            system_available: true,
        }
    }
}

impl ThemeState {
    fn snapshot(&self, committed_mode: ThemeMode, committed_id: ThemeId) -> ThemeSnapshot {
        let mode = self.selected_mode(committed_mode);
        ThemeSnapshot {
            mode,
            id: self.selected_id(committed_id),
            system_dark: self.system_dark,
            system_available: self.system_available,
            dark: mode.is_dark(self.system_dark),
        }
    }

    fn selected_mode(&self, committed: ThemeMode) -> ThemeMode {
        self.preview_mode.unwrap_or(committed)
    }

    fn selected_id(&self, committed: ThemeId) -> ThemeId {
        self.preview_id.unwrap_or(committed)
    }

    pub(super) fn dark(&self, committed: ThemeMode) -> bool {
        self.selected_mode(committed).is_dark(self.system_dark)
    }

    fn system_changed(&mut self, value: Option<bool>) {
        self.system_dark = value.unwrap_or(false);
        self.system_available = value.is_some();
    }

    fn settle(&mut self, changes: &[DesktopSetting]) {
        for change in changes {
            match change {
                DesktopSetting::Theme(_) => self.preview_mode = None,
                DesktopSetting::ThemeId(_) => self.preview_id = None,
                _ => {}
            }
        }
    }
}

impl Runtime {
    pub(super) fn effective_theme_is_dark(&self) -> bool {
        self.theme.borrow().dark(self.settings.borrow().theme)
    }
    pub(super) fn refresh_system_theme(&self) {
        let result = fastnote_platform::system_theme_is_dark();
        let mut state = self.theme.borrow_mut();
        if let Err(error) = &result {
            if state.system_available {
                tracing::warn!(
                    phase = "system_theme_read",
                    error_kind = error.diagnostic_kind(),
                    native_code = error.native_code(),
                    "system theme unavailable, falling back to light"
                );
            }
        }
        state.system_changed(result.ok());
        drop(state);
        self.sync_theme();
    }

    pub(super) fn preview_theme(&self, mode: ThemeMode, id: ThemeId) {
        let unchanged = {
            let state = self.theme.borrow();
            state.preview_mode == Some(mode) && state.preview_id == Some(id)
        };
        if unchanged {
            self.sync_theme();
            return;
        }
        {
            let mut state = self.theme.borrow_mut();
            state.preview_mode = Some(mode);
            state.preview_id = Some(id);
        }
        if mode == ThemeMode::System {
            // 手动模式期间也可能发生系统变化，回到 system 时不要沿用旧快照。
            self.refresh_system_theme();
        } else {
            self.sync_theme();
        }
    }

    pub(super) fn settle_theme(&self, changes: &[DesktopSetting]) {
        self.theme.borrow_mut().settle(changes);
    }

    pub(super) fn sync_theme(&self) {
        let (committed_mode, committed_id) = {
            let settings = self.settings.borrow();
            (settings.theme, settings.theme_id)
        };
        let snapshot = self.theme.borrow().snapshot(committed_mode, committed_id);
        let projected = self.with_ui(|ui| {
            let main = ui.shell.component();
            main.set_theme_mode(snapshot.mode.as_str().into());
            main.set_system_dark(snapshot.system_dark);
            main.set_system_theme_available(snapshot.system_available);
            fastnote_ui::apply_theme(main, &self.ball, &self.menu, snapshot.id, snapshot.dark);
            // 原生回退标题栏以及无边框阴影也尽量匹配；不保留底层 winit Arc。
            main.window().with_winit_window(|window| {
                window.set_theme(Some(if snapshot.dark {
                    Theme::Dark
                } else {
                    Theme::Light
                }));
                self.apply_main_frame(window);
            });
        });
        if projected.is_none() {
            // 入口是独立组件；不能为了同步主题构造主窗，也不新增 UI crate 的公开 API。
            fastnote_ui::apply_entry_theme(&self.ball, &self.menu, snapshot.id, snapshot.dark);
        }
        self.sync_capture_settings();
    }

    pub(super) fn apply_main_caption(&self) {
        let _ = self.with_ui(|ui| {
            let main = ui.shell.component();
            if !main.get_custom_titlebar() {
                return;
            }
            let result = main.window().with_winit_window(|window| {
                let handle = native_handle(window).ok_or(())?;
                if self.main_caption.get() == handle.0 {
                    return Ok(());
                }
                fastnote_platform::configure_custom_caption(handle).map_err(|error| {
                    tracing::warn!(phase = "custom_caption", native_code = error.native_code());
                })?;
                self.main_caption.set(handle.0);
                Ok(())
            });
            if matches!(result, Some(Err(()))) {
                // 不让不可拖动的窗口交给用户；启用原生框架并移除自绘标题栏。
                main.set_custom_titlebar(false);
                self.sync_theme();
                self.notice(
                    fastnote_ui::ToastKind::Warning,
                    "自绘标题栏暂不可用，已使用系统标题栏。",
                );
            }
        });
    }
}

#[cfg(test)]
mod session_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_manual_theme_ignores_system_changes_but_system_mode_follows() {
        let mut state = ThemeState::default();
        for system in [true, false, true] {
            state.system_changed(Some(system));
            assert_eq!(state.dark(ThemeMode::System), system);
            assert!(state.dark(ThemeMode::Dark));
            assert!(!state.dark(ThemeMode::Light));
        }
    }

    #[test]
    fn test_preview_is_immediate_and_unrelated_saves_do_not_clear_it() {
        let mut state = ThemeState {
            preview_mode: Some(ThemeMode::Dark),
            preview_id: Some(ThemeId::Mint),
            ..Default::default()
        };
        assert!(state.dark(ThemeMode::Light));
        assert_eq!(state.selected_mode(ThemeMode::Light), ThemeMode::Dark);
        assert_eq!(state.selected_id(ThemeId::ClassicBlue), ThemeId::Mint);
        state.settle(&[DesktopSetting::FirstRunDone(true)]);
        assert!(state.dark(ThemeMode::Light));
        assert_eq!(state.selected_id(ThemeId::ClassicBlue), ThemeId::Mint);
        state.settle(&[DesktopSetting::Theme(ThemeMode::Dark)]);
        assert_eq!(state.selected_mode(ThemeMode::Dark), ThemeMode::Dark);
        assert_eq!(state.preview_mode, None);
        assert_eq!(state.selected_id(ThemeId::ClassicBlue), ThemeId::Mint);
        state.settle(&[DesktopSetting::ThemeId(ThemeId::Mint)]);
        assert_eq!(state.preview_id, None);
    }

    #[test]
    fn test_failed_preview_restores_committed_mode_with_current_system_state() {
        let mut state = ThemeState {
            preview_mode: Some(ThemeMode::Light),
            ..Default::default()
        };
        state.system_changed(Some(true));
        assert!(!state.dark(ThemeMode::System));
        state.settle(&[DesktopSetting::Theme(ThemeMode::Light)]);
        assert!(state.dark(ThemeMode::System));
        assert_eq!(state.selected_mode(ThemeMode::System), ThemeMode::System);
    }

    #[test]
    fn test_read_failure_falls_back_to_light_without_overriding_manual_dark() {
        let mut state = ThemeState::default();
        state.system_changed(Some(true));
        state.system_changed(None);
        assert!(!state.system_available);
        assert!(!state.dark(ThemeMode::System));
        assert!(state.dark(ThemeMode::Dark));
        state.system_changed(Some(true));
        assert!(state.system_available);
        assert!(state.dark(ThemeMode::System));
    }

    #[test]
    fn test_theme_snapshot_keeps_style_and_mode_independent() {
        let mut state = ThemeState {
            preview_mode: Some(ThemeMode::Dark),
            ..Default::default()
        };
        state.system_changed(Some(false));
        let snapshot = state.snapshot(ThemeMode::Light, ThemeId::GrayGreen);
        assert!(snapshot.dark);
        assert_eq!(snapshot.mode, ThemeMode::Dark);
        assert_eq!(snapshot.id, ThemeId::GrayGreen);
    }
}
