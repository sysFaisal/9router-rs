//! App version from `CARGO_PKG_VERSION` and backup timestamp slug.
#![allow(dead_code)]

use chrono::Local;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Return the crate version from `Cargo.toml`.
pub fn get_app_version() -> &'static str {
    APP_VERSION
}

/// Local timestamp formatted as `YYYYMMDD-HHMMSS`.
pub fn timestamp_slug() -> String {
    Local::now().format("%Y%m%d-%H%M%S").to_string()
}

pub fn module_name() -> &'static str {
    "src/lib/db/version.js"
}
