use fastnote_core::{DesktopSettings, ShortcutCommand, ShortcutError};

use super::{
    bindings, GlobalHotkeys, HotkeyBackend, PreparedHotkeys, RegistrationError, RegistrationStatus,
    GLOBAL_COUNT,
};

impl<B: HotkeyBackend> GlobalHotkeys<B> {
    pub(in crate::desktop::settings) fn prepare(
        &mut self,
        before: &DesktopSettings,
        after: &DesktopSettings,
        reset: bool,
    ) -> Result<PreparedHotkeys<B::Handle>, RegistrationError> {
        self.prepare_for(before, after, reset, None)
    }

    pub(in crate::desktop::settings) fn prepare_binding(
        &mut self,
        before: &DesktopSettings,
        after: &DesktopSettings,
        command: ShortcutCommand,
    ) -> Result<PreparedHotkeys<B::Handle>, RegistrationError> {
        self.prepare_for(before, after, false, Some(command))
    }

    fn prepare_for(
        &mut self,
        before: &DesktopSettings,
        after: &DesktopSettings,
        reset: bool,
        retry: Option<ShortcutCommand>,
    ) -> Result<PreparedHotkeys<B::Handle>, RegistrationError> {
        if !self.release_strays() {
            return Err(RegistrationError::Release);
        }
        let next = bindings(after);
        let enabled_changed = before.hotkeys_enabled != after.hotkeys_enabled;
        let mut prepared = PreparedHotkeys {
            fresh: std::array::from_fn(|_| None),
            previous_bindings: self.bindings.clone(),
            previous_statuses: self.statuses,
            previous_active: std::array::from_fn(|i| self.active[i].is_some()),
            next_bindings: next.clone(),
            next_statuses: self.statuses,
            replace: std::array::from_fn(|i| {
                reset
                    || enabled_changed
                    || next[i] != self.bindings[i]
                    || (retry == Some(ShortcutCommand::GLOBAL[i])
                        && self.active[i].is_none()
                        && after.hotkeys_enabled
                        && !next[i].is_empty())
            }),
            removed: [false; GLOBAL_COUNT],
        };
        let partial = enabled_changed && after.hotkeys_enabled && !reset;
        // 恢复默认可能与另一条旧绑定占用相同组合，先释放整组待替换项。
        for (index, value) in next.iter().enumerate() {
            if prepared.replace[index] && (reset || !after.hotkeys_enabled || value.is_empty()) {
                if let Some(handle) = self.active[index].as_mut() {
                    if self.backend.unregister(handle).is_err() {
                        self.rollback(&mut prepared)?;
                        return Err(RegistrationError::Release);
                    }
                    self.active[index].take();
                    prepared.removed[index] = true;
                }
            }
        }
        for (index, value) in next.iter().enumerate() {
            if !prepared.replace[index] {
                continue;
            }
            prepared.next_statuses[index] = if !after.hotkeys_enabled {
                RegistrationStatus::Disabled
            } else if value.is_empty() {
                RegistrationStatus::Unset
            } else if let Err(error) =
                fastnote_core::validate_shortcut(after, ShortcutCommand::GLOBAL[index], value)
            {
                if !partial {
                    self.rollback(&mut prepared)?;
                    return Err(RegistrationError::Unavailable);
                }
                match error {
                    ShortcutError::Conflict(other) => RegistrationStatus::Conflict(other),
                    _ => RegistrationStatus::Unavailable,
                }
            } else {
                match self.backend.register(value) {
                    Ok(handle) => {
                        prepared.fresh[index] = Some(handle);
                        RegistrationStatus::Registered
                    }
                    Err(error) if partial => {
                        let _ = error;
                        RegistrationStatus::Unavailable
                    }
                    Err(error) => {
                        self.rollback(&mut prepared)?;
                        return Err(error);
                    }
                }
            };
        }
        Ok(prepared)
    }
}
