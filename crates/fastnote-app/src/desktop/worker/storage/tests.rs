use fastnote_core::Clock;
use rusqlite::{Connection, OptionalExtension};

use super::*;

struct FixedClock;

impl Clock for FixedClock {
    fn today(&self) -> fastnote_core::NaiveDate {
        self.now().date_naive()
    }
}

impl TaskClock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        "2026-11-24T10:00:00Z".parse().unwrap()
    }

    fn local_datetime(&self, at: DateTime<Utc>) -> NaiveDateTime {
        at.naive_utc()
    }
}

fn seed(path: &Path, importing: bool) {
    drop(SqliteSettings::open(path, FixedClock.now()).unwrap());
    let connection = Connection::open(path).unwrap();
    connection.execute_batch("BEGIN IMMEDIATE;
        INSERT INTO notes(id,name,content,created_at,updated_at) VALUES('019a0fff-aaaa-7000-8000-000000000001','假提醒小记','','2026-11-24T10:00:00Z','2026-11-24T10:00:00Z');
        INSERT INTO reminders(id,note_id,schedule_kind,local_date,local_time,next_fire_at,state,created_at,updated_at) VALUES('019a0fff-aaaa-7000-8000-000000000002','019a0fff-aaaa-7000-8000-000000000001','once','2026-11-23','09:00','2026-11-23T09:00:00Z','active','2026-11-24T10:00:00Z','2026-11-24T10:00:00Z');
        UPDATE app_meta SET value='7' WHERE key='data_revision';
        COMMIT;").unwrap();
    connection
        .execute(
            "INSERT INTO app_meta(key,value) VALUES('data_restart_pending',?1)",
            [if importing { "import" } else { "restore" }],
        )
        .unwrap();
}

fn marker(path: &Path) -> Option<String> {
    Connection::open(path)
        .unwrap()
        .query_row(
            "SELECT value FROM app_meta WHERE key='data_restart_pending'",
            [],
            |row| row.get(0),
        )
        .optional()
        .unwrap()
}

#[test]
fn test_plain_restart_finishes_baseline_and_keeps_backup_suppression_for_the_session() {
    for importing in [false, true] {
        let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let path = root.path().join("fake.db");
        seed(&path, importing);
        let mut pending = false; // 不传 --restored，模拟自动重启失败后的普通启动。
        let (store, result) =
            load_with_baseline(&mut Some(path.clone()), &mut pending, &FixedClock, |wall| {
                Some(wall.and_utc())
            });
        assert!(result.is_ok());
        assert!(!pending);
        assert!(marker(&path).is_none());
        let mut store = store;
        let current = store.as_ref().unwrap();
        assert!(current.data_replaced_on_open());
        assert_eq!(current.imported_on_open(), importing);
        let connection = Connection::open(&path).unwrap();
        let state: (String, Option<String>) = connection
            .query_row("SELECT state,next_fire_at FROM reminders", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!(state, ("finished".into(), None));
        assert_eq!(
            connection
                .query_row::<i64, _, _>("SELECT count(*) FROM reminder_deliveries", [], |row| row
                    .get(0))
                .unwrap(),
            0
        );
        assert!(current
            .routine_backup_state()
            .unwrap()
            .due(FixedClock.today(), false, true));
        let mut jobs = crate::desktop::worker::data::Jobs::new(true, false);
        let (replies, receiver) = crossbeam_channel::bounded(256);
        let wake: std::sync::Arc<dyn Fn() + Send + Sync> = std::sync::Arc::new(|| {});
        assert!(jobs.maybe_routine(&mut store, Some(&path), true, &replies, &wake));
        assert!(!jobs.active());
        assert!(receiver.is_empty());
        drop(store);
        let next = SqliteSettings::open(&path, FixedClock.now()).unwrap();
        assert!(!next.data_replaced_on_open());
    }
}

#[test]
fn test_baseline_failure_retains_marker_and_blocks_the_writer_until_a_successful_retry() {
    let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let path = root.path().join("fake.db");
    seed(&path, true);
    let connection = Connection::open(&path).unwrap();
    connection
        .execute("UPDATE reminders SET local_time='xx:xx'", [])
        .unwrap();
    let mut pending = false;
    let mut resolved = Some(path.clone());
    let (store, result) = load_with_baseline(&mut resolved, &mut pending, &FixedClock, |wall| {
        Some(wall.and_utc())
    });
    assert!(store.is_none() && result.is_err() && pending);
    assert_eq!(marker(&path).as_deref(), Some("import"));
    assert_eq!(
        connection
            .query_row::<String, _, _>("SELECT state FROM reminders", [], |row| row.get(0))
            .unwrap(),
        "active"
    );
    connection
        .execute("UPDATE reminders SET local_time='09:00'", [])
        .unwrap();
    let (store, result) = load_with_baseline(&mut resolved, &mut pending, &FixedClock, |wall| {
        Some(wall.and_utc())
    });
    assert!(store.is_some() && result.is_ok() && !pending);
    assert!(marker(&path).is_none());
}
