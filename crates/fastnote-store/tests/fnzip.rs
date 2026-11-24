#![cfg(windows)]

#[allow(dead_code)]
#[path = "data_cases/support.rs"]
mod data_support;
#[path = "fnzip_cases/failures.rs"]
mod failures;
#[path = "fnzip_cases/fixed.rs"]
mod fixed;
#[path = "fnzip_cases/resources.rs"]
mod resources;
#[path = "fnzip_cases/roundtrip.rs"]
mod roundtrip;
#[path = "fnzip_cases/support.rs"]
mod support;
#[path = "fnzip_cases/validation.rs"]
mod validation;
