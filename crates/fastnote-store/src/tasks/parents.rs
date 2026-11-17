use std::collections::HashSet;

use fastnote_core::{DateTime, TaskId, Utc};
use rusqlite::{params, OptionalExtension, Transaction};

use super::TaskStoreError;

/// 全产品统一的父级状态联动；调用者与原操作共用事务。
pub(super) fn update(
    tx: &Transaction<'_>,
    mut parent: Option<TaskId>,
    now: DateTime<Utc>,
) -> Result<(), TaskStoreError> {
    let start = parent;
    let mut changed = Vec::new();
    let mut visited = HashSet::new();
    while let Some(id) = parent {
        if !visited.insert(id) {
            return Err(fastnote_core::TaskError::Conflict.into());
        }
        let row: Option<(String, Option<String>, Option<String>)> = tx
            .query_row(
                "SELECT kind,status,parent_id FROM tasks WHERE id=?1",
                [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((kind, status, next)) = row else {
            break;
        };
        if kind != "task" {
            break;
        }
        let (total, done): (i64, i64) = tx.query_row(
            "SELECT count(*),COALESCE(sum(status='done'),0) FROM tasks WHERE parent_id=?1",
            [id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if total == 0 {
            break;
        }
        let target = if total == done {
            "done"
        } else if status.as_deref() == Some("done") {
            "in_progress"
        } else {
            break;
        };
        if status.as_deref() == Some(target) {
            break;
        }
        let stamp = now.to_rfc3339();
        tx.execute("UPDATE tasks SET status=?2,completed_at=?3,status_changed_at=?4,updated_at=?4 WHERE id=?1",params![id.to_string(),target,if target=="done"{Some(&stamp)}else{None},&stamp])?;
        if target == "done" {
            tx.execute("UPDATE reminders SET state='paused',next_fire_at=NULL,revision=revision+1,updated_at=?2 WHERE task_id=?1 AND state='active'",params![id.to_string(),&stamp])?;
        }
        tx.execute(
            "UPDATE plans SET updated_at=?2 WHERE id=(SELECT plan_id FROM tasks WHERE id=?1)",
            params![id.to_string(), stamp],
        )?;
        changed.push(id);
        parent = next
            .map(|s| s.parse().map_err(|_| fastnote_core::TaskError::Conflict))
            .transpose()?;
    }
    // D-TASK-01：上级自动重开后，以及被重开的子任务，都要与最终的上级状态一致。
    changed.extend(start);
    follow(tx, &changed, now)
}

/// D-TASK-01：未完成的子任务（及其未完成后代）跟随上级的未开始/进行中状态。
/// 上级已完成时不强制；已完成的子任务保持不变。
pub(super) fn follow(
    tx: &Transaction<'_>,
    roots: &[TaskId],
    now: DateTime<Utc>,
) -> Result<(), TaskStoreError> {
    let stamp = now.to_rfc3339();
    for root in roots {
        let mut queue = vec![root.to_string()];
        let mut seen = HashSet::new();
        while let Some(id) = queue.pop() {
            if !seen.insert(id.clone()) {
                continue;
            }
            let status: Option<Option<String>> = tx
                .query_row(
                    "SELECT status FROM tasks WHERE id=?1 AND kind='task'",
                    [&id],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(status) = status.flatten().filter(|value| value != "done") else {
                continue;
            };
            let children: Vec<(String, Option<String>)> = {
                let mut statement = tx.prepare(
                "SELECT id,status FROM tasks WHERE parent_id=?1 AND kind='task' AND status<>'done'",
            )?;
                let rows = statement.query_map([&id], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.collect::<Result<_, _>>()?
            };
            for (child, child_status) in children {
                if child_status.as_deref() != Some(status.as_str()) {
                    tx.execute(
                    "UPDATE tasks SET status=?2,completed_at=NULL,status_changed_at=?3,updated_at=?3 WHERE id=?1",
                    params![child, status, stamp],
                )?;
                }
                queue.push(child);
            }
        }
    }
    Ok(())
}
