//! 唯一写连接临时移交一个短任务线程；普通读取由只读连接服务，写命令有界排队。

use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;

use crossbeam_channel::{bounded, Receiver, Sender};
use fastnote_core::NaiveDate;
use fastnote_store::data::{DataError, DataErrorCode, DataTaskControl};
use fastnote_store::SqliteSettings;

use crate::desktop::data::{DataOperation, DataResult, DataSnapshot, TaskKind};

use super::{report, Command, Reply};

mod preparation;
mod routine;
mod run;
mod start;
use preparation::Prepared;
pub(super) use run::resolve_local;
#[cfg(test)]
mod tests;

pub(super) struct Completed {
    id: u64,
    kind: TaskKind,
    store: Option<SqliteSettings>,
    result: Result<(DataResult, Option<Prepared>), DataError>,
    residuals: Vec<std::path::PathBuf>,
}

struct Active {
    done: Receiver<Completed>,
    thread: JoinHandle<()>,
    cancel: Sender<()>,
    blocking: bool,
}

pub(super) struct Request {
    pub id: u64,
    pub operation: DataOperation,
    pub cancel: Receiver<()>,
    pub canceler: Sender<()>,
}

pub(super) struct Jobs {
    active: Option<Active>,
    prepared: Option<(u64, Prepared)>,
    routine: bool,
    suppressed: bool,
    failed_day: Option<NaiveDate>,
    retry_at: std::time::Instant,
    replaced: bool,
}

impl Jobs {
    pub(super) fn new(routine: bool, suppressed: bool) -> Self {
        Self {
            active: None,
            prepared: None,
            routine,
            suppressed,
            failed_day: None,
            retry_at: std::time::Instant::now(),
            replaced: false,
        }
    }
    pub(super) fn active(&self) -> bool {
        self.active.is_some()
    }
    pub(super) fn replaced(&self) -> bool {
        self.replaced
    }
    pub(super) fn allows_read(&self, command: &Command) -> bool {
        is_read(command)
            && (!self.active.as_ref().is_some_and(|active| active.blocking)
                || matches!(
                    command,
                    Command::DataRun { .. }
                        | Command::DataDiscard { .. }
                        | Command::Stop
                        | Command::Idle
                ))
    }
    pub(super) fn receiver(&self) -> Receiver<Completed> {
        self.active
            .as_ref()
            .map(|active| active.done.clone())
            .unwrap_or_else(crossbeam_channel::never)
    }
    pub(super) fn cancel(&self) {
        if let Some(active) = self.active.as_ref() {
            let _ = active.cancel.try_send(());
        }
    }

    pub(super) fn finish(
        &mut self,
        completed: Completed,
        store: &mut Option<SqliteSettings>,
        replies: &Sender<Reply>,
        wake: &Arc<dyn Fn() + Send + Sync>,
    ) -> bool {
        if let Some(active) = self.active.take() {
            if active.thread.join().is_err() {
                tracing::error!(phase = "data_task_join", "data worker panicked");
            }
        }
        store.take(); // 先关闭长任务期间的只读连接。
        *store = completed.store;
        let result = completed.result.map(|(result, prepared)| {
            if let Some(prepared) = prepared {
                self.prepared = Some((completed.id, prepared));
            }
            if matches!(result, DataResult::Restored | DataResult::Imported) {
                self.replaced = true;
                self.suppressed = true;
            }
            result
        });
        let mut notify = true;
        if let Err(error) = &result {
            if error.requires_restart() {
                self.replaced = true;
                self.suppressed = true;
            }
            tracing::warn!(phase = "data_task_failed", request_id = completed.id, error_code = ?error.code(), log_id = error.log_id(), native_code = error.storage_error().map_or(0, |error| error.native_code()));
            if completed.kind == TaskKind::Routine {
                self.retry_at = std::time::Instant::now() + std::time::Duration::from_secs(30);
            }
            if completed.kind == TaskKind::Routine && error.code() != DataErrorCode::Canceled {
                use fastnote_core::Clock;
                notify = self.failure_notice(store.as_ref(), crate::clock::SystemClock.today());
            }
        }
        report(
            replies,
            wake,
            Reply::DataDone {
                id: completed.id,
                kind: completed.kind,
                result,
                notify,
                residuals: completed.residuals,
            },
        )
    }

    pub(super) fn discard_prepared(&mut self, id: u64) -> Vec<std::path::PathBuf> {
        if self.prepared.as_ref().map(|(prepared, _)| *prepared) == Some(id) {
            if let Some((_, prepared)) = self.prepared.take() {
                return discard(prepared);
            }
        }
        Vec::new()
    }
}

fn rejected(
    id: u64,
    kind: TaskKind,
    cancel: Sender<()>,
    error: DataError,
    notify: bool,
    replies: &Sender<Reply>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) -> bool {
    report(replies, wake, Reply::DataStarted { id, kind, cancel })
        && report(
            replies,
            wake,
            Reply::DataDone {
                id,
                kind,
                result: Err(task_error(kind, error)),
                notify,
                residuals: Vec::new(),
            },
        )
}

fn task_error(kind: TaskKind, error: DataError) -> DataError {
    let generic = matches!(
        error.code(),
        DataErrorCode::BackupFailed
            | DataErrorCode::BackupCorrupt
            | DataErrorCode::BackupInvalid
            | DataErrorCode::BackupVersion
            | DataErrorCode::RestoreFailed
    );
    match kind {
        TaskKind::PrepareExport | TaskKind::Export => match error.code() {
            DataErrorCode::ImportTooLarge => error.recode(DataErrorCode::ExportTooLarge),
            DataErrorCode::ImportFormat
            | DataErrorCode::ImportValidation
            | DataErrorCode::ImportVersion => error.recode(DataErrorCode::ExportFailed),
            _ if generic => error.recode(DataErrorCode::ExportFailed),
            _ => error,
        },
        TaskKind::InspectImport | TaskKind::Import if generic => {
            error.recode(DataErrorCode::ImportFailed)
        }
        _ => error,
    }
}

impl Drop for Jobs {
    fn drop(&mut self) {
        self.cancel();
        if let Some(active) = self.active.take() {
            // 通道接收本次结果后再 join；DataTaskControl 在 UI 断开时安全取消未提交工作。
            if let Ok(completed) = active.done.recv() {
                if let Ok((_, Some(prepared))) = completed.result {
                    discard(prepared);
                }
            }
            if active.thread.join().is_err() {
                tracing::error!(phase = "data_task_shutdown", "data task panicked");
            }
        }
        if let Some((_, prepared)) = self.prepared.take() {
            discard(prepared);
        }
    }
}

fn discard(prepared: Prepared) -> Vec<std::path::PathBuf> {
    match prepared.discard() {
        Ok(()) => Vec::new(),
        Err(error) => {
            tracing::warn!(phase = "restore_source_cleanup", error_code = ?error.code(), log_id = error.log_id(), native_code = error.storage_error().map_or(0, |error| error.native_code()));
            error.residual_paths().to_vec()
        }
    }
}

pub(super) fn read(
    store: Option<&SqliteSettings>,
    path: Option<&Path>,
    backups: bool,
) -> Result<Box<DataSnapshot>, DataError> {
    let store = store.ok_or_else(|| DataError::new(DataErrorCode::BackupFailed))?;
    let path = path.ok_or_else(|| DataError::new(DataErrorCode::PathInvalid))?;
    Ok(Box::new(DataSnapshot {
        usage: store.storage_usage(path),
        preferences: store.data_preferences()?,
        inventory: backups.then(|| store.backup_inventory()),
    }))
}

pub(super) fn report_recovered(
    store: Option<&SqliteSettings>,
    enabled: bool,
    replies: &Sender<Reply>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) -> bool {
    if let Some(current) = store.filter(|current| enabled && current.data_replaced_on_open()) {
        return report(
            replies,
            wake,
            Reply::DataRecovered {
                imported: current.imported_on_open(),
            },
        );
    }
    true
}

pub(super) fn is_read(command: &Command) -> bool {
    matches!(
        command,
        Command::Query { .. }
            | Command::NoteQuery { .. }
            | Command::JournalQuery { .. }
            | Command::DataRead { .. }
            | Command::DataRun { .. }
            | Command::DataDiscard { .. }
            | Command::Stop
            | Command::Idle
    ) || matches!(
        command,
        Command::Board {
            command: fastnote_store::board::BoardCommand::Load
                | fastnote_store::board::BoardCommand::Targets(_),
            ..
        }
    )
}
