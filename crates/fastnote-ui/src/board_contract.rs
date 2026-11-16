// 只检查共享组件和回调接线；不创建窗口或模拟用户输入。

#[test]
fn test_board_reuses_today_task_row_without_selection_or_detail_button() {
    let board = include_str!("../ui/board/row.slint");
    assert!(board.contains("task := TaskRow {"));
    assert!(board.contains("data: root.data.task; enabled: root.enabled;"));
    assert!(!board.contains("in property <bool> selected"));
    assert!(!board.contains("\"select\""));
    assert!(!board.contains("\"详情\""));
    for (callback, action) in [
        ("opened", "open"),
        ("dates-requested", "dates"),
        ("toggled", "toggle"),
        ("deleted", "delete-task"),
        ("priority-changed", "priority"),
    ] {
        assert!(board.contains(&format!(
            "{callback} => {{ root.action(\"{action}\", root.data.id); }}"
        )));
    }
    let task = include_str!("../ui/tasks/task-row.slint");
    for feature in [
        "TaskSelect {",
        "date-entry := Rectangle {",
        "icons/flag.svg",
        "icons/trash.svg",
        "checkbox: true;",
    ] {
        assert!(task.contains(feature), "{feature}");
    }
}

#[test]
fn test_context_actions_bind_the_pointed_row_and_deletion_snapshot() {
    let page = include_str!("../ui/board/page.slint");
    assert!(!page.contains("root.selected"));
    assert!(!page.contains("selected:"));
    assert!(page.contains("root.context-row = row;"));
    assert!(page.contains("root.begin(\"task-new\", \"\", root.context-row.id);"));
    assert!(page.contains("root.begin(\"move\", root.context-row.id, \"\");"));
    assert!(page.contains("root.action(kind, root.context-row.id);"));
    assert!(page.contains("root.confirm-total = row.total-count;"));
    assert!(page.contains("root.delete-row(root.context-row);"));
    assert!(page.contains("!root.busy && !root.archived"));
    let menu = include_str!("../ui/board/context-menu.slint");
    for action in ["add-child", "rename", "up", "down", "move", "delete"] {
        assert!(menu.contains(&format!("action: \"{action}\"")));
    }
    assert!(menu.contains("Key.Escape"));
    assert!(menu.contains("close-on-click-outside"));
    assert!(menu.find("root.chosen(action);").unwrap() < menu.find("root.close();").unwrap());
    assert!(page.contains("root.action(\"delete-task\", root.context-row.id);"));
    assert!(include_str!("../ui/tasks/task-row.slint").contains("Key.Menu"));
}
