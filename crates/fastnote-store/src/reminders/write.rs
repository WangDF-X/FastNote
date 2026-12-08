use fastnote_core::{
    ClaimOutcome, DateTime, DeliveryOutcome, NaiveDateTime, Reminder, ReminderDelivery, ReminderId,
    ReminderSchedule, ReminderState, Utc,
};
use rusqlite::{params, Connection, TransactionBehavior};

use super::{read, ReminderStoreError};
use crate::database::check_write_version;
use crate::StoreError;

fn owner_ids(reminder: &Reminder) -> (Option<String>, Option<String>) {
    (
        reminder.owner.task_id().map(|id| id.to_string()),
        reminder.owner.note_id().map(|id| id.to_string()),
    )
}

fn weekday(schedule: ReminderSchedule) -> Option<i64> {
    schedule
        .weekday()
        .map(|day| i64::from(day.number_from_monday()))
}

pub(super) fn upsert(
    connection: &mut Connection,
    reminder: &Reminder,
) -> Result<(), ReminderStoreError> {
    reminder.schedule.validate()?;
    let (task, note) = owner_ids(reminder);
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_write_version(&tx)?;
    tx.execute(
        "INSERT INTO reminders(id,task_id,note_id,schedule_kind,local_date,local_time,
            weekday,next_fire_at,last_handled_at,state,revision,created_at,updated_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)
         ON CONFLICT(id) DO UPDATE SET
            task_id=excluded.task_id, note_id=excluded.note_id,
            schedule_kind=excluded.schedule_kind, local_date=excluded.local_date,
            local_time=excluded.local_time, weekday=excluded.weekday,
            next_fire_at=excluded.next_fire_at, last_handled_at=excluded.last_handled_at,
            state=excluded.state, revision=excluded.revision, updated_at=excluded.updated_at",
        params![
            reminder.id.to_string(),
            task,
            note,
            reminder.schedule.kind(),
            reminder.schedule.date().map(|date| date.to_string()),
            reminder.schedule.time().format("%H:%M").to_string(),
            weekday(reminder.schedule),
            reminder.next_fire_at.map(|at| at.to_rfc3339()),
            reminder.last_handled_at.map(|at| at.to_rfc3339()),
            reminder.state.as_str(),
            reminder.revision,
            reminder.created_at.to_rfc3339(),
            reminder.updated_at.to_rfc3339(),
        ],
    )?;
    crate::revision::bump(&tx)?;
    tx.commit()?;
    Ok(())
}

pub(super) fn save_state(
    connection: &mut Connection,
    reminder: &Reminder,
    expected_revision: i64,
) -> Result<bool, ReminderStoreError> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_write_version(&tx)?;
    let changed = tx.execute(
        "UPDATE reminders SET task_id=?2,note_id=?3,schedule_kind=?4,local_date=?5,
            local_time=?6,weekday=?7,next_fire_at=?8,last_handled_at=?9,state=?10,
            revision=?11,updated_at=?12
         WHERE id=?1 AND revision=?13",
        params![
            reminder.id.to_string(),
            reminder.owner.task_id().map(|id| id.to_string()),
            reminder.owner.note_id().map(|id| id.to_string()),
            reminder.schedule.kind(),
            reminder.schedule.date().map(|date| date.to_string()),
            reminder.schedule.time().format("%H:%M").to_string(),
            weekday(reminder.schedule),
            reminder.next_fire_at.map(|at| at.to_rfc3339()),
            reminder.last_handled_at.map(|at| at.to_rfc3339()),
            reminder.state.as_str(),
            reminder.revision,
            reminder.updated_at.to_rfc3339(),
            expected_revision,
        ],
    )?;
    if changed > 0 {
        crate::revision::bump(&tx)?;
    }
    tx.commit()?;
    Ok(changed > 0)
}

pub(super) fn delete(
    connection: &mut Connection,
    id: ReminderId,
) -> Result<bool, ReminderStoreError> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_write_version(&tx)?;
    let changed = tx.execute("DELETE FROM reminders WHERE id=?1", [id.to_string()])?;
    if changed > 0 {
        crate::revision::bump(&tx)?;
    }
    tx.commit()?;
    Ok(changed > 0)
}

pub(super) fn claim(
    connection: &mut Connection,
    reminder: &Reminder,
    scheduled_for: DateTime<Utc>,
    next_fire_at: Option<DateTime<Utc>>,
    outcome: DeliveryOutcome,
    now: DateTime<Utc>,
) -> Result<ClaimOutcome, ReminderStoreError> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_write_version(&tx)?;
    let Some(current) = read::by_id(&tx, reminder.id)? else {
        return Ok(ClaimOutcome::Stale);
    };
    if current.revision != reminder.revision
        || current.state != ReminderState::Active
        || current.schedule != reminder.schedule
        || current.next_fire_at != Some(scheduled_for)
    {
        return Ok(ClaimOutcome::Stale);
    }
    let eligible = read::eligible(&tx, reminder.owner)?;
    let stamp = now.to_rfc3339();
    if !eligible {
        write_delivery(
            &tx,
            reminder,
            scheduled_for,
            DeliveryOutcome::Suppressed,
            now,
        )?;
        tx.execute(
            "UPDATE reminders SET state='paused',next_fire_at=NULL,
                revision=revision+1,updated_at=?2 WHERE id=?1",
            params![reminder.id.to_string(), stamp],
        )?;
        crate::revision::bump(&tx)?;
        tx.commit()?;
        return Ok(ClaimOutcome::Ineligible);
    }
    let already: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM reminder_deliveries
            WHERE reminder_id=?1 AND rule_revision=?2 AND scheduled_for=?3)",
        params![
            reminder.id.to_string(),
            reminder.revision,
            scheduled_for.to_rfc3339()
        ],
        |row| row.get(0),
    )?;
    if already {
        return Ok(ClaimOutcome::AlreadyHandled);
    }
    let delivery = write_delivery(&tx, reminder, scheduled_for, outcome, now)?;
    let state = if next_fire_at.is_none() && reminder.schedule.kind() == "once" {
        ReminderState::Finished
    } else {
        ReminderState::Active
    };
    tx.execute(
        "UPDATE reminders SET next_fire_at=?2,state=?3,last_handled_at=?4,updated_at=?4
         WHERE id=?1 AND revision=?5",
        params![
            reminder.id.to_string(),
            next_fire_at.map(|at| at.to_rfc3339()),
            state.as_str(),
            stamp,
            reminder.revision
        ],
    )?;
    crate::revision::bump(&tx)?;
    tx.commit()?;
    Ok(ClaimOutcome::Claimed(delivery))
}

fn write_delivery(
    tx: &rusqlite::Transaction<'_>,
    reminder: &Reminder,
    scheduled_for: DateTime<Utc>,
    outcome: DeliveryOutcome,
    now: DateTime<Utc>,
) -> Result<ReminderDelivery, ReminderStoreError> {
    let id = uuid::Uuid::now_v7().to_string();
    tx.execute(
        "INSERT INTO reminder_deliveries(id,reminder_id,rule_revision,scheduled_for,outcome,handled_at)
         VALUES(?1,?2,?3,?4,?5,?6)",
        params![
            id,
            reminder.id.to_string(),
            reminder.revision,
            scheduled_for.to_rfc3339(),
            outcome.as_str(),
            now.to_rfc3339()
        ],
    )?;
    Ok(ReminderDelivery {
        id,
        reminder_id: reminder.id,
        rule_revision: reminder.revision,
        scheduled_for,
        outcome,
        handled_at: now,
    })
}

pub(super) fn finish(
    connection: &mut Connection,
    delivery_id: &str,
    outcome: DeliveryOutcome,
    now: DateTime<Utc>,
) -> Result<(), ReminderStoreError> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_write_version(&tx)?;
    tx.execute(
        "UPDATE reminder_deliveries SET outcome=?2,handled_at=?3
         WHERE id=?1 AND outcome='claimed'",
        params![delivery_id, outcome.as_str(), now.to_rfc3339()],
    )?;
    tx.commit()?;
    Ok(())
}

pub(super) fn recover_claimed(
    connection: &mut Connection,
    now: DateTime<Utc>,
) -> Result<u64, ReminderStoreError> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_write_version(&tx)?;
    let count = tx.execute(
        "UPDATE reminder_deliveries SET outcome='failed',handled_at=?1
         WHERE outcome='claimed'",
        [now.to_rfc3339()],
    )?;
    tx.commit()?;
    Ok(u64::try_from(count).map_err(|_| StoreError::integrity())?)
}

/// 时钟/时区变化后只修正未来的缓存游标；已到期项先交给调度领取。
pub(super) fn reschedule(
    connection: &mut Connection,
    now: DateTime<Utc>,
    local_now: NaiveDateTime,
    resolve: impl Fn(NaiveDateTime) -> Option<DateTime<Utc>>,
) -> Result<u64, ReminderStoreError> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_write_version(&tx)?;
    let rules = read::active(&tx)?;
    let stamp = now.to_rfc3339();
    let mut changed = 0u64;
    for rule in rules {
        let Some(current) = rule.next_fire_at else {
            continue;
        };
        if current <= now {
            // 已到期 occurrence 由 DispatchDueReminders 处理，避免跳过补发。
            continue;
        }
        let Some(next) = rule.schedule.next_fire(now, local_now, &resolve) else {
            continue;
        };
        if next != current {
            let updated = tx.execute(
                "UPDATE reminders SET next_fire_at=?2,updated_at=?3
                 WHERE id=?1 AND revision=?4 AND state='active'",
                params![rule.id.to_string(), next.to_rfc3339(), stamp, rule.revision],
            )?;
            changed += u64::try_from(updated).map_err(|_| StoreError::integrity())?;
        }
    }
    tx.commit()?;
    Ok(changed)
}

pub(super) fn cleanup(
    connection: &mut Connection,
    before: DateTime<Utc>,
) -> Result<u64, ReminderStoreError> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_write_version(&tx)?;
    // 保留每个 (reminder_id, rule_revision) 最近一条，作为当前 revision 的
    // 本地去重依据；其余超过 90 天的历史删除。
    let count = tx.execute(
        "DELETE FROM reminder_deliveries
         WHERE handled_at < ?1
           AND id NOT IN (
             SELECT id FROM (
               SELECT id, ROW_NUMBER() OVER (
                 PARTITION BY reminder_id, rule_revision
                 ORDER BY handled_at DESC, id DESC
               ) AS line
               FROM reminder_deliveries
             ) WHERE line=1
           )",
        [before.to_rfc3339()],
    )?;
    tx.commit()?;
    Ok(u64::try_from(count).map_err(|_| StoreError::integrity())?)
}
