use std::collections::{HashMap, HashSet};

use fastnote_core::{TaskError, TaskSummary, TodayChildren, TodayView};
use rusqlite::{params_from_iter, Connection};

use super::{columns, decode, TaskStoreError};

const PROJECTION_BATCH: usize = 128;

pub(in crate::tasks) fn complete_today(
    connection: &Connection,
    view: &mut TodayView,
) -> Result<(), TaskStoreError> {
    for section in &mut view.sections {
        for batch in section.items.chunks_mut(PROJECTION_BATCH) {
            complete_batch(connection, batch)?;
        }
    }
    attach_children(connection, view)
}

/// 计划板与今日任务共用的展开状态键（D-TASK-01）。
const EXPANDED_PREFIX: &str = "spike.board.expanded.";

fn expanded_ids(connection: &Connection) -> Result<HashSet<String>, TaskStoreError> {
    let mut statement = connection.prepare(
        "SELECT key FROM app_settings WHERE key LIKE 'spike.board.expanded.%' AND value='true'",
    )?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    let mut ids = HashSet::new();
    for key in rows {
        if let Some(id) = key?.strip_prefix(EXPANDED_PREFIX) {
            ids.insert(id.to_owned());
        }
    }
    Ok(ids)
}

/// 为当前可见且已展开的父任务读取全部直接子任务（含已完成与未来任务）。
fn attach_children(connection: &Connection, view: &mut TodayView) -> Result<(), TaskStoreError> {
    let expanded = expanded_ids(connection)?;
    if expanded.is_empty() {
        return Ok(());
    }
    let mut frontier: Vec<String> = view
        .sections
        .iter()
        .flat_map(|section| &section.items)
        .filter(|task| task.context.child_total > 0)
        .map(|task| task.id.to_string())
        .filter(|id| expanded.contains(id))
        .collect();
    let mut seen: HashSet<String> = frontier.iter().cloned().collect();
    while !frontier.is_empty() {
        let mut next = Vec::new();
        for chunk in frontier.chunks(PROJECTION_BATCH) {
            let groups = children_of(connection, chunk)?;
            for group in groups {
                for child in &group.items {
                    let id = child.id.to_string();
                    if child.context.child_total > 0
                        && expanded.contains(&id)
                        && seen.insert(id.clone())
                    {
                        next.push(id);
                    }
                }
                view.children.push(group);
            }
        }
        frontier = next;
    }
    Ok(())
}

fn children_of(
    connection: &Connection,
    parents: &[String],
) -> Result<Vec<TodayChildren>, TaskStoreError> {
    let placeholders = (0..parents.len())
        .map(|_| "?")
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "SELECT {} FROM tasks t LEFT JOIN plans p ON p.id=t.plan_id
        WHERE t.parent_id IN ({placeholders}) AND t.kind='task' AND (p.id IS NULL OR p.status='active')
        ORDER BY t.sort_order, t.id",
        columns(false)
    );
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map(params_from_iter(parents), decode)?;
    let mut summaries = Vec::new();
    for row in rows {
        let (task, context) = row?;
        summaries.push(TaskSummary::from_owned_task(task, context));
    }
    for batch in summaries.chunks_mut(PROJECTION_BATCH) {
        complete_batch(connection, batch)?;
    }
    let mut groups: Vec<TodayChildren> = Vec::new();
    for summary in summaries {
        let Some(parent) = summary.parent_id else {
            continue;
        };
        match groups.iter_mut().find(|group| group.parent == parent) {
            Some(group) => group.items.push(summary),
            None => groups.push(TodayChildren {
                parent,
                items: vec![summary],
            }),
        }
    }
    Ok(groups)
}

fn complete_batch(
    connection: &Connection,
    batch: &mut [TaskSummary],
) -> Result<(), TaskStoreError> {
    if batch.is_empty() {
        return Ok(());
    }
    let placeholders = (0..batch.len()).map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!("SELECT {} FROM tasks t LEFT JOIN plans p ON p.id=t.plan_id WHERE t.id IN ({placeholders}) AND t.kind='task'", columns(false));
    let ids: Vec<_> = batch.iter().map(|task| task.id.to_string()).collect();
    let mut statement = connection.prepare(&sql)?;
    let mut contexts = HashMap::with_capacity(batch.len());
    let rows = statement.query_map(params_from_iter(&ids), decode)?;
    for row in rows {
        let (task, context) = row?;
        contexts.insert(task.id.to_string(), (task.updated_at, context));
    }
    let sql = format!("SELECT task_id, title FROM (SELECT d.task_id, pre.title, ROW_NUMBER() OVER (PARTITION BY d.task_id ORDER BY pre.title COLLATE NOCASE, pre.id) AS position FROM task_dependencies d JOIN tasks pre ON pre.id=d.depends_on_task_id WHERE d.task_id IN ({placeholders}) AND pre.status<>'done') WHERE position<=10 ORDER BY task_id, position");
    let mut names = connection.prepare(&sql)?;
    let rows = names.query_map(params_from_iter(&ids), |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (id, title) = row?;
        if let Some((_, context)) = contexts.get_mut(&id) {
            context.blocking_titles.push(title);
        }
    }
    for summary in batch {
        let (updated_at, context) = contexts
            .remove(&summary.id.to_string())
            .ok_or(TaskError::Conflict)?;
        // 外部进程若在两次读取间改变实体，拒绝混合版本，不把失效标记当作可编辑确认值。
        if updated_at != summary.updated_at || context.read_only {
            return Err(TaskError::Conflict.into());
        }
        summary.context = context;
    }
    Ok(())
}
