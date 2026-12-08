use chrono::{NaiveDate, TimeZone};

use super::*;

fn utc(value: &str) -> DateTime<Utc> {
    value.parse().unwrap()
}

fn time(hour: u32, minute: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(hour, minute, 0).unwrap()
}

#[test]
fn test_once_only_fires_strictly_in_the_future() {
    let now = utc("2026-11-24T10:00:00Z");
    let date = now.date_naive();
    let resolve = |wall: chrono::NaiveDateTime| Some(wall.and_utc());
    assert_eq!(
        ReminderSchedule::Once {
            date,
            time: time(10, 1)
        }
        .next_fire(now, now.naive_utc(), resolve),
        Some(utc("2026-11-24T10:01:00Z"))
    );
    assert_eq!(
        ReminderSchedule::Once {
            date,
            time: time(10, 0)
        }
        .next_fire(now, now.naive_utc(), resolve),
        None
    );
    assert_eq!(
        ReminderSchedule::Once {
            date,
            time: time(9, 59)
        }
        .next_fire(now, now.naive_utc(), resolve),
        None
    );
}

#[test]
fn test_daily_and_weekly_are_strictly_future_and_use_iso_weekday() {
    let now = utc("2026-11-24T10:00:00Z");
    let local = now.naive_utc();
    let resolve = |wall: chrono::NaiveDateTime| Some(wall.and_utc());
    assert_eq!(
        ReminderSchedule::Daily { time: time(9, 0) }.next_fire(now, local, resolve),
        Some(utc("2026-11-25T09:00:00Z"))
    );
    assert_eq!(
        ReminderSchedule::Daily { time: time(10, 0) }.next_fire(now, local, resolve),
        Some(utc("2026-11-25T10:00:00Z"))
    );
    // 2026-11-24 是周二，周四为本月 26 日。
    assert_eq!(
        ReminderSchedule::Weekly {
            weekday: Weekday::Thu,
            time: time(9, 0)
        }
        .next_fire(now, local, resolve),
        Some(utc("2026-11-26T09:00:00Z"))
    );
    // 同一天的过去时分必须等到下一周，而不是同一天补发。
    assert_eq!(
        ReminderSchedule::Weekly {
            weekday: Weekday::Tue,
            time: time(9, 0)
        }
        .next_fire(now, local, resolve),
        Some(utc("2026-12-01T09:00:00Z"))
    );
}

#[test]
fn test_resolver_shifts_missing_time_and_earliest_ambiguous_instant() {
    let now = utc("2026-03-29T02:45:00Z");
    let shifted =
        ReminderSchedule::Daily { time: time(2, 30) }.next_fire(now, now.naive_utc(), |wall| {
            Some(wall.and_utc() + chrono::Duration::minutes(30))
        });
    assert_eq!(shifted, Some(utc("2026-03-29T03:00:00Z")));

    let now = utc("2026-10-25T00:30:00Z");
    let repeated =
        ReminderSchedule::Daily { time: time(1, 30) }.next_fire(now, now.naive_utc(), |wall| {
            Some(wall.and_utc() - chrono::Duration::minutes(30))
        });
    assert_eq!(repeated, Some(utc("2026-10-25T01:00:00Z")));
}

#[test]
fn test_schedule_validation_rejects_seconds_and_out_of_range_dates() {
    assert!(ReminderSchedule::Daily { time: time(8, 0) }
        .validate()
        .is_ok());
    assert_eq!(
        ReminderSchedule::Daily {
            time: NaiveTime::from_hms_milli_opt(8, 0, 0, 1).unwrap()
        }
        .validate(),
        Err(ReminderError::Invalid)
    );
    assert_eq!(
        ReminderSchedule::Once {
            date: NaiveDate::from_ymd_opt(1899, 12, 31).unwrap(),
            time: time(8, 0)
        }
        .validate(),
        Err(ReminderError::Invalid)
    );
}

#[test]
fn test_state_and_outcome_roundtrip_is_strict() {
    for state in [
        ReminderState::Active,
        ReminderState::Paused,
        ReminderState::Finished,
    ] {
        assert_eq!(ReminderState::parse(state.as_str()), Some(state));
    }
    assert_eq!(ReminderState::parse("Active"), None);
    for outcome in [
        DeliveryOutcome::Claimed,
        DeliveryOutcome::Submitted,
        DeliveryOutcome::Failed,
        DeliveryOutcome::Missed,
        DeliveryOutcome::Suppressed,
    ] {
        assert_eq!(DeliveryOutcome::parse(outcome.as_str()), Some(outcome));
    }
    assert_eq!(DeliveryOutcome::parse("sent"), None);
}

#[test]
fn test_new_reminder_starts_active_with_revision_one() {
    let now = utc("2026-11-24T10:00:00Z");
    let id = ReminderId::try_from(uuid::Uuid::now_v7()).unwrap();
    let task = crate::TaskId::try_from(uuid::Uuid::now_v7()).unwrap();
    let reminder = Reminder::new(
        id,
        ReminderOwner::Task(task),
        ReminderSchedule::Daily { time: time(9, 0) },
        now,
        now,
    );
    assert!(reminder.is_active());
    assert_eq!(reminder.revision, 1);
    assert_eq!(reminder.last_handled_at, None);
}

#[test]
fn test_schedule_accessors_match_variant() {
    let date = NaiveDate::from_ymd_opt(2026, 11, 24).unwrap();
    let once = ReminderSchedule::Once {
        date,
        time: time(9, 30),
    };
    assert_eq!(once.time(), time(9, 30));
    assert_eq!(once.date(), Some(date));
    assert_eq!(once.weekday(), None);
    assert_eq!(once.kind(), "once");
    let weekly = ReminderSchedule::Weekly {
        weekday: Weekday::Wed,
        time: time(8, 0),
    };
    assert_eq!(weekly.weekday(), Some(Weekday::Wed));
    assert_eq!(weekly.date(), None);
    assert_eq!(weekly.kind(), "weekly");
}

#[test]
fn test_next_fire_fails_closed_when_resolver_returns_none() {
    let now = utc("2026-11-24T10:00:00Z");
    assert_eq!(
        ReminderSchedule::Daily { time: time(9, 0) }.next_fire(now, now.naive_utc(), |_| None),
        None
    );
    assert_eq!(
        ReminderSchedule::Once {
            date: now.date_naive(),
            time: time(9, 0)
        }
        .next_fire(now, now.naive_utc(), |_| None),
        None
    );
}

#[test]
fn test_local_timezone_roundtrip_is_non_panicking() {
    // 注入解析器约定：传入墙上时间，返回 UTC；用固定时区验证纯计算。
    let beijing = chrono::FixedOffset::east_opt(8 * 3600).unwrap();
    let now = beijing
        .with_ymd_and_hms(2026, 11, 24, 20, 0, 0)
        .unwrap()
        .with_timezone(&Utc);
    let resolved = ReminderSchedule::Daily { time: time(8, 0) }.next_fire(
        now,
        now.with_timezone(&beijing).naive_local(),
        |wall| {
            beijing
                .from_local_datetime(&wall)
                .single()
                .map(|value| value.with_timezone(&Utc))
        },
    );
    assert_eq!(resolved, Some(utc("2026-11-25T00:00:00Z")));
}
