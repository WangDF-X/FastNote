use fastnote_core::{TaskContext, TaskSummary};

use crate::{info_success, info_warning, InfoPart};

pub(super) fn belonging(context: &TaskContext) -> String {
    let names: Vec<_> = [context.plan_name.as_deref(), context.stage_name.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    if names.is_empty() {
        String::new()
    } else {
        names.join(" · ")
    }
}

pub(super) fn task_info(task: &TaskSummary) -> Vec<InfoPart> {
    let mut parts = Vec::new();
    if task.context.child_total > 0 {
        parts.push(info_success(format!(
            "子任务 {}/{} 已完成",
            task.context.child_done, task.context.child_total
        )));
    }
    if task.context.blocking_count > 0 {
        parts.push(info_warning(format!(
            "{} 个前置任务未完成",
            task.context.blocking_count
        )));
    }
    let belonging = belonging(&task.context);
    if !belonging.is_empty() {
        parts.push(info_warning(belonging));
    }
    if let Some(parent) = &task.context.parent_title {
        parts.push(info_warning(format!("父任务：{parent}")));
    }
    parts
}

#[cfg(test)]
mod tests {
    use fastnote_core::Task;
    use slint::Model;

    use super::*;

    fn summary() -> TaskSummary {
        let task = Task::new(
            "019a0fff-aaaa-7000-8000-000000000001".parse().unwrap(),
            "测试任务".into(),
            "2026-11-17T08:00:00Z".parse().unwrap(),
        )
        .unwrap();
        TaskSummary::from_task(&task, TaskContext::default())
    }

    #[test]
    fn test_no_relationship_or_children_does_not_fabricate_labels() {
        assert!(task_info(&summary()).is_empty());
    }

    #[test]
    fn test_progress_blockers_and_relationships_have_independent_tones() {
        let mut task = summary();
        task.context.child_total = 5;
        task.context.child_done = 2;
        task.context.plan_name = Some("测试计划".into());
        task.context.stage_name = Some("测试阶段".into());
        task.context.blocking_count = 3;
        let row = crate::task_row_data(&task, 2026);
        let parts: Vec<_> = row.info.iter().collect();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0], info_success("子任务 2/5 已完成"));
        assert_eq!(parts[1], info_warning("3 个前置任务未完成"));
        assert_eq!(parts[2], info_warning("测试计划 · 测试阶段"));
        assert_eq!(row.status_index, 0);
        assert!(!row.overdue);
        assert!(row.start_label.is_empty() && row.due_label.is_empty());
    }

    #[test]
    fn test_belonging_omits_missing_endpoints_without_a_dangling_separator() {
        let mut context = TaskContext::default();
        assert_eq!(belonging(&context), "");
        context.plan_name = Some("计划".into());
        assert_eq!(belonging(&context), "计划");
        context.stage_name = Some("阶段".into());
        assert_eq!(belonging(&context), "计划 · 阶段");
        context.plan_name = None;
        assert_eq!(belonging(&context), "阶段");
    }
}
