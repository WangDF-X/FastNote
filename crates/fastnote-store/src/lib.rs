//! SQLite storage adapters for FastNote.

mod backup;
pub mod board;
mod database;
mod error;
mod journal;
mod migrations;
mod notes;
mod plans;
mod settings;
mod tasks;

pub use error::StoreError;
pub use journal::JournalStoreError;
pub use notes::NoteStoreError;
pub use plans::{PlanRecord, PlanStoreError};
pub use settings::SqliteSettings;
pub use tasks::TaskStoreError;
