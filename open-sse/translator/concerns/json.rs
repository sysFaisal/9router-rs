//! Port dari 9router `open-sse/translator/concerns/json.js`.
//! `safeParseJSON` — Safe JSON.parse: non-string passthrough; on parse error
//! return caller-chosen `fallback`.
//! Mapping nama JS->Rust: `safeParseJSON` -> `safe_parse_json`.

use serde_json::Value;

/// `safeParseJSON(str, fallback)` --> `safe_parse_json(value, fallback)`.
/// Non-string -> value apa adanya; string invalid -> `fallback`.
/// (Signature identik `safe_parse_json` lokal di `formats/gemini.rs`.)
pub fn safe_parse_json(value: &Value, fallback: Value) -> Value {
    match value.as_str() {
        None => value.clone(),
        Some(s) => serde_json::from_str(s).unwrap_or(fallback),
    }
}
