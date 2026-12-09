use serde::{Deserialize, Serialize};

use crate::{derive::calendar::WeekStart, TodayPreferences, TodaySort};

use super::{BallPosition, DisplayDensity, ShortcutCommand, WindowGeometry};

mod values;

/// ARCH-04 §7.1：常驻入口形态，两者互斥。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryMode {
    /// 桌面悬浮球。
    #[default]
    Ball,
    /// Windows 通知区域托盘。
    Tray,
}

impl EntryMode {
    /// 稳定配置值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ball => "ball",
            Self::Tray => "tray",
        }
    }
    /// 严格解析配置值，不接受其它模式。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ball" => Some(Self::Ball),
            "tray" => Some(Self::Tray),
            _ => None,
        }
    }
}

/// ARCH-04 §7.1：关闭主窗口时的策略。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CloseBehavior {
    /// 隐藏主窗口，保留常驻入口。
    #[default]
    Entry,
    /// 完整退出应用。
    Quit,
}

impl CloseBehavior {
    /// 稳定配置值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Entry => "entry",
            Self::Quit => "quit",
        }
    }
    /// 严格解析配置值。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "entry" => Some(Self::Entry),
            "quit" => Some(Self::Quit),
            _ => None,
        }
    }
}

/// THEME-01 §9.1：七套内置主题身份；中文名称只用于界面。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeId {
    /// 清新薄荷。
    Mint,
    /// 商务深蓝。
    Navy,
    /// 活力琥珀。
    Amber,
    /// 醒目珊瑚。
    Coral,
    /// 灵感紫罗兰。
    Violet,
    /// 极简石墨。
    Graphite,
    /// 经典亮蓝（默认，保留现有浅色品牌主色）。
    #[default]
    ClassicBlue,
}

impl ThemeId {
    /// 界面展示顺序。
    pub const ALL: [Self; 7] = [
        Self::Mint,
        Self::Navy,
        Self::Amber,
        Self::Coral,
        Self::Violet,
        Self::Graphite,
        Self::ClassicBlue,
    ];

    /// 稳定配置值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mint => "mint",
            Self::Navy => "navy",
            Self::Amber => "amber",
            Self::Coral => "coral",
            Self::Violet => "violet",
            Self::Graphite => "graphite",
            Self::ClassicBlue => "classic_blue",
        }
    }

    /// 仅用于界面的中文名称，不参与持久化。
    pub fn label(self) -> &'static str {
        match self {
            Self::Mint => "清新薄荷",
            Self::Navy => "商务深蓝",
            Self::Amber => "活力琥珀",
            Self::Coral => "醒目珊瑚",
            Self::Violet => "灵感紫罗兰",
            Self::Graphite => "极简石墨",
            Self::ClassicBlue => "经典亮蓝",
        }
    }

    /// 严格解析配置值，不接受中文名称、RGB 或未知别名。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "mint" => Some(Self::Mint),
            "navy" => Some(Self::Navy),
            "amber" => Some(Self::Amber),
            "coral" => Some(Self::Coral),
            "violet" => Some(Self::Violet),
            "graphite" => Some(Self::Graphite),
            "classic_blue" => Some(Self::ClassicBlue),
            _ => None,
        }
    }
}

/// ARCH-05 §7：主题三态；`system` 跟随 Windows 应用主题设置。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    /// 跟随系统。
    #[default]
    System,
    /// 始终浅色。
    Light,
    /// 始终深色。
    Dark,
}

impl ThemeMode {
    /// 稳定配置值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
    /// 严格解析配置值，未知值回退由调用方决定。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "system" => Some(Self::System),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }
    /// 结合系统状态解析实际是否使用深色调色板。
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }

    /// SET-02 §3.2：单图标按钮的下一模式，按系统 → 浅色 → 深色 → 系统循环。
    pub fn next_mode(self) -> Self {
        match self {
            Self::System => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::System,
        }
    }
}

/// 由设置仓储读取、应用层拥有的桌面与今日偏好已确认快照。
#[derive(Clone, Debug, PartialEq)]
pub struct DesktopSettings {
    /// 用户选择的入口模式。
    pub entry_mode: EntryMode,
    /// 系统实际自启状态的持久化快照；读取时校准，变更需平台注册。
    pub autostart: bool,
    /// 明暗偏好。
    pub theme: ThemeMode,
    /// 主题风格身份。
    pub theme_id: ThemeId,
    /// 日历每周的起始日。
    pub week_start: WeekStart,
    /// 关闭窗口策略。
    pub close_behavior: CloseBehavior,
    /// 是否注册全局热键。
    pub hotkeys_enabled: bool,
    /// 唤起组合，空字符串表示不注册。
    pub show_hotkey: String,
    /// 全局新建任务组合，空字符串表示不注册。
    pub new_task_hotkey: String,
    /// 全局小记快速捕获组合，空字符串表示不注册。
    pub new_note_hotkey: String,
    /// 全局今日日记组合，空字符串表示不注册。
    pub new_journal_hotkey: String,
    /// 十项应用内绑定，顺序为 ShortcutCommand::NAVIGATION 后接 OPERATIONS。
    pub shortcuts: [String; 10],
    /// 舒适或紧凑显示密度。
    pub density: DisplayDensity,
    /// 悬浮球逻辑直径，48–96px，步长 4。
    pub ball_size: u32,
    /// 悬浮球闲置不透明度，30–100%，步长 5。
    pub ball_opacity: u32,
    /// 主窗口还原矩形及最大化标记。
    pub geometry: Option<WindowGeometry>,
    /// 悬浮球工具窗口位置。
    pub ball_position: Option<BallPosition>,
    /// 首次手动启动已完成。
    pub first_run_done: bool,
    /// 今日排序/显示偏好；与任务查询读取相同的规范配置键。
    pub today_preferences: TodayPreferences,
}

impl Default for DesktopSettings {
    fn default() -> Self {
        Self {
            entry_mode: EntryMode::Ball,
            autostart: false,
            theme: ThemeMode::System,
            theme_id: ThemeId::ClassicBlue,
            week_start: WeekStart::default(),
            close_behavior: CloseBehavior::Entry,
            hotkeys_enabled: true,
            show_hotkey: ShortcutCommand::ShowApp.default_binding().to_owned(),
            new_task_hotkey: ShortcutCommand::NewTask.default_binding().to_owned(),
            new_note_hotkey: ShortcutCommand::NewNote.default_binding().to_owned(),
            new_journal_hotkey: ShortcutCommand::NewJournal.default_binding().to_owned(),
            shortcuts: std::array::from_fn(|index| {
                ShortcutCommand::ALL[index + ShortcutCommand::GLOBAL.len()]
                    .default_binding()
                    .to_owned()
            }),
            density: DisplayDensity::Comfortable,
            ball_size: 48,
            ball_opacity: 90,
            geometry: None,
            ball_position: None,
            first_run_done: false,
            today_preferences: TodayPreferences::default(),
        }
    }
}

/// 本阶段允许写入的配置，键均来自 ARCH-04。
#[derive(Clone, Debug, PartialEq)]
pub enum DesktopSetting {
    /// 入口形态。
    EntryMode(EntryMode),
    /// 开机启动；修改需先完成平台注册或注销。
    Autostart(bool),
    /// 明暗偏好三态。
    Theme(ThemeMode),
    /// 主题风格身份。
    ThemeId(ThemeId),
    /// 日历每周的起始日。
    WeekStart(WeekStart),
    /// 舒适或紧凑密度。
    Density(DisplayDensity),
    /// 悬浮球尺寸。
    BallSize(u32),
    /// 悬浮球闲置不透明度。
    BallOpacity(u32),
    /// 全局快捷键总开关，不清除绑定。
    HotkeysEnabled(bool),
    /// 一个已登记命令的规范组合，空字符串表示清除。
    Shortcut(ShortcutCommand, String),
    /// 主窗口关闭策略。
    CloseBehavior(CloseBehavior),
    /// 主窗口几何；None 清除旧值。
    MainGeometry(Option<WindowGeometry>),
    /// 悬浮球位置；None 清除旧值。
    BallPosition(Option<BallPosition>),
    /// 首次启动标记。
    FirstRunDone(bool),
    /// 当前关注区的排序，始终保持逾期置顶。
    TodaySort(TodaySort),
    /// 显示待安排分组。
    TodayShowUnscheduled(bool),
    /// 显示今日已完成分组。
    TodayShowCompleted(bool),
    /// 下一次返回/加载今日页时应用的稍后默认折叠。
    TodayLaterCollapsed(bool),
}

impl DesktopSetting {
    /// 已登记的稳定配置键。
    pub fn key(&self) -> &'static str {
        match self {
            Self::EntryMode(_) => "general.entry_mode",
            Self::Autostart(_) => "general.autostart",
            Self::Theme(_) => "appearance.theme",
            Self::ThemeId(_) => "appearance.theme_id",
            Self::WeekStart(_) => "appearance.week_starts_on",
            Self::Density(_) => "appearance.density",
            Self::BallSize(_) => "appearance.ball_size",
            Self::BallOpacity(_) => "appearance.ball_opacity",
            Self::HotkeysEnabled(_) => "hotkeys.enabled",
            Self::Shortcut(command, _) => command.key(),
            Self::CloseBehavior(_) => "general.close_behavior",
            Self::MainGeometry(_) => "window.main_geometry",
            Self::BallPosition(_) => "appearance.ball_position",
            Self::FirstRunDone(_) => "general.first_run_done",
            Self::TodaySort(_) => "tasks.default_sort",
            Self::TodayShowUnscheduled(_) => "today.show_unscheduled",
            Self::TodayShowCompleted(_) => "today.show_completed",
            Self::TodayLaterCollapsed(_) => "today.later_collapsed",
        }
    }
}

#[cfg(test)]
mod task_preferences_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_defaults_match_arch_04() {
        let settings = DesktopSettings::default();
        assert_eq!(settings.entry_mode, EntryMode::Ball);
        assert_eq!(settings.theme, ThemeMode::System);
        assert_eq!(settings.theme_id, ThemeId::ClassicBlue);
        assert_eq!(settings.close_behavior, CloseBehavior::Entry);
        assert_eq!(settings.show_hotkey, "Ctrl+Alt+Space");
        assert!(!settings.first_run_done);
        assert_eq!(settings.today_preferences, TodayPreferences::default());
    }
    #[test]
    fn test_autostart_uses_the_confirmed_key_and_round_trips() {
        let mut settings = DesktopSettings::default();
        assert!(!settings.autostart);
        let change = DesktopSetting::Autostart(true);
        assert_eq!(change.key(), "general.autostart");
        assert_eq!(settings.value(&change), DesktopSetting::Autostart(false));
        settings.apply(&change);
        assert!(settings.autostart);
    }

    #[test]
    fn test_enum_values_round_trip_without_unknown_fallback() {
        for value in [EntryMode::Ball, EntryMode::Tray] {
            assert_eq!(EntryMode::parse(value.as_str()), Some(value));
        }
        for value in [CloseBehavior::Entry, CloseBehavior::Quit] {
            assert_eq!(CloseBehavior::parse(value.as_str()), Some(value));
        }
        assert_eq!(EntryMode::parse("none"), None);
        assert_eq!(CloseBehavior::parse("invalid"), None);
    }
    #[test]
    fn test_theme_id_round_trips_with_stable_values_and_labels() {
        for value in ThemeId::ALL {
            assert_eq!(ThemeId::parse(value.as_str()), Some(value));
            assert!(!value.label().is_empty());
        }
        assert_eq!(ThemeId::default(), ThemeId::ClassicBlue);
        for invalid in [
            "",
            "Mint",
            "classic-blue",
            "classicBlue",
            "#2E6BE6",
            "清新薄荷",
        ] {
            assert_eq!(ThemeId::parse(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn test_theme_mode_round_trips_and_resolves_system_state() {
        for value in [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark] {
            assert_eq!(ThemeMode::parse(value.as_str()), Some(value));
        }
        assert_eq!(ThemeMode::parse("auto"), None);
        assert!(ThemeMode::System.is_dark(true));
        assert!(!ThemeMode::System.is_dark(false));
        assert!(!ThemeMode::Light.is_dark(true));
        assert!(!ThemeMode::Light.is_dark(false));
        assert!(ThemeMode::Dark.is_dark(false));
        assert!(ThemeMode::Dark.is_dark(true));
    }
    #[test]
    fn test_theme_button_cycles_all_three_modes_and_wraps() {
        let mut mode = ThemeMode::System;
        for expected in [
            ThemeMode::Light,
            ThemeMode::Dark,
            ThemeMode::System,
            ThemeMode::Light,
            ThemeMode::Dark,
            ThemeMode::System,
        ] {
            mode = mode.next_mode();
            assert_eq!(mode, expected);
        }
        for mode in [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark] {
            assert_ne!(mode.next_mode(), mode);
            assert_eq!(mode.next_mode().next_mode().next_mode(), mode);
        }
    }

    #[test]
    fn test_committed_changes_only_touch_their_own_field() {
        let mut settings = DesktopSettings::default();
        settings.apply(&DesktopSetting::EntryMode(EntryMode::Tray));
        settings.apply(&DesktopSetting::Theme(ThemeMode::Dark));
        settings.apply(&DesktopSetting::ThemeId(ThemeId::Mint));
        settings.apply(&DesktopSetting::CloseBehavior(CloseBehavior::Quit));
        settings.apply(&DesktopSetting::FirstRunDone(true));
        assert_eq!(settings.entry_mode, EntryMode::Tray);
        assert_eq!(settings.theme, ThemeMode::Dark);
        assert_eq!(settings.theme_id, ThemeId::Mint);
        assert_eq!(settings.close_behavior, CloseBehavior::Quit);
        assert!(settings.first_run_done);
        assert_eq!(settings.geometry, None);
    }
}
