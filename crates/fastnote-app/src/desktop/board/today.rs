use std::rc::Rc;

use fastnote_core::{TaskId, TaskKind};
use fastnote_store::board::{BoardCommand, BoardError, BoardSnapshot};
use fastnote_ui::{MainWindow, ToastKind};

use super::super::runtime::Runtime;

#[derive(Default)]
pub(super) struct TodayBoardSession {
    parent: Option<TaskId>,
    pending: Option<(u64, bool)>,
}

impl Runtime {
    pub(super) fn connect_today_board(self: &Rc<Self>, window: &MainWindow) {
        window.on_today_expand({
            let weak = self.ui_target();
            move |id| {
                if let Some(runtime) = weak.upgrade() {
                    runtime.today_expand(id.as_str());
                }
            }
        });
        window.on_today_context({
            let weak = self.ui_target();
            move |kind, id, _title| {
                if kind == "add-child" {
                    if let Some(runtime) = weak.upgrade() {
                        runtime.open_today_subtask(id.as_str());
                    }
                }
            }
        });
        window.on_subtask_confirmed({
            let weak = self.ui_target();
            move |title| {
                if let Some(runtime) = weak.upgrade() {
                    runtime.add_today_child(title.to_string());
                }
            }
        });
        window.on_subtask_cancelled({
            let weak = self.ui_target();
            move || {
                if let Some(runtime) = weak.upgrade() {
                    if runtime.board.borrow().today.pending.is_none() {
                        runtime.board.borrow_mut().today.parent = None;
                        let _ = runtime.with_ui(|ui| ui.shell.component().set_subtask_open(false));
                    }
                }
            }
        });
    }

    fn today_expand(&self, value: &str) {
        let Ok(id) = value.parse::<TaskId>() else {
            return;
        };
        let expanded = {
            let tasks = self.tasks.borrow();
            let Some(today) = tasks.today.as_ref() else {
                return;
            };
            if !today
                .sections
                .iter()
                .flat_map(|s| s.items.iter())
                .chain(today.children.iter().flat_map(|group| group.items.iter()))
                .any(|t| t.id == id && t.context.child_total > 0)
            {
                return;
            }
            today.children.iter().any(|c| c.parent == id)
        };
        self.send_today_board(BoardCommand::Expand(id, !expanded), false);
    }

    fn open_today_subtask(&self, value: &str) {
        let Ok(id) = value.parse::<TaskId>() else {
            return;
        };
        if !self.task_kernel_available() || self.board.borrow().today.pending.is_some() {
            return;
        }
        let title = {
            let tasks = self.tasks.borrow();
            tasks.today.as_ref().and_then(|today| {
                today
                    .sections
                    .iter()
                    .flat_map(|s| s.items.iter())
                    .find(|t| {
                        t.id == id
                            && t.kind == TaskKind::Task
                            && !t.context.read_only
                            && t.context.parent_title.is_none()
                    })
                    .map(|t| t.title.clone())
            })
        };
        if let Some(title) = title {
            self.board.borrow_mut().today.parent = Some(id);
            let _ = self.with_ui(|ui| {
                let w = ui.shell.component();
                w.set_subtask_parent_title(title.into());
                w.set_subtask_title("".into());
                w.set_subtask_error("".into());
                w.set_subtask_busy(false);
                w.set_subtask_open(true);
            });
        }
    }

    fn add_today_child(&self, title: String) {
        let Some(parent) = self.board.borrow().today.parent else {
            return;
        };
        if title.trim().is_empty() || title.trim().chars().count() > 200 {
            let _ = self.with_ui(|ui| {
                ui.shell
                    .component()
                    .set_subtask_error("任务标题不能为空或过长".into())
            });
            return;
        }
        self.send_today_board(BoardCommand::AddChild { parent, title }, true);
    }

    fn send_today_board(&self, command: BoardCommand, adding: bool) {
        if !self.task_kernel_available() || self.board.borrow().today.pending.is_some() {
            return;
        }
        let id = self.next_id.get();
        self.next_id.set(id.saturating_add(1));
        if self.worker.board(id, command, false, None).is_err() {
            if adding {
                let _ = self.with_ui(|ui| {
                    ui.shell
                        .component()
                        .set_subtask_error("操作队列繁忙，请重试。".into())
                });
            } else {
                self.notice(ToastKind::Error, "操作队列繁忙，请重试");
            }
            return;
        }
        self.board.borrow_mut().today.pending = Some((id, adding));
        if adding {
            let _ = self.with_ui(|ui| {
                let w = ui.shell.component();
                w.set_subtask_busy(true);
                w.set_subtask_error("".into());
            });
        }
    }

    pub(super) fn today_board_reply_matches(&self, id: u64) -> bool {
        self.board
            .borrow()
            .today
            .pending
            .is_some_and(|(pending, _)| pending == id)
    }

    pub(super) fn today_board_reply(&self, result: Result<BoardSnapshot, BoardError>) {
        let Some((_, adding)) = self.board.borrow_mut().today.pending.take() else {
            return;
        };
        if adding {
            let _ = self.with_ui(|ui| ui.shell.component().set_subtask_busy(false));
        }
        let committed = matches!(result, Err(BoardError::Committed { .. }));
        match result {
            Ok(_) | Err(BoardError::Committed { .. }) => {
                if adding {
                    self.board.borrow_mut().today.parent = None;
                    let _ = self.with_ui(|ui| ui.shell.component().set_subtask_open(false));
                }
                self.today_dirty.set(true);
                self.detail_dirty.set(true);
                self.request_today();
                self.load_calendar();
                if self.board_page_visible() {
                    self.board_send(BoardCommand::Load);
                }
                if committed {
                    self.notice(ToastKind::Info, "操作已保存，但重新加载失败，请刷新查看");
                }
            }
            Err(error) => {
                let message = match error {
                    BoardError::Validation(message) => message,
                    _ => "操作未完成，请重试",
                };
                if adding {
                    let _ =
                        self.with_ui(|ui| ui.shell.component().set_subtask_error(message.into()));
                } else {
                    self.notice(ToastKind::Error, message);
                }
            }
        }
    }
}
