use std::rc::Rc;

use fastnote_core::{
    derive::calendar::WeekStart, CloseBehavior, DesktopSetting, DesktopSettings, DisplayDensity,
    EntryMode, ShortcutCommand, ThemeId, ThemeMode, TodaySort,
};
use fastnote_ui::{DialogKind, DialogOutcome, DialogRequest, ToastKind};

use crate::desktop::{effects::UiEffect, runtime::Runtime};

fn boolean(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn parse_change(action: &str, settings: &DesktopSettings) -> Option<DesktopSetting> {
    if action == "desktop:theme:cycle" {
        return Some(DesktopSetting::Theme(settings.theme.next_mode()));
    }
    if action == "settings:tasks:reveal-unscheduled" {
        return Some(DesktopSetting::TodayShowUnscheduled(true));
    }
    let (prefix, value) = action.rsplit_once(':')?;
    Some(match prefix {
        "desktop:entry" => DesktopSetting::EntryMode(EntryMode::parse(value)?),
        "desktop:theme" => DesktopSetting::Theme(ThemeMode::parse(value)?),
        "settings:appearance:theme" => DesktopSetting::ThemeId(ThemeId::parse(value)?),
        "desktop:close-behavior" => DesktopSetting::CloseBehavior(CloseBehavior::parse(value)?),
        "desktop:week-start" => DesktopSetting::WeekStart(WeekStart::parse(value)?),
        "settings:appearance:density" => DesktopSetting::Density(DisplayDensity::parse(value)?),
        "settings:appearance:ball-size" => {
            let value = value.parse().ok()?;
            if !fastnote_core::is_valid_ball_size(value) {
                return None;
            }
            DesktopSetting::BallSize(value)
        }
        "settings:appearance:ball-opacity" => {
            let value = value.parse().ok()?;
            if !fastnote_core::is_valid_ball_opacity(value) {
                return None;
            }
            DesktopSetting::BallOpacity(value)
        }
        "settings:autostart" => DesktopSetting::Autostart(boolean(value)?),
        "settings:hotkeys:enabled" => DesktopSetting::HotkeysEnabled(boolean(value)?),
        "settings:tasks:sort" => DesktopSetting::TodaySort(TodaySort::parse(value)?),
        "settings:tasks:unscheduled" => DesktopSetting::TodayShowUnscheduled(boolean(value)?),
        "settings:tasks:completed" => DesktopSetting::TodayShowCompleted(boolean(value)?),
        "settings:tasks:later-collapsed" => DesktopSetting::TodayLaterCollapsed(boolean(value)?),
        _ => return None,
    })
}

fn defaults(group: &str) -> Option<(&'static str, &'static str, Vec<DesktopSetting>)> {
    Some(match group {
        "appearance" => (
            "外观",
            "appearance.defaults",
            DesktopSettings::appearance_defaults(),
        ),
        "tasks" => (
            "任务偏好",
            "tasks.defaults",
            DesktopSettings::task_defaults(),
        ),
        "global" => (
            "全局快捷键",
            "hotkeys.defaults",
            DesktopSettings::shortcut_defaults(true),
        ),
        "local" => (
            "应用内快捷键",
            "shortcuts.defaults",
            DesktopSettings::shortcut_defaults(false),
        ),
        _ => return None,
    })
}

impl Runtime {
    pub(in crate::desktop) fn setting_dialog_resolved(
        &self,
        command: &str,
        outcome: DialogOutcome,
    ) {
        if let Some(group) = command.strip_prefix("settings:reset:") {
            if let Some((_, key, _)) = defaults(group) {
                self.settings_session.borrow_mut().confirmed_reset =
                    (outcome == DialogOutcome::Confirmed).then_some(key);
            }
        }
    }

    pub(in crate::desktop) fn handle_setting_action(self: &Rc<Self>, action: &str) -> bool {
        if let Some(key) = action.strip_prefix("settings:binding:edit:") {
            if let Some(command) = ShortcutCommand::from_key(key) {
                self.begin_shortcut_edit(command);
            }
            return true;
        }
        if let Some(key) = action.strip_prefix("settings:binding:clear:") {
            if let Some(command) = ShortcutCommand::from_key(key) {
                self.queue_setting(
                    vec![DesktopSetting::Shortcut(command, String::new())],
                    command.key(),
                    false,
                    false,
                );
            }
            return true;
        }
        if let Some(key) = action.strip_prefix("settings:binding:retry:") {
            if let Some(command) =
                ShortcutCommand::from_key(key).filter(|command| command.is_global())
            {
                if super::super::actions::can_change_desktop(
                    self.ready.get(),
                    self.finished.get(),
                    self.closing.get(),
                    self.busy.get(),
                    self.dialog_blocked(),
                ) && !self.settings_session.borrow().bindings_busy()
                {
                    let succeeded = self
                        .hotkeys
                        .borrow_mut()
                        .retry(&self.settings.borrow(), command);
                    if succeeded {
                        if self
                            .settings_session
                            .borrow()
                            .repairs
                            .contains_key(command.key())
                        {
                            let binding = self.settings.borrow().binding(command).to_owned();
                            self.queue_setting(
                                vec![DesktopSetting::Shortcut(command, binding)],
                                command.key(),
                                false,
                                false,
                            );
                        } else {
                            self.settings_session
                                .borrow_mut()
                                .flow
                                .clear_error(command.key());
                        }
                    } else {
                        self.notice(ToastKind::Error, "组合仍不可用，请修改绑定或稍后重试。");
                    }
                    self.sync_settings();
                }
            }
            return true;
        }
        if let Some(group) = action.strip_prefix("settings:defaults:") {
            if let Some((label, _, _)) = defaults(group) {
                if self.ready.get() && !self.busy.get() && !self.dialog_blocked() {
                    self.emit_ui(UiEffect::Dialog(
                        DialogRequest::new(
                            format!("恢复{label}默认设置？"),
                            "仅恢复这一组已接入的偏好，不修改其它设置或业务数据。",
                            "恢复默认",
                            DialogKind::Destructive,
                        )
                        .with_command(format!("settings:reset:{group}")),
                    ));
                }
            }
            return true;
        }
        if let Some(group) = action.strip_prefix("settings:reset:") {
            if let Some((_, key, changes)) = defaults(group) {
                let allowed = self
                    .settings_session
                    .borrow_mut()
                    .confirmed_reset
                    .take_if(|allowed| *allowed == key)
                    .is_some();
                if allowed {
                    self.queue_setting(changes, key, true, false);
                }
            }
            return true;
        }
        let projected = self
            .settings_session
            .borrow()
            .flow
            .project(&self.settings.borrow());
        if let Some(change) = parse_change(action, &projected) {
            let key = change.key();
            self.queue_setting(
                vec![change],
                key,
                false,
                action == "settings:tasks:reveal-unscheduled",
            );
            return true;
        }
        if action.starts_with("settings:") {
            self.notice(ToastKind::Error, "设置选项无效，请重新选择。");
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sort_actions_remain_typed_after_moving_to_the_shared_setting_router() {
        let settings = DesktopSettings::default();
        for (value, sort) in [
            ("priority", TodaySort::Priority),
            ("due_date", TodaySort::DueDate),
            ("created_desc", TodaySort::CreatedDescending),
        ] {
            assert_eq!(
                parse_change(&format!("settings:tasks:sort:{value}"), &settings),
                Some(DesktopSetting::TodaySort(sort))
            );
        }
        assert_eq!(
            parse_change("settings:tasks:reveal-unscheduled", &settings),
            Some(DesktopSetting::TodayShowUnscheduled(true))
        );
    }

    #[test]
    fn test_visibility_actions_accept_only_supported_groups_and_strict_boolean_values() {
        let settings = DesktopSettings::default();
        for (group, setting) in [
            (
                "unscheduled",
                DesktopSetting::TodayShowUnscheduled as fn(bool) -> DesktopSetting,
            ),
            ("completed", DesktopSetting::TodayShowCompleted),
            ("later-collapsed", DesktopSetting::TodayLaterCollapsed),
        ] {
            for shown in [false, true] {
                assert_eq!(
                    parse_change(&format!("settings:tasks:{group}:{shown}"), &settings),
                    Some(setting(shown))
                );
            }
        }
        for invalid in [
            "navigate:设置?section=task-preferences",
            "settings:tasks:",
            "settings:tasks:sort:created",
            "settings:tasks:sort:priority:true",
            "settings:tasks:waiting:1",
            "settings:tasks:waiting:true",
            "settings:tasks:in-progress:true",
            "settings:tasks:unscheduled:True",
            "settings:tasks:completed:false:extra",
            "settings:tasks:overdue:false",
            "settings:tasks:tomorrow:false",
            "settings:tasks:due-today:false",
            "settings:tasks:reveal-unscheduled:false",
        ] {
            assert_eq!(parse_change(invalid, &settings), None, "{invalid}");
        }
    }

    #[test]
    fn test_setting_actions_use_only_registered_keys_and_legal_values() {
        let settings = DesktopSettings::default();
        assert_eq!(
            parse_change("settings:tasks:later-collapsed:false", &settings),
            Some(DesktopSetting::TodayLaterCollapsed(false))
        );
        assert_eq!(
            parse_change("settings:appearance:ball-size:52", &settings),
            Some(DesktopSetting::BallSize(52))
        );
        assert_eq!(
            parse_change("settings:autostart:true", &settings),
            Some(DesktopSetting::Autostart(true))
        );
        assert_eq!(
            parse_change("settings:autostart:false", &settings),
            Some(DesktopSetting::Autostart(false))
        );
        for action in [
            "settings:appearance:ball-size:50",
            "settings:appearance:ball-opacity:99",
            "settings:tasks:completed:1",
            "settings:theme-id:mint",
            "settings:autostart:yes",
        ] {
            assert_eq!(parse_change(action, &settings), None);
        }
    }
    #[test]
    fn test_appearance_defaults_include_theme_style_but_not_entry_or_device_keys() {
        let (_, _, appearance) = defaults("appearance").unwrap();
        assert!(appearance
            .iter()
            .any(|change| matches!(change, DesktopSetting::ThemeId(ThemeId::ClassicBlue))));
        for group in ["tasks", "global", "local"] {
            let (_, _, changes) = defaults(group).unwrap();
            assert!(!changes
                .iter()
                .any(|change| change.key() == "appearance.theme_id"));
        }
        for group in ["appearance", "tasks", "global", "local"] {
            let (_, _, changes) = defaults(group).unwrap();
            assert!(!changes.iter().any(|change| matches!(
                change.key(),
                "general.autostart" | "general.entry_mode" | "appearance.ball_position"
            )));
        }
        assert!(defaults("all").is_none());
    }

    #[test]
    fn test_theme_style_action_is_strict_and_independent_from_appearance_mode() {
        let settings = DesktopSettings::default();
        for id in ThemeId::ALL {
            assert_eq!(
                parse_change(
                    &format!("settings:appearance:theme:{}", id.as_str()),
                    &settings
                ),
                Some(DesktopSetting::ThemeId(id))
            );
        }
        for invalid in [
            "settings:appearance:theme:",
            "settings:appearance:theme:Mint",
            "settings:appearance:theme:classic-blue",
            "settings:appearance:theme:#2E6BE6",
            "settings:theme-id:mint",
        ] {
            assert_eq!(parse_change(invalid, &settings), None, "{invalid}");
        }
        assert_eq!(
            parse_change("desktop:theme:dark", &settings),
            Some(DesktopSetting::Theme(ThemeMode::Dark))
        );
    }
}
