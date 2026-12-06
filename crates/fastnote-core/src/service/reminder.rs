//! REM-01 §4.2/§5：提醒规则服务与运行期调度领取。
//!
//! 服务不读取系统时钟；本地墙上时间由注入的 `TaskClock` 和解析器提供。

use chrono::NaiveDateTime;

use crate::{
    AppEvent, CommandResult, DateTime, DeliveryOutcome, QueryResult, Reminder, ReminderError,
    ReminderId, ReminderOwner, ReminderRepository, ReminderSchedule, ReminderState, TaskClock,
    UpsertReminder, Utc,
};

/// 最近 24 小时补发窗口；更早 occurrence 只记 missed。
pub const MISSED_WINDOW: chrono::Duration = chrono::Duration::hours(24);
/// 单批领取上限，避免 UI 写入饥饿。
pub const DISPATCH_BATCH_LIMIT: usize = 200;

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
    /// 任务或小记。
    pub owner: ReminderOwner,
    /// 计划时刻。
    pub scheduled_for: DateTime<Utc>,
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
    pub fn dispatch_due(&mut self, now: DateTime<Utc>) -> Result<DispatchResult, R::Error> {
        let due = self.repository.due_reminders(now, DISPATCH_BATCH_LIMIT)?;
        let local_now = self.clock.local_datetime(now);
        let window_start = now - MISSED_WINDOW;
        let mut result = DispatchResult::default();
        for reminder in due {
            let Some(scheduled_for) = reminder.next_fire_at else {
                continue;
            };
            let missed = scheduled_for < window_start;
            let next = next_fire(reminder.schedule, now, local_now, self.resolve);
            if !missed && next.is_none() && reminder.schedule.kind() != "once" {
                // 解析器暂时无法给出未来时刻：不领取，保留游标等待下一次校验。
                continue;
            }
            let outcome = if missed {
                DeliveryOutcome::Missed
            } else {
                DeliveryOutcome::Claimed
            };
            match self
                .repository
                .claim_delivery(&reminder, scheduled_for, next, outcome, now)?
            {
                crate::ports::ClaimOutcome::Claimed(delivery) => {
                    let intent = ReminderIntent {
                        delivery_id: delivery.id,
                        reminder_id: reminder.id,
                        owner: reminder.owner,
                        scheduled_for,
                    };
                    if missed {
                        result.missed.push(intent);
                    } else {
                        result.intents.push(intent);
                    }
                    result.changed.push(reminder.owner);
                }
                crate::ports::ClaimOutcome::Ineligible => {
                    result.changed.push(reminder.owner);
                }
                crate::ports::ClaimOutcome::AlreadyHandled | crate::ports::ClaimOutcome::Stale => {}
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
