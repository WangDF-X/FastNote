use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{bounded, Sender};
use fastnote_core::{Clock, NaiveDate};
use fastnote_store::SqliteSettings;

use crate::clock::SystemClock;
use crate::desktop::data::{DataOperation, TaskKind};

use super::{report, Jobs, Reply, Request};

impl Jobs {
    pub(super) fn failed_start_notice(
        &mut self,
        kind: TaskKind,
        store: Option<&SqliteSettings>,
    ) -> bool {
        if kind != TaskKind::Routine {
            return true;
        }
        self.retry_at = Instant::now() + Duration::from_secs(30);
        self.failure_notice(store, SystemClock.today())
    }
    pub(super) fn failure_notice(
        &mut self,
        store: Option<&SqliteSettings>,
        today: NaiveDate,
    ) -> bool {
        let notify = store.and_then(|store| store.claim_backup_failure_notice(today).inspect_err(|error| {
            tracing::warn!(phase = "backup_notice_marker", error_code = ?error.code(), log_id = error.log_id(), native_code = error.native_code());
        }).ok()).unwrap_or(self.failed_day.is_none_or(|last| last < today));
        self.failed_day = Some(self.failed_day.map_or(today, |last| last.max(today)));
        notify
    }

    pub(in crate::desktop::worker) fn maybe_routine(
        &mut self,
        store: &mut Option<SqliteSettings>,
        path: Option<&Path>,
        idle: bool,
        replies: &Sender<Reply>,
        wake: &Arc<dyn Fn() + Send + Sync>,
    ) -> bool {
        if !self.routine
            || self.active()
            || !idle
            || self.replaced
            || self.prepared.is_some()
            || Instant::now() < self.retry_at
        {
            return true;
        }
        let Some(current) = store.as_ref() else {
            return true;
        };
        self.suppressed |= current.migrated_on_open() || current.data_replaced_on_open();
        if self.suppressed {
            return true;
        }
        let today = SystemClock.today();
        let due = match current.routine_backup_state() {
            Ok(state) => state.due(today, self.suppressed, true),
            Err(error) => {
                self.retry_at = Instant::now() + Duration::from_secs(30);
                let notify = self.failure_notice(Some(current), today);
                return report(
                    replies,
                    wake,
                    Reply::DataStarted {
                        id: 0,
                        kind: TaskKind::Routine,
                        cancel: bounded(256).0,
                    },
                ) && report(
                    replies,
                    wake,
                    Reply::DataDone {
                        id: 0,
                        kind: TaskKind::Routine,
                        result: Err(error.into()),
                        notify,
                        residuals: Vec::new(),
                    },
                );
            }
        };
        if !due {
            return true;
        }
        let Some(path) = path else {
            return true;
        };
        let (cancel, receiver) = bounded(256);
        self.start(
            Request {
                id: 0,
                operation: DataOperation::Routine,
                cancel: receiver,
                canceler: cancel,
            },
            store,
            path,
            replies,
            wake,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_failure_notice_survives_a_new_kernel_and_falls_back_when_metadata_cannot_be_written() {
        let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let now = "2026-11-24T10:00:00Z".parse().unwrap();
        let store = SqliteSettings::open(&root.path().join("fake.db"), now).unwrap();
        let day: NaiveDate = "2026-11-24".parse().unwrap();
        let mut first = Jobs::new(true, false);
        assert!(first.failure_notice(Some(&store), day));
        let mut second = Jobs::new(true, false);
        assert!(!second.failure_notice(Some(&store), day));
        assert!(second.failure_notice(None, day.succ_opt().unwrap()));
        assert!(!second.failure_notice(None, day.succ_opt().unwrap()));
        let connection = rusqlite::Connection::open(root.path().join("fake.db")).unwrap();
        connection.execute_batch("CREATE TRIGGER reject_fake_notice BEFORE UPDATE ON app_meta WHEN NEW.key='managed_backup_notice_day' BEGIN SELECT RAISE(ABORT,'fake constraint'); END;").unwrap();
        let mut third = Jobs::new(true, false);
        assert!(third.failure_notice(Some(&store), day.succ_opt().unwrap()));
        assert!(!third.failure_notice(Some(&store), day.succ_opt().unwrap()));
    }
}
