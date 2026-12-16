//! Port dari 9router `src/lib/db/version.js`.
//! `APP_VERSION` single-source dari `CARGO_PKG_VERSION` (Cargo.toml;
//! versi itu diparitaskan ke `package.json` upstream 9router).
#![allow(dead_code)]

use chrono::Local;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// `getAppVersion()` — JS membaca package.json (cwd), fallback "0.0.0";
/// di sini compile-time dari Cargo.toml (paritas package.json upstream).
pub fn get_app_version() -> &'static str {
    APP_VERSION
}

/// `timestampSlug(date)` — format YYYYMMDD-HHMMSS (waktu lokal, seperti JS).
pub fn timestamp_slug() -> String {
    Local::now().format("%Y%m%d-%H%M%S").to_string()
}

pub fn module_name() -> &'static str {
    "src/lib/db/version.js"
}
