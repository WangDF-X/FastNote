mod connect;
mod render;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use fastnote_core::{PlanId, Task, TaskId, TaskKind};
use fastnote_store::board::{BoardCommand, BoardError, BoardSnapshot};
use fastnote_ui::{MainWindow, ToastKind};
use slint::{ModelRc, SharedString, VecModel};

use super::super::runtime::Runtime;

#[derive(Default)]
pub(super) struct MoveSession {
    task: Option<TaskId>,
    title: String,
    has_children: bool,
    plans: Vec<(PlanId, String)>,
    targets: Vec<Task>,
    plan: usize,
    stage: usize,
    parent: usize,
    pending: Option<u64>,
    submitting: bool,
    loaded: bool,
}

impl MoveSession {
    fn plan_id(&self) -> Option<PlanId> {
        self.plan
            .checked_sub(1)
            .and_then(|i| self.plans.get(i))
            .map(|p| p.0)
    }

    fn stages(&self) -> Vec<&Task> {
        self.targets
            .iter()
            .filter(|t| t.kind == TaskKind::Stage && t.parent_id.is_none())
            .collect()
    }

    fn stage_id(&self) -> Option<TaskId> {
        self.stage
            .checked_sub(1)
            .and_then(|i| self.stages().get(i).map(|t| t.id))
    }

    fn parents(&self) -> Vec<&Task> {
        let stage = self.stage_id();
        self.targets
            .iter()
            .filter(|t| t.kind == TaskKind::Task && t.parent_id == stage && Some(t.id) != self.task)
            .collect()
    }

    fn parent_id(&self) -> Option<TaskId> {
        self.parent
            .checked_sub(1)
            .and_then(|i| self.parents().get(i).map(|t| t.id))
            .or_else(|| self.stage_id())
    }
}

fn labels(values: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        values
            .into_iter()
            .map(SharedString::from)
            .collect::<Vec<_>>(),
    ))
}

impl Runtime {
    fn open_today_move(&self, value: &str) {
        let Ok(id) = value.parse::<TaskId>() else {
            return;
        };
        let source = {
            let tasks = self.tasks.borrow();
            tasks
                .today
                .as_ref()
                .and_then(|today| {
                    today
                        .sections
                        .iter()
                        .flat_map(|s| s.items.iter())
                        .chain(today.children.iter().flat_map(|c| c.items.iter()))
                        .find(|t| t.id == id)
                })
                .map(|t| {
                    (
                        t.title.clone(),
                        t.context.child_total > 0,
                        t.context.read_only,
                    )
                })
        };
        if let Some((title, children, false)) = source {
            self.open_move(id, title, children);
        }
    }

    pub(super) fn open_board_move(&self, value: &str) {
        let Ok(id) = value.parse::<TaskId>() else {
            return;
        };
        let source = {
            let state = self.board.borrow();
            if state.archived {
                None
            } else {
                state
                    .snapshot
                    .tasks
                    .iter()
                    .find(|t| t.id == id && t.kind == TaskKind::Task)
                    .map(|t| {
                        (
                            t.title.clone(),
                            state
                                .snapshot
                                .tasks
                                .iter()
                                .any(|child| child.parent_id == Some(id)),
                        )
                    })
            }
        };
        if let Some((title, children)) = source {
            self.open_move(id, title, children);
        }
    }

    fn open_move(&self, id: TaskId, title: String, children: bool) {
        if !self.task_kernel_available() || self.board.borrow().move_dialog.pending.is_some() {
            return;
        }
        self.board.borrow_mut().move_dialog = MoveSession {
            task: Some(id),
            title,
            has_children: children,
            ..Default::default()
        };
        let _ = self.with_ui(|ui| {
            let w = ui.shell.component();
            w.set_move_open(true);
            w.set_move_error("".into());
            w.set_move_dependency_count(0);
        });
        self.paint_move();
        self.send_move(BoardCommand::Targets(None), false);
    }

    fn send_move(&self, command: BoardCommand, submitting: bool) {
        let id = self.next_id.get();
        self.next_id.set(id.saturating_add(1));
        let state = self.board.borrow();
        let result = self
            .worker
            .board(id, command, state.archived, state.selected);
        drop(state);
        if result.is_err() {
            let _ = self.with_ui(|ui| {
                ui.shell
                    .component()
                    .set_move_error("操作队列繁忙，请重试。".into())
            });
            return;
        }
        let mut state = self.board.borrow_mut();
        state.move_dialog.pending = Some(id);
        state.move_dialog.submitting = submitting;
        drop(state);
        let _ = self.with_ui(|ui| {
            let w = ui.shell.component();
            w.set_move_busy(true);
            w.set_move_error("".into());
        });
    }

    fn choose_move_plan(&self, index: i32) {
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let plan = {
            let mut state = self.board.borrow_mut();
            let m = &mut state.move_dialog;
            if m.pending.is_some() || index > m.plans.len() {
                return;
            }
            m.plan = index;
            m.stage = 0;
            m.parent = 0;
            m.loaded = false;
            m.targets.clear();
            m.plan_id()
        };
        self.paint_move();
        self.send_move(BoardCommand::Targets(plan), false);
    }

    fn choose_move_stage(&self, index: i32) {
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let mut state = self.board.borrow_mut();
        let m = &mut state.move_dialog;
        if m.pending.is_some() || index > m.stages().len() {
            return;
        }
        m.stage = index;
        m.parent = 0;
        drop(state);
        self.paint_move();
    }

    fn choose_move_parent(&self, index: i32) {
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let mut state = self.board.borrow_mut();
        let m = &mut state.move_dialog;
        if m.pending.is_some() || m.has_children || index > m.parents().len() {
            return;
        }
        m.parent = index;
        drop(state);
        self.paint_move();
    }

    fn submit_move(&self, detach: bool) {
        let retry = {
            let state = self.board.borrow();
            let m = &state.move_dialog;
            if m.pending.is_some() {
                return;
            }
            (!m.loaded).then(|| m.plan_id())
        };
        if let Some(plan) = retry {
            self.send_move(BoardCommand::Targets(plan), false);
            return;
        }
        let command = {
            let state = self.board.borrow();
            let m = &state.move_dialog;
            let Some(id) = m.task else {
                return;
            };
            BoardCommand::Move {
                id,
                plan: m.plan_id(),
                parent: m.parent_id(),
                before: None,
                detach_dependencies: detach,
            }
        };
        self.send_move(command, true);
    }

    fn close_move(&self) {
        if self.board.borrow().move_dialog.pending.is_some() {
            return;
        }
        self.board.borrow_mut().move_dialog = MoveSession::default();
        let _ = self.with_ui(|ui| ui.shell.component().set_move_open(false));
    }

    fn refresh_after_move(&self) {
        self.today_dirty.set(true);
        self.detail_dirty.set(true);
        self.request_today();
        self.load_calendar();
        let editor = self
            .tasks
            .borrow()
            .editor
            .as_ref()
            .map(|e| e.detail.task.id);
        if let Some(id) = editor {
            self.request_task_detail(crate::tasks::DetailPurpose::Refresh(id));
        }
    }

    pub(super) fn move_reply_matches(&self, id: u64) -> bool {
        self.board.borrow().move_dialog.pending == Some(id)
    }

    pub(super) fn move_reply(&self, result: Result<BoardSnapshot, BoardError>) {
        let submitting = {
            let mut state = self.board.borrow_mut();
            state.move_dialog.pending = None;
            state.move_dialog.submitting
        };
        let _ = self.with_ui(|ui| ui.shell.component().set_move_busy(false));
        match result {
            Ok(snapshot) if submitting => {
                self.close_move();
                if self.board_page_visible() {
                    let mut state = self.board.borrow_mut();
                    state.selected = snapshot.selected;
                    state.snapshot = snapshot;
                    drop(state);
                    self.paint_board();
                }
                self.refresh_after_move();
                self.notice(ToastKind::Info, "任务已移动");
            }
            Ok(snapshot) => {
                let mut state = self.board.borrow_mut();
                let m = &mut state.move_dialog;
                let selected = m.plan_id();
                m.plans = snapshot
                    .active_plans
                    .into_iter()
                    .map(|p| (p.id, p.name))
                    .collect();
                if let Some(id) = selected {
                    if let Some(index) = m.plans.iter().position(|p| p.0 == id) {
                        m.plan = index + 1;
                    } else {
                        m.plan = 0;
                        m.targets.clear();
                        m.loaded = false;
                        drop(state);
                        self.paint_move();
                        let _ = self.with_ui(|ui| {
                            ui.shell
                                .component()
                                .set_move_error("目标计划已不可用，请重新选择。".into())
                        });
                        return;
                    }
                }
                m.targets = snapshot.targets;
                m.loaded = true;
                drop(state);
                self.paint_move();
            }
            Err(BoardError::Dependencies(count)) => {
                let _ =
                    self.with_ui(|ui| ui.shell.component().set_move_dependency_count(count as i32));
            }
            Err(BoardError::Committed { .. }) => {
                self.close_move();
                self.refresh_after_move();
                if self.board_page_visible() {
                    self.board_send(BoardCommand::Load);
                }
                self.notice(
                    ToastKind::Error,
                    "任务已移动，但刷新失败；请刷新页面，不要重复提交。",
                );
            }
            Err(error) => {
                let message = match error {
                    BoardError::Validation(message) => message,
                    _ => "操作未完成，请重试。",
                };
                let _ = self.with_ui(|ui| ui.shell.component().set_move_error(message.into()));
            }
        }
    }
}
