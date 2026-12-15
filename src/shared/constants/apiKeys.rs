//! Port 1:1 dari 9router `src/shared/constants/apiKeys.js` (29 baris).
//!
//! Editable API key metadata (name + free-text note). The API rejects input
//! beyond these bounds (400) instead of truncating it silently.

#![allow(dead_code)]

pub const API_KEY_NAME_MAX_LENGTH: usize = 100;
pub const API_KEY_NOTE_MAX_LENGTH: usize = 500;

/// `KEY_LIMIT_TYPES` asal: [{ value, label }].
pub const KEY_LIMIT_TYPES: [(&str, &str); 2] = [("usd", "USD ($)"), ("tokens", "Tokens")];

/// `KEY_LIMIT_RESETS` asal: [{ value, label, per }].
pub const KEY_LIMIT_RESETS: [(&str, &str, &str); 4] = [
    ("never", "Never", "in total"),
    ("daily", "Daily", "per day"),
    ("weekly", "Weekly", "per week"),
    ("monthly", "Monthly", "per month"),
];

pub const KEY_LIMIT_DEFAULT_RESET: &str = "monthly";
/// `KEY_LIMIT_WARN_RATIO` asal: ambang meter dashboard berubah amber.
pub const KEY_LIMIT_WARN_RATIO: f64 = 0.8;
/// `KEY_LIMIT_MAX` asal: { usd: 1_000_000, tokens: 1_000_000_000_000 }.
pub const KEY_LIMIT_MAX_USD: f64 = 1_000_000.0;
pub const KEY_LIMIT_MAX_TOKENS: f64 = 1_000_000_000_000.0;

/// `KEY_EXPIRY_PRESETS` asal: [{ value, label, days }].
pub const KEY_EXPIRY_PRESETS: [(&str, &str, Option<i64>); 5] = [
    ("never", "Never", None),
    ("7d", "7 days", Some(7)),
    ("30d", "30 days", Some(30)),
    ("90d", "90 days", Some(90)),
    ("custom", "Custom date", None),
];

pub fn module_name() -> &'static str {
    "src/shared/constants/apiKeys.js"
}
