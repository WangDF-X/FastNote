//! 计划板原型的进度投影；不改变任何任务状态。

use std::collections::{HashMap, HashSet};

use crate::{NaiveDate, Task, TaskId, TaskKind, TaskStatus};

/// 返回超出计划或所属阶段已设置日期边界的节点；只提示，不自动改期。
pub fn date_conflicts(
    tasks: &[Task],
    start: Option<NaiveDate>,
    end: Option<NaiveDate>,
) -> HashSet<TaskId> {
    let outside = |task: &Task, start: Option<NaiveDate>, end: Option<NaiveDate>| {
        [task.start_date, task.due_date]
            .into_iter()
            .flatten()
            .any(|d| start.is_some_and(|s| d < s) || end.is_some_and(|e| d > e))
    };
    let mut result = HashSet::new();
    for task in tasks {
        if outside(task, start, end) {
            result.insert(task.id);
        }
        let mut current = task.parent_id;
        let mut seen = HashSet::new();
        while let Some(id) = current {
            if !seen.insert(id) {
                break;
            }
            let Some(parent) = tasks.iter().find(|t| t.id == id) else {
                break;
            };
            if parent.kind == TaskKind::Stage {
                if outside(task, parent.start_date, parent.due_date) {
                    result.insert(task.id);
                }
                break;
            }
            current = parent.parent_id;
        }
    }
    result
}

/// 叶子任务进度；`total == 0` 表示暂无任务，不应显示为 100%。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PlanProgress {
    /// 已计为完成的叶子任务数。
    pub done: usize,
    /// 叶子任务总数。
    pub total: usize,
}

/// 根据当前传入的完整计划树计算进度。
///
/// 叶子任务自身或其任务祖先已完成时计为完成；阶段不参与完成状态。
/// 无效循环不会无限遍历。调用方负责传入同一计划的数据。
pub fn calculate(tasks: &[Task]) -> PlanProgress {
    let by_id: HashMap<TaskId, &Task> = tasks.iter().map(|task| (task.id, task)).collect();
    let parents: HashSet<TaskId> = tasks.iter().filter_map(|task| task.parent_id).collect();
    let mut progress = PlanProgress::default();
    for leaf in tasks
        .iter()
        .filter(|task| task.kind == TaskKind::Task && !parents.contains(&task.id))
    {
        progress.total += 1;
        let mut current = Some(leaf.id);
        let mut visited = HashSet::new();
        while let Some(id) = current {
            if !visited.insert(id) {
                break;
            }
            let Some(task) = by_id.get(&id) else {
                break;
            };
            if task.kind == TaskKind::Task && task.status == Some(TaskStatus::Done) {
                progress.done += 1;
                break;
            }
            current = task.parent_id;
        }
    }
    progress
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DateTime, TaskId};

    fn task(id: &str, parent: Option<TaskId>, done: bool) -> Task {
        let now = DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
            .unwrap()
            .to_utc();
        let mut value = Task::new(id.parse().unwrap(), "测试任务".into(), now).unwrap();
        value.parent_id = parent;
        if done {
            value.status = Some(TaskStatus::Done);
        }
        value
    }

    #[test]
    fn test_empty_plan_has_no_progress() {
        assert_eq!(calculate(&[]), PlanProgress { done: 0, total: 0 });
    }

    #[test]
    fn test_date_warning_checks_only_existing_bounds() {
        let mut value = task("019a0fff-aaaa-7000-8000-000000000001", None, false);
        value.due_date = Some("2026-12-01".parse().unwrap());
        assert!(date_conflicts(&[value.clone()], None, None).is_empty());
        assert!(
            date_conflicts(&[value.clone()], None, Some("2026-11-30".parse().unwrap()))
                .contains(&value.id)
        );
        assert!(
            date_conflicts(&[value.clone()], Some("2026-11-01".parse().unwrap()), None).is_empty()
        );
    }

    #[test]
    fn test_completed_parent_counts_descendant_leaves_without_double_counting() {
        let parent = task("019a0fff-aaaa-7000-8000-000000000001", None, true);
        let child = task(
            "019a0fff-aaaa-7000-8000-000000000002",
            Some(parent.id),
            false,
        );
        let other = task("019a0fff-aaaa-7000-8000-000000000003", None, false);
        assert_eq!(
            calculate(&[parent, child, other]),
            PlanProgress { done: 1, total: 2 }
        );
    }

    #[test]
    fn test_completed_leaf_counts_once() {
        let parent = task("019a0fff-aaaa-7000-8000-000000000001", None, false);
        let child = task(
            "019a0fff-aaaa-7000-8000-000000000002",
            Some(parent.id),
            true,
        );
        assert_eq!(
            calculate(&[parent, child]),
            PlanProgress { done: 1, total: 1 }
        );
    }
}
