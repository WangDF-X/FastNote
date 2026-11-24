//! SET-01 §3.6：只核对源码接线与范围，不创建窗口或代替真实悬停/键盘手工验收。

const HELP: &str = include_str!("../ui/settings/help.slint");
const CARD: &str = include_str!("../ui/settings/card.slint");
const TABS: &str = include_str!("../ui/settings/data-tabs.slint");
const WORKSPACE: &str = include_str!("../ui/settings/workspace.slint");

#[test]
fn test_help_icon_uses_native_noninteractive_tooltip_and_existing_assets() {
    let tip = HELP
        .split_once("export component SettingsHeading")
        .unwrap()
        .0;
    assert!(tip.contains("Tooltip {"));
    assert!(!tip.contains("PopupWindow") && !tip.contains("Timer {"));
    assert!(tip.contains("ui/icons/info.svg"));
    assert!(tip.contains("width: 24px; height: 24px;"));
    assert!(tip.contains("mouse-cursor: help; clicked => { }"));
    assert!(tip.contains("accessible-label: root.label + \"说明：\" + root.text;"));
    assert!(tip.contains("width: min(320px, root.available-width);"));
    assert!(tip.contains("text: root.text; wrap: word-wrap;"));
    assert!(!tip.contains("overflow: elide") && !tip.contains("callback "));
    assert!(!tip.contains(".focus()") && !tip.contains("root.action("));
}

#[test]
fn test_card_help_is_separate_from_visible_status_error_and_busy_content() {
    assert!(CARD.contains("in property <string> help;"));
    assert!(CARD.contains("SettingsHeading { title: root.title; help: root.help;"));
    for field in ["description", "error"] {
        assert!(CARD.contains(&format!(
            "if root.{field} != \"\": Text {{ text: root.{field}; wrap: word-wrap;"
        )));
    }
    assert!(CARD.contains("if root.busy: Text { text: \"正在保存…\""));
    assert!(HELP.contains("if root.help != \"\": HelpTip {"));
    assert!(HELP.contains("label: root.title; text: root.help;"));
    assert!(HELP.contains("min-width: 0px; preferred-width: 0px;"));
    assert!(HELP.contains("x: label-text.width + 4px; y: 0px;"));
}

#[test]
fn test_switch_help_is_on_the_label_and_cannot_replace_controlled_toggle_semantics() {
    let switch = include_str!("../ui/settings/visibility-switch.slint");
    assert!(switch.contains("height: ShellDensity.control-height + 8px;"));
    assert!(switch.contains("label: root.label; text: root.description;"));
    assert!(switch.contains("x: label-text.x + label-text.width + 4px;"));
    assert!(switch.contains("root.description != \"\" ? \"，说明：\" + root.description"));
    assert!(switch.contains("root.toggled(!root.checked);"));
    assert!(!switch.contains("root.checked =") && !switch.contains("TaskStyle.caption"));
    assert!(switch.rfind("HelpTip {").unwrap() > switch.find("keyboard := FocusScope").unwrap());
    assert!(switch.contains("accessible-role: checkbox;"));
    assert!(switch.contains("accessible-checked: root.checked;"));
    assert!(switch.contains("event.text == Key.Return || event.text == \" \""));
}

#[test]
fn test_only_data_subnavigation_uses_equal_segments_with_existing_route_and_focus_keys() {
    assert!(WORKSPACE.contains("if root.data-section: Rectangle {"));
    assert!(WORKSPACE.contains("model: root.data-pages; section: root.section;"));
    assert!(WORKSPACE.contains("min(480px, parent.width - 2 * ShellDensity.card-inset)"));
    assert!(WORKSPACE.contains("selected(section) => { root.selected(section); }"));
    for (key, label) in [
        ("storage", "存储位置"),
        ("backup", "备份与恢复"),
        ("import-export", "导入导出"),
    ] {
        assert!(WORKSPACE.contains(&format!("key: \"{key}\", label: \"{label}\"")));
    }
    assert!(TABS.contains("root.width - 4px) / max(1, root.model.length)"));
    assert!(TABS.contains("for item[index] in root.model: ActionButton {"));
    assert!(TABS.contains("width: root.segment-width; height: root.height - 4px;"));
    assert!(TABS.contains("primary: root.section == item.key; ghost: true;"));
    assert!(TABS.contains("focus-key: \"settings:data:\" + item.key;"));
    assert!(TABS.contains("activated => { root.selected(item.key); }"));
    assert!(TABS.contains("accessible-enabled: root.enabled;"));
    assert!(!TABS.contains("root.section = "));
    let general = include_str!("../ui/components/general-settings.slint");
    let preferences = include_str!("../ui/settings/task-preferences.slint");
    assert!(!general.contains("DataTabs") && !preferences.contains("DataTabs"));
    for key in [
        "entry-ball",
        "entry-tray",
        "close-entry",
        "close-quit",
        "week-monday",
        "week-sunday",
        "settings:density:comfortable",
        "settings:density:compact",
    ] {
        assert!(general.contains(&format!("focus-key: \"{key}\"")));
    }
    assert!(preferences.contains("TaskSelect {"));
    assert!(preferences.contains("model: [\"优先级\", \"到期时间\", \"最近创建\"];"));
}

#[test]
fn test_data_risks_actual_results_previews_and_capacity_warnings_remain_visible() {
    let storage = include_str!("../ui/data/storage.slint");
    let backup = include_str!("../ui/data/backup.slint");
    let transfer = include_str!("../ui/data/transfer.slint");
    assert!(backup.contains("description: \"备份文件未加密，请妥善保管。\";"));
    assert!(transfer.contains("description: \"数据包未加密，请妥善保管。\";"));
    assert!(transfer.contains("description: \"导入会完整替换当前数据，不提供追加或合并。\";"));
    assert!(backup.contains("description: root.view.prepared-summary;"));
    assert!(backup.contains("description: root.view.manual-count;"));
    assert!(transfer.contains("description: root.view.preview-summary;"));
    for page in [backup, transfer] {
        assert!(page.contains("title: \"最近操作\"; description: root.view.last-result;"));
        assert!(page.contains("error: root.view.load-error;"));
    }
    assert!(storage.contains("if root.view.database-level > 0: Text"));
    assert!(storage.contains("if root.view.disk-level > 0: Text"));
    assert!(storage.contains("value: root.view.database-size;"));
    assert!(storage.contains("value: root.view.available-size;"));
    let general = include_str!("../ui/components/general-settings.slint");
    assert!(general.contains("description: root.entry-available ? \"\" : \"桌面入口暂不可用"));
    assert!(general.contains("title: \"开机启动\"; description: \"后续开放"));
    assert!(general.contains("title: \"主题风格\"; description: \"后续开放"));
    let hotkeys = include_str!("../ui/settings/hotkeys.slint");
    assert!(hotkeys.contains("if root.all-failed: SettingCard {"));
    assert!(hotkeys.contains("title: \"全局快捷键均不可用\"; description:"));
}

#[test]
fn test_setting_helpers_and_data_segments_keep_palette_density_and_general_help_scope() {
    for source in [HELP, TABS] {
        assert!(source.contains("ShellPalette"));
        assert!(source.contains("ShellDensity"));
        assert!(!source.contains('#'));
    }
    assert!(HELP.contains("font-size: ShellDensity.body; color: ShellPalette.text-primary;"));
    assert!(TABS.contains("height: ShellDensity.control-height + 4px;"));
    for page in [
        include_str!("../ui/components/general-settings.slint"),
        include_str!("../ui/settings/task-preferences.slint"),
        include_str!("../ui/settings/hotkeys.slint"),
        include_str!("../ui/data/storage.slint"),
        include_str!("../ui/data/backup.slint"),
        include_str!("../ui/data/transfer.slint"),
    ] {
        assert!(page.contains("help: "));
    }
}
