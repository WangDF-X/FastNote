use std::collections::HashMap;

use chrono::{NaiveDate, NaiveTime};

use super::*;
use crate::{ClaimOutcome, ReminderDelivery, ReminderError};

struct FixedClock {
    now: DateTime<Utc>,
    local: NaiveDateTime,
    today: NaiveDate,
}

impl crate::Clock for FixedClock {
    fn today(&self) -> NaiveDate {
        self.today
    }
}

impl TaskClock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.now
    }
    fn local_datetime(&self, _: DateTime<Utc>) -> NaiveDateTime {
        self.local
    }
}

#[derive(Default)]
struct FakeRepo {
    rules: HashMap<ReminderOwner, Reminder>,
    deliveries: Vec<ReminderDelivery>,
    eligible: bool,
    next_delivery: u64,
}

impl FakeRepo {
    fn new(eligible: bool) -> Self {
        Self {
            eligible,
            ..Default::default()
        }
    }
}

impl ReminderRepository for FakeRepo {
    type Error = ReminderError;

    fn reminder_for(&self, owner: ReminderOwner) -> Result<Option<Reminder>, Self::Error> {
        Ok(self.rules.get(&owner).cloned())
    }
    fn reminder_by_id(&self, id: ReminderId) -> Result<Option<Reminder>, Self::Error> {
        Ok(self.rules.values().find(|rule| rule.id == id).cloned())
    }
    fn owner_eligible(&self, _: ReminderOwner) -> Result<bool, Self::Error> {
        Ok(self.eligible)
    }
    fn upsert_reminder(&mut self, reminder: &Reminder) -> Result<(), Self::Error> {
        self.rules.insert(reminder.owner, reminder.clone());
        Ok(())
    }
    fn save_reminder_state(
        &mut self,
        reminder: &Reminder,
        expected_revision: i64,
    ) -> Result<bool, Self::Error> {
        let Some(current) = self.rules.get_mut(&reminder.owner) else {
            return Ok(false);
        };
        if current.id != reminder.id || current.revision != expected_revision {
            return Ok(false);
        }
        *current = reminder.clone();
        Ok(true)
    }
    fn delete_reminder(&mut self, id: ReminderId) -> Result<bool, Self::Error> {
        let before = self.rules.len();
        self.rules.retain(|_, rule| rule.id != id);
        Ok(before != self.rules.len())
    }
    fn due_reminders(
        &self,
        now: DateTime<Utc>,
        limit: usize,
    ) -> Result<Vec<Reminder>, Self::Error> {
        let mut due: Vec<_> = self
            .rules
            .values()
            .filter(|rule| {
                rule.state == ReminderState::Active && rule.next_fire_at.is_some_and(|at| at <= now)
            })
            .cloned()
            .collect();
        due.sort_by_key(|rule| rule.next_fire_at);
        due.truncate(limit);
        Ok(due)
    }
    fn claim_delivery(
        &mut self,
        reminder: &Reminder,
        scheduled_for: DateTime<Utc>,
        next_fire_at: Option<DateTime<Utc>>,
        outcome: DeliveryOutcome,
        now: DateTime<Utc>,
    ) -> Result<ClaimOutcome, Self::Error> {
        if !self.eligible {
            if let Some(rule) = self.rules.get_mut(&reminder.owner) {
                rule.state = ReminderState::Paused;
                rule.next_fire_at = None;
            }
            return Ok(ClaimOutcome::Ineligible);
        }
        if self.deliveries.iter().any(|delivery| {
            delivery.reminder_id == reminder.id
                && delivery.rule_revision == reminder.revision
                && delivery.scheduled_for == scheduled_for
        }) {
            return Ok(ClaimOutcome::AlreadyHandled);
        }
        self.next_delivery += 1;
        let delivery = ReminderDelivery {
            id: format!("delivery-{}", self.next_delivery),
            reminder_id: reminder.id,
            rule_revision: reminder.revision,
            scheduled_for,
            outcome,
            handled_at: now,
        };
        self.deliveries.push(delivery.clone());
        if let Some(rule) = self.rules.get_mut(&reminder.owner) {
            rule.next_fire_at = next_fire_at;
            rule.last_handled_at = Some(now);
            if next_fire_at.is_none() && rule.schedule.kind() == "once" {
                rule.state = ReminderState::Finished;
            }
        }
        Ok(ClaimOutcome::Claimed(delivery))
    }
    fn finish_delivery(
        &mut self,
        delivery_id: &str,
        outcome: DeliveryOutcome,
        now: DateTime<Utc>,
    ) -> Result<(), Self::Error> {
        if let Some(delivery) = self
            .deliveries
            .iter_mut()
            .find(|delivery| delivery.id == delivery_id)
        {
            if delivery.outcome == DeliveryOutcome::Claimed {
                delivery.outcome = outcome;
                delivery.handled_at = now;
            }
        }
        Ok(())
    }
    fn recover_claimed(&mut self, now: DateTime<Utc>) -> Result<u64, Self::Error> {
        let mut count = 0;
        for delivery in &mut self.deliveries {
            if delivery.outcome == DeliveryOutcome::Claimed {
                delivery.outcome = DeliveryOutcome::Failed;
                delivery.handled_at = now;
                count += 1;
            }
        }
        Ok(count)
    }
    fn recent_feed(
        &self,
        _: DateTime<Utc>,
        _: usize,
    ) -> Result<Vec<crate::ReminderFeedEntry>, Self::Error> {
        Ok(Vec::new())
    }
    fn cleanup_deliveries(&mut self, _: DateTime<Utc>) -> Result<u64, Self::Error> {
        Ok(0)
    }
}

fn now() -> DateTime<Utc> {
    "2026-11-24T10:00:00Z".parse().unwrap()
}

fn dt(value: &str) -> DateTime<Utc> {
    value.parse().unwrap()
}

fn clock() -> FixedClock {
    FixedClock {
        now: now(),
        local: now().naive_utc(),
        today: now().date_naive(),
    }
}

fn clock_at(at: DateTime<Utc>) -> FixedClock {
    FixedClock {
        now: at,
        local: at.naive_utc(),
        today: at.date_naive(),
    }
}

fn resolver(local: NaiveDateTime) -> Option<DateTime<Utc>> {
    Some(local.and_utc())
}

fn id() -> ReminderId {
    ReminderId::try_from(uuid::Uuid::now_v7()).unwrap()
}

fn owner() -> ReminderOwner {
    ReminderOwner::Task(crate::TaskId::try_from(uuid::Uuid::now_v7()).unwrap())
}

fn daily_on_today() -> UpsertReminder {
    UpsertReminder {
        owner: owner(),
        schedule: ReminderSchedule::Daily {
            time: NaiveTime::from_hms_opt(9, 0, 0).unwrap(),
        },
    }
}

#[test]
fn test_upsert_creates_active_rule_with_future_cursor() {
    let mut repo = FakeRepo::new(true);
    let input = daily_on_today();
    {
        let mut service = ReminderService::new(&mut repo, clock(), resolver);
        service.upsert(id(), input).unwrap();
    }
    let rule = repo.rules.get(&input.owner).unwrap();
    assert_eq!(rule.state, ReminderState::Active);
    assert_eq!(
        rule.next_fire_at,
        Some("2026-11-25T09:00:00Z".parse().unwrap())
    );
    assert_eq!(rule.revision, 1);
}

#[test]
fn test_upsert_rejects_past_once_and_ineligible_owner() {
    let mut repo = FakeRepo::new(true);
    let input = UpsertReminder {
        owner: owner(),
        schedule: ReminderSchedule::Once {
            date: now().date_naive(),
            time: NaiveTime::from_hms_opt(9, 0, 0).unwrap(),
        },
    };
    {
        let mut service = ReminderService::new(&mut repo, clock(), resolver);
        assert_eq!(
            service.upsert(id(), input).unwrap_err().to_string(),
            "E_REMINDER_INVALID"
        );
    }
    assert!(repo.rules.is_empty());

    let mut repo = FakeRepo::new(false);
    let mut service = ReminderService::new(&mut repo, clock(), resolver);
    assert_eq!(
        service
            .upsert(id(), daily_on_today())
            .unwrap_err()
            .to_string(),
        "E_REMINDER_OWNER"
    );
}

#[test]
fn test_upsert_existing_preserves_id_and_increments_revision() {
    let mut repo = FakeRepo::new(true);
    let input = daily_on_today();
    let first_id = id();
    {
        let mut service = ReminderService::new(&mut repo, clock(), resolver);
        service.upsert(first_id, input).unwrap();
    }
    let second = UpsertReminder {
        owner: input.owner,
        schedule: ReminderSchedule::Weekly {
            weekday: chrono::Weekday::Fri,
            time: NaiveTime::from_hms_opt(8, 0, 0).unwrap(),
        },
    };
    let second_id = id();
    {
        let mut service = ReminderService::new(&mut repo, clock(), resolver);
        service.upsert(second_id, second).unwrap();
    }
    let rule = repo.rules.get(&input.owner).unwrap();
    assert_eq!(rule.id, first_id);
    assert_eq!(rule.revision, 2);
    assert_eq!(rule.schedule, second.schedule);
}

#[test]
fn test_pause_is_idempotent_and_resume_requires_future_once() {
    let mut repo = FakeRepo::new(true);
    let input = daily_on_today();
    let id = id();
    {
        let mut service = ReminderService::new(&mut repo, clock(), resolver);
        service.upsert(id, input).unwrap();
        service.pause(id).unwrap();
        service.pause(id).unwrap();
    }
    assert_eq!(
        repo.rules.get(&input.owner).unwrap().state,
        ReminderState::Paused
    );
    {
        let mut service = ReminderService::new(&mut repo, clock(), resolver);
        service.resume(id).unwrap();
    }
    assert_eq!(
        repo.rules.get(&input.owner).unwrap().state,
        ReminderState::Active
    );

    let past = UpsertReminder {
        owner: input.owner,
        schedule: ReminderSchedule::Once {
            date: now().date_naive(),
            time: NaiveTime::from_hms_opt(23, 0, 0).unwrap(),
        },
    };
    {
        let mut service = ReminderService::new(&mut repo, clock(), resolver);
        service.upsert(id, past).unwrap();
        service.pause(id).unwrap();
    }
    let past_clock = FixedClock {
        now: "2026-11-25T00:00:00Z".parse().unwrap(),
        local: now().naive_utc(),
        today: now().date_naive(),
    };
    let mut service = ReminderService::new(&mut repo, past_clock, resolver);
    assert_eq!(
        service.resume(id).unwrap_err().to_string(),
        "E_REMINDER_INVALID"
    );
}

#[test]
fn test_dispatch_claims_once_and_advances_daily_without_duplicates() {
    let mut repo = FakeRepo::new(true);
    let input = daily_on_today();
    {
        let mut service = ReminderService::new(&mut repo, clock(), resolver);
        service.upsert(id(), input).unwrap();
        let result = service
            .dispatch_due("2026-11-25T10:00:00Z".parse().unwrap())
            .unwrap();
        assert_eq!(result.intents.len(), 1);
    }
    assert_eq!(
        repo.rules.get(&input.owner).unwrap().next_fire_at,
        Some("2026-11-26T09:00:00Z".parse().unwrap())
    );
    let mut service = ReminderService::new(&mut repo, clock(), resolver);
    let again = service
        .dispatch_due("2026-11-25T10:00:00Z".parse().unwrap())
        .unwrap();
    assert!(again.intents.is_empty());
}

#[test]
fn test_dispatch_older_than_window_is_missed_not_delivered() {
    let mut repo = FakeRepo::new(true);
    let input = daily_on_today();
    let dispatched = "2026-11-27T10:00:00Z".parse().unwrap();
    {
        let mut service = ReminderService::new(&mut repo, clock(), resolver);
        service.upsert(id(), input).unwrap();
    }
    let dispatch = {
        let mut service = ReminderService::new(&mut repo, clock_at(dispatched), resolver);
        service.dispatch_due(dispatched).unwrap()
    };
    // 25 日 09:00 在窗口外，只记 missed；27 日 09:00 在 24h 窗口内，应补发。
    assert_eq!(dispatch.intents.len(), 1);
    assert_eq!(dispatch.missed.len(), 1);
    assert_eq!(
        dispatch.intents[0].scheduled_for,
        dt("2026-11-27T09:00:00Z")
    );
    assert_eq!(repo.deliveries[0].outcome, DeliveryOutcome::Missed);
    assert_eq!(repo.deliveries[1].outcome, DeliveryOutcome::Claimed);
}

#[test]
fn test_dispatch_enumerates_two_daily_occurrences_at_window_boundary() {
    let at = "2026-11-26T12:00:00Z".parse().unwrap();
    let schedule = ReminderSchedule::Daily {
        time: NaiveTime::from_hms_opt(12, 0, 0).unwrap(),
    };
    let owner = owner();
    let mut repo = FakeRepo::new(true);
    repo.upsert_reminder(&Reminder::new(
        id(),
        owner,
        schedule,
        "2026-11-25T12:00:00Z".parse().unwrap(),
        at,
    ))
    .unwrap();
    let dispatch = {
        let mut service = ReminderService::new(&mut repo, clock_at(at), resolver);
        service.dispatch_due(at).unwrap()
    };
    assert_eq!(dispatch.missed.len(), 0);
    assert_eq!(dispatch.intents.len(), 2);
    assert_eq!(
        dispatch
            .intents
            .iter()
            .map(|intent| intent.scheduled_for)
            .collect::<Vec<_>>(),
        vec![dt("2026-11-25T12:00:00Z"), dt("2026-11-26T12:00:00Z")]
    );
    assert_eq!(
        repo.rules.get(&owner).unwrap().next_fire_at,
        Some("2026-11-27T12:00:00Z".parse().unwrap())
    );
}

#[test]
fn test_dispatch_compresses_long_daily_gap_to_one_missed_plus_two_recent() {
    let at = "2026-11-26T12:00:00Z".parse().unwrap();
    let schedule = ReminderSchedule::Daily {
        time: NaiveTime::from_hms_opt(12, 0, 0).unwrap(),
    };
    let owner = owner();
    let mut repo = FakeRepo::new(true);
    repo.upsert_reminder(&Reminder::new(
        id(),
        owner,
        schedule,
        "2026-11-23T12:00:00Z".parse().unwrap(),
        at,
    ))
    .unwrap();
    let dispatch = {
        let mut service = ReminderService::new(&mut repo, clock_at(at), resolver);
        service.dispatch_due(at).unwrap()
    };
    // 23 日代表 missed；25、26 日两个窗口内 occurrence 补发。
    assert_eq!(dispatch.missed.len(), 1);
    assert_eq!(dispatch.intents.len(), 2);
    assert_eq!(
        repo.rules.get(&owner).unwrap().next_fire_at,
        Some("2026-11-27T12:00:00Z".parse().unwrap())
    );
}

#[test]
fn test_dispatch_weekly_keeps_one_window_occurrence_and_one_old_missed() {
    let at = "2026-11-26T10:00:00Z".parse().unwrap();
    let schedule = ReminderSchedule::Weekly {
        weekday: chrono::Weekday::Thu,
        time: NaiveTime::from_hms_opt(9, 0, 0).unwrap(),
    };
    let owner = owner();
    let mut repo = FakeRepo::new(true);
    repo.upsert_reminder(&Reminder::new(
        id(),
        owner,
        schedule,
        "2026-11-19T09:00:00Z".parse().unwrap(),
        at,
    ))
    .unwrap();
    let dispatch = {
        let mut service = ReminderService::new(&mut repo, clock_at(at), resolver);
        service.dispatch_due(at).unwrap()
    };
    assert_eq!(dispatch.missed.len(), 1);
    assert_eq!(dispatch.intents.len(), 1);
    assert_eq!(
        dispatch.intents[0].scheduled_for,
        dt("2026-11-26T09:00:00Z")
    );
    assert_eq!(
        repo.rules.get(&owner).unwrap().next_fire_at,
        Some(dt("2026-12-03T09:00:00Z"))
    );
}

#[test]
fn test_dispatch_does_not_replay_occurrences_before_the_cursor() {
    let at = "2026-11-26T10:00:00Z".parse().unwrap();
    let schedule = ReminderSchedule::Daily {
        time: NaiveTime::from_hms_opt(9, 0, 0).unwrap(),
    };
    let owner = owner();
    let mut repo = FakeRepo::new(true);
    repo.upsert_reminder(&Reminder::new(
        id(),
        owner,
        schedule,
        "2026-11-26T09:00:00Z".parse().unwrap(),
        at,
    ))
    .unwrap();
    let dispatch = {
        let mut service = ReminderService::new(&mut repo, clock_at(at), resolver);
        service.dispatch_due(at).unwrap()
    };
    assert_eq!(dispatch.intents.len(), 1);
    assert_eq!(
        dispatch.intents[0].scheduled_for,
        dt("2026-11-26T09:00:00Z")
    );
}

#[test]
fn test_dispatch_old_once_finishes_without_window_delivery() {
    let at = "2026-11-26T10:00:00Z".parse().unwrap();
    let schedule = ReminderSchedule::Once {
        date: chrono::NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
        time: NaiveTime::from_hms_opt(9, 0, 0).unwrap(),
    };
    let owner = owner();
    let mut repo = FakeRepo::new(true);
    repo.upsert_reminder(&Reminder::new(
        id(),
        owner,
        schedule,
        "2026-11-20T09:00:00Z".parse().unwrap(),
        at,
    ))
    .unwrap();
    let dispatch = {
        let mut service = ReminderService::new(&mut repo, clock_at(at), resolver);
        service.dispatch_due(at).unwrap()
    };
    assert!(dispatch.intents.is_empty());
    assert_eq!(dispatch.missed.len(), 1);
    let rule = repo.rules.get(&owner).unwrap();
    assert_eq!(rule.state, ReminderState::Finished);
    assert_eq!(rule.next_fire_at, None);
}

#[test]
fn test_dispatch_ineligible_pauses_and_does_not_emit_intent() {
    let mut repo = FakeRepo::new(true);
    let input = daily_on_today();
    {
        let mut service = ReminderService::new(&mut repo, clock(), resolver);
        service.upsert(id(), input).unwrap();
    }
    repo.eligible = false;
    {
        let mut service = ReminderService::new(&mut repo, clock(), resolver);
        let result = service
            .dispatch_due("2026-11-25T10:00:00Z".parse().unwrap())
            .unwrap();
        assert!(result.intents.is_empty());
    }
    assert_eq!(
        repo.rules.get(&input.owner).unwrap().state,
        ReminderState::Paused
    );
}

#[test]
fn test_settle_updates_claimed_and_recover_marks_stale_failed() {
    let mut repo = FakeRepo::new(true);
    let input = daily_on_today();
    let delivery = {
        let mut service = ReminderService::new(&mut repo, clock(), resolver);
        service.upsert(id(), input).unwrap();
        let result = service
            .dispatch_due("2026-11-25T10:00:00Z".parse().unwrap())
            .unwrap();
        let delivery = result.intents[0].delivery_id.clone();
        service
            .settle(&delivery, DeliveryOutcome::Submitted, now())
            .unwrap();
        delivery
    };
    assert_eq!(repo.deliveries[0].id, delivery);
    assert_eq!(repo.deliveries[0].outcome, DeliveryOutcome::Submitted);
    let mut service = ReminderService::new(&mut repo, clock(), resolver);
    assert_eq!(service.recover(now()).unwrap(), 0);
}

#[test]
fn test_delete_removes_rule_and_missing_is_reported() {
    let mut repo = FakeRepo::new(true);
    let id = id();
    {
        let mut service = ReminderService::new(&mut repo, clock(), resolver);
        service.upsert(id, daily_on_today()).unwrap();
        service.delete(id).unwrap();
    }
    assert!(repo.rules.is_empty());
    let mut service = ReminderService::new(&mut repo, clock(), resolver);
    assert_eq!(service.delete(id).unwrap_err().to_string(), "E_NOT_FOUND");
}

#[test]
fn test_recheck_suppresses_revision_owner_and_deleted_rules() {
    let mut repo = FakeRepo::new(true);
    let owner = owner();
    let reminder = Reminder::new(
        id(),
        owner,
        ReminderSchedule::Daily {
            time: NaiveTime::from_hms_opt(9, 0, 0).unwrap(),
        },
        "2026-11-25T09:00:00Z".parse().unwrap(),
        now(),
    );
    repo.upsert_reminder(&reminder).unwrap();
    let intent = ReminderIntent {
        delivery_id: "delivery-1".to_owned(),
        reminder_id: reminder.id,
        rule_revision: 1,
        owner,
        scheduled_for: now(),
    };
    {
        let service = ReminderService::new(&mut repo, clock(), resolver);
        assert_eq!(
            service.recheck(vec![intent.clone()]).unwrap().valid,
            vec![intent.clone()]
        );
    }

    repo.rules.get_mut(&owner).unwrap().revision = 2;
    {
        let service = ReminderService::new(&mut repo, clock(), resolver);
        assert_eq!(
            service.recheck(vec![intent.clone()]).unwrap().suppressed,
            vec!["delivery-1".to_owned()]
        );
    }

    repo.rules.get_mut(&owner).unwrap().revision = 1;
    repo.eligible = false;
    {
        let service = ReminderService::new(&mut repo, clock(), resolver);
        assert_eq!(
            service.recheck(vec![intent.clone()]).unwrap().suppressed,
            vec!["delivery-1".to_owned()]
        );
    }

    repo.eligible = true;
    repo.rules.clear();
    {
        let service = ReminderService::new(&mut repo, clock(), resolver);
        assert_eq!(
            service.recheck(vec![intent]).unwrap().suppressed,
            vec!["delivery-1".to_owned()]
        );
    }
}

#[test]
fn test_owner_helpers_match_variant() {
    let task = owner();
    let note = ReminderOwner::Note(crate::NoteId::try_from(uuid::Uuid::now_v7()).unwrap());
    assert!(task.task_id().is_some());
    assert!(task.note_id().is_none());
    assert!(note.note_id().is_some());
    assert!(note.task_id().is_none());
}
