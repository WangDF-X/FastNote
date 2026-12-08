use fastnote_core::{
    DateTime, DeliveryOutcome, NaiveDate, NaiveTime, Reminder, ReminderFeedEntry, ReminderId,
    ReminderOwner, ReminderSchedule, ReminderState, Utc,
};
use rusqlite::{Connection, OptionalExtension, Row};

use super::ReminderStoreError;
use crate::StoreError;

const COLUMNS: &str = "id,task_id,note_id,schedule_kind,local_date,local_time,weekday,\
next_fire_at,last_handled_at,state,revision,created_at,updated_at,\
(SELECT outcome FROM reminder_deliveries d WHERE d.reminder_id=reminders.id \
 ORDER BY d.handled_at DESC,d.id DESC LIMIT 1)";

fn integrity() -> ReminderStoreError {
    ReminderStoreError::Storage(StoreError::integrity())
}

struct Raw {
    id: String,
    task: Option<String>,
    note: Option<String>,
    kind: String,
    date: Option<String>,
    time: String,
    weekday: Option<i64>,
    next_fire_at: Option<String>,
    last_handled_at: Option<String>,
    state: String,
    revision: i64,
    created_at: String,
    updated_at: String,
    latest_delivery: Option<String>,
}

fn raw(row: &Row<'_>) -> rusqlite::Result<Raw> {
    Ok(Raw {
        id: row.get(0)?,
        task: row.get(1)?,
        note: row.get(2)?,
        kind: row.get(3)?,
        date: row.get(4)?,
        time: row.get(5)?,
        weekday: row.get(6)?,
        next_fire_at: row.get(7)?,
        last_handled_at: row.get(8)?,
        state: row.get(9)?,
        revision: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
        latest_delivery: row.get(13)?,
    })
}

fn timestamp(value: Option<String>) -> Result<Option<DateTime<Utc>>, ReminderStoreError> {
    value
        .map(|value| value.parse().map_err(|_| integrity()))
        .transpose()
}

fn required_timestamp(value: String) -> Result<DateTime<Utc>, ReminderStoreError> {
    value.parse().map_err(|_| integrity())
}

fn parse_time(value: &str) -> Result<NaiveTime, ReminderStoreError> {
    let parsed = NaiveTime::parse_from_str(value, "%H:%M").map_err(|_| integrity())?;
    if parsed.format("%H:%M").to_string() != value {
        return Err(integrity());
    }
    Ok(parsed)
}

fn parse(raw: Raw) -> Result<Reminder, ReminderStoreError> {
    let owner = match (raw.task, raw.note) {
        (Some(task), None) => task
            .parse()
            .map(ReminderOwner::Task)
            .map_err(|_| integrity())?,
        (None, Some(note)) => note
            .parse()
            .map(ReminderOwner::Note)
            .map_err(|_| integrity())?,
        _ => return Err(integrity()),
    };
    let time = parse_time(&raw.time)?;
    let schedule = match (raw.kind.as_str(), raw.date, raw.weekday) {
        ("once", Some(date), None) => ReminderSchedule::Once {
            date: NaiveDate::parse_from_str(&date, "%Y-%m-%d").map_err(|_| integrity())?,
            time,
        },
        ("daily", None, None) => ReminderSchedule::Daily { time },
        ("weekly", None, Some(weekday)) if (1..=7).contains(&weekday) => {
            let weekday = match weekday {
                1 => chrono::Weekday::Mon,
                2 => chrono::Weekday::Tue,
                3 => chrono::Weekday::Wed,
                4 => chrono::Weekday::Thu,
                5 => chrono::Weekday::Fri,
                6 => chrono::Weekday::Sat,
                7 => chrono::Weekday::Sun,
                _ => return Err(integrity()),
            };
            ReminderSchedule::Weekly { weekday, time }
        }
        _ => return Err(integrity()),
    };
    let state = ReminderState::parse(&raw.state).ok_or_else(integrity)?;
    if raw.revision < 1 {
        return Err(integrity());
    }
    let latest_delivery = match raw.latest_delivery.as_deref() {
        Some(value) => Some(DeliveryOutcome::parse(value).ok_or_else(integrity)?),
        None => None,
    };
    let reminder = Reminder {
        id: raw.id.parse().map_err(|_| integrity())?,
        owner,
        schedule,
        next_fire_at: timestamp(raw.next_fire_at)?,
        last_handled_at: timestamp(raw.last_handled_at)?,
        state,
        latest_delivery,
        revision: raw.revision,
        created_at: required_timestamp(raw.created_at)?,
        updated_at: required_timestamp(raw.updated_at)?,
    };
    if (reminder.state == ReminderState::Active) != reminder.next_fire_at.is_some() {
        return Err(integrity());
    }
    Ok(reminder)
}

pub(super) fn for_owner(
    connection: &Connection,
    value: ReminderOwner,
) -> Result<Option<Reminder>, ReminderStoreError> {
    let (column, id) = match value {
        ReminderOwner::Task(id) => ("task_id", id.to_string()),
        ReminderOwner::Note(id) => ("note_id", id.to_string()),
    };
    connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM reminders WHERE {column}=?1"),
            [id],
            raw,
        )
        .optional()?
        .map(parse)
        .transpose()
}

pub(super) fn by_id(
    connection: &Connection,
    id: ReminderId,
) -> Result<Option<Reminder>, ReminderStoreError> {
    connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM reminders WHERE id=?1"),
            [id.to_string()],
            raw,
        )
        .optional()?
        .map(parse)
        .transpose()
}

pub(super) fn eligible(
    connection: &Connection,
    value: ReminderOwner,
) -> Result<bool, ReminderStoreError> {
    let exists = match value {
        ReminderOwner::Task(id) => connection.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM tasks t LEFT JOIN plans p ON p.id=t.plan_id
                WHERE t.id=?1 AND t.kind='task' AND t.status<>'done'
                  AND COALESCE(p.status='active',1))",
            [id.to_string()],
            |row| row.get(0),
        )?,
        ReminderOwner::Note(id) => connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM notes WHERE id=?1)",
            [id.to_string()],
            |row| row.get(0),
        )?,
    };
    Ok(exists)
}

pub(super) fn active(connection: &Connection) -> Result<Vec<Reminder>, ReminderStoreError> {
    let mut statement = connection.prepare(&format!(
        "SELECT {COLUMNS} FROM reminders WHERE state='active' ORDER BY id"
    ))?;
    let mut rows = statement.query([])?;
    let mut reminders = Vec::new();
    while let Some(row) = rows.next()? {
        reminders.push(parse(raw(row)?)?);
    }
    Ok(reminders)
}

pub(super) fn due(
    connection: &Connection,
    now: DateTime<Utc>,
    limit: usize,
) -> Result<Vec<Reminder>, ReminderStoreError> {
    let limit = i64::try_from(limit).map_err(|_| StoreError::integrity())?;
    let mut statement = connection.prepare(&format!(
        "SELECT {COLUMNS} FROM reminders
         WHERE state='active' AND next_fire_at IS NOT NULL AND next_fire_at<=?1
         ORDER BY next_fire_at,id LIMIT ?2"
    ))?;
    let mut rows = statement.query([now.to_rfc3339(), limit.to_string()])?;
    let mut reminders = Vec::new();
    while let Some(row) = rows.next()? {
        reminders.push(parse(raw(row)?)?);
    }
    Ok(reminders)
}

pub(super) fn feed(
    connection: &Connection,
    since: DateTime<Utc>,
    limit: usize,
) -> Result<Vec<ReminderFeedEntry>, ReminderStoreError> {
    let limit = i64::try_from(limit).map_err(|_| StoreError::integrity())?;
    let mut statement = connection.prepare(
        "SELECT d.id,d.reminder_id,d.scheduled_for,d.outcome,d.handled_at,
                r.task_id,r.note_id
         FROM reminder_deliveries d JOIN reminders r ON r.id=d.reminder_id
         WHERE d.scheduled_for>=?1
         ORDER BY d.scheduled_for DESC,d.id DESC LIMIT ?2",
    )?;
    let mut rows = statement.query([since.to_rfc3339(), limit.to_string()])?;
    let mut entries = Vec::new();
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let reminder_id: String = row.get(1)?;
        let scheduled_for: String = row.get(2)?;
        let outcome: String = row.get(3)?;
        let handled_at: String = row.get(4)?;
        let task: Option<String> = row.get(5)?;
        let note: Option<String> = row.get(6)?;
        let owner = match (task, note) {
            (Some(task), None) => task.parse().ok().map(ReminderOwner::Task),
            (None, Some(note)) => note.parse().ok().map(ReminderOwner::Note),
            _ => None,
        };
        entries.push(ReminderFeedEntry {
            delivery_id: id,
            reminder_id: reminder_id.parse().map_err(|_| integrity())?,
            owner,
            scheduled_for: required_timestamp(scheduled_for)?,
            outcome: DeliveryOutcome::parse(&outcome).ok_or_else(integrity)?,
            handled_at: required_timestamp(handled_at)?,
        });
    }
    Ok(entries)
}

pub(super) fn next_fire_at(
    connection: &Connection,
) -> Result<Option<DateTime<Utc>>, ReminderStoreError> {
    let value: Option<String> = connection.query_row(
        "SELECT min(next_fire_at) FROM reminders WHERE state='active' AND next_fire_at IS NOT NULL",
        [],
        |row| row.get(0),
    )?;
    timestamp(value)
}
