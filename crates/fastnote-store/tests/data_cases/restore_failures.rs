use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::Duration;

use fastnote_core::data::{BackupKind, DataErrorCode, DataPhase};
use fastnote_store::data::{
    inspect_backup, install_database, managed_backup_path, prepare_restore_baseline,
    reset_reminder_baseline, DataTaskControl,
};
use fastnote_store::SqliteSettings;

use super::support::{now, Fixture};

struct PermissionsGuard {
    path: PathBuf,
    original: fs::Permissions,
}

impl Drop for PermissionsGuard {
    fn drop(&mut self) {
        // 仅还原本测试临时目录内的假数据库权限，不修改真实用户数据。
        let _ = fs::set_permissions(&self.path, self.original.clone());
    }
}

fn staged_target(fixture: &mut Fixture) -> tempfile::TempPath {
    let source = fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap()
        .path;
    let prepared = fixture
        .store
        .prepare_restore(&source, &mut DataTaskControl::silent())
        .unwrap();
    fixture
        .store
        .build_restore(prepared, now(), &mut DataTaskControl::silent())
        .unwrap()
}

#[test]
fn test_canceled_restore_baseline_removes_output_and_keeps_the_original_writer() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let target = staged_target(&mut fixture);
    let path = target.to_path_buf();
    let revision = fixture.store.data_revision().unwrap();
    let (sender, receiver) = crossbeam_channel::bounded(256);
    sender.send(()).unwrap();
    let error = prepare_restore_baseline(
        target,
        now(),
        now().naive_utc(),
        |wall| Some(wall.and_utc()),
        &mut DataTaskControl::new(receiver, |_| true),
    )
    .unwrap_err();
    assert_eq!(error.code(), DataErrorCode::Canceled);
    assert!(error.residual_paths().is_empty());
    assert!(!path.exists());
    assert_eq!(fixture.store.data_revision().unwrap(), revision);
    fixture.store.checkpoint().unwrap();
    assert!(inspect_backup(&managed_backup_path(&fixture.path)).is_ok());
}

#[test]
fn test_baseline_cleanup_failure_reports_the_locked_output_without_replacing_current_data() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let target = staged_target(&mut fixture);
    let path = target.to_path_buf();
    let handle = fs::File::options()
        .read(true)
        .share_mode(3)
        .open(&path)
        .unwrap();
    let revision = fixture.store.data_revision().unwrap();
    let (sender, receiver) = crossbeam_channel::bounded(256);
    sender.send(()).unwrap();
    let error = prepare_restore_baseline(
        target,
        now(),
        now().naive_utc(),
        |wall| Some(wall.and_utc()),
        &mut DataTaskControl::new(receiver, |_| true),
    )
    .unwrap_err();
    assert_eq!(error.code(), DataErrorCode::Canceled);
    assert_eq!(error.residual_paths(), [path]);
    assert_eq!(fixture.store.data_revision().unwrap(), revision);
    assert!(!error.requires_restart());
    drop(handle);
}

#[test]
fn test_baseline_reset_never_creates_a_missing_output_database() {
    let fixture = Fixture::new();
    let path = fixture.root.path().join("missing-output.tmp");
    assert!(reset_reminder_baseline(
        &path,
        now(),
        now().naive_utc(),
        |wall| Some(wall.and_utc()),
        &mut DataTaskControl::silent()
    )
    .is_err());
    assert!(!path.exists());
}

#[test]
fn test_normal_open_refuses_a_readonly_sqlite_fallback_but_explicit_reads_remain_available() {
    let fixture = Fixture::new();
    let revision = fixture.store.data_revision().unwrap();
    drop(fixture.store);
    let original = fs::metadata(&fixture.path).unwrap().permissions();
    let mut readonly = original.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&fixture.path, readonly).unwrap();
    let guard = PermissionsGuard {
        path: fixture.path.clone(),
        original,
    };
    assert!(SqliteSettings::open(&fixture.path, now()).is_err());
    let reader = SqliteSettings::open_read_only(&fixture.path).unwrap();
    assert_eq!(reader.data_revision().unwrap(), revision);
    drop(reader);
    drop(guard);
    assert!(SqliteSettings::open(&fixture.path, now()).is_ok());
}

#[test]
fn test_failed_original_reopen_blocks_writes_and_retains_the_local_rollback_copy() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let target = staged_target(&mut fixture);
    let locked = target.to_path_buf();
    let database = fixture.path.clone();
    let (sender, handles) = crossbeam_channel::bounded(256);
    let mut control = DataTaskControl::new(crossbeam_channel::never(), move |progress| {
        if progress.phase == DataPhase::Committing {
            let handle = fs::File::options()
                .read(true)
                .share_mode(3)
                .open(&locked)
                .unwrap();
            let original = fs::metadata(&database).unwrap().permissions();
            let mut permissions = original.clone();
            permissions.set_readonly(true);
            fs::set_permissions(&database, permissions).unwrap();
            sender
                .send((
                    handle,
                    PermissionsGuard {
                        path: database.clone(),
                        original,
                    },
                ))
                .unwrap();
        }
        true
    });
    let mut store = Some(fixture.store);
    let error =
        install_database(&mut store, target, &fixture.path, now(), &mut control).unwrap_err();
    assert!(error.requires_restart());
    assert!(store.is_none());
    assert!(error.residual_paths().contains(&fixture.path));
    let temporary: Vec<_> = error
        .residual_paths()
        .iter()
        .filter(|path| path.extension().is_some_and(|extension| extension == "tmp"))
        .collect();
    assert_eq!(temporary.len(), 2);
    assert!(temporary.iter().all(|path| path.is_file()));
    assert_eq!(
        inspect_backup(&managed_backup_path(&fixture.path))
            .unwrap()
            .kind,
        BackupKind::PreRestore
    );
    drop(handles.recv_timeout(Duration::from_secs(5)).unwrap());
    let reopened = SqliteSettings::open(&fixture.path, now()).unwrap();
    assert_eq!(reopened.data_revision().unwrap(), 8);
    assert_eq!(
        reopened.routine_backup_state().unwrap().backup_revision,
        Some(8)
    );
}
