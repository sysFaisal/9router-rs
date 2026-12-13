//! Port dari 9router `src/lib/db/helpers/jsonCol.js`:
//! parseJson/stringifyJson (fallback null bila gagal parse).
//! Ditambah helper nilai kecil yang dipakai berulang di repos (baca field
//! dari serde_json::Value tanpa mengubah key JSON apa pun).
#![allow(dead_code)]

use chrono::{SecondsFormat, Utc};
use serde_json::{Map, Value};

/// `parseJson(str, fallback = null)`: null input → fallback; non-string
/// diteruskan apa adanya; gagal parse → fallback.
pub fn parse_json(input: Option<&str>, fallback: Value) -> Value {
    let Some(s) = input else { return fallback };
    parse_json_value(&Value::String(s.to_string()), fallback)
}

pub fn parse_json_value(input: &Value, fallback: Value) -> Value {
    match input {
        Value::Null => fallback,
        Value::String(s) => serde_json::from_str(s).unwrap_or(fallback),
        other => other.clone(),
    }
}

/// `stringifyJson(value)`: JSON.stringify(value ?? null).
pub fn stringify_json(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_string())
}

/// JS `new Date().toISOString()` — UTC, milidetik, akhiran Z.
pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn as_obj(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

pub fn obj_or_empty(value: &Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// Shallow merge `{ ...base, ...patch }` seperti spread JS (kunci patch
/// menimpa base, termasuk null eksplisit).
pub fn merge_obj(base: &Value, patch: &Value) -> Value {
    let mut out = obj_or_empty(base);
    if let Some(p) = patch.as_object() {
        for (k, v) in p {
            out.insert(k.clone(), v.clone());
        }
    }
    Value::Object(out)
}

/// `{ id, provider, ..., ...rest }` destructure JS: buang field kolom,
/// sisakan sisanya sebagai objek JSON (kolom `data`).
pub fn strip_fields(value: &Value, fields: &[&str]) -> Value {
    let mut out = Map::new();
    if let Some(m) = value.as_object() {
        for (k, v) in m {
            if !fields.contains(&k.as_str()) {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    Value::Object(out)
}

pub fn get_str<'a>(obj: &'a Value, key: &str) -> Option<&'a str> {
    obj.get(key).and_then(Value::as_str)
}

pub fn get_i64(obj: &Value, key: &str) -> Option<i64> {
    match obj.get(key) {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        _ => None,
    }
}

pub fn get_f64(obj: &Value, key: &str) -> Option<f64> {
    obj.get(key).and_then(Value::as_f64)
}

pub fn get_bool(obj: &Value, key: &str) -> Option<bool> {
    obj.get(key).and_then(Value::as_bool)
}

pub fn module_name() -> &'static str {
    "src/lib/db/helpers/jsonCol.js"
}
