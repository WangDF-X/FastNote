mod prepare;
#[cfg(test)]
mod tests;

use fastnote_core::{DesktopSettings, ShortcutCommand, ShortcutError};
use fastnote_platform::WindowsHotkey;

const GLOBAL_COUNT: usize = ShortcutCommand::GLOBAL.len();

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::desktop) enum RegistrationError {
    Unavailable,
    Release,
    Rollback,
}

pub(in crate::desktop) trait HotkeyBackend {
    type Handle;
    fn register(&mut self, value: &str) -> Result<Self::Handle, RegistrationError>;
    fn unregister(&mut self, handle: &mut Self::Handle) -> Result<(), RegistrationError>;
    fn id(handle: &Self::Handle) -> Option<u32>;
}

#[derive(Default)]
pub(in crate::desktop) struct NativeHotkeys;

impl HotkeyBackend for NativeHotkeys {
    type Handle = WindowsHotkey;
    fn register(&mut self, value: &str) -> Result<WindowsHotkey, RegistrationError> {
        WindowsHotkey::register(value).map_err(|error| {
            tracing::warn!(
                error_kind = error.diagnostic_kind(),
                native_code = error.native_code(),
                "global hotkey registration failed"
            );
            RegistrationError::Unavailable
        })
    }
    fn unregister(&mut self, handle: &mut WindowsHotkey) -> Result<(), RegistrationError> {
        handle.unregister().map_err(|error| {
            tracing::warn!(
                error_kind = error.diagnostic_kind(),
                native_code = error.native_code(),
                "global hotkey release failed"
            );
            RegistrationError::Release
        })
    }
    fn id(handle: &WindowsHotkey) -> Option<u32> {
        handle.id()
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::desktop) enum RegistrationStatus {
    #[default]
    Disabled,
    Unset,
    Registered,
    Unavailable,
    Conflict(ShortcutCommand),
}

impl RegistrationStatus {
    pub(in crate::desktop) fn label(self) -> &'static str {
        match self {
            Self::Disabled => "已禁用",
            Self::Unset => "未设置",
            Self::Registered => "已注册",
            Self::Unavailable | Self::Conflict(_) => "组合不可用",
        }
    }
    pub(in crate::desktop) fn error(self) -> String {
        match self {
            Self::Unavailable => "组合不可用，可能被系统或其它应用占用，请修改或重试。".to_owned(),
            Self::Conflict(command) => {
                format!("与“{}”的组合重复，请修改其中一项。", command.label())
            }
            _ => String::new(),
        }
    }
}

/// 系统注册状态不等于数据库偏好；业务事件仅匹配已确认的 active 句柄。
pub(in crate::desktop) struct GlobalHotkeys<B: HotkeyBackend = NativeHotkeys> {
    backend: B,
    active: [Option<B::Handle>; GLOBAL_COUNT],
    bindings: [String; GLOBAL_COUNT],
    statuses: [RegistrationStatus; GLOBAL_COUNT],
    strays: Vec<B::Handle>,
}

pub(super) struct PreparedHotkeys<H> {
    fresh: [Option<H>; GLOBAL_COUNT],
    previous_bindings: [String; GLOBAL_COUNT],
    previous_statuses: [RegistrationStatus; GLOBAL_COUNT],
    previous_active: [bool; GLOBAL_COUNT],
    next_bindings: [String; GLOBAL_COUNT],
    next_statuses: [RegistrationStatus; GLOBAL_COUNT],
    replace: [bool; GLOBAL_COUNT],
    removed: [bool; GLOBAL_COUNT],
}

impl<B: HotkeyBackend + Default> Default for GlobalHotkeys<B> {
    fn default() -> Self {
        Self::new(B::default())
    }
}

impl<B: HotkeyBackend> GlobalHotkeys<B> {
    pub(super) fn new(backend: B) -> Self {
        Self {
            backend,
            active: std::array::from_fn(|_| None),
            bindings: Default::default(),
            statuses: Default::default(),
            strays: Vec::new(),
        }
    }

    pub(in crate::desktop) fn initialize(&mut self, settings: &DesktopSettings) {
        self.stop();
        self.bindings = bindings(settings);
        for (index, command) in ShortcutCommand::GLOBAL.into_iter().enumerate() {
            self.statuses[index] = if !settings.hotkeys_enabled {
                RegistrationStatus::Disabled
            } else if self.bindings[index].is_empty() {
                RegistrationStatus::Unset
            } else {
                match fastnote_core::validate_shortcut(settings, command, &self.bindings[index]) {
                    Ok(()) => self.register_index(index),
                    Err(ShortcutError::Conflict(other)) => RegistrationStatus::Conflict(other),
                    Err(_) => RegistrationStatus::Unavailable,
                }
            };
        }
    }

    fn register_index(&mut self, index: usize) -> RegistrationStatus {
        match self.backend.register(&self.bindings[index]) {
            Ok(handle) => {
                self.active[index] = Some(handle);
                RegistrationStatus::Registered
            }
            Err(_) => RegistrationStatus::Unavailable,
        }
    }

    pub(super) fn retry(&mut self, settings: &DesktopSettings, command: ShortcutCommand) -> bool {
        if !command.is_global() || !settings.hotkeys_enabled || !self.release_strays() {
            return false;
        }
        let index = command.index();
        if self.active[index].is_none() {
            self.bindings[index] = settings.binding(command).to_owned();
            self.statuses[index] = if self.bindings[index].is_empty() {
                RegistrationStatus::Unset
            } else {
                match fastnote_core::validate_shortcut(settings, command, &self.bindings[index]) {
                    Ok(()) => self.register_index(index),
                    Err(ShortcutError::Conflict(other)) => RegistrationStatus::Conflict(other),
                    Err(_) => RegistrationStatus::Unavailable,
                }
            };
        }
        self.statuses[index].error().is_empty()
    }

    pub(in crate::desktop) fn action(&self, id: u32) -> Option<ShortcutCommand> {
        self.active
            .iter()
            .position(|handle| {
                handle
                    .as_ref()
                    .is_some_and(|handle| B::id(handle) == Some(id))
            })
            .map(|index| ShortcutCommand::GLOBAL[index])
    }

    pub(in crate::desktop) fn status(&self, command: ShortcutCommand) -> RegistrationStatus {
        self.statuses[command.index()]
    }

    pub(in crate::desktop) fn all_failed(&self) -> bool {
        self.active.iter().all(Option::is_none)
            && self.statuses.iter().any(|status| {
                matches!(
                    status,
                    RegistrationStatus::Unavailable | RegistrationStatus::Conflict(_)
                )
            })
    }

    pub(in crate::desktop) fn stop(&mut self) {
        for handle in &mut self.active {
            if let Some(handle) = handle.take() {
                self.strays.push(handle);
            }
        }
        self.release_strays();
    }

    fn release_strays(&mut self) -> bool {
        let pending = std::mem::take(&mut self.strays);
        for mut handle in pending {
            if self.backend.unregister(&mut handle).is_err() {
                self.strays.push(handle);
            }
        }
        self.strays.is_empty()
    }

    pub(super) fn commit(
        &mut self,
        prepared: &mut PreparedHotkeys<B::Handle>,
    ) -> Result<(), RegistrationError> {
        // 先释放所有旧项，再发布新句柄，任何失败都仍可按 prepared 完整补偿。
        for index in 0..GLOBAL_COUNT {
            if prepared.replace[index] && !prepared.removed[index] && self.active[index].is_some() {
                if let Some(handle) = self.active[index].as_mut() {
                    self.backend.unregister(handle)?;
                }
                self.active[index].take();
                prepared.removed[index] = true;
            }
        }
        for index in 0..GLOBAL_COUNT {
            if prepared.replace[index] {
                self.active[index] = prepared.fresh[index].take();
            }
        }
        self.bindings = prepared.next_bindings.clone();
        self.statuses = prepared.next_statuses;
        Ok(())
    }

    pub(super) fn rollback(
        &mut self,
        prepared: &mut PreparedHotkeys<B::Handle>,
    ) -> Result<(), RegistrationError> {
        let mut failed = false;
        for handle in &mut prepared.fresh {
            if let Some(mut handle) = handle.take() {
                if self.backend.unregister(&mut handle).is_err() {
                    self.strays.push(handle);
                    failed = true;
                }
            }
        }
        self.bindings = prepared.previous_bindings.clone();
        self.statuses = prepared.previous_statuses;
        for index in 0..GLOBAL_COUNT {
            if prepared.removed[index] && prepared.previous_active[index] {
                let status = self.register_index(index);
                failed |= status != RegistrationStatus::Registered;
                self.statuses[index] = status;
            }
        }
        if failed {
            Err(RegistrationError::Rollback)
        } else {
            Ok(())
        }
    }
}

fn bindings(settings: &DesktopSettings) -> [String; GLOBAL_COUNT] {
    std::array::from_fn(|index| settings.binding(ShortcutCommand::GLOBAL[index]).to_owned())
}
