use fastnote_core::{DateTime, PlanId, TaskId, TaskRepository, TaskStatus, Utc};
use fastnote_store::board::{BoardCommand, BoardError, BoardSnapshot};
use fastnote_store::SqliteSettings;

fn now() -> DateTime<Utc> {
    "2026-11-12T08:00:00Z".parse().unwrap()
}
fn plan() -> PlanId {
    "019a0fff-aaaa-7000-8000-000000000001".parse().unwrap()
}
fn run(store: &mut SqliteSettings, command: BoardCommand) -> BoardSnapshot {
    store
        .board_execute(command, false, Some(plan()), now())
        .unwrap()
}
fn add(store: &mut SqliteSettings, parent: Option<TaskId>, title: &str, stage: bool) -> TaskId {
    let snapshot = run(
        store,
        BoardCommand::Add {
            plan: plan(),
            parent,
            title: title.into(),
            stage,
        },
    );
    snapshot.tasks.iter().find(|t| t.title == title).unwrap().id
}
fn fixture() -> (tempfile::TempDir, SqliteSettings) {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let mut store = SqliteSettings::open(&dir.path().join("board.db"), now()).unwrap();
    store
        .create_plan(plan(), "假计划", "", None, None, now())
        .unwrap();
    (dir, store)
}

#[test]
fn test_stage_delete_keeps_full_subtree_and_expansion_survives_reopen() {
    let (dir, mut store) = fixture();
    let stage = add(&mut store, None, "阶段", true);
    let parent = add(&mut store, Some(stage), "父任务", false);
    let child = add(&mut store, Some(parent), "子任务", false);
    run(&mut store, BoardCommand::Expand(stage, true));
    drop(store);
    let mut store = SqliteSettings::open(&dir.path().join("board.db"), now()).unwrap();
    assert!(run(&mut store, BoardCommand::Load)
        .expanded
        .contains(&stage.to_string()));
    let snapshot = run(&mut store, BoardCommand::Delete(stage, false));
    assert_eq!(snapshot.tasks.len(), 2);
    assert_eq!(
        snapshot
            .tasks
            .iter()
            .find(|t| t.id == parent)
            .unwrap()
            .parent_id,
        None
    );
    assert_eq!(
        snapshot
            .tasks
            .iter()
            .find(|t| t.id == child)
            .unwrap()
            .parent_id,
        Some(parent)
    );
}

#[test]
fn test_depth_and_cycle_rejections_leave_original_tree_unchanged() {
    let (_dir, mut store) = fixture();
    let stage = add(&mut store, None, "阶段", true);
    let mut parent = stage;
    for i in 0..4 {
        parent = add(&mut store, Some(parent), &format!("任务{i}"), false);
    }
    let before = run(&mut store, BoardCommand::Load).tasks;
    assert!(store
        .board_execute(
            BoardCommand::Add {
                plan: plan(),
                parent: Some(parent),
                title: "超限".into(),
                stage: false
            },
            false,
            Some(plan()),
            now()
        )
        .is_err());
    let root = before.iter().find(|t| t.title == "任务0").unwrap().id;
    assert!(store
        .board_execute(
            BoardCommand::Move {
                id: root,
                plan: Some(plan()),
                parent: Some(parent),
                before: None,
                detach_dependencies: false
            },
            false,
            Some(plan()),
            now()
        )
        .is_err());
    assert_eq!(run(&mut store, BoardCommand::Load).tasks, before);
}

#[test]
fn test_leaf_completion_and_reopen_propagate_to_ancestors() {
    let (_dir, mut store) = fixture();
    let parent = add(&mut store, None, "父任务", false);
    let child = add(&mut store, Some(parent), "子任务", false);
    run(&mut store, BoardCommand::Status(child, 2));
    assert_eq!(
        store.task_detail(parent).unwrap().unwrap().task.status,
        Some(TaskStatus::Done)
    );
    run(&mut store, BoardCommand::Status(child, 1));
    assert_eq!(
        store.task_detail(parent).unwrap().unwrap().task.status,
        Some(TaskStatus::InProgress)
    );
}

#[test]
fn test_cross_plan_dependency_confirmation_rolls_back_then_detaches_only_conflicts() {
    let (dir, mut store) = fixture();
    let a = add(&mut store, None, "任务A", false);
    let b = add(&mut store, None, "任务B", false);
    let c = add(&mut store, None, "任务C", false);
    let other: PlanId = "019a0fff-aaaa-7000-8000-000000000002".parse().unwrap();
    store
        .create_plan(other, "另一计划", "", None, None, now())
        .unwrap();
    let conn = rusqlite::Connection::open(dir.path().join("board.db")).unwrap();
    for (from, to) in [(a, b), (c, b)] {
        conn.execute(
            "INSERT INTO task_dependencies(task_id,depends_on_task_id,created_at) VALUES(?1,?2,?3)",
            rusqlite::params![from.to_string(), to.to_string(), now().to_rfc3339()],
        )
        .unwrap();
    }
    let command = |detach| BoardCommand::Move {
        id: a,
        plan: Some(other),
        parent: None,
        before: None,
        detach_dependencies: detach,
    };
    assert!(matches!(
        store.board_execute(command(false), false, Some(plan()), now()),
        Err(BoardError::Dependencies(1))
    ));
    assert_eq!(
        store.task_detail(a).unwrap().unwrap().task.plan_id,
        Some(plan())
    );
    run(&mut store, command(true));
    assert_eq!(
        store.task_detail(a).unwrap().unwrap().task.plan_id,
        Some(other)
    );
    let count: i64 = conn
        .query_row("SELECT count(*) FROM task_dependencies", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn test_cascade_deletion_and_archived_read_only() {
    let (_dir, mut store) = fixture();
    let parent = add(&mut store, None, "父任务", false);
    add(&mut store, Some(parent), "子任务", false);
    store.set_plan_archived(plan(), true, now()).unwrap();
    assert!(store
        .board_execute(
            BoardCommand::Delete(parent, true),
            true,
            Some(plan()),
            now()
        )
        .is_err());
    store.set_plan_archived(plan(), false, now()).unwrap();
    assert!(run(&mut store, BoardCommand::Delete(parent, true))
        .tasks
        .is_empty());
}

#[test]
fn test_failed_move_rolls_back_entire_subtree_and_dates() {
    let (dir, mut store) = fixture();
    let stage = add(&mut store, None, "阶段", true);
    let parent = add(&mut store, None, "父任务", false);
    let child = add(&mut store, Some(parent), "子任务", false);
    let before = run(&mut store, BoardCommand::Load).tasks;
    let connection = rusqlite::Connection::open(dir.path().join("board.db")).unwrap();
    connection.execute_batch("CREATE TRIGGER reject_move BEFORE UPDATE ON plans BEGIN SELECT RAISE(ABORT,'fake failure'); END").unwrap();
    assert!(store
        .board_execute(
            BoardCommand::Move {
                id: parent,
                plan: Some(plan()),
                parent: Some(stage),
                before: None,
                detach_dependencies: false
            },
            false,
            Some(plan()),
            now()
        )
        .is_err());
    assert_eq!(run(&mut store, BoardCommand::Load).tasks, before);
    assert_eq!(
        store.task_detail(child).unwrap().unwrap().task.parent_id,
        Some(parent)
    );
}

#[test]
fn test_shared_task_repository_status_updates_parent_and_plan_summary() {
    let (_dir, mut store) = fixture();
    let parent = add(&mut store, None, "父任务", false);
    let child = add(&mut store, Some(parent), "子任务", false);
    let old = store.task_detail(child).unwrap().unwrap().task;
    let next = old.with_status(TaskStatus::Done, now()).unwrap();
    store.replace_task(&old, &next).unwrap();
    let snapshot = run(&mut store, BoardCommand::Load);
    assert_eq!(
        snapshot
            .tasks
            .iter()
            .find(|t| t.id == parent)
            .unwrap()
            .status,
        Some(TaskStatus::Done)
    );
    assert_eq!(snapshot.counts[&plan()].done, 1);
    assert_eq!(snapshot.counts[&plan()].total, 1);
}

#[test]
fn test_stage_dates_validate_and_archive_snapshot_remains_readable() {
    let (_dir, mut store) = fixture();
    let stage = add(&mut store, None, "阶段", true);
    assert!(store
        .board_execute(
            BoardCommand::StageDates(
                stage,
                "改名".into(),
                "2026-12-01".into(),
                "2026-11-01".into()
            ),
            false,
            Some(plan()),
            now()
        )
        .is_err());
    let snapshot = run(&mut store, BoardCommand::Load);
    assert_eq!(snapshot.tasks[0].title, "阶段");
    store.set_plan_archived(plan(), true, now()).unwrap();
    let snapshot = store
        .board_execute(BoardCommand::Load, true, Some(plan()), now())
        .unwrap();
    assert_eq!(snapshot.tasks.len(), 1);
}

#[test]
fn test_board_status_does_not_reorder_unrelated_plans_or_independent_tasks() {
    let (dir, mut store) = fixture();
    let task = add(&mut store, None, "当前计划任务", false);
    let other: PlanId = "019a0fff-aaaa-7000-8000-000000000002".parse().unwrap();
    store
        .create_plan(other, "其他计划", "", None, None, now())
        .unwrap();
    let snapshot = store
        .board_execute(
            BoardCommand::Add {
                plan: other,
                parent: None,
                title: "其他任务".into(),
                stage: false,
            },
            false,
            Some(other),
            now(),
        )
        .unwrap();
    let other_task = snapshot.tasks[0].id;
    let independent: TaskId = "019a0fff-aaaa-7000-8000-000000000003".parse().unwrap();
    store
        .insert_task(&fastnote_core::Task::new(independent, "独立任务".into(), now()).unwrap())
        .unwrap();
    let conn = rusqlite::Connection::open(dir.path().join("board.db")).unwrap();
    conn.execute(
        "UPDATE tasks SET sort_order=4096 WHERE id IN (?1,?2)",
        rusqlite::params![other_task.to_string(), independent.to_string()],
    )
    .unwrap();
    let before_other = store.task_detail(other_task).unwrap().unwrap().task;
    let before_independent = store.task_detail(independent).unwrap().unwrap().task;
    let later: DateTime<Utc> = "2026-11-13T08:00:00Z".parse().unwrap();
    store
        .board_execute(BoardCommand::Status(task, 1), false, Some(plan()), later)
        .unwrap();
    assert_eq!(
        store.task_detail(other_task).unwrap().unwrap().task,
        before_other
    );
    assert_eq!(
        store.task_detail(independent).unwrap().unwrap().task,
        before_independent
    );
}

#[test]
fn test_import_independent_subtree_under_task_or_stage_preserves_schedule() {
    for stage in [false, true] {
        let (_dir, mut store) = fixture();
        let destination = add(&mut store, None, "加入目标", stage);
        let id: TaskId = "019a0fff-bbbb-7000-8000-000000000001".parse().unwrap();
        let child_id: TaskId = "019a0fff-bbbb-7000-8000-000000000002".parse().unwrap();
        let mut root = fastnote_core::Task::new(id, "已有独立任务".into(), now()).unwrap();
        root.start_date = Some("2026-11-12".parse().unwrap());
        root.start_time = Some("09:00:00".parse().unwrap());
        root.due_date = Some("2026-11-13".parse().unwrap());
        root.due_time = Some("18:00:00".parse().unwrap());
        root.priority = fastnote_core::Priority::High;
        store.insert_task(&root).unwrap();
        let child = fastnote_core::Task::new(child_id, "已有子任务".into(), now()).unwrap();
        store.insert_task(&child).unwrap();
        run(
            &mut store,
            BoardCommand::Move {
                id: child_id,
                plan: None,
                parent: Some(id),
                before: None,
                detach_dependencies: false,
            },
        );
        run(
            &mut store,
            BoardCommand::Move {
                id,
                plan: Some(plan()),
                parent: Some(destination),
                before: None,
                detach_dependencies: false,
            },
        );
        let imported = store.task_detail(id).unwrap().unwrap().task;
        let imported_child = store.task_detail(child_id).unwrap().unwrap().task;
        assert_eq!(imported.parent_id, Some(destination));
        assert_eq!(imported.plan_id, Some(plan()));
        assert_eq!(imported.start_date, root.start_date);
        assert_eq!(imported.start_time, root.start_time);
        assert_eq!(imported.due_date, root.due_date);
        assert_eq!(imported.due_time, root.due_time);
        assert_eq!(imported.priority, root.priority);
        assert_eq!(imported.status, root.status);
        assert_eq!(imported_child.parent_id, Some(id));
        assert_eq!(imported_child.plan_id, Some(plan()));
        assert_eq!(imported_child.status, child.status);
        let independent = store
            .board_execute(BoardCommand::Targets(None), false, Some(plan()), now())
            .unwrap();
        assert!(!independent
            .targets
            .iter()
            .any(|t| t.id == id || t.id == child_id));
    }
}
