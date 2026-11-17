use std::collections::{HashMap, HashSet};

use fastnote_core::{DateTime, Task, TaskId, TaskKind, TaskStatus, Utc};
use rusqlite::{params, TransactionBehavior};

use super::{tree, BoardCommand, BoardError};
use crate::SqliteSettings;

fn error(message: &'static str) -> BoardError {
    BoardError::Validation(message)
}

pub(super) fn depth(tasks: &[Task], id: TaskId) -> Result<usize, BoardError> {
    let mut current = Some(id);
    let mut seen = HashSet::new();
    while let Some(id) = current {
        if !seen.insert(id) {
            return Err(error("不能将任务移到自身或子任务下"));
        }
        current = tasks
            .iter()
            .find(|t| t.id == id)
            .ok_or_else(|| error("目标任务不存在"))?
            .parent_id;
    }
    Ok(seen.len())
}

/// 任务层级只按任务祖先计数，阶段不占层（D-TASK-01）：第一层为父任务，第二层为子任务。
pub(super) fn task_depth(tasks: &[Task], id: TaskId) -> Result<usize, BoardError> {
    let mut current = Some(id);
    let mut seen = HashSet::new();
    let mut count = 0;
    while let Some(id) = current {
        if !seen.insert(id) {
            return Err(error("不能将任务移到自身或子任务下"));
        }
        let node = tasks
            .iter()
            .find(|t| t.id == id)
            .ok_or_else(|| error("目标任务不存在"))?;
        if node.kind == TaskKind::Task {
            count += 1;
        }
        current = node.parent_id;
    }
    Ok(count)
}

fn descendants(tasks: &[Task], root: TaskId) -> HashSet<TaskId> {
    let mut ids = HashSet::from([root]);
    loop {
        let before = ids.len();
        for task in tasks {
            if task.parent_id.is_some_and(|p| ids.contains(&p)) {
                ids.insert(task.id);
            }
        }
        if before == ids.len() {
            return ids;
        }
    }
}

pub(super) fn execute(
    store: &mut SqliteSettings,
    command: BoardCommand,
    now: DateTime<Utc>,
) -> Result<usize, BoardError> {
    let mut tasks = tree(store, None)?;
    for plan in store.list_plans(false)? {
        tasks.extend(tree(store, Some(plan.id))?);
    }
    // 归档树不进入可编辑快照，防止修改只读计划。
    let original = tasks.clone();
    let mut deleted = HashSet::new();
    let mut affected = Vec::new();
    // 其未完成子任务需要跟随其状态的任务（D-TASK-01）。
    let mut follow_roots = Vec::new();
    let mut detach = false;
    let mut moved_ids = HashSet::new();
    match command {
        BoardCommand::Add {
            plan,
            parent,
            title,
            description,
            start,
            end,
            stage,
        } => {
            if !store.list_plans(false)?.iter().any(|p| p.id == plan) {
                return Err(error("计划不存在或已归档"));
            }
            if title.trim().chars().count() > if stage { 50 } else { 200 } {
                return Err(error("名称过长"));
            }
            if stage && parent.is_some() {
                return Err(error("阶段只能位于计划根"));
            }
            if let Some(parent) = parent {
                let target = tasks
                    .iter()
                    .find(|t| t.id == parent)
                    .ok_or_else(|| error("父任务不存在"))?;
                if target.plan_id != Some(plan) {
                    return Err(error("父任务不属于目标计划"));
                }
                if task_depth(&tasks, parent)? >= 2 {
                    return Err(error("子任务不能再有子任务"));
                }
                affected.push(parent);
                follow_roots.push(parent);
            }
            let id = uuid::Uuid::now_v7()
                .to_string()
                .parse()
                .map_err(|_| error("无法生成任务编号"))?;
            let mut task =
                Task::new(id, title, now).map_err(|_| error("任务标题不能为空或过长"))?;
            task.plan_id = Some(plan);
            task.parent_id = parent;
            if stage && !description.is_empty() {
                return Err(error("阶段不支持描述"));
            }
            task.description = description;
            task.start_date =
                fastnote_core::parse_task_date(&start).map_err(|_| error("开始日期无效"))?;
            task.due_date =
                fastnote_core::parse_task_date(&end).map_err(|_| error("结束日期无效"))?;
            if stage {
                task.kind = TaskKind::Stage;
                task.status = None;
            }
            task.validate()
                .map_err(|_| error("日期范围无效或描述超过10000字符"))?;
            tasks.push(task);
        }
        BoardCommand::AddChild { parent, title } => {
            if title.trim().chars().count() > 200 {
                return Err(error("名称过长"));
            }
            let target = tasks
                .iter()
                .find(|t| t.id == parent && t.kind == TaskKind::Task)
                .ok_or_else(|| error("父任务不存在或只读"))?;
            if task_depth(&tasks, parent)? >= 2 {
                return Err(error("子任务不能再有子任务"));
            }
            let plan_id = target.plan_id;
            let id = uuid::Uuid::now_v7()
                .to_string()
                .parse()
                .map_err(|_| error("无法生成任务编号"))?;
            let mut task =
                Task::new(id, title, now).map_err(|_| error("任务标题不能为空或过长"))?;
            task.plan_id = plan_id;
            task.parent_id = Some(parent);
            tasks.push(task);
            affected.push(parent);
            follow_roots.push(parent);
        }
        BoardCommand::Rename(id, title) => {
            let task = tasks
                .iter_mut()
                .find(|t| t.id == id)
                .ok_or_else(|| error("节点不存在或只读"))?;
            if title.trim().is_empty()
                || title.trim().chars().count()
                    > if task.kind == TaskKind::Stage {
                        50
                    } else {
                        200
                    }
            {
                return Err(error("名称不能为空或过长"));
            }
            task.title = title.trim().into();
            task.updated_at = now;
        }
        BoardCommand::StageDates(id, title, start, end) => {
            let task = tasks
                .iter_mut()
                .find(|t| t.id == id && t.kind == TaskKind::Stage)
                .ok_or_else(|| error("阶段不存在或只读"))?;
            task.start_date =
                fastnote_core::parse_task_date(&start).map_err(|_| error("开始日期无效"))?;
            task.due_date =
                fastnote_core::parse_task_date(&end).map_err(|_| error("结束日期无效"))?;
            task.validate()
                .map_err(|_| error("开始日期不能晚于结束日期"))?;
            task.updated_at = now;
            if title.trim().is_empty() || title.trim().chars().count() > 50 {
                return Err(error("阶段名称不能为空或超过50字符"));
            }
            task.title = title.trim().into();
        }
        BoardCommand::Status(id, index) => {
            let is_child = tasks
                .iter()
                .find(|t| t.id == id)
                .and_then(|t| t.parent_id)
                .is_some_and(|parent| {
                    tasks
                        .iter()
                        .any(|t| t.id == parent && t.kind == TaskKind::Task)
                });
            let task = tasks
                .iter_mut()
                .find(|t| t.id == id)
                .ok_or_else(|| error("任务不存在或只读"))?;
            let status = match index {
                0 => TaskStatus::Todo,
                1 => TaskStatus::InProgress,
                2 => TaskStatus::Done,
                _ => return Err(error("任务状态无效")),
            };
            if task.status == Some(status) {
                return Ok(0);
            }
            if is_child && task.status != Some(TaskStatus::Done) && status != TaskStatus::Done {
                return Err(error("子任务只能完成或重新打开"));
            }
            *task = task
                .with_status(status, now)
                .map_err(|_| error("阶段没有执行状态"))?;
            follow_roots.push(id);
            if let Some(parent) = task.parent_id {
                affected.push(parent);
                follow_roots.push(parent);
            }
        }
        BoardCommand::Delete(id, cascade) => {
            let task = tasks
                .iter()
                .find(|t| t.id == id)
                .ok_or_else(|| error("节点不存在或只读"))?;
            if let Some(parent) = task.parent_id {
                affected.push(parent);
            }
            if task.kind == TaskKind::Stage && !cascade {
                for child in &mut tasks {
                    if child.parent_id == Some(id) {
                        child.parent_id = None;
                        child.updated_at = now;
                    }
                }
                deleted.insert(id);
            } else {
                deleted = descendants(&tasks, id);
            }
            tasks.retain(|t| !deleted.contains(&t.id));
        }
        BoardCommand::Move {
            id,
            plan,
            parent,
            before,
            detach_dependencies,
        } => {
            if let Some(plan) = plan {
                if !store.list_plans(false)?.iter().any(|p| p.id == plan) {
                    return Err(error("目标计划不存在或只读"));
                }
            }
            let index = tasks
                .iter()
                .position(|t| t.id == id)
                .ok_or_else(|| error("节点不存在或只读"))?;
            let stage = tasks[index].kind == TaskKind::Stage;
            if stage && (parent.is_some() || plan != tasks[index].plan_id) {
                return Err(error("阶段只能在原计划根排序"));
            }
            if let Some(parent) = parent {
                let target = tasks
                    .iter()
                    .find(|t| t.id == parent)
                    .ok_or_else(|| error("目标不存在"))?;
                if target.plan_id != plan {
                    return Err(error("目标不属于该计划"));
                }
            }
            let subtree = descendants(&tasks, id);
            moved_ids = subtree.clone();
            if parent.is_some_and(|p| subtree.contains(&p)) {
                return Err(error("不能将任务移到自身或子任务下"));
            }
            if let Some(old) = tasks[index].parent_id {
                affected.push(old);
            }
            if let Some(new) = parent {
                affected.push(new);
            }
            tasks[index].parent_id = parent;
            for task in &mut tasks {
                if subtree.contains(&task.id) {
                    task.plan_id = plan;
                    task.updated_at = now;
                }
            }
            for task in tasks.iter().filter(|t| subtree.contains(&t.id)) {
                let new_depth = task_depth(&tasks, task.id)?;
                let old_depth = task_depth(&original, task.id)?;
                if new_depth > 2 && new_depth > old_depth {
                    return Err(error("子任务不能再有子任务，请先调整其子任务"));
                }
            }
            if let Some(new) = parent {
                follow_roots.push(new);
            }
            let moved = tasks.remove(index);
            let position = if let Some(before) = before {
                let pos = tasks
                    .iter()
                    .position(|t| t.id == before)
                    .ok_or_else(|| error("插入位置无效"))?;
                if tasks[pos].parent_id != parent || tasks[pos].plan_id != plan {
                    return Err(error("插入位置无效"));
                }
                pos
            } else {
                tasks.len()
            };
            tasks.insert(position, moved);
            detach = detach_dependencies;
        }
        _ => return Err(error("不支持的操作")),
    }
    let changed = super::propagate::update(&mut tasks, affected, now)?;
    let auto_changed = changed.len();
    follow_roots.extend(changed);
    super::propagate::follow(&mut tasks, follow_roots, now)?;
    let tx = store
        .connection
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    crate::database::check_write_version(&tx).map_err(crate::TaskStoreError::from)?;
    // 事务中重新验证完整快照，防止外部写入后覆盖内容或复活已删除节点。
    let mut reloaded = super::tree_connection(&tx, None)?;
    let plans: Vec<String> = {
        let mut s = tx.prepare("SELECT id FROM plans WHERE status='active'")?;
        let rows = s.query_map([], |r| r.get(0))?;
        rows.collect::<Result<_, _>>()?
    };
    for plan in plans {
        reloaded.extend(super::tree_connection(
            &tx,
            Some(plan.parse().map_err(|_| error("计划编号无效"))?),
        )?);
    }
    if reloaded.len() != original.len() || reloaded.iter().any(|t| !original.contains(t)) {
        return Err(error("数据已变化，请刷新后重试"));
    }
    for task in &tasks {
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
    for id in &deleted {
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
    for task in &original {
        original_groups
            .entry((task.plan_id, task.parent_id))
            .or_default()
            .push(task.id);
    }
    for task in &tasks {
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
        } else if descendants(&tasks, a_id).contains(&b_id)
            || descendants(&tasks, b_id).contains(&a_id)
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
    tx.commit()?;
    Ok(auto_changed)
}
