use fastnote_core::{DesktopSetting, DesktopSettings};

use super::SettingsSession;
use crate::desktop::runtime::Runtime;

impl SettingsSession {
    fn repair_values(&self, confirmed: &DesktopSettings) -> Vec<DesktopSetting> {
        let mut values: Vec<_> = self
            .repairs
            .values()
            .map(|value| confirmed.value(value))
            .collect();
        values.sort_by_key(DesktopSetting::key);
        values
    }
}

impl Runtime {
    /// 平台替换失败且数据库补偿也失败时，保留准确的逐键修复债务，不能只修入口。
    pub(super) fn mark_setting_repair(&self, previous: &[DesktopSetting]) {
        let mut session = self.settings_session.borrow_mut();
        for value in previous {
            session.repairs.insert(value.key(), value.clone());
        }
        self.preference_repair.set(!session.repairs.is_empty());
    }

    pub(in crate::desktop) fn setting_repair_values(&self) -> Vec<DesktopSetting> {
        self.settings_session
            .borrow()
            .repair_values(&self.settings.borrow())
    }

    pub(in crate::desktop) fn clear_setting_repairs(&self, committed: &[DesktopSetting]) {
        let mut session = self.settings_session.borrow_mut();
        for value in committed {
            session.repairs.remove(value.key());
        }
        self.preference_repair.set(!session.repairs.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fastnote_core::ShortcutCommand;
    #[test]
    fn test_failed_compensation_repairs_only_affected_keys_using_latest_confirmed_values() {
        let mut session = SettingsSession::default();
        session.repairs.insert(
            "hotkeys.show_app",
            DesktopSetting::Shortcut(ShortcutCommand::ShowApp, "Ctrl+F12".to_owned()),
        );
        session
            .repairs
            .insert("hotkeys.enabled", DesktopSetting::HotkeysEnabled(false));
        let confirmed = DesktopSettings::default();
        assert_eq!(
            session.repair_values(&confirmed),
            [
                DesktopSetting::HotkeysEnabled(true),
                DesktopSetting::Shortcut(ShortcutCommand::ShowApp, confirmed.show_hotkey.clone())
            ]
        );
        assert!(!session.repairs.contains_key("appearance.theme"));
    }
}
