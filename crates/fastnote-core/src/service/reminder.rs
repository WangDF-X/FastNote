//! REM-01 §4.2/§5：提醒规则服务与运行期调度领取。
//!
//! 服务不读取系统时钟；本地墙上时间由注入的 `TaskClock` 和解析器提供。

use chrono::{Datelike, NaiveDateTime};

use crate::{
    AppEvent, CommandResult, DateTime, DeliveryOutcome, QueryResult, Reminder, ReminderError,
    ReminderId, ReminderOwner, ReminderRepository, ReminderSchedule, ReminderState, TaskClock,
    UpsertReminder, Utc,
};

/// 最近 24 小时补发窗口；更早 occurrence 只记 missed。
pub const MISSED_WINDOW: chrono::Duration = chrono::Duration::hours(24);
/// 单批领取上限，避免 UI 写入饥饿。
pub const DISPATCH_BATCH_LIMIT: usize = 200;
/// 24 小时窗口内每天提醒最多保留的代表 occurrence 数。
const DAILY_WINDOW_LIMIT: usize = 2;
/// 24 小时窗口内每周提醒最多保留的代表 occurrence 数。
const WEEKLY_WINDOW_LIMIT: usize = 1;

/// 应用内到时/错过列表保留范围。
pub const FEED_WINDOW: chrono::Duration = chrono::Duration::days(2);
/// 账本清理阈值。
pub const LEDGER_RETENTION: chrono::Duration = chrono::Duration::days(90);

/// 一次已提交的调度意图；应用层据此提交平台通知。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReminderIntent {
    /// 账本 ID，用于平台回调落库。
    pub delivery_id: String,
    /// 规则 ID。
    pub reminder_id: ReminderId,
    /// 领取时的规则修订号；投递前复核必须一致。
    pub rule_revision: i64,
    /// 任务或小记。
    pub owner: ReminderOwner,
    /// 计划时刻。
    pub scheduled_for: DateTime<Utc>,
}

/// 投递前串行复核结果；失效 intent 由应用层记录 suppressed。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ReminderRecheck {
    /// 仍可提交的通知。
    pub valid: Vec<ReminderIntent>,
    /// 规则/owner 已失效的 delivery ID。
    pub suppressed: Vec<String>,
}

/// 一批调度结果；missed 不向平台提交。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DispatchResult {
    /// 需要即时提交的 occurrence。
    pub intents: Vec<ReminderIntent>,
    /// 超出 24 小时窗口、仅落账本的代表性 occurrence。
    pub missed: Vec<ReminderIntent>,
    /// 需要刷新铃铛/详情的 owner。
    pub changed: Vec<ReminderOwner>,
}

/// 在注入仓储/时钟上执行的提醒服务。
pub struct ReminderService<'a, R: ReminderRepository, C: TaskClock> {
    repository: &'a mut R,
    clock: C,
    resolve: fn(NaiveDateTime) -> Option<DateTime<Utc>>,
}

impl<'a, R: ReminderRepository, C: TaskClock> ReminderService<'a, R, C> {
    /// `resolve` 必须是设备当前时区解析器；DST 规则由其承担。
    pub fn new(
        repository: &'a mut R,
        clock: C,
        resolve: fn(NaiveDateTime) -> Option<DateTime<Utc>>,
    ) -> Self {
        Self {
            repository,
            clock,
            resolve,
        }
    }

    /// 原子创建/替换并激活；单次时间必须严格晚于当前时刻。
    pub fn upsert(
        &mut self,
        id: ReminderId,
        input: UpsertReminder,
    ) -> Result<CommandResult, R::Error> {
        input.schedule.validate()?;
        if !self.repository.owner_eligible(input.owner)? {
            return Err(ReminderError::Owner.into());
        }
        let now = self.clock.now();
        let local_now = self.clock.local_datetime(now);
        let next = next_fire(input.schedule, now, local_now, self.resolve)
            .ok_or(ReminderError::Invalid)?;
        let pending = self.repository.reminder_for(input.owner)?;
        let reminder = match pending {
            Some(existing) => Reminder {
                id: existing.id,
                owner: existing.owner,
                schedule: input.schedule,
                next_fire_at: Some(next),
                last_handled_at: existing.last_handled_at,
                state: ReminderState::Active,
                latest_delivery: existing.latest_delivery,
                revision: existing.revision.saturating_add(1),
                created_at: existing.created_at,
                updated_at: now,
            },
            None => Reminder::new(id, input.owner, input.schedule, next, now),
        };
        self.repository.upsert_reminder(&reminder)?;
        Ok(reminder_result(reminder))
    }

    /// active→paused，幂等；不改变历史账本。
    pub fn pause(&mut self, id: ReminderId) -> Result<CommandResult, R::Error> {
        let Some(mut reminder) = self.repository.reminder_by_id(id)? else {
            return Err(ReminderError::NotFound.into());
        };
        if reminder.state != ReminderState::Active {
            return Ok(reminder_result(reminder));
        }
        let expected = reminder.revision;
        reminder.state = ReminderState::Paused;
        reminder.next_fire_at = None;
        reminder.revision = reminder.revision.saturating_add(1);
        reminder.updated_at = self.clock.now();
        if !self.repository.save_reminder_state(&reminder, expected)? {
            return Err(ReminderError::Conflict.into());
        }
        Ok(reminder_result(reminder))
    }

    /// paused→active，重新求严格未来；过期单次拒绝并要求改时。
    pub fn resume(&mut self, id: ReminderId) -> Result<CommandResult, R::Error> {
        let Some(mut reminder) = self.repository.reminder_by_id(id)? else {
            return Err(ReminderError::NotFound.into());
        };
        if reminder.state == ReminderState::Active {
            return Ok(reminder_result(reminder));
        }
        if reminder.state == ReminderState::Finished {
            return Err(ReminderError::Invalid.into());
        }
        if !self.repository.owner_eligible(reminder.owner)? {
            return Err(ReminderError::Owner.into());
        }
        let now = self.clock.now();
        let local_now = self.clock.local_datetime(now);
        let next = next_fire(reminder.schedule, now, local_now, self.resolve)
            .ok_or(ReminderError::Invalid)?;
        let expected = reminder.revision;
        reminder.state = ReminderState::Active;
        reminder.next_fire_at = Some(next);
        reminder.revision = reminder.revision.saturating_add(1);
        reminder.updated_at = now;
        if !self.repository.save_reminder_state(&reminder, expected)? {
            return Err(ReminderError::Conflict.into());
        }
        Ok(reminder_result(reminder))
    }

    /// 删除规则及账本；owner 不变。
    pub fn delete(&mut self, id: ReminderId) -> Result<CommandResult, R::Error> {
        let reminder = self.repository.reminder_by_id(id)?;
        if !self.repository.delete_reminder(id)? {
            return Err(ReminderError::NotFound.into());
        }
        Ok(reminder
            .map(reminder_result)
            .unwrap_or_else(CommandResult::default))
    }

    /// 查询单个 owner 的规则。
    pub fn for_owner(&self, owner: ReminderOwner) -> Result<QueryResult, R::Error> {
        Ok(QueryResult::Reminder(self.repository.reminder_for(owner)?))
    }

    /// 应用内到时/错过列表。
    pub fn feed(&self) -> Result<QueryResult, R::Error> {
        let now = self.clock.now();
        let since = now - FEED_WINDOW;
        Ok(QueryResult::ReminderFeed(
            self.repository.recent_feed(since, 200)?,
        ))
    }

    /// 最近一个 active 游标。
    pub fn next_due(&self) -> Result<Option<DateTime<Utc>>, R::Error> {
        self.repository.next_fire_at()
    }

    /// 内部调度：索引领取最多 200 条，事务推进游标并记录账本。
    ///
    /// 长时间未运行时按规则直接计算最近 24 小时窗口内的代表 occurrence：
    /// - 窗口外只保留一个 `missed` 代表，避免逐年扫描；
    /// - daily 最多 2 条、weekly 最多 1 条、once 最多 1 条；
    /// - 窗口内 occurrence 仍逐条走唯一键账本，避免重复领取。
    pub fn dispatch_due(&mut self, now: DateTime<Utc>) -> Result<DispatchResult, R::Error> {
        let due = self.repository.due_reminders(now, DISPATCH_BATCH_LIMIT)?;
        let local_now = self.clock.local_datetime(now);
        let window_start = now - MISSED_WINDOW;
        let mut result = DispatchResult::default();
        for reminder in due {
            let Some(cursor) = reminder.next_fire_at else {
                continue;
            };
            let final_next = next_fire(reminder.schedule, now, local_now, self.resolve);
            if reminder.schedule.kind() != "once" && final_next.is_none() {
                // 解析器暂时无法给出未来时刻：不领取，保留游标等待下一次校验。
                continue;
            }
            let mut steps = Vec::new();
            if cursor < window_start {
                // 窗口外只留一个最早未处理的代表，不枚举历史 occurrence。
                steps.push((cursor, DeliveryOutcome::Missed));
            }
            let mut window_targets = window_occurrences(
                reminder.schedule,
                now,
                local_now,
                window_start,
                self.resolve,
            );
            window_targets.retain(|at| *at >= cursor);
            for at in window_targets {
                steps.push((at, DeliveryOutcome::Claimed));
            }
            if steps.is_empty() {
                // 规则本身应命中窗口；解析器边界异常时保守领取当前游标。
                steps.push((
                    cursor,
                    if cursor < window_start {
                        DeliveryOutcome::Missed
                    } else {
                        DeliveryOutcome::Claimed
                    },
                ));
            }
            steps.sort_by_key(|(at, _)| *at);
            steps.dedup_by_key(|(at, _)| *at);
            self.claim_steps(&reminder, &steps, final_next, now, &mut result)?;
        }
        Ok(result)
    }

    fn claim_steps(
        &mut self,
        reminder: &Reminder,
        steps: &[(DateTime<Utc>, DeliveryOutcome)],
        final_next: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
        result: &mut DispatchResult,
    ) -> Result<(), R::Error> {
        let mut current = reminder.clone();
        for (index, (scheduled_for, outcome)) in steps.iter().copied().enumerate() {
            let next = steps.get(index + 1).map(|(at, _)| *at).or(final_next);
            match self
                .repository
                .claim_delivery(&current, scheduled_for, next, outcome, now)?
            {
                crate::ports::ClaimOutcome::Claimed(delivery) => {
                    let intent = ReminderIntent {
                        delivery_id: delivery.id,
                        reminder_id: reminder.id,
                        rule_revision: delivery.rule_revision,
                        owner: reminder.owner,
                        scheduled_for,
                    };
                    if outcome == DeliveryOutcome::Missed {
                        result.missed.push(intent);
                    } else {
                        result.intents.push(intent);
                    }
                    result.changed.push(reminder.owner);
                    current.next_fire_at = next;
                    current.last_handled_at = Some(now);
                    if next.is_none() && current.schedule.kind() == "once" {
                        current.state = ReminderState::Finished;
                    }
                }
                crate::ports::ClaimOutcome::Ineligible => {
                    result.changed.push(reminder.owner);
                    break;
                }
                crate::ports::ClaimOutcome::AlreadyHandled | crate::ports::ClaimOutcome::Stale => {
                    break
                }
            }
        }
        Ok(())
    }

    /// 投递前串行复核：规则 revision/状态/owner 资格任一变化即抑制。
    pub fn recheck(&self, intents: Vec<ReminderIntent>) -> Result<ReminderRecheck, R::Error> {
        let mut result = ReminderRecheck::default();
        for intent in intents {
            let current = self.repository.reminder_by_id(intent.reminder_id)?;
            let active = current.is_some_and(|reminder| {
                reminder.state == ReminderState::Active && reminder.revision == intent.rule_revision
            });
            if active && self.repository.owner_eligible(intent.owner)? {
                result.valid.push(intent);
            } else {
                result.suppressed.push(intent.delivery_id);
            }
        }
        Ok(result)
    }

    /// 平台回调；只更新仍处于 claimed 的账本行。
    pub fn settle(
        &mut self,
        delivery_id: &str,
        outcome: DeliveryOutcome,
        now: DateTime<Utc>,
    ) -> Result<(), R::Error> {
        self.repository.finish_delivery(delivery_id, outcome, now)
    }

    /// 启动时收敛崩溃遗留的 claimed；再清理过期账本。
    pub fn recover(&mut self, now: DateTime<Utc>) -> Result<u64, R::Error> {
        let recovered = self.repository.recover_claimed(now)?;
        self.repository.cleanup_deliveries(now - LEDGER_RETENTION)?;
        Ok(recovered)
    }
}

fn next_fire(
    schedule: ReminderSchedule,
    now: DateTime<Utc>,
    local_now: NaiveDateTime,
    resolve: fn(NaiveDateTime) -> Option<DateTime<Utc>>,
) -> Option<DateTime<Utc>> {
    schedule.next_fire(now, local_now, resolve)
}

/// 取 `[window_start, now]` 内最多 daily 2 / weekly 1 / once 1 个代表 occurrence。
///
/// 不按历史游标逐日扫描；只从当前本地日期向前有限回溯，保证规则停跑多年时
/// 仍然只处理窗口内的少量代表。
fn window_occurrences(
    schedule: ReminderSchedule,
    now: DateTime<Utc>,
    local_now: NaiveDateTime,
    window_start: DateTime<Utc>,
    resolve: fn(NaiveDateTime) -> Option<DateTime<Utc>>,
) -> Vec<DateTime<Utc>> {
    let mut occurrences = match schedule {
        ReminderSchedule::Once { date, time } => resolve(date.and_time(time))
            .filter(|at| *at <= now && *at >= window_start)
            .into_iter()
            .collect::<Vec<_>>(),
        ReminderSchedule::Daily { time } => {
            latest_daily(time, now, local_now, window_start, resolve)
        }
        ReminderSchedule::Weekly { weekday, time } => {
            latest_weekly(weekday, time, now, local_now, window_start, resolve)
        }
    };
    occurrences.sort_unstable();
    occurrences.dedup();
    occurrences
}

fn latest_daily(
    time: chrono::NaiveTime,
    now: DateTime<Utc>,
    local_now: NaiveDateTime,
    window_start: DateTime<Utc>,
    resolve: fn(NaiveDateTime) -> Option<DateTime<Utc>>,
) -> Vec<DateTime<Utc>> {
    let mut date = local_now.date();
    let mut occurrences = Vec::with_capacity(DAILY_WINDOW_LIMIT);
    // 24h 窗口正常最多 2 个自然日；多留 2 天覆盖 DST 和边界。
    for _ in 0..4 {
        let Some(at) = resolve(date.and_time(time)) else {
            break;
        };
        if at <= now && at >= window_start {
            occurrences.push(at);
            if occurrences.len() >= DAILY_WINDOW_LIMIT {
                break;
            }
        }
        if at < window_start {
            break;
        }
        let Some(previous) = date.checked_sub_signed(chrono::Duration::days(1)) else {
            break;
        };
        date = previous;
    }
    occurrences
}

fn latest_weekly(
    weekday: chrono::Weekday,
    time: chrono::NaiveTime,
    now: DateTime<Utc>,
    local_now: NaiveDateTime,
    window_start: DateTime<Utc>,
    resolve: fn(NaiveDateTime) -> Option<DateTime<Utc>>,
) -> Vec<DateTime<Utc>> {
    let current = local_now.weekday().number_from_monday();
    let target = weekday.number_from_monday();
    let offset = i64::from((target + 7 - current) % 7);
    let Some(mut date) = local_now
        .date()
        .checked_sub_signed(chrono::Duration::days(offset))
    else {
        return Vec::new();
    };
    let mut occurrences = Vec::with_capacity(WEEKLY_WINDOW_LIMIT);
    // weekly 窗口最多 1 个；多查一周只用于处理 DST/边界偏移。
    for _ in 0..2 {
        let Some(at) = resolve(date.and_time(time)) else {
            return occurrences;
        };
        if at <= now && at >= window_start {
            occurrences.push(at);
            if occurrences.len() >= WEEKLY_WINDOW_LIMIT {
                return occurrences;
            }
        }
        if at < window_start {
            return occurrences;
        }
        let Some(previous) = date.checked_sub_signed(chrono::Duration::days(7)) else {
            return occurrences;
        };
        date = previous;
    }
    occurrences
}

fn reminder_result(reminder: Reminder) -> CommandResult {
    CommandResult {
        events: vec![AppEvent::RemindersChanged {
            owners: vec![reminder.owner],
        }],
        ..Default::default()
    }
}

#[cfg(test)]
mod tests;
