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
            description: String::new(),
            start: String::new(),
            end: String::new(),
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
fn test_third_level_and_cycle_rejections_leave_original_tree_unchanged() {
    let (_dir, mut store) = fixture();
    let stage = add(&mut store, None, "阶段", true);
    let root = add(&mut store, Some(stage), "任务0", false);
    let child = add(&mut store, Some(root), "任务1", false);
    let other = add(&mut store, Some(stage), "任务2", false);
    let before = run(&mut store, BoardCommand::Load).tasks;
    let attempt = |store: &mut SqliteSettings, command: BoardCommand| {
        store
            .board_execute(command, false, Some(plan()), now())
            .is_err()
    };
    // 子任务不能再有子任务（阶段不占层）。
    assert!(attempt(
        &mut store,
        BoardCommand::Add {
            plan: plan(),
            parent: Some(child),
            title: "第三层".into(),
            description: String::new(),
            start: String::new(),
            end: String::new(),
            stage: false
        }
    ));
    assert!(attempt(
        &mut store,
        BoardCommand::AddChild {
            parent: child,
            title: "第三层".into()
        }
    ));
    // 已有子任务的任务不能成为别人的子任务；也不能移到自己的子任务下。
    for (id, parent) in [(root, other), (root, child), (other, child)] {
        assert!(attempt(
            &mut store,
            BoardCommand::Move {
                id,
                plan: Some(plan()),
                parent: Some(parent),
                before: None,
                detach_dependencies: false
            }
        ));
    }
    assert_eq!(run(&mut store, BoardCommand::Load).tasks, before);
}

#[test]
fn test_add_child_under_standalone_task_inherits_standalone_scope_and_status() {
    let (_dir, mut store) = fixture();
    let host: TaskId = "019a0fff-bbbb-7000-8000-000000000001".parse().unwrap();
    let mut task = fastnote_core::Task::new(host, "独立任务".into(), now()).unwrap();
    task.status = Some(TaskStatus::InProgress);
    store.insert_task(&task).unwrap();
    let snapshot = run(
        &mut store,
        BoardCommand::AddChild {
            parent: host,
            title: "独立子任务".into(),
        },
    );
    assert!(snapshot.tasks.is_empty());
    let targets = run(&mut store, BoardCommand::Targets(None)).targets;
    let child = targets.iter().find(|t| t.title == "独立子任务").unwrap();
    assert_eq!(child.plan_id, None);
    assert_eq!(child.parent_id, Some(host));
    assert_eq!(child.status, Some(TaskStatus::InProgress));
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
                description: String::new(),
                start: String::new(),
                end: String::new(),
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
        let mut root = fastnote_core::Task::new(id, "已有独立任务".into(), now()).unwrap();
        root.start_date = Some("2026-11-12".parse().unwrap());
        root.start_time = Some("09:00:00".parse().unwrap());
        root.due_date = Some("2026-11-13".parse().unwrap());
        root.due_time = Some("18:00:00".parse().unwrap());
        root.priority = fastnote_core::Priority::High;
        store.insert_task(&root).unwrap();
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
        assert_eq!(imported.parent_id, Some(destination));
        assert_eq!(imported.plan_id, Some(plan()));
        assert_eq!(imported.start_date, root.start_date);
        assert_eq!(imported.start_time, root.start_time);
        assert_eq!(imported.due_date, root.due_date);
        assert_eq!(imported.due_time, root.due_time);
        assert_eq!(imported.priority, root.priority);
        assert_eq!(imported.status, root.status);
        let independent = store
            .board_execute(BoardCommand::Targets(None), false, Some(plan()), now())
            .unwrap();
        assert!(!independent.targets.iter().any(|t| t.id == id));
    }
}

#[test]
fn test_child_cannot_change_between_unfinished_states_in_either_write_path() {
    let (_dir, mut store) = fixture();
    let stage = add(&mut store, None, "阶段", true);
    let parent = add(&mut store, Some(stage), "父任务", false);
    let child = add(&mut store, Some(parent), "子任务", false);
    assert!(store
        .board_execute(BoardCommand::Status(child, 1), false, Some(plan()), now())
        .is_err());
    let before = store.task_detail(child).unwrap().unwrap().task;
    let next = before.with_status(TaskStatus::InProgress, now()).unwrap();
    assert!(store.replace_task(&before, &next).is_err());
    assert_eq!(store.task_detail(child).unwrap().unwrap().task, before);
    // A task directly under a stage remains a first-level task.
    run(&mut store, BoardCommand::Status(parent, 1));
    assert_eq!(status_of(&store, child), Some(TaskStatus::InProgress));
}

fn status_of(store: &SqliteSettings, id: TaskId) -> Option<TaskStatus> {
    store.task_detail(id).unwrap().unwrap().task.status
}

#[test]
fn test_children_follow_parent_status_but_done_children_stay_done() {
    let (_dir, mut store) = fixture();
    let parent = add(&mut store, None, "父任务", false);
    let first = add(&mut store, Some(parent), "子一", false);
    let second = add(&mut store, Some(parent), "子二", false);
    run(&mut store, BoardCommand::Status(parent, 1));
    assert_eq!(status_of(&store, first), Some(TaskStatus::InProgress));
    assert_eq!(status_of(&store, second), Some(TaskStatus::InProgress));
    run(&mut store, BoardCommand::Status(first, 2));
    run(&mut store, BoardCommand::Status(parent, 0));
    assert_eq!(status_of(&store, first), Some(TaskStatus::Done));
    assert_eq!(status_of(&store, second), Some(TaskStatus::Todo));
    // 手动完成父任务不改变子任务。
    run(&mut store, BoardCommand::Status(parent, 2));
    assert_eq!(status_of(&store, second), Some(TaskStatus::Todo));
}

#[test]
fn test_reopened_new_and_moved_children_adopt_the_parent_status() {
    let (_dir, mut store) = fixture();
    let parent = add(&mut store, None, "父任务", false);
    let child = add(&mut store, Some(parent), "子任务", false);
    run(&mut store, BoardCommand::Status(parent, 1));
    run(&mut store, BoardCommand::Status(child, 2));
    assert_eq!(status_of(&store, parent), Some(TaskStatus::Done));
    // 重开子任务：父任务自动进行中，子任务跟随。
    run(&mut store, BoardCommand::Status(child, 0));
    assert_eq!(status_of(&store, parent), Some(TaskStatus::InProgress));
    assert_eq!(status_of(&store, child), Some(TaskStatus::InProgress));
    // 新增子任务取父任务当前状态。
    let added = run(
        &mut store,
        BoardCommand::AddChild {
            parent,
            title: "新增".into(),
        },
    )
    .tasks;
    let added = added.iter().find(|t| t.title == "新增").unwrap().id;
    assert_eq!(status_of(&store, added), Some(TaskStatus::InProgress));
    // 移入另一个父任务后取新父任务状态；移出后保持当前状态。
    let other = add(&mut store, None, "另一个父任务", false);
    run(
        &mut store,
        BoardCommand::Move {
            id: added,
            plan: Some(plan()),
            parent: Some(other),
            before: None,
            detach_dependencies: false,
        },
    );
    assert_eq!(status_of(&store, added), Some(TaskStatus::Todo));
    run(&mut store, BoardCommand::Status(other, 1));
    assert_eq!(status_of(&store, added), Some(TaskStatus::InProgress));
}

#[test]
fn test_task_repository_status_changes_make_children_follow_too() {
    let (_dir, mut store) = fixture();
    let parent = add(&mut store, None, "父任务", false);
    let child = add(&mut store, Some(parent), "子任务", false);
    let task = |store: &SqliteSettings, id| store.task_detail(id).unwrap().unwrap().task;
    let before = task(&store, parent);
    let next = before.with_status(TaskStatus::InProgress, now()).unwrap();
    store.replace_task(&before, &next).unwrap();
    assert_eq!(status_of(&store, child), Some(TaskStatus::InProgress));
    let current = task(&store, child);
    let done = current.with_status(TaskStatus::Done, now()).unwrap();
    store.replace_task(&current, &done).unwrap();
    assert_eq!(status_of(&store, parent), Some(TaskStatus::Done));
    let current = task(&store, child);
    let reopened = current.with_status(TaskStatus::Todo, now()).unwrap();
    store.replace_task(&current, &reopened).unwrap();
    assert_eq!(status_of(&store, parent), Some(TaskStatus::InProgress));
    assert_eq!(status_of(&store, child), Some(TaskStatus::InProgress));
}
