use std::fs;

use fastnote_core::data::{BackupKind, DataErrorCode, DataPhase};
use fastnote_store::data::{managed_backup_path, validate_local_path, DataTaskControl};

use super::support::{files, now, Fixture};

#[test]
fn test_move_copies_all_backups_renames_collisions_and_preserves_other_content() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let first = fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap();
    let second = fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap();
    let bytes = [
        fs::read(&first.path).unwrap(),
        fs::read(&second.path).unwrap(),
    ];
    let target = fixture.root.path().join("target");
    fs::create_dir(&target).unwrap();
    fs::write(
        target.join(first.path.file_name().unwrap()),
        b"fake existing user file",
    )
    .unwrap();
    fs::write(fixture.manual.join("keep.txt"), b"fake unrelated content").unwrap();
    fs::create_dir(fixture.manual.join("keep-subdirectory")).unwrap();
    let report = fixture
        .store
        .move_backup_directory(&target, false, now(), &mut DataTaskControl::silent())
        .unwrap();
    assert_eq!(report.moved, 2);
    assert!(report.retained_source);
    assert_eq!(
        fixture.store.data_preferences().unwrap().backup_dir,
        target.to_str().unwrap()
    );
    assert!(!first.path.exists() && !second.path.exists());
    assert_eq!(
        fs::read(fixture.manual.join("keep.txt")).unwrap(),
        b"fake unrelated content"
    );
    assert!(fixture.manual.join("keep-subdirectory").is_dir());
    let moved = fixture.store.backup_inventory().unwrap();
    assert_eq!(moved.manual.len(), 3);
    assert_eq!(
        moved
            .manual
            .iter()
            .filter(|entry| entry.info.is_some())
            .count(),
        2
    );
    for bytes in bytes {
        assert!(moved
            .manual
            .iter()
            .any(|entry| fs::read(&entry.path).unwrap() == bytes));
    }
    assert_eq!(
        fs::read(target.join(first.path.file_name().unwrap())).unwrap(),
        b"fake existing user file"
    );
}

#[test]
fn test_canceled_move_removes_target_copies_and_keeps_sources_and_setting() {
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
    let before = files(&fixture.manual);
    let target = fixture.root.path().join("canceled-target");
    let (sender, receiver) = crossbeam_channel::bounded(256);
    let mut control = DataTaskControl::new(receiver, move |progress| {
        if progress.phase == DataPhase::Checking {
            sender.send(()).unwrap();
        }
        true
    });
    assert_eq!(
        fixture
            .store
            .move_backup_directory(&target, false, now(), &mut control)
            .unwrap_err()
            .code(),
        DataErrorCode::Canceled
    );
    assert_eq!(
        fixture.store.data_preferences().unwrap().backup_dir,
        fixture.manual.to_str().unwrap()
    );
    assert_eq!(files(&fixture.manual), before);
    assert!(files(&target).is_empty());
}

#[test]
fn test_setting_commit_failure_removes_copies_and_keeps_source_directory() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let source = fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap()
        .path;
    let before = fs::read(&source).unwrap();
    fixture.external().execute_batch("CREATE TRIGGER reject_fake_directory BEFORE UPDATE ON app_settings WHEN NEW.key='data.backup_dir' BEGIN SELECT RAISE(ABORT,'fake constraint'); END;").unwrap();
    let target = fixture.root.path().join("failed-target");
    assert!(fixture
        .store
        .move_backup_directory(&target, false, now(), &mut DataTaskControl::silent())
        .is_err());
    assert_eq!(fs::read(source).unwrap(), before);
    assert_eq!(
        fixture.store.data_preferences().unwrap().backup_dir,
        fixture.manual.to_str().unwrap()
    );
    assert!(files(&target).is_empty());
}

#[test]
fn test_corrupt_backup_blocks_directory_switch_and_offline_selection_never_falls_back() {
    let mut fixture = Fixture::new();
    fixture.seed();
    fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap();
    fs::write(
        fixture.manual.join("fake-broken.fnsbackup"),
        b"fake corrupt bytes",
    )
    .unwrap();
    let target = fixture.root.path().join("failed-target");
    assert!(fixture
        .store
        .move_backup_directory(&target, false, now(), &mut DataTaskControl::silent())
        .is_err());
    assert_eq!(files(&fixture.manual).len(), 2);
    assert!(files(&target).is_empty());
    let missing = fixture.root.path().join("fake-offline");
    fixture
        .external()
        .execute(
            "UPDATE app_settings SET value=?1 WHERE key='data.backup_dir'",
            [missing.to_str().unwrap()],
        )
        .unwrap();
    assert!(fixture
        .store
        .move_backup_directory(&target, false, now(), &mut DataTaskControl::silent())
        .is_err());
    assert_eq!(
        fixture.store.data_preferences().unwrap().backup_dir,
        missing.to_str().unwrap()
    );
}

#[test]
fn test_managed_slot_cannot_be_selected_as_manual_directory_or_deleted() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let managed = fixture
        .store
        .create_managed_backup(
            BackupKind::PreRestore,
            now(),
            None,
            &mut DataTaskControl::silent(),
        )
        .unwrap()
        .path;
    let before = fs::read(&managed).unwrap();
    assert!(fixture.store.delete_manual_backup(&managed).is_err());
    assert!(fixture
        .store
        .move_backup_directory(
            managed.parent().unwrap(),
            false,
            now(),
            &mut DataTaskControl::silent()
        )
        .is_err());
    assert!(fixture
        .store
        .create_manual_backup(
            managed.parent().unwrap(),
            now(),
            &mut DataTaskControl::silent()
        )
        .is_err());
    assert_eq!(fs::read(&managed).unwrap(), before);
    assert_eq!(managed, managed_backup_path(&fixture.path));
    let missing = fixture.manual.join("missing.fnsbackup");
    assert!(fixture.store.delete_manual_backup(&missing).is_err());
}

#[test]
fn test_single_confirmed_manual_deletion_does_not_remove_other_files() {
    let mut fixture = Fixture::new();
    let first = fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap()
        .path;
    let second = fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap()
        .path;
    fixture.store.delete_manual_backup(&first).unwrap();
    assert_eq!(files(&fixture.manual), [second]);
    assert!(fixture.store.delete_manual_backup(&first).is_err());
}

#[test]
fn test_missing_managed_directory_does_not_block_manual_backups_inventory_or_single_deletion() {
    let mut fixture = Fixture::new();
    let managed = managed_backup_path(&fixture.path);
    // 仅删除此测试新建的空 managed 目录，模拟槽位目录被外部移走。
    fs::remove_dir(managed.parent().unwrap()).unwrap();
    let backup = fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap();
    let inventory = fixture.store.backup_inventory().unwrap();
    assert!(inventory.managed.is_none());
    assert!(inventory.directory_error.is_none());
    assert_eq!(inventory.manual.len(), 1);
    fixture.store.delete_manual_backup(&backup.path).unwrap();
    assert!(files(&fixture.manual).is_empty());
    fixture
        .store
        .create_managed_backup(
            BackupKind::Routine,
            now(),
            Some(now().date_naive()),
            &mut DataTaskControl::silent(),
        )
        .unwrap();
    assert!(managed.is_file());
}

#[test]
fn test_same_normalized_directory_is_idempotent_and_checks_cancel_before_switch() {
    let mut fixture = Fixture::new();
    let revision = fixture.store.data_revision().unwrap();
    let report = fixture
        .store
        .move_backup_directory(
            &fixture.manual.join("."),
            false,
            now(),
            &mut DataTaskControl::silent(),
        )
        .unwrap();
    assert_eq!(report.moved, 0);
    assert_eq!(fixture.store.data_revision().unwrap(), revision);
    let (sender, receiver) = crossbeam_channel::bounded(256);
    sender.send(()).unwrap();
    let mut control = DataTaskControl::new(receiver, |_| true);
    assert_eq!(
        fixture
            .store
            .move_backup_directory(&fixture.manual, false, now(), &mut control)
            .unwrap_err()
            .code(),
        DataErrorCode::Canceled
    );
}

#[test]
fn test_path_policy_rejects_relative_traversal_unc_and_devices_without_network_access() {
    for path in [
        "relative\\backups",
        "\\\\fake.invalid\\share\\backup",
        "\\\\?\\UNC\\fake.invalid\\share",
        "\\\\.\\PhysicalDrive0",
        "C:\\fake\\..\\backups",
    ] {
        assert_eq!(
            validate_local_path(std::path::Path::new(path))
                .unwrap_err()
                .code(),
            DataErrorCode::PathInvalid
        );
    }
    let fixture = Fixture::new();
    validate_local_path(&fixture.manual).unwrap();
    let (sender, receiver) = crossbeam_channel::bounded(256);
    let mut control = DataTaskControl::new(receiver, move |progress| {
        if progress.phase == DataPhase::Committing {
            sender.send(()).unwrap();
        }
        true
    });
    control.commit().unwrap();
    control.check().unwrap();
}
