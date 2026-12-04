use std::path::Path;

use fastnote_core::data::RestoredReminderSchedule;
use fastnote_core::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, TaskClock, Utc};
use rusqlite::{params, Connection, OpenFlags, TransactionBehavior};
use tempfile::TempPath;

use super::{DataError, DataErrorCode, DataTaskControl};
use crate::{SqliteSettings, StoreError};

impl SqliteSettings {
    /// REM-01 §9：恢复子进程开库后按实际启动时刻重新建基线，复用唯一写连接。
    pub fn reset_restored_reminders(
        &mut self,
        clock: &impl TaskClock,
        resolve: impl Fn(NaiveDateTime) -> Option<DateTime<Utc>>,
    ) -> Result<(), StoreError> {
        let now = clock.now();
        reset(
            &mut self.connection,
            now,
            clock.local_datetime(now),
            resolve,
            &mut DataTaskControl::silent(),
            true,
        )
        .map_err(DataError::into_storage)
    }
}

/// 重建受控恢复输出的提醒基线；失败/取消时清理输出并保留清理失败的路径。
pub fn prepare_restore_baseline(
    target: TempPath,
    now: DateTime<Utc>,
    local_now: NaiveDateTime,
    resolve: impl Fn(NaiveDateTime) -> Option<DateTime<Utc>>,
    control: &mut DataTaskControl,
) -> Result<TempPath, DataError> {
    match reset_reminder_baseline(&target, now, local_now, resolve, control) {
        Ok(()) => Ok(target),
        Err(error) => Err(super::files::cleanup(target, error)),
    }
}

/// REM-01 §9：在受控临时库中失效旧游标，保留投递审计并禁止恢复历史重放。
pub fn reset_reminder_baseline(
    path: &Path,
    now: DateTime<Utc>,
    local_now: NaiveDateTime,
    resolve: impl Fn(NaiveDateTime) -> Option<DateTime<Utc>>,
    control: &mut DataTaskControl,
) -> Result<(), DataError> {
    super::paths::validate_local_path(path)?;
    let mut connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    reset(&mut connection, now, local_now, resolve, control, false)?;
    connection
        .close()
        .map_err(|(_, error)| DataError::from(error))?;
    Ok(())
}

fn reset(
    connection: &mut Connection,
    now: DateTime<Utc>,
    local_now: NaiveDateTime,
    resolve: impl Fn(NaiveDateTime) -> Option<DateTime<Utc>>,
    control: &mut DataTaskControl,
    bump_revision: bool,
) -> Result<(), DataError> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    crate::database::check_write_version(&tx)?;
    let mut written = false;
    {
        let mut statement = tx.prepare("SELECT id,schedule_kind,local_date,local_time,weekday,state,task_id FROM reminders ORDER BY id")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            control.check()?;
            let id: String = row.get(0)?;
            let kind: String = row.get(1)?;
            let date: Option<String> = row.get(2)?;
            let time: String = row.get(3)?;
            let weekday: Option<u32> = row.get(4)?;
            let state: String = row.get(5)?;
            let task: Option<String> = row.get(6)?;
            if state != "active" {
                continue;
            }
            let invalid = || DataError::new(DataErrorCode::BackupCorrupt);
            let time = NaiveTime::parse_from_str(&time, "%H:%M")
                .ok()
                .filter(|parsed| parsed.format("%H:%M").to_string() == time)
                .ok_or_else(invalid)?;
            let schedule = match kind.as_str() {
                "once" => RestoredReminderSchedule::Once(
                    NaiveDate::parse_from_str(date.as_deref().ok_or_else(invalid)?, "%Y-%m-%d")
                        .map_err(|_| invalid())?,
                    time,
                ),
                "daily" => RestoredReminderSchedule::Daily(time),
                "weekly" => RestoredReminderSchedule::Weekly(
                    weekday
                        .filter(|day| (1..=7).contains(day))
                        .ok_or_else(invalid)?,
                    time,
                ),
                _ => return Err(invalid()),
            };
            let allowed = if let Some(task) = task {
                tx.query_row("SELECT t.kind='task' AND t.status<>'done' AND COALESCE(p.status='active',1) FROM tasks t LEFT JOIN plans p ON p.id=t.plan_id WHERE t.id=?1", [task], |row| row.get::<_, bool>(0))?
            } else {
                true
            };
            let next = allowed
                .then(|| schedule.future_fire(now, local_now, &resolve))
                .flatten();
            let new_state = if !allowed {
                "paused"
            } else if next.is_none() && kind == "once" {
                "finished"
            } else if next.is_some() {
                "active"
            } else {
                return Err(invalid());
            };
            written |= tx.execute("UPDATE reminders SET state=?2,next_fire_at=?3,last_handled_at=?4,revision=revision+?5 WHERE id=?1", params![id, new_state, next.map(|at| at.to_rfc3339()), now.to_rfc3339(), i64::from(!allowed)])? > 0;
        }
    }
    control.check()?;
    if written && bump_revision {
        crate::revision::bump(&tx)?;
    }
    crate::database::check_integrity(&tx, !bump_revision)?;
    tx.commit()?;
    Ok(())
}
