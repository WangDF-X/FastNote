//! REM-01 §4.2/§5.2：提醒仓储端口。所有方法在 DB worker 内执行，
//! 写操作必须使用单写事务；平台投递不得在事务中等待。

use crate::{
    DateTime, Reminder, ReminderDelivery, ReminderError, ReminderFeedEntry, ReminderId,
    ReminderOwner, Utc,
};

/// 调度领取结果。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ClaimOutcome {
    /// 已在事务内领取并推进游标；应用层可提交即时通知。
    Claimed(ReminderDelivery),
    /// 唯一键已存在，本次 occurrence 不再领取。
    AlreadyHandled,
    /// owner 当前不允许提醒；仓储已尽力暂停规则。
    Ineligible,
    /// 规则被修改/暂停/删除或游标已前进。
    Stale,
}

/// 提醒规则与投递账本的持久化端口。
pub trait ReminderRepository {
    /// 模块错误保留领域码或原始存储错误链。
    type Error: From<ReminderError>;

    /// 按 owner 读取唯一规则。
    fn reminder_for(&self, owner: ReminderOwner) -> Result<Option<Reminder>, Self::Error>;
    /// 按 ID 读取规则，供暂停/恢复/删除。
    fn reminder_by_id(&self, id: ReminderId) -> Result<Option<Reminder>, Self::Error>;
    /// 任务必须是普通、未完成且计划未归档的任务；小记存在即可。
    fn owner_eligible(&self, owner: ReminderOwner) -> Result<bool, Self::Error>;
    /// 原子创建或按 ID 替换；owner 唯一索引冲突视为领域冲突。
    fn upsert_reminder(&mut self, reminder: &Reminder) -> Result<(), Self::Error>;
    /// 乐观更新状态/游标；expected_revision 不匹配返回 false。
    fn save_reminder_state(
        &mut self,
        reminder: &Reminder,
        expected_revision: i64,
    ) -> Result<bool, Self::Error>;
    /// 删除规则及级联账本；返回是否真实删除。
    fn delete_reminder(&mut self, id: ReminderId) -> Result<bool, Self::Error>;
    /// 索引读取 active 且到期的最多 `limit` 条。
    fn due_reminders(&self, now: DateTime<Utc>, limit: usize)
        -> Result<Vec<Reminder>, Self::Error>;

    /// 最近一个 active 游标，供应用层设置计时器。
    fn next_fire_at(&self) -> Result<Option<DateTime<Utc>>, Self::Error> {
        Ok(self
            .due_reminders(DateTime::<Utc>::MAX_UTC, usize::MAX)?
            .into_iter()
            .filter_map(|reminder| reminder.next_fire_at)
            .min())
    }
    /// 单条事务领取：复核 revision/owner/唯一键，记录账本并推进游标。
    fn claim_delivery(
        &mut self,
        reminder: &Reminder,
        scheduled_for: DateTime<Utc>,
        next_fire_at: Option<DateTime<Utc>>,
        outcome: crate::DeliveryOutcome,
        now: DateTime<Utc>,
    ) -> Result<ClaimOutcome, Self::Error>;
    /// 平台回调落库；只更新仍为 claimed 的记录。
    fn finish_delivery(
        &mut self,
        delivery_id: &str,
        outcome: crate::DeliveryOutcome,
        now: DateTime<Utc>,
    ) -> Result<(), Self::Error>;
    /// 启动时把崩溃遗留的 claimed 视为不确定失败，不自动重投。
    fn recover_claimed(&mut self, now: DateTime<Utc>) -> Result<u64, Self::Error>;
    /// 应用内到时/错过列表；按计划时刻倒序。
    fn recent_feed(
        &self,
        since: DateTime<Utc>,
        limit: usize,
    ) -> Result<Vec<ReminderFeedEntry>, Self::Error>;
    /// 清理 90 天前账本，但保留每个 revision 最近一个已处理 occurrence。
    fn cleanup_deliveries(&mut self, before: DateTime<Utc>) -> Result<u64, Self::Error>;
}
