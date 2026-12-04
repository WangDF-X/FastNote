//! SQLite storage adapters for FastNote.

mod backup;
pub mod board;
pub mod data;
mod database;
mod error;
pub mod fnzip;
mod journal;
mod migrations;
mod notes;
mod plans;
mod revision;
mod settings;
mod tasks;

pub use error::StoreError;
pub use journal::JournalStoreError;
pub use notes::NoteStoreError;
pub use plans::{PlanRecord, PlanStoreError};
pub use settings::SqliteSettings;
pub use tasks::TaskStoreError;
