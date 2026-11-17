use fastnote_core::{DateTime, PlanId, TaskKind, Utc};
use fastnote_store::board::{BoardCommand, BoardSnapshot};
use fastnote_store::SqliteSettings;

fn now() -> DateTime<Utc> {
    "2026-11-17T08:00:00Z".parse().unwrap()
}
fn plan() -> PlanId {
    "019a0fff-aaaa-7000-8000-000000000001".parse().unwrap()
}
fn load(store: &mut SqliteSettings) -> BoardSnapshot {
    store
        .board_execute(BoardCommand::Load, false, Some(plan()), now())
        .unwrap()
}
fn command(stage: bool, description: &str, start: &str, end: &str) -> BoardCommand {
    BoardCommand::Add {
        plan: plan(),
        parent: None,
        title: "假节点".into(),
        stage,
        description: description.into(),
        start: start.into(),
        end: end.into(),
    }
}
fn fixture() -> (tempfile::TempDir, SqliteSettings) {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let mut store = SqliteSettings::open(&dir.path().join("creation.db"), now()).unwrap();
    store
        .create_plan(plan(), "假计划", "", None, None, now())
        .unwrap();
    (dir, store)
}

#[test]
fn test_creation_persists_all_fields_after_reopen() {
    let (dir, mut store) = fixture();
    for stage in [false, true] {
        store
            .board_execute(
                command(
                    stage,
                    if stage { "" } else { "\n假描述\n" },
                    "2026-11-18",
                    "2026-11-19",
                ),
                false,
                Some(plan()),
                now(),
            )
            .unwrap();
    }
    drop(store);
    let mut store = SqliteSettings::open(&dir.path().join("creation.db"), now()).unwrap();
    let tasks = load(&mut store).tasks;
    assert_eq!(tasks.len(), 2);
    for task in tasks {
        assert_eq!(task.start_date.unwrap().to_string(), "2026-11-18");
        assert_eq!(task.due_date.unwrap().to_string(), "2026-11-19");
        assert_eq!(
            task.description,
            if task.kind == TaskKind::Stage {
                ""
            } else {
                "\n假描述\n"
            }
        );
    }
}

#[test]
fn test_invalid_creation_leaves_existing_tree_unchanged() {
    let (_dir, mut store) = fixture();
    store
        .board_execute(command(false, "", "", ""), false, Some(plan()), now())
        .unwrap();
    let before = load(&mut store).tasks;
    for cmd in [
        command(false, "", "2026-02-30", ""),
        command(false, "", "2026-11-20", "2026-11-19"),
        command(false, &"文".repeat(10_001), "", ""),
        command(true, "阶段无描述", "", ""),
        BoardCommand::Add {
            parent: Some("019a0fff-aaaa-7000-8000-000000000099".parse().unwrap()),
            plan: plan(),
            title: "假节点".into(),
            stage: false,
            description: String::new(),
            start: String::new(),
            end: String::new(),
        },
    ] {
        assert!(store
            .board_execute(cmd, false, Some(plan()), now())
            .is_err());
        assert_eq!(load(&mut store).tasks, before);
    }
}

#[test]
fn test_insert_failure_rolls_back_parent_status_and_node() {
    let (dir, mut store) = fixture();
    let snapshot = store
        .board_execute(command(false, "", "", ""), false, Some(plan()), now())
        .unwrap();
    let parent = snapshot.tasks[0].id;
    store
        .board_execute(BoardCommand::Status(parent, 2), false, Some(plan()), now())
        .unwrap();
    let before = load(&mut store).tasks;
    let connection = rusqlite::Connection::open(dir.path().join("creation.db")).unwrap();
    connection.execute_batch("CREATE TRIGGER reject_child BEFORE INSERT ON tasks WHEN NEW.parent_id IS NOT NULL BEGIN SELECT RAISE(ABORT, 'injected failure'); END;").unwrap();
    let cmd = BoardCommand::Add {
        plan: plan(),
        parent: Some(parent),
        title: "假子任务".into(),
        stage: false,
        description: "完整描述".into(),
        start: "2026-11-18".into(),
        end: "2026-11-19".into(),
    };
    assert!(store
        .board_execute(cmd, false, Some(plan()), now())
        .is_err());
    assert_eq!(load(&mut store).tasks, before);
    assert!(!load(&mut store).expanded.contains(&parent.to_string()));
}
