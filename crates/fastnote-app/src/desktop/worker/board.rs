use std::path::Path;
use std::time::Instant;

use fastnote_core::PlanId;
use fastnote_store::board::{BoardCommand, BoardError, BoardSnapshot};
use fastnote_store::{PlanStoreError, SqliteSettings, StoreError};

fn storage(error: &BoardError) -> Option<&StoreError> {
    match error {
        BoardError::Task(error) => error.storage_error(),
        BoardError::Plan(PlanStoreError::Storage(error)) => Some(error),
        BoardError::Committed { source, .. } => storage(source),
        _ => None,
    }
}

pub(super) fn execute(
    store: Option<&mut SqliteSettings>,
    path: Option<&Path>,
    command: BoardCommand,
    archived: bool,
    selected: Option<PlanId>,
) -> Result<BoardSnapshot, BoardError> {
    let started = Instant::now();
    let now = super::timestamp();
    let local = now.with_timezone(&chrono::Local).naive_local();
    let result = store
        .ok_or(BoardError::Validation("数据库尚未就绪"))
        .and_then(|store| store.board_execute_at(command, archived, selected, now, local));
    if let Err(error) = &result {
        if let Some(error) = storage(error) {
            crate::logging::storage_error(path, "plan_board", error);
        } else {
            tracing::info!(
                phase = "plan_board_rejected",
                "plan board operation requires correction or confirmation"
            );
        }
    }
    if started.elapsed().as_millis() > 50 {
        tracing::warn!(
            elapsed_ms = started.elapsed().as_millis() as u64,
            "plan board operation slow"
        );
    }
    result
}
