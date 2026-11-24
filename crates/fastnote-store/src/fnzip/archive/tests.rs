use std::fs;
use std::io::Write;

use rawzip::path::EntryPath;
use rawzip::{CompressionMethod, ZipArchiveWriter};

use super::*;

mod malformed;

fn archive(entries: &[(&[u8], &[u8], bool)]) -> Vec<u8> {
    let mut output = Vec::new();
    let mut writer = ZipArchiveWriter::new(&mut output);
    for (path, content, deflate) in entries {
        if path.ends_with(b"/") {
            writer.new_dir(EntryPath::verbatim(*path)).create().unwrap();
            continue;
        }
        let method = if *deflate {
            CompressionMethod::DEFLATE
        } else {
            CompressionMethod::STORE
        };
        let (mut entry, config) = writer
            .new_file(EntryPath::verbatim(*path))
            .compression_method(method)
            .start()
            .unwrap();
        if *deflate {
            let encoder =
                flate2::write::DeflateEncoder::new(&mut entry, flate2::Compression::default());
            let mut wrapped = config.wrap(encoder);
            wrapped.write_all(content).unwrap();
            let (encoder, descriptor) = wrapped.finish().unwrap();
            encoder.finish().unwrap();
            entry.finish(descriptor).unwrap();
        } else {
            let mut wrapped = config.wrap(&mut entry);
            wrapped.write_all(content).unwrap();
            let (_, descriptor) = wrapped.finish().unwrap();
            entry.finish(descriptor).unwrap();
        }
    }
    writer.finish().unwrap();
    output
}

fn with_reader<T>(
    bytes: &[u8],
    work: impl FnOnce(Result<FnzipArchiveReader, DataError>) -> T,
) -> T {
    let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let path = root.path().join("fake.fnzip");
    fs::write(&path, bytes).unwrap();
    work(FnzipArchiveReader::open(
        &path,
        &mut DataTaskControl::silent(),
    ))
}

fn central(bytes: &[u8]) -> usize {
    bytes
        .windows(4)
        .position(|signature| signature == b"PK\x01\x02")
        .unwrap()
}
fn eocd(bytes: &[u8]) -> usize {
    bytes
        .windows(4)
        .rposition(|signature| signature == b"PK\x05\x06")
        .unwrap()
}

#[test]
fn test_store_and_deflate_payloads_verify_bytes_crc_and_counts() {
    let content = "{\"文本\":\"逐字\r\n保留\"}".as_bytes();
    for deflate in [false, true] {
        let bytes = archive(&[(b"manifest.json", content, deflate)]);
        with_reader(&bytes, |reader| {
            let reader = reader.unwrap();
            assert_eq!(reader.entries.len(), 1);
            assert_eq!(reader.declared.total, content.len() as u64);
            let mut budget = limits::Budget::default();
            assert_eq!(
                reader
                    .read("manifest.json", &mut budget, &mut DataTaskControl::silent())
                    .unwrap(),
                content
            );
            assert_eq!(budget.total, content.len() as u64);
            assert!(reader.file("missing.json").is_err());
        });
    }
}

#[test]
fn test_invalid_paths_unknown_files_and_non_utf8_are_rejected_before_payloads() {
    for name in [
        b"../x".as_slice(),
        b"/x",
        b"C:/x",
        b"\\\\server\\x",
        b"notes\\x.md",
        b"notes//x.md",
        b"notes/./x.md",
        b"notes/NUL.md",
        b"notes/x.md ",
        b"notes/x\0.md",
        b"notes/x\n.md",
        b"notes/x?.md",
        b"notes/\xff.md",
        b"extra.json",
        b"data/extra.json",
        b"notes/x.zip",
        b"journals/x.fnzip",
    ] {
        let bytes = archive(&[(b"manifest.json", b"{}", false), (name, b"", false)]);
        with_reader(&bytes, |reader| assert!(reader.is_err(), "{name:?}"));
    }
}

#[test]
fn test_duplicate_case_nfc_and_file_directory_prefixes_are_rejected() {
    for (left, right) in [
        ("notes/A.md", "notes/a.MD"),
        ("notes/é.md", "notes/e\u{301}.md"),
        ("notes/a.md", "notes/a.md"),
        ("notes/a.md", "notes/a.md/x.md"),
        ("notes/a.md/x.md", "notes/a.md"),
    ] {
        let bytes = archive(&[
            (b"manifest.json", b"{}", false),
            (left.as_bytes(), b"", false),
            (right.as_bytes(), b"", false),
        ]);
        with_reader(&bytes, |reader| assert!(reader.is_err()));
    }
}

#[test]
fn test_crc_actual_size_and_nested_payloads_cannot_be_skipped() {
    let content = b"{}";
    let bytes = archive(&[(b"manifest.json", content, false)]);
    for offset in [central(&bytes) + 16, central(&bytes) + 24] {
        let mut corrupt = bytes.clone();
        corrupt[offset] ^= 1;
        with_reader(&corrupt, |reader| {
            if let Ok(reader) = reader {
                assert!(reader
                    .read(
                        "manifest.json",
                        &mut limits::Budget::default(),
                        &mut DataTaskControl::silent()
                    )
                    .is_err());
            }
        });
    }
    let nested = archive(&[(b"manifest.json", b"PK\x03\x04bad", false)]);
    with_reader(&nested, |reader| {
        assert!(reader
            .unwrap()
            .read(
                "manifest.json",
                &mut limits::Budget::default(),
                &mut DataTaskControl::silent()
            )
            .is_err())
    });
}

#[test]
fn test_declared_limits_and_ratio_fail_before_decompression() {
    let bytes = archive(&[(b"manifest.json", b"{}", false)]);
    let mut oversized = bytes.clone();
    let cd = central(&oversized);
    oversized[cd + 24..cd + 28].copy_from_slice(&(limits::JSON_BYTES as u32 + 1).to_le_bytes());
    with_reader(&oversized, |reader| {
        assert_eq!(reader.err().unwrap().code(), DataErrorCode::ImportTooLarge)
    });
    let mut ratio = bytes;
    let cd = central(&ratio);
    ratio[8..10].copy_from_slice(&8u16.to_le_bytes());
    ratio[cd + 10..cd + 12].copy_from_slice(&8u16.to_le_bytes());
    ratio[cd + 20..cd + 24].copy_from_slice(&1u32.to_le_bytes());
    ratio[cd + 24..cd + 28].copy_from_slice(&1033u32.to_le_bytes());
    with_reader(&ratio, |reader| {
        assert_eq!(reader.err().unwrap().code(), DataErrorCode::ImportTooLarge)
    });
}

#[test]
fn test_zip64_more_than_65535_entries_is_supported_without_trusting_the_count_for_allocation() {
    let root = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let path = root.path().join("many.fnzip");
    let mut output = Vec::new();
    let mut writer = ZipArchiveWriter::new(&mut output);
    let (mut entry, config) = writer.new_file("manifest.json").start().unwrap();
    let mut wrapped = config.wrap(&mut entry);
    wrapped.write_all(b"{}").unwrap();
    let (_, descriptor) = wrapped.finish().unwrap();
    entry.finish(descriptor).unwrap();
    for number in 0..65535 {
        writer
            .new_dir(format!("notes/f{number}/"))
            .create()
            .unwrap();
    }
    writer.finish().unwrap();
    fs::write(&path, &output).unwrap();
    let reader = FnzipArchiveReader::open(&path, &mut DataTaskControl::silent()).unwrap();
    assert_eq!(reader.entries.len(), 65536);
    drop(reader);
    let eocd = eocd(&output);
    let zip64 = output
        .windows(4)
        .rposition(|bytes| bytes == b"PK\x06\x06")
        .unwrap();
    output[zip64 + 24..zip64 + 32].copy_from_slice(&(limits::ENTRIES + 1).to_le_bytes());
    output[zip64 + 32..zip64 + 40].copy_from_slice(&(limits::ENTRIES + 1).to_le_bytes());
    assert!(eocd > zip64);
    fs::write(&path, output).unwrap();
    assert_eq!(
        FnzipArchiveReader::open(&path, &mut DataTaskControl::silent())
            .err()
            .unwrap()
            .code(),
        DataErrorCode::ImportTooLarge
    );
}

#[test]
fn test_declared_small_markdown_with_large_actual_output_fails_bounded_read() {
    let content = vec![b'a'; limits::MARKDOWN_BYTES as usize + 1];
    let mut bytes = archive(&[
        (b"manifest.json", b"{}", false),
        (b"notes/x.md", &content, true),
    ]);
    let cd = bytes
        .windows(4)
        .rposition(|signature| signature == b"PK\x01\x02")
        .unwrap();
    let data_end = central(&bytes) - 16;
    bytes[cd + 24..cd + 28].copy_from_slice(&64u32.to_le_bytes());
    bytes[data_end + 12..data_end + 16].copy_from_slice(&64u32.to_le_bytes());
    with_reader(&bytes, |reader| {
        let reader = reader.unwrap();
        let code = reader
            .read(
                "notes/x.md",
                &mut limits::Budget::default(),
                &mut DataTaskControl::silent(),
            )
            .unwrap_err()
            .code();
        assert!(matches!(
            code,
            DataErrorCode::ImportTooLarge | DataErrorCode::ImportValidation
        ));
    });
}
