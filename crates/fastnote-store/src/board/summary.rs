use std::collections::HashMap;

use fastnote_core::{NaiveDateTime, PlanId};
use rusqlite::{params, Connection};

use super::{BoardCounts, BoardError};
use crate::PlanRecord;

pub(super) fn counts(
    connection: &Connection,
    plans: &[PlanRecord],
    local: NaiveDateTime,
) -> Result<HashMap<PlanId, BoardCounts>, BoardError> {
    let mut result = HashMap::new();
    for plan in plans {
        let (total,done):(u32,u32)=connection.query_row("SELECT count(*),COALESCE(sum(t.status='done' OR EXISTS(WITH RECURSIVE a(id,parent_id,status) AS (SELECT id,parent_id,status FROM tasks WHERE id=t.parent_id UNION SELECT p.id,p.parent_id,p.status FROM tasks p JOIN a ON p.id=a.parent_id) SELECT 1 FROM a WHERE status='done')),0) FROM tasks t WHERE plan_id=?1 AND kind='task' AND NOT EXISTS(SELECT 1 FROM tasks c WHERE c.parent_id=t.id)",[plan.id.to_string()],|r|Ok((r.get(0)?,r.get(1)?)))?;
        let (tasks,incomplete,overdue):(u32,u32,u32)=connection.query_row("SELECT count(*),COALESCE(sum(status<>'done'),0),COALESCE(sum(status<>'done' AND (due_date<?2 OR (due_date=?2 AND due_time IS NOT NULL AND due_time<?3))),0) FROM tasks WHERE plan_id=?1 AND kind='task'",params![plan.id.to_string(),local.date().to_string(),local.time().format("%H:%M:%S").to_string()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        result.insert(
            plan.id,
            BoardCounts {
                total: total as usize,
                done: done as usize,
                tasks: tasks as usize,
                incomplete: incomplete as usize,
                overdue: if plan.archived { 0 } else { overdue as usize },
            },
        );
    }
    Ok(result)
}
