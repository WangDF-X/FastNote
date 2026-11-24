use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crossbeam_channel::{Receiver, RecvTimeoutError};
use fastnote_core::{
    DateTime, DesktopSetting, DesktopSettings, NaiveDateTime, NoteUndoState, SettingsRepository,
    TaskClock, Utc,
};
use fastnote_store::{SqliteSettings, StoreError};

use crate::logging::storage_error;

use super::Command;

pub(super) fn timestamp() -> DateTime<Utc> {
    SystemTime::now().into()
}

fn open(path: &mut Option<PathBuf>) -> Result<SqliteSettings, StoreError> {
    let resolved = match path {
        Some(path) => path.clone(),
        None => std::env::var_os("LOCALAPPDATA")
            .filter(|value| !value.is_empty())
            .map(|base| PathBuf::from(base).join("FastNote").join("fastnote.db"))
            .ok_or_else(|| {
                StoreError::from(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "LOCALAPPDATA unavailable",
                ))
            })
            .inspect_err(|error| storage_error(None, "resolve_database_path", error))?,
    };
    let result = SqliteSettings::open(&resolved, timestamp())
        .inspect_err(|error| storage_error(Some(&resolved), "open_database", error));
    *path = Some(resolved);
    result
}

fn load(
    path: &mut Option<PathBuf>,
) -> (Option<SqliteSettings>, Result<DesktopSettings, StoreError>) {
    match open(path) {
        Ok(store) => match store
            .load_desktop()
            .inspect_err(|error| storage_error(path.as_deref(), "load_settings", error))
        {
            Ok(settings) => (Some(store), Ok(settings)),
            Err(error) => (None, Err(error)),
        },
        Err(error) => (None, Err(error)),
    }
}

pub(super) fn load_with_restore(
    path: &mut Option<PathBuf>,
    baseline_pending: &mut bool,
) -> (Option<SqliteSettings>, Result<DesktopSettings, StoreError>) {
    load_with_baseline(
        path,
        baseline_pending,
        &crate::clock::SystemClock,
        super::data::resolve_local,
    )
}

fn load_with_baseline(
    path: &mut Option<PathBuf>,
    baseline_pending: &mut bool,
    clock: &impl TaskClock,
    resolve: impl Fn(NaiveDateTime) -> Option<DateTime<Utc>>,
) -> (Option<SqliteSettings>, Result<DesktopSettings, StoreError>) {
    let (mut store, mut result) = load(path);
    *baseline_pending |= store
        .as_ref()
        .is_some_and(SqliteSettings::data_replaced_on_open);
    if *baseline_pending {
        if let Some(current) = store.as_mut() {
            match current.reset_restored_reminders(clock, resolve) {
                Ok(()) => match current.complete_data_restart_startup() {
                    Ok(()) => *baseline_pending = false,
                    Err(error) => {
                        storage_error(path.as_deref(), "data_restart_marker", &error);
                        result = Err(error);
                        store.take();
                    }
                },
                Err(error) => {
                    storage_error(path.as_deref(), "restore_startup_baseline", &error);
                    result = Err(error);
                    store.take();
                }
            }
        }
    }
    (store, result)
}

#[cfg(test)]
mod tests;

pub(super) fn save(
    store: &mut Option<SqliteSettings>,
    path: Option<&Path>,
    changes: &[DesktopSetting],
    checkpoint: bool,
) -> Result<(), StoreError> {
    let store = store
        .as_mut()
        .ok_or_else(|| {
            StoreError::from(std::io::Error::new(
                std::io::ErrorKind::NotConnected,
                "settings store unavailable",
            ))
        })
        .inspect_err(|error| storage_error(path, "save_settings", error))?;
    store
        .save_desktop(changes, timestamp())
        .inspect_err(|error| storage_error(path, "save_settings", error))?;
    if checkpoint {
        store
            .checkpoint()
            .inspect_err(|error| storage_error(path, "checkpoint", error))?;
    }
    Ok(())
}

// NOTE-01 AC-10：到期清掉临时批次；最长 30 秒返还调度权供跨天自动备份判定。
pub(super) fn next_command(
    commands: &Receiver<Command>,
    store: &mut Option<SqliteSettings>,
    path: Option<&Path>,
    undo: &mut NoteUndoState,
) -> Option<Command> {
    crate::notes::expire(store.as_mut(), path, undo);
    let timeout = undo
        .ticket()
        .map(|ticket| {
            (ticket.expires_at - timestamp())
                .to_std()
                .unwrap_or(Duration::ZERO)
                .max(Duration::from_millis(10))
        })
        .unwrap_or(Duration::from_secs(30))
        .min(Duration::from_secs(30));
    match commands.recv_timeout(timeout) {
        Ok(command) => Some(command),
        Err(RecvTimeoutError::Disconnected) => None,
        Err(RecvTimeoutError::Timeout) => Some(Command::Idle),
    }
}
