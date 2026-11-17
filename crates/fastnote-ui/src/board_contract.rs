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

#[test]
fn test_import_is_available_for_tasks_and_stages_and_preserves_destination() {
    let menu = include_str!("../ui/board/context-menu.slint");
    assert_eq!(
        menu.matches("label: \"加入已有任务\", action: \"import\"")
            .count(),
        2
    );
    let page = include_str!("../ui/board/page.slint");
    assert!(page.contains("root.begin(\"import\", \"\", root.context-row.id);"));
    assert!(!page.contains("root.begin(\"import\", \"\", \"\");"));
    assert!(page.contains("root.form-parent = parent;"));
    assert!(page.contains("root.save(root.form-kind,root.form-id,root.form-parent,"));
    assert!(page.contains("root.height - 200px"));
}

#[test]
fn test_top_right_add_control_combines_both_types_and_guards_archived_plans() {
    let page = include_str!("../ui/board/page.slint");
    let add = include_str!("../ui/board/add-button.slint");
    assert_eq!(page.matches("BoardAddButton {").count(), 1);
    assert!(page.contains("if root.plan-id != \"\" && !root.archived: BoardAddButton {"));
    assert!(page.find("BoardAddButton {").unwrap() < page.find("text: root.heading;").unwrap());
    assert!(!page.contains("label: \"＋ 添加任务\""));
    assert!(!page.contains("label: \"＋ 添加阶段\""));
    assert!(add.contains("private property <bool> stage: false;"));
    assert!(add.contains("model: [\"添加任务\", \"添加阶段\"];"));
    assert!(add.contains("root.stage = index == 1;"));
    assert!(add.contains("root.activated(root.stage ? \"stage-new\" : \"task-new\");"));
    assert!(add.contains("if (root.enabled)"));
    assert!(page.contains("|| root.add-menu-open;"));
}
