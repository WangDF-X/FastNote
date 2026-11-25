use std::fs;

use fastnote_core::data::{BackupKind, DataErrorCode, DataPhase};
use fastnote_store::data::{
    inspect_backup, install_database, managed_backup_path, DataTaskControl,
};
use fastnote_store::SqliteSettings;
use rusqlite::Connection;

use super::support::{files, meta, now, old_backup, Fixture, TASK};

#[test]
fn test_restoring_managed_slot_stages_source_before_pre_restore_overwrites_it() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let slot = fixture
        .store
        .create_managed_backup(
            BackupKind::Routine,
            now(),
            Some(now().date_naive()),
            &mut DataTaskControl::silent(),
        )
        .unwrap()
        .path;
    fixture
        .external()
        .execute("UPDATE tasks SET title='恢复前假任务' WHERE id=?1", [TASK])
        .unwrap();
    fixture
        .external()
        .execute(
            "UPDATE app_meta SET value='20' WHERE key='data_revision'",
            [],
        )
        .unwrap();
    let prepared = fixture
        .store
        .prepare_restore(&slot, &mut DataTaskControl::silent())
        .unwrap();
    let target = fixture
        .store
        .build_restore(prepared, now(), &mut DataTaskControl::silent())
        .unwrap();
    let target_path = target.to_path_buf();
    let mut store = Some(fixture.store);
    install_database(
        &mut store,
        target,
        &fixture.path,
        now(),
        &mut DataTaskControl::silent(),
    )
    .unwrap();
    assert!(store.is_none());
    assert!(!target_path.exists());
    let restored = SqliteSettings::open(&fixture.path, now()).unwrap();
    assert_eq!(restored.data_revision().unwrap(), 21);
    let connection = Connection::open(&fixture.path).unwrap();
    assert_eq!(
        connection
            .query_row::<String, _, _>("SELECT title FROM tasks WHERE id=?1", [TASK], |row| row
                .get(0))
            .unwrap(),
        "假任务"
    );
    assert_eq!(
        meta(&connection, "managed_backup_kind").as_deref(),
        Some("pre_restore")
    );
    assert_eq!(
        meta(&connection, "managed_routine_day").as_deref(),
        Some("2026-11-24")
    );
    let safety = inspect_backup(&slot).unwrap();
    assert_eq!(safety.kind, BackupKind::PreRestore);
    assert_eq!(
        Connection::open(slot)
            .unwrap()
            .query_row::<String, _, _>("SELECT title FROM tasks WHERE id=?1", [TASK], |row| row
                .get(0))
            .unwrap(),
        "恢复前假任务"
    );
}

#[test]
fn test_supported_old_schema_is_migrated_only_in_temporary_database() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let old = fixture.manual.join("old.fnsbackup");
    old_backup(&old, false);
    let before = fs::read(&old).unwrap();
    assert_eq!(inspect_backup(&old).unwrap().schema_version, 1);
    let prepared = fixture
        .store
        .prepare_restore(&old, &mut DataTaskControl::silent())
        .unwrap();
    let target = fixture
        .store
        .build_restore(prepared, now(), &mut DataTaskControl::silent())
        .unwrap();
    assert_eq!(
        Connection::open(&target)
            .unwrap()
            .pragma_query_value::<i64, _>(None, "user_version", |row| row.get(0))
            .unwrap(),
        6
    );
    assert_eq!(fs::read(&old).unwrap(), before);
    assert_eq!(
        fixture
            .external()
            .query_row::<String, _, _>("SELECT title FROM tasks WHERE id=?1", [TASK], |row| row
                .get(0))
            .unwrap(),
        "假任务"
    );
    assert_eq!(
        inspect_backup(&managed_backup_path(&fixture.path))
            .unwrap()
            .kind,
        BackupKind::PreRestore
    );
    let mut store = Some(fixture.store);
    install_database(
        &mut store,
        target,
        &fixture.path,
        now(),
        &mut DataTaskControl::silent(),
    )
    .unwrap();
    assert_eq!(
        Connection::open(&fixture.path)
            .unwrap()
            .query_row::<String, _, _>("SELECT name FROM plans", [], |row| row.get(0))
            .unwrap(),
        "旧假计划"
    );
    assert_eq!(fs::read(old).unwrap(), before);
}

#[test]
fn test_failed_temporary_migration_keeps_current_database_and_pre_restore_backup() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let old = fixture.manual.join("fake-conflict.fnsbackup");
    old_backup(&old, true);
    let prepared = fixture
        .store
        .prepare_restore(&old, &mut DataTaskControl::silent())
        .unwrap();
    assert!(fixture
        .store
        .build_restore(prepared, now(), &mut DataTaskControl::silent())
        .is_err());
    assert_eq!(
        fixture
            .external()
            .query_row::<i64, _, _>("SELECT count(*) FROM tasks", [], |row| row.get(0))
            .unwrap(),
        2
    );
    assert_eq!(fixture.store.data_revision().unwrap(), 7);
    assert_eq!(
        inspect_backup(&managed_backup_path(&fixture.path))
            .unwrap()
            .kind,
        BackupKind::PreRestore
    );
    assert!(!files(fixture.root.path())
        .iter()
        .any(|path| path.extension().is_some_and(|ext| ext == "tmp")));
}

#[test]
fn test_install_cancellation_keeps_writer_usable_and_removes_temporary_output() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let backup = fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap()
        .path;
    let prepared = fixture
        .store
        .prepare_restore(&backup, &mut DataTaskControl::silent())
        .unwrap();
    let target = fixture
        .store
        .build_restore(prepared, now(), &mut DataTaskControl::silent())
        .unwrap();
    let temp = target.to_path_buf();
    let (sender, receiver) = crossbeam_channel::bounded(256);
    sender.send(()).unwrap();
    let mut store = Some(fixture.store);
    let error = install_database(
        &mut store,
        target,
        &fixture.path,
        now(),
        &mut DataTaskControl::new(receiver, |_| true),
    )
    .unwrap_err();
    assert_eq!(error.code(), DataErrorCode::Canceled);
    assert!(store.is_some());
    assert!(!temp.exists());
    store.as_ref().unwrap().checkpoint().unwrap();
}

#[test]
fn test_atomic_replace_failure_reopens_original_database_and_keeps_safety_slot() {
    use std::os::windows::fs::OpenOptionsExt;
    let mut fixture = Fixture::new();
    fixture.seed();
    let backup = fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap()
        .path;
    let prepared = fixture
        .store
        .prepare_restore(&backup, &mut DataTaskControl::silent())
        .unwrap();
    let target = fixture
        .store
        .build_restore(prepared, now(), &mut DataTaskControl::silent())
        .unwrap();
    let locked = target.to_path_buf();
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
    let mut store = Some(fixture.store);
    let error =
        install_database(&mut store, target, &fixture.path, now(), &mut control).unwrap_err();
    assert!(!error.residual_paths().is_empty());
    drop(receiver.recv().unwrap());
    assert!(store.is_some());
    assert_eq!(store.as_ref().unwrap().data_revision().unwrap(), 8);
    assert!(inspect_backup(&managed_backup_path(&fixture.path)).is_ok());
    store.as_ref().unwrap().checkpoint().unwrap();
}

#[test]
fn test_invalid_restore_source_cannot_create_safety_backup_or_change_current_database() {
    let fixture = Fixture::new();
    let broken = fixture.manual.join("broken.fnsbackup");
    fs::write(&broken, b"fake broken").unwrap();
    let before = fixture.store.data_revision().unwrap();
    assert!(fixture
        .store
        .prepare_restore(&broken, &mut DataTaskControl::silent())
        .is_err());
    assert_eq!(fixture.store.data_revision().unwrap(), before);
    assert!(!managed_backup_path(&fixture.path).exists());
}
