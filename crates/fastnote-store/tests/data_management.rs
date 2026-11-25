#![cfg(windows)]

#[path = "data_cases/backups.rs"]
mod backups;
#[path = "data_cases/baseline.rs"]
mod baseline;
#[path = "data_cases/directories.rs"]
mod directories;
#[path = "data_cases/failures.rs"]
mod failures;
#[path = "data_cases/restart.rs"]
mod restart;
#[path = "data_cases/restore.rs"]
mod restore;
#[path = "data_cases/restore_failures.rs"]
mod restore_failures;
#[path = "data_cases/snapshots.rs"]
mod snapshots;
#[path = "data_cases/storage.rs"]
mod storage;
#[path = "data_cases/support.rs"]
mod support;
