use std::path::PathBuf;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use crossbeam_channel::{bounded, Receiver, Sender, TrySendError};
use fastnote_core::{
    Command as TaskCommand, CommandResult, DeliveryOutcome, DesktopSetting, DesktopSettings,
    DispatchResult, JournalCommand, JournalCommandResult, NaiveDate, NoteCommand,
    NoteCommandResult, Query, QueryResult, ReminderIntent, ReminderRecheck,
};
use fastnote_store::{JournalStoreError, NoteStoreError, StoreError, TaskStoreError};

use crate::journal::{JournalRead, JournalReadResult};
use crate::notes::{NoteRead, NoteReadResult};

mod board;
#[cfg(test)]
mod board_tests;
mod data;
mod dispatch;
mod settings_queue;
mod storage;

use storage::{load_with_restore as load, next_command, save, timestamp};

pub(super) enum Command {
    DataRead {
        id: u64,
        backups: bool,
    },
    DataRun {
        id: u64,
        operation: super::data::DataOperation,
        cancel: Receiver<()>,
        canceler: Sender<()>,
    },
    DataDiscard {
        preparation: u64,
    },
    Idle,
    Board {
        id: u64,
        command: fastnote_store::board::BoardCommand,
        archived: bool,
        selected: Option<fastnote_core::PlanId>,
    },
    Save {
        id: u64,
        changes: Vec<DesktopSetting>,
        checkpoint: bool,
    },
    Reload,
    SettingsSave {
        id: u64,
        changes: Vec<DesktopSetting>,
        coalesce: bool,
    },
    Execute {
        id: u64,
        command: TaskCommand,
        source: &'static str,
    },
    Query {
        id: u64,
        query: Query,
    },
    NoteExecute {
        id: u64,
        command: NoteCommand,
    },
    NoteQuery {
        id: u64,
        query: NoteRead,
    },
    JournalExecute {
        id: u64,
        command: JournalCommand,
    },
    JournalQuery {
        id: u64,
        read: JournalRead,
    },
    JournalAddImage {
        id: u64,
        entry_date: NaiveDate,
        source: std::path::PathBuf,
    },
    ReminderDispatch {
        id: u64,
        now: fastnote_core::DateTime<fastnote_core::Utc>,
    },
    ReminderValidate {
        id: u64,
        intents: Vec<ReminderIntent>,
    },
    ReminderSettle {
        id: u64,
        delivery_id: String,
        outcome: DeliveryOutcome,
        now: fastnote_core::DateTime<fastnote_core::Utc>,
    },
    ReminderNextDue {
        id: u64,
    },
    ReminderResync {
        id: u64,
        now: fastnote_core::DateTime<fastnote_core::Utc>,
    },
    Stop,
}

pub(super) enum Reply {
    DataRead {
        id: u64,
        result: Result<Box<super::data::DataSnapshot>, fastnote_store::data::DataError>,
    },
    DataStarted {
        id: u64,
        kind: super::data::TaskKind,
        cancel: Sender<()>,
    },
    DataProgress {
        id: u64,
        progress: fastnote_core::data::DataProgress,
    },
    DataDone {
        id: u64,
        kind: super::data::TaskKind,
        result: Result<super::data::DataResult, fastnote_store::data::DataError>,
        notify: bool,
        residuals: Vec<PathBuf>,
    },
    DiskSpace(Option<u64>),
    DataCleanup(Vec<PathBuf>),
    DataRecovered {
        imported: bool,
    },
    Board {
        id: u64,
        result: Result<fastnote_store::board::BoardSnapshot, fastnote_store::board::BoardError>,
    },
    Loaded(Result<Box<DesktopSettings>, StoreError>),
    SettingsSaved {
        id: u64,
        result: Result<(), StoreError>,
    },
    SettingSuperseded {
        id: u64,
    },
    Saved {
        id: u64,
        result: Result<(), StoreError>,
    },
    Executed {
        id: u64,
        result: Result<CommandResult, TaskStoreError>,
    },
    Queried {
        id: u64,
        result: Result<QueryResult, TaskStoreError>,
    },
    NoteExecuted {
        id: u64,
        result: Result<NoteCommandResult, NoteStoreError>,
    },
    NoteQueried {
        id: u64,
        result: Result<NoteReadResult, NoteStoreError>,
    },
    JournalExecuted {
        id: u64,
        result: Result<JournalCommandResult, JournalStoreError>,
    },
    JournalQueried {
        id: u64,
        result: Result<JournalReadResult, JournalStoreError>,
    },
    ReminderDispatched {
        _id: u64,
        result: Result<DispatchResult, TaskStoreError>,
    },
    ReminderValidated {
        _id: u64,
        result: Result<ReminderRecheck, TaskStoreError>,
    },
    ReminderSettled {
        _id: u64,
        result: Result<(), TaskStoreError>,
    },
    ReminderNextDue {
        _id: u64,
        result: Result<Option<fastnote_core::DateTime<fastnote_core::Utc>>, TaskStoreError>,
    },
    ReminderResynced {
        _id: u64,
        result: Result<u64, TaskStoreError>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SendError {
    Full,
    Stopped,
}

pub(super) struct DbWorker {
    commands: Option<Sender<Command>>,
    replies: Option<Receiver<Reply>>,
    thread: Option<JoinHandle<()>>,
}

impl DbWorker {
    pub(super) fn board(
        &self,
        id: u64,
        command: fastnote_store::board::BoardCommand,
        archived: bool,
        selected: Option<fastnote_core::PlanId>,
    ) -> Result<(), SendError> {
        self.send(Command::Board {
            id,
            command,
            archived,
            selected,
        })
    }
    #[cfg(test)]
    pub(super) fn spawn(
        path: Option<PathBuf>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, std::io::Error> {
        Self::spawn_configured(path, wake, false, false)
    }

    pub(super) fn spawn_desktop(
        wake: Arc<dyn Fn() + Send + Sync>,
        restored: bool,
    ) -> Result<Self, std::io::Error> {
        Self::spawn_configured(None, wake, true, restored)
    }

    fn spawn_configured(
        path: Option<PathBuf>,
        wake: Arc<dyn Fn() + Send + Sync>,
        routine: bool,
        suppressed: bool,
    ) -> Result<Self, std::io::Error> {
        let (command_tx, command_rx) = bounded(256);
        let (reply_tx, reply_rx) = bounded(256);
        let thread = thread::Builder::new()
            .name("fastnote-db".to_owned())
            .spawn(move || {
                dispatch::work(path, command_rx, reply_tx, wake, routine, suppressed);
            })?;
        Ok(Self {
            commands: Some(command_tx),
            replies: Some(reply_rx),
            thread: Some(thread),
        })
    }

    pub(super) fn save(
        &self,
        id: u64,
        changes: Vec<DesktopSetting>,
        checkpoint: bool,
    ) -> Result<(), SendError> {
        self.send(Command::Save {
            id,
            changes,
            checkpoint,
        })
    }

    pub(super) fn reload(&self) -> Result<(), SendError> {
        self.send(Command::Reload)
    }

    pub(super) fn data_read(&self, id: u64, backups: bool) -> Result<(), SendError> {
        self.send(Command::DataRead { id, backups })
    }
    pub(super) fn data_run(
        &self,
        id: u64,
        operation: super::data::DataOperation,
        cancel: Receiver<()>,
        canceler: Sender<()>,
    ) -> Result<(), SendError> {
        self.send(Command::DataRun {
            id,
            operation,
            cancel,
            canceler,
        })
    }
    pub(super) fn data_discard(&self, preparation: u64) -> Result<(), SendError> {
        self.send(Command::DataDiscard { preparation })
    }

    pub(super) fn save_setting(
        &self,
        id: u64,
        changes: Vec<DesktopSetting>,
        coalesce: bool,
    ) -> Result<(), SendError> {
        self.send(Command::SettingsSave {
            id,
            changes,
            coalesce,
        })
    }

    pub(super) fn execute(
        &self,
        id: u64,
        command: TaskCommand,
        source: &'static str,
    ) -> Result<(), SendError> {
        self.send(Command::Execute {
            id,
            command,
            source,
        })
    }

    pub(super) fn query(&self, id: u64, query: Query) -> Result<(), SendError> {
        self.send(Command::Query { id, query })
    }

    pub(super) fn note_execute(&self, id: u64, command: NoteCommand) -> Result<(), SendError> {
        self.send(Command::NoteExecute { id, command })
    }

    pub(super) fn note_query(&self, id: u64, query: NoteRead) -> Result<(), SendError> {
        self.send(Command::NoteQuery { id, query })
    }

    pub(super) fn journal_execute(
        &self,
        id: u64,
        command: JournalCommand,
    ) -> Result<(), SendError> {
        self.send(Command::JournalExecute { id, command })
    }

    pub(super) fn journal_query(&self, id: u64, read: JournalRead) -> Result<(), SendError> {
        self.send(Command::JournalQuery { id, read })
    }

    pub(super) fn journal_add_image(
        &self,
        id: u64,
        entry_date: NaiveDate,
        source: std::path::PathBuf,
    ) -> Result<(), SendError> {
        self.send(Command::JournalAddImage {
            id,
            entry_date,
            source,
        })
    }

    pub(super) fn dispatch_reminders(
        &self,
        id: u64,
        now: fastnote_core::DateTime<fastnote_core::Utc>,
    ) -> Result<(), SendError> {
        self.send(Command::ReminderDispatch { id, now })
    }

    pub(super) fn validate_reminders(
        &self,
        id: u64,
        intents: Vec<ReminderIntent>,
    ) -> Result<(), SendError> {
        self.send(Command::ReminderValidate { id, intents })
    }

    pub(super) fn settle_reminder(
        &self,
        id: u64,
        delivery_id: String,
        outcome: DeliveryOutcome,
        now: fastnote_core::DateTime<fastnote_core::Utc>,
    ) -> Result<(), SendError> {
        self.send(Command::ReminderSettle {
            id,
            delivery_id,
            outcome,
            now,
        })
    }

    pub(super) fn reminder_next_due(&self, id: u64) -> Result<(), SendError> {
        self.send(Command::ReminderNextDue { id })
    }

    pub(super) fn resync_reminders(
        &self,
        id: u64,
        now: fastnote_core::DateTime<fastnote_core::Utc>,
    ) -> Result<(), SendError> {
        self.send(Command::ReminderResync { id, now })
    }

    fn send(&self, command: Command) -> Result<(), SendError> {
        let Some(sender) = &self.commands else {
            return Err(SendError::Stopped);
        };
        sender.try_send(command).map_err(|error| match error {
            TrySendError::Full(_) => SendError::Full,
            TrySendError::Disconnected(_) => SendError::Stopped,
        })
    }

    pub(super) fn try_reply(&self) -> Option<Reply> {
        self.replies
            .as_ref()
            .and_then(|receiver| receiver.try_recv().ok())
    }
}

impl Drop for DbWorker {
    fn drop(&mut self) {
        // 先断开结果接收端，防止工作线程堵在满结果队列、UI 又堵在 join。
        self.replies.take();
        if let Some(sender) = self.commands.take() {
            let _ = sender.try_send(Command::Stop);
        }
        if let Some(thread) = self.thread.take() {
            if thread.join().is_err() {
                tracing::error!("database thread panicked during shutdown");
            }
        }
    }
}

fn report(sender: &Sender<Reply>, wake: &Arc<dyn Fn() + Send + Sync>, reply: Reply) -> bool {
    if sender.send(reply).is_err() {
        return false;
    }
    wake();
    true
}

#[cfg(test)]
mod tests;
