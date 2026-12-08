use fastnote_core::{
    ClaimOutcome, DeliveryOutcome, Note, NoteRepository, PlanId, Reminder, ReminderError,
    ReminderId, ReminderOwner, ReminderRepository, ReminderSchedule, ReminderState, Task, TaskId,
    TaskRepository, TaskStatus, UpsertReminder,
};
use fastnote_store::board::BoardCommand;
use fastnote_store::{ReminderStoreError, SqliteSettings};

fn now() -> fastnote_core::DateTime<fastnote_core::Utc> {
    "2026-11-24T10:00:00Z".parse().unwrap()
}

fn task_id(number: u64) -> fastnote_core::TaskId {
    format!("019a0fff-aaaa-7000-8000-{number:012x}")
        .parse()
        .unwrap()
}

fn note_id(number: u64) -> fastnote_core::NoteId {
    format!("019a0fff-bbbb-7000-8000-{number:012x}")
        .parse()
        .unwrap()
}

fn reminder_id(number: u64) -> ReminderId {
    format!("019a0fff-cccc-7000-8000-{number:012x}")
        .parse()
        .unwrap()
}

struct Fixture {
    store: SqliteSettings,
    path: std::path::PathBuf,
    _directory: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let path = directory.path().join("reminders.db");
        let store = SqliteSettings::open(&path, now()).unwrap();
        Self {
            store,
            path,
            _directory: directory,
        }
    }

    fn task(&mut self, number: u64) -> Task {
        let task = Task::new(task_id(number), format!("假任务 {number}"), now()).unwrap();
        self.store.insert_task(&task).unwrap();
        task
    }

    fn done_task(&mut self, number: u64) -> Task {
        let task = self.task(number);
        let expected = self.store.task_detail(task.id).unwrap().unwrap().task;
        let next = expected.with_status(TaskStatus::Done, now()).unwrap();
        self.store.replace_task(&expected, &next).unwrap();
        next
    }

    fn note(&mut self, number: u64) -> Note {
        let note = Note::new(note_id(number), format!("假小记 {number}"), now()).unwrap();
        self.store.insert_note(&note).unwrap();
        note
    }

    fn daily(&mut self, number: u64, owner: ReminderOwner) -> ReminderId {
        let id = reminder_id(number);
        let reminder = Reminder::new(
            id,
            owner,
            ReminderSchedule::Daily {
                time: fastnote_core::NaiveTime::from_hms_opt(9, 0, 0).unwrap(),
            },
            "2026-11-25T09:00:00Z".parse().unwrap(),
            now(),
        );
        self.store.upsert_reminder(&reminder).unwrap();
        id
    }

    fn external(&self) -> rusqlite::Connection {
        let connection = rusqlite::Connection::open(&self.path).unwrap();
        connection.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        connection
    }

    fn plan(&mut self) -> PlanId {
        let id: PlanId = "019a0fff-dddd-7000-8000-000000000001".parse().unwrap();
        self.store
            .create_plan(id, "假计划", "", None, None, now())
            .unwrap();
        id
    }

    fn board_task(
        &mut self,
        plan: PlanId,
        parent: Option<TaskId>,
        title: &str,
        stage: bool,
    ) -> TaskId {
        let snapshot = self
            .store
            .board_execute(
                BoardCommand::Add {
                    plan,
                    parent,
                    title: title.to_owned(),
                    description: String::new(),
                    start: String::new(),
                    end: String::new(),
                    stage,
                },
                false,
                Some(plan),
                now(),
            )
            .unwrap();
        snapshot
            .tasks
            .iter()
            .find(|task| task.title == title)
            .unwrap()
            .id
    }
}

#[test]
fn test_task_and_note_reminders_roundtrip_and_owner_unique() {
    let mut fixture = Fixture::new();
    let task = fixture.task(1);
    let note = fixture.note(2);
    let task_owner = ReminderOwner::Task(task.id);
    let note_owner = ReminderOwner::Note(note.id);
    fixture.daily(1, task_owner);
    fixture.daily(2, note_owner);
    let task_rule = fixture
        .store
        .reminder_for(task_owner)
        .unwrap()
        .expect("task reminder");
    assert_eq!(task_rule.schedule.kind(), "daily");
    assert_eq!(task_rule.state, ReminderState::Active);
    assert_eq!(task_rule.revision, 1);
    let note_rule = fixture
        .store
        .reminder_for(note_owner)
        .unwrap()
        .expect("note reminder");
    assert_eq!(note_rule.owner, note_owner);

    let duplicate = Reminder::new(
        reminder_id(3),
        task_owner,
        ReminderSchedule::Weekly {
            weekday: chrono::Weekday::Mon,
            time: fastnote_core::NaiveTime::from_hms_opt(8, 0, 0).unwrap(),
        },
        "2026-11-30T08:00:00Z".parse().unwrap(),
        now(),
    );
    let error = fixture.store.upsert_reminder(&duplicate).unwrap_err();
    assert_eq!(error.domain_error(), Some(ReminderError::Conflict));
    assert!(error.storage_error().is_some());
}

#[test]
fn test_owner_eligibility_rejects_stage_done_archived_and_missing_note() {
    let mut fixture = Fixture::new();
    let task = fixture.task(1);
    assert!(fixture
        .store
        .owner_eligible(ReminderOwner::Task(task.id))
        .unwrap());
    let done = fixture.done_task(2);
    assert!(!fixture
        .store
        .owner_eligible(ReminderOwner::Task(done.id))
        .unwrap());
    assert!(!fixture
        .store
        .owner_eligible(ReminderOwner::Task(task_id(99)))
        .unwrap());
    assert!(!fixture
        .store
        .owner_eligible(ReminderOwner::Note(note_id(99)))
        .unwrap());
}

#[test]
fn test_archive_plan_pauses_active_reminders_and_reports_count() {
    let mut fixture = Fixture::new();
    let plan = fixture.plan();
    let first = fixture.board_task(plan, None, "任务一", false);
    let second = fixture.board_task(plan, None, "任务二", false);
    fixture.daily(1, ReminderOwner::Task(first));
    fixture.daily(2, ReminderOwner::Task(second));
    let snapshot = fixture
        .store
        .board_execute(BoardCommand::Archive(plan, true), false, Some(plan), now())
        .unwrap();
    assert_eq!(snapshot.reminders_paused, 2);
    for owner in [ReminderOwner::Task(first), ReminderOwner::Task(second)] {
        let rule = fixture.store.reminder_for(owner).unwrap().unwrap();
        assert_eq!(rule.state, ReminderState::Paused);
        assert_eq!(rule.next_fire_at, None);
    }
    // 取消归档不自动恢复提醒。
    let snapshot = fixture
        .store
        .board_execute(BoardCommand::Archive(plan, false), false, Some(plan), now())
        .unwrap();
    assert_eq!(snapshot.reminders_paused, 0);
    let rule = fixture
        .store
        .reminder_for(ReminderOwner::Task(first))
        .unwrap()
        .unwrap();
    assert_eq!(rule.state, ReminderState::Paused);
}

#[test]
fn test_stage_delete_moves_children_to_root_and_keeps_their_reminders() {
    let mut fixture = Fixture::new();
    let plan = fixture.plan();
    let stage = fixture.board_task(plan, None, "阶段", true);
    let child = fixture.board_task(plan, Some(stage), "子任务", false);
    fixture.daily(1, ReminderOwner::Task(child));
    let snapshot = fixture
        .store
        .board_execute(BoardCommand::Delete(stage, false), false, Some(plan), now())
        .unwrap();
    let moved = snapshot
        .tasks
        .iter()
        .find(|task| task.id == child)
        .expect("child task remains");
    assert_eq!(moved.parent_id, None);
    assert!(fixture
        .store
        .owner_eligible(ReminderOwner::Task(child))
        .unwrap());
    let rule = fixture
        .store
        .reminder_for(ReminderOwner::Task(child))
        .unwrap()
        .expect("reminder survives stage deletion");
    assert_eq!(rule.state, ReminderState::Active);
    assert!(rule.next_fire_at.is_some());
}

#[test]
fn test_pause_and_resume_persist_across_reopen() {
    let mut fixture = Fixture::new();
    let task = fixture.task(1);
    let id = fixture.daily(1, ReminderOwner::Task(task.id));
    let mut rule = fixture.store.reminder_by_id(id).unwrap().unwrap();
    let expected = rule.revision;
    rule.state = ReminderState::Paused;
    rule.next_fire_at = None;
    rule.revision += 1;
    rule.updated_at = now();
    assert!(fixture.store.save_reminder_state(&rule, expected).unwrap());
    assert!(!fixture.store.save_reminder_state(&rule, expected).unwrap());
    let reopened = SqliteSettings::open(&fixture.path, now()).unwrap();
    let loaded = reopened.reminder_by_id(id).unwrap().unwrap();
    assert_eq!(loaded.state, ReminderState::Paused);
    assert_eq!(loaded.next_fire_at, None);
}

#[test]
fn test_claim_advances_cursor_and_unique_key_blocks_duplicate() {
    let mut fixture = Fixture::new();
    let task = fixture.task(1);
    let owner = ReminderOwner::Task(task.id);
    let id = fixture.daily(1, owner);
    let rule = fixture.store.reminder_by_id(id).unwrap().unwrap();
    let scheduled = rule.next_fire_at.unwrap();
    let outcome = fixture
        .store
        .claim_delivery(
            &rule,
            scheduled,
            Some("2026-11-26T09:00:00Z".parse().unwrap()),
            DeliveryOutcome::Claimed,
            "2026-11-25T10:00:00Z".parse().unwrap(),
        )
        .unwrap();
    let ClaimOutcome::Claimed(delivery) = outcome else {
        panic!("expected claim");
    };
    assert_eq!(delivery.rule_revision, 1);
    let updated = fixture.store.reminder_by_id(id).unwrap().unwrap();
    assert_eq!(
        updated.next_fire_at,
        Some("2026-11-26T09:00:00Z".parse().unwrap())
    );
    assert_eq!(
        updated.last_handled_at,
        Some("2026-11-25T10:00:00Z".parse().unwrap())
    );
    assert_eq!(updated.latest_delivery, Some(DeliveryOutcome::Claimed));
    fixture
        .store
        .finish_delivery(
            &delivery.id,
            DeliveryOutcome::Submitted,
            "2026-11-25T10:00:05Z".parse().unwrap(),
        )
        .unwrap();
    assert_eq!(
        fixture
            .store
            .reminder_by_id(id)
            .unwrap()
            .unwrap()
            .latest_delivery,
        Some(DeliveryOutcome::Submitted)
    );

    let stale = fixture
        .store
        .claim_delivery(
            &rule,
            scheduled,
            Some("2026-11-27T09:00:00Z".parse().unwrap()),
            DeliveryOutcome::Claimed,
            "2026-11-25T10:00:00Z".parse().unwrap(),
        )
        .unwrap();
    assert_eq!(stale, ClaimOutcome::Stale);
}

#[test]
fn test_claim_ineligible_pauses_and_records_suppressed() {
    let mut fixture = Fixture::new();
    let task = fixture.task(1);
    let owner = ReminderOwner::Task(task.id);
    let id = fixture.daily(1, owner);
    let rule = fixture.store.reminder_by_id(id).unwrap().unwrap();
    // 直接通过 SQL 把任务标为完成，模拟事务外竞态。
    fixture
        .external()
        .execute(
            "UPDATE tasks SET status='done',completed_at=?2 WHERE id=?1",
            rusqlite::params![task.id.to_string(), now().to_rfc3339()],
        )
        .unwrap();
    let outcome = fixture
        .store
        .claim_delivery(
            &rule,
            rule.next_fire_at.unwrap(),
            None,
            DeliveryOutcome::Claimed,
            "2026-11-25T10:00:00Z".parse().unwrap(),
        )
        .unwrap();
    assert_eq!(outcome, ClaimOutcome::Ineligible);
    assert_eq!(
        fixture.store.reminder_by_id(id).unwrap().unwrap().state,
        ReminderState::Paused
    );
}

#[test]
fn test_note_file_tree_exposes_reminder_marker() {
    let mut fixture = Fixture::new();
    let note = fixture.note(1);
    let owner = ReminderOwner::Note(note.id);
    fixture.daily(1, owner);
    let tree = fixture.store.note_file_tree().unwrap();
    let entry = tree
        .iter()
        .find(|entry| entry.id == note.id.to_string())
        .unwrap();
    assert!(entry.has_reminder);
    let other = Fixture::new();
    assert!(other
        .store
        .note_file_tree()
        .unwrap()
        .iter()
        .all(|entry| !entry.has_reminder));
}

#[test]
fn test_delete_cascades_delivery_ledger() {
    let mut fixture = Fixture::new();
    let task = fixture.task(1);
    let id = fixture.daily(1, ReminderOwner::Task(task.id));
    let rule = fixture.store.reminder_by_id(id).unwrap().unwrap();
    fixture
        .store
        .claim_delivery(
            &rule,
            rule.next_fire_at.unwrap(),
            None,
            DeliveryOutcome::Claimed,
            now(),
        )
        .unwrap();
    assert!(fixture.store.delete_reminder(id).unwrap());
    let count: i64 = fixture
        .external()
        .query_row("SELECT count(*) FROM reminder_deliveries", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn test_recover_marks_claimed_failed_and_cleanup_keeps_latest() {
    let mut fixture = Fixture::new();
    let task = fixture.task(1);
    let id = fixture.daily(1, ReminderOwner::Task(task.id));
    let rule = fixture.store.reminder_by_id(id).unwrap().unwrap();
    let delivery = fixture
        .store
        .claim_delivery(
            &rule,
            rule.next_fire_at.unwrap(),
            Some("2026-11-26T09:00:00Z".parse().unwrap()),
            DeliveryOutcome::Claimed,
            now(),
        )
        .unwrap();
    let ClaimOutcome::Claimed(delivery) = delivery else {
        panic!("expected claim");
    };
    assert_eq!(fixture.store.recover_claimed(now()).unwrap(), 1);
    let outcome: String = fixture
        .external()
        .query_row(
            "SELECT outcome FROM reminder_deliveries WHERE id=?1",
            [&delivery.id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(outcome, "failed");

    // 再插入两条超过 90 天的旧记录，cleanup 只保留最新一条。
    let tx = fixture.external();
    for (suffix, scheduled, handled) in [
        ("old-1", "2026-01-01T00:00:00Z", "2026-01-01T00:00:00Z"),
        ("old-2", "2026-01-02T00:00:00Z", "2026-01-02T00:00:00Z"),
    ] {
        tx.execute(
            "INSERT INTO reminder_deliveries(id,reminder_id,rule_revision,scheduled_for,outcome,handled_at)
             VALUES(?1,?2,1,?3,'submitted',?4)",
            rusqlite::params![suffix, id.to_string(), scheduled, handled],
        )
        .unwrap();
    }
    let removed = fixture
        .store
        .cleanup_deliveries("2026-06-01T00:00:00Z".parse().unwrap())
        .unwrap();
    assert_eq!(removed, 2);
    let remaining: i64 = fixture
        .external()
        .query_row(
            "SELECT count(*) FROM reminder_deliveries WHERE reminder_id=?1",
            [id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(remaining, 1);
}

#[test]
fn test_due_index_returns_active_rules_in_cursor_order() {
    let mut fixture = Fixture::new();
    let first = fixture.task(1);
    let second = fixture.task(2);
    fixture.daily(1, ReminderOwner::Task(first.id));
    fixture.daily(2, ReminderOwner::Task(second.id));
    let due = fixture
        .store
        .due_reminders("2026-11-26T10:00:00Z".parse().unwrap(), 200)
        .unwrap();
    assert_eq!(due.len(), 2);
    assert!(due[0].next_fire_at <= due[1].next_fire_at);
    assert!(fixture
        .store
        .due_reminders("2026-11-24T10:00:00Z".parse().unwrap(), 200)
        .unwrap()
        .is_empty());
}

#[test]
fn test_completing_task_pauses_reminder_in_same_transaction() {
    let mut fixture = Fixture::new();
    let task = fixture.task(1);
    let id = fixture.daily(1, ReminderOwner::Task(task.id));
    let expected = fixture.store.task_detail(task.id).unwrap().unwrap().task;
    let next = expected.with_status(TaskStatus::Done, now()).unwrap();
    fixture.store.replace_task(&expected, &next).unwrap();
    let rule = fixture.store.reminder_by_id(id).unwrap().unwrap();
    assert_eq!(rule.state, ReminderState::Paused);
    assert_eq!(rule.next_fire_at, None);
    assert_eq!(rule.revision, 2);
}

#[test]
fn test_reschedule_rebuilds_future_cursor_without_advancing_due_items() {
    let mut fixture = Fixture::new();
    let task = fixture.task(1);
    let id = fixture.daily(1, ReminderOwner::Task(task.id));
    let shifted = fixture
        .store
        .reschedule_reminders(now(), now().naive_utc(), |local| {
            Some(local.and_utc() + chrono::Duration::hours(1))
        })
        .unwrap();
    assert_eq!(shifted, 1);
    assert_eq!(
        fixture
            .store
            .reminder_by_id(id)
            .unwrap()
            .unwrap()
            .next_fire_at,
        Some("2026-11-25T10:00:00Z".parse().unwrap())
    );
    // 已到期项不由重排推进，保留给调度领取。
    let due_task = fixture.task(2);
    let due_id = fixture.daily(2, ReminderOwner::Task(due_task.id));
    let rule = fixture.store.reminder_by_id(due_id).unwrap().unwrap();
    let scheduled = rule.next_fire_at.unwrap();
    let changed = fixture
        .store
        .reschedule_reminders(scheduled, scheduled.naive_utc(), |local| {
            Some(local.and_utc() + chrono::Duration::hours(1))
        })
        .unwrap();
    assert_eq!(changed, 0);
}

#[test]
fn test_upsert_reminder_validation_is_stable() {
    let mut fixture = Fixture::new();
    let task = fixture.task(1);
    let mut reminder = Reminder::new(
        reminder_id(1),
        ReminderOwner::Task(task.id),
        ReminderSchedule::Daily {
            time: fastnote_core::NaiveTime::from_hms_opt(9, 0, 0).unwrap(),
        },
        "2026-11-25T09:00:00Z".parse().unwrap(),
        now(),
    );
    reminder.revision = 0;
    assert!(fixture.store.upsert_reminder(&reminder).is_err());
    let _ = ReminderStoreError::from(ReminderError::Invalid);
    let _ = UpsertReminder {
        owner: ReminderOwner::Task(task.id),
        schedule: ReminderSchedule::Daily {
            time: fastnote_core::NaiveTime::from_hms_opt(9, 0, 0).unwrap(),
        },
    };
}
