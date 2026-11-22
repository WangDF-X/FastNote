mod combination;
#[cfg(test)]
mod tests;

pub use combination::{capture_shortcut, validate_shortcut, ShortcutError};

/// 严格检查单个组合的格式和编辑保留键，不进行系统注册或重复检测。
pub fn is_valid_shortcut(command: ShortcutCommand, value: &str) -> bool {
    combination::validate_format(command, value).is_ok()
}

/// SET-03：仅这四项全局命令和十项应用内命令可以配置。
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[repr(u8)]
pub enum ShortcutCommand {
    /// 全局：唤起主窗口。
    ShowApp,
    /// 全局：打开今日任务并聚焦快速添加。
    NewTask,
    /// 全局：打开独立小记快速捕获窗口。
    NewNote,
    /// 全局：打开主窗口的今日日记编辑器，已有内容继续编辑。
    NewJournal,
    /// 应用内：今日任务。
    OpenToday,
    /// 应用内：日历。
    OpenCalendar,
    /// 应用内：小记。
    OpenNotes,
    /// 应用内：日记。
    OpenJournal,
    /// 应用内：计划板。
    OpenPlans,
    /// 应用内：设置。
    OpenSettings,
    /// 应用内：当前页面的新建操作。
    NewCurrent,
    /// 应用内：保存当前内容。
    SaveCurrent,
    /// 应用内：按关闭偏好关闭主窗口。
    CloseMainWindow,
    /// 应用内：小记或日记编辑/预览切换。
    ToggleEditPreview,
}

impl ShortcutCommand {
    /// 稳定展示顺序：全局四项、导航六项、操作四项。
    pub const ALL: [Self; 14] = [
        Self::ShowApp,
        Self::NewTask,
        Self::NewNote,
        Self::NewJournal,
        Self::OpenToday,
        Self::OpenCalendar,
        Self::OpenNotes,
        Self::OpenJournal,
        Self::OpenPlans,
        Self::OpenSettings,
        Self::NewCurrent,
        Self::SaveCurrent,
        Self::CloseMainWindow,
        Self::ToggleEditPreview,
    ];

    /// 需要系统注册的四项命令，也是 ALL 的前缀。
    pub const GLOBAL: [Self; 4] = [
        Self::ShowApp,
        Self::NewTask,
        Self::NewNote,
        Self::NewJournal,
    ];

    /// 设置页应用内导航组。
    pub const NAVIGATION: [Self; 6] = [
        Self::OpenToday,
        Self::OpenCalendar,
        Self::OpenNotes,
        Self::OpenJournal,
        Self::OpenPlans,
        Self::OpenSettings,
    ];

    /// 设置页应用内操作组。
    pub const OPERATIONS: [Self; 4] = [
        Self::NewCurrent,
        Self::SaveCurrent,
        Self::CloseMainWindow,
        Self::ToggleEditPreview,
    ];

    /// 稳定数组索引；不作为持久化格式。
    pub fn index(self) -> usize {
        self as usize
    }

    /// 是否需要操作系统注册。
    pub fn is_global(self) -> bool {
        self.index() < Self::GLOBAL.len()
    }

    /// ARCH-04 中的唯一配置键，同时作为设置操作的命令标识。
    pub fn key(self) -> &'static str {
        self.definition().0
    }

    /// 面向用户的中文功能名。
    pub fn label(self) -> &'static str {
        self.definition().1
    }

    /// SET-03 的规范默认组合；Primary 不依赖操作系统显示格式。
    pub fn default_binding(self) -> &'static str {
        self.definition().2
    }

    /// 解析已登记命令，不接受任意命令或固定组件按键。
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|command| command.key() == key)
    }

    fn definition(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::ShowApp => ("hotkeys.show_app", "唤起主窗口", "Ctrl+Alt+Space"),
            Self::NewTask => ("hotkeys.new_task", "新建任务", "Ctrl+Alt+N"),
            Self::NewNote => ("hotkeys.new_note", "新建小记", "Ctrl+Alt+Q"),
            Self::NewJournal => ("hotkeys.new_journal", "新建日记", "Ctrl+Alt+J"),
            Self::OpenToday => ("shortcuts.open_today", "今日任务", "Primary+1"),
            Self::OpenCalendar => ("shortcuts.open_calendar", "日历", "Primary+2"),
            Self::OpenNotes => ("shortcuts.open_notes", "小记", "Primary+3"),
            Self::OpenJournal => ("shortcuts.open_journal", "日记", "Primary+4"),
            Self::OpenPlans => ("shortcuts.open_plans", "计划板", "Primary+5"),
            Self::OpenSettings => ("shortcuts.open_settings", "设置", "Primary+Comma"),
            Self::NewCurrent => ("shortcuts.new_current", "当前页面新建", "Primary+N"),
            Self::SaveCurrent => ("shortcuts.save_current", "保存当前内容", "Primary+S"),
            Self::CloseMainWindow => ("shortcuts.close_main_window", "关闭主窗口", "Primary+W"),
            Self::ToggleEditPreview => (
                "shortcuts.toggle_edit_preview",
                "编辑 / 预览切换",
                "Primary+Slash",
            ),
        }
    }
}

/// Windows v1 的当前绑定提示。未绑定时返回空字符串，不能显示旧组合。
pub fn shortcut_label(value: &str) -> String {
    value
        .replace("Primary", "Ctrl")
        .replace("Super", "Win")
        .replace("Comma", ",")
        .replace("Slash", "/")
        .replace('+', " + ")
}

/// Windows v1 按实际 Ctrl 展开 Primary，供匹配和跨作用域冲突检查。
pub fn actual_shortcut(value: &str) -> String {
    value.replace("Primary", "Ctrl")
}

/// 仅解析已确认的应用内映射；非法/重复绑定不采用“第一条生效”。
pub fn resolve_shortcut(settings: &crate::DesktopSettings, value: &str) -> Option<ShortcutCommand> {
    if value.is_empty() {
        return None;
    }
    ShortcutCommand::ALL
        .into_iter()
        .filter(|command| !command.is_global())
        .find(|command| {
            !settings.binding(*command).is_empty()
                && actual_shortcut(settings.binding(*command)) == actual_shortcut(value)
                && validate_shortcut(settings, *command, settings.binding(*command)).is_ok()
        })
}
