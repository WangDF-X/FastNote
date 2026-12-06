//! 本地时钟适配：只有应用层读取系统日期。

mod observation;

pub(crate) use observation::{ClockCheck, ClockTracker};

use chrono::{Local, LocalResult, TimeZone};
use fastnote_core::{Clock, DateTime, NaiveDate, NaiveDateTime, TaskClock, Utc};

pub(crate) struct SystemClock;

/// 设备本地墙上时间解析为 UTC：DST 缺失顺延到当天首个有效分钟，
/// 重复时刻只采用较早一次。返回 None 仅表示日期时间溢出等不可恢复输入。
pub(crate) fn resolve_local(mut local: NaiveDateTime) -> Option<DateTime<Utc>> {
    for _ in 0..=1440 {
        match Local.from_local_datetime(&local) {
            LocalResult::Single(at) => return Some(at.with_timezone(&Utc)),
            LocalResult::Ambiguous(a, b) => return Some(a.min(b).with_timezone(&Utc)),
            LocalResult::None => local = local.checked_add_signed(chrono::Duration::minutes(1))?,
        }
    }
    None
}

impl Clock for SystemClock {
    fn today(&self) -> NaiveDate {
        Local::now().date_naive()
    }
}

impl TaskClock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
    fn local_datetime(&self, instant: DateTime<Utc>) -> NaiveDateTime {
        instant.with_timezone(&Local).naive_local()
    }
}
