//! 提醒命令/查询的 DB worker 入口；平台调度由 desktop 层持有。

use std::path::Path;

use fastnote_core::{
    Command, CommandResult, DateTime, DispatchResult, Query, QueryResult, ReminderService,
    TaskClock, TaskError, Utc,
};
use fastnote_store::{ReminderStoreError, SqliteSettings, TaskStoreError};

use crate::clock::{resolve_local, SystemClock};

fn unavailable() -> TaskStoreError {
    fastnote_store::StoreError::from(std::io::Error::new(
        std::io::ErrorKind::NotConnected,
        "database worker unavailable",
    ))
    .into()
}

/// 执行提醒规则命令；DispatchDueReminders 由调度专用入口处理。
pub(crate) fn execute(
    store: Option<&mut SqliteSettings>,
    command: Command,
) -> Result<CommandResult, TaskStoreError> {
    let store = store.ok_or_else(unavailable)?;
    let mut service = ReminderService::new(store, SystemClock, resolve_local);
    match command {
        Command::UpsertReminder { id, input } => service.upsert(id, input).map_err(reminder),
        Command::PauseReminder(id) => service.pause(id).map_err(reminder),
        Command::ResumeReminder(id) => service.resume(id).map_err(reminder),
        Command::DeleteReminder(id) => service.delete(id).map_err(reminder),
        _ => Err(TaskError::Conflict.into()),
    }
}

/// 读取单个 owner 规则或应用内到时/错过列表。
pub(crate) fn query(
    store: Option<&mut SqliteSettings>,
    query: Query,
) -> Result<QueryResult, TaskStoreError> {
    let store = store.ok_or_else(unavailable)?;
    let service = ReminderService::new(store, SystemClock, resolve_local);
    match query {
        Query::ReminderFor { owner } => service.for_owner(owner).map_err(reminder),
        Query::ReminderFeed => service.feed().map_err(reminder),
        _ => Err(TaskError::Conflict.into()),
    }
}

/// 内部调度领取；调用方负责在事务外提交平台通知。
pub(crate) fn dispatch(
    store: Option<&mut SqliteSettings>,
    now: DateTime<Utc>,
) -> Result<DispatchResult, TaskStoreError> {
    let store = store.ok_or_else(unavailable)?;
    let mut service = ReminderService::new(store, SystemClock, resolve_local);
    service.dispatch_due(now).map_err(reminder)
}

/// 时钟/时区变化后修正未来缓存游标。
pub(crate) fn reschedule(
    store: Option<&mut SqliteSettings>,
    now: DateTime<Utc>,
) -> Result<u64, TaskStoreError> {
    let store = store.ok_or_else(unavailable)?;
    let local = SystemClock.local_datetime(now);
    store
        .reschedule_reminders(now, local, resolve_local)
        .map_err(TaskStoreError::from)
}

/// 启动时收敛遗留 claimed 并清理旧账本。
pub(crate) fn recover(
    store: Option<&mut SqliteSettings>,
    now: DateTime<Utc>,
) -> Result<u64, TaskStoreError> {
    let store = store.ok_or_else(unavailable)?;
    let mut service = ReminderService::new(store, SystemClock, resolve_local);
    service.recover(now).map_err(reminder)
}

/// 最近一个 active 游标；用于设置下一个计时器。
pub(crate) fn next_due(
    store: Option<&mut SqliteSettings>,
) -> Result<Option<DateTime<Utc>>, TaskStoreError> {
    let store = store.ok_or_else(unavailable)?;
    let service = ReminderService::new(store, SystemClock, resolve_local);
    service.next_due().map_err(reminder)
}

/// 投递前串行复核；由 DB worker 在唯一写连接上执行。
pub(crate) fn recheck(
    store: Option<&mut SqliteSettings>,
    intents: Vec<fastnote_core::ReminderIntent>,
) -> Result<fastnote_core::ReminderRecheck, TaskStoreError> {
    let store = store.ok_or_else(unavailable)?;
    let service = ReminderService::new(store, SystemClock, resolve_local);
    service.recheck(intents).map_err(reminder)
}

/// 平台回调落库。
pub(crate) fn settle(
    store: Option<&mut SqliteSettings>,
    delivery_id: &str,
    outcome: fastnote_core::DeliveryOutcome,
    now: DateTime<Utc>,
) -> Result<(), TaskStoreError> {
    let store = store.ok_or_else(unavailable)?;
    let mut service = ReminderService::new(store, SystemClock, resolve_local);
    service.settle(delivery_id, outcome, now).map_err(reminder)
}

fn reminder(error: ReminderStoreError) -> TaskStoreError {
    TaskStoreError::from(error)
}

/// 诊断只记录稳定错误码，不写标题/正文。
pub(crate) fn diagnose(path: Option<&Path>, phase: &'static str, error: &TaskStoreError) {
    if let Some(error) = error.storage_error() {
        crate::logging::storage_error(path, phase, error);
    } else if let Some(error) = error.reminder_domain_error() {
        tracing::debug!(phase, error_code = %error, "reminder validation failed");
    }
}
