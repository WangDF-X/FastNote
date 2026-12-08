//! REM-01 §4.1/§5.1：提醒规则、状态与本地墙上时间求下一次。
//!
//! core 不读取系统时钟，也不直接依赖时区数据库；调用方注入
//! `NaiveDateTime -> DateTime<Utc>` 解析器。解析器负责 DST 缺失顺延到当天
//! 首个有效时刻、重复时刻只取较早一次，因此本模块只处理“严格未来”语义。

use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, Timelike, Utc, Weekday};
use thiserror::Error;

use crate::{NoteId, ReminderId, ReminderOwner, TaskId};

/// 一条提醒规则的重复方式；输入粒度固定到分钟。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReminderSchedule {
    /// 指定本地日期与时分。
    Once {
        /// 本地自然日。
        date: NaiveDate,
        /// 本地时分，秒固定为 0。
        time: NaiveTime,
    },
    /// 每个本地自然日的同一时分。
    Daily {
        /// 本地时分，秒固定为 0。
        time: NaiveTime,
    },
    /// 每周同一 ISO 星期与时分。
    Weekly {
        /// ISO 星期 1–7。
        weekday: Weekday,
        /// 本地时分，秒固定为 0。
        time: NaiveTime,
    },
}

impl ReminderSchedule {
    /// 规则使用的本地时分。
    pub fn time(self) -> NaiveTime {
        match self {
            Self::Once { time, .. } | Self::Daily { time } | Self::Weekly { time, .. } => time,
        }
    }

    /// 单次规则的本地日期。
    pub fn date(self) -> Option<NaiveDate> {
        match self {
            Self::Once { date, .. } => Some(date),
            Self::Daily { .. } | Self::Weekly { .. } => None,
        }
    }

    /// 每周规则的 ISO 星期。
    pub fn weekday(self) -> Option<Weekday> {
        match self {
            Self::Weekly { weekday, .. } => Some(weekday),
            Self::Once { .. } | Self::Daily { .. } => None,
        }
    }

    /// 持久化枚举值。
    pub fn kind(self) -> &'static str {
        match self {
            Self::Once { .. } => "once",
            Self::Daily { .. } => "daily",
            Self::Weekly { .. } => "weekly",
        }
    }

    /// 校验分钟精度和日期范围；时区/DST 合法性由解析器承担。
    pub fn validate(self) -> Result<(), ReminderError> {
        if self.time().second() != 0 || self.time().nanosecond() != 0 {
            return Err(ReminderError::Invalid);
        }
        if let Some(date) = self.date() {
            let min = NaiveDate::from_ymd_opt(1900, 1, 1).ok_or(ReminderError::Invalid)?;
            let max = NaiveDate::from_ymd_opt(9999, 12, 31).ok_or(ReminderError::Invalid)?;
            if date < min || date > max {
                return Err(ReminderError::Invalid);
            }
        }
        Ok(())
    }

    /// 求严格晚于 `now` 的下一次 UTC 触发时刻。
    ///
    /// 单次规则已过期返回 `None`；每天/每周最多向前搜索 8 个本地日，
    /// 足以跨过 DST 与解析器顺延，且不会因异常解析器无限循环。
    pub fn next_fire(
        self,
        now: DateTime<Utc>,
        local_now: chrono::NaiveDateTime,
        mut resolve: impl FnMut(chrono::NaiveDateTime) -> Option<DateTime<Utc>>,
    ) -> Option<DateTime<Utc>> {
        let (mut date, time, step) = match self {
            Self::Once { date, time } => {
                let at = resolve(date.and_time(time))?;
                return (at > now).then_some(at);
            }
            Self::Daily { time } => (local_now.date(), time, 1),
            Self::Weekly { weekday, time } => {
                let current = local_now.weekday().number_from_monday();
                let target = weekday.number_from_monday();
                let offset = (target + 7 - current) % 7;
                (
                    local_now
                        .date()
                        .checked_add_signed(chrono::Duration::days(i64::from(offset)))?,
                    time,
                    7,
                )
            }
        };
        for _ in 0..=8 {
            let at = resolve(date.and_time(time))?;
            if at > now {
                return Some(at);
            }
            date = date.checked_add_signed(chrono::Duration::days(step))?;
        }
        None
    }
}

/// 提醒规则状态；只有 active 拥有下一次 UTC 游标。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReminderState {
    /// 正常调度。
    Active,
    /// 用户暂停或 owner 完成/归档触发。
    Paused,
    /// 单次规则已处理。
    Finished,
}

impl ReminderState {
    /// 持久化值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Finished => "finished",
        }
    }

    /// 严格解析持久化值。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "active" => Some(Self::Active),
            "paused" => Some(Self::Paused),
            "finished" => Some(Self::Finished),
            _ => None,
        }
    }
}

/// 投递账本结果；不包含用户已读语义。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeliveryOutcome {
    /// 已在事务中领取，尚未交给平台。
    Claimed,
    /// 平台已接受即时通知。
    Submitted,
    /// 平台拒绝、服务缺失或崩溃遗留的不确定结果。
    Failed,
    /// 超出 24 小时窗口，未提交系统通知。
    Missed,
    /// 投递前复核发现规则/owner 失效。
    Suppressed,
}

impl DeliveryOutcome {
    /// 持久化值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Claimed => "claimed",
            Self::Submitted => "submitted",
            Self::Failed => "failed",
            Self::Missed => "missed",
            Self::Suppressed => "suppressed",
        }
    }

    /// 严格解析持久化值。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "claimed" => Some(Self::Claimed),
            "submitted" => Some(Self::Submitted),
            "failed" => Some(Self::Failed),
            "missed" => Some(Self::Missed),
            "suppressed" => Some(Self::Suppressed),
            _ => None,
        }
    }
}

/// 持久化的提醒规则。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Reminder {
    /// UUIDv7 主键。
    pub id: ReminderId,
    /// 唯一所有者。
    pub owner: ReminderOwner,
    /// 重复规则。
    pub schedule: ReminderSchedule,
    /// 下一次 UTC 触发时刻；非 active 时为空。
    pub next_fire_at: Option<DateTime<Utc>>,
    /// 最近一次处理时刻，仅供调度与审计，不代表用户已读。
    pub last_handled_at: Option<DateTime<Utc>>,
    /// 当前状态。
    pub state: ReminderState,
    /// 最近一次投递结果；仅作为读模型派生，不写回规则表。
    pub latest_delivery: Option<DeliveryOutcome>,
    /// 规则修订号；规则/暂停/资格失效时递增。
    pub revision: i64,
    /// 创建时间。
    pub created_at: DateTime<Utc>,
    /// 最近更新时间。
    pub updated_at: DateTime<Utc>,
}

impl Reminder {
    /// 构造新规则；调用方必须已计算严格未来的游标。
    pub fn new(
        id: ReminderId,
        owner: ReminderOwner,
        schedule: ReminderSchedule,
        next_fire_at: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Self {
        Self {
            id,
            owner,
            schedule,
            next_fire_at: Some(next_fire_at),
            last_handled_at: None,
            state: ReminderState::Active,
            latest_delivery: None,
            revision: 1,
            created_at: now,
            updated_at: now,
        }
    }

    /// 规则是否正常调度。
    pub fn is_active(&self) -> bool {
        self.state == ReminderState::Active
    }
}

/// 一次投递账本记录。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReminderDelivery {
    /// 账本 UUIDv7。
    pub id: String,
    /// 所属规则。
    pub reminder_id: ReminderId,
    /// 领取时的规则修订号。
    pub rule_revision: i64,
    /// 本次 occurrence 的计划时刻（UTC）。
    pub scheduled_for: DateTime<Utc>,
    /// 投递结果。
    pub outcome: DeliveryOutcome,
    /// 处理时间（UTC）。
    pub handled_at: DateTime<Utc>,
}

/// 供应用内「到时/错过」列表使用的投影；不携带正文。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReminderFeedEntry {
    /// 账本 ID，用于去重与稳定排序。
    pub delivery_id: String,
    /// 规则 ID。
    pub reminder_id: ReminderId,
    /// 所有者；已删除对象由仓储返回 None。
    pub owner: Option<ReminderOwner>,
    /// 计划时刻（UTC）。
    pub scheduled_for: DateTime<Utc>,
    /// 结果。
    pub outcome: DeliveryOutcome,
    /// 处理时刻（UTC）。
    pub handled_at: DateTime<Utc>,
}

/// 创建或替换提醒的输入。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UpsertReminder {
    /// 任务或小记。
    pub owner: ReminderOwner,
    /// 单次/每天/每周。
    pub schedule: ReminderSchedule,
}

/// 稳定的提醒领域错误；界面按错误码映射中文。
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum ReminderError {
    /// 时间/重复组合非法、秒非零或单次不在未来。
    #[error("E_REMINDER_INVALID")]
    Invalid,
    /// 阶段、已完成任务或归档计划上的任务不可激活提醒。
    #[error("E_REMINDER_OWNER")]
    Owner,
    /// 规则不存在。
    #[error("E_NOT_FOUND")]
    NotFound,
    /// 版本/唯一约束冲突或并发失效。
    #[error("E_CONFLICT")]
    Conflict,
}

impl ReminderOwner {
    /// 任务所有者 ID。
    pub fn task_id(self) -> Option<TaskId> {
        match self {
            Self::Task(id) => Some(id),
            Self::Note(_) => None,
        }
    }

    /// 小记所有者 ID。
    pub fn note_id(self) -> Option<NoteId> {
        match self {
            Self::Task(_) => None,
            Self::Note(id) => Some(id),
        }
    }
}

#[cfg(test)]
mod tests;
