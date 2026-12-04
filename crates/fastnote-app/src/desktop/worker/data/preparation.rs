use fastnote_store::data::{DataError, DataErrorCode, PreparedRestore};
use fastnote_store::fnzip::{PreparedExport, PreparedImport};

use crate::desktop::data::DataOperation;

pub(super) enum Prepared {
    Restore(PreparedRestore),
    Export(PreparedExport),
    Import(PreparedImport),
}

impl Prepared {
    pub(super) fn matches(&self, operation: &DataOperation) -> bool {
        matches!(
            (self, operation),
            (Self::Restore(_), DataOperation::Restore { .. })
                | (Self::Export(_), DataOperation::Export { .. })
                | (Self::Import(_), DataOperation::Import { .. })
        )
    }

    pub(super) fn discard(self) -> Result<(), DataError> {
        match self {
            Self::Restore(source) => source.discard(),
            Self::Export(source) => source.discard(),
            Self::Import(source) => source.discard(),
        }
    }
}

pub(super) fn invalid(operation: &DataOperation) -> DataError {
    DataError::new(match operation {
        DataOperation::Restore { .. } => DataErrorCode::BackupInvalid,
        DataOperation::Import { .. } => DataErrorCode::ImportFormat,
        _ => DataErrorCode::ExportFailed,
    })
}
