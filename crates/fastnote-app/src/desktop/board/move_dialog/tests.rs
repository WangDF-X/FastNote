use super::*;

fn task(n: u8, kind: TaskKind, parent: Option<TaskId>) -> Task {
    let id = format!("019a0fff-aaaa-7000-8000-{n:012}").parse().unwrap();
    let mut task = Task::new(
        id,
        format!("任务 {n}"),
        "2026-11-17T08:00:00Z".parse().unwrap(),
    )
    .unwrap();
    task.kind = kind;
    task.parent_id = parent;
    task
}

#[test]
fn test_default_selection_is_independent_root() {
    let session = MoveSession::default();
    assert_eq!(session.plan_id(), None);
    assert_eq!(session.stage_id(), None);
    assert_eq!(session.parent_id(), None);
}

#[test]
fn test_stage_and_parent_choices_are_scoped_to_first_level_and_exclude_self() {
    let stage = task(1, TaskKind::Stage, None);
    let root = task(2, TaskKind::Task, None);
    let parent = task(3, TaskKind::Task, Some(stage.id));
    let child = task(4, TaskKind::Task, Some(parent.id));
    let mut session = MoveSession {
        task: Some(parent.id),
        targets: vec![stage.clone(), root.clone(), parent.clone(), child],
        ..Default::default()
    };
    assert_eq!(session.stages().len(), 1);
    assert_eq!(
        session.parents().iter().map(|t| t.id).collect::<Vec<_>>(),
        vec![root.id]
    );
    session.stage = 1;
    assert_eq!(session.stage_id(), Some(stage.id));
    assert!(session.parents().is_empty());
    assert_eq!(session.parent_id(), Some(stage.id));
    session.task = Some(root.id);
    assert_eq!(
        session.parents().iter().map(|t| t.id).collect::<Vec<_>>(),
        vec![parent.id]
    );
    session.parent = 1;
    assert_eq!(session.parent_id(), Some(parent.id));
}
