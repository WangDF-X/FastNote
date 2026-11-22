use std::rc::Rc;

use fastnote_core::{DesktopSetting, ShortcutCommand, ShortcutError};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{hotkeys::RegistrationError, ShortcutEdit};
use crate::desktop::runtime::Runtime;

pub(super) fn shortcut_error(error: ShortcutError) -> String {
    match error {
        ShortcutError::Format => {
            "组合格式无效：全局至少含 Ctrl / Alt / Win；应用内必须含 Ctrl，且主键必须在允许范围内。"
                .to_owned()
        }
        ShortcutError::Reserved => "该组合已保留给文本编辑，不能绑定应用命令。".to_owned(),
        ShortcutError::Conflict(command) => {
            format!("与“{}”的组合重复，请选择其它组合。", command.label())
        }
    }
}

pub(super) fn registration_error(error: RegistrationError) -> &'static str {
    match error {
        RegistrationError::Unavailable => "组合不可用，可能被系统或其它应用占用；原绑定未修改。",
        RegistrationError::Release => "系统未能释放快捷键，原设置未修改，请重试。",
        RegistrationError::Rollback => "系统未能完全恢复原快捷键，原配置保留，请重试或重新启动。",
    }
}

impl Runtime {
    pub(in crate::desktop) fn connect_settings(self: &Rc<Self>) {
        let _ = self.with_ui(|ui| {
            let window = ui.shell.component();
            window.on_resolve_shortcut({
                let weak = self.ui_target();
                move |text, control, alt, shift, meta| {
                    weak.upgrade()
                        .and_then(|runtime| {
                            runtime.resolve_shortcut(&text, control, alt, shift, meta)
                        })
                        .map(|command| command.key().into())
                        .unwrap_or_default()
                }
            });
            window.on_shortcut_captured({
                let weak = self.ui_target();
                move |text, control, alt, shift, meta| {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.capture_shortcut(&text, control, alt, shift, meta);
                    }
                }
            });
            window.on_shortcut_confirmed({
                let weak = self.ui_target();
                move || {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.confirm_shortcut();
                    }
                }
            });
            window.on_shortcut_cancelled({
                let weak = self.ui_target();
                move || {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.cancel_shortcut();
                    }
                }
            });
        });
    }

    pub(in crate::desktop) fn resolve_shortcut(
        &self,
        text: &str,
        control: bool,
        alt: bool,
        shift: bool,
        meta: bool,
    ) -> Option<ShortcutCommand> {
        if !self.ready.get() || self.finished.get() || self.closing.get() {
            return None;
        }
        let key = fastnote_ui::shortcut_key(text, shift)?;
        let value = fastnote_core::capture_shortcut(
            ShortcutCommand::SaveCurrent,
            &key,
            control,
            alt,
            shift,
            meta,
        )
        .ok()?;
        fastnote_core::resolve_shortcut(&self.settings.borrow(), &value)
    }

    pub(super) fn begin_shortcut_edit(&self, command: ShortcutCommand) {
        if !self.ready.get()
            || self.busy.get()
            || self.dialog_blocked()
            || self.settings_session.borrow().bindings_busy()
        {
            return;
        }
        self.settings_session.borrow_mut().edit = Some(ShortcutEdit {
            command,
            draft: String::new(),
            error: String::new(),
        });
        let current = fastnote_core::shortcut_label(self.settings.borrow().binding(command));
        let _ = self.with_ui(|ui| {
            let window = ui.shell.component();
            window.set_shortcut_edit_label(command.label().into());
            window.set_shortcut_edit_current(if current.is_empty() {
                "未设置".into()
            } else {
                current.into()
            });
            window.set_shortcut_edit_draft("".into());
            window.set_shortcut_edit_error("".into());
            window.set_shortcut_edit_valid(false);
            window.set_shortcut_dialog_open(true);
        });
    }

    fn capture_shortcut(&self, text: &str, control: bool, alt: bool, shift: bool, meta: bool) {
        if self
            .with_ui(|ui| ui.shell.component().get_ime_composing())
            .unwrap_or(true)
        {
            return;
        }
        let command = self
            .settings_session
            .borrow()
            .edit
            .as_ref()
            .map(|edit| edit.command);
        let Some(command) = command else {
            return;
        };
        let result = fastnote_ui::shortcut_key(text, shift)
            .ok_or(ShortcutError::Format)
            .and_then(|key| {
                fastnote_core::capture_shortcut(command, &key, control, alt, shift, meta)
            })
            .and_then(|value| {
                fastnote_core::validate_shortcut(&self.settings.borrow(), command, &value)?;
                Ok(value)
            });
        self.apply_captured_shortcut(result);
    }

    fn apply_captured_shortcut(&self, result: Result<String, ShortcutError>) {
        let (draft, error) = match result {
            Ok(value) => (value, String::new()),
            Err(error) => (String::new(), shortcut_error(error)),
        };
        if let Some(edit) = self.settings_session.borrow_mut().edit.as_mut() {
            edit.draft = draft.clone();
            edit.error = error.clone();
        }
        let _ = self.with_ui(|ui| {
            let window = ui.shell.component();
            window.set_shortcut_edit_draft(fastnote_core::shortcut_label(&draft).into());
            window.set_shortcut_edit_valid(!draft.is_empty() && error.is_empty());
            window.set_shortcut_edit_error(error.into());
        });
    }

    /// Windows 把已注册组合作为 WM_HOTKEY 投递；录入弹窗打开时只捕获，不执行命令。
    pub(in crate::desktop) fn capture_registered_shortcut(&self, pressed: ShortcutCommand) -> bool {
        let editing = self
            .settings_session
            .borrow()
            .edit
            .as_ref()
            .map(|edit| edit.command);
        let Some(command) = editing else {
            return false;
        };
        if self.ime_composing() {
            return true;
        }
        let value = self.settings.borrow().binding(pressed).to_owned();
        let parts: Vec<_> = value.split('+').collect();
        let result = parts
            .last()
            .ok_or(ShortcutError::Format)
            .and_then(|key| {
                fastnote_core::capture_shortcut(
                    command,
                    key,
                    parts.contains(&"Ctrl"),
                    parts.contains(&"Alt"),
                    parts.contains(&"Shift"),
                    parts.contains(&"Super"),
                )
            })
            .and_then(|value| {
                fastnote_core::validate_shortcut(&self.settings.borrow(), command, &value)?;
                Ok(value)
            });
        self.apply_captured_shortcut(result);
        true
    }

    pub(in crate::desktop) fn ime_composing(&self) -> bool {
        self.with_ui(|ui| ui.shell.component().get_ime_composing())
            .unwrap_or(false)
            || self.capture_composing()
    }

    fn confirm_shortcut(self: &Rc<Self>) {
        let candidate = self
            .settings_session
            .borrow()
            .edit
            .as_ref()
            .filter(|edit| !edit.draft.is_empty() && edit.error.is_empty())
            .map(|edit| (edit.command, edit.draft.clone()));
        let Some((command, value)) = candidate else {
            return;
        };
        let _ = self.with_ui(|ui| {
            ui.shell.component().set_shortcut_dialog_open(false);
            ui.shell
                .component()
                .global::<fastnote_ui::ShellFocus>()
                .set_anchor(format!("settings:binding:edit:{}", command.key()).into());
        });
        if self.queue_setting(
            vec![DesktopSetting::Shortcut(command, value)],
            command.key(),
            false,
            false,
        ) {
            self.settings_session.borrow_mut().edit = None;
            let _ = self.with_ui(|ui| ui.shell.component().invoke_restore_task_focus());
        } else {
            let error = self
                .settings_session
                .borrow()
                .flow
                .error(command.key())
                .to_owned();
            let _ = self.with_ui(|ui| {
                ui.shell.component().set_shortcut_edit_error(error.into());
                ui.shell.component().set_shortcut_dialog_open(true);
            });
        }
    }

    fn cancel_shortcut(&self) {
        let edit = self.settings_session.borrow_mut().edit.take();
        let _ = self.with_ui(|ui| {
            let window = ui.shell.component();
            window.set_shortcut_dialog_open(false);
            window.set_shortcut_edit_draft("".into());
            window.set_shortcut_edit_error("".into());
            if let Some(edit) = edit {
                window
                    .global::<fastnote_ui::ShellFocus>()
                    .set_anchor(format!("settings:binding:edit:{}", edit.command.key()).into());
            }
            window.invoke_restore_task_focus();
        });
    }

    pub(in crate::desktop) fn sync_shortcut_hints(&self) {
        let settings = self.settings.borrow();
        let entries = [
            ("打开主界面", ShortcutCommand::ShowApp),
            ("今日任务", ShortcutCommand::OpenToday),
            ("日历", ShortcutCommand::OpenCalendar),
            ("小记", ShortcutCommand::OpenNotes),
            ("日记", ShortcutCommand::OpenJournal),
            ("计划板", ShortcutCommand::OpenPlans),
            ("设置", ShortcutCommand::OpenSettings),
        ];
        let values: Vec<_> = entries
            .iter()
            .map(|(label, command)| {
                (
                    *label,
                    fastnote_core::shortcut_label(settings.binding(*command)),
                )
            })
            .collect();
        if let Some(tray) = self.tray.borrow().as_ref() {
            tray.set_shortcut_hints(
                &values
                    .iter()
                    .map(|(label, value)| (*label, value.as_str()))
                    .collect::<Vec<_>>(),
            );
        }
        let mut hints: Vec<slint::SharedString> = values
            .iter()
            .map(|(_, value)| value.clone().into())
            .collect();
        hints.extend([
            slint::SharedString::default(),
            slint::SharedString::default(),
        ]);
        self.menu
            .set_shortcut_hints(ModelRc::new(VecModel::from(hints)));
    }
}
