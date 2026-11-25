use fastnote_store::SqliteSettings;

use super::support::{meta, now, Fixture};

#[test]
fn test_restart_marker_is_cleared_once_but_keeps_its_kind_in_the_current_session() {
    for (value, importing) in [("restore", false), ("import", true)] {
        let fixture = Fixture::new();
        fixture
            .external()
            .execute(
                "INSERT INTO app_meta(key,value) VALUES('data_restart_pending',?1)",
                [value],
            )
            .unwrap();
        let mut store = SqliteSettings::open(&fixture.path, now()).unwrap();
        assert!(store.data_replaced_on_open());
        assert_eq!(store.imported_on_open(), importing);
        let revision = store.data_revision().unwrap();
        store.complete_data_restart_startup().unwrap();
        assert!(meta(&fixture.external(), "data_restart_pending").is_none());
        assert!(store.data_replaced_on_open());
        store.complete_data_restart_startup().unwrap();
        assert_eq!(store.data_revision().unwrap(), revision);
        let next = SqliteSettings::open(&fixture.path, now()).unwrap();
        assert!(!next.data_replaced_on_open() && !next.imported_on_open());
    }
}

#[test]
fn test_marker_delete_constraint_failure_preserves_it_for_a_later_startup() {
    let fixture = Fixture::new();
    let connection = fixture.external();
    connection.execute_batch("INSERT INTO app_meta VALUES('data_restart_pending','import');
        CREATE TRIGGER reject_fake_restart BEFORE DELETE ON app_meta WHEN OLD.key='data_restart_pending' BEGIN SELECT RAISE(ABORT,'fake constraint'); END;").unwrap();
    let mut store = SqliteSettings::open(&fixture.path, now()).unwrap();
    let revision = store.data_revision().unwrap();
    assert!(store.complete_data_restart_startup().is_err());
    assert_eq!(
        meta(&connection, "data_restart_pending").as_deref(),
        Some("import")
    );
    assert_eq!(store.data_revision().unwrap(), revision);
    assert!(SqliteSettings::open(&fixture.path, now())
        .unwrap()
        .imported_on_open());
    connection
        .execute_batch("DROP TRIGGER reject_fake_restart;")
        .unwrap();
    store.complete_data_restart_startup().unwrap();
    assert!(meta(&connection, "data_restart_pending").is_none());
}

#[test]
fn test_missing_restart_marker_is_a_noop_and_unknown_marker_is_not_silently_accepted() {
    let mut fixture = Fixture::new();
    assert!(!fixture.store.data_replaced_on_open());
    fixture.store.complete_data_restart_startup().unwrap();
    fixture
        .external()
        .execute(
            "INSERT INTO app_meta VALUES('data_restart_pending','unknown')",
            [],
        )
        .unwrap();
    let error = SqliteSettings::open(&fixture.path, now()).err().unwrap();
    assert_eq!(error.code(), fastnote_core::StorageErrorCode::Corrupt);
    assert_eq!(
        meta(&fixture.external(), "data_restart_pending").as_deref(),
        Some("unknown")
    );
}
