//! REM-01 §9：恢复后仅生成严格未来的游标，保留账本而不重放旧通知。

use crate::{DateTime, Datelike, NaiveDate, NaiveDateTime, NaiveTime, Utc};

/// 恢复过程所需的简单本地提醒规则，不包含 UI 或系统调度能力。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RestoredReminderSchedule {
    /// 指定本地日期与时分。
    Once(NaiveDate, NaiveTime),
    /// 每个本地自然日的时分。
    Daily(NaiveTime),
    /// ISO 星期 1–7 与本地时分。
    Weekly(u32, NaiveTime),
}

impl RestoredReminderSchedule {
    /// 注入时区解析器计算严格未来的下一次；过期单次返回 None。
    /// 解析器必须将 DST 缺失顺延到当天首有效时刻，并只选重复时刻的较早一次。
    pub fn future_fire(
        self,
        now: DateTime<Utc>,
        local_now: NaiveDateTime,
        mut resolve: impl FnMut(NaiveDateTime) -> Option<DateTime<Utc>>,
    ) -> Option<DateTime<Utc>> {
        let (mut date, time, interval) = match self {
            Self::Once(date, time) => return resolve(date.and_time(time)).filter(|at| *at > now),
            Self::Daily(time) => (local_now.date(), time, 1),
            Self::Weekly(weekday, time) if (1..=7).contains(&weekday) => {
                let offset = (weekday + 7 - local_now.weekday().number_from_monday()) % 7;
                (
                    local_now
                        .date()
                        .checked_add_signed(chrono::Duration::days(i64::from(offset)))?,
                    time,
                    7,
                )
            }
            Self::Weekly(_, _) => return None,
        };
        for _ in 0..3 {
            let at = resolve(date.and_time(time))?;
            if at > now {
                return Some(at);
            }
            date = date.checked_add_signed(chrono::Duration::days(interval))?;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_restore_never_returns_past_or_equal_occurrences() {
        let now: DateTime<Utc> = "2026-11-24T10:00:00Z".parse().unwrap();
        let time = NaiveTime::from_hms_opt(10, 0, 0).unwrap();
        let resolver = |date: NaiveDateTime| Some(date.and_utc());
        assert_eq!(
            RestoredReminderSchedule::Once(now.date_naive(), time).future_fire(
                now,
                now.naive_utc(),
                resolver
            ),
            None
        );
        assert_eq!(
            RestoredReminderSchedule::Daily(time)
                .future_fire(now, now.naive_utc(), resolver)
                .unwrap(),
            now + chrono::Duration::days(1)
        );
        assert_eq!(
            RestoredReminderSchedule::Weekly(2, time)
                .future_fire(now, now.naive_utc(), resolver)
                .unwrap(),
            now + chrono::Duration::days(7)
        );
        assert!(RestoredReminderSchedule::Weekly(0, time)
            .future_fire(now, now.naive_utc(), resolver)
            .is_none());
    }

    #[test]
    fn test_duplicate_dst_wall_time_uses_only_the_injected_earlier_instant() {
        let now: DateTime<Utc> = "2026-10-25T01:15:00Z".parse().unwrap();
        let local = now.naive_utc();
        let time = NaiveTime::from_hms_opt(1, 30, 0).unwrap();
        let result = RestoredReminderSchedule::Daily(time)
            .future_fire(now, local, |local| {
                Some(if local.date() == now.date_naive() {
                    local.and_utc() - chrono::Duration::hours(1)
                } else {
                    local.and_utc()
                })
            })
            .unwrap();
        assert_eq!(result.date_naive(), now.date_naive().succ_opt().unwrap());
    }

    #[test]
    fn test_future_once_today_and_weekday_offset_are_preserved_without_replay() {
        let now: DateTime<Utc> = "2026-11-24T08:00:00Z".parse().unwrap();
        let time = NaiveTime::from_hms_opt(9, 0, 0).unwrap();
        let resolve = |wall: NaiveDateTime| Some(wall.and_utc());
        assert_eq!(
            RestoredReminderSchedule::Once(now.date_naive(), time).future_fire(
                now,
                now.naive_utc(),
                resolve
            ),
            Some(now + chrono::Duration::hours(1))
        );
        assert_eq!(
            RestoredReminderSchedule::Daily(time).future_fire(now, now.naive_utc(), resolve),
            Some(now + chrono::Duration::hours(1))
        );
        assert_eq!(
            RestoredReminderSchedule::Weekly(3, time).future_fire(now, now.naive_utc(), resolve),
            Some(now + chrono::Duration::days(1) + chrono::Duration::hours(1))
        );
    }

    #[test]
    fn test_missing_dst_wall_time_uses_injected_forward_resolution_not_a_past_cursor() {
        let now: DateTime<Utc> = "2026-03-29T02:45:00Z".parse().unwrap();
        let time = NaiveTime::from_hms_opt(2, 30, 0).unwrap();
        let shifted =
            RestoredReminderSchedule::Daily(time).future_fire(now, now.naive_utc(), |wall| {
                Some(wall.and_utc() + chrono::Duration::minutes(30))
            });
        assert_eq!(shifted, Some("2026-03-29T03:00:00Z".parse().unwrap()));
    }

    #[test]
    fn test_invalid_weekday_unresolvable_time_and_date_overflow_fail_closed() {
        let now: DateTime<Utc> = "2026-11-24T10:00:00Z".parse().unwrap();
        let time = NaiveTime::from_hms_opt(9, 0, 0).unwrap();
        assert_eq!(
            RestoredReminderSchedule::Weekly(8, time)
                .future_fire(now, now.naive_utc(), |wall| Some(wall.and_utc())),
            None
        );
        assert_eq!(
            RestoredReminderSchedule::Daily(time).future_fire(now, now.naive_utc(), |_| None),
            None
        );
        assert_eq!(
            RestoredReminderSchedule::Once(now.date_naive(), time).future_fire(
                now,
                now.naive_utc(),
                |_| None
            ),
            None
        );
        let end = NaiveDate::MAX.and_hms_opt(10, 0, 0).unwrap();
        assert_eq!(
            RestoredReminderSchedule::Daily(time)
                .future_fire(end.and_utc(), end, |wall| Some(wall.and_utc())),
            None
        );
        assert_eq!(
            RestoredReminderSchedule::Weekly(end.weekday().number_from_monday(), time).future_fire(
                end.and_utc(),
                end,
                |wall| Some(wall.and_utc())
            ),
            None
        );
        assert_eq!(
            RestoredReminderSchedule::Daily(time).future_fire(now, now.naive_utc(), |_| Some(now)),
            None
        );
    }
}
