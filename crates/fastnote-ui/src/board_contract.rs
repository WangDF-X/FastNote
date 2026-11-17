// 只检查共享组件和回调接线；不创建窗口或模拟用户输入。

#[test]
fn test_plan_list_edit_uses_row_id_and_is_hidden_for_archived_plans() {
    let row = include_str!("../ui/board/row.slint");
    assert!(row.contains("if root.plan-list && root.plan-editable: ActionButton {"));
    assert!(row.contains("root.action(\"plan-edit\", root.data.id);"));
    let page = include_str!("../ui/board/page.slint");
    assert!(page.contains("plan-editable: !root.archived;"));
    assert!(page.contains("if (kind == \"plan-edit\") { root.begin(kind, id, \"\"); }"));
    let forms = include_str!("../../fastnote-app/src/desktop/board/forms.rs");
    assert!(forms.contains(".find(|p| p.id.to_string() == value)"));
}

#[test]
fn test_restore_plan_uses_undo_instead_of_refresh_icon() {
    let page = include_str!("../ui/board/page.slint");
    assert!(page.contains("icon: root.archived ? @image-url(\"../../../../ui/icons/undo.svg\")"));
    assert!(page.contains("label: \"刷新\"; ghost: true; with-icon: true; icon: @image-url(\"../../../../ui/icons/refresh.svg\")"));
    assert_ne!(
        include_str!("../../../ui/icons/undo.svg"),
        include_str!("../../../ui/icons/refresh.svg")
    );
}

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
fn test_subtask_menu_omits_add_actions_and_errors_are_not_persistent_under_heading() {
    let menu = include_str!("../ui/board/context-menu.slint");
    let subtask = menu
        .split_once("] : root.subtask ? [")
        .expect("subtask menu")
        .1
        .split_once("] : [")
        .expect("parent menu")
        .0;
    assert!(!subtask.contains("action: \"add-child\""));
    assert!(!subtask.contains("action: \"import\""));
    assert!(subtask.contains("action: \"move\""));
    let page = include_str!("../ui/board/page.slint");
    assert!(page.contains("subtask: root.context-row.task.is-child;"));
    assert!(!page.contains("if root.error != \"\": Text { text: root.error; color: ShellPalette.danger; wrap: word-wrap; }\n        if root.busy:"));
}

#[test]
fn test_tree_arrows_are_inside_their_task_or_stage_surface() {
    let row = include_str!("../ui/tasks/task-row.slint");
    assert!(row.contains("if root.tree-controls: Rectangle {"));
    assert!(row.contains("width: 24px; height: TaskStyle.control-height;"));
    let today = include_str!("../ui/tasks/tree-row.slint");
    assert!(today.contains("tree-controls: true; tree-expandable: root.data.expandable;"));
    let board = include_str!("../ui/board/row.slint");
    assert!(board.contains("tree-controls: true; tree-expandable: root.data.children;"));
    assert!(board.contains("if root.data.stage: TaskIconButton {"));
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
