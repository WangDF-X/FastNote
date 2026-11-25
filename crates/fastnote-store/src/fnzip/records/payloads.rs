use fastnote_core::data::ImportedImage;
use fastnote_core::{ImageMediaType, JournalAttachment};
use rusqlite::{Connection, OptionalExtension};

use crate::data::{DataError, DataErrorCode, DataTaskControl};

use super::super::{
    format::{Attachment, Bundle},
    invalid, limits,
};

pub(in crate::fnzip) fn text(
    connection: &Connection,
    table: &str,
    id: &str,
) -> Result<String, DataError> {
    let sql = match table {
        "notes" => "SELECT CASE WHEN length(CAST(content AS BLOB))<=65536 THEN content END FROM notes WHERE id=?1",
        "journal_entries" => "SELECT CASE WHEN length(CAST(content AS BLOB))<=65536 THEN content END FROM journal_entries WHERE id=?1",
        _ => return Err(invalid()),
    };
    connection
        .query_row(sql, [id], |row| row.get::<_, Option<String>>(0))
        .optional()?
        .ok_or_else(invalid)?
        .ok_or_else(|| DataError::new(DataErrorCode::ExportTooLarge))
}

pub(in crate::fnzip) fn image(connection: &Connection, id: &str) -> Result<Vec<u8>, DataError> {
    connection.query_row("SELECT CASE WHEN length(bytes)<=10485760 THEN bytes END FROM journal_attachment_data WHERE attachment_id=?1", [id], |row| row.get::<_, Option<Vec<u8>>>(0)).optional()?.ok_or_else(invalid)?.ok_or_else(|| DataError::new(DataErrorCode::ExportTooLarge))
}

pub(in crate::fnzip) fn validate_image(
    record: &Attachment,
    bytes: &[u8],
    processor: &mut impl FnMut(&[u8]) -> Result<ImportedImage, DataError>,
) -> Result<ImportedImage, DataError> {
    if bytes.len() != record.byte_size as usize
        || ImageMediaType::from_magic(bytes).map(|kind| kind.as_str())
            != Some(record.media_type.as_str())
    {
        return Err(invalid().at("日记图片", &record.id));
    }
    let image = processor(bytes).map_err(|error| error.at("日记图片", &record.id))?;
    if image.media_type.as_str() != record.media_type
        || image.width != record.width
        || image.height != record.height
        || ImageMediaType::from_magic(&image.thumbnail) != Some(ImageMediaType::Jpeg)
    {
        return Err(invalid().at("日记图片", &record.id));
    }
    JournalAttachment::new(
        record.id.clone(),
        super::super::validate::date(&record.entry_date)?,
        image.media_type,
        image.width,
        image.height,
        super::super::validate::timestamp(&record.created_at)?,
    )
    .with_data(bytes, &image.thumbnail)
    .map_err(|_| invalid().at("日记图片", &record.id))?;
    Ok(image)
}

pub(in crate::fnzip) fn validate_text(
    text: &str,
    journal: bool,
    has_images: bool,
) -> Result<(), DataError> {
    if text.len() as u64 > limits::MARKDOWN_BYTES {
        return Err(DataError::new(DataErrorCode::ImportTooLarge));
    }
    if journal {
        fastnote_core::validate_journal_content(text).map_err(|_| invalid())?;
        if text.trim().is_empty() && !has_images {
            return Err(invalid());
        }
    } else {
        fastnote_core::validate_note_content(text).map_err(|_| invalid())?;
    }
    Ok(())
}

pub(in crate::fnzip) fn check(
    connection: &Connection,
    bundle: &Bundle,
    processor: &mut impl FnMut(&[u8]) -> Result<ImportedImage, DataError>,
    control: &mut DataTaskControl,
) -> Result<u64, DataError> {
    let mut total = 0;
    let dates: std::collections::HashSet<_> = bundle
        .manifest
        .attachments
        .iter()
        .map(|attachment| attachment.entry_date.as_str())
        .collect();
    for note in &bundle.manifest.notes {
        control.check()?;
        let content = text(connection, "notes", &note.id)?;
        validate_text(&content, false, false).map_err(|error| error.at("小记", &note.id))?;
        limits::add(&mut total, content.len() as u64, limits::PAYLOAD_BYTES)?;
    }
    for journal in &bundle.manifest.journals {
        control.check()?;
        let content = text(connection, "journal_entries", &journal.id)?;
        validate_text(&content, true, dates.contains(journal.entry_date.as_str()))
            .map_err(|error| error.at("日记", &journal.id))?;
        limits::add(&mut total, content.len() as u64, limits::PAYLOAD_BYTES)?;
    }
    for record in &bundle.manifest.attachments {
        control.check()?;
        let bytes = image(connection, &record.id)?;
        validate_image(record, &bytes, processor)?;
        limits::add(&mut total, bytes.len() as u64, limits::PAYLOAD_BYTES)?;
    }
    Ok(total)
}
