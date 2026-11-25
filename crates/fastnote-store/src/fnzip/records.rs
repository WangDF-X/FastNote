use fastnote_core::{DateTime, Utc};
use rusqlite::{Connection, Row};

use crate::data::{DataError, DataTaskControl};

use super::format::{Bundle, Manifest, Reminders, VERSION};

mod metadata;
pub(super) mod payloads;
mod structural;

fn rows<T>(
    connection: &Connection,
    sql: &str,
    control: &mut DataTaskControl,
    map: impl Fn(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, DataError> {
    let mut statement = connection.prepare(sql)?;
    let mut query = statement.query([])?;
    let mut result = Vec::new();
    while let Some(row) = query.next()? {
        control.check()?;
        if result.len() as u64 >= super::limits::ENTRIES {
            return Err(super::invalid());
        }
        result.push(map(row)?);
    }
    Ok(result)
}

pub(super) fn load(
    connection: &Connection,
    now: DateTime<Utc>,
    control: &mut DataTaskControl,
) -> Result<Bundle, DataError> {
    let counts = crate::backup::write::counts(connection, crate::migrations::CURRENT_VERSION)?;
    super::validate::capacity(&counts)?;
    let mut bundle = Bundle {
        manifest: Manifest {
            format_version: VERSION,
            fastnote_version: env!("CARGO_PKG_VERSION").to_owned(),
            exported_at: now.to_rfc3339(),
            counts,
            note_folders: metadata::folders(connection, control)?,
            notes: metadata::notes(connection, control)?,
            journals: metadata::journals(connection, control)?,
            attachments: metadata::attachments(connection, control)?,
        },
        plans: structural::plans(connection, control)?,
        tasks: structural::tasks(connection, control)?,
        dependencies: structural::dependencies(connection, control)?,
        reminders: Reminders {
            rules: structural::reminders(connection, control)?,
            deliveries: structural::deliveries(connection, control)?,
        },
        settings: metadata::settings(connection, control)?,
    };
    super::mapping::assign(&mut bundle.manifest, control)?;
    Ok(bundle)
}
