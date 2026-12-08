//! Domain types and rules shared across FastNote crates.

pub mod command;
pub mod data;
pub mod derive;
pub mod desktop;
pub mod domain;
pub mod dto;
pub mod event;
pub mod ports;
pub mod query;
pub mod service;

pub use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Utc};
pub use command::Command;
pub use desktop::{
    actual_shortcut, capture_shortcut, is_valid_ball_opacity, is_valid_ball_size, is_valid_hotkey,
    is_valid_shortcut, resolve_shortcut, restore_ball, restore_main, shortcut_label, snap_ball,
    validate_shortcut, BallPosition, CloseBehavior, DesktopSetting, DesktopSettings,
    DisplayDensity, EntryMode, LogicalRect, Monitor, ResolvedGeometry, ShortcutCommand,
    ShortcutError, ThemeId, ThemeMode, WindowGeometry,
};
pub use domain::{
    journal_excerpt, note_excerpt, parse_task_date, parse_task_time, validate_attachment,
    validate_journal_content, validate_note_content, AttachmentError, DeliveryOutcome, IdError,
    ImageMediaType, JournalAttachment, JournalEntry, JournalError, Note, NoteError, NoteId,
    NotificationErrorCode, NotificationKind, NotificationOutcome, NotificationRequest,
    NotificationState, NotificationStatus, Patch, PlanId, Priority, Reminder, ReminderDelivery,
    ReminderError, ReminderFeedEntry, ReminderId, ReminderSchedule, ReminderState, Task, TaskError,
    TaskId, TaskKind, TaskPatch, TaskStatus, UpsertReminder, WarningCode,
    JOURNAL_ATTACHMENT_THUMB_EDGE, JOURNAL_ATTACHMENT_VIEW_EDGE, JOURNAL_EXCERPT_LENGTH,
    MAX_JOURNAL_ATTACHMENTS, MAX_JOURNAL_ATTACHMENT_BYTES, MAX_JOURNAL_ATTACHMENT_PIXELS,
    MAX_JOURNAL_LENGTH, MAX_NOTE_LENGTH,
};
pub use dto::{
    JournalAttachmentPayload, JournalImageUsage, JournalSummary, NoteDateGroup, NoteDetail,
    NoteFileEntry, NoteListPage, NoteListQuery, NoteSummary, TaskContext, TaskDetail, TaskSummary,
    TodayChildren, TodayPreferences, TodaySection, TodaySectionKind, TodaySort, TodayView,
};
pub use event::{AppEvent, CommandResult, ReminderOwner, TaskScope};
pub use ports::{
    ClaimOutcome, Clock, JournalRepository, NoteRepository, NotificationPort, ReminderRepository,
    SettingsRepository, StorageErrorCode, TaskClock, TaskRepository,
};
pub use query::{Query, QueryResult};
pub use service::{
    DispatchResult, JournalCommand, JournalCommandResult, JournalService, NoteCommand,
    NoteCommandResult, NoteService, NoteUndoState, NoteUndoTicket, ReminderIntent, ReminderRecheck,
    ReminderService, TaskService, DISPATCH_BATCH_LIMIT, FEED_WINDOW, LEDGER_RETENTION,
    MISSED_WINDOW,
};
