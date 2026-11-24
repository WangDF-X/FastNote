use std::fs;

use fastnote_core::data::{BackupKind, DataPhase};
use fastnote_store::data::{
    inspect_backup, managed_backup_path, DataError, DataErrorCode, DataTaskControl,
};

use super::support::*;

#[test]
fn test_canceling_import_before_or_after_backup_keeps_current_data_and_cleans_sources() {
    for after_backup in [false, true] {
        let mut fixture = seed();
        let info = export(&mut fixture);
        let before = table(&fixture.external(), "notes");
        let prepared = fixture
            .store
            .prepare_import(&info.path, processor, &mut DataTaskControl::silent())
            .unwrap();
        let (cancel, receiver) = crossbeam_channel::bounded(256);
        if !after_backup {
            cancel.send(()).unwrap();
        }
        let mut control = DataTaskControl::new(receiver, move |progress| {
            !(after_backup && progress.phase == DataPhase::Writing && progress.percent >= 55)
        });
        assert_eq!(
            fixture
                .store
                .build_import(prepared, now(), processor, &mut control)
                .err()
                .unwrap()
                .code(),
            DataErrorCode::Canceled
        );
        assert_eq!(table(&fixture.external(), "notes"), before);
        if after_backup {
            assert_eq!(
                inspect_backup(&managed_backup_path(&fixture.path))
                    .unwrap()
                    .kind,
                BackupKind::PreImport
            );
        } else {
            assert!(!managed_backup_path(&fixture.path).exists());
        }
        assert!(temporary(fixture.root.path()).is_empty());
    }
}

#[test]
fn test_failure_while_rebuilding_images_after_backup_discards_only_the_temporary_database() {
    let mut fixture = seed();
    let info = export(&mut fixture);
    let before = table(&fixture.external(), "notes");
    let prepared = fixture
        .store
        .prepare_import(&info.path, processor, &mut DataTaskControl::silent())
        .unwrap();
    let mut called = 0;
    let fail_second = |bytes: &[u8]| {
        called += 1;
        if called == 2 {
            Err(DataError::new(DataErrorCode::ImportFailed))
        } else {
            processor(bytes)
        }
    };
    assert_eq!(
        fixture
            .store
            .build_import(prepared, now(), fail_second, &mut DataTaskControl::silent())
            .err()
            .unwrap()
            .code(),
        DataErrorCode::ImportFailed
    );
    assert_eq!(table(&fixture.external(), "notes"), before);
    assert_eq!(
        inspect_backup(&managed_backup_path(&fixture.path))
            .unwrap()
            .kind,
        BackupKind::PreImport
    );
    assert!(temporary(fixture.root.path()).is_empty());
}

#[test]
fn test_locked_safety_backup_aborts_import_before_replacing_current_data() {
    use std::os::windows::fs::OpenOptionsExt;
    let mut fixture = seed();
    let info = export(&mut fixture);
    let old = fixture
        .store
        .create_managed_backup(
            BackupKind::PreRestore,
            now(),
            None,
            &mut DataTaskControl::silent(),
        )
        .unwrap();
    let prepared = fixture
        .store
        .prepare_import(&info.path, processor, &mut DataTaskControl::silent())
        .unwrap();
    let before = table(&fixture.external(), "notes");
    let old_bytes = fs::read(&old.path).unwrap();
    let pin = fs::File::options()
        .read(true)
        .share_mode(0)
        .open(&old.path)
        .unwrap();
    assert!(fixture
        .store
        .build_import(prepared, now(), processor, &mut DataTaskControl::silent())
        .is_err());
    drop(pin);
    assert_eq!(fs::read(&old.path).unwrap(), old_bytes);
    assert_eq!(table(&fixture.external(), "notes"), before);
    assert!(temporary(fixture.root.path()).is_empty());
}

#[test]
fn test_export_cancellation_before_publish_leaves_no_archive_or_temporary_snapshot() {
    let mut fixture = seed();
    let path = fixture.root.path().join("cancel.fnzip");
    let prepared = fixture
        .store
        .prepare_export(&path, now(), processor, &mut DataTaskControl::silent())
        .unwrap();
    let mut control = DataTaskControl::new(crossbeam_channel::never(), |progress| {
        progress.phase != DataPhase::Writing
    });
    assert_eq!(
        fixture
            .store
            .finish_export(prepared, processor, &mut control)
            .err()
            .unwrap()
            .code(),
        DataErrorCode::Canceled
    );
    assert!(!path.exists());
    assert!(temporary(fixture.root.path()).is_empty());
}

#[test]
fn test_canceling_preflight_does_not_acknowledge_notice_or_make_backups() {
    let mut fixture = Fixture::new();
    let path = fixture.root.path().join("cancel.fnzip");
    let (cancel, receiver) = crossbeam_channel::bounded(256);
    cancel.send(()).unwrap();
    assert_eq!(
        fixture
            .store
            .prepare_export(
                &path,
                now(),
                processor,
                &mut DataTaskControl::new(receiver, |_| true)
            )
            .err()
            .unwrap()
            .code(),
        DataErrorCode::Canceled
    );
    assert!(
        !fixture
            .store
            .data_preferences()
            .unwrap()
            .full_export_notice_ack
    );
    assert!(!path.exists());
}

#[test]
fn test_export_rejects_oversized_markdown_and_invalid_current_data_without_publishing() {
    for oversized in [false, true] {
        let mut fixture = seed();
        if oversized {
            fixture
                .external()
                .execute("UPDATE notes SET content=?1", ["😀".repeat(20_000)])
                .unwrap();
        } else {
            fixture
                .external()
                .execute_batch("UPDATE tasks SET sort_order=0;")
                .unwrap();
        }
        let path = fixture.root.path().join("bad.fnzip");
        let error = fixture
            .store
            .prepare_export(&path, now(), processor, &mut DataTaskControl::silent())
            .err()
            .unwrap();
        assert_eq!(
            error.code(),
            if oversized {
                DataErrorCode::ExportTooLarge
            } else {
                DataErrorCode::ExportFailed
            }
        );
        assert!(!path.exists());
        assert!(temporary(fixture.root.path()).is_empty());
    }
}

#[test]
fn test_import_baseline_failure_is_reclassified_and_cleans_the_controlled_output() {
    let mut fixture = seed();
    let info = export(&mut fixture);
    let prepared = fixture
        .store
        .prepare_import(&info.path, processor, &mut DataTaskControl::silent())
        .unwrap();
    let built = fixture
        .store
        .build_import(prepared, now(), processor, &mut DataTaskControl::silent())
        .unwrap();
    let target = built.to_path_buf();
    let error = fastnote_store::fnzip::prepare_import_baseline(
        built,
        now(),
        now().naive_utc(),
        |_| None,
        &mut DataTaskControl::silent(),
    )
    .err()
    .unwrap();
    assert_eq!(error.code(), DataErrorCode::ImportFailed);
    assert!(!target.exists());
    assert!(temporary(fixture.root.path()).is_empty());
    assert_eq!(
        inspect_backup(&managed_backup_path(&fixture.path))
            .unwrap()
            .kind,
        BackupKind::PreImport
    );
    assert_eq!(
        fixture
            .external()
            .query_row::<i64, _, _>("SELECT count(*) FROM tasks", [], |row| row.get(0))
            .unwrap(),
        2
    );
}
