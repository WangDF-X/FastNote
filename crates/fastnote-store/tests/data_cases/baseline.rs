use fastnote_core::data::DataErrorCode;
use fastnote_store::data::{reset_reminder_baseline, DataTaskControl};
use rusqlite::params;

use super::support::{now, Fixture, NOTE, TASK};

struct FixedClock(fastnote_core::DateTime<fastnote_core::Utc>);
impl fastnote_core::Clock for FixedClock {
    fn today(&self) -> fastnote_core::NaiveDate {
        self.0.date_naive()
    }
}
impl fastnote_core::TaskClock for FixedClock {
    fn now(&self) -> fastnote_core::DateTime<fastnote_core::Utc> {
        self.0
    }
    fn local_datetime(
        &self,
        at: fastnote_core::DateTime<fastnote_core::Utc>,
    ) -> fastnote_core::NaiveDateTime {
        at.naive_utc()
    }
}

fn cursor(fixture: &Fixture, id: &str) -> (String, Option<String>, i64) {
    fixture
        .external()
        .query_row(
            "SELECT state,next_fire_at,revision FROM reminders WHERE id=?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap()
}

fn note_reminder(
    fixture: &Fixture,
    number: u32,
    kind: &str,
    date: Option<&str>,
    state: &str,
) -> String {
    let id = format!("019a0fff-aaaa-7000-8000-{number:012x}");
    let connection = fixture.external();
    connection
        .execute(
            "INSERT INTO notes(id,name,content,created_at,updated_at) VALUES(?1,?2,'假正文',?3,?3)",
            params![id, format!("假小记{number}"), now().to_rfc3339()],
        )
        .unwrap();
    connection.execute("INSERT INTO reminders(id,note_id,schedule_kind,local_date,local_time,weekday,next_fire_at,last_handled_at,state,created_at,updated_at) VALUES(?1,?1,?2,?3,'09:00',?4,?5,'2026-11-20T09:00:00Z',?6,?7,?7)", params![id, kind, date, (kind == "weekly").then_some(2), (state == "active").then_some("2026-11-20T09:00:00Z"), state, now().to_rfc3339()]).unwrap();
    id
}

#[test]
fn test_baseline_uses_strictly_future_rules_and_keeps_paused_finished_and_history() {
    let fixture = Fixture::new();
    fixture.seed();
    let past = note_reminder(&fixture, 10, "once", Some("2026-11-23"), "active");
    let future = note_reminder(&fixture, 11, "once", Some("2026-11-25"), "active");
    let weekly = note_reminder(&fixture, 12, "weekly", None, "active");
    let paused = note_reminder(&fixture, 13, "daily", None, "paused");
    let finished = note_reminder(&fixture, 14, "once", Some("2026-11-22"), "finished");
    let paused_before = cursor(&fixture, &paused);
    let finished_before = cursor(&fixture, &finished);
    let history: String = fixture
        .external()
        .query_row(
            "SELECT scheduled_for||outcome||handled_at FROM reminder_deliveries",
            [],
            |row| row.get(0),
        )
        .unwrap();
    reset_reminder_baseline(
        &fixture.path,
        now(),
        now().naive_utc(),
        |wall| Some(wall.and_utc()),
        &mut DataTaskControl::silent(),
    )
    .unwrap();
    assert_eq!(
        cursor(&fixture, "019a0fff-aaaa-7000-8000-000000000008"),
        ("active".into(), Some("2026-11-25T09:00:00+00:00".into()), 1)
    );
    assert_eq!(cursor(&fixture, &past), ("finished".into(), None, 1));
    assert_eq!(
        cursor(&fixture, &future),
        ("active".into(), Some("2026-11-25T09:00:00+00:00".into()), 1)
    );
    assert_eq!(
        cursor(&fixture, &weekly),
        ("active".into(), Some("2026-12-01T09:00:00+00:00".into()), 1)
    );
    assert_eq!(cursor(&fixture, &paused), paused_before);
    assert_eq!(cursor(&fixture, &finished), finished_before);
    assert_eq!(
        fixture
            .external()
            .query_row::<String, _, _>(
                "SELECT scheduled_for||outcome||handled_at FROM reminder_deliveries",
                [],
                |row| row.get(0)
            )
            .unwrap(),
        history
    );
    assert_eq!(
        fixture
            .external()
            .query_row::<i64, _, _>("SELECT count(*) FROM reminder_deliveries", [], |row| row
                .get(0))
            .unwrap(),
        1
    );
}

#[test]
fn test_done_and_archived_owners_are_paused_not_revived() {
    let fixture = Fixture::new();
    fixture.seed();
    fixture
        .external()
        .execute(
            "UPDATE tasks SET status='done',completed_at=?2 WHERE id=?1",
            params![TASK, now().to_rfc3339()],
        )
        .unwrap();
    let independent = note_reminder(&fixture, 10, "daily", None, "active");
    fixture
        .external()
        .execute(
            "UPDATE plans SET status='archived',archived_at=?1",
            [now().to_rfc3339()],
        )
        .unwrap();
    reset_reminder_baseline(
        &fixture.path,
        now(),
        now().naive_utc(),
        |wall| Some(wall.and_utc()),
        &mut DataTaskControl::silent(),
    )
    .unwrap();
    assert_eq!(
        cursor(&fixture, "019a0fff-aaaa-7000-8000-000000000008"),
        ("paused".into(), None, 2)
    );
    assert_eq!(cursor(&fixture, &independent).0, "active");
}

#[test]
fn test_invalid_late_rule_and_mid_transaction_write_failure_roll_back_all_cursors() {
    let fixture = Fixture::new();
    fixture.seed();
    let later = note_reminder(&fixture, 100, "daily", None, "active");
    let before = cursor(&fixture, "019a0fff-aaaa-7000-8000-000000000008");
    fixture
        .external()
        .execute(
            "UPDATE reminders SET local_time='xx:xx' WHERE id=?1",
            [&later],
        )
        .unwrap();
    assert_eq!(
        reset_reminder_baseline(
            &fixture.path,
            now(),
            now().naive_utc(),
            |wall| Some(wall.and_utc()),
            &mut DataTaskControl::silent()
        )
        .unwrap_err()
        .code(),
        DataErrorCode::BackupCorrupt
    );
    assert_eq!(
        cursor(&fixture, "019a0fff-aaaa-7000-8000-000000000008"),
        before
    );
    fixture
        .external()
        .execute(
            "UPDATE reminders SET local_time='09:00' WHERE id=?1",
            [&later],
        )
        .unwrap();
    fixture.external().execute_batch("CREATE TRIGGER reject_fake_cursor BEFORE UPDATE ON reminders WHEN OLD.id='019a0fff-aaaa-7000-8000-000000000064' BEGIN SELECT RAISE(ABORT,'fake constraint'); END;").unwrap();
    assert!(reset_reminder_baseline(
        &fixture.path,
        now(),
        now().naive_utc(),
        |wall| Some(wall.and_utc()),
        &mut DataTaskControl::silent()
    )
    .is_err());
    assert_eq!(
        cursor(&fixture, "019a0fff-aaaa-7000-8000-000000000008"),
        before
    );
    assert!(fixture
        .external()
        .query_row::<String, _, _>("SELECT content FROM notes WHERE id=?1", [NOTE], |row| row
            .get(0))
        .unwrap()
        .contains("假"));
}

#[test]
fn test_canceling_baseline_does_not_commit_any_cursor_change() {
    let fixture = Fixture::new();
    fixture.seed();
    let before = cursor(&fixture, "019a0fff-aaaa-7000-8000-000000000008");
    let (sender, receiver) = crossbeam_channel::bounded(256);
    sender.send(()).unwrap();
    assert_eq!(
        reset_reminder_baseline(
            &fixture.path,
            now(),
            now().naive_utc(),
            |wall| Some(wall.and_utc()),
            &mut DataTaskControl::new(receiver, |_| true)
        )
        .unwrap_err()
        .code(),
        DataErrorCode::Canceled
    );
    assert_eq!(
        cursor(&fixture, "019a0fff-aaaa-7000-8000-000000000008"),
        before
    );
}

#[test]
fn test_delayed_restored_process_rebuilds_current_time_baseline_on_the_existing_writer() {
    let mut fixture = Fixture::new();
    fixture.seed();
    let once = note_reminder(&fixture, 10, "once", Some("2026-11-25"), "active");
    reset_reminder_baseline(
        &fixture.path,
        now(),
        now().naive_utc(),
        |wall| Some(wall.and_utc()),
        &mut DataTaskControl::silent(),
    )
    .unwrap();
    let started = now() + chrono::Duration::days(1);
    let revision = fixture.store.data_revision().unwrap();
    fixture
        .store
        .reset_restored_reminders(&FixedClock(started), |wall| Some(wall.and_utc()))
        .unwrap();
    assert_eq!(cursor(&fixture, &once), ("finished".into(), None, 1));
    let next = cursor(&fixture, "019a0fff-aaaa-7000-8000-000000000008")
        .1
        .unwrap()
        .parse::<fastnote_core::DateTime<fastnote_core::Utc>>()
        .unwrap();
    assert!(next > started);
    assert_eq!(fixture.store.data_revision().unwrap(), revision + 1);
    assert_eq!(
        fixture
            .external()
            .query_row::<i64, _, _>("SELECT count(*) FROM reminder_deliveries", [], |row| row
                .get(0))
            .unwrap(),
        1
    );
}
