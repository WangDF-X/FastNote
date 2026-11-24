use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use fastnote_core::data::{ImportedImage, TransferInfo};
use fastnote_core::{ImageMediaType, Utc};
use fastnote_store::data::{DataError, DataTaskControl};
use rawzip::{CompressionMethod, ZipArchive, ZipArchiveWriter};
use rusqlite::{params, types::Value, Connection};

pub(super) use super::data_support::{meta, now, Fixture};

pub(super) fn seed() -> Fixture {
    let fixture = Fixture::new();
    fixture.seed();
    let bytes = png();
    let connection = fixture.external();
    connection
        .execute("UPDATE journal_attachment_data SET bytes=?1", [&bytes])
        .unwrap();
    connection
        .execute(
            "UPDATE journal_attachments SET byte_size=?1",
            [bytes.len() as i64],
        )
        .unwrap();
    fixture
}

pub(super) fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 10, 10);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[37; 300]).unwrap();
    }
    bytes
}

pub(super) fn processor(bytes: &[u8]) -> Result<ImportedImage, DataError> {
    let invalid = || DataError::new(fastnote_core::data::DataErrorCode::ImportValidation);
    let mut reader = png::Decoder::new(Cursor::new(bytes))
        .read_info()
        .map_err(|_| invalid())?;
    if u64::from(reader.info().width) * u64::from(reader.info().height)
        > fastnote_core::MAX_JOURNAL_ATTACHMENT_PIXELS
    {
        return Err(invalid());
    }
    let mut buffer = vec![0; reader.output_buffer_size().ok_or_else(invalid)?];
    let frame = reader.next_frame(&mut buffer).map_err(|_| invalid())?;
    // 仓储测试的应用端替身；真实 JPEG 缩略图编码在 fastnote-app 的图像测试覆盖。
    Ok(ImportedImage {
        media_type: ImageMediaType::Png,
        width: frame.width,
        height: frame.height,
        thumbnail: vec![0xff, 0xd8, 0xff, 3, 2, 1],
    })
}

pub(super) fn export(fixture: &mut Fixture) -> TransferInfo {
    let path = fixture.root.path().join("fake.fnzip");
    let prepared = fixture
        .store
        .prepare_export(&path, now(), processor, &mut DataTaskControl::silent())
        .unwrap();
    fixture
        .store
        .finish_export(prepared, processor, &mut DataTaskControl::silent())
        .unwrap()
}

pub(super) fn table(connection: &Connection, table: &str) -> Vec<Vec<Value>> {
    let mut statement = connection
        .prepare(&format!("SELECT * FROM {table} ORDER BY 1"))
        .unwrap();
    let count = statement.column_count();
    statement
        .query_map([], |row| {
            (0..count)
                .map(|column| row.get::<_, Value>(column))
                .collect()
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

pub(super) fn payloads(path: &Path) -> Vec<(String, Vec<u8>)> {
    let bytes = fs::read(path).unwrap();
    let archive = ZipArchive::from_slice(&bytes).unwrap();
    let mut entries = archive.entries();
    let mut files = Vec::new();
    while let Some(record) = entries.next_entry().unwrap() {
        let path = String::from_utf8(record.file_path().as_ref().to_vec()).unwrap();
        if record.is_dir() {
            files.push((path, Vec::new()));
            continue;
        }
        let entry = archive.get_entry(record.wayfinder()).unwrap();
        let mut result = Vec::new();
        if record.compression_method() == CompressionMethod::STORE {
            entry
                .verifying_reader(entry.data())
                .read_to_end(&mut result)
                .unwrap();
        } else {
            let decoder = flate2::bufread::DeflateDecoder::new(entry.data());
            entry
                .verifying_reader(decoder)
                .read_to_end(&mut result)
                .unwrap();
        }
        files.push((path, result));
    }
    files
}

pub(super) fn write(path: &Path, files: Vec<(String, Vec<u8>)>) {
    let mut output = Vec::new();
    let mut archive = ZipArchiveWriter::new(&mut output);
    for (path, bytes) in files {
        if path.ends_with('/') {
            archive.new_dir(path).create().unwrap();
            continue;
        }
        let (mut entry, config) = archive.new_file(path).start().unwrap();
        let mut writer = config.wrap(&mut entry);
        writer.write_all(&bytes).unwrap();
        let (_, descriptor) = writer.finish().unwrap();
        entry.finish(descriptor).unwrap();
    }
    archive.finish().unwrap();
    fs::write(path, output).unwrap();
}

pub(super) fn edit_json(path: &Path, entry: &str, edit: impl FnOnce(&mut serde_json::Value)) {
    let mut files = payloads(path);
    let bytes = &mut files.iter_mut().find(|(name, _)| name == entry).unwrap().1;
    let mut json = serde_json::from_slice(bytes).unwrap();
    edit(&mut json);
    *bytes = serde_json::to_vec(&json).unwrap();
    write(path, files);
}

pub(super) fn temporary(path: &Path) -> Vec<PathBuf> {
    fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(".fastnote-")
        })
        .collect()
}

pub(super) fn utc(local: fastnote_core::NaiveDateTime) -> Option<fastnote_core::DateTime<Utc>> {
    Some(local.and_utc())
}

pub(super) fn portable_values(connection: &Connection) -> Vec<(String, String)> {
    let mut statement = connection.prepare("SELECT key,value FROM app_settings WHERE key NOT IN ('general.autostart','general.first_run_done','appearance.ball_position','data.backup_dir','data.manual_backup_notice_ack','data.full_export_notice_ack','window.main_geometry') AND key NOT LIKE 'unknown.%' ORDER BY key").unwrap();
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

pub(super) fn device_setting(connection: &Connection, key: &str, value: &str) {
    connection
        .execute(
            "UPDATE app_settings SET value=?2 WHERE key=?1",
            params![key, value],
        )
        .unwrap();
}
