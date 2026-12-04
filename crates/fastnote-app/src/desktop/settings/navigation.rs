use crate::{desktop::runtime::Runtime, routing::SettingsSection};
use slint::{ComponentHandle, Timer};
use std::time::Duration;

/// 只有七个轻量滚动值和最近数据子页；不写数据库，也不保留页面实例。
pub(super) struct SettingsPageSession {
    scroll: [f32; 7],
    data: SettingsSection,
}

impl Default for SettingsPageSession {
    fn default() -> Self {
        Self {
            scroll: [0.0; 7],
            data: SettingsSection::Storage,
        }
    }
}

fn index(section: SettingsSection) -> usize {
    match section {
        SettingsSection::General => 0,
        SettingsSection::Hotkeys => 1,
        SettingsSection::TaskPreferences => 2,
        SettingsSection::Storage => 3,
        SettingsSection::Backup => 4,
        SettingsSection::ImportExport => 5,
        SettingsSection::About => 6,
    }
}

impl SettingsPageSession {
    pub(super) fn data_section(&self) -> &'static str {
        self.data.value()
    }
    fn capture(&mut self, section: SettingsSection, value: f32) {
        if value.is_finite() {
            self.scroll[index(section)] = value.min(0.0);
        }
    }
    fn restore(&mut self, section: SettingsSection) -> f32 {
        if matches!(
            section,
            SettingsSection::Storage | SettingsSection::Backup | SettingsSection::ImportExport
        ) {
            self.data = section;
        }
        self.scroll[index(section)]
    }
}

impl Runtime {
    pub(in crate::desktop) fn settings_data_section(&self) -> &'static str {
        self.settings_session.borrow().page.data_section()
    }
    pub(in crate::desktop) fn capture_settings_scroll(&self) {
        let state = self
            .with_ui(|ui| {
                let window = ui.shell.component();
                (window.get_current_page() == "设置" && window.get_desktop_state() == 1).then(
                    || {
                        (
                            SettingsSection::from_value(window.get_settings_section().as_str()),
                            window.get_settings_scroll_y(),
                        )
                    },
                )
            })
            .flatten();
        if let Some((Some(section), value)) = state {
            self.settings_session
                .borrow_mut()
                .page
                .capture(section, value);
        }
    }

    pub(in crate::desktop) fn restore_settings_scroll(&self, section: &str) {
        let Some(section) = SettingsSection::from_value(section) else {
            return;
        };
        let (value, data) = {
            let mut session = self.settings_session.borrow_mut();
            let value = session.page.restore(section);
            (value, session.page.data_section())
        };
        let target = self.with_ui(|ui| {
            let window = ui.shell.component();
            window.set_settings_data_section(data.into());
            let token = window.get_settings_scroll_token().wrapping_add(1);
            window.set_settings_scroll_token(token);
            (window.as_weak(), token)
        });
        if let Some((target, token)) = target {
            Timer::single_shot(Duration::ZERO, move || {
                if let Some(window) = target.upgrade() {
                    // 路由先安装新页，再恢复；迟到恢复不能滚动另一页。
                    if window.get_settings_scroll_token() == token
                        && window.get_current_page() == "设置"
                        && window.get_desktop_state() == 1
                        && window.get_settings_section().as_str() == section.value()
                    {
                        window.set_settings_scroll_y(value);
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_scroll_and_data_subpage_are_independent_and_process_local() {
        let mut session = SettingsPageSession::default();
        session.capture(SettingsSection::General, -120.0);
        session.capture(SettingsSection::Hotkeys, -300.0);
        assert_eq!(session.restore(SettingsSection::General), -120.0);
        assert_eq!(session.restore(SettingsSection::Hotkeys), -300.0);
        session.restore(SettingsSection::Backup);
        session.restore(SettingsSection::General);
        assert_eq!(session.data_section(), "backup");
        assert_eq!(
            SettingsPageSession::default().restore(SettingsSection::General),
            0.0
        );
        session.capture(SettingsSection::General, f32::NAN);
        assert_eq!(session.restore(SettingsSection::General), -120.0);
    }
}
