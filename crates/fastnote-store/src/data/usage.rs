use std::fs;
use std::path::Path;

use fastnote_core::data::StorageUsage;

use crate::SqliteSettings;

impl SqliteSettings {
    /// DATA-01 §5.2：独立统计各行，部分失败不影响数据库正常使用。
    pub fn storage_usage(&self, database: &Path) -> StorageUsage {
        let image = self.connection.query_row("SELECT count(*),COALESCE(sum(byte_size+thumbnail_size),0) FROM journal_attachments", [], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))).ok().and_then(|(count, bytes)| Some((u64::try_from(count).ok()?, u64::try_from(bytes).ok()?)));
        let text = self.connection.query_row("SELECT (SELECT COALESCE(sum(length(CAST(title AS BLOB))+length(CAST(description AS BLOB))),0) FROM tasks)+(SELECT COALESCE(sum(length(CAST(content AS BLOB))),0) FROM notes)+(SELECT COALESCE(sum(length(CAST(content AS BLOB))),0) FROM journal_entries)+(SELECT COALESCE(sum(length(CAST(description AS BLOB))),0) FROM plans)", [], |row| row.get::<_, i64>(0)).ok().and_then(|bytes| u64::try_from(bytes).ok());
        let physical = physical_bytes(database).ok();
        let directory = database
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        StorageUsage {
            directory: directory.clone(),
            database: database.to_path_buf(),
            database_bytes: physical,
            image_count: image.map(|value| value.0),
            image_bytes: image.map(|value| value.1),
            text_bytes: text,
            other_bytes: physical
                .zip(image)
                .zip(text)
                .map(|((total, (_, images)), text)| {
                    total.saturating_sub(images.saturating_add(text))
                }),
            available_bytes: super::available_space(&directory).ok(),
        }
    }
}

pub(crate) fn physical_bytes(database: &Path) -> Result<u64, std::io::Error> {
    let mut total = 0u64;
    for suffix in ["", "-wal", "-shm"] {
        let mut path = database.as_os_str().to_os_string();
        path.push(suffix);
        match fs::metadata(Path::new(&path)) {
            Ok(meta) => {
                total = total
                    .checked_add(meta.len())
                    .ok_or_else(|| std::io::Error::other("database size overflow"))?
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && !suffix.is_empty() => {}
            Err(error) => return Err(error),
        }
    }
    Ok(total)
}
