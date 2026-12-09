use super::{DesktopSetting, DesktopSettings, ShortcutCommand, ThemeId, ThemeMode};

impl DesktopSettings {
    /// 获取已确认绑定，不返回独立的 UI 或系统注册状态。
    pub fn binding(&self, command: ShortcutCommand) -> &str {
        match command {
            ShortcutCommand::ShowApp => &self.show_hotkey,
            ShortcutCommand::NewTask => &self.new_task_hotkey,
            ShortcutCommand::NewNote => &self.new_note_hotkey,
            ShortcutCommand::NewJournal => &self.new_journal_hotkey,
            _ => &self.shortcuts[command.index() - ShortcutCommand::GLOBAL.len()],
        }
    }

    /// 取一个修改对应的当前确认值，用于草稿投影、比较与补偿回滚。
    pub fn value(&self, change: &DesktopSetting) -> DesktopSetting {
        match change {
            DesktopSetting::EntryMode(_) => DesktopSetting::EntryMode(self.entry_mode),
            DesktopSetting::Autostart(_) => DesktopSetting::Autostart(self.autostart),
            DesktopSetting::Theme(_) => DesktopSetting::Theme(self.theme),
            DesktopSetting::ThemeId(_) => DesktopSetting::ThemeId(self.theme_id),
            DesktopSetting::WeekStart(_) => DesktopSetting::WeekStart(self.week_start),
            DesktopSetting::Density(_) => DesktopSetting::Density(self.density),
            DesktopSetting::BallSize(_) => DesktopSetting::BallSize(self.ball_size),
            DesktopSetting::BallOpacity(_) => DesktopSetting::BallOpacity(self.ball_opacity),
            DesktopSetting::HotkeysEnabled(_) => {
                DesktopSetting::HotkeysEnabled(self.hotkeys_enabled)
            }
            DesktopSetting::Shortcut(command, _) => {
                DesktopSetting::Shortcut(*command, self.binding(*command).to_owned())
            }
            DesktopSetting::CloseBehavior(_) => DesktopSetting::CloseBehavior(self.close_behavior),
            DesktopSetting::MainGeometry(_) => DesktopSetting::MainGeometry(self.geometry),
            DesktopSetting::BallPosition(_) => {
                DesktopSetting::BallPosition(self.ball_position.clone())
            }
            DesktopSetting::FirstRunDone(_) => DesktopSetting::FirstRunDone(self.first_run_done),
            DesktopSetting::TodaySort(_) => DesktopSetting::TodaySort(self.today_preferences.sort),
            DesktopSetting::TodayShowUnscheduled(_) => {
                DesktopSetting::TodayShowUnscheduled(self.today_preferences.show_unscheduled)
            }
            DesktopSetting::TodayShowCompleted(_) => {
                DesktopSetting::TodayShowCompleted(self.today_preferences.show_completed)
            }
            DesktopSetting::TodayLaterCollapsed(_) => {
                DesktopSetting::TodayLaterCollapsed(self.today_preferences.later_collapsed)
            }
        }
    }

    /// 在仓储提交成功后更新应用层的快照，失败时不调用。
    pub fn apply(&mut self, change: &DesktopSetting) {
        match change {
            DesktopSetting::EntryMode(value) => self.entry_mode = *value,
            DesktopSetting::Autostart(value) => self.autostart = *value,
            DesktopSetting::Theme(value) => self.theme = *value,
            DesktopSetting::ThemeId(value) => self.theme_id = *value,
            DesktopSetting::WeekStart(value) => self.week_start = *value,
            DesktopSetting::Density(value) => self.density = *value,
            DesktopSetting::BallSize(value) => self.ball_size = *value,
            DesktopSetting::BallOpacity(value) => self.ball_opacity = *value,
            DesktopSetting::HotkeysEnabled(value) => self.hotkeys_enabled = *value,
            DesktopSetting::Shortcut(command, value) => match command {
                ShortcutCommand::ShowApp => self.show_hotkey = value.clone(),
                ShortcutCommand::NewTask => self.new_task_hotkey = value.clone(),
                ShortcutCommand::NewNote => self.new_note_hotkey = value.clone(),
                ShortcutCommand::NewJournal => self.new_journal_hotkey = value.clone(),
                _ => {
                    self.shortcuts[command.index() - ShortcutCommand::GLOBAL.len()] = value.clone()
                }
            },
            DesktopSetting::CloseBehavior(value) => self.close_behavior = *value,
            DesktopSetting::MainGeometry(value) => self.geometry = *value,
            DesktopSetting::BallPosition(value) => self.ball_position = value.clone(),
            DesktopSetting::FirstRunDone(value) => self.first_run_done = *value,
            DesktopSetting::TodaySort(value) => self.today_preferences.sort = *value,
            DesktopSetting::TodayShowUnscheduled(value) => {
                self.today_preferences.show_unscheduled = *value
            }
            DesktopSetting::TodayShowCompleted(value) => {
                self.today_preferences.show_completed = *value
            }
            DesktopSetting::TodayLaterCollapsed(value) => {
                self.today_preferences.later_collapsed = *value
            }
        }
    }

    /// SET-02 §3.8：仅恢复已接入的外观键，不改变入口、自启、球位置或业务数据。
    pub fn appearance_defaults() -> Vec<DesktopSetting> {
        vec![
            DesktopSetting::Theme(ThemeMode::System),
            DesktopSetting::ThemeId(ThemeId::ClassicBlue),
            DesktopSetting::Density(Default::default()),
            DesktopSetting::BallSize(48),
            DesktopSetting::BallOpacity(90),
            DesktopSetting::WeekStart(Default::default()),
        ]
    }

    /// SET-03 §3.3：四项任务偏好在一个事务中恢复。
    pub fn task_defaults() -> Vec<DesktopSetting> {
        vec![
            DesktopSetting::TodaySort(Default::default()),
            DesktopSetting::TodayShowUnscheduled(true),
            DesktopSetting::TodayShowCompleted(true),
            DesktopSetting::TodayLaterCollapsed(true),
        ]
    }

    /// 分别恢复四个全局或十个应用内绑定，不改变另一组及全局总开关。
    pub fn shortcut_defaults(global: bool) -> Vec<DesktopSetting> {
        ShortcutCommand::ALL
            .into_iter()
            .filter(|command| command.is_global() == global)
            .map(|command| DesktopSetting::Shortcut(command, command.default_binding().to_owned()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DisplayDensity, TodaySort};

    #[test]
    fn test_value_reads_the_confirmed_snapshot_without_applying_the_incoming_request() {
        let mut confirmed = DesktopSettings::default();
        for change in [
            DesktopSetting::ThemeId(ThemeId::GrayGreen),
            DesktopSetting::TodaySort(TodaySort::CreatedDescending),
            DesktopSetting::TodayShowUnscheduled(false),
            DesktopSetting::TodayShowCompleted(false),
            DesktopSetting::TodayLaterCollapsed(false),
            DesktopSetting::Density(DisplayDensity::Compact),
            DesktopSetting::BallSize(96),
            DesktopSetting::BallOpacity(30),
        ] {
            confirmed.apply(&change);
        }
        let before = confirmed.clone();
        for (request, expected) in [
            (
                DesktopSetting::ThemeId(ThemeId::Mint),
                DesktopSetting::ThemeId(ThemeId::GrayGreen),
            ),
            (
                DesktopSetting::TodaySort(TodaySort::Priority),
                DesktopSetting::TodaySort(TodaySort::CreatedDescending),
            ),
            (
                DesktopSetting::TodayShowUnscheduled(true),
                DesktopSetting::TodayShowUnscheduled(false),
            ),
            (
                DesktopSetting::TodayShowCompleted(true),
                DesktopSetting::TodayShowCompleted(false),
            ),
            (
                DesktopSetting::TodayLaterCollapsed(true),
                DesktopSetting::TodayLaterCollapsed(false),
            ),
            (
                DesktopSetting::Density(DisplayDensity::Comfortable),
                DesktopSetting::Density(DisplayDensity::Compact),
            ),
            (DesktopSetting::BallSize(48), DesktopSetting::BallSize(96)),
            (
                DesktopSetting::BallOpacity(90),
                DesktopSetting::BallOpacity(30),
            ),
        ] {
            assert_eq!(confirmed.value(&request), expected);
        }
        for command in ShortcutCommand::ALL {
            assert_eq!(
                confirmed.value(&DesktopSetting::Shortcut(command, String::new())),
                DesktopSetting::Shortcut(command, command.default_binding().to_owned())
            );
        }
        assert_eq!(confirmed, before);
    }
}
