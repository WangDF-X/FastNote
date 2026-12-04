use std::fs;

use fastnote_core::data::{BackupKind, DataErrorCode, DataPhase};
use fastnote_store::data::{inspect_backup, managed_backup_path, DataTaskControl};
use fastnote_store::SqliteSettings;
use rusqlite::Connection;

use super::support::{files, meta, now, Fixture, TASK};

#[test]
fn test_manual_backup_uses_sqlite_snapshot_and_includes_settings_images_and_audit() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let info = fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap();
    assert_eq!(info.kind, BackupKind::Manual);
    assert_eq!(info.schema_version, 6);
    assert_eq!(info.data_revision, 8); // 首次明文提示也是已提交的设备设置。
    assert_eq!(
        (info.counts.plans, info.counts.tasks, info.counts.notes),
        (1, 2, 1)
    );
    assert_eq!(
        (info.counts.note_folders, info.counts.task_dependencies),
        (1, 1)
    );
    assert_eq!(
        (info.counts.journals, info.counts.journal_attachments),
        (1, 1)
    );
    assert_eq!(
        (info.counts.reminders, info.counts.reminder_deliveries),
        (1, 1)
    );
    assert_eq!(inspect_backup(&info.path).unwrap(), info);
    let backup = Connection::open(&info.path).unwrap();
    let payload: (Vec<u8>, Vec<u8>) = backup
        .query_row(
            "SELECT bytes,thumbnail FROM journal_attachment_data",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        payload,
        (b"\x89PNG\r\n\x1a\n".to_vec(), vec![0xff, 0xd8, 0xff])
    );
    assert_eq!(
        backup
            .query_row::<String, _, _>(
                "SELECT value FROM app_settings WHERE key='data.manual_backup_notice_ack'",
                [],
                |row| row.get(0)
            )
            .unwrap(),
        "true"
    );
    assert_eq!(
        backup
            .pragma_query_value::<String, _>(None, "journal_mode", |row| row.get(0))
            .unwrap(),
        "delete"
    );
    assert_eq!(files(&fixture.manual), [info.path]);
    assert!(!managed_backup_path(&fixture.path).exists());
}

#[test]
fn test_same_second_manual_backups_do_not_overwrite_any_file() {
    let mut fixture = Fixture::new();
    let first = fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap();
    let original = fs::read(&first.path).unwrap();
    let second = fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap();
    assert!(second
        .path
        .file_name()
        .unwrap()
        .to_string_lossy()
        .ends_with("-2.fnsbackup"));
    assert_eq!(fs::read(&first.path).unwrap(), original);
    assert_eq!(files(&fixture.manual).len(), 2);
}

#[test]
fn test_managed_slot_replaces_safety_kinds_without_advancing_the_business_revision() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let revision = fixture.store.data_revision().unwrap();
    let day = now().date_naive();
    for kind in [
        BackupKind::Routine,
        BackupKind::PreMigration,
        BackupKind::PreRestore,
        BackupKind::PreImport,
    ] {
        let info = fixture
            .store
            .create_managed_backup(
                kind,
                now(),
                (kind == BackupKind::Routine).then_some(day),
                &mut DataTaskControl::silent(),
            )
            .unwrap();
        assert_eq!(inspect_backup(&info.path).unwrap().kind, kind);
        assert_eq!(fixture.store.data_revision().unwrap(), revision);
        assert_eq!(files(info.path.parent().unwrap()), [info.path]);
        assert_eq!(
            fixture.store.routine_backup_state().unwrap().routine_day,
            Some(day)
        );
    }
    assert_eq!(
        fixture
            .store
            .create_managed_backup(
                BackupKind::Manual,
                now(),
                None,
                &mut DataTaskControl::silent()
            )
            .unwrap_err()
            .code(),
        DataErrorCode::BackupInvalid
    );
    assert_eq!(
        fixture
            .store
            .create_managed_backup(
                BackupKind::Routine,
                now(),
                None,
                &mut DataTaskControl::silent()
            )
            .unwrap_err()
            .code(),
        DataErrorCode::BackupInvalid
    );
}

#[test]
fn test_canceled_managed_backup_keeps_previous_slot_and_success_markers() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let slot = fixture
        .store
        .create_managed_backup(
            BackupKind::PreRestore,
            now(),
            None,
            &mut DataTaskControl::silent(),
        )
        .unwrap()
        .path;
    let before = fs::read(&slot).unwrap();
    let marker = meta(&fixture.external(), "managed_backup_kind");
    let (cancel, receiver) = crossbeam_channel::bounded(256);
    let mut control = DataTaskControl::new(receiver, move |progress| {
        if progress.phase == DataPhase::Checking {
            cancel.send(()).unwrap();
        }
        true
    });
    let error = fixture
        .store
        .create_managed_backup(
            BackupKind::Routine,
            now(),
            Some(now().date_naive()),
            &mut control,
        )
        .unwrap_err();
    assert_eq!(error.code(), DataErrorCode::Canceled);
    assert_eq!(fs::read(&slot).unwrap(), before);
    assert_eq!(meta(&fixture.external(), "managed_backup_kind"), marker);
    assert_eq!(files(slot.parent().unwrap()), [slot]);
}

#[test]
fn test_managed_metadata_commit_failure_rolls_back_file_and_metadata() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let slot = fixture
        .store
        .create_managed_backup(
            BackupKind::PreRestore,
            now(),
            None,
            &mut DataTaskControl::silent(),
        )
        .unwrap()
        .path;
    let before = fs::read(&slot).unwrap();
    fixture.external().execute_batch("CREATE TRIGGER reject_fake_marker BEFORE UPDATE ON app_meta WHEN NEW.key='managed_backup_kind' BEGIN SELECT RAISE(ABORT,'fake constraint'); END;").unwrap();
    assert!(fixture
        .store
        .create_managed_backup(
            BackupKind::Routine,
            now(),
            Some(now().date_naive()),
            &mut DataTaskControl::silent()
        )
        .is_err());
    assert_eq!(fs::read(&slot).unwrap(), before);
    assert_eq!(
        meta(&fixture.external(), "managed_backup_kind").as_deref(),
        Some("pre_restore")
    );
    assert_eq!(meta(&fixture.external(), "managed_routine_day"), None);
    assert_eq!(files(slot.parent().unwrap()), [slot]);
}

#[test]
fn test_backup_inspection_rejects_nonbackup_wrong_metadata_and_newer_schema_without_write() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let missing = fixture.manual.join("missing.fnsbackup");
    assert!(inspect_backup(&missing).is_err());
    let invalid = fixture.manual.join("invalid.fnsbackup");
    fs::write(&invalid, b"fake not SQLite").unwrap();
    assert_eq!(
        inspect_backup(&invalid).unwrap_err().code(),
        DataErrorCode::BackupInvalid
    );
    assert_eq!(
        inspect_backup(&fixture.path).unwrap_err().code(),
        DataErrorCode::BackupInvalid
    );
    for (sql, expected) in [
        (
            "DELETE FROM app_meta WHERE key='backup_kind'",
            DataErrorCode::BackupInvalid,
        ),
        (
            "UPDATE app_meta SET value='999' WHERE key='backup_schema_version'",
            DataErrorCode::BackupCorrupt,
        ),
        (
            "UPDATE app_meta SET value='{}' WHERE key='backup_counts'",
            DataErrorCode::BackupCorrupt,
        ),
        ("PRAGMA user_version=99", DataErrorCode::BackupVersion),
    ] {
        let path = fixture
            .store
            .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
            .unwrap()
            .path;
        Connection::open(&path).unwrap().execute_batch(sql).unwrap();
        let before = fs::read(&path).unwrap();
        assert_eq!(inspect_backup(&path).unwrap_err().code(), expected);
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}

#[test]
fn test_failure_notice_is_persisted_once_per_local_day_and_retry_stays_due() {
    let fixture = Fixture::new();
    fixture.seed();
    let revision = fixture.store.data_revision().unwrap();
    let day = now().date_naive();
    assert!(fixture.store.claim_backup_failure_notice(day).unwrap());
    assert!(!fixture.store.claim_backup_failure_notice(day).unwrap());
    let reopened = SqliteSettings::open(&fixture.path, now()).unwrap();
    assert!(!reopened.claim_backup_failure_notice(day).unwrap());
    assert!(reopened
        .routine_backup_state()
        .unwrap()
        .due(day, false, true));
    assert!(reopened
        .claim_backup_failure_notice(day.succ_opt().unwrap())
        .unwrap());
    assert_eq!(reopened.data_revision().unwrap(), revision);
    assert!(fixture
        .external()
        .query_row::<String, _, _>("SELECT title FROM tasks WHERE id=?1", [TASK], |row| row
            .get(0))
        .unwrap()
        .contains("假"));
}

#[test]
fn test_routine_day_cannot_be_overwritten_by_a_duplicate_or_backward_day() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let day = now().date_naive();
    let slot = fixture
        .store
        .create_managed_backup(
            BackupKind::Routine,
            now(),
            Some(day),
            &mut DataTaskControl::silent(),
        )
        .unwrap()
        .path;
    let before = fs::read(&slot).unwrap();
    for day in [day, day.pred_opt().unwrap()] {
        assert!(fixture
            .store
            .create_managed_backup(
                BackupKind::Routine,
                now(),
                Some(day),
                &mut DataTaskControl::silent()
            )
            .is_err());
        assert_eq!(fs::read(&slot).unwrap(), before);
    }
}
