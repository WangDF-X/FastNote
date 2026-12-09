mod dispatch;

use std::rc::Rc;

#[cfg(test)]
use fastnote_core::{CloseBehavior, ThemeMode};
use fastnote_core::{DesktopSetting, EntryMode};
use fastnote_platform::{EntryAction, NativeEvent};
use fastnote_ui::{ShellUpdate, ToastKind};

use super::effects::UiEffect;
use super::runtime::{Completion, Runtime};
use crate::routing::{parse_action, wake_action};
use crate::tasks::Transition;

use dispatch::{dispatch_or_handle, should_refresh_today};

impl Runtime {
    pub(super) fn handle_action(self: &Rc<Self>, action: &str) -> ShellUpdate {
        if action == "data:details" {
            return self.handle_action("navigate:设置?section=backup");
        }
        if action == "reminder:feed" {
            self.open_reminder_feed();
            return self.unchanged_shell();
        }
        if action == "settings:section:data" {
            let section = self.settings_data_section();
            return self.handle_action(&format!("navigate:设置?section={section}"));
        }
        if self.finished.get() {
            return self.unchanged_shell();
        }
        if self.data.borrow().blocks() && (action.starts_with("navigate:") || action == "back") {
            self.notice(
                ToastKind::Info,
                "导入或恢复期间不能切换页面，请等待完成或先取消。",
            );
            return self.unchanged_shell();
        }
        if self.handle_data_action(action)
            || self.handle_about_action(action)
            || self.handle_setting_action(action)
            || self.handle_task_action(action)
        {
            return ShellUpdate {
                view: self.controller.borrow().shell_view(),
                route_changed: false,
                issue: None,
            };
        }
        match action {
            "desktop:show" => self.show_main(),
            "board:new-current" => self.board_new_current(),
            "desktop:minimize" => self.minimize_window(),
            "desktop:maximize" => self.maximize_window(),
            "desktop:close" => self.request_close(false),
            "desktop:quit" => self.request_close(true),
            "desktop:force-quit" if self.force_allowed.get() => {
                if !self.guard_data_exit(true) && !self.defer_force_capture_exit() {
                    self.finish_exit();
                }
            }
            "desktop:retry" => {
                if !self.busy.get()
                    && !self.data.borrow().busy()
                    && !self.settings_session.borrow().pending()
                    && self.worker.reload().is_ok()
                {
                    self.set_busy(true);
                    self.set_desktop_state(0);
                }
            }
            _ => {
                let navigation = action.starts_with("navigate:") || action == "back";
                if navigation && parse_action(action).is_ok() {
                    let mut request = self.journal_shortcut.get();
                    request.retain_navigation(action);
                    self.journal_shortcut.set(request);
                }
                if navigation
                    && (self.dialog_blocked()
                        || self.transient_input_blocks_close()
                        || (parse_action(action).is_ok()
                            && self.defer_note_transition(action.to_owned()))
                        || (parse_action(action).is_ok()
                            && self.defer_journal_transition(action.to_owned()))
                        || (parse_action(action).is_ok()
                            && self.defer_task_transition(Transition::Navigate(action.to_owned()))))
                {
                    return ShellUpdate {
                        view: self.controller.borrow().shell_view(),
                        route_changed: false,
                        issue: None,
                    };
                }
                if navigation {
                    self.capture_settings_scroll();
                }
                let update = self.controller.borrow_mut().handle_action(action);
                if update.route_changed {
                    if update.view.page_label != "今日任务" {
                        self.focus_task_when_today.set(false);
                    }
                    self.restore_settings_scroll(&update.view.settings_section);
                    self.release_notes();
                    self.release_journal();
                    self.release_calendar();
                    self.release_data_page();
                    self.capture_task_resume();
                    self.today_dirty.set(true);
                    self.tasks.borrow_mut().invalidate_today_read();
                    self.close_task_editor();
                    self.release_heavy_page();
                    if let Some(feedback) = self.retained_feedback.borrow_mut().as_mut() {
                        feedback.discard_route_toasts();
                    }
                    if self.main_content_visible() {
                        self.ensure_current_page_resources();
                    }
                    if should_refresh_today(&update, self.main_content_visible())
                        || ((update.view.page_label == "日历"
                            || update.view.page_label == "小记"
                            || update.view.page_label == "日记"
                            || update.view.page_label == "计划板")
                            && self.main_content_visible())
                    {
                        self.defer_page_tasks();
                    }
                }
                self.defer_requested_task_focus();
                return update;
            }
        }
        ShellUpdate {
            view: self.controller.borrow().shell_view(),
            route_changed: false,
            issue: None,
        }
    }

    pub(super) fn native_action(self: &Rc<Self>, event: NativeEvent) {
        if let NativeEvent::HotkeyShow(id) = event {
            let command = self.hotkeys.borrow().action(id);
            if let Some(command) = command {
                if !self.capture_registered_shortcut(command) {
                    self.global_shortcut(command);
                }
            }
            return;
        }
        let action = match event {
            NativeEvent::SystemThemeChanged => {
                self.refresh_system_theme();
                None
            }
            NativeEvent::TrayShow(id) => self
                .tray
                .borrow()
                .as_ref()
                .filter(|tray| tray.matches(&id))
                .map(|_| EntryAction::Show),
            NativeEvent::Menu(id) => self
                .tray
                .borrow()
                .as_ref()
                .and_then(|tray| tray.menu_action(&id)),
            NativeEvent::HotkeyShow(_) => None,
            NativeEvent::InstanceShow { route } => {
                self.instance_show(route);
                None
            }
        };
        match action {
            Some(EntryAction::Show) => self.show_main(),
            Some(EntryAction::Navigate(page)) => {
                self.dispatch_action(format!("navigate:{page}"));
                self.show_main();
            }
            Some(EntryAction::Switch(mode)) => {
                self.queue_setting(
                    vec![DesktopSetting::EntryMode(mode)],
                    "general.entry_mode",
                    false,
                    false,
                );
            }
            Some(EntryAction::SetAutostart(value)) => {
                if !self.queue_setting(
                    vec![DesktopSetting::Autostart(value)],
                    "general.autostart",
                    false,
                    false,
                ) {
                    // 队列拒绝或正在保存时，把勾选项恢复为已确认状态。
                    self.sync_autostart();
                }
            }
            Some(EntryAction::Quit) => self.request_close(true),
            None => {}
        }
    }

    /// ARCH-06 §8：第二实例唤醒原实例；主窗正在关闭时等待关闭流程结束后再显示。
    pub(super) fn instance_show(self: &Rc<Self>, route: Option<String>) {
        if self.finished.get() {
            return;
        }
        if self.closing.get() {
            *self.pending_wake.borrow_mut() = Some(route);
            return;
        }
        self.present_wake(route);
    }

    /// 关闭流程结束后补显示等待中的唤醒请求；退出中的应用不再响应。
    pub(super) fn flush_pending_wake(self: &Rc<Self>) {
        let pending = self.pending_wake.borrow_mut().take();
        let Some(route) = pending else {
            return;
        };
        if self.finished.get() || self.closing.get() {
            return;
        }
        self.present_wake(route);
    }

    fn present_wake(self: &Rc<Self>, route: Option<String>) {
        if let Some(action) = route.as_deref().and_then(wake_action) {
            self.dispatch_action(action);
        }
        self.show_main();
    }

    pub(super) fn menu_action(self: &Rc<Self>, action: String) {
        self.check_ui_lease();
        self.hide_menu();
        let navigate = action.starts_with("navigate:");
        self.dispatch_action(action);
        if navigate {
            self.show_main();
        }
    }

    /// 桌面入口不依赖外壳存在；无会话时立即确认路由，仅排队展示，不重放业务。
    pub(super) fn dispatch_action(self: &Rc<Self>, action: String) {
        if self.finished.get() {
            return;
        }
        let update = dispatch_or_handle(
            &action,
            |action| {
                self.with_ui(|ui| ui.shell.dispatch(action.to_owned()))
                    .is_some()
            },
            |action| self.handle_action(action),
        );
        if let Some(update) = update {
            if update.route_changed {
                self.pending_effects.borrow_mut().discard_route_toasts();
                self.emit_ui(UiEffect::Navigate(update.view.route_debug));
            }
            if let Some(issue) = update.issue {
                self.notice(ToastKind::Error, issue.message());
            }
        }
    }

    fn unchanged_shell(&self) -> ShellUpdate {
        ShellUpdate {
            view: self.controller.borrow().shell_view(),
            route_changed: false,
            issue: None,
        }
    }

    pub(super) fn persist_geometry(self: &Rc<Self>) {
        if !self.ready.get()
            || self.closing.get()
            || self.data.borrow().blocks()
            || !self.main_visible()
        {
            return;
        }
        if self.capture_main().is_err() {
            if !self.save_failed.replace(true) {
                self.notice(ToastKind::Error, "无法读取窗口位置，暂未保存。");
            }
            return;
        }
        let geometry = self.geometry.get();
        if geometry != self.settings.borrow().geometry {
            self.queue(
                vec![DesktopSetting::MainGeometry(geometry)],
                Completion::Background,
                false,
            );
        }
    }
}

pub(super) fn can_change_desktop(
    ready: bool,
    finished: bool,
    closing: bool,
    busy: bool,
    dialog: bool,
) -> bool {
    ready && !finished && !closing && !busy && !dialog
}

pub(super) fn should_write_preference(
    change: &DesktopSetting,
    previous: &DesktopSetting,
    active: Option<EntryMode>,
    repair: bool,
) -> bool {
    change != previous
        || repair
        || matches!(change, DesktopSetting::EntryMode(mode) if active != Some(*mode))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_preferred_entry_can_be_retried_after_temporary_fallback() {
        let change = DesktopSetting::EntryMode(EntryMode::Ball);
        assert!(!should_write_preference(
            &change,
            &change,
            Some(EntryMode::Ball),
            false
        ));
        assert!(should_write_preference(
            &change,
            &change,
            Some(EntryMode::Tray),
            false
        ));
        assert!(should_write_preference(&change, &change, None, false));
        assert!(should_write_preference(
            &change,
            &change,
            Some(EntryMode::Ball),
            true
        ));
    }

    #[test]
    fn test_same_close_policy_does_not_write_unless_repairing_failed_rollback() {
        let previous = DesktopSetting::CloseBehavior(CloseBehavior::Entry);
        assert!(!should_write_preference(&previous, &previous, None, false));
        assert!(should_write_preference(&previous, &previous, None, true));
        assert!(should_write_preference(
            &DesktopSetting::CloseBehavior(CloseBehavior::Quit),
            &previous,
            None,
            false
        ));
    }

    #[test]
    fn test_theme_preference_only_writes_changes_or_repairs() {
        let previous = DesktopSetting::Theme(ThemeMode::System);
        assert!(!should_write_preference(&previous, &previous, None, false));
        assert!(should_write_preference(&previous, &previous, None, true));
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            assert!(should_write_preference(
                &DesktopSetting::Theme(mode),
                &previous,
                None,
                false
            ));
        }
    }

    #[test]
    fn test_desktop_preferences_do_not_require_ui_but_respect_kernel_and_modal_guards() {
        assert!(can_change_desktop(true, false, false, false, false));
        for (ready, finished, closing, busy, dialog) in [
            (false, false, false, false, false),
            (true, true, false, false, false),
            (true, false, true, false, false),
            (true, false, false, true, false),
            (true, false, false, false, true),
        ] {
            assert!(!can_change_desktop(ready, finished, closing, busy, dialog));
        }
    }
}
