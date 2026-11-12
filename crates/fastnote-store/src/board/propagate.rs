use std::collections::HashSet;

use fastnote_core::{DateTime, Task, TaskId, TaskKind, TaskStatus, Utc};

use super::{write::depth, BoardError};

pub(super) fn update(
    tasks: &mut [Task],
    mut affected: Vec<TaskId>,
    now: DateTime<Utc>,
) -> Result<usize, BoardError> {
    affected.sort_by_key(|id| std::cmp::Reverse(depth(tasks, *id).unwrap_or(0)));
    let mut changed = HashSet::new();
    for start in affected {
        let mut current = Some(start);
        let mut seen = HashSet::new();
        while let Some(id) = current {
            if !seen.insert(id) {
                break;
            }
            let Some(index) = tasks
                .iter()
                .position(|t| t.id == id && t.kind == TaskKind::Task)
            else {
                break;
            };
            let children: Vec<_> = tasks.iter().filter(|t| t.parent_id == Some(id)).collect();
            if children.is_empty() {
                break;
            }
            let target = if children.iter().all(|t| t.status == Some(TaskStatus::Done)) {
                TaskStatus::Done
            } else if tasks[index].status == Some(TaskStatus::Done) {
                TaskStatus::InProgress
            } else {
                break;
            };
            if tasks[index].status == Some(target) {
                break;
            }
            tasks[index] = tasks[index]
                .with_status(target, now)
                .map_err(|_| BoardError::Validation("上级任务状态无效"))?;
            changed.insert(id);
            current = tasks[index].parent_id;
        }
    }
    Ok(changed.len())
}
