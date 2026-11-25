use crate::data::{DataError, DataErrorCode};

pub(super) const ARCHIVE_BYTES: u64 = 1024 * 1024 * 1024;
pub(super) const PAYLOAD_BYTES: u64 = 2 * ARCHIVE_BYTES;
pub(super) const ENTRIES: u64 = 1_200_000;
pub(super) const JSON_BYTES: u64 = 64 * 1024 * 1024;
pub(super) const ALL_JSON_BYTES: u64 = 256 * 1024 * 1024;
pub(super) const MARKDOWN_BYTES: u64 = 64 * 1024;
pub(super) const PATH_BYTES: usize = 4096;
pub(super) const DISK_RESERVE: u64 = 256 * 1024 * 1024;

pub(super) fn add(total: &mut u64, value: u64, limit: u64) -> Result<(), DataError> {
    *total = total
        .checked_add(value)
        .filter(|sum| *sum <= limit)
        .ok_or_else(|| DataError::new(DataErrorCode::ImportTooLarge))?;
    Ok(())
}

pub(super) fn ratio(uncompressed: u64, compressed: u64) -> Result<(), DataError> {
    if compressed
        .checked_mul(1032)
        .is_none_or(|maximum| uncompressed > maximum)
    {
        Err(DataError::new(DataErrorCode::ImportTooLarge))
    } else {
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Budget {
    pub total: u64,
    pub json: u64,
}

impl Budget {
    pub fn add(&mut self, bytes: u64, json: bool) -> Result<(), DataError> {
        add(&mut self.total, bytes, PAYLOAD_BYTES)?;
        if json {
            add(&mut self.json, bytes, ALL_JSON_BYTES)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_each_numeric_limit_checks_below_equal_above_and_overflow() {
        for limit in [
            ARCHIVE_BYTES,
            PAYLOAD_BYTES,
            ENTRIES,
            JSON_BYTES,
            ALL_JSON_BYTES,
            MARKDOWN_BYTES,
            fastnote_core::MAX_JOURNAL_ATTACHMENT_BYTES as u64,
        ] {
            for value in [limit - 1, limit] {
                assert!(add(&mut 0, value, limit).is_ok());
            }
            assert_eq!(
                add(&mut 0, limit + 1, limit).unwrap_err().code(),
                DataErrorCode::ImportTooLarge
            );
            let mut total = u64::MAX;
            assert!(add(&mut total, 1, u64::MAX).is_err());
        }
    }

    #[test]
    fn test_ratio_enforces_zero_and_the_exact_boundary() {
        assert!(ratio(0, 0).is_ok());
        assert!(ratio(1, 0).is_err());
        for value in [1031, 1032] {
            assert!(ratio(value, 1).is_ok());
        }
        assert!(ratio(1033, 1).is_err());
        assert!(ratio(1, u64::MAX).is_err());
    }

    #[test]
    fn test_total_and_json_budgets_apply_to_actual_incremental_bytes_independently() {
        for remaining in [2, 1, 0] {
            let mut payload = Budget {
                total: PAYLOAD_BYTES - remaining,
                json: 0,
            };
            assert_eq!(payload.add(1, false).is_ok(), remaining > 0);
            let mut json = Budget {
                total: 0,
                json: ALL_JSON_BYTES - remaining,
            };
            assert_eq!(json.add(1, true).is_ok(), remaining > 0);
        }
        let mut budget = Budget {
            total: 0,
            json: ALL_JSON_BYTES,
        };
        budget.add(1, false).unwrap();
        assert_eq!(budget.json, ALL_JSON_BYTES);
        assert!(budget.add(1, true).is_err());
    }
}
