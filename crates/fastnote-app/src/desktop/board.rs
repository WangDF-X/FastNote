//! 独立计划板 spike：页面操作经有界 DB 通道持久化。

mod forms;
mod lifetime;
mod move_dialog;
mod projection;
mod render;
mod shortcuts;
mod summary;
mod today;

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
    pub pending: Option<u64>,
    pub visible_ids: Vec<TaskId>,
    pub preserve_form: bool,
    pub last_command: Option<BoardCommand>,
    pub hovered: Vec<String>,
    shortcut_stage: Option<(PlanId, TaskId)>,
    move_dialog: move_dialog::MoveSession,
    today: today::TodayBoardSession,
}

impl Runtime {
    pub(super) fn connect_board(self: &Rc<Self>) {
        let _ = self.with_ui(|ui| {
            let window = ui.shell.component();
            window.on_board_new_current({
                let target = self.ui_target();
                move || {
                    if let Some(runtime) = target.upgrade() {
                        runtime.board_new_current();
                    }
                }
            });
            self.connect_move_dialog(window);
            self.connect_today_board(window);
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
        if matches!(kind, "open" | "expand" | "select-stage") {
            self.track_board_stage(value);
        }
        match kind {
            "repaint" => self.paint_board(),
            "select-stage" => {}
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
            "status-0" | "status-1" | "status-2" => {
                if let Some(id) = id {
                    let index = match kind {
                        "status-0" => 0,
                        "status-1" => 1,
                        _ => 2,
                    };
                    self.select_task_status(id, index);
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
                if kind != "back" {
                    state.archived = kind == "archived";
                }
                drop(state);
                self.board_send(BoardCommand::Load);
            }
            "open" if self.board.borrow().selected.is_none() => {
                self.board.borrow_mut().selected = value.parse().ok();
                self.board_send(BoardCommand::Load);
            }
            "dates" => {
                if let Some(id) = id {
                    self.task_transition(crate::tasks::Transition::OpenDates(id));
                }
            }
            "delete-task" => {
                if let Some(id) = id {
                    self.task_transition(crate::tasks::Transition::Delete(id));
                }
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
                    if let Some(status) = status {
                        self.task_transition(crate::tasks::Transition::Status {
                            id,
                            status: if status == TaskStatus::Done {
                                TaskStatus::Todo
                            } else {
                                TaskStatus::Done
                            },
                            confirmed: false,
                        });
                    }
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
            "move" => self.open_board_move(value),
            "plan-new" | "plan-edit" | "task-new" | "stage-new" | "import" | "rename" => {
                self.board_form(kind, value)
            }
            _ => {}
        }
    }

    pub(super) fn board_reply(self: &Rc<Self>, id: u64, result: Result<BoardSnapshot, BoardError>) {
        if self.today_board_reply_matches(id) {
            self.today_board_reply(result);
            return;
        }
        if self.move_reply_matches(id) {
            self.move_reply(result);
            return;
        }
        if self.board.borrow().pending != Some(id) {
            return;
        }
        self.board.borrow_mut().pending = None;
        let _ = self.with_ui(|ui| ui.shell.component().set_board_busy(false));
        match result {
            Ok(snapshot) => {
                let changed = snapshot.auto_changed;
                let paused = snapshot.reminders_paused;
                let mut state = self.board.borrow_mut();
                state.selected = snapshot.selected;
                state.snapshot = snapshot;
                state.hovered.clear();
                drop(state);
                if paused > 0 {
                    // 归档在工作线程事务内完成，主线程只重设调度游标并刷新详情。
                    self.schedule_reminder_wakeup();
                    self.detail_dirty.set(true);
                }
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
                if paused > 0 {
                    self.notice(
                        ToastKind::Info,
                        format!("已归档计划，并暂停 {paused} 个提醒"),
                    );
                }
            }
            Err(error) => {
                self.cancel_board_hover();
                if let BoardError::Committed { selected, .. } = error {
                    self.board.borrow_mut().selected = selected;
                    let _ = self.with_ui(|ui| ui.shell.component().set_board_form_open(false));
                    self.notice(
                        ToastKind::Error,
                        "操作已保存，但重新加载失败。请点击刷新，不要重复提交。",
                    );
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
                let form_open = self
                    .with_ui(|ui| ui.shell.component().get_board_form_open())
                    .unwrap_or(false);
                if form_open {
                    let _ = self.with_ui(|ui| ui.shell.component().set_board_error(message.into()));
                } else {
                    self.notice(ToastKind::Error, message);
                }
            }
        }
    }
}
