//! Port 1:1 dari 9router `src/shared/utils/keyAccess.js` (80 baris).
//!
//! Per-API-key access control: pure helpers (no DB, no request objects),
//! shared by the DB repo, the API routes and the engine.

#![allow(dead_code)]

use serde_json::{json, Value};

/// `KEY_ACCESS_MAX_ENTRIES` / `KEY_ACCESS_MAX_ENTRY_LENGTH` / `KEY_ACCESS_UNRESTRICTED`
/// asal dari `@/shared/constants/keyAccess.js` — didefinisikan di sana.
use crate::stub_shared_constants_keyAccess::key_access_unrestricted;

const DEFAULT_MAX_ENTRIES: usize = crate::stub_shared_constants_keyAccess::KEY_ACCESS_MAX_ENTRIES;
const DEFAULT_MAX_ENTRY_LENGTH: usize = crate::stub_shared_constants_keyAccess::KEY_ACCESS_MAX_ENTRY_LENGTH;

/// Panjang string dalam satuan JS `String.length` (UTF-16 code units).
fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// JS `String.prototype.trim()` — buang White_Space + LineTerminator.
fn js_trim(s: &str) -> String {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}').to_string()
}

/// Normalize an allow list: keep strings only, trim, drop empties,
/// de-duplicate case-insensitively (the first spelling wins). Order is preserved.
pub fn normalize_allow_list(list: &Value) -> Vec<String> {
    let Some(arr) = list.as_array() else { return Vec::new() };
    let mut seen: Vec<String> = Vec::new();
    let mut out: Vec<String> = Vec::new();
    for item in arr {
        let Some(s) = item.as_str() else { continue };
        let entry = js_trim(s);
        if entry.is_empty() {
            continue;
        }
        let k = entry.to_lowercase();
        if seen.iter().any(|x| x == &k) {
            continue;
        }
        seen.push(k);
        out.push(entry);
    }
    out
}

/// Build the access object from the two apiKeys columns.
/// Fails CLOSED: the restricted flag has its own INTEGER column, so a corrupt
/// or unparsable allow list can only ever shrink what a restricted key may
/// call (to nothing); it can never turn a restricted key into an unrestricted one.
pub fn key_access_from_columns(restricted_col: Option<i64>, allow_col: Option<&str>) -> Value {
    let restricted = restricted_col == Some(1);
    if !restricted {
        return json!({ "restricted": false, "allow": [] });
    }
    let mut parsed = Value::Array(vec![]);
    if let Some(s) = allow_col {
        if !s.is_empty() {
            if let Ok(v) = serde_json::from_str::<Value>(s) {
                parsed = v;
            }
        }
    }
    json!({ "restricted": true, "allow": normalize_allow_list(&parsed) })
}

/// Columns to persist for an access object (already validated/normalized).
/// Mengembalikan (accessRestricted, accessAllow JSON string) persis asal.
pub fn key_access_to_columns(access: &Value) -> (i64, String) {
    let value = if access.is_null() { key_access_unrestricted() } else { access.clone() };
    let restricted = value.get("restricted").and_then(Value::as_bool).unwrap_or(false);
    let allow = if restricted {
        value.get("allow").cloned().unwrap_or(Value::Array(vec![]))
    } else {
        Value::Array(vec![])
    };
    let normalized = if restricted { normalize_allow_list(&allow) } else { Vec::new() };
    (
        if restricted { 1 } else { 0 },
        serde_json::to_string(&normalized).unwrap_or_else(|_| "[]".to_string()),
    )
}

/// Validate client input for an access update ({ restricted, allow }).
/// Rejects rather than repairs: wrong types, too many entries, overlong
/// entries. `Result::Err(message)` = `{ ok: false, error: message }` asal.
pub fn validate_key_access_input(input: &Value) -> Result<Value, String> {
    let Some(obj) = input.as_object() else {
        return Err("access must be an object { restricted, allow }".to_string());
    };
    let extra: Vec<&str> = obj
        .keys()
        .map(|k| k.as_str())
        .filter(|k| *k != "restricted" && *k != "allow")
        .collect();
    if !extra.is_empty() {
        return Err(format!("access: unexpected field(s) {}", extra.join(", ")));
    }
    let Some(restricted) = obj.get("restricted").and_then(Value::as_bool) else {
        return Err("access.restricted must be a boolean".to_string());
    };
    let allow = obj.get("allow").cloned().unwrap_or(Value::Array(vec![]));
    let Some(arr) = allow.as_array() else {
        return Err("access.allow must be an array of strings".to_string());
    };
    if arr.iter().any(|e| e.as_str().is_none()) {
        return Err("access.allow must be an array of strings".to_string());
    }
    if arr.len() > DEFAULT_MAX_ENTRIES {
        return Err(format!("access.allow has more than {DEFAULT_MAX_ENTRIES} entries"));
    }
    if arr.iter().any(|e| js_len(&js_trim(e.as_str().unwrap_or(""))) > DEFAULT_MAX_ENTRY_LENGTH) {
        return Err(format!(
            "access.allow entries must be at most {DEFAULT_MAX_ENTRY_LENGTH} characters"
        ));
    }
    Ok(json!({ "restricted": restricted, "allow": normalize_allow_list(&allow) }))
}

pub fn module_name() -> &'static str {
    "src/shared/utils/keyAccess.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_dedup_case_insensitive_first_spelling_wins() {
        let v = json!(["MAIN", " main ", "", 42, "GPT-5", "gpt-5"]);
        assert_eq!(normalize_allow_list(&v), vec!["MAIN".to_string(), "GPT-5".to_string()]);
        assert_eq!(normalize_allow_list(&json!({"a": 1})), Vec::<String>::new());
    }

    #[test]
    fn from_columns_fails_closed_on_corrupt_allow() {
        assert_eq!(
            key_access_from_columns(Some(1), Some("not-json")),
            json!({ "restricted": true, "allow": [] })
        );
        assert_eq!(
            key_access_from_columns(Some(0), Some("[\"gpt-5\"]")),
            json!({ "restricted": false, "allow": [] })
        );
    }

    #[test]
    fn to_columns_unrestricted_clears_allow() {
        let (restricted, allow) = key_access_to_columns(&json!({ "restricted": false, "allow": ["x"] }));
        assert_eq!((restricted, allow.as_str()), (0, "[]"));
        let (restricted, allow) = key_access_to_columns(&json!({ "restricted": true, "allow": [" A ", "a", "B"] }));
        assert_eq!((restricted, allow.as_str()), (1, "[\"A\",\"B\"]"));
    }

    #[test]
    fn validate_rejects_extra_fields_and_overlong() {
        assert!(validate_key_access_input(&json!({ "restricted": true, "allow": [], "x": 1 })).is_err());
        assert!(validate_key_access_input(&json!({ "restricted": "yes", "allow": [] })).is_err());
        assert!(validate_key_access_input(&json!({ "restricted": true, "allow": [1] })).is_err());
        let long = "a".repeat(257);
        assert!(validate_key_access_input(&json!({ "restricted": true, "allow": [long] })).is_err());
        assert_eq!(
            validate_key_access_input(&json!({ "restricted": true })).unwrap(),
            json!({ "restricted": true, "allow": [] })
        );
    }
}
