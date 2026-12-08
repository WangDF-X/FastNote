//! REM-01 §4.1/§5.2：提醒规则与投递账本 SQLite 实现。

mod error;
mod read;
mod write;

use fastnote_core::{
    DateTime, Reminder, ReminderFeedEntry, ReminderId, ReminderOwner, ReminderRepository, Utc,
};

use crate::SqliteSettings;

pub use error::ReminderStoreError;

impl SqliteSettings {
    /// REM-01 §5.1：设备换时区/时钟跳变后，按同一本地墙上时间修正未来游标。
    ///
    /// 已到期项不在此处推进，必须先经调度领取，避免跳过补发。
    pub fn reschedule_reminders(
        &mut self,
        now: DateTime<Utc>,
        local_now: fastnote_core::NaiveDateTime,
        resolve: impl Fn(fastnote_core::NaiveDateTime) -> Option<DateTime<Utc>>,
    ) -> Result<u64, ReminderStoreError> {
        write::reschedule(&mut self.connection, now, local_now, resolve)
    }
}

impl ReminderRepository for SqliteSettings {
    type Error = ReminderStoreError;

    fn reminder_for(&self, owner: ReminderOwner) -> Result<Option<Reminder>, Self::Error> {
        read::for_owner(&self.connection, owner)
    }

    fn reminder_by_id(&self, id: ReminderId) -> Result<Option<Reminder>, Self::Error> {
        read::by_id(&self.connection, id)
    }

    fn owner_eligible(&self, owner: ReminderOwner) -> Result<bool, Self::Error> {
        read::eligible(&self.connection, owner)
    }

    fn upsert_reminder(&mut self, reminder: &Reminder) -> Result<(), Self::Error> {
        write::upsert(&mut self.connection, reminder)
    }

    fn save_reminder_state(
        &mut self,
        reminder: &Reminder,
        expected_revision: i64,
    ) -> Result<bool, Self::Error> {
        write::save_state(&mut self.connection, reminder, expected_revision)
    }

    fn delete_reminder(&mut self, id: ReminderId) -> Result<bool, Self::Error> {
        write::delete(&mut self.connection, id)
    }

    fn due_reminders(
        &self,
        now: DateTime<Utc>,
        limit: usize,
    ) -> Result<Vec<Reminder>, Self::Error> {
        read::due(&self.connection, now, limit)
    }

    fn next_fire_at(&self) -> Result<Option<DateTime<Utc>>, Self::Error> {
        read::next_fire_at(&self.connection)
    }

    fn claim_delivery(
        &mut self,
        reminder: &Reminder,
        scheduled_for: DateTime<Utc>,
        next_fire_at: Option<DateTime<Utc>>,
        outcome: fastnote_core::DeliveryOutcome,
        now: DateTime<Utc>,
    ) -> Result<fastnote_core::ClaimOutcome, Self::Error> {
        write::claim(
            &mut self.connection,
            reminder,
            scheduled_for,
            next_fire_at,
            outcome,
            now,
        )
    }

    fn finish_delivery(
        &mut self,
        delivery_id: &str,
        outcome: fastnote_core::DeliveryOutcome,
        now: DateTime<Utc>,
    ) -> Result<(), Self::Error> {
        write::finish(&mut self.connection, delivery_id, outcome, now)
    }

    fn recover_claimed(&mut self, now: DateTime<Utc>) -> Result<u64, Self::Error> {
        write::recover_claimed(&mut self.connection, now)
    }

    fn recent_feed(
        &self,
        since: DateTime<Utc>,
        limit: usize,
    ) -> Result<Vec<ReminderFeedEntry>, Self::Error> {
        read::feed(&self.connection, since, limit)
    }

    fn cleanup_deliveries(&mut self, before: DateTime<Utc>) -> Result<u64, Self::Error> {
        write::cleanup(&mut self.connection, before)
    }
}
