//! SET-01 §3.9：详情标题和备份三部分布局的接线检查，不代替真实 GUI 验收。

use super::settings_ui_contract::component_blocks;

const PAGE: &str = include_str!("../ui/data/backup.slint");
const ROW: &str = include_str!("../ui/data/backup-row.slint");

fn group(title: &str) -> &str {
    component_blocks(PAGE, "SettingCard {")
        .into_iter()
        .find(|block| block.contains(&format!("title: \"{title}\";")))
        .unwrap()
}

#[test]
fn test_settings_detail_titles_omit_decoration_but_keep_help_and_sidebar_icons() {
    let source = include_str!("../ui/settings/help.slint");
    let heading = component_blocks(
        source,
        "export component SettingsHeading inherits Rectangle {",
    )[0];
    assert!(heading.contains("height: 24px;"));
    assert!(heading.contains("x: 0px; y: 0px; height: parent.height;"));
    assert!(heading.contains("x: label-text.x + label-text.width + 4px;"));
    assert!(heading.contains("if root.help != \"\": HelpTip {"));
    for decoration in [
        "Image {",
        "with-icon",
        "icon-space",
        "property <image>",
        "ShellPalette.selected",
    ] {
        assert!(!heading.contains(decoration));
    }
    for page in [
        include_str!("../ui/components/general-settings.slint"),
        include_str!("../ui/settings/hotkeys.slint"),
        include_str!("../ui/settings/task-preferences.slint"),
        include_str!("../ui/settings/placeholder.slint"),
        include_str!("../ui/data/storage.slint"),
        PAGE,
        include_str!("../ui/data/transfer.slint"),
    ] {
        let headings = component_blocks(page, "SettingsHeading {");
        assert!(!headings.is_empty());
        for block in headings {
            assert!(!block.contains("with-icon:") && !block.contains("icon:"));
        }
    }
    let sidebar = include_str!("../ui/settings/workspace.slint");
    for (label, icon) in [
        ("通用与外观", "settings.svg"),
        ("快捷键", "keyboard.svg"),
        ("任务偏好", "today.svg"),
        ("数据管理", "notes.svg"),
        ("关于", "info.svg"),
    ] {
        assert!(sidebar.contains(&format!(
            "label: \"{label}\", icon: @image-url(\"../../../../ui/icons/{icon}\")"
        )));
    }
    assert!(sidebar.contains("label: page.label; icon: page.icon;"));
    assert!(source.contains("source: @image-url(\"../../../../ui/icons/info.svg\");"));
}

#[test]
fn test_backup_page_has_three_unnested_groups_with_confirmed_control_ownership() {
    let groups = component_blocks(PAGE, "SettingCard {");
    assert_eq!(groups.len(), 3);
    for (block, title) in groups.iter().zip(["应用管理备份", "手动备份", "手动恢复"])
    {
        assert!(block.contains(&format!("title: \"{title}\";")));
        assert!(!block.contains("SettingCard {"));
    }
    let managed = group("应用管理备份");
    assert!(managed.contains("ManagedBackupSummary { detail: root.view.managed-detail; }"));
    assert!(managed.contains("root.action(\"data:restore-managed\")"));
    assert!(!managed.contains("data:choose-backup") && !managed.contains("data:delete"));
    let manual = group("手动备份");
    for content in [
        "value: root.view.manual-directory;",
        "root.view.database-size",
        "text: root.view.manual-count;",
        "data:choose-directory",
        "data:default-directory",
        "data:open-manual-directory",
        "data:manual-backup",
        "for item[index] in root.rows: ManualBackupRow {",
        "data:previous",
        "data:next",
    ] {
        assert!(manual.contains(content));
    }
    assert_eq!(
        manual
            .matches("Rectangle { height: 1px; background: ShellPalette.border; }")
            .count(),
        2
    );
    let restore = group("手动恢复");
    for content in [
        "data:choose-backup",
        "root.view.has-prepared",
        "root.view.prepared-summary",
        "data:restore-prepared",
    ] {
        assert!(restore.contains(content));
    }
    assert!(!restore.contains("ManualBackupRow {") && !restore.contains("data:manual-backup"));
    assert!(
        !PAGE.contains("title: \"手动备份目录\";") && !PAGE.contains("title: \"创建手动备份\";")
    );
}

#[test]
fn test_manual_backup_rows_keep_global_indices_complete_paths_errors_and_availability() {
    assert!(ROW.contains("background: transparent;"));
    assert!(ROW.contains("max-height: body.preferred-height;"));
    assert!(
        !ROW.contains("SettingCard {")
            && !ROW.contains("border-width:")
            && !ROW.contains("border-radius:")
    );
    assert!(ROW.contains(
        "if root.show-divider: Rectangle { height: 1px; background: ShellPalette.border; }"
    ));
    assert!(ROW.contains("ReadonlyPath { value: root.item.path; }"));
    assert!(ROW.contains(
        "text: root.item.error == \"\" ? root.item.detail : root.item.error; wrap: word-wrap;"
    ));
    assert!(ROW.contains(
        "color: root.item.error == \"\" ? ShellPalette.text-secondary : ShellPalette.danger;"
    ));
    for action in ["restore-row", "delete-row"] {
        assert!(ROW.contains(&format!(
            "root.action(\"data:{action}:\" + root.item.index)"
        )));
        assert!(!ROW.contains(&format!("root.action(\"data:{action}:\" + index)")));
    }
    assert!(ROW.contains("enabled: root.enabled && root.item.valid;"));
    assert!(ROW.contains("dismiss: true; enabled: root.enabled;"));
    let loop_block = component_blocks(PAGE, "for item[index] in root.rows: ManualBackupRow {")[0];
    assert!(loop_block
        .contains("item: item; show-divider: index > 0; enabled: root.enabled && !root.busy;"));
    assert!(loop_block.contains("action(value) => { root.action(value); }"));
    let path = include_str!("../ui/data/path-row.slint");
    assert!(path.contains("text: root.value; read-only: true; single-line: true;"));
    assert!(path.contains("accessible-label: root.value;"));
    assert!(!ROW.contains("TouchArea") && !ROW.contains("FocusScope") && !ROW.contains("Timer {"));
}

#[test]
fn test_backup_actions_keep_existing_focus_busy_rules_and_checked_restore_confirmation() {
    let buttons = component_blocks(PAGE, "ActionButton {");
    for (action, focus, enabled) in [
        (
            "refresh",
            "data:refresh",
            "root.enabled && !root.view.loading",
        ),
        (
            "restore-managed",
            "data:restore-managed",
            "root.enabled && !root.busy && root.view.managed-valid",
        ),
        (
            "choose-directory",
            "data:choose-directory",
            "root.enabled && !root.busy",
        ),
        (
            "manual-backup",
            "data:manual-backup",
            "root.enabled && !root.busy",
        ),
        (
            "choose-backup",
            "data:choose-backup",
            "root.enabled && !root.busy",
        ),
    ] {
        let button = buttons
            .iter()
            .find(|button| button.contains(&format!("root.action(\"data:{action}\")")))
            .unwrap();
        assert!(button.contains(&format!("focus-key: \"{focus}\";")));
        assert!(button.contains(&format!("enabled: {enabled};")));
    }
    let prepared = component_blocks(
        group("手动恢复"),
        "if root.view.has-prepared: VerticalLayout {",
    )[0];
    assert!(prepared.contains("ReadonlySummary { text: root.view.prepared-summary; tonal: true; }"));
    assert!(prepared.contains("danger: true; enabled: root.enabled && !root.busy;"));
    assert!(prepared.contains("root.action(\"data:restore-prepared\")"));
    assert!(PAGE.contains("if root.view.ready || root.view.has-prepared: SettingCard {"));
    for enabled in [
        "root.enabled && root.view.previous",
        "root.enabled && root.view.next",
    ] {
        assert!(group("手动备份").contains(&format!("enabled: {enabled};")));
    }
    let actions = include_str!("../../fastnote-app/src/desktop/data/actions.rs");
    assert!(actions.contains("self.begin_data_task(DataOperation::InspectBackup(path));"));
    assert!(actions.contains("self.show_restore_confirmation(id, &info);"));
    let confirmation = include_str!("../../fastnote-app/src/desktop/data/confirmation.rs");
    assert!(confirmation.contains("DialogKind::Destructive"));
    assert!(confirmation.contains("Some(DataOperation::Restore { preparation: id })"));
    for source in [PAGE, ROW] {
        assert!(
            !source.contains("init =>")
                && !source.contains("Timer {")
                && !source.contains("PopupWindow")
        );
    }
}

#[test]
fn test_backup_loading_empty_risks_and_recent_results_stay_visible_without_extra_cards() {
    assert!(PAGE.contains("if !root.view.ready: Text {"));
    assert!(PAGE.contains(
        "if root.view.load-error != \"\": Text { text: root.view.load-error; wrap: word-wrap;"
    ));
    assert!(PAGE.contains("备份列表尚未读取，请等待或刷新重试。"));
    assert!(PAGE.contains("尚无手动备份") && PAGE.contains("此目录暂不可读取"));
    assert!(PAGE.contains("if !root.view.has-prepared: Text { text: \"尚无已通过检查的备份。\";"));
    assert!(group("手动备份").contains("description: \"备份文件未加密，请妥善保管。\";"));
    assert!(group("手动备份")
        .contains("if root.view.manual-error != \"\": Text { text: root.view.manual-error;"));
    assert!(group("手动恢复").contains(
        "description: \"恢复会完整替换当前数据；执行前创建安全备份，成功后自动重启。\";"
    ));
    let result = component_blocks(PAGE, "if root.view.last-result != \"\" || root.view.last-error != \"\" || root.view.operation-error != \"\": VerticalLayout {")[0];
    assert!(!result.contains("SettingCard {") && !result.contains("border-width:"));
    assert!(result.contains(
        "if root.view.last-result != \"\": Text { text: root.view.last-result; wrap: word-wrap;"
    ));
    assert!(result.contains("text: root.view.last-error != \"\" ? root.view.last-error : root.view.operation-error; wrap: word-wrap;"));
    assert!(result.contains("color: ShellPalette.danger;"));
    assert!(result.contains("if root.view.has-result-file: ActionButton {"));
    assert!(result.contains("root.action(\"data:open-result\")"));
}
