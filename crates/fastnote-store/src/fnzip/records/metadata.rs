use rusqlite::Connection;

use crate::data::{DataError, DataTaskControl};

use super::super::format::{Attachment, Folder, Journal, Note, Setting};

pub(super) fn folders(
    connection: &Connection,
    control: &mut DataTaskControl,
) -> Result<Vec<Folder>, DataError> {
    super::rows(
        connection,
        "SELECT id,parent_id,name,created_at,updated_at FROM note_folders ORDER BY id",
        control,
        |row| {
            Ok(Folder {
                id: row.get(0)?,
                parent_id: row.get(1)?,
                name: row.get(2)?,
                path: String::new(),
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
            })
        },
    )
}

pub(super) fn notes(
    connection: &Connection,
    control: &mut DataTaskControl,
) -> Result<Vec<Note>, DataError> {
    super::rows(
        connection,
        "SELECT id,folder_id,name,converted_task_id,created_at,updated_at FROM notes ORDER BY id",
        control,
        |row| {
            Ok(Note {
                id: row.get(0)?,
                folder_id: row.get(1)?,
                name: row.get(2)?,
                path: String::new(),
                converted_task_id: row.get(3)?,
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
            })
        },
    )
}

pub(super) fn journals(
    connection: &Connection,
    control: &mut DataTaskControl,
) -> Result<Vec<Journal>, DataError> {
    super::rows(
        connection,
        "SELECT id,entry_date,created_at,updated_at FROM journal_entries ORDER BY entry_date",
        control,
        |row| {
            Ok(Journal {
                id: row.get(0)?,
                entry_date: row.get(1)?,
                path: String::new(),
                created_at: row.get(2)?,
                updated_at: row.get(3)?,
            })
        },
    )
}

pub(super) fn attachments(
    connection: &Connection,
    control: &mut DataTaskControl,
) -> Result<Vec<Attachment>, DataError> {
    super::rows(connection, "SELECT id,entry_date,position,media_type,width,height,byte_size,created_at FROM journal_attachments ORDER BY entry_date,position,id", control, |row| Ok(Attachment { id: row.get(0)?, entry_date: row.get(1)?, position: row.get(2)?, path: String::new(), media_type: row.get(3)?, width: row.get(4)?, height: row.get(5)?, byte_size: row.get(6)?, created_at: row.get(7)? }))
}

pub(super) fn settings(
    connection: &Connection,
    control: &mut DataTaskControl,
) -> Result<Vec<Setting>, DataError> {
    let keys = super::super::settings::PORTABLE_KEYS
        .into_iter()
        .chain(
            fastnote_core::ShortcutCommand::ALL
                .into_iter()
                .map(|command| command.key()),
        )
        .map(|key| format!("'{key}'"))
        .collect::<Vec<_>>()
        .join(",");
    let sql =
        format!("SELECT key,value,updated_at FROM app_settings WHERE key IN ({keys}) ORDER BY key");
    super::rows(connection, &sql, control, |row| {
        Ok(Setting {
            key: row.get(0)?,
            value: row.get(1)?,
            updated_at: row.get(2)?,
        })
    })
}
