//! Helper keyAccess 1:1 dari 9router `src/shared/utils/keyAccess.js` +
//! `src/shared/constants/keyAccess.js`, dipakai apiKeysRepo & barrel
//! (exportDb/importDb). File ini BUKAN file asal di 9router db/ — helper
//! eksternal yang di-port kesini agar folder db/ tetap mandiri.
//!
//! Mapping: keyAccessFromColumns→key_access_from_columns,
//! keyAccessToColumns→key_access_to_columns,
//! validateKeyAccessInput→validate_key_access_input,
//! normalizeAllowList→normalize_allow_list.
#![allow(dead_code)]

use serde_json::{json, Value};

pub const KEY_ACCESS_MAX_ENTRIES: usize = 200;
pub const KEY_ACCESS_MAX_ENTRY_LENGTH: usize = 256;

/// KEY_ACCESS_UNRESTRICTED = { restricted: false, allow: [] }
pub fn key_access_unrestricted() -> Value {
    json!({ "restricted": false, "allow": [] })
}

/// `normalizeAllowList(list)`: strings only, trim, drop empties,
/// dedup case-insensitive (first spelling wins), order preserved.
pub fn normalize_allow_list(list: &Value) -> Vec<String> {
    let Some(arr) = list.as_array() else { return Vec::new() };
    let mut seen: Vec<String> = Vec::new();
    let mut out: Vec<String> = Vec::new();
    for item in arr {
        let Some(s) = item.as_str() else { continue };
        let entry = s.trim();
        if entry.is_empty() {
            continue;
        }
        let k = entry.to_lowercase();
        if seen.contains(&k) {
            continue;
        }
        seen.push(k);
        out.push(entry.to_string());
    }
    out
}

/// `keyAccessFromColumns(restrictedCol, allowCol)` — fails CLOSED.
pub fn key_access_from_columns(restricted_col: Option<i64>, allow_col: Option<&str>) -> Value {
    let restricted = restricted_col == Some(1);
    if !restricted {
        return json!({ "restricted": false, "allow": [] });
    }
    let mut parsed: Vec<String> = Vec::new();
    if let Some(s) = allow_col {
        if !s.is_empty() {
            if let Ok(v) = serde_json::from_str::<Value>(s) {
                parsed = normalize_allow_list(&v);
            }
        }
    }
    json!({ "restricted": true, "allow": parsed })
}

/// `keyAccessToColumns(access)` → (accessRestricted, accessAllow JSON string)
pub fn key_access_to_columns(access: &Value) -> (i64, String) {
    let restricted = access.get("restricted").and_then(Value::as_bool).unwrap_or(false);
    let allow = if restricted {
        normalize_allow_list(access.get("allow").cloned().as_ref().map(|v| v).unwrap_or(&Value::Null))
    } else {
        Vec::new()
    };
    (
        if restricted { 1 } else { 0 },
        serde_json::to_string(&allow).unwrap_or_else(|_| "[]".to_string()),
    )
}

/// `validateKeyAccessInput(input)` → Err(message) | Ok(normalized value).
pub fn validate_key_access_input(input: &Value) -> Result<Value, String> {
    let Some(obj) = input.as_object() else {
        return Err("access must be an object { restricted, allow }".to_string());
    };
    let extra: Vec<String> = obj.keys().filter(|k| *k != "restricted" && *k != "allow").cloned().collect();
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
    if arr.len() > KEY_ACCESS_MAX_ENTRIES {
        return Err(format!("access.allow has more than {KEY_ACCESS_MAX_ENTRIES} entries"));
    }
    if arr.iter().any(|e| e.as_str().unwrap_or("").trim().chars().count() > KEY_ACCESS_MAX_ENTRY_LENGTH) {
        return Err(format!("access.allow entries must be at most {KEY_ACCESS_MAX_ENTRY_LENGTH} characters"));
    }
    Ok(json!({ "restricted": restricted, "allow": normalize_allow_list(&allow) }))
}

pub fn module_name() -> &'static str {
    "src/shared/utils/keyAccess.js"
}
