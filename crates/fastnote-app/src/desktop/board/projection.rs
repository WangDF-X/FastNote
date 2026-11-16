use std::collections::HashSet;

use fastnote_core::{Datelike, NaiveDateTime, Task, TaskContext, TaskId, TaskStatus, TaskSummary};
use fastnote_ui::TaskRowData;

/// 同一份实体经共享投影显示日期时分、完成态、优先级与只读状态。
pub(super) fn task_row(
    task: &Task,
    tasks: &[Task],
    read_only: bool,
    local: NaiveDateTime,
) -> TaskRowData {
    let children: Vec<_> = tasks
        .iter()
        .filter(|t| t.parent_id == Some(task.id))
        .collect();
    let context = TaskContext {
        child_total: children.len() as u32,
        child_done: children
            .iter()
            .filter(|t| t.status == Some(TaskStatus::Done))
            .count() as u32,
        read_only,
        ..Default::default()
    };
    let mut summary = TaskSummary::from_task(task, context);
    summary.is_overdue = fastnote_core::derive::is_overdue(&summary, local);
    fastnote_ui::task_row_data(&summary, local.year())
}

/// 删除确认绑定具体节点，而不是某个全局选中项；计数包含根节点。
pub(super) fn subtree_count(tasks: &[Task], root: TaskId) -> usize {
    let mut ids = HashSet::from([root]);
    loop {
        let before = ids.len();
        for task in tasks {
            if task.parent_id.is_some_and(|id| ids.contains(&id)) {
                ids.insert(task.id);
            }
        }
        if ids.len() == before {
            return ids.len();
        }
    }
}

#[cfg(test)]
mod tests {
    use fastnote_core::{Priority, TaskKind};

    use super::*;

    fn task() -> Task {
        Task::new(
            "019a0fff-aaaa-7000-8000-000000000001".parse().unwrap(),
            "测试任务".into(),
            "2026-11-17T08:00:00Z".parse().unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn test_board_projection_matches_shared_row_for_times_priority_and_overdue() {
        let mut task = task();
        task.start_date = Some("2026-11-17".parse().unwrap());
        task.start_time = Some("09:00:00".parse().unwrap());
        task.due_date = task.start_date;
        task.due_time = Some("10:00:00".parse().unwrap());
        task.priority = Priority::High;
        let local = "2026-11-17T10:01:00".parse().unwrap();
        let row = task_row(&task, &[task.clone()], false, local);
        assert_eq!(row.start_label, "11/17 09:00");
        assert_eq!(row.due_label, "11/17 10:00");
        assert_eq!(row.priority_label, "高");
        assert!(row.overdue);
        assert!(!row.done);
        let archived = task_row(&task, &[], true, local);
        assert!(archived.read_only);
        assert!(!archived.overdue);
        task.status = Some(TaskStatus::Done);
        let completed = task_row(&task, &[], false, local);
        assert!(completed.done);
        assert!(!completed.overdue);
    }

    #[test]
    fn test_subtree_counts_are_bound_to_requested_node() {
        let root = task();
        let mut child = root.clone();
        child.id = "019a0fff-aaaa-7000-8000-000000000002".parse().unwrap();
        child.parent_id = Some(root.id);
        let mut stage = root.clone();
        stage.id = "019a0fff-aaaa-7000-8000-000000000003".parse().unwrap();
        stage.kind = TaskKind::Stage;
        let tasks = vec![root.clone(), child.clone(), stage.clone()];
        assert_eq!(subtree_count(&tasks, root.id), 2);
        assert_eq!(subtree_count(&tasks, child.id), 1);
        assert_eq!(subtree_count(&tasks, stage.id) - 1, 0);
        let empty = task_row(&root, &tasks, false, "2026-11-17T10:00:00".parse().unwrap());
        assert!(empty.start_label.is_empty());
        assert!(empty.due_label.is_empty());
    }
}
