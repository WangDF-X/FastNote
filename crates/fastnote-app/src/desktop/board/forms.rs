use fastnote_core::TaskId;
use fastnote_store::board::BoardCommand;
use fastnote_ui::ToastKind;
use slint::ComponentHandle;

use super::super::runtime::Runtime;

impl Runtime {
    pub(super) fn board_form(&self, kind: &str, value: &str) {
        let state = self.board.borrow();
        let _ = self.with_ui(|ui| {
            let w = ui.shell.component();
            w.set_board_form_origin(w.global::<fastnote_ui::ShellFocus>().get_anchor());
            w.set_board_form_title("".into());
            w.set_board_form_description("".into());
            w.set_board_form_start("".into());
            w.set_board_form_end("".into());
            w.set_board_form_parent("".into());
            w.set_board_form_kind(kind.into());
            w.set_board_form_id(value.into());
            w.set_board_error("".into());
            if kind == "plan-edit" {
                if let Some(plan) = state
                    .snapshot
                    .plans
                    .iter()
                    .find(|p| p.id.to_string() == value)
                {
                    w.set_board_form_title(plan.name.clone().into());
                    w.set_board_form_description(plan.description.clone().into());
                    w.set_board_form_start(
                        plan.start_date
                            .map(|d| d.to_string())
                            .unwrap_or_default()
                            .into(),
                    );
                    w.set_board_form_end(
                        plan.end_date
                            .map(|d| d.to_string())
                            .unwrap_or_default()
                            .into(),
                    );
                }
            }
            if kind == "rename" {
                if let Some(task) = state
                    .snapshot
                    .tasks
                    .iter()
                    .find(|t| t.id.to_string() == value)
                {
                    w.set_board_form_title(task.title.clone().into());
                    w.set_board_form_start(
                        task.start_date
                            .map(|d| d.to_string())
                            .unwrap_or_default()
                            .into(),
                    );
                    w.set_board_form_end(
                        task.due_date
                            .map(|d| d.to_string())
                            .unwrap_or_default()
                            .into(),
                    );
                }
                w.set_board_form_open(true);
            }
        });
        drop(state);
        if kind == "move" || kind == "import" {
            self.board_send(BoardCommand::Targets(None));
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn board_save(
        &self,
        kind: &str,
        value: &str,
        parent: &str,
        title: String,
        description: String,
        start: String,
        end: String,
    ) {
        let parent = if parent.is_empty() {
            None
        } else {
            match parent.parse::<TaskId>() {
                Ok(id) => Some(id),
                Err(_) => {
                    self.notice(ToastKind::Error, "请选择有效父任务");
                    return;
                }
            }
        };
        let command = match kind {
            "import" => {
                let Ok(id) = value.parse() else {
                    self.notice(ToastKind::Error, "请选择一项独立任务");
                    return;
                };
                BoardCommand::Move {
                    id,
                    plan: self.board.borrow().selected,
                    parent,
                    before: None,
                    detach_dependencies: false,
                }
            }
            "plan-new" | "plan-edit" => BoardCommand::SavePlan {
                id: if kind == "plan-edit" {
                    value.parse().ok()
                } else {
                    None
                },
                name: title,
                description,
                start,
                end,
            },
            "task-new" | "stage-new" => {
                let Some(plan) = self.board.borrow().selected else {
                    return;
                };
                BoardCommand::Add {
                    plan,
                    parent,
                    title,
                    description,
                    start,
                    end,
                    stage: kind == "stage-new",
                }
            }
            "rename" => {
                let Ok(id) = value.parse() else {
                    return;
                };
                BoardCommand::StageDates(id, title, start, end)
            }
            "move" => {
                let Ok(id) = value.parse() else {
                    return;
                };
                let plan = if title.is_empty() {
                    None
                } else {
                    match title.parse() {
                        Ok(id) => Some(id),
                        Err(_) => {
                            self.notice(ToastKind::Error, "请选择有效计划");
                            return;
                        }
                    }
                };
                BoardCommand::Move {
                    id,
                    plan,
                    parent,
                    before: None,
                    detach_dependencies: false,
                }
            }
            _ => return,
        };
        self.board_send(command);
    }

    pub(super) fn board_shift(&self, id: TaskId, down: bool) {
        let state = self.board.borrow();
        let Some(task) = state.snapshot.tasks.iter().find(|t| t.id == id) else {
            return;
        };
        let siblings: Vec<_> = state
            .snapshot
            .tasks
            .iter()
            .filter(|t| t.parent_id == task.parent_id)
            .collect();
        let Some(index) = siblings.iter().position(|t| t.id == id) else {
            return;
        };
        if (!down && index == 0) || (down && index + 1 == siblings.len()) {
            return;
        }
        let before = if down {
            siblings.get(index + 2).map(|t| t.id)
        } else {
            Some(siblings[index - 1].id)
        };
        let command = BoardCommand::Move {
            id,
            plan: task.plan_id,
            parent: task.parent_id,
            before,
            detach_dependencies: false,
        };
        drop(state);
        self.board_send(command);
    }

    pub(super) fn board_drop(&self, value: &str, index: i32, child: bool) {
        let state = self.board.borrow();
        if usize::try_from(index).ok() == Some(state.visible_ids.len()) {
            let Ok(id) = value.parse() else {
                return;
            };
            let command = BoardCommand::Move {
                id,
                plan: state.selected,
                parent: None,
                before: None,
                detach_dependencies: false,
            };
            drop(state);
            self.board_send(command);
            return;
        }
        let target = usize::try_from(index)
            .ok()
            .and_then(|i| state.visible_ids.get(i))
            .and_then(|id| state.snapshot.tasks.iter().find(|t| t.id == *id));
        let (Ok(id), Some(target)) = (value.parse(), target) else {
            drop(state);
            self.cancel_board_hover();
            return;
        };
        let command = BoardCommand::Move {
            id,
            plan: state.selected,
            parent: if child {
                Some(target.id)
            } else {
                target.parent_id
            },
            before: if child { None } else { Some(target.id) },
            detach_dependencies: false,
        };
        drop(state);
        self.board_send(command);
    }

    pub(super) fn cancel_board_hover(&self) {
        let mut state = self.board.borrow_mut();
        let hovered = std::mem::take(&mut state.hovered);
        state.snapshot.expanded.retain(|id| !hovered.contains(id));
        drop(state);
        self.paint_board();
    }
}
