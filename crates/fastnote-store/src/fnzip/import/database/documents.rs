use fastnote_core::data::{DataPhase, ImportedImage};
use rusqlite::{params, Connection, TransactionBehavior};

use crate::data::{DataError, DataTaskControl};

use super::super::super::{
    archive::FnzipArchiveReader, format::Bundle, invalid, limits, records::payloads,
};

pub(super) fn write(
    connection: &mut Connection,
    archive: &FnzipArchiveReader,
    bundle: &Bundle,
    processor: &mut impl FnMut(&[u8]) -> Result<ImportedImage, DataError>,
    control: &mut DataTaskControl,
) -> Result<(), DataError> {
    let mut budget = limits::Budget::default();
    let total = bundle.manifest.notes.len()
        + bundle.manifest.journals.len()
        + bundle.manifest.attachments.len();
    let mut complete = 0usize;
    // 外部文件读取、解码与缩略图生成都在写事务之外；只有有界批次入库在事务内。
    for batch in bundle.manifest.notes.chunks(256) {
        let mut loaded = Vec::new();
        for note in batch {
            let bytes = archive.read(&note.path, &mut budget, control)?;
            let text = String::from_utf8(bytes).map_err(|_| invalid())?;
            payloads::validate_text(&text, false, false)?;
            loaded.push((note, text));
        }
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (record, content) in loaded {
            control.check()?;
            tx.execute("INSERT INTO notes(id,name,folder_id,content,converted_task_id,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7)", params![record.id, record.name, record.folder_id, content, record.converted_task_id, record.created_at, record.updated_at])?;
        }
        tx.commit()?;
        complete += batch.len();
        progress(complete, total, control)?;
    }
    let dates: std::collections::HashSet<_> = bundle
        .manifest
        .attachments
        .iter()
        .map(|attachment| attachment.entry_date.as_str())
        .collect();
    for batch in bundle.manifest.journals.chunks(256) {
        let mut loaded = Vec::new();
        for journal in batch {
            let bytes = archive.read(&journal.path, &mut budget, control)?;
            let text = String::from_utf8(bytes).map_err(|_| invalid())?;
            payloads::validate_text(&text, true, dates.contains(journal.entry_date.as_str()))?;
            loaded.push((journal, text));
        }
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (record, content) in loaded {
            control.check()?;
            tx.execute("INSERT INTO journal_entries(id,entry_date,content,created_at,updated_at) VALUES(?1,?2,?3,?4,?5)", params![record.id, record.entry_date, content, record.created_at, record.updated_at])?;
        }
        tx.commit()?;
        complete += batch.len();
        progress(complete, total, control)?;
    }
    for record in &bundle.manifest.attachments {
        let bytes = archive.read(&record.path, &mut budget, control)?;
        let image = payloads::validate_image(record, &bytes, processor)?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("INSERT INTO journal_attachments(id,entry_date,position,media_type,width,height,byte_size,thumbnail_size,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)", params![record.id, record.entry_date, record.position, record.media_type, image.width, image.height, bytes.len() as i64, image.thumbnail.len() as i64, record.created_at])?;
        tx.execute(
            "INSERT INTO journal_attachment_data(attachment_id,bytes,thumbnail) VALUES(?1,?2,?3)",
            params![record.id, bytes, image.thumbnail],
        )?;
        control.check()?;
        tx.commit()?;
        complete += 1;
        progress(complete, total, control)?;
    }
    Ok(())
}

fn progress(complete: usize, total: usize, control: &mut DataTaskControl) -> Result<(), DataError> {
    control.progress(
        DataPhase::Writing,
        55 + (complete as u64 * 35 / total.max(1) as u64) as u8,
        complete as u64,
        total as u64,
    )
}
