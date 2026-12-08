//! 独立 spike 的计划板操作；所有写入复用同一 DB 工作线程连接。

mod propagate;
mod summary;
mod write;

use fastnote_core::{DateTime, PlanId, Task, TaskId, Utc};
use rusqlite::params;

use crate::{PlanRecord, PlanStoreError, SqliteSettings, TaskStoreError};

/// 原型工作线程命令，未作为稳定领域接口发布。
#[derive(Clone, Debug)]
pub enum BoardCommand {
    /// 查询指定 Tab 和可选计划树。
    Load,
    /// 创建或编辑计划。
    SavePlan {
        id: Option<PlanId>,
        name: String,
        description: String,
        start: String,
        end: String,
    },
    /// 归档或恢复。
    Archive(PlanId, bool),
    /// 删除已归档计划。
    DeletePlan(PlanId),
    /// 创建任务或阶段。
    Add {
        plan: PlanId,
        parent: Option<TaskId>,
        title: String,
        /// 任务纯文本描述；阶段必须为空。
        description: String,
        /// 可选开始日期，空字符串表示未设置。
        start: String,
        /// 可选结束日期，空字符串表示未设置。
        end: String,
        stage: bool,
    },
    /// 在任意任务（含独立任务）下添加子任务；归属与状态跟随父任务（D-TASK-01）。
    AddChild { parent: TaskId, title: String },
    /// 修改节点标题。
    Rename(TaskId, String),
    /// 修改阶段的日期（仅日期，不带时分）。
    StageDates(TaskId, String, String, String),
    /// 载入某个计划的移动目标，None 表示独立任务。
    Targets(Option<PlanId>),
    /// 删除节点；阶段可选择保留其任务。
    Delete(TaskId, bool),
    /// 设置任务状态。
    Status(TaskId, i32),
    /// 移动整棵子树；before 表示插入到目标兄弟之前。
    Move {
        id: TaskId,
        plan: Option<PlanId>,
        parent: Option<TaskId>,
        before: Option<TaskId>,
        detach_dependencies: bool,
    },
    /// 保存展开状态。
    Expand(TaskId, bool),
}

/// 页面快照；只查询当前计划的任务树。
#[derive(Default)]
pub struct BoardSnapshot {
    /// 本次操作自动改变状态的上级任务数。
    pub auto_changed: usize,
    /// 当前 Tab 的计划。
    pub plans: Vec<PlanRecord>,
    /// 当前详情 ID。
    pub selected: Option<PlanId>,
    /// 当前计划树。
    pub tasks: Vec<Task>,
    /// 展开节点 ID。
    pub expanded: Vec<String>,
    /// 活跃计划，用于目标选择。
    pub active_plans: Vec<PlanRecord>,
    /// 按需载入的目标树。
    pub targets: Vec<Task>,
    /// 计划列表的轻量聚合，不为列表加载完整任务树。
    pub counts: std::collections::HashMap<PlanId, BoardCounts>,
    /// 本次归档在同一事务内暂停的提醒数量。
    pub reminders_paused: usize,
}

/// 计划的轻量统计。
#[derive(Default)]
pub struct BoardCounts {
    /// 最末级任务数。
    pub total: usize,
    /// 自身或祖先完成的最末级任务数。
    pub done: usize,
    /// 各自逾期的普通任务数。
    pub overdue: usize,
    /// 所有普通任务数（含子任务）。
    pub tasks: usize,
    /// 未完成的普通任务数。
    pub incomplete: usize,
}

/// 计划板错误；正文不得写入日志或直接用内部错误显示。
#[derive(Debug, thiserror::Error)]
pub enum BoardError {
    /// 写入已提交，但页面重查失败；不得重复提交原命令。
    #[error("Saved but refresh failed")]
    Committed {
        /// 写入后的详情位置。
        selected: Option<PlanId>,
        /// 原始查询错误。
        #[source]
        source: Box<BoardError>,
    },
    /// 移动后将跨计划的依赖数量，须确认后重试。
    #[error("Dependency confirmation required")]
    Dependencies(usize),
    /// 计划错误。
    #[error("Plan operation failed")]
    Plan(#[from] PlanStoreError),
    /// 任务错误。
    #[error("Task operation failed")]
    Task(#[from] TaskStoreError),
    /// 可向用户显示的校验提示。
    #[error("{0}")]
    Validation(&'static str),
}

impl From<rusqlite::Error> for BoardError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Task(value.into())
    }
}

pub(crate) fn tree(store: &SqliteSettings, plan: Option<PlanId>) -> Result<Vec<Task>, BoardError> {
    tree_connection(&store.connection, plan)
}

pub(crate) fn tree_connection(
    connection: &rusqlite::Connection,
    plan: Option<PlanId>,
) -> Result<Vec<Task>, BoardError> {
    let sql = format!("SELECT {} FROM tasks t LEFT JOIN plans p ON p.id=t.plan_id WHERE t.plan_id IS ?1 ORDER BY t.sort_order,t.id", crate::tasks::read::columns(true));
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map([plan.map(|id| id.to_string())], crate::tasks::read::decode)?;
    Ok(rows
        .map(|r| r.map(|(task, _)| task))
        .collect::<Result<_, _>>()?)
}

impl SqliteSettings {
    /// 在 DB 工作线程执行一次原型操作并返回当前页面快照。
    pub fn board_execute(
        &mut self,
        command: BoardCommand,
        archived: bool,
        selected: Option<PlanId>,
        now: DateTime<Utc>,
    ) -> Result<BoardSnapshot, BoardError> {
        self.board_execute_at(command, archived, selected, now, now.naive_utc())
    }

    /// 使用调用方提供的设备本地时间计算逾期聚合。
    pub fn board_execute_at(
        &mut self,
        command: BoardCommand,
        archived: bool,
        mut selected: Option<PlanId>,
        now: DateTime<Utc>,
        local: fastnote_core::NaiveDateTime,
    ) -> Result<BoardSnapshot, BoardError> {
        let changed = !matches!(&command, BoardCommand::Load | BoardCommand::Targets(_));
        let mut targets = Vec::new();
        let mut auto_changed = 0;
        let mut reminders_paused = 0;
        match command {
            BoardCommand::Targets(plan) => {
                targets = tree(self, plan)?;
            }
            BoardCommand::StageDates(id, title, start, end) => {
                write::execute(self, BoardCommand::StageDates(id, title, start, end), now)?;
            }
            BoardCommand::Load => {}
            BoardCommand::SavePlan {
                id,
                name,
                description,
                start,
                end,
            } => {
                let start = fastnote_core::parse_task_date(&start)
                    .map_err(|_| BoardError::Validation("开始日期无效"))?;
                let end = fastnote_core::parse_task_date(&end)
                    .map_err(|_| BoardError::Validation("结束日期无效"))?;
                if let Some(id) = id {
                    self.update_plan(id, &name, &description, start, end, now)?;
                } else {
                    let id: PlanId = uuid::Uuid::now_v7()
                        .to_string()
                        .parse()
                        .map_err(|_| BoardError::Validation("无法生成计划编号"))?;
                    self.create_plan(id, &name, &description, start, end, now)?;
                    selected = Some(id);
                }
            }
            BoardCommand::Archive(id, value) => {
                reminders_paused = self.set_plan_archived(id, value, now)?;
                selected = None;
            }
            BoardCommand::DeletePlan(id) => {
                self.delete_archived_plan(id)?;
                selected = None;
            }
            BoardCommand::Expand(id, expanded) => {
                let tx = self
                    .connection
                    .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
                crate::database::check_write_version(&tx).map_err(TaskStoreError::from)?;
                tx.execute("INSERT INTO app_settings(key,value,updated_at) VALUES(?1,?2,?3) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at", params![format!("spike.board.expanded.{id}"), if expanded { "true" } else { "false" }, now.to_rfc3339()])?;
                crate::revision::bump(&tx).map_err(TaskStoreError::from)?;
                tx.commit()?;
            }
            command => {
                auto_changed = write::execute(self, command, now)?;
            }
        }
        let snapshot = (|| {
            let plans = self.list_plans(archived)?;
            let counts = summary::counts(&self.connection, &plans, local)?;
            let selected = selected.filter(|id| plans.iter().any(|p| p.id == *id));
            let tasks = if let Some(id) = selected {
                tree(self, Some(id))?
            } else {
                Vec::new()
            };
            let mut expanded = Vec::new();
            for task in &tasks {
                let value: Option<String> = self
                    .connection
                    .query_row(
                        "SELECT value FROM app_settings WHERE key=?1",
                        [format!("spike.board.expanded.{}", task.id)],
                        |r| r.get(0),
                    )
                    .optional()?;
                if value.as_deref() == Some("true") {
                    expanded.push(task.id.to_string());
                }
            }
            Ok(BoardSnapshot {
                auto_changed,
                plans,
                selected,
                tasks,
                expanded,
                active_plans: self.list_plans(false)?,
                targets,
                counts,
                reminders_paused,
            })
        })();
        if changed {
            snapshot.map_err(|source| BoardError::Committed {
                selected,
                source: Box::new(source),
            })
        } else {
            snapshot
        }
    }
}

use rusqlite::OptionalExtension;
