//! DATA-03/04：版本化 `.fnzip` 交换，显式安全校验，不执行通用整包解压。

mod archive;
mod export;
mod format;
mod import;
mod limits;
mod mapping;
mod portable_path;
mod records;
mod settings;
mod staging;
mod validate;

pub use export::PreparedExport;
pub use import::{install_import, prepare_import_baseline, PreparedImport};

use crate::data::{DataError, DataErrorCode};

fn invalid() -> DataError {
    DataError::new(DataErrorCode::ImportValidation)
}

fn archive_error(error: rawzip::Error) -> DataError {
    DataError::source(DataErrorCode::ImportFormat, std::io::Error::other(error))
}
