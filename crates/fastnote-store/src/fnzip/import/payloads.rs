use fastnote_core::data::{DataPhase, ImportedImage};

use crate::data::{DataError, DataTaskControl};

use super::super::{
    archive::FnzipArchiveReader, format::Bundle, invalid, limits, records::payloads,
};

pub(in crate::fnzip) fn check(
    archive: &FnzipArchiveReader,
    bundle: &Bundle,
    budget: &mut limits::Budget,
    processor: &mut impl FnMut(&[u8]) -> Result<ImportedImage, DataError>,
    control: &mut DataTaskControl,
) -> Result<u64, DataError> {
    let dates: std::collections::HashSet<_> = bundle
        .manifest
        .attachments
        .iter()
        .map(|image| image.entry_date.as_str())
        .collect();
    let mut thumbnails = 0u64;
    let total = bundle.manifest.notes.len()
        + bundle.manifest.journals.len()
        + bundle.manifest.attachments.len();
    let mut complete = 0usize;
    for note in &bundle.manifest.notes {
        let bytes = archive.read(&note.path, budget, control)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| invalid().at("小记", &note.id))?;
        payloads::validate_text(text, false, false).map_err(|error| error.at("小记", &note.id))?;
        complete += 1;
        progress(complete, total, control)?;
    }
    for journal in &bundle.manifest.journals {
        let bytes = archive.read(&journal.path, budget, control)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| invalid().at("日记", &journal.id))?;
        payloads::validate_text(text, true, dates.contains(journal.entry_date.as_str()))
            .map_err(|error| error.at("日记", &journal.id))?;
        complete += 1;
        progress(complete, total, control)?;
    }
    for record in &bundle.manifest.attachments {
        let bytes = archive.read(&record.path, budget, control)?;
        let image = payloads::validate_image(record, &bytes, processor)?;
        thumbnails = thumbnails
            .checked_add(image.thumbnail.len() as u64)
            .ok_or_else(invalid)?;
        complete += 1;
        progress(complete, total, control)?;
    }
    Ok(thumbnails)
}

fn progress(complete: usize, total: usize, control: &mut DataTaskControl) -> Result<(), DataError> {
    let percent = 20 + (complete as u64 * 75 / total.max(1) as u64) as u8;
    control.progress(DataPhase::Checking, percent, complete as u64, total as u64)
}
