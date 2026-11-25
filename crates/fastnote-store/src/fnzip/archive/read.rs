use std::io::{BufReader, Read};

use rawzip::CompressionMethod;

use crate::data::{DataError, DataErrorCode, DataTaskControl};

use super::super::{archive_error, invalid, limits};
use super::{FnzipArchiveReader, PayloadKind};

impl FnzipArchiveReader {
    pub fn read(
        &self,
        path: &str,
        budget: &mut limits::Budget,
        control: &mut DataTaskControl,
    ) -> Result<Vec<u8>, DataError> {
        let record = self.file(path)?;
        let limit = record.kind.limit();
        let entry = self
            .archive
            .get_entry(record.wayfinder)
            .map_err(archive_error)?;
        let result = if record.method == CompressionMethod::DEFLATE {
            let decoder = flate2::bufread::DeflateDecoder::new(BufReader::with_capacity(
                crate::data::files::BUFFER_BYTES,
                entry.reader(),
            ));
            let mut verifying = entry.verifying_reader(decoder);
            let result = read_bounded(&mut verifying, limit, record.kind, budget, control)?;
            if verifying.into_inner().total_in() != record.wayfinder.compressed_size_hint() {
                return Err(invalid());
            }
            result
        } else {
            let mut verifying = entry.verifying_reader(entry.reader());
            read_bounded(&mut verifying, limit, record.kind, budget, control)?
        };
        if result.starts_with(b"PK\x03\x04") || result.starts_with(b"PK\x05\x06") {
            return Err(invalid()); // 禁止嵌套 payload，即使扩展名被伪装。
        }
        Ok(result)
    }
}

fn read_bounded(
    reader: &mut impl Read,
    limit: u64,
    kind: PayloadKind,
    budget: &mut limits::Budget,
    control: &mut DataTaskControl,
) -> Result<Vec<u8>, DataError> {
    let mut reader = reader.take(limit.checked_add(1).ok_or_else(invalid)?);
    let mut buffer = [0; crate::data::files::BUFFER_BYTES];
    let mut result = Vec::new(); // 不按不可信声明解压量预分配。
    loop {
        control.check()?;
        let bytes = match reader.read(&mut buffer) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(DataError::source(DataErrorCode::ImportValidation, error)),
        };
        if bytes == 0 {
            break;
        }
        let length = (result.len() as u64)
            .checked_add(bytes as u64)
            .ok_or_else(invalid)?;
        if length > limit {
            return Err(DataError::new(DataErrorCode::ImportTooLarge));
        }
        budget.add(bytes as u64, kind == PayloadKind::Json)?;
        result.extend_from_slice(&buffer[..bytes]);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_actual_payload_read_limits_below_equal_above_without_declared_size_allocation() {
        for kind in [PayloadKind::Json, PayloadKind::Markdown, PayloadKind::Image] {
            let limit = kind.limit();
            for length in [limit - 1, limit] {
                let mut reader = std::io::repeat(b'x').take(length);
                let mut budget = limits::Budget::default();
                let bytes = read_bounded(
                    &mut reader,
                    limit,
                    kind,
                    &mut budget,
                    &mut DataTaskControl::silent(),
                )
                .unwrap();
                assert_eq!(bytes.len() as u64, length);
                assert_eq!(budget.total, length);
            }
            let mut reader = std::io::repeat(b'x');
            let mut budget = limits::Budget::default();
            assert_eq!(
                read_bounded(
                    &mut reader,
                    limit,
                    kind,
                    &mut budget,
                    &mut DataTaskControl::silent()
                )
                .unwrap_err()
                .code(),
                DataErrorCode::ImportTooLarge
            );
            assert!(budget.total <= limit);
        }
    }
}
