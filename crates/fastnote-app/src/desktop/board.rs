//! 独立计划板 spike：页面操作经有界 DB 通道持久化。

mod forms;
mod lifetime;
mod render;

use std::rc::Rc;

use fastnote_core::{PlanId, TaskId, TaskKind, TaskStatus};
use fastnote_store::board::{BoardCommand, BoardError, BoardSnapshot};
use fastnote_ui::ToastKind;

use super::runtime::Runtime;

#[derive(Default)]
pub(super) struct BoardSession {
    pub snapshot: BoardSnapshot,
    pub archived: bool,
    pub selected: Option<PlanId>,
    pub node: Option<TaskId>,
    pub pending: Option<u64>,
    pub visible_ids: Vec<TaskId>,
    pub preserve_form: bool,
    pub last_command: Option<BoardCommand>,
    pub hovered: Vec<String>,
    pub from_detail: Option<TaskId>,
}

impl Runtime {
    pub(super) fn connect_board(self: &Rc<Self>) {
        let _ = self.with_ui(|ui| {
            let window = ui.shell.component();
            window.on_task_plan_move({
                let weak = self.ui_target();
                move || {
                    let Some(runtime) = weak.upgrade() else {
                        return;
                    };
                    let candidate = {
                        let tasks = runtime.tasks.borrow();
                        tasks
                            .editor
                            .as_ref()
                            .map(|e| (e.detail.task.id, e.dirty() || e.in_flight.is_some()))
                    };
                    if let Some((id, dirty)) = candidate {
                        if dirty {
                            runtime.notice(ToastKind::Info, "请等待任务保存完成后再调整所属计划");
                            return;
                        }
                        runtime.close_task_editor();
                        runtime.board.borrow_mut().from_detail = Some(id);
                        if runtime.controller.borrow().shell_view().page_label == "计划板" {
                            runtime.board_send(BoardCommand::Load);
                        } else {
                            runtime.dispatch_action("navigate:计划板".into());
                        }
                    }
                }
            });
            window.on_board_date_seed(|value| {
                use chrono::Datelike;
                let date = fastnote_core::parse_task_date(&value)
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| chrono::Local::now().date_naive());
                fastnote_ui::Date {
                    year: date.year(),
                    month: date.month() as i32,
                    day: date.day() as i32,
                }
            });
            window.on_board_action({
                let weak = self.ui_target();
                move |kind, id| {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.board_action(kind.as_str(), id.as_str());
                    }
                }
            });
            window.on_board_save({
                let weak = self.ui_target();
                move |kind, id, parent, title, description, start, end| {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.board_save(
                            kind.as_str(),
                            id.as_str(),
                            parent.as_str(),
                            title.to_string(),
                            description.to_string(),
                            start.to_string(),
                            end.to_string(),
                        );
                    }
                }
            });
            window.on_board_drop({
                let weak = self.ui_target();
                move |id, index, child| {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.board_drop(id.as_str(), index, child > 0.0);
                    }
                }
            });
        });
    }

    pub(super) fn board_send(&self, command: BoardCommand) {
        if !self.task_kernel_available() || !self.board_page_visible() {
            return;
        }
        if self.board.borrow().pending.is_some() {
            return;
        }
        self.board.borrow_mut().preserve_form = matches!(
            command,
            BoardCommand::Targets(_) | BoardCommand::Expand(_, _) | BoardCommand::Load
        );
        self.board.borrow_mut().last_command = Some(command.clone());
        let id = self.next_id.get();
        self.next_id.set(id.saturating_add(1));
        let state = self.board.borrow();
        let result = self
            .worker
            .board(id, command, state.archived, state.selected);
        drop(state);
        if result.is_ok() {
            self.board.borrow_mut().pending = Some(id);
            let _ = self.with_ui(|ui| {
                ui.shell.component().set_board_busy(true);
                ui.shell.component().set_board_error("".into());
            });
        } else {
            self.notice(ToastKind::Error, "操作队列繁忙，请重试");
        }
    }

    pub(super) fn board_action(self: &Rc<Self>, kind: &str, value: &str) {
        if self.board.borrow().pending.is_some() {
            return;
        }
        let id: Option<TaskId> = value.parse().ok();
        match kind {
            "repaint" => self.paint_board(),
            "priority" => {
                if let Some(id) = id {
                    self.task_transition(crate::tasks::Transition::Priority(id));
                }
            }
            "hover" => {
                let mut state = self.board.borrow_mut();
                if !state.snapshot.expanded.iter().any(|id| id == value) {
                    state.snapshot.expanded.push(value.into());
                    state.hovered.push(value.into());
                }
                drop(state);
                self.paint_board();
            }
            "drag-cancel" => {
                let mut state = self.board.borrow_mut();
                let hovered = std::mem::take(&mut state.hovered);
                state.snapshot.expanded.retain(|id| !hovered.contains(id));
                drop(state);
                self.paint_board();
            }
            "status-0" | "status-1" | "status-2" | "complete-confirm" => {
                if let Some(id) = id {
                    let index = match kind {
                        "status-0" => 0,
                        "status-1" => 1,
                        _ => 2,
                    };
                    self.board_send(BoardCommand::Status(id, index));
                }
            }
            "confirm-move" => {
                let command = self.board.borrow().last_command.clone();
                if let Some(BoardCommand::Move {
                    id,
                    plan,
                    parent,
                    before,
                    ..
                }) = command
                {
                    self.board_send(BoardCommand::Move {
                        id,
                        plan,
                        parent,
                        before,
                        detach_dependencies: true,
                    });
                }
            }
            "targets" => {
                self.board_send(BoardCommand::Targets(value.parse().ok()));
            }
            "load" => self.board_send(BoardCommand::Load),
            "back" | "active" | "archived" => {
                let mut state = self.board.borrow_mut();
                state.selected = None;
                state.node = None;
                if kind != "back" {
                    state.archived = kind == "archived";
                }
                drop(state);
                self.board_send(BoardCommand::Load);
            }
            "select" | "open" if self.board.borrow().selected.is_none() => {
                self.board.borrow_mut().selected = value.parse().ok();
                self.board_send(BoardCommand::Load);
            }
            "select" => {
                self.board.borrow_mut().node = id;
                self.paint_board();
            }
            "open" => {
                let stage = self
                    .board
                    .borrow()
                    .snapshot
                    .tasks
                    .iter()
                    .any(|t| Some(t.id) == id && t.kind == TaskKind::Stage);
                if stage {
                    if self.board.borrow().archived {
                        self.notice(ToastKind::Info, "阶段已归档，仅供查看");
                    } else {
                        self.board_form("rename", value);
                    }
                } else if let Some(id) = id {
                    self.task_transition(crate::tasks::Transition::Open(id));
                }
            }
            "expand" => {
                if let Some(id) = id {
                    let expanded = !self
                        .board
                        .borrow()
                        .snapshot
                        .expanded
                        .contains(&id.to_string());
                    self.board_send(BoardCommand::Expand(id, expanded));
                }
            }
            "toggle" => {
                if let Some(id) = id {
                    let status = self
                        .board
                        .borrow()
                        .snapshot
                        .tasks
                        .iter()
                        .find(|t| t.id == id)
                        .and_then(|t| t.status);
                    // 复用现有任务状态确认，避免无确认完成含未完成子任务的父任务。
                    if status != Some(TaskStatus::Done)
                        && self
                            .board
                            .borrow()
                            .snapshot
                            .tasks
                            .iter()
                            .any(|t| t.parent_id == Some(id) && t.status != Some(TaskStatus::Done))
                    {
                        self.notice(
                            ToastKind::Warning,
                            "该任务包含未完成子任务，请通过任务详情或状态操作确认后完成",
                        );
                        return;
                    }
                    self.board_send(BoardCommand::Status(
                        id,
                        if status == Some(TaskStatus::Done) {
                            0
                        } else {
                            2
                        },
                    ));
                }
            }
            "archive" | "restore" => {
                if let Ok(id) = value.parse() {
                    self.board_send(BoardCommand::Archive(id, kind == "archive"));
                }
            }
            "delete-plan" => {
                if let Ok(id) = value.parse() {
                    self.board_send(BoardCommand::DeletePlan(id));
                }
            }
            "delete-keep" | "delete-cascade" => {
                if let Some(id) = id {
                    self.board_send(BoardCommand::Delete(id, kind == "delete-cascade"));
                }
            }
            "up" | "down" => {
                if let Some(id) = id {
                    self.board_shift(id, kind == "down");
                }
            }
            "plan-new" | "plan-edit" | "task-new" | "stage-new" | "move" | "import" => {
                self.board_form(kind, value)
            }
            _ => {}
        }
    }

    pub(super) fn board_reply(&self, id: u64, result: Result<BoardSnapshot, BoardError>) {
        if self.board.borrow().pending != Some(id) {
            return;
        }
        self.board.borrow_mut().pending = None;
        let _ = self.with_ui(|ui| ui.shell.component().set_board_busy(false));
        match result {
            Ok(snapshot) => {
                let changed = snapshot.auto_changed;
                let mut state = self.board.borrow_mut();
                state.selected = snapshot.selected;
                state.snapshot = snapshot;
                if state
                    .node
                    .is_some_and(|id| !state.snapshot.tasks.iter().any(|t| t.id == id))
                {
                    state.node = None;
                }
                state.hovered.clear();
                drop(state);
                if !self.board_page_visible() {
                    self.release_board();
                    return;
                }
                if !self.board.borrow().preserve_form {
                    let _ = self.with_ui(|ui| ui.shell.component().set_board_form_open(false));
                }
                self.today_dirty.set(true);
                self.detail_dirty.set(true);
                self.paint_board();
                if changed > 0 {
                    self.notice(
                        ToastKind::Info,
                        format!("已自动更新 {changed} 个上级任务的状态"),
                    );
                }
                let from_detail = self.board.borrow_mut().from_detail.take();
                if let Some(id) = from_detail {
                    self.board_form("move", &id.to_string());
                    let _ = self.with_ui(|ui| ui.shell.component().set_board_form_open(true));
                }
            }
            Err(error) => {
                self.cancel_board_hover();
                if let BoardError::Committed { selected, .. } = error {
                    self.board.borrow_mut().selected = selected;
                    let _ = self.with_ui(|ui| {
                        let w = ui.shell.component();
                        w.set_board_form_open(false);
                        w.set_board_error(
                            "操作已保存，但重新加载失败。请点击刷新，不要重复提交。".into(),
                        );
                    });
                    return;
                }
                if let BoardError::Dependencies(count) = error {
                    let _ = self.with_ui(|ui| {
                        ui.shell
                            .component()
                            .set_board_dependency_count(count as i32)
                    });
                    return;
                }
                let message = match error {
                    BoardError::Validation(m) => m,
                    BoardError::Plan(fastnote_store::PlanStoreError::Invalid) => {
                        "名称、描述或日期范围无效"
                    }
                    _ => "操作未完成，请重试；当前输入已保留",
                };
                let _ = self.with_ui(|ui| ui.shell.component().set_board_error(message.into()));
            }
        }
    }
}
