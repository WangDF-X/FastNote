use std::fs;

use fastnote_core::data::DataErrorCode;
use fastnote_store::data::{inspect_backup, DataTaskControl};
use rusqlite::Connection;

use super::support::{files, now, Fixture};

#[test]
fn test_snapshot_uri_preserves_chinese_spaces_percent_and_hash_in_local_paths() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let directory = fixture.root.path().join("假备份 # 100%");
    let backup = fixture
        .store
        .create_manual_backup(&directory, now(), &mut DataTaskControl::silent())
        .unwrap();
    assert_eq!(inspect_backup(&backup.path).unwrap(), backup);
    let extended = std::path::PathBuf::from(format!("\\\\?\\{}", backup.path.display()));
    assert_eq!(inspect_backup(&extended).unwrap().counts, backup.counts);
}

#[test]
fn test_inspection_leaves_unrelated_snapshot_sidecars_unchanged_and_never_creates_new_ones() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let backup = fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap();
    let original = fs::read(&backup.path).unwrap();
    let mut sidecars = Vec::new();
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut path = backup.path.as_os_str().to_os_string();
        path.push(suffix);
        let path = std::path::PathBuf::from(path);
        fs::write(&path, b"fake unrelated sidecar").unwrap();
        sidecars.push(path);
    }
    let before = files(&fixture.manual);
    assert_eq!(inspect_backup(&backup.path).unwrap(), backup);
    assert_eq!(files(&fixture.manual), before);
    assert_eq!(fs::read(&backup.path).unwrap(), original);
    for path in sidecars {
        assert_eq!(fs::read(path).unwrap(), b"fake unrelated sidecar");
    }
}

#[test]
fn test_a_wal_database_is_not_accepted_as_a_standalone_backup() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let backup = fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap();
    let connection = Connection::open(&backup.path).unwrap();
    connection
        .pragma_update(None, "journal_mode", "WAL")
        .unwrap();
    let before = fs::read(&backup.path).unwrap();
    assert_eq!(before[18], 2);
    assert_eq!(
        inspect_backup(&backup.path).unwrap_err().code(),
        DataErrorCode::BackupInvalid
    );
    assert_eq!(fs::read(&backup.path).unwrap(), before);
    drop(connection);
}

#[test]
fn test_oversized_required_metadata_is_rejected_without_loading_it_as_a_string() {
    let mut fixture = Fixture::new();
    let backup = fixture
        .store
        .create_manual_backup(&fixture.manual, now(), &mut DataTaskControl::silent())
        .unwrap();
    let connection = Connection::open(&backup.path).unwrap();
    connection
        .execute(
            "UPDATE app_meta SET value=zeroblob(8193) WHERE key='app_id'",
            [],
        )
        .unwrap();
    drop(connection);
    assert_eq!(
        inspect_backup(&backup.path).unwrap_err().code(),
        DataErrorCode::BackupCorrupt
    );
}
