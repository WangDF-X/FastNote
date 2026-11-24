use std::collections::BTreeMap;
use std::fs::File;
use std::path::Path;

use rawzip::{CompressionMethod, FileReader, ZipArchive, ZipArchiveEntryWayfinder};

use crate::data::{DataError, DataErrorCode, DataTaskControl};

use super::{archive_error, invalid, limits};

mod footer;
mod read;
mod scan;
mod write;

pub(super) use write::{export_error, json_size, FnzipArchiveWriter};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PayloadKind {
    Directory,
    Json,
    Markdown,
    Image,
}

impl PayloadKind {
    pub fn limit(self) -> u64 {
        match self {
            Self::Directory => 0,
            Self::Json => limits::JSON_BYTES,
            Self::Markdown => limits::MARKDOWN_BYTES,
            Self::Image => fastnote_core::MAX_JOURNAL_ATTACHMENT_BYTES as u64,
        }
    }
}

pub(super) fn payload_kind(path: &str, directory: bool) -> Result<PayloadKind, DataError> {
    if directory {
        let top = path.split('/').next().unwrap_or_default();
        return if matches!(top, "data" | "notes" | "journals") {
            Ok(PayloadKind::Directory)
        } else {
            Err(invalid())
        };
    }
    if matches!(
        path,
        "manifest.json"
            | "data/plans.json"
            | "data/tasks.json"
            | "data/dependencies.json"
            | "data/reminders.json"
            | "data/settings.json"
    ) {
        return Ok(PayloadKind::Json);
    }
    if (path.starts_with("notes/") || path.starts_with("journals/")) && path.ends_with(".md") {
        return Ok(PayloadKind::Markdown);
    }
    if path.starts_with("journals/")
        && (path.ends_with(".png") || path.ends_with(".jpg") || path.ends_with(".jpeg"))
    {
        return Ok(PayloadKind::Image);
    }
    Err(invalid())
}

pub(super) struct Entry {
    pub wayfinder: ZipArchiveEntryWayfinder,
    pub method: CompressionMethod,
    pub kind: PayloadKind,
}

pub(super) struct FnzipArchiveReader {
    archive: ZipArchive<FileReader>,
    pub entries: BTreeMap<String, Entry>,
    pub declared: limits::Budget,
    pub bytes: u64,
}

impl FnzipArchiveReader {
    pub fn open(path: &Path, control: &mut DataTaskControl) -> Result<Self, DataError> {
        crate::data::paths::validate_local_path(path)?;
        let file = File::open(path)?;
        let bytes = file.metadata()?.len();
        if bytes > limits::ARCHIVE_BYTES {
            return Err(DataError::new(DataErrorCode::ImportTooLarge));
        }
        let mut buffer = vec![0; rawzip::RECOMMENDED_BUFFER_SIZE];
        let archive = ZipArchive::from_file(file, &mut buffer).map_err(archive_error)?;
        let footer = footer::check(&archive, bytes)?;
        let (entries, declared) = scan::scan(&archive, footer, control)?;
        Ok(Self {
            archive,
            entries,
            declared,
            bytes,
        })
    }

    pub fn file(&self, path: &str) -> Result<&Entry, DataError> {
        self.entries
            .get(path)
            .filter(|entry| entry.kind != PayloadKind::Directory)
            .ok_or_else(invalid)
    }
}

#[cfg(test)]
mod tests;
