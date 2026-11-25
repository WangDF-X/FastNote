use std::collections::HashSet;

use fastnote_core::{DateTime, Task, TaskId, TaskKind, TaskStatus, Utc};

use super::{tree, BoardCommand, BoardError};
use crate::SqliteSettings;

mod persist;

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
    persist::save(
        store, &mut tasks, &original, &deleted, &moved_ids, detach, now,
    )?;
    Ok(auto_changed)
}
