use fastnote_core::{TaskClock, TaskId, TaskRepository};
use fastnote_store::data::{inspect_backup, managed_backup_path};

use super::*;

fn run(worker: &DbWorker, id: u64, operation: DataOperation) {
    let (cancel, receiver) = bounded(256);
    worker.data_run(id, operation, receiver, cancel).unwrap();
}

fn done(worker: &DbWorker, id: u64) -> Result<DataResult, DataError> {
    loop {
        match receive(worker) {
            Reply::DataStarted { id: received, .. } | Reply::DataProgress { id: received, .. }
                if received == id => {}
            Reply::DataDone {
                id: received,
                result,
                residuals,
                ..
            } if received == id => {
                assert!(residuals.is_empty());
                return result;
            }
            _ => panic!("unexpected reply while awaiting data operation"),
        }
    }
}

#[test]
fn test_export_snapshot_retains_fifo_reads_and_writes_then_import_blocks_the_old_process() {
    let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let path = root.path().join("fake.db");
    let destination = root.path().join("fake.fnzip");
    let (worker, entered, resume) = gated_worker(path.clone());
    assert!(matches!(receive(&worker), Reply::Loaded(Ok(_))));
    let first: TaskId = "019a0fff-aaaa-7000-8000-000000000001".parse().unwrap();
    let second: TaskId = "019a0fff-aaaa-7000-8000-000000000002".parse().unwrap();
    worker
        .execute(
            1,
            TaskCommand::CreateTask {
                id: first,
                title: "快照前假任务".into(),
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
    run(&worker, 10, DataOperation::PrepareExport(destination));
    assert!(matches!(
        receive(&worker),
        Reply::DataStarted { id: 10, .. }
    ));
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    worker
        .execute(
            12,
            TaskCommand::CreateTask {
                id: second,
                title: "排队假任务".into(),
            },
            "test",
        )
        .unwrap();
    worker.query(11, Query::TaskDetail(first)).unwrap();
    loop {
        match receive(&worker) {
            Reply::DataProgress { id: 10, .. } => {}
            Reply::Queried {
                id: 11,
                result: Ok(QueryResult::TaskDetail(_)),
            } => break,
            _ => panic!("read-only queries may pass preparation, writes must queue"),
        }
    }
    resume.send(()).unwrap();
    let mut prepared = false;
    loop {
        match receive(&worker) {
            Reply::DataProgress { id: 10, .. } => {}
            Reply::DataDone {
                id: 10,
                result: Ok(DataResult::ExportPreview(info)),
                ..
            } => {
                assert_eq!(info.counts.tasks, 1);
                prepared = true;
            }
            Reply::Executed {
                id: 12,
                result: Ok(_),
            } => {
                assert!(prepared);
                break;
            }
            _ => panic!("snapshot result must precede queued writes"),
        }
    }
    run(&worker, 13, DataOperation::Restore { preparation: 10 });
    assert_eq!(
        done(&worker, 13).err().unwrap().code(),
        DataErrorCode::BackupInvalid
    );
    run(&worker, 14, DataOperation::Export { preparation: 10 });
    let DataResult::Exported(info) = done(&worker, 14).unwrap() else {
        panic!("export expected")
    };
    assert_eq!(info.counts.tasks, 1); // 预览后的排队写入不混进冻结快照。
    run(&worker, 15, DataOperation::Export { preparation: 10 });
    assert_eq!(
        done(&worker, 15).err().unwrap().code(),
        DataErrorCode::ExportFailed
    );
    run(&worker, 16, DataOperation::InspectImport(info.path));
    assert!(matches!(
        done(&worker, 16),
        Ok(DataResult::ImportPreview(_))
    ));
    run(&worker, 17, DataOperation::Import { preparation: 16 });
    assert!(matches!(done(&worker, 17), Ok(DataResult::Imported)));
    worker
        .execute(
            18,
            TaskCommand::CreateTask {
                id: second,
                title: "旧进程禁止写入".into(),
            },
            "test",
        )
        .unwrap();
    assert!(matches!(
        receive(&worker),
        Reply::Executed {
            id: 18,
            result: Err(_)
        }
    ));
    drop(worker);
    let reopened = SqliteSettings::open(&path, crate::clock::SystemClock.now()).unwrap();
    assert!(reopened.task_detail(first).unwrap().is_some());
    assert!(reopened.task_detail(second).unwrap().is_none());
    assert_eq!(
        inspect_backup(&managed_backup_path(&path))
            .unwrap()
            .counts
            .tasks,
        2
    );
}

#[test]
fn test_import_preparation_is_typed_single_use_and_discarding_frees_the_staged_file() {
    let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let worker = DbWorker::spawn(Some(root.path().join("fake.db")), Arc::new(|| {})).unwrap();
    assert!(matches!(receive(&worker), Reply::Loaded(Ok(_))));
    run(
        &worker,
        1,
        DataOperation::PrepareExport(root.path().join("fake.fnzip")),
    );
    assert!(matches!(done(&worker, 1), Ok(DataResult::ExportPreview(_))));
    run(&worker, 2, DataOperation::Export { preparation: 1 });
    let DataResult::Exported(info) = done(&worker, 2).unwrap() else {
        panic!("export expected")
    };
    run(&worker, 3, DataOperation::InspectImport(info.path));
    assert!(matches!(done(&worker, 3), Ok(DataResult::ImportPreview(_))));
    run(&worker, 4, DataOperation::Import { preparation: 99 });
    assert_eq!(
        done(&worker, 4).err().unwrap().code(),
        DataErrorCode::ImportFormat
    );
    worker.data_discard(3).unwrap();
    run(&worker, 5, DataOperation::Import { preparation: 3 });
    assert_eq!(
        done(&worker, 5).err().unwrap().code(),
        DataErrorCode::ImportFormat
    );
    drop(worker);
    assert!(!fs::read_dir(root.path()).unwrap().any(|entry| entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".fastnote-")));
}

#[test]
fn test_real_png_and_jpeg_are_exported_unchanged_and_thumbnails_are_rebuilt_on_import() {
    use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
    use rusqlite::params;
    use std::io::Cursor;

    let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let path = root.path().join("fake.db");
    let now = crate::clock::SystemClock.now();
    drop(SqliteSettings::open(&path, now).unwrap());
    let mut originals = Vec::new();
    {
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection.execute("INSERT INTO journal_entries(id,entry_date,content,created_at,updated_at) VALUES('019a0fff-aaaa-7000-8000-000000000010','2026-11-24','',?1,?1)", [now.to_rfc3339()]).unwrap();
        for (number, format, media) in [
            (0, ImageFormat::Png, "image/png"),
            (1, ImageFormat::Jpeg, "image/jpeg"),
        ] {
            let mut out = Cursor::new(Vec::new());
            DynamicImage::ImageRgb8(RgbImage::from_pixel(32, 16, Rgb([30, 80, 140])))
                .write_to(&mut out, format)
                .unwrap();
            let bytes = out.into_inner();
            let id = format!("019a0fff-aaaa-7000-8000-{:012x}", number + 20);
            connection.execute("INSERT INTO journal_attachments(id,entry_date,position,media_type,width,height,byte_size,thumbnail_size,created_at) VALUES(?1,'2026-11-24',?2,?3,32,16,?4,1,?5)", params![id, number, media, bytes.len() as i64, now.to_rfc3339()]).unwrap();
            connection.execute("INSERT INTO journal_attachment_data(attachment_id,bytes,thumbnail) VALUES(?1,?2,x'00')", params![id, bytes]).unwrap();
            originals.push(bytes);
        }
    }
    let worker = DbWorker::spawn(Some(path.clone()), Arc::new(|| {})).unwrap();
    assert!(matches!(receive(&worker), Reply::Loaded(Ok(_))));
    run(
        &worker,
        1,
        DataOperation::PrepareExport(root.path().join("images.fnzip")),
    );
    assert!(matches!(done(&worker, 1), Ok(DataResult::ExportPreview(_))));
    run(&worker, 2, DataOperation::Export { preparation: 1 });
    let DataResult::Exported(info) = done(&worker, 2).unwrap() else {
        panic!("export expected")
    };
    assert_eq!(info.counts.journal_attachments, 2);
    run(&worker, 3, DataOperation::InspectImport(info.path));
    assert!(matches!(done(&worker, 3), Ok(DataResult::ImportPreview(_))));
    run(&worker, 4, DataOperation::Import { preparation: 3 });
    assert!(matches!(done(&worker, 4), Ok(DataResult::Imported)));
    drop(worker);
    let connection = rusqlite::Connection::open(&path).unwrap();
    let mut statement = connection
        .prepare("SELECT bytes,thumbnail FROM journal_attachment_data ORDER BY attachment_id")
        .unwrap();
    let actual = statement
        .query_map([], |row| {
            Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?))
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    for ((bytes, thumbnail), original) in actual.iter().zip(&originals) {
        assert_eq!(bytes, original);
        assert!(thumbnail.starts_with(&[0xff, 0xd8, 0xff]));
        assert!(thumbnail.len() > 1);
    }
}
