use std::collections::BTreeMap;

use rawzip::extra_fields::{ExtraFieldId, ExtraFields};
use rawzip::{CompressionMethod, FileReader, ZipArchive, ZipFileHeaderRecord};

use crate::data::{DataError, DataTaskControl};

use super::super::{archive_error, invalid, limits, portable_path::PathSet};
use super::footer::{self, require, Footer};
use super::{payload_kind, Entry, PayloadKind};

fn extra(mut fields: ExtraFields<'_>) -> Result<(), DataError> {
    let mut seen = std::collections::HashSet::new();
    for (id, _) in fields.by_ref() {
        if !seen.insert(id.as_u16())
            || matches!(
                id,
                ExtraFieldId::AES
                    | ExtraFieldId::STRONG_ENCRYPTION_HEADER
                    | ExtraFieldId::PKCS7_ENCRYPTION_RECIPIENT_CERT_LIST
                    | ExtraFieldId::FILE_STREAM_AND_FORK_DESCRIPTORS
                    | ExtraFieldId::PATCH_DESCRIPTOR
            )
        {
            return Err(invalid());
        }
    }
    require(fields.remaining_bytes().is_empty())
}

fn check_entry(
    archive: &ZipArchive<FileReader>,
    record: &ZipFileHeaderRecord<'_>,
    path: &str,
    directory: bool,
    buffer: &mut [u8],
) -> Result<(u64, u64), DataError> {
    let flags = record.flags();
    require(flags.bits() & !0x080e == 0)?;
    let method = record.compression_method();
    require(method == CompressionMethod::STORE || method == CompressionMethod::DEFLATE)?;
    let unix_type = record.external_attributes() >> 16 & 0o170000;
    require(matches!(unix_type, 0 | 0o100000 | 0o040000))?;
    require(record.external_attributes() & (0x400 | 0x40) == 0)?;
    require(record.is_dir() == directory)?;
    if unix_type != 0 {
        require(directory == (unix_type == 0o040000))?;
    }
    extra(record.extra_fields())?;
    let fixed = footer::bytes::<46>(archive.get_ref(), record.central_directory_offset())?;
    require(footer::u16_at(&fixed, 34)? == 0)?; // 此归档只能位于卷 0。
    let entry = archive
        .get_entry(record.wayfinder())
        .map_err(archive_error)?;
    let local = entry.local_header(buffer).map_err(archive_error)?;
    require(local.file_path().as_ref() == path.as_bytes())?;
    require(local.compression_method() == method && local.flags() == flags)?;
    extra(local.extra_fields())?;
    let compressed = record.compressed_size_hint();
    let uncompressed = record.uncompressed_size_hint();
    let (start, end) = entry.compressed_data_range();
    require(start >= record.local_header_offset() && end <= archive.directory_offset())?;
    if method == CompressionMethod::STORE {
        require(compressed == uncompressed)?;
    } else {
        limits::ratio(uncompressed, compressed)?;
    }
    if directory {
        require(
            compressed == 0
                && uncompressed == 0
                && record.crc32() == 0
                && method == CompressionMethod::STORE,
        )?;
    }
    let end = if flags.has_data_descriptor() {
        let descriptor = entry
            .reader()
            .data_descriptor()
            .map_err(archive_error)?
            .ok_or_else(invalid)?;
        require(
            descriptor.crc32() == record.crc32()
                && descriptor.compressed_size() == compressed
                && descriptor.uncompressed_size() == uncompressed,
        )?;
        let signature = footer::bytes::<4>(archive.get_ref(), end)?;
        let zip64 =
            footer::u32_at(&fixed, 20)? == u32::MAX || footer::u32_at(&fixed, 24)? == u32::MAX;
        let length = if zip64 { 20 } else { 12 }
            + if signature == [0x50, 0x4b, 0x07, 0x08] {
                4
            } else {
                0
            };
        end.checked_add(length).ok_or_else(invalid)?
    } else {
        require(
            local.crc32() == record.crc32()
                && local.compressed_size_hint() == compressed
                && local.uncompressed_size_hint() == uncompressed,
        )?;
        end
    };
    require(end <= archive.directory_offset())?;
    Ok((record.local_header_offset(), end))
}

pub(super) fn scan(
    archive: &ZipArchive<FileReader>,
    footer: Footer,
    control: &mut DataTaskControl,
) -> Result<(BTreeMap<String, Entry>, limits::Budget), DataError> {
    let mut buffer = vec![0; rawzip::RECOMMENDED_BUFFER_SIZE];
    let mut local_buffer = vec![0; rawzip::RECOMMENDED_BUFFER_SIZE];
    let mut entries = archive.entries(&mut buffer);
    let mut found = BTreeMap::new();
    let mut paths = PathSet::default();
    let mut intervals = Vec::new();
    let mut count = 0;
    let mut declared = limits::Budget::default();
    while let Some(record) = entries.next_entry().map_err(archive_error)? {
        control.check()?;
        limits::add(&mut count, 1, limits::ENTRIES)?;
        let path_bytes = record.file_path();
        let path = std::str::from_utf8(path_bytes.as_ref()).map_err(|_| invalid())?;
        let directory = path.ends_with('/');
        paths.insert(path, directory)?;
        let kind = payload_kind(path, directory)?;
        if record.uncompressed_size_hint() > kind.limit() {
            return Err(crate::data::DataError::new(
                crate::data::DataErrorCode::ImportTooLarge,
            ));
        }
        declared.add(record.uncompressed_size_hint(), kind == PayloadKind::Json)?;
        intervals.push(check_entry(
            archive,
            &record,
            path,
            directory,
            &mut local_buffer,
        )?);
        found.insert(
            path.to_owned(),
            Entry {
                wayfinder: record.wayfinder(),
                method: record.compression_method(),
                kind,
            },
        );
    }
    require(count == footer.count && entries.next_offset() == footer.directory_end)?;
    intervals.sort_unstable();
    let mut end = 0;
    for (start, next) in intervals {
        require(start == end && next > start)?; // 拒绝重叠、前缀、夹带条目/填充与本地头隐藏数据。
        end = next;
    }
    require(end == archive.directory_offset())?;
    require(found.contains_key("manifest.json"))?;
    Ok((found, declared))
}
