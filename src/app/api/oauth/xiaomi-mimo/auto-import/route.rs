//! Port GET /api/oauth/xiaomi-mimo/auto-import (1:1 dari 9router).
use crate::AppState;
use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;
fn err(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({"error": msg}))).into_response()
}
fn iso_plus_ms(ms: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
        + ms;
    format!("{now}")
}
fn home() -> std::path::PathBuf {
    std::env::var("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default()
}

fn candidate_paths() -> Vec<std::path::PathBuf> {
    let mut paths = vec![home().join(".local/share/mimocode/auth.json")];
    if cfg!(windows) {
        let appdata = std::env::var("APPDATA")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| home().join("AppData").join("Roaming"));
        paths.push(appdata.join("Xiaomi MiMo/auth.json"));
    }
    if cfg!(target_os = "macos") {
        paths.push(home().join("Library/Application Support/mimocode/auth.json"));
    }
    paths
}
pub async fn get() -> Response {
    // ponytail: lihat catatan passToken di bawah.
    let candidates = candidate_paths();
    let mut auth_path: Option<std::path::PathBuf> = None;
    for c in &candidates {
        if c.exists() {
            auth_path = Some(c.clone());
            break;
        }
    }
    let Some(auth_path) = auth_path else {
        let checked: Vec<String> = candidates.iter().map(|p| p.display().to_string()).collect();
        return Json(json!({"found": false, "error": format!("Xiaomi MiMo Desktop auth file not found. Checked:\n{}\n\nMake sure Xiaomi MiMo Desktop is installed and you are signed in.", checked.join("\n"))})).into_response();
    };
    let raw = match std::fs::read_to_string(&auth_path) {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"found": false, "error": e.to_string()})),
            )
                .into_response()
        }
    };
    let auth: Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(_) => return Json(json!({"found": false, "error": "auth.json is not valid JSON. Please sign in to Xiaomi MiMo Desktop again."})).into_response(),
    };
    let xiaomi = auth.get("xiaomi").cloned().unwrap_or(Value::Null);
    let key_raw = xiaomi
        .get("key")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_default();
    if key_raw.is_empty() {
        return Json(json!({"found": false, "error": "No Xiaomi credentials found in auth.json. Please sign in to Xiaomi MiMo Desktop."})).into_response();
    }
    let key = key_raw.trim().to_string();
    if !key.starts_with("sk-") {
        return Json(json!({"found": false, "error": "Xiaomi key does not appear to be a valid API key (expected sk- prefix)."})).into_response();
    }
    let metadata = xiaomi.get("metadata").cloned().unwrap_or(json!({}));
    let uid = metadata.get("uid").cloned().unwrap_or(Value::Null);
    if uid.is_null() {} // simpan null persis asal (metadata.uid || null)
    let base_url = metadata
        .get("base_url")
        .cloned()
        .unwrap_or(json!("https://api.xiaomimimo.com/v1"));
    // Account-session passToken dari cookie store Desktop — persisten per
    // koneksi agar banyak akun Xiaomi bisa rotasi independen (null bila
    // Desktop jalan: cookie DB-nya terlock eksklusif, persis asal).
    let (pass, uid2, cuid): (Value, Value, Value) =
        match crate::open_sse_executors::mimo_account::read_desktop_pass_token().await {
            Some(pt) => (
                json!(pt.pass_token),
                pt.user_id.map(Value::String).unwrap_or(Value::Null),
                pt.c_user_id.map(Value::String).unwrap_or(Value::Null),
            ),
            None => (Value::Null, Value::Null, Value::Null),
        };
    Json(json!({
        "found": true, "apiKey": key, "uid": uid, "baseUrl": base_url,
        "source": auth_path.display().to_string(),
        "mimoPassToken": pass, "mimoUserId": uid2, "mimoCUserId": cuid,
    }))
    .into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mimo_auto_shape() {
        assert!(candidate_paths().iter().any(|p| p.ends_with("auth.json")));
    }
}
