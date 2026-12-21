//! JSON column serialization and small `serde_json::Value` helpers.
#![allow(dead_code)]

use chrono::{SecondsFormat, Utc};
use serde_json::{Map, Value};

/// Parse a JSON string, returning `fallback` on null or parse error.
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

/// Serialize to JSON, returning `"null"` on error.
pub fn stringify_json(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_string())
}

/// Current UTC timestamp as ISO 8601 with milliseconds (`Z` suffix).
pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn as_obj(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

pub fn obj_or_empty(value: &Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// Shallow merge where `patch` keys (including explicit nulls) overwrite `base`.
pub fn merge_obj(base: &Value, patch: &Value) -> Value {
    let mut out = obj_or_empty(base);
    if let Some(p) = patch.as_object() {
        for (k, v) in p {
            out.insert(k.clone(), v.clone());
        }
    }
    Value::Object(out)
}

/// Return a copy of `value` with the listed keys removed.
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
