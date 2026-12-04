use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::time::Duration;

use fastnote_core::data::{DataErrorCode, DataPhase};
use fastnote_store::data::DataTaskControl;

use super::support::{files, now, Fixture};

#[test]
fn test_failed_setting_rollback_keeps_both_directories_and_all_destination_backups() {
    let mut fixture = Fixture::new();
    fixture.seed();
    for _ in 0..2 {
        fixture
            .store
            .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
            .unwrap();
    }
    let originals: Vec<_> = files(&fixture.manual)
        .into_iter()
        .map(|path| {
            let bytes = fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect();
    let connection = fixture.external();
    connection
        .execute(
            "INSERT INTO app_meta(key,value) VALUES('fake_rollback_dir',?1)",
            [fixture.manual.to_str().unwrap()],
        )
        .unwrap();
    connection.execute_batch("CREATE TRIGGER reject_fake_directory_rollback BEFORE UPDATE ON app_settings WHEN NEW.key='data.backup_dir' AND NEW.value=(SELECT value FROM app_meta WHERE key='fake_rollback_dir') BEGIN SELECT RAISE(ABORT,'fake rollback failure'); END;").unwrap();
    drop(connection);
    let locked = originals.last().unwrap().0.clone();
    let (sender, handles) = crossbeam_channel::bounded(256);
    let mut control = DataTaskControl::new(crossbeam_channel::never(), move |progress| {
        if progress.phase == DataPhase::Committing {
            sender
                .send(
                    fs::File::options()
                        .read(true)
                        .share_mode(3)
                        .open(&locked)
                        .unwrap(),
                )
                .unwrap();
        }
        true
    });
    let target = fixture.root.path().join("rollback-failed-target");
    let error = fixture
        .store
        .move_backup_directory(&target, false, now(), &mut control)
        .unwrap_err();
    drop(handles.recv_timeout(Duration::from_secs(5)).unwrap());
    assert_eq!(
        fixture.store.data_preferences().unwrap().backup_dir,
        target.to_str().unwrap()
    );
    for (source, bytes) in originals {
        assert_eq!(fs::read(&source).unwrap(), bytes);
        let destination = target.join(source.file_name().unwrap());
        assert_eq!(fs::read(&destination).unwrap(), bytes);
        assert!(error.residual_paths().contains(&destination));
    }
    assert_eq!(files(&target).len(), 2);
    assert!(error.residual_paths().contains(&fixture.manual));
    assert!(error.residual_paths().contains(&target));
    assert!(!error.requires_restart());
}

#[test]
fn test_source_deletion_failure_rebuilds_already_deleted_sources_and_rolls_back_setting() {
    let mut fixture = Fixture::new();
    fixture.seed();
    fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap();
    fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap();
    let originals: Vec<_> = files(&fixture.manual)
        .into_iter()
        .map(|path| {
            let bytes = fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect();
    let locked = originals.last().unwrap().0.clone();
    let (sender, receiver) = crossbeam_channel::bounded(256);
    let mut control = DataTaskControl::new(crossbeam_channel::never(), move |progress| {
        if progress.phase == DataPhase::Committing {
            sender
                .send(
                    fs::File::options()
                        .read(true)
                        .share_mode(3)
                        .open(&locked)
                        .unwrap(),
                )
                .unwrap();
        }
        true
    });
    let target = fixture.root.path().join("failed-target");
    assert!(fixture
        .store
        .move_backup_directory(&target, false, now(), &mut control)
        .is_err());
    drop(receiver.recv_timeout(Duration::from_secs(5)).unwrap());
    for (path, bytes) in originals {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
    assert_eq!(
        fixture.store.data_preferences().unwrap().backup_dir,
        fixture.manual.to_str().unwrap()
    );
    assert!(files(&target).is_empty());
}

#[test]
fn test_failed_cleanup_lists_residual_copy_without_changing_source_setting_or_files() {
    let mut fixture = Fixture::new();
    fixture.seed();
    fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap();
    let target = fixture.root.path().join("canceled-target");
    let selected = target.clone();
    let (handle_sender, handles) = crossbeam_channel::bounded(256);
    let (cancel, receiver) = crossbeam_channel::bounded(256);
    let mut control = DataTaskControl::new(receiver, move |progress| {
        if progress.phase == DataPhase::Checking {
            let copied = files(&selected).pop().unwrap();
            handle_sender
                .send(
                    fs::File::options()
                        .read(true)
                        .share_mode(3)
                        .open(copied)
                        .unwrap(),
                )
                .unwrap();
            cancel.send(()).unwrap();
        }
        true
    });
    let error = fixture
        .store
        .move_backup_directory(&target, false, now(), &mut control)
        .unwrap_err();
    assert_eq!(error.code(), DataErrorCode::Canceled);
    assert_eq!(error.residual_paths(), files(&target));
    assert_eq!(
        fixture.store.data_preferences().unwrap().backup_dir,
        fixture.manual.to_str().unwrap()
    );
    assert_eq!(files(&fixture.manual).len(), 1);
    drop(handles.recv_timeout(Duration::from_secs(5)).unwrap());
}

#[test]
fn test_canceled_backup_reports_a_locked_temporary_file_and_never_publishes_it() {
    let mut fixture = Fixture::new();
    fixture.seed();
    fixture.store.acknowledge_data_notice(false, now()).unwrap();
    let before = fixture.store.data_revision().unwrap();
    let manual = fixture.manual.clone();
    let (handles, handle_receiver) = crossbeam_channel::bounded(256);
    let (cancel, receiver) = crossbeam_channel::bounded(256);
    let mut control = DataTaskControl::new(receiver, move |progress| {
        if progress.phase == DataPhase::Checking {
            let temporary = files(&manual)
                .into_iter()
                .find(|path| path.extension().is_some_and(|ext| ext == "tmp"))
                .unwrap();
            handles
                .send(
                    fs::File::options()
                        .read(true)
                        .share_mode(3)
                        .open(temporary)
                        .unwrap(),
                )
                .unwrap();
            cancel.send(()).unwrap();
        }
        true
    });
    let error = fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut control)
        .unwrap_err();
    assert_eq!(error.code(), DataErrorCode::Canceled);
    assert_eq!(error.residual_paths(), files(&fixture.manual));
    assert!(error
        .residual_paths()
        .iter()
        .all(|path| path.extension().unwrap() == "tmp"));
    assert_eq!(fixture.store.data_revision().unwrap(), before);
    drop(
        handle_receiver
            .recv_timeout(Duration::from_secs(5))
            .unwrap(),
    );
}

#[test]
fn test_staging_cancellation_cleans_input_and_does_not_create_a_safety_backup() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let source = fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap()
        .path;
    let (cancel, receiver) = crossbeam_channel::bounded(256);
    let mut control = DataTaskControl::new(receiver, move |progress| {
        if progress.phase == DataPhase::Checking {
            cancel.send(()).unwrap();
        }
        true
    });
    let result = fixture.store.prepare_restore(&source, &mut control);
    assert_eq!(result.err().unwrap().code(), DataErrorCode::Canceled);
    assert!(source.is_file());
    assert_eq!(
        files(fixture.path.parent().unwrap().join("backups").as_path()).len(),
        0
    );
    assert!(!files(fixture.root.path())
        .iter()
        .any(|path| path.extension().is_some_and(|ext| ext == "tmp")));
}
