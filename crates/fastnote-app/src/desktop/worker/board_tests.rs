use std::time::Duration;

use super::*;
use fastnote_store::board::BoardCommand;

fn receive(worker: &DbWorker) -> Reply {
    worker
        .replies
        .as_ref()
        .unwrap()
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
}

#[test]
fn test_board_and_shared_task_queries_use_same_fifo_database() {
    let directory = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let worker = DbWorker::spawn(Some(directory.path().join("board.db")), Arc::new(|| {})).unwrap();
    assert!(matches!(receive(&worker), Reply::Loaded(Ok(_))));
    worker
        .board(
            1,
            BoardCommand::SavePlan {
                id: None,
                name: "假计划".into(),
                description: "".into(),
                start: "".into(),
                end: "".into(),
            },
            false,
            None,
        )
        .unwrap();
    let Reply::Board {
        id: 1,
        result: Ok(snapshot),
    } = receive(&worker)
    else {
        panic!("expected board snapshot");
    };
    let plan = snapshot.selected.unwrap();
    worker
        .board(
            2,
            BoardCommand::Add {
                plan,
                parent: None,
                title: "假任务".into(),
                description: String::new(),
                start: String::new(),
                end: String::new(),
                stage: false,
            },
            false,
            Some(plan),
        )
        .unwrap();
    let Reply::Board {
        id: 2,
        result: Ok(snapshot),
    } = receive(&worker)
    else {
        panic!("expected task creation");
    };
    let task = snapshot.tasks[0].id;
    worker.query(3, Query::TaskDetail(task)).unwrap();
    let Reply::Queried {
        id: 3,
        result: Ok(QueryResult::TaskDetail(detail)),
    } = receive(&worker)
    else {
        panic!("expected shared task detail");
    };
    assert_eq!(detail.task.plan_id, Some(plan));
    assert_eq!(detail.task.title, "假任务");
}
