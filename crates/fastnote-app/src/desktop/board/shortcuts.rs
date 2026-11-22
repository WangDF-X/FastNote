use std::collections::HashSet;
use std::rc::Rc;

use fastnote_core::{PlanId, Task, TaskId, TaskKind};
use fastnote_ui::ShellFocus;
use slint::ComponentHandle;

use crate::desktop::runtime::Runtime;
use crate::tasks::Transition;

fn stage_for(tasks: &[Task], target: TaskId) -> Option<TaskId> {
    let mut cursor = Some(target);
    let mut seen = HashSet::new();
    while let Some(id) = cursor {
        if !seen.insert(id) {
            return None;
        }
        let task = tasks.iter().find(|task| task.id == id)?;
        if task.kind == TaskKind::Stage {
            return Some(id);
        }
        cursor = task.parent_id;
    }
    None
}

fn current_stage(tasks: &[Task], plan: PlanId, last: Option<(PlanId, TaskId)>) -> Option<TaskId> {
    let (previous, stage) = last?;
    (previous == plan
        && tasks.iter().any(|task| {
            task.id == stage && task.kind == TaskKind::Stage && task.plan_id == Some(plan)
        }))
    .then_some(stage)
}

impl Runtime {
    pub(super) fn track_board_stage(&self, value: &str) {
        let Ok(id) = value.parse::<TaskId>() else {
            return;
        };
        let mut state = self.board.borrow_mut();
        if let Some(plan) = state.selected {
            if let Some(stage) = stage_for(&state.snapshot.tasks, id) {
                state.shortcut_stage = Some((plan, stage));
            }
        }
    }

    /// SHELL-02 §7.3：复用现有新建表单；先完成任务草稿保存，归档列表无操作。
    pub(in crate::desktop) fn board_new_current(self: &Rc<Self>) {
        if !self.board_page_visible()
            || !self.task_kernel_available()
            || self.dialog_blocked()
            || self.board.borrow().archived
            || self.board.borrow().pending.is_some()
            || self
                .with_ui(|ui| ui.shell.component().get_board_modal_open())
                .unwrap_or(true)
        {
            return;
        }
        if self.defer_task_transition(Transition::Navigate("board:new-current".to_owned())) {
            return;
        }
        let anchor = self
            .with_ui(|ui| {
                ui.shell
                    .component()
                    .global::<ShellFocus>()
                    .get_anchor()
                    .to_string()
            })
            .unwrap_or_default();
        if let Some(id) = anchor.rsplit(':').next() {
            self.track_board_stage(id);
        }
        let (kind, parent) = {
            let state = self.board.borrow();
            match state.selected {
                None => ("plan-new", None),
                Some(plan) => (
                    "task-new",
                    current_stage(&state.snapshot.tasks, plan, state.shortcut_stage),
                ),
            }
        };
        self.close_task_editor();
        self.board_form(kind, "");
        let _ = self.with_ui(|ui| {
            let window = ui.shell.component();
            window
                .set_board_form_parent(parent.map(|id| id.to_string()).unwrap_or_default().into());
            window
                .global::<ShellFocus>()
                .set_anchor("board:form:title".into());
            window.set_board_form_open(true);
            window.invoke_restore_task_focus();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn id(number: usize) -> TaskId {
        format!("019a0fff-aaaa-7000-8000-{number:012x}")
            .parse()
            .unwrap()
    }
    fn task(number: usize) -> Task {
        Task::new(
            id(number),
            "假任务".to_owned(),
            "2026-11-22T08:00:00Z".parse().unwrap(),
        )
        .unwrap()
    }
    #[test]
    fn test_last_selected_stage_is_plan_scoped_and_deleted_stages_fall_back_to_root() {
        let plan = PlanId::try_from(uuid::Uuid::now_v7()).unwrap();
        let other = PlanId::try_from(uuid::Uuid::now_v7()).unwrap();
        let mut stage = task(1);
        stage.kind = TaskKind::Stage;
        stage.plan_id = Some(plan);
        stage.status = None;
        let mut child = task(2);
        child.parent_id = Some(id(1));
        child.plan_id = Some(plan);
        let tasks = [stage, child];
        assert_eq!(stage_for(&tasks, id(2)), Some(id(1)));
        assert_eq!(
            current_stage(&tasks, plan, Some((plan, id(1)))),
            Some(id(1))
        );
        assert_eq!(current_stage(&tasks, other, Some((plan, id(1)))), None);
        assert_eq!(current_stage(&tasks[1..], plan, Some((plan, id(1)))), None);
        assert_eq!(stage_for(&tasks, id(9)), None);
        let mut cyclic = tasks[1].clone();
        cyclic.parent_id = Some(cyclic.id);
        assert_eq!(stage_for(&[cyclic], id(2)), None);
    }
}
