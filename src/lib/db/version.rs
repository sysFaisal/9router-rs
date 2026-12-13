//! Port dari 9router `src/lib/db/version.js`.
//! ponytail: APP_VERSION hardcode 0.6.2 (versi package.json 9router asal,
//! sesuai instruksi task) alih-alih baca cwd package.json. Naikkan manual
//! saat rilis 9road menumpang versi asal.
#![allow(dead_code)]

use chrono::Local;

pub const APP_VERSION: &str = "0.6.2";

/// `getAppVersion()` — JS membaca package.json (cwd), fallback "0.0.0".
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
