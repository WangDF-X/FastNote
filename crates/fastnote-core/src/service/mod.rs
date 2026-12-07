//! 在注入仓储/时钟上执行统一业务规则。

mod journal;
mod note;
mod note_undo;
mod reminder;
mod task;

pub use journal::{JournalCommand, JournalCommandResult, JournalService};
pub use note::{NoteCommand, NoteCommandResult, NoteService};
pub use note_undo::{NoteUndoState, NoteUndoTicket};
pub use reminder::{
    DispatchResult, ReminderIntent, ReminderRecheck, ReminderService, DISPATCH_BATCH_LIMIT,
    FEED_WINDOW, LEDGER_RETENTION, MISSED_WINDOW,
};
pub use task::TaskService;
