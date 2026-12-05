use std::collections::HashMap;

use fastnote_core::{DesktopSetting, DesktopSettings};

/// SET-01 §4.1：每键最新意图、提交代次与错误独立，离页不销毁。
#[derive(Default)]
pub(super) struct SettingFlow {
    latest: HashMap<&'static str, u64>,
    confirmed: HashMap<&'static str, u64>,
    drafts: HashMap<&'static str, DesktopSetting>,
    errors: HashMap<&'static str, String>,
    /// None 表示比在途请求更新的本地校验错误，不允许旧回包清除。
    error_sources: HashMap<&'static str, Option<u64>>,
    pending: HashMap<u64, Vec<&'static str>>,
}

impl SettingFlow {
    pub(super) fn begin(&mut self, id: u64, changes: &[DesktopSetting], error_key: &'static str) {
        let keys: Vec<_> = changes.iter().map(DesktopSetting::key).collect();
        for change in changes {
            self.latest.insert(change.key(), id);
            self.drafts.insert(change.key(), change.clone());
            self.errors.remove(change.key());
            self.error_sources.insert(change.key(), Some(id));
        }
        self.errors.remove(error_key);
        self.error_sources.insert(error_key, Some(id));
        self.pending.insert(id, keys);
    }

    pub(super) fn project(&self, confirmed: &DesktopSettings) -> DesktopSettings {
        let mut result = confirmed.clone();
        for change in self.drafts.values() {
            result.apply(change);
        }
        result
    }

    pub(super) fn busy(&self, key: &str) -> bool {
        self.latest.contains_key(key)
    }
    pub(super) fn latest(&self, key: &str) -> Option<u64> {
        self.latest.get(key).copied()
    }
    pub(super) fn pending(&self) -> bool {
        !self.pending.is_empty()
    }
    pub(super) fn error(&self, key: &str) -> &str {
        self.errors.get(key).map_or("", String::as_str)
    }
    pub(super) fn set_error(&mut self, key: &'static str, message: String) {
        self.error_sources.insert(key, None);
        self.errors.insert(key, message);
    }
    pub(super) fn clear_error(&mut self, key: &str) {
        self.errors.remove(key);
    }

    pub(super) fn relevant(&self, id: u64, key: &str) -> bool {
        self.error_sources.get(key) == Some(&Some(id))
            && self
                .pending
                .get(&id)
                .is_some_and(|keys| keys.iter().any(|key| self.latest.get(key) == Some(&id)))
    }

    pub(super) fn clear_request_error(&mut self, id: u64, key: &str) {
        if self.error_sources.get(key) == Some(&Some(id)) {
            self.errors.remove(key);
        }
    }

    /// 真实旧提交可以推进尚未更新的确认基线，但绝不能覆盖更晚的确认或新草稿。
    pub(super) fn commit(&mut self, id: u64) -> Vec<&'static str> {
        let Some(keys) = self.pending.remove(&id) else {
            return Vec::new();
        };
        let mut apply = Vec::new();
        for key in keys {
            if self
                .confirmed
                .get(key)
                .is_none_or(|confirmed| id > *confirmed)
            {
                self.confirmed.insert(key, id);
                apply.push(key);
            }
            if self.latest.get(key) == Some(&id) {
                self.latest.remove(key);
                self.drafts.remove(key);
                self.clear_request_error(id, key);
            }
        }
        apply
    }

    /// 只有最新仍相关的失败可以回滚草稿、修改错误状态或发送全局反馈。
    pub(super) fn fail(&mut self, id: u64, error_key: &'static str, message: String) -> bool {
        let Some(keys) = self.pending.remove(&id) else {
            return false;
        };
        let mut relevant = false;
        for key in keys {
            if self.latest.get(key) == Some(&id) {
                self.latest.remove(key);
                self.drafts.remove(key);
                relevant = true;
            }
        }
        let relevant = relevant && self.error_sources.get(error_key) == Some(&Some(id));
        if relevant {
            self.errors.insert(error_key, message);
        }
        relevant
    }

    /// DB 尚未开始的旧意图由工作线程合并；不把它当成保存失败。
    pub(super) fn superseded(&mut self, id: u64) {
        self.pending.remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fastnote_core::{DisplayDensity, ThemeId, ThemeMode};

    #[test]
    fn test_single_item_does_not_lock_unrelated_settings_and_keeps_confirmed_value() {
        let mut flow = SettingFlow::default();
        let confirmed = DesktopSettings::default();
        flow.begin(
            1,
            &[DesktopSetting::Density(DisplayDensity::Compact)],
            "appearance.density",
        );
        assert!(flow.busy("appearance.density"));
        assert!(!flow.busy("appearance.theme"));
        assert_eq!(flow.project(&confirmed).density, DisplayDensity::Compact);
        assert_eq!(confirmed.density, DisplayDensity::Comfortable);
    }

    #[test]
    fn test_old_success_or_failure_never_overwrites_new_intent_or_error() {
        let mut flow = SettingFlow::default();
        flow.begin(1, &[DesktopSetting::BallSize(52)], "appearance.ball_size");
        flow.begin(2, &[DesktopSetting::BallSize(96)], "appearance.ball_size");
        assert!(!flow.fail(1, "appearance.ball_size", "old error".to_owned()));
        assert!(flow.busy("appearance.ball_size"));
        assert_eq!(flow.project(&DesktopSettings::default()).ball_size, 96);
        assert!(flow.fail(2, "appearance.ball_size", "latest error".to_owned()));
        assert_eq!(flow.error("appearance.ball_size"), "latest error");
        assert_eq!(flow.project(&DesktopSettings::default()).ball_size, 48);
    }

    #[test]
    fn test_late_old_commit_cannot_replace_a_newer_confirmed_value() {
        let mut flow = SettingFlow::default();
        flow.begin(
            1,
            &[DesktopSetting::BallOpacity(30)],
            "appearance.ball_opacity",
        );
        flow.begin(
            2,
            &[DesktopSetting::BallOpacity(100)],
            "appearance.ball_opacity",
        );
        assert_eq!(flow.commit(2), ["appearance.ball_opacity"]);
        assert!(flow.commit(1).is_empty());
        assert!(!flow.busy("appearance.ball_opacity"));
    }

    #[test]
    fn test_two_previews_and_failed_batch_preserve_unrelated_state() {
        let mut flow = SettingFlow::default();
        flow.begin(
            1,
            &[DesktopSetting::Theme(ThemeMode::Dark)],
            "appearance.theme",
        );
        flow.begin(
            2,
            &[DesktopSetting::Density(DisplayDensity::Compact)],
            "appearance.density",
        );
        assert!(flow.fail(1, "appearance.theme", "failed".to_owned()));
        assert_eq!(
            flow.project(&DesktopSettings::default()).density,
            DisplayDensity::Compact
        );
        assert_eq!(
            flow.project(&DesktopSettings::default()).theme,
            ThemeMode::System
        );
        flow.commit(2);
        flow.begin(3, &DesktopSettings::task_defaults(), "tasks.defaults");
        assert!(flow.fail(3, "tasks.defaults", "batch failed".to_owned()));
        assert_eq!(flow.error("tasks.defaults"), "batch failed");
        assert!(!flow.pending());
    }

    #[test]
    fn test_theme_style_and_appearance_mode_preview_and_rollback_independently() {
        let mut flow = SettingFlow::default();
        flow.begin(
            1,
            &[DesktopSetting::ThemeId(ThemeId::Mint)],
            "appearance.theme_id",
        );
        flow.begin(
            2,
            &[DesktopSetting::Theme(ThemeMode::Dark)],
            "appearance.theme",
        );
        assert!(flow.fail(1, "appearance.theme_id", "style failed".to_owned()));
        let projected = flow.project(&DesktopSettings::default());
        assert_eq!(projected.theme_id, ThemeId::ClassicBlue);
        assert_eq!(projected.theme, ThemeMode::Dark);
        assert_eq!(flow.error("appearance.theme"), "");
        assert!(flow.fail(2, "appearance.theme", "mode failed".to_owned()));
        let projected = flow.project(&DesktopSettings::default());
        assert_eq!(projected.theme_id, ThemeId::ClassicBlue);
        assert_eq!(projected.theme, ThemeMode::System);
    }

    #[test]
    fn test_old_success_does_not_clear_new_failure_or_new_local_validation() {
        let mut flow = SettingFlow::default();
        flow.begin(1, &[DesktopSetting::BallSize(52)], "appearance.ball_size");
        flow.begin(2, &[DesktopSetting::BallSize(96)], "appearance.ball_size");
        assert!(flow.fail(2, "appearance.ball_size", "new failure".to_owned()));
        assert!(!flow.relevant(1, "appearance.ball_size"));
        flow.commit(1);
        flow.clear_request_error(1, "appearance.ball_size");
        assert_eq!(flow.error("appearance.ball_size"), "new failure");
        flow.begin(3, &[DesktopSetting::BallSize(60)], "appearance.ball_size");
        flow.set_error("appearance.ball_size", "new validation".to_owned());
        assert!(!flow.relevant(3, "appearance.ball_size"));
        flow.commit(3);
        flow.clear_request_error(3, "appearance.ball_size");
        assert_eq!(flow.error("appearance.ball_size"), "new validation");
    }

    #[test]
    fn test_corrected_latest_batch_clears_only_its_own_error_scope() {
        let mut flow = SettingFlow::default();
        flow.begin(1, &DesktopSettings::task_defaults(), "tasks.defaults");
        assert!(flow.fail(1, "tasks.defaults", "failed".to_owned()));
        flow.set_error("appearance.density", "unrelated".to_owned());
        flow.begin(2, &DesktopSettings::task_defaults(), "tasks.defaults");
        assert!(flow.relevant(2, "tasks.defaults"));
        flow.commit(2);
        flow.clear_request_error(2, "tasks.defaults");
        assert!(flow.error("tasks.defaults").is_empty());
        assert_eq!(flow.error("appearance.density"), "unrelated");
    }
}
