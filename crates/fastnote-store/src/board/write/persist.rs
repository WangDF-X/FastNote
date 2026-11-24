use std::collections::{HashMap, HashSet};

use fastnote_core::{DateTime, Task, TaskId, TaskKind, TaskStatus, Utc};
use rusqlite::{params, TransactionBehavior};

use crate::{board::BoardError, SqliteSettings};

use super::{descendants, error};

pub(super) fn save(
    store: &mut SqliteSettings,
    tasks: &mut [Task],
    original: &[Task],
    deleted: &HashSet<TaskId>,
    moved_ids: &HashSet<TaskId>,
    detach: bool,
    now: DateTime<Utc>,
) -> Result<(), BoardError> {
    let tx = store
        .connection
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    crate::database::check_write_version(&tx).map_err(crate::TaskStoreError::from)?;
    // 事务中重新验证完整快照，防止外部写入后覆盖内容或复活已删除节点。
    let mut reloaded = crate::board::tree_connection(&tx, None)?;
    let plans: Vec<String> = {
        let mut s = tx.prepare("SELECT id FROM plans WHERE status='active'")?;
        let rows = s.query_map([], |r| r.get(0))?;
        rows.collect::<Result<_, _>>()?
    };
    for plan in plans {
        reloaded.extend(crate::board::tree_connection(
            &tx,
            Some(plan.parse().map_err(|_| error("计划编号无效"))?),
        )?);
    }
    if reloaded.len() != original.len() || reloaded.iter().any(|t| !original.contains(t)) {
        return Err(error("数据已变化，请刷新后重试"));
    }
    for task in tasks.iter() {
        if original
            .iter()
            .any(|old| old.id == task.id && old.parent_id.is_some_and(|p| deleted.contains(&p)))
        {
            tx.execute(
                "UPDATE tasks SET parent_id=?2 WHERE id=?1",
                params![task.id.to_string(), task.parent_id.map(|p| p.to_string())],
            )?;
        }
    }
    for id in deleted {
        tx.execute(
            "DELETE FROM app_settings WHERE key=?1",
            [format!("spike.board.expanded.{id}")],
        )?;
        tx.execute("DELETE FROM tasks WHERE id=?1", [id.to_string()])?;
    }
    for plan in original
        .iter()
        .filter(|t| deleted.contains(&t.id))
        .filter_map(|t| t.plan_id)
    {
        tx.execute(
            "UPDATE plans SET updated_at=?2 WHERE id=?1",
            params![plan.to_string(), now.to_rfc3339()],
        )?;
    }
    let mut original_groups: HashMap<_, Vec<_>> = HashMap::new();
    let mut new_groups: HashMap<_, Vec<_>> = HashMap::new();
    for task in original {
        original_groups
            .entry((task.plan_id, task.parent_id))
            .or_default()
            .push(task.id);
    }
    for task in tasks.iter() {
        new_groups
            .entry((task.plan_id, task.parent_id))
            .or_default()
            .push(task.id);
    }
    let mut orders = HashMap::new();
    for task in tasks.iter_mut() {
        let index = orders
            .entry((task.plan_id, task.parent_id))
            .or_insert(0usize);
        *index += 1;
        let order = i64::try_from(*index)
            .map_err(|_| error("任务过多"))?
            .checked_mul(1024)
            .ok_or_else(|| error("任务过多"))?;
        let group = (task.plan_id, task.parent_id);
        if original_groups.get(&group) != new_groups.get(&group) && task.sort_order != order {
            task.sort_order = order;
            task.updated_at = now;
        }
        task.validate().map_err(|_| error("任务数据无效"))?;
        let old = original.iter().find(|t| t.id == task.id);
        if old == Some(task) {
            continue;
        }
        tx.execute("INSERT INTO tasks(id,plan_id,parent_id,kind,title,description,status,priority,start_date,due_date,completed_at,status_changed_at,sort_order,created_at,updated_at,start_time,due_time) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17) ON CONFLICT(id) DO UPDATE SET plan_id=excluded.plan_id,parent_id=excluded.parent_id,title=excluded.title,description=excluded.description,status=excluded.status,priority=excluded.priority,start_date=excluded.start_date,due_date=excluded.due_date,completed_at=excluded.completed_at,status_changed_at=excluded.status_changed_at,sort_order=excluded.sort_order,updated_at=excluded.updated_at", params![task.id.to_string(),task.plan_id.map(|v| v.to_string()),task.parent_id.map(|v| v.to_string()),if task.kind==TaskKind::Stage {"stage"} else {"task"},task.title,task.description,task.status.map(TaskStatus::as_str),task.priority as i32,task.start_date.map(|v| v.to_string()),task.due_date.map(|v| v.to_string()),task.completed_at.map(|v| v.to_rfc3339()),task.status_changed_at.to_rfc3339(),task.sort_order,task.created_at.to_rfc3339(),task.updated_at.to_rfc3339(),task.start_time.map(|v| v.format("%H:%M").to_string()),task.due_time.map(|v| v.format("%H:%M").to_string())])?;
        if task.status == Some(TaskStatus::Done)
            && old.is_none_or(|t| t.status != Some(TaskStatus::Done))
        {
            tx.execute("UPDATE reminders SET state='paused',next_fire_at=NULL,revision=revision+1,updated_at=?2 WHERE task_id=?1 AND state='active'",params![task.id.to_string(),now.to_rfc3339()])?;
        }
        for plan in [task.plan_id, old.and_then(|t| t.plan_id)]
            .into_iter()
            .flatten()
        {
            tx.execute(
                "UPDATE plans SET updated_at=?2 WHERE id=?1",
                params![plan.to_string(), now.to_rfc3339()],
            )?;
        }
    }
    let edges: Vec<(String, String)> = {
        let mut s = tx.prepare("SELECT task_id,depends_on_task_id FROM task_dependencies")?;
        let rows = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    let mut conflicts = Vec::new();
    for (a, b) in edges {
        let a_id: TaskId = a.parse().map_err(|_| error("依赖数据无效"))?;
        let b_id: TaskId = b.parse().map_err(|_| error("依赖数据无效"))?;
        if !moved_ids.contains(&a_id) && !moved_ids.contains(&b_id) {
            continue;
        }
        let (Some(a_task), Some(b_task)) = (
            tasks.iter().find(|t| t.id == a_id),
            tasks.iter().find(|t| t.id == b_id),
        ) else {
            continue;
        };
        if a_task.plan_id.is_none() || a_task.plan_id != b_task.plan_id {
            conflicts.push((a, b));
        } else if descendants(tasks, a_id).contains(&b_id)
            || descendants(tasks, b_id).contains(&a_id)
        {
            return Err(error("移动会让依赖两端变成父子任务，请先解除相关依赖"));
        }
    }
    if !conflicts.is_empty() && !detach {
        return Err(BoardError::Dependencies(conflicts.len()));
    }
    for (a, b) in conflicts {
        tx.execute(
            "DELETE FROM task_dependencies WHERE task_id=?1 AND depends_on_task_id=?2",
            params![a, b],
        )?;
    }
    for task in tasks
        .iter()
        .filter(|t| moved_ids.contains(&t.id) || !original.iter().any(|old| old.id == t.id))
    {
        if let Some(parent) = task.parent_id {
            tx.execute("INSERT INTO app_settings(key,value,updated_at) VALUES(?1,'true',?2) ON CONFLICT(key) DO UPDATE SET value='true',updated_at=excluded.updated_at",params![format!("spike.board.expanded.{parent}"),now.to_rfc3339()])?;
        }
    }
    crate::revision::bump(&tx).map_err(crate::TaskStoreError::from)?;
    tx.commit()?;
    Ok(())
}
