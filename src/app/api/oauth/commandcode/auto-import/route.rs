//! Port GET /api/oauth/commandcode/auto-import (1:1 dari 9router).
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

fn candidate_paths() -> Vec<std::path::PathBuf> {
    let home = std::env::var("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    let mut paths = vec![home.join(".commandcode").join("auth.json")];
    if cfg!(windows) {
        let appdata = std::env::var("APPDATA")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| home.join("AppData").join("Roaming"));
        paths.push(appdata.join("commandcode").join("auth.json"));
    }
    paths
}
pub async fn get() -> Response {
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
        return Json(json!({"found": false, "error": format!("Command Code auth file not found. Checked:\n{}\n\nRun 'commandcode login' in your terminal first.", checked.join("\n"))})).into_response();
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
        Err(_) => return Json(json!({"found": false, "error": "auth.json is not valid JSON. Please run 'commandcode login' again."})).into_response(),
    };
    let api_key = auth
        .get("apiKey")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if api_key.is_empty() {
        return Json(json!({"found": false, "error": "No apiKey found in ~/.commandcode/auth.json. Please run 'commandcode login'."})).into_response();
    }
    Json(json!({
        "found": true, "apiKey": api_key,
        "userId": auth.get("userId").cloned().unwrap_or(Value::Null),
        "userName": auth.get("userName").cloned().unwrap_or(Value::Null),
        "keyName": auth.get("keyName").cloned().unwrap_or(Value::Null),
        "authenticatedAt": auth.get("authenticatedAt").cloned().unwrap_or(Value::Null),
        "source": auth_path.display().to_string(),
    }))
    .into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn candidates_include_home() {
        assert!(candidate_paths().iter().any(|p| p.ends_with("auth.json")));
    }
}
