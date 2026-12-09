//! SET-01 §3.6–3.9：只核对源码接线与范围，不创建窗口或代替真实悬停/键盘手工验收。

const HELP: &str = include_str!("../ui/settings/help.slint");
const CARD: &str = include_str!("../ui/settings/card.slint");
const TABS: &str = include_str!("../ui/settings/data-tabs.slint");
const WORKSPACE: &str = include_str!("../ui/settings/workspace.slint");

/// 测试中提取指定 Slint 组件的完整嵌套源码块。
pub(super) fn component_blocks<'a>(source: &'a str, marker: &str) -> Vec<&'a str> {
    source
        .match_indices(marker)
        .filter_map(|(start, _)| {
            let tail = &source[start + marker.len()..];
            let mut depth = 1;
            tail.char_indices().find_map(|(index, character)| {
                match character {
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    _ => {}
                }
                (depth == 0).then_some(&tail[..index])
            })
        })
        .collect()
}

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
    assert!(tip.contains("tip-width: min(320px, root.available-width);"));
    assert!(tip.contains("preferred-width: root.tip-width;"));
    assert!(tip.contains("min-width: root.tip-width; max-width: root.tip-width;"));
    for bound in ["preferred-height", "min-height", "max-height"] {
        assert!(tip.contains(&format!("{bound}: tip-text.preferred-height + 16px;")));
    }
    let content = tip.split_once("Tooltip {").unwrap().1;
    assert!(content.contains("background: transparent;"));
    assert!(!content.contains("border-width:") && !content.contains("border-radius:"));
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
    assert!(HELP.contains("x: label-text.x + label-text.width + 4px;"));
    assert!(CARD.contains("if root.status != \"\": SettingsBadge"));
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
    assert!(WORKSPACE.contains("min(480px, parent.width - 2 * ShellDensity.page-inset)"));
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
    assert!(backup.contains("ReadonlySummary { text: root.view.prepared-summary;"));
    assert!(backup.contains("text: root.view.manual-count;"));
    assert!(transfer.contains("description: root.view.preview-summary;"));
    assert!(transfer.contains("title: \"最近操作\"; description: root.view.last-result;"));
    assert!(transfer.contains("error: root.view.load-error;"));
    assert!(
        backup.contains("if root.view.last-result != \"\": Text { text: root.view.last-result;")
    );
    assert!(backup.contains("if root.view.load-error != \"\": Text { text: root.view.load-error;"));
    assert!(storage.contains("if root.view.database-level > 0: Text"));
    assert!(storage.contains("if root.view.disk-level > 0: Text"));
    assert!(storage.contains("value: root.view.database-size;"));
    assert!(storage.contains("value: root.view.available-size;"));
    let general = include_str!("../ui/components/general-settings.slint");
    assert!(general.contains("description: root.entry-available ? \"\" : \"桌面入口暂不可用"));
    assert!(general.contains("title: \"开机启动\""));
    assert!(general.contains("status: \"安装后可用\""));
    assert!(general.contains("checked: root.view.autostart.checked;"));
    assert!(general.contains("settings:autostart:\" + (value ? \"true\" : \"false\")"));
    assert!(general.contains("title: \"主题风格\""));
    assert!(!general.contains("title: \"主题风格\"; status: \"后续开放"));
    let hotkeys = include_str!("../ui/settings/hotkeys.slint");
    assert!(hotkeys.contains("if root.all-failed: SettingCard {"));
    assert!(hotkeys.contains("title: \"全局快捷键均不可用\"; description:"));
}

#[test]
fn test_theme_cards_are_accessible_keyboard_choices_without_embedded_hex() {
    let card = include_str!("../ui/settings/theme-card.slint");
    assert!(card.contains("accessible-role: button;"));
    assert!(card.contains("accessible-action-default => { root.activate(); }"));
    assert!(card.contains("event.text == Key.Return || event.text == \" \""));
    assert!(card.contains("root.chosen();"));
    assert!(card.contains("mouse-cursor: pointer;"));
    assert!(!card.contains('#'));
    for token in [
        "ShellPalette.primary",
        "ShellPalette.primary-text",
        "ShellPalette.surface-hover",
        "ShellPalette.border",
    ] {
        assert!(card.contains(token), "{token}");
    }
    let general = include_str!("../ui/components/general-settings.slint");
    assert!(general.contains("focus-key: \"settings:theme:\" + option.id"));
    assert!(general.contains("enabled: root.enabled && !root.view.theme-id.busy"));
}

#[test]
fn test_setting_helpers_and_data_segments_keep_palette_density_and_general_help_scope() {
    for source in [HELP, TABS] {
        assert!(source.contains("ShellPalette"));
        assert!(source.contains("ShellDensity"));
        assert!(!source.contains('#'));
    }
    assert!(HELP.contains("font-size: ShellDensity.caption; color: ShellPalette.text-secondary;"));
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

#[test]
fn test_general_binary_rows_bind_confirmed_values_original_actions_and_focus_keys() {
    let general = include_str!("../ui/components/general-settings.slint");
    let binary = include_str!("../ui/settings/binary.slint");
    let rows = component_blocks(general, "BinarySetting {");
    assert_eq!(rows.len(), 4);
    for (group, first, second, prefix) in [
        ("entry", "ball", "tray", "desktop:entry:"),
        ("close", "entry", "quit", "desktop:close-behavior:"),
        (
            "density",
            "comfortable",
            "compact",
            "settings:appearance:density:",
        ),
        ("week", "monday", "sunday", "desktop:week-start:"),
    ] {
        let row = rows
            .iter()
            .find(|row| row.contains(&format!("value: root.view.{group}.text;")))
            .unwrap();
        assert!(row.contains(&format!("error: root.view.{group}.error;")));
        assert!(row.contains(&format!("busy: root.view.{group}.busy;")));
        assert!(row.contains(&format!("first-value: \"{first}\";")));
        assert!(row.contains(&format!("second-value: \"{second}\";")));
        assert!(row.contains(&format!("root.action(\"{prefix}\" + value)")));
    }
    assert!(binary.contains("min-width: 232px; max-width: 232px;"));
    assert!(binary.contains("cross-axis-alignment: center;"));
    assert!(binary.find("SettingsHeading {").unwrap() < binary.find("BinarySwitch {").unwrap());
    assert_eq!(binary.matches("ActionButton {").count(), 2);
    assert!(binary.contains("enabled: root.enabled && !root.busy;"));
    assert!(binary.contains("focus-key: root.first-focus-key;"));
    assert!(binary.contains("focus-key: root.second-focus-key;"));
    assert!(!binary.contains("root.value = ") && !general.contains("value <=>"));
}

#[test]
fn test_setting_pages_keep_natural_card_heights_and_top_aligned_compact_spacing() {
    let style = include_str!("../ui/settings/style.slint");
    for expression in [
        "card-inset: ShellDensity.compact ? 10px : 12px;",
        "section-gap: ShellDensity.compact ? 8px : 12px;",
        "content-gap: ShellDensity.compact ? 6px : 8px;",
    ] {
        assert!(style.contains(expression));
    }
    for card in [CARD, include_str!("../ui/settings/binary.slint")] {
        assert!(card.contains("max-height: body.preferred-height;"));
    }
    assert!(CARD.contains("padding: SettingsStyle.card-inset;"));
    assert!(include_str!("../ui/settings/binary.slint")
        .contains("padding: root.grouped ? 0px : SettingsStyle.card-inset;"));
    for page in [
        include_str!("../ui/components/general-settings.slint"),
        include_str!("../ui/settings/hotkeys.slint"),
        include_str!("../ui/settings/task-preferences.slint"),
        include_str!("../ui/data/storage.slint"),
        include_str!("../ui/data/backup.slint"),
        include_str!("../ui/data/transfer.slint"),
    ] {
        let body = page.split_once("body := VerticalLayout {").unwrap().1;
        assert!(body.contains("alignment: start;"));
        assert!(body.contains("spacing: SettingsStyle.section-gap;"));
    }
}

#[test]
fn test_statistic_and_backup_panels_keep_real_values_failure_messages_and_theme_tokens() {
    let summary = include_str!("../ui/settings/summary.slint");
    let storage = include_str!("../ui/data/storage.slint");
    let backup = include_str!("../ui/data/backup.slint");
    assert_eq!(storage.matches("StatisticTile {").count(), 5);
    for field in [
        "database-size",
        "image-size",
        "text-size",
        "other-size",
        "available-size",
    ] {
        assert!(storage.contains(&format!("value: root.view.{field};")));
    }
    assert!(summary.contains("root.tonal ? ShellPalette.selected : ShellPalette.subtle"));
    assert!(summary.contains("accessible-label: root.label + \"：\" + root.value;"));
    assert!(summary.contains("root.error ? SettingsStyle.error-text : ShellPalette.text-secondary"));
    assert!(!summary.contains("callback ") && !summary.contains('#'));
    assert!(backup.contains("root.view.managed-summary : \"尚无自动备份\""));
    assert!(backup.contains("error: root.view.has-managed && !root.view.managed-valid;"));
    assert!(backup.contains("备份信息尚未读取，请等待或刷新重试。"));
    assert!(include_str!("../ui/data/managed-backup.slint")
        .contains("background: ShellPalette.selected;"));
}

#[test]
fn test_general_settings_have_four_group_cards_dividers_and_unframed_control_rows() {
    let general = include_str!("../ui/components/general-settings.slint");
    let groups = component_blocks(general, "SettingCard {");
    assert_eq!(groups.len(), 4);
    for (group, items) in [
        ("桌面与窗口", &["常驻入口", "关闭窗口行为", "开机启动"][..]),
        ("显示与日期", &["显示密度", "主题风格", "周起始日"][..]),
    ] {
        let block = groups
            .iter()
            .find(|block| block.contains(&format!("title: \"{group}\";")))
            .unwrap();
        for item in items {
            assert!(block.contains(&format!("title: \"{item}\"")));
        }
        assert_eq!(
            block
                .matches("Rectangle { height: 1px; background: ShellPalette.divider; }")
                .count(),
            2
        );
    }
    let notification = groups
        .iter()
        .find(|block| block.contains("title: \"系统通知\";"))
        .unwrap();
    assert!(notification.contains("text: \"通知状态\";"));
    assert!(notification.contains("tone: root.notification-tone;"));
    assert!(
        notification.find("text: \"通知状态\";").unwrap()
            < notification.find("tone: root.notification-tone;").unwrap()
    );
    assert!(
        notification.find("tone: root.notification-tone;").unwrap()
            < notification.find("root.notification-refresh();").unwrap()
    );
    assert!(
        notification
            .find("root.notification-open-settings();")
            .unwrap()
            < notification.find("root.notification-test();").unwrap()
    );
    assert!(notification.contains("root.notification-test();"));
    assert!(notification.contains("root.notification-open-settings();"));
    assert!(notification.contains("root.notification-refresh();"));
    assert_eq!(
        notification
            .matches("Rectangle { height: 1px; background: ShellPalette.divider; }")
            .count(),
        1
    );
    let ball = groups
        .iter()
        .find(|block| block.contains("title: \"悬浮球\";"))
        .unwrap();
    assert_eq!(ball.matches("SettingSlider {").count(), 2);
    assert_eq!(
        ball.matches("Rectangle { height: 1px; background: ShellPalette.divider; }")
            .count(),
        1
    );
    for row in component_blocks(general, "BinarySetting {") {
        assert!(row.contains("grouped: true;"));
    }
    for group in groups {
        assert!(!group.contains("settings:defaults:appearance"));
    }
    assert!(general.contains("focus-key: \"settings:defaults:appearance\""));
    let binary = include_str!("../ui/settings/binary.slint");
    assert!(binary.contains("background: root.grouped ? transparent : ShellPalette.surface;"));
    assert!(binary.contains("border-width: root.grouped ? 0px : 1px;"));
}

#[test]
fn test_managed_backup_panel_uses_structured_valid_metadata_and_keeps_invalid_fallback() {
    let page = include_str!("../ui/data/backup.slint");
    let detail = include_str!("../ui/data/managed-backup.slint");
    assert!(page.contains(
        "if root.view.managed-valid: ManagedBackupSummary { detail: root.view.managed-detail; }"
    ));
    assert!(page.contains("if !root.view.managed-valid: ReadonlySummary {"));
    for label in [
        "备份类型",
        "文件大小",
        "备份时间",
        "备份内容",
        "应用版本",
        "数据结构版本",
    ] {
        assert!(detail.contains(label));
    }
    assert!(detail.contains("for item[index] in root.detail.counts:"));
    assert!(detail.contains("accessible-label: item.label + \"：\" + item.value;"));
    assert!(!detail.contains("split(") && !detail.contains("callback "));
    let projection = include_str!("../../fastnote-app/src/desktop/data/projection.rs");
    assert!(projection.contains(
        "view.managed_detail = fastnote_ui::managed_backup_detail(info, &created_label);"
    ));
    assert!(projection.contains(".with_timezone(&chrono::Local)"));
    assert!(page.contains("enabled: root.enabled && !root.busy && root.view.managed-valid;"));
}
