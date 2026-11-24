use std::cell::Cell;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::rc::Rc;

use crossbeam_channel::{Receiver, TryRecvError};
use rawzip::{CompressionMethod, ZipArchiveWriter};
use serde::Serialize;

use crate::data::{DataError, DataErrorCode, DataTaskControl};

use super::super::{limits, portable_path::PathSet};
use super::{payload_kind, PayloadKind};

struct LimitedOutput {
    file: File,
    bytes: Rc<Cell<u64>>,
    cancel: Receiver<()>,
    canceled: bool,
}

#[derive(Debug)]
struct ExportCanceled;

impl std::fmt::Display for ExportCanceled {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("fnzip canceled")
    }
}

impl std::error::Error for ExportCanceled {}

impl LimitedOutput {
    fn check_cancel(&mut self) -> std::io::Result<()> {
        self.canceled |= !matches!(self.cancel.try_recv(), Err(TryRecvError::Empty));
        if self.canceled {
            Err(std::io::Error::other(ExportCanceled))
        } else {
            Ok(())
        }
    }
}

impl Write for LimitedOutput {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.check_cancel()?; // 同时覆盖 rawzip::finish 内部逐条写出的中央目录。
        if self
            .bytes
            .get()
            .checked_add(buffer.len() as u64)
            .is_none_or(|total| total > limits::ARCHIVE_BYTES)
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::FileTooLarge,
                "fnzip archive limit",
            ));
        }
        let written = self.file.write(buffer)?;
        self.bytes.set(self.bytes.get() + written as u64);
        Ok(written)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.check_cancel()?;
        self.file.flush()
    }
}

pub(in crate::fnzip) struct FnzipArchiveWriter {
    writer: ZipArchiveWriter<LimitedOutput>,
    paths: PathSet,
    count: u64,
    budget: limits::Budget,
}

pub(in crate::fnzip) fn export_error(error: DataError) -> DataError {
    match error.code() {
        DataErrorCode::ImportTooLarge => error.recode(DataErrorCode::ExportTooLarge),
        DataErrorCode::ImportFormat
        | DataErrorCode::ImportValidation
        | DataErrorCode::BackupCorrupt
        | DataErrorCode::BackupFailed => error.recode(DataErrorCode::ExportFailed),
        _ => error,
    }
}

fn output_code(error: &std::io::Error) -> DataErrorCode {
    if error
        .get_ref()
        .is_some_and(|source| source.is::<ExportCanceled>())
    {
        DataErrorCode::Canceled
    } else if error.kind() == std::io::ErrorKind::FileTooLarge {
        DataErrorCode::ExportTooLarge
    } else if error.kind() == std::io::ErrorKind::StorageFull {
        DataErrorCode::Full
    } else {
        DataErrorCode::ExportFailed
    }
}

fn io_error(error: std::io::Error) -> DataError {
    DataError::source(output_code(&error), error)
}

fn zip_error(error: rawzip::Error) -> DataError {
    let code = match error.kind() {
        rawzip::ErrorKind::IO(error) => output_code(error),
        _ => DataErrorCode::ExportFailed,
    };
    DataError::source(code, std::io::Error::other(error))
}

pub(in crate::fnzip) struct SizeSink(pub u64);
impl Write for SizeSink {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_add(buffer.len() as u64)
            .filter(|size| *size <= limits::JSON_BYTES)
            .ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::FileTooLarge, "fnzip json limit")
            })?;
        Ok(buffer.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub(in crate::fnzip) fn json_size(value: &impl Serialize) -> Result<u64, DataError> {
    let mut sink = SizeSink(0);
    serde_json::to_writer(&mut sink, value).map_err(|error| {
        if error.io_error_kind() == Some(std::io::ErrorKind::FileTooLarge) {
            DataError::new(DataErrorCode::ExportTooLarge)
        } else {
            DataError::source(DataErrorCode::ExportFailed, std::io::Error::other(error))
        }
    })?;
    Ok(sink.0)
}

impl FnzipArchiveWriter {
    pub fn new(path: &Path, control: &mut DataTaskControl) -> Result<Self, DataError> {
        control.check()?;
        let file = File::options().write(true).truncate(true).open(path)?;
        let writer = ZipArchiveWriter::new(LimitedOutput {
            file,
            bytes: Rc::new(Cell::new(0)),
            cancel: control.cancellation_receiver(),
            canceled: false,
        });
        Ok(Self {
            writer,
            paths: PathSet::default(),
            count: 0,
            budget: limits::Budget::default(),
        })
    }

    pub fn directory(&mut self, path: &str) -> Result<(), DataError> {
        self.paths.insert(path, true).map_err(export_error)?;
        limits::add(&mut self.count, 1, limits::ENTRIES).map_err(export_error)?;
        self.writer.new_dir(path).create().map_err(zip_error)?;
        Ok(())
    }

    pub fn json(
        &mut self,
        path: &str,
        value: &impl Serialize,
        control: &mut DataTaskControl,
    ) -> Result<(), DataError> {
        json_size(value)?;
        let bytes = serde_json::to_vec(value).map_err(|error| {
            DataError::source(DataErrorCode::ExportFailed, std::io::Error::other(error))
        })?;
        self.payload(path, &mut &bytes[..], false, control)
    }

    pub fn payload(
        &mut self,
        path: &str,
        reader: &mut impl Read,
        store: bool,
        control: &mut DataTaskControl,
    ) -> Result<(), DataError> {
        self.paths.insert(path, false).map_err(export_error)?;
        limits::add(&mut self.count, 1, limits::ENTRIES).map_err(export_error)?;
        let kind = payload_kind(path, false).map_err(export_error)?;
        let method = if store {
            CompressionMethod::STORE
        } else {
            CompressionMethod::DEFLATE
        };
        let (mut entry, config) = self
            .writer
            .new_file(path)
            .compression_method(method)
            .start()
            .map_err(zip_error)?;
        if store {
            let mut wrapped = config.wrap(&mut entry);
            copy(reader, &mut wrapped, kind, &mut self.budget, control)?;
            let (_, descriptor) = wrapped.finish().map_err(zip_error)?;
            entry.finish(descriptor).map_err(zip_error)?;
        } else {
            let encoder =
                flate2::write::DeflateEncoder::new(&mut entry, flate2::Compression::default());
            let mut wrapped = config.wrap(encoder);
            copy(reader, &mut wrapped, kind, &mut self.budget, control)?;
            let (encoder, descriptor) = wrapped.finish().map_err(zip_error)?;
            encoder.finish().map_err(io_error)?;
            entry.finish(descriptor).map_err(zip_error)?;
        }
        Ok(())
    }

    pub fn finish(self) -> Result<(u64, u64, u64), DataError> {
        let mut output = self.writer.finish().map_err(zip_error)?;
        output.flush().map_err(io_error)?;
        output.file.sync_all().map_err(io_error)?;
        Ok((self.count, self.budget.total, output.bytes.get()))
    }
}

fn copy(
    reader: &mut impl Read,
    writer: &mut impl Write,
    kind: PayloadKind,
    budget: &mut limits::Budget,
    control: &mut DataTaskControl,
) -> Result<(), DataError> {
    let mut reader = reader.take(kind.limit() + 1);
    let mut buffer = [0; crate::data::files::BUFFER_BYTES];
    let mut bytes = 0;
    loop {
        control.check()?;
        let read = match reader.read(&mut buffer) {
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(io_error(error)),
        };
        if read == 0 {
            return Ok(());
        }
        limits::add(&mut bytes, read as u64, kind.limit()).map_err(export_error)?;
        budget
            .add(read as u64, kind == PayloadKind::Json)
            .map_err(export_error)?;
        writer.write_all(&buffer[..read]).map_err(io_error)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_written_archive_limit_is_checked_at_the_output_even_without_a_large_allocation() {
        let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        for remaining in [2, 1, 0] {
            let file = File::create(root.path().join(format!("fake-{remaining}.tmp"))).unwrap();
            let mut output = LimitedOutput {
                file,
                bytes: Rc::new(Cell::new(limits::ARCHIVE_BYTES - remaining)),
                cancel: crossbeam_channel::never(),
                canceled: false,
            };
            let result = output.write(b"x");
            assert_eq!(result.is_ok(), remaining > 0);
            if let Err(error) = result {
                assert_eq!(io_error(error).code(), DataErrorCode::ExportTooLarge);
            }
            assert!(output.bytes.get() <= limits::ARCHIVE_BYTES);
        }
    }

    #[test]
    fn test_actual_exported_payload_limits_below_equal_above_are_enforced_without_buffering_the_input(
    ) {
        for kind in [PayloadKind::Json, PayloadKind::Markdown, PayloadKind::Image] {
            for length in [kind.limit() - 1, kind.limit(), kind.limit() + 1] {
                let mut reader = std::io::repeat(b'x').take(length);
                let mut budget = limits::Budget::default();
                let result = copy(
                    &mut reader,
                    &mut std::io::sink(),
                    kind,
                    &mut budget,
                    &mut DataTaskControl::silent(),
                );
                assert_eq!(result.is_ok(), length <= kind.limit());
                if let Err(error) = result {
                    assert_eq!(error.code(), DataErrorCode::ExportTooLarge);
                }
                assert!(budget.total <= kind.limit());
            }
        }
    }

    #[test]
    fn test_canceling_after_the_last_payload_also_interrupts_central_directory_finish() {
        let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let path = root.path().join("fake.tmp");
        File::create(&path).unwrap();
        let (cancel, receiver) = crossbeam_channel::bounded(256);
        let mut control = DataTaskControl::new(receiver, |_| true);
        let mut writer = FnzipArchiveWriter::new(&path, &mut control).unwrap();
        writer
            .payload("manifest.json", &mut b"{}".as_slice(), false, &mut control)
            .unwrap();
        cancel.send(()).unwrap();
        assert_eq!(writer.finish().unwrap_err().code(), DataErrorCode::Canceled);
    }
}
