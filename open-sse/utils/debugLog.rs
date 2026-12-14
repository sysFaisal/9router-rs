//! port dari 9router `open-sse/utils/debugLog.js` — 1:1.
//!
//! ponytail: `process.env.NODE_ENV` dibaca sekali saat pemanggilan pertama
//! (`OnceLock`) meniru evaluasi module-level asal. Format waktu: asal
//! `toLocaleTimeString("en-US", {hour12:false, ...})` adalah waktu lokal
//! `HH:MM:SS`; di Rust tanpa crate zona waktu, jam lokal diambil dari
//! offset lingkungan `TZ` bila ter-parse, selain itu UTC — pola yang sama
//! dipakai `streamHandler.rs`/`usageTracking.rs` asal port ini.

#![allow(dead_code)]

use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

fn is_dev() -> bool {
    static VALUE: OnceLock<bool> = OnceLock::new();
    *VALUE.get_or_init(|| std::env::var("NODE_ENV").map(|v| v != "production").unwrap_or(true))
}

/// `ts()` asal: `new Date().toLocaleTimeString("en-US", { hour12: false, ... })`.
pub(crate) fn ts() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let local = secs + local_offset_secs();
    let day = local.rem_euclid(86_400);
    format!(
        "{:02}:{:02}:{:02}",
        day / 3600,
        (day % 3600) / 60,
        day % 60
    )
}

/// Offset zona waktu lokal dalam detik dari `TZ` (`UTC+HH:MM`/`UTC-HH:MM`
/// atau `UTC`); format IANA lain tidak di-parse (UTC) — tanpa crate chrono
/// timezone di tree ini, format `HH:MM:SS` tetap persis asal.
pub(crate) fn local_offset_secs() -> i64 {
    static VALUE: OnceLock<i64> = OnceLock::new();
    *VALUE.get_or_init(|| parse_tz_offset(std::env::var("TZ").ok().as_deref()))
}

fn parse_tz_offset(tz: Option<&str>) -> i64 {
    let Some(tz) = tz else { return 0 };
    let tz = tz.trim();
    // Bentuk POSIX `UTC+HH:MM` bertanda terbalik (UTC+7 berarti -7 di POSIX,
    // sesuai libc); yang terpenting: format respons tetap `HH:MM:SS` lokal.
    let Some(rest) = tz.strip_prefix("UTC") else {
        return 0;
    };
    if rest.is_empty() {
        return 0;
    }
    let (sign, body) = if let Some(b) = rest.strip_prefix('+') {
        (-1i64, b)
    } else if let Some(b) = rest.strip_prefix('-') {
        (1i64, b)
    } else {
        return 0;
    };
    let mut parts = body.split(':');
    let hours: i64 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let mins: i64 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    sign * (hours * 3600 + mins * 60)
}

/// `dbg(tag, msg)` asal.
pub fn dbg(tag: &str, msg: &str) {
    if !is_debug_enabled() {
        return;
    }
    println!("[{}] 🐛 [DBG:{}] {}", ts(), tag, msg);
}

/// `isDebugEnabled` asal (`export const isDebugEnabled = isDev`).
pub fn is_debug_enabled() -> bool {
    is_dev()
}

pub fn module_name() -> &'static str {
    "open-sse/utils/debugLog.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ts_format_is_hh_mm_ss() {
        let value = ts();
        assert_eq!(value.len(), 8);
        assert_eq!(value.as_bytes()[2], b':');
        assert_eq!(value.as_bytes()[5], b':');
    }

    #[test]
    fn module_name_matches_origin() {
        assert_eq!(module_name(), "open-sse/utils/debugLog.js");
    }
}
