use crate::{DateTime, NaiveDate, ReminderId, TaskId, TaskPatch, TaskStatus, UpsertReminder, Utc};

/// 首个业务里程碑的显式任务命令；由应用门面投递到唯一 DB worker。
#[derive(Clone, Debug)]
pub enum Command {
    /// 快速创建独立任务，ID 在应用层生成。
    CreateTask { id: TaskId, title: String },
    /// 从日历创建独立任务，选中日作为开始日期，不设置到期日期。
    CreateCalendarTask {
        id: TaskId,
        title: String,
        date: NaiveDate,
    },
    /// 标题/描述/日期/优先级的原子补丁。
    UpdateTask {
        id: TaskId,
        patch: TaskPatch,
        expected_updated_at: DateTime<Utc>,
    },
    /// 三态转换；confirmed 仅来自明确的警告确认。
    SetTaskStatus {
        id: TaskId,
        status: TaskStatus,
        confirmed: bool,
    },
    /// 删除任务或已明确确认的子树。
    DeleteTask { id: TaskId, cascade: bool },
    /// 原子创建/替换并激活提醒；owner 不可提醒时拒绝。
    UpsertReminder {
        /// 应用层生成或沿用已有规则 ID。
        id: ReminderId,
        /// owner 与重复规则。
        input: UpsertReminder,
    },
    /// active→paused，幂等。
    PauseReminder(ReminderId),
    /// paused→active，重新计算严格未来。
    ResumeReminder(ReminderId),
    /// 删除规则及账本，owner 不变。
    DeleteReminder(ReminderId),
    /// 内部调度命令；不供 UI 或外部调用。
    DispatchDueReminders {
        /// 本轮采样时刻。
        now: DateTime<Utc>,
    },
}
