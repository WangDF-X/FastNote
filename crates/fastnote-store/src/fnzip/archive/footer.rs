//! 补充 rawzip 未公开的卷号/声明边界核验；容器解析与写入仍由 rawzip 承担。

use rawzip::{FileReader, ReaderAt, ZipArchive};

use crate::data::{DataError, DataErrorCode};

use super::super::limits;

pub(super) struct Footer {
    pub directory_end: u64,
    pub count: u64,
}

pub(super) fn require(condition: bool) -> Result<(), DataError> {
    if condition {
        Ok(())
    } else {
        Err(DataError::new(DataErrorCode::ImportFormat))
    }
}

pub(super) fn bytes<const N: usize>(
    reader: &impl ReaderAt,
    offset: u64,
) -> Result<[u8; N], DataError> {
    let mut bytes = [0; N];
    reader
        .read_exact_at(&mut bytes, offset)
        .map_err(|error| DataError::source(DataErrorCode::ImportFormat, error))?;
    Ok(bytes)
}

pub(super) fn u16_at(bytes: &[u8], offset: usize) -> Result<u16, DataError> {
    let end = offset
        .checked_add(2)
        .ok_or_else(|| DataError::new(DataErrorCode::ImportFormat))?;
    let part = bytes
        .get(offset..end)
        .ok_or_else(|| DataError::new(DataErrorCode::ImportFormat))?;
    Ok(u16::from_le_bytes(part.try_into().map_err(|_| {
        DataError::new(DataErrorCode::ImportFormat)
    })?))
}

pub(super) fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, DataError> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| DataError::new(DataErrorCode::ImportFormat))?;
    let part = bytes
        .get(offset..end)
        .ok_or_else(|| DataError::new(DataErrorCode::ImportFormat))?;
    Ok(u32::from_le_bytes(part.try_into().map_err(|_| {
        DataError::new(DataErrorCode::ImportFormat)
    })?))
}

fn u64_at(bytes: &[u8], offset: usize) -> Result<u64, DataError> {
    let end = offset
        .checked_add(8)
        .ok_or_else(|| DataError::new(DataErrorCode::ImportFormat))?;
    let part = bytes
        .get(offset..end)
        .ok_or_else(|| DataError::new(DataErrorCode::ImportFormat))?;
    Ok(u64::from_le_bytes(part.try_into().map_err(|_| {
        DataError::new(DataErrorCode::ImportFormat)
    })?))
}

pub(super) fn check(archive: &ZipArchive<FileReader>, length: u64) -> Result<Footer, DataError> {
    require(archive.end_offset() == length)?; // 禁止追加/隐藏的后缀归档。
    let eocd = archive.eocd_offset();
    let reader = archive.get_ref();
    let tail = bytes::<22>(reader, eocd)?;
    require(u32_at(&tail, 0)? == 0x06054b50)?;
    require(u16_at(&tail, 4)? == 0 && u16_at(&tail, 6)? == 0)?;
    require(u16_at(&tail, 8)? == u16_at(&tail, 10)?)?;
    let count = u64::from(u16_at(&tail, 10)?);
    let size = u64::from(u32_at(&tail, 12)?);
    let offset = u64::from(u32_at(&tail, 16)?);
    let sentinel = count == u16::MAX as u64 || size == u32::MAX as u64 || offset == u32::MAX as u64;
    let locator = if eocd >= 20 {
        Some(bytes::<20>(reader, eocd - 20)?)
    } else {
        None
    };
    let has_zip64 = locator
        .as_ref()
        .is_some_and(|value| value[..4] == [0x50, 0x4b, 0x06, 0x07]);
    let (count, size, offset, end) = if has_zip64 {
        let locator = locator.ok_or_else(|| DataError::new(DataErrorCode::ImportFormat))?;
        require(u32_at(&locator, 4)? == 0 && u32_at(&locator, 16)? == 1)?;
        let head_offset = u64_at(&locator, 8)?;
        require(head_offset < eocd.saturating_sub(20))?;
        let head = bytes::<56>(reader, head_offset)?;
        require(u32_at(&head, 0)? == 0x06064b50)?;
        let record_size = u64_at(&head, 4)?;
        require(
            record_size >= 44
                && head_offset
                    .checked_add(12)
                    .and_then(|n| n.checked_add(record_size))
                    == eocd.checked_sub(20),
        )?;
        require(u32_at(&head, 16)? == 0 && u32_at(&head, 20)? == 0)?;
        require(u64_at(&head, 24)? == u64_at(&head, 32)?)?;
        let actual_count = u64_at(&head, 32)?;
        let actual_size = u64_at(&head, 40)?;
        let actual_offset = u64_at(&head, 48)?;
        require(count == u16::MAX as u64 || count == actual_count)?;
        require(size == u32::MAX as u64 || size == actual_size)?;
        require(offset == u32::MAX as u64 || offset == actual_offset)?;
        (actual_count, actual_size, actual_offset, head_offset)
    } else {
        require(!sentinel)?;
        (count, size, offset, eocd)
    };
    if count > limits::ENTRIES {
        return Err(DataError::new(DataErrorCode::ImportTooLarge));
    }
    require(count == archive.entries_hint())?;
    require(offset == archive.directory_offset() && offset.checked_add(size) == Some(end))?;
    Ok(Footer {
        directory_end: end,
        count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fixed_width_integer_reading_rejects_out_of_bounds_and_offset_overflow() {
        let bytes = [1; 8];
        assert!(u16_at(&bytes, 6).is_ok());
        assert!(u32_at(&bytes, 4).is_ok());
        assert!(u64_at(&bytes, 0).is_ok());
        for offset in [8, usize::MAX] {
            assert!(u16_at(&bytes, offset).is_err());
            assert!(u32_at(&bytes, offset).is_err());
            assert!(u64_at(&bytes, offset).is_err());
        }
    }
}
