//! SET-01–03：进程内设置会话与同一 DB worker 的即时保存闭环。

mod actions;
mod autostart;
mod density;
mod flow;
mod global;
pub(super) mod hotkeys;
mod keyboard;
mod navigation;
mod projection;
mod repair;
mod replies;

use std::collections::HashMap;
use std::rc::Rc;

use fastnote_core::{DesktopSetting, DesktopSettings, EntryMode, ShortcutCommand};
use fastnote_platform::WindowsHotkey;
use fastnote_ui::ToastKind;
use slint::ComponentHandle;

use super::runtime::Runtime;
use flow::SettingFlow;
use hotkeys::PreparedHotkeys;
use navigation::SettingsPageSession;

#[derive(Clone, Copy, Eq, PartialEq)]
enum WritePhase {
    Queued,
    Saving,
    Compensating,
}

enum PreparedSetting {
    Entry(Option<EntryMode>),
    /// 写入前的系统启动项原文；`None` 表示原先未注册。
    Autostart(Option<String>),
    Hotkeys(Box<PreparedHotkeys<WindowsHotkey>>),
}

struct SettingRequest {
    changes: Vec<DesktopSetting>,
    previous: Vec<DesktopSetting>,
    error_key: &'static str,
    phase: WritePhase,
    reset: bool,
    reveal_unscheduled: bool,
    prepared: Option<PreparedSetting>,
    failure: Option<String>,
    origin: Option<(u64, String, String)>,
}

struct ShortcutEdit {
    command: ShortcutCommand,
    draft: String,
    error: String,
}

#[derive(Default)]
pub(super) struct SettingsSession {
    flow: SettingFlow,
    requests: HashMap<u64, SettingRequest>,
    page: SettingsPageSession,
    edit: Option<ShortcutEdit>,
    repairs: HashMap<&'static str, DesktopSetting>,
    confirmed_reset: Option<&'static str>,
}

impl SettingsSession {
    pub(super) fn pending(&self) -> bool {
        self.flow.pending()
    }

    fn bindings_busy(&self) -> bool {
        self.requests
            .values()
            .any(|request| request.changes.iter().any(is_binding))
    }

    fn preview(&self, confirmed: &DesktopSettings) -> DesktopSettings {
        let projected = self.flow.project(confirmed);
        let mut result = confirmed.clone();
        for (id, request) in self.requests.iter().filter(|(id, request)| {
            !request.reset
                && request.changes.len() == 1
                && self.flow.latest(request.changes[0].key()) == Some(**id)
        }) {
            let _ = id;
            match request.changes.first() {
                Some(DesktopSetting::Theme(_)) => result.theme = projected.theme,
                Some(DesktopSetting::ThemeId(_)) => result.theme_id = projected.theme_id,
                Some(DesktopSetting::Density(_)) => result.density = projected.density,
                _ => {}
            }
        }
        result
    }
}

fn is_binding(change: &DesktopSetting) -> bool {
    matches!(
        change,
        DesktopSetting::Shortcut(_, _) | DesktopSetting::HotkeysEnabled(_)
    )
}

fn is_platform(change: &DesktopSetting) -> bool {
    matches!(
        change,
        DesktopSetting::EntryMode(_)
            | DesktopSetting::Autostart(_)
            | DesktopSetting::HotkeysEnabled(_)
    ) || matches!(change, DesktopSetting::Shortcut(command, _) if command.is_global())
}

fn conflicts(left: &[DesktopSetting], right: &[DesktopSetting]) -> bool {
    if left.iter().any(is_binding) && right.iter().any(is_binding) {
        return true;
    }
    let overlap = left
        .iter()
        .any(|a| right.iter().any(|b| a.key() == b.key()));
    overlap && (left.len() > 1 || right.len() > 1 || left.iter().chain(right).any(is_platform))
}

impl Runtime {
    pub(super) fn queue_setting(
        self: &Rc<Self>,
        changes: Vec<DesktopSetting>,
        error_key: &'static str,
        reset: bool,
        reveal_unscheduled: bool,
    ) -> bool {
        if !super::actions::can_change_desktop(
            self.ready.get(),
            self.finished.get(),
            self.closing.get(),
            self.busy.get(),
            !reset && self.dialog_blocked(),
        ) || changes.is_empty()
        {
            return false;
        }
        let mut candidate = self
            .settings_session
            .borrow()
            .flow
            .project(&self.settings.borrow());
        for change in &changes {
            candidate.apply(change);
        }
        for change in &changes {
            if let DesktopSetting::Shortcut(command, value) = change {
                if let Err(error) = fastnote_core::validate_shortcut(&candidate, *command, value) {
                    self.setting_error(error_key, keyboard::shortcut_error(error));
                    return false;
                }
            }
        }
        let unchanged = changes.iter().all(|change| {
            !super::actions::should_write_preference(
                change,
                &self.settings.borrow().value(change),
                self.entry.get(),
                self.settings_session
                    .borrow()
                    .repairs
                    .contains_key(change.key()),
            )
        });
        let entry_retry = changes.iter().any(|change| matches!(change, DesktopSetting::EntryMode(mode) if self.entry.get() != Some(*mode)));
        let hotkey_retry = changes.iter().any(|change| matches!(change, DesktopSetting::Shortcut(command, value)
            if command.is_global() && !value.is_empty() && self.settings.borrow().hotkeys_enabled
                && self.hotkeys.borrow().status(*command) != hotkeys::RegistrationStatus::Registered));
        // 系统项在会话内被外部改动时，再次点击同一状态也要重新写入。
        let autostart_retry = changes.iter().any(|change| {
            let DesktopSetting::Autostart(value) = change else {
                return false;
            };
            matches!(
                fastnote_platform::autostart_status(),
                Ok(status) if (status == fastnote_platform::AutostartStatus::Enabled) != *value
            )
        });
        if unchanged
            && !reset
            && !entry_retry
            && !hotkey_retry
            && !autostart_retry
            && !changes
                .iter()
                .any(|change| self.settings_session.borrow().flow.busy(change.key()))
        {
            self.settings_session
                .borrow_mut()
                .flow
                .clear_error(error_key);
            if reveal_unscheduled {
                self.tasks.borrow_mut().request_unscheduled_reveal();
                self.request_today();
            }
            self.sync_settings();
            return true;
        }
        let id = self.next_id.get();
        let Some(next) = id.checked_add(1) else {
            self.setting_error(error_key, "保存请求编号已用尽，请重启应用。".to_owned());
            return false;
        };
        self.next_id.set(next);
        let origin = self.with_ui(|ui| {
            let window = ui.shell.component();
            (
                self.ui_epoch.get().session().unwrap_or(0),
                window.get_settings_section().to_string(),
                window
                    .global::<fastnote_ui::ShellFocus>()
                    .get_anchor()
                    .to_string(),
            )
        });
        {
            let mut session = self.settings_session.borrow_mut();
            let replaced: Vec<_> = session
                .requests
                .iter()
                .filter_map(|(old_id, request)| {
                    (request.phase == WritePhase::Queued && request.error_key == error_key)
                        .then_some(*old_id)
                })
                .collect();
            for old_id in replaced {
                session.requests.remove(&old_id);
                session.flow.superseded(old_id);
            }
            session.flow.begin(id, &changes, error_key);
            session.requests.insert(
                id,
                SettingRequest {
                    changes,
                    previous: Vec::new(),
                    error_key,
                    phase: WritePhase::Queued,
                    reset,
                    reveal_unscheduled,
                    prepared: None,
                    failure: None,
                    origin,
                },
            );
        }
        self.start_setting_requests();
        self.sync_settings();
        self.settings_session
            .borrow()
            .flow
            .error(error_key)
            .is_empty()
    }

    fn start_setting_requests(self: &Rc<Self>) {
        loop {
            let id = {
                let session = self.settings_session.borrow();
                session
                    .requests
                    .iter()
                    .filter(|(_, request)| request.phase == WritePhase::Queued)
                    .filter(|(id, request)| {
                        !session.requests.iter().any(|(other_id, other)| {
                            other_id != *id
                                && other.phase != WritePhase::Queued
                                && conflicts(&request.changes, &other.changes)
                        })
                    })
                    .map(|(id, _)| *id)
                    .min()
            };
            let Some(id) = id else {
                break;
            };
            let Some(mut request) = self.settings_session.borrow_mut().requests.remove(&id) else {
                break;
            };
            let before = self.settings.borrow().clone();
            request.previous = request
                .changes
                .iter()
                .map(|change| before.value(change))
                .collect();
            let prepared = if let Some(DesktopSetting::EntryMode(mode)) = request.changes.first() {
                let previous = self.entry.get();
                self.change_entry(*mode)
                    .map(|()| Some(PreparedSetting::Entry(previous)))
                    .map_err(|()| "入口切换失败，已恢复原模式，请重试。".to_owned())
            } else if let Some(DesktopSetting::Autostart(value)) = request.changes.first() {
                if !fastnote_platform::autostart_available() {
                    Err("当前为便携或未安装运行，安装后可用。".to_owned())
                } else {
                    // 读取原始命令既用于回滚，也保证状态不可读时不会盲写。
                    fastnote_platform::autostart_command()
                        .map_err(|error| {
                            tracing::warn!(
                                phase = "autostart_read",
                                kind = error.diagnostic_kind(),
                                native_code = error.native_code(),
                                "autostart command unavailable"
                            );
                            "无法读取系统自启状态，暂不能修改开机启动。".to_owned()
                        })
                        .and_then(|previous| {
                            fastnote_platform::set_autostart(*value)
                                .map(|()| Some(PreparedSetting::Autostart(previous)))
                                .map_err(|error| {
                                    tracing::warn!(
                                        phase = "autostart_write",
                                        kind = error.diagnostic_kind(),
                                        native_code = error.native_code(),
                                        "autostart update failed"
                                    );
                                    "系统启动项写入失败，已恢复原设置，请重试。".to_owned()
                                })
                        })
                }
            } else if request.changes.iter().any(is_platform) {
                let mut after = before.clone();
                for change in &request.changes {
                    after.apply(change);
                }
                let prepared =
                    if let [DesktopSetting::Shortcut(command, _)] = request.changes.as_slice() {
                        self.hotkeys
                            .borrow_mut()
                            .prepare_binding(&before, &after, *command)
                    } else {
                        self.hotkeys
                            .borrow_mut()
                            .prepare(&before, &after, request.reset)
                    };
                prepared
                    .map(|prepared| Some(PreparedSetting::Hotkeys(Box::new(prepared))))
                    .map_err(|error| keyboard::registration_error(error).to_owned())
            } else {
                Ok(None)
            };
            match prepared {
                Ok(prepared) => request.prepared = prepared,
                Err(message) => {
                    if matches!(request.changes.first(), Some(DesktopSetting::EntryMode(_)))
                        && self.entry.get().is_none()
                    {
                        self.show_recovery_main("settings_entry_recovery");
                    }
                    self.finish_setting_failure(id, request, message);
                    continue;
                }
            }
            request.phase = WritePhase::Saving;
            let coalesce = request.prepared.is_none()
                && request.changes.len() == 1
                && !request.changes.iter().any(is_binding);
            if self
                .worker
                .save_setting(id, request.changes.clone(), coalesce)
                .is_err()
            {
                let restored = self.rollback_setting(&mut request);
                let message = if restored {
                    "保存队列不可用，设置未修改，请重试。"
                } else {
                    "保存队列不可用，系统状态未能完全恢复，请重试。"
                };
                self.finish_setting_failure(id, request, message.to_owned());
            } else {
                self.settings_session
                    .borrow_mut()
                    .requests
                    .insert(id, request);
            }
        }
    }

    fn rollback_setting(self: &Rc<Self>, request: &mut SettingRequest) -> bool {
        match request.prepared.as_mut() {
            Some(PreparedSetting::Entry(Some(previous))) => self.change_entry(*previous).is_ok(),
            Some(PreparedSetting::Entry(None)) => {
                self.show_recovery_main("settings_entry_rollback");
                false
            }
            Some(PreparedSetting::Autostart(previous)) => {
                fastnote_platform::restore_autostart(previous.as_deref()).is_ok()
            }
            Some(PreparedSetting::Hotkeys(prepared)) => {
                self.hotkeys.borrow_mut().rollback(prepared).is_ok()
            }
            None => true,
        }
    }

    fn setting_error(&self, key: &'static str, message: String) {
        self.settings_session
            .borrow_mut()
            .flow
            .set_error(key, message.clone());
        self.notice(ToastKind::Error, message);
        self.sync_settings();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_only_overlapping_platform_batch_and_binding_operations_conflict() {
        assert!(!conflicts(
            &[DesktopSetting::BallSize(52)],
            &[DesktopSetting::BallSize(96)]
        ));
        assert!(!conflicts(
            &[DesktopSetting::BallSize(52)],
            &[DesktopSetting::BallOpacity(30)]
        ));
        assert!(conflicts(
            &DesktopSettings::appearance_defaults(),
            &[DesktopSetting::BallSize(96)]
        ));
        assert!(conflicts(
            &[DesktopSetting::Shortcut(
                ShortcutCommand::NewNote,
                String::new()
            )],
            &[DesktopSetting::Shortcut(
                ShortcutCommand::SaveCurrent,
                String::new()
            )]
        ));
    }
}
