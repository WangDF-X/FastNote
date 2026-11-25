use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use fastnote_core::{Command as TaskCommand, Query, QueryResult};

use crate::desktop::worker::DbWorker;

use super::*;

mod restore;
mod transfer;

fn receive(worker: &DbWorker) -> Reply {
    worker
        .replies
        .as_ref()
        .unwrap()
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
}

fn gated_worker(path: std::path::PathBuf) -> (DbWorker, Receiver<()>, Sender<()>) {
    let (entered, observed) = bounded(256);
    let (resume, resumed) = bounded(256);
    let first = AtomicBool::new(true);
    let wake = Arc::new(move || {
        // 通道闸门冻结一个真实数据任务，不睡眠、不操作或创建桌面 UI。
        if std::thread::current().name() == Some("fastnote-data-task")
            && first.swap(false, Ordering::SeqCst)
        {
            entered.send(()).unwrap();
            resumed.recv_timeout(Duration::from_secs(5)).unwrap();
        }
    });
    (DbWorker::spawn(Some(path), wake).unwrap(), observed, resume)
}

#[test]
fn test_online_backup_keeps_read_queries_available_and_write_commands_fifo_after_snapshot() {
    let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let path = root.path().join("fake.db");
    let manual = root.path().join("manual");
    fs::create_dir(&manual).unwrap();
    let (worker, entered, resume) = gated_worker(path);
    assert!(matches!(receive(&worker), Reply::Loaded(Ok(_))));
    let task = "019a0fff-aaaa-7000-8000-000000000001".parse().unwrap();
    worker
        .execute(
            1,
            TaskCommand::CreateTask {
                id: task,
                title: "备份前假任务".to_owned(),
            },
            "test",
        )
        .unwrap();
    assert!(matches!(
        receive(&worker),
        Reply::Executed {
            id: 1,
            result: Ok(_)
        }
    ));
    let (cancel, receiver) = bounded(256);
    worker
        .data_run(10, DataOperation::ManualBackup(manual), receiver, cancel)
        .unwrap();
    assert!(matches!(
        receive(&worker),
        Reply::DataStarted { id: 10, .. }
    ));
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let queued = "019a0fff-aaaa-7000-8000-000000000002".parse().unwrap();
    worker
        .execute(
            12,
            TaskCommand::CreateTask {
                id: queued,
                title: "排队假任务".to_owned(),
            },
            "test",
        )
        .unwrap();
    worker.query(11, Query::TaskDetail(task)).unwrap();
    loop {
        match receive(&worker) {
            Reply::DataProgress { id: 10, .. } => {}
            Reply::Queried {
                id: 11,
                result: Ok(QueryResult::TaskDetail(detail)),
            } => {
                assert_eq!(detail.task.title, "备份前假任务");
                break;
            }
            _ => panic!("only committed reads may pass an active backup"),
        }
    }
    resume.send(()).unwrap();
    let mut completed = false;
    loop {
        match receive(&worker) {
            Reply::DataProgress { id: 10, .. } => {}
            Reply::DataDone {
                id: 10,
                result: Ok(DataResult::Created(info)),
                ..
            } => {
                assert_eq!(info.counts.tasks, 1);
                completed = true;
            }
            Reply::Executed {
                id: 12,
                result: Ok(_),
            } => {
                assert!(completed);
                break;
            }
            _ => panic!("backup completion must precede queued write reply"),
        }
    }
    worker.query(13, Query::TaskDetail(queued)).unwrap();
    assert!(matches!(
        receive(&worker),
        Reply::Queried {
            id: 13,
            result: Ok(_)
        }
    ));
}

#[test]
fn test_second_data_job_is_rejected_without_clearing_the_authoritative_task() {
    let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let (worker, entered, resume) = gated_worker(root.path().join("fake.db"));
    assert!(matches!(receive(&worker), Reply::Loaded(Ok(_))));
    let (cancel, receiver) = bounded(256);
    worker
        .data_run(
            10,
            DataOperation::ManualBackup(root.path().join("manual")),
            receiver,
            cancel.clone(),
        )
        .unwrap();
    assert!(matches!(
        receive(&worker),
        Reply::DataStarted { id: 10, .. }
    ));
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let (other, receiver) = bounded(256);
    worker
        .data_run(
            11,
            DataOperation::InspectBackup(root.path().join("missing.fnsbackup")),
            receiver,
            other,
        )
        .unwrap();
    loop {
        match receive(&worker) {
            Reply::DataProgress { id: 10, .. } => {}
            Reply::DataDone {
                id: 11,
                result: Err(error),
                ..
            } => {
                assert_eq!(error.code(), DataErrorCode::Busy);
                break;
            }
            _ => panic!("second job must not start"),
        }
    }
    cancel.send(()).unwrap();
    resume.send(()).unwrap();
    loop {
        match receive(&worker) {
            Reply::DataProgress { id: 10, .. } => {}
            Reply::DataDone {
                id: 10,
                result: Err(error),
                ..
            } => {
                assert_eq!(error.code(), DataErrorCode::Canceled);
                break;
            }
            _ => panic!("original job must report its own cancellation"),
        }
    }
    drop(worker);
    assert_eq!(fs::read_dir(root.path().join("manual")).unwrap().count(), 0);
}

#[test]
fn test_shutdown_disconnects_progress_and_joins_a_canceled_data_task() {
    let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let (worker, entered, resume) = gated_worker(root.path().join("fake.db"));
    assert!(matches!(receive(&worker), Reply::Loaded(Ok(_))));
    let (cancel, receiver) = bounded(256);
    worker
        .data_run(
            10,
            DataOperation::ManualBackup(root.path().join("manual")),
            receiver,
            cancel.clone(),
        )
        .unwrap();
    assert!(matches!(
        receive(&worker),
        Reply::DataStarted { id: 10, .. }
    ));
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    cancel.send(()).unwrap();
    resume.send(()).unwrap();
    drop(worker);
    assert_eq!(fs::read_dir(root.path().join("manual")).unwrap().count(), 0);
}

#[test]
fn test_disconnected_progress_joins_with_bounded_queued_writes_without_publishing_a_backup() {
    let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let path = root.path().join("fake.db");
    let (mut worker, entered, resume) = gated_worker(path.clone());
    assert!(matches!(receive(&worker), Reply::Loaded(Ok(_))));
    let (cancel, receiver) = bounded(256);
    worker
        .data_run(
            10,
            DataOperation::ManualBackup(root.path().join("manual")),
            receiver,
            cancel,
        )
        .unwrap();
    assert!(matches!(
        receive(&worker),
        Reply::DataStarted { id: 10, .. }
    ));
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let task = "019a0fff-aaaa-7000-8000-000000000001".parse().unwrap();
    for id in 20..276 {
        worker
            .execute(
                id,
                TaskCommand::CreateTask {
                    id: task,
                    title: "退出时未提交假任务".to_owned(),
                },
                "test",
            )
            .unwrap();
    }
    // 与 DbWorker::drop 相同，先关闭结果接收端；不显式发送取消，不操作桌面。
    worker.replies.take();
    resume.send(()).unwrap();
    drop(worker);
    assert!(fs::read_dir(root.path().join("manual"))
        .unwrap()
        .next()
        .is_none());
    let connection = rusqlite::Connection::open(path).unwrap();
    assert_eq!(
        connection
            .query_row::<i64, _, _>("SELECT count(*) FROM tasks", [], |row| row.get(0))
            .unwrap(),
        0
    );
}

#[test]
fn test_read_classification_never_sends_mutating_commands_to_the_read_only_connection() {
    assert!(is_read(&Command::DataRead {
        id: 1,
        backups: true
    }));
    assert!(is_read(&Command::Board {
        id: 1,
        command: fastnote_store::board::BoardCommand::Load,
        archived: false,
        selected: None
    }));
    assert!(!is_read(&Command::Board {
        id: 1,
        command: fastnote_store::board::BoardCommand::Expand(
            "019a0fff-aaaa-7000-8000-000000000001".parse().unwrap(),
            true
        ),
        archived: false,
        selected: None
    }));
    assert!(!is_read(&Command::Reload));
    assert!(!is_read(&Command::Save {
        id: 1,
        changes: vec![],
        checkpoint: true
    }));
}

#[test]
fn test_transfer_start_and_worker_failures_keep_their_diagnostics_with_the_correct_task_category() {
    for (kind, code) in [
        (TaskKind::PrepareExport, DataErrorCode::ExportFailed),
        (TaskKind::Export, DataErrorCode::ExportFailed),
        (TaskKind::InspectImport, DataErrorCode::ImportFailed),
        (TaskKind::Import, DataErrorCode::ImportFailed),
        (TaskKind::ManualBackup, DataErrorCode::BackupFailed),
    ] {
        let error = DataError::from(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "fake failure",
        ));
        let id = error.log_id().to_owned();
        let error = task_error(kind, error);
        assert_eq!(error.code(), code);
        assert_eq!(error.log_id(), id);
        assert!(error.storage_error().is_some());
        for stable in [
            DataErrorCode::Canceled,
            DataErrorCode::Full,
            DataErrorCode::PathInvalid,
        ] {
            assert_eq!(task_error(kind, DataError::new(stable)).code(), stable);
        }
    }
}
