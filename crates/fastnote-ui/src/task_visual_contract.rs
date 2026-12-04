// D-UI-01：只核对共享组件和回调接线，外观与真实输入仍由用户验收。

#[test]
fn test_board_auxiliary_actions_are_icon_text_ghost_buttons_without_replacing_callbacks() {
    let page = include_str!("../ui/board/page.slint");
    for (label, icon) in [
        ("返回计划列表", "arrow-left"),
        ("刷新", "refresh"),
        ("编辑计划", "note-edit"),
    ] {
        let button = page.split_once(&format!("label: \"{label}\";")).unwrap().1;
        let button = button.split_once("activated =>").unwrap().0;
        assert!(button.contains("ghost: true;"));
        assert!(button.contains("with-icon: true;"));
        assert!(button.contains(&format!("ui/icons/{icon}.svg")));
        assert!(button.contains("enabled: !root.busy;"));
        assert!(!button.contains("width:"));
    }
    assert!(page.contains("root.action(\"back\", \"\");"));
    assert!(page.contains("root.action(\"load\", \"\");"));
    assert!(page.contains("root.begin(\"plan-edit\", root.plan-id, \"\");"));
    assert!(page.contains("parts: root.summary-parts;"));
    assert!(include_str!("../ui/board/row.slint").contains("InfoLine { parts: root.data.info; }"));
}

#[test]
fn test_calendar_navigation_is_lightweight_and_keeps_full_labels_and_directions() {
    let page = include_str!("../ui/calendar/page.slint");
    for action in ["previous", "next", "today", "mode"] {
        let before_action = page
            .split_once(&format!("root.action(\"{action}\");"))
            .unwrap()
            .0;
        let button = before_action.rsplit_once("ActionButton {").unwrap().1;
        assert!(button.contains("ghost: true;"));
        assert!(button.contains("with-icon: true;"));
        assert!(!button.contains("width:"));
    }
    assert!(page.contains("icon-rotation: 0deg;"));
    assert!(page.contains("icon-rotation: 180deg;"));
}

#[test]
fn test_shared_row_keeps_title_flexible_and_a_fixed_compact_date_column_for_aligned_status() {
    let row = include_str!("../ui/tasks/task-row.slint");
    let date = row.split_once("date-entry := Rectangle {").unwrap().1;
    assert!(date.contains("width: 136px; height: TaskStyle.row-height - 8px;"));
    let style = include_str!("../ui/tasks/task-style.slint");
    assert_eq!(
        crate::size_contract::pixels(style, "row-height", false) - 8,
        44
    );
    assert_eq!(
        crate::size_contract::pixels(style, "row-height", true) - 8,
        36
    );
    assert!(!date.contains("date-text.preferred-width"));
    assert!(date.contains(
        "color: root.data.overdue ? TaskStyle.row-danger : ShellPalette.text-secondary;"
    ));
    assert!(!date
        .contains("? TaskStyle.row-danger : ShellPalette.text-secondary; accessible-role: none;"));
    assert!(row.contains("preferred-width: 320px;"));
    assert!(row.contains("parts: root.data.info;"));
    assert!(row.contains("TaskStyle.info-color(root.data.done ? 1"));
    let select = include_str!("../ui/tasks/task-select.slint");
    assert!(select.contains("in property <color> text-color: ShellPalette.text-primary;"));
    assert!(select.contains("color: root.text-color;"));
}
