use super::*;

fn run_data(worker: &DbWorker, id: u64, operation: DataOperation) {
    let (cancel, receiver) = bounded(256);
    worker.data_run(id, operation, receiver, cancel).unwrap();
    assert!(matches!(receive(worker), Reply::DataStarted { id: started, .. } if started == id));
}

fn completed(worker: &DbWorker, id: u64) -> DataResult {
    loop {
        match receive(worker) {
            Reply::DataProgress { id: progress, .. } if progress == id => {}
            Reply::DataDone {
                id: done,
                result: Ok(result),
                ..
            } if done == id => return result,
            _ => panic!("expected only the current data task's progress and completion"),
        }
    }
}

#[test]
fn test_successful_restore_closes_the_old_writer_and_rejects_queued_writes_until_restart() {
    let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let path = root.path().join("fake.db");
    let worker = DbWorker::spawn(Some(path.clone()), Arc::new(|| {})).unwrap();
    assert!(matches!(receive(&worker), Reply::Loaded(Ok(_))));
    let first = "019a0fff-aaaa-7000-8000-000000000001".parse().unwrap();
    worker
        .execute(
            1,
            TaskCommand::CreateTask {
                id: first,
                title: "备份里的假任务".to_owned(),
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
    run_data(
        &worker,
        2,
        DataOperation::ManualBackup(root.path().join("manual")),
    );
    let DataResult::Created(backup) = completed(&worker, 2) else {
        panic!("manual backup expected")
    };
    let later = "019a0fff-aaaa-7000-8000-000000000002".parse().unwrap();
    worker
        .execute(
            3,
            TaskCommand::CreateTask {
                id: later,
                title: "恢复前新增假任务".to_owned(),
            },
            "test",
        )
        .unwrap();
    assert!(matches!(
        receive(&worker),
        Reply::Executed {
            id: 3,
            result: Ok(_)
        }
    ));
    run_data(&worker, 4, DataOperation::InspectBackup(backup.path));
    assert!(matches!(completed(&worker, 4), DataResult::Inspected(_)));
    run_data(&worker, 5, DataOperation::Restore { preparation: 4 });
    worker
        .execute(
            6,
            TaskCommand::CreateTask {
                id: later,
                title: "旧进程不能提交的假任务".to_owned(),
            },
            "test",
        )
        .unwrap();
    worker.reload().unwrap();
    worker.data_read(7, false).unwrap();
    assert!(matches!(completed(&worker, 5), DataResult::Restored));
    assert!(matches!(
        receive(&worker),
        Reply::Executed {
            id: 6,
            result: Err(_)
        }
    ));
    assert!(matches!(
        receive(&worker),
        Reply::DataRead {
            id: 7,
            result: Err(_)
        }
    ));
    drop(worker);
    let now = "2026-11-24T10:00:00Z".parse().unwrap();
    let restored = SqliteSettings::open(&path, now).unwrap();
    assert!(restored.data_replaced_on_open() && !restored.imported_on_open());
    let slot = fastnote_store::data::managed_backup_path(&path);
    let safety = fastnote_store::data::inspect_backup(&slot).unwrap();
    assert_eq!(safety.kind, fastnote_core::data::BackupKind::PreRestore);
    assert_eq!(safety.counts.tasks, 2);
    let connection = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(
        connection
            .query_row::<i64, _, _>("SELECT count(*) FROM tasks", [], |row| row.get(0))
            .unwrap(),
        1
    );
    assert!(restored.data_revision().unwrap() > safety.data_revision);
}

#[test]
fn test_cancel_before_restore_build_keeps_the_writer_and_does_not_create_a_safety_slot() {
    let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let path = root.path().join("fake.db");
    let worker = DbWorker::spawn(Some(path.clone()), Arc::new(|| {})).unwrap();
    assert!(matches!(receive(&worker), Reply::Loaded(Ok(_))));
    run_data(
        &worker,
        1,
        DataOperation::ManualBackup(root.path().join("manual")),
    );
    let DataResult::Created(backup) = completed(&worker, 1) else {
        panic!("manual backup expected")
    };
    run_data(&worker, 2, DataOperation::InspectBackup(backup.path));
    assert!(matches!(completed(&worker, 2), DataResult::Inspected(_)));
    let (cancel, receiver) = bounded(256);
    cancel.send(()).unwrap();
    worker
        .data_run(
            3,
            DataOperation::Restore { preparation: 2 },
            receiver,
            cancel,
        )
        .unwrap();
    assert!(matches!(receive(&worker), Reply::DataStarted { id: 3, .. }));
    loop {
        match receive(&worker) {
            Reply::DataProgress { id: 3, .. } => {}
            Reply::DataDone {
                id: 3,
                result: Err(error),
                ..
            } => {
                assert_eq!(error.code(), DataErrorCode::Canceled);
                break;
            }
            _ => panic!("restore must cancel before creating its safety slot"),
        }
    }
    let task = "019a0fff-aaaa-7000-8000-000000000001".parse().unwrap();
    worker
        .execute(
            4,
            TaskCommand::CreateTask {
                id: task,
                title: "取消后仍可保存假任务".to_owned(),
            },
            "test",
        )
        .unwrap();
    assert!(matches!(
        receive(&worker),
        Reply::Executed {
            id: 4,
            result: Ok(_)
        }
    ));
    drop(worker);
    assert!(!fastnote_store::data::managed_backup_path(&path).exists());
    assert!(!fs::read_dir(root.path()).unwrap().any(|entry| entry
        .unwrap()
        .path()
        .extension()
        .is_some_and(|extension| extension == "tmp")));
}
