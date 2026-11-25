use std::collections::HashMap;

use crossbeam_channel::Sender;
use fastnote_core::data::{BackupInfo, DataPhase, DataProgress};
use fastnote_store::data::BackupInventory;

use super::{DataOperation, DataSnapshot, TaskKind, TransferPreview};

pub(in crate::desktop) struct TaskState {
    pub id: u64,
    pub kind: TaskKind,
    pub progress: DataProgress,
    pub cancel: Sender<()>,
    pub cancel_requested: bool,
}

impl TaskState {
    pub fn cancelable(&self) -> bool {
        !matches!(
            self.progress.phase,
            DataPhase::Committing | DataPhase::Complete
        )
    }
    pub fn cancel(&mut self) -> bool {
        if !self.cancelable() {
            return false;
        }
        if !self.cancel_requested {
            self.cancel_requested = self.cancel.try_send(()).is_ok();
        }
        self.cancel_requested
    }
}

pub(in crate::desktop) struct DataSession {
    pub snapshot: Option<Box<DataSnapshot>>,
    pub inventory: Option<BackupInventory>,
    pub dirty: bool,
    pub inventory_dirty: bool,
    pub version: u64,
    pub reading: Option<(u64, bool, u64)>,
    pub pending_start: Option<TaskState>,
    pub active: Option<TaskState>,
    pub errors: HashMap<&'static str, String>,
    pub last_result: String,
    pub last_error: String,
    pub last_file: Option<std::path::PathBuf>,
    pub prepared: Option<(u64, BackupInfo)>,
    pub transfer: Option<TransferPreview>,
    pub pending_discard: Option<u64>,
    pub decision: Option<(String, Option<DataOperation>)>,
    pub permission: Option<String>,
    pub quit_after_cancel: bool,
    pub backup_page: usize,
    pub restart_failed: bool,
    pub reopen_failed: bool,
}

impl Default for DataSession {
    fn default() -> Self {
        Self {
            snapshot: None,
            inventory: None,
            dirty: true,
            inventory_dirty: true,
            version: 0,
            reading: None,
            pending_start: None,
            active: None,
            errors: HashMap::new(),
            last_result: String::new(),
            last_error: String::new(),
            last_file: None,
            prepared: None,
            transfer: None,
            pending_discard: None,
            decision: None,
            permission: None,
            quit_after_cancel: false,
            backup_page: 0,
            restart_failed: false,
            reopen_failed: false,
        }
    }
}

impl DataSession {
    pub(in crate::desktop) fn after_startup(residuals: Vec<std::path::PathBuf>) -> Self {
        let last_error = if residuals.is_empty() {
            String::new()
        } else {
            let paths = residuals
                .iter()
                .map(|path| path.to_string_lossy())
                .collect::<Vec<_>>()
                .join("\n");
            format!("数据替换结果已保留，但以下临时文件未能清理，请手动处理：\n{paths}")
        };
        Self {
            last_error,
            ..Default::default()
        }
    }
    pub(in crate::desktop) fn busy(&self) -> bool {
        self.active.is_some()
            || self.pending_start.is_some()
            || self.restart_failed
            || self.reopen_failed
    }
    pub(in crate::desktop) fn blocks(&self) -> bool {
        self.restart_failed
            || self.reopen_failed
            || self
                .active
                .as_ref()
                .is_some_and(|task| task.kind.blocking())
            || self
                .pending_start
                .as_ref()
                .is_some_and(|task| task.kind.blocking())
    }
    pub(super) fn task(&self) -> Option<&TaskState> {
        self.active.as_ref().or(self.pending_start.as_ref())
    }
    pub(super) fn invalidate(&mut self) {
        self.version = self.version.saturating_add(1);
        self.dirty = true;
        self.inventory_dirty = true;
    }
    pub(super) fn start(&mut self, id: u64, kind: TaskKind, cancel: Sender<()>) {
        let requested = self
            .pending_start
            .as_ref()
            .is_some_and(|pending| pending.id == id && pending.cancel_requested);
        if self.pending_start.as_ref().map(|pending| pending.id) == Some(id) {
            self.pending_start.take();
        }
        self.active = Some(TaskState {
            id,
            kind,
            progress: DataProgress::default(),
            cancel,
            cancel_requested: requested,
        });
    }
    pub(super) fn progress(&mut self, id: u64, progress: DataProgress) -> bool {
        let Some(active) = self.active.as_mut().filter(|active| active.id == id) else {
            return false;
        };
        active.progress = progress;
        true
    }
    pub(super) fn complete(&mut self, id: u64) -> bool {
        let mut matched = false;
        if self.active.as_ref().map(|active| active.id) == Some(id) {
            self.active.take();
            matched = true;
        }
        if self.pending_start.as_ref().map(|pending| pending.id) == Some(id) {
            self.pending_start.take();
            matched = true;
        }
        matched
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pending_request_cannot_clear_an_independent_authoritative_routine_job() {
        let (cancel, _) = crossbeam_channel::bounded(256);
        let mut session = DataSession {
            pending_start: Some(TaskState {
                id: 4,
                kind: TaskKind::ManualBackup,
                progress: DataProgress::default(),
                cancel: cancel.clone(),
                cancel_requested: false,
            }),
            ..Default::default()
        };
        session.start(0, TaskKind::Routine, cancel);
        assert!(session.complete(4));
        assert!(session.busy());
        assert_eq!(session.active.as_ref().unwrap().id, 0);
        assert!(!session.complete(99));
        assert!(!session.progress(
            99,
            DataProgress {
                phase: DataPhase::Committing,
                ..Default::default()
            }
        ));
    }

    #[test]
    fn test_commit_cannot_be_canceled_and_write_invalidations_survive_an_inflight_read() {
        let (sender, receiver) = crossbeam_channel::bounded(256);
        let mut session = DataSession::default();
        session.start(5, TaskKind::Restore, sender);
        assert!(session.blocks());
        session.progress(
            5,
            DataProgress {
                phase: DataPhase::Committing,
                percent: 98,
                ..Default::default()
            },
        );
        assert!(!session.active.as_mut().unwrap().cancel());
        assert!(receiver.is_empty());
        session.reading = Some((8, false, session.version));
        session.invalidate();
        assert!(session.version > session.reading.unwrap().2);
        assert!(session.dirty && session.inventory_dirty);
        session.complete(5);
        assert!(!session.blocks());
    }

    #[test]
    fn test_pending_restore_blocks_routes_even_when_a_routine_job_wins_the_start_race() {
        let (cancel, _) = crossbeam_channel::bounded(256);
        let mut session = DataSession {
            pending_start: Some(TaskState {
                id: 5,
                kind: TaskKind::Restore,
                progress: Default::default(),
                cancel: cancel.clone(),
                cancel_requested: false,
            }),
            ..Default::default()
        };
        session.start(0, TaskKind::Routine, cancel);
        assert!(session.blocks());
        assert!(session.complete(5));
        assert!(!session.blocks());
        assert!(session.busy());
    }

    #[test]
    fn test_cancel_is_idempotent_and_the_start_reply_keeps_a_pending_cancel() {
        let (cancel, receiver) = crossbeam_channel::bounded(256);
        let mut session = DataSession {
            pending_start: Some(TaskState {
                id: 5,
                kind: TaskKind::ManualBackup,
                progress: Default::default(),
                cancel: cancel.clone(),
                cancel_requested: false,
            }),
            ..Default::default()
        };
        assert!(session.pending_start.as_mut().unwrap().cancel());
        assert!(session.pending_start.as_mut().unwrap().cancel());
        assert_eq!(receiver.len(), 1);
        session.start(5, TaskKind::ManualBackup, cancel);
        assert!(session.active.as_ref().unwrap().cancel_requested);
        assert!(session.complete(5));
        assert!(!session.progress(5, DataProgress::default()));
    }

    #[test]
    fn test_restart_failures_and_cleanup_details_survive_without_a_page_or_task() {
        let mut session =
            DataSession::after_startup(vec![std::path::PathBuf::from("C:\\fake\\.fastnote-1.tmp")]);
        assert!(session.last_error.contains("C:\\fake\\.fastnote-1.tmp"));
        session.restart_failed = true;
        assert!(session.blocks() && session.busy());
        session.restart_failed = false;
        session.reopen_failed = true;
        assert!(session.blocks() && session.busy());
        assert!(session.active.is_none() && session.pending_start.is_none());
    }

    #[test]
    fn test_import_blocks_navigation_but_export_and_readonly_previews_do_not() {
        for kind in [
            TaskKind::PrepareExport,
            TaskKind::Export,
            TaskKind::InspectImport,
            TaskKind::Import,
        ] {
            let (sender, receiver) = crossbeam_channel::bounded(256);
            let mut session = DataSession::default();
            session.start(5, kind, sender);
            assert_eq!(session.blocks(), kind == TaskKind::Import);
            assert!(session.busy());
            session.progress(
                5,
                DataProgress {
                    phase: DataPhase::Committing,
                    percent: 98,
                    ..Default::default()
                },
            );
            assert!(!session.active.as_mut().unwrap().cancel());
            assert!(receiver.is_empty());
        }
    }
}
