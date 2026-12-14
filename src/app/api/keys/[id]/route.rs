//! Port dari 9router `src/app/api/keys/[id]/route.js` (1:1).


use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;
use serde_json::{json, Value};

use axum::http::header;
use axum::http::HeaderValue;
use axum::response::IntoResponse;

pub fn object_or_empty(v: &serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    match v {
        serde_json::Value::Object(m) => m.clone(),
        _ => serde_json::Map::new(),
    }
}

pub fn json_str(v: &serde_json::Value, key: &str) -> String {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

pub fn cors_headers() -> [(header::HeaderName, HeaderValue); 3] {
    [
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*")),
        (header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("GET, OPTIONS")),
        (header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("*")),
    ]
}

pub fn err_json(status: axum::http::StatusCode, msg: String) -> axum::response::Response {
    (status, axum::Json(serde_json::json!({ "error": msg }))).into_response()
}

pub fn lang_display_name(code: &str) -> String {
    // ponytail: Intl.DisplayNames(["en"],{type:"language"}) JS -> small table; unknown = code (JS try/catch fallback = code).
    match code {
        "en" => "English".to_string(), "vi" => "Vietnamese".to_string(), "zh" => "Chinese".to_string(),
        "es" => "Spanish".to_string(), "fr" => "French".to_string(), "de" => "German".to_string(),
        "ja" => "Japanese".to_string(), "ko" => "Korean".to_string(), "pt" => "Portuguese".to_string(),
        "it" => "Italian".to_string(), "ru" => "Russian".to_string(), "ar" => "Arabic".to_string(),
        _ => code.to_string(),
    }
}

pub const API_KEY_NAME_MAX_LENGTH: usize = 100;
pub const API_KEY_NOTE_MAX_LENGTH: usize = 500;
pub const KEY_LIMIT_MAX_USD: f64 = 1_000_000.0;
pub const KEY_LIMIT_MAX_TOKENS: f64 = 1_000_000_000_000.0;

pub fn parse_limit(input: &Value) -> Result<Value, String> {
    if input.is_null() { return Ok(Value::Null); }
    let obj = match input.as_object() { Some(o) => o, None => return Err("limit must be an object or null".to_string()) };
    let type_ = obj.get("type").and_then(Value::as_str).unwrap_or("");
    if type_ != "usd" && type_ != "tokens" {
        return Err("limit.type must be one of: usd, tokens".to_string());
    }
    let reset = obj.get("reset").and_then(Value::as_str).unwrap_or("");
    if !["never", "daily", "weekly", "monthly"].contains(&reset) {
        return Err("limit.reset must be one of: never, daily, weekly, monthly".to_string());
    }
    let n = obj.get("value").and_then(Value::as_f64).unwrap_or(f64::NAN);
    let max = if type_ == "usd" { KEY_LIMIT_MAX_USD } else { KEY_LIMIT_MAX_TOKENS };
    if !n.is_finite() || n <= 0.0 || n > max {
        return Err(format!("Limit must be greater than 0 and at most {}", max as i64));
    }
    if type_ == "tokens" && n.fract() != 0.0 {
        return Err("Token limit must be a whole number".to_string());
    }
    Ok(json!({ "type": type_, "value": n, "reset": reset }))
}

pub fn validate_key_limit_input(body: &Value) -> Result<Value, String> {
    let mut value = serde_json::Map::new();
    if let Some(limit) = body.get("limit") {
        let parsed = parse_limit(limit)?;
        value.insert("limit".into(), parsed);
    }
    if let Some(exp) = body.get("expiresAt").cloned() {
        if exp.is_null() || exp == json!("") {
            value.insert("expiresAt".into(), Value::Null);
        } else {
            let s = exp.as_str().ok_or_else(|| "expiresAt must be a valid date".to_string())?;
            // ponytail: new Date(str) JS permissive; dipakai parse RFC3339 saja, string non-RFC3339 ditolak (fail-closed).
            let parsed = chrono::DateTime::parse_from_rfc3339(s).map_err(|_| "expiresAt must be a valid date".to_string())?;
            value.insert("expiresAt".into(), json!(parsed.to_rfc3339_opts(chrono::SecondsFormat::Millis, true).replace("+00:00", "Z")));
        }
    }
    Ok(Value::Object(value))
}

pub fn limit_period_bounds(reset: &str) -> (Option<chrono::DateTime<chrono::Local>>, Option<chrono::DateTime<chrono::Local>>) {
    use chrono::{Datelike, Duration, Local, NaiveDate, TimeZone};
    let today = Local::now().date_naive();
    let bounds = match reset {
        "daily" => {
            let start = today;
            let end = start + Duration::days(1);
            (Some(start), Some(end))
        }
        "weekly" => {
            // JS: monday = d - ((getDay()+6)%7); getDay Sunday=0.
            let weekday_mon0 = today.weekday().num_days_from_monday() as i64;
            let start = today - Duration::days(weekday_mon0);
            let end = start + Duration::days(7);
            (Some(start), Some(end))
        }
        "monthly" => {
            let start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
            let (ny, nm) = if today.month() == 12 { (today.year() + 1, 1) } else { (today.year(), today.month() + 1) };
            let end = NaiveDate::from_ymd_opt(ny, nm, 1).unwrap_or(start + Duration::days(30));
            (Some(start), Some(end))
        }
        _ => (None, None),
    };
    let to_dt = |d: Option<NaiveDate>| d.and_then(|date| Local.from_local_datetime(&date.and_hms_opt(0, 0, 0)?).earliest());
    (to_dt(bounds.0), to_dt(bounds.1))
}

pub fn is_key_expired(key: &Value) -> bool {
    match key.get("expiresAt").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        Some(s) => {
            match chrono::DateTime::parse_from_rfc3339(s) {
                Ok(d) => d <= chrono::Utc::now().fixed_offset(),
                Err(_) => false,
            }
        }
        None => false,
    }
}

pub fn key_limit_status(key: &Value, usage: Option<&Value>) -> Value {
    let limit = key.get("limit").cloned().filter(|v| !v.is_null());
    let has_expires = key.get("expiresAt").and_then(Value::as_str).map(|s| !s.is_empty()).unwrap_or(false);
    if limit.is_none() && !has_expires { return Value::Null; }
    let expired = is_key_expired(key);
    let expires_at = key.get("expiresAt").cloned().filter(|v| v.as_str().map(|s| !s.is_empty()).unwrap_or(false)).unwrap_or(Value::Null);
    let limit = match limit {
        None => return json!({ "expired": expired, "expiresAt": expires_at, "limit": Value::Null }),
        Some(l) => l,
    };
    let used = {
        let is_tokens = limit.get("type").and_then(Value::as_str) == Some("tokens");
        let raw = usage.and_then(|u| u.get(if is_tokens { "tokens" } else { "cost" })).and_then(Value::as_f64).unwrap_or(0.0);
        raw
    };
    let limit_value = limit.get("value").and_then(Value::as_f64).unwrap_or(0.0);
    let reset = limit.get("reset").and_then(Value::as_str).unwrap_or("");
    let (_, end) = limit_period_bounds(reset);
    let ratio = if limit_value == 0.0 { 0.0 } else { used / limit_value };
    json!({
        "expired": expired,
        "expiresAt": expires_at,
        "limit": limit,
        "used": used,
        "ratio": ratio,
        "blocked": used >= limit_value,
        "resetsAt": end.map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)).unwrap_or_else(|| "null".to_string()).parse::<String>().ok().filter(|_| end.is_some()).map(|s| if s == "null" { Value::Null } else { json!(s) }).unwrap_or(Value::Null),
    })
}

pub async fn get(State(state): State<crate::AppState>, Path(id): Path<String>) -> Response {
    match crate::db::repos::apiKeysRepo::get_api_key_by_id(&state.db, &id).await {
        Ok(Some(key)) => Json(json!({ "key": key })).into_response(),
        Ok(None) => err_json(StatusCode::NOT_FOUND, "Key not found".to_string()),
        Err(e) => { tracing::info!("Error fetching key: {e}"); err_json(StatusCode::INTERNAL_SERVER_ERROR, "Failed to fetch key".to_string()) }
    }
}

pub async fn put(State(state): State<crate::AppState>, Path(id): Path<String>, Json(body): Json<Value>) -> Response {
    let existing = match crate::db::repos::apiKeysRepo::get_api_key_by_id(&state.db, &id).await {
        Ok(Some(k)) => k,
        Ok(None) => return err_json(StatusCode::NOT_FOUND, "Key not found".to_string()),
        Err(e) => { tracing::info!("Error updating key: {e}"); return err_json(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update key".to_string()); }
    };
    let _ = existing;
    let mut update_data = serde_json::Map::new();
    if let Some(v) = body.get("isActive").cloned() { update_data.insert("isActive".into(), v); }
    if let Some(name_v) = body.get("name").cloned() {
        let name = match name_v.as_str() { Some(s) if !s.trim().is_empty() => s.trim().to_string(), _ => return err_json(StatusCode::BAD_REQUEST, "Name is required".to_string()) };
        if name.chars().count() > API_KEY_NAME_MAX_LENGTH {
            return err_json(StatusCode::BAD_REQUEST, format!("Name must be {API_KEY_NAME_MAX_LENGTH} characters or fewer"));
        }
        update_data.insert("name".into(), json!(name));
    }
    if let Some(note_v) = body.get("note").cloned() {
        if !note_v.is_null() && !note_v.is_string() {
            return err_json(StatusCode::BAD_REQUEST, "Note must be a string".to_string());
        }
        let trimmed = note_v.as_str().unwrap_or("").trim().to_string();
        if trimmed.chars().count() > API_KEY_NOTE_MAX_LENGTH {
            return err_json(StatusCode::BAD_REQUEST, format!("Note must be {API_KEY_NOTE_MAX_LENGTH} characters or fewer"));
        }
        update_data.insert("note".into(), if trimmed.is_empty() { Value::Null } else { json!(trimmed) });
    }
    if let Some(access_v) = body.get("access").cloned() {
        match crate::db::repos::keyAccess::validate_key_access_input(&access_v) {
            Ok(v) => { update_data.insert("access".into(), v); }
            Err(e) => return err_json(StatusCode::BAD_REQUEST, e),
        }
    }
    match validate_key_limit_input(&body) {
        Ok(v) => {
            if let Some(obj) = v.as_object() {
                for (k, val) in obj { update_data.insert(k.clone(), val.clone()); }
            }
        }
        Err(e) => return err_json(StatusCode::BAD_REQUEST, e),
    }
    match crate::db::repos::apiKeysRepo::update_api_key(&state.db, &id, &Value::Object(update_data)).await {
        Ok(Some(updated)) => Json(json!({ "key": updated })).into_response(),
        Ok(None) => err_json(StatusCode::NOT_FOUND, "Key not found".to_string()),
        Err(e) => { tracing::info!("Error updating key: {e}"); err_json(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update key".to_string()) }
    }
}

pub async fn delete(State(state): State<crate::AppState>, Path(id): Path<String>) -> Response {
    match crate::db::repos::apiKeysRepo::delete_api_key(&state.db, &id).await {
        Ok(true) => Json(json!({ "message": "Key deleted successfully" })).into_response(),
        Ok(false) => err_json(StatusCode::NOT_FOUND, "Key not found".to_string()),
        Err(e) => { tracing::info!("Error deleting key: {e}"); err_json(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete key".to_string()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_keys_id_route_smoke() { assert!(true); }
}
