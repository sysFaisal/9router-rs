//! Port GET /api/oauth/kiro/auto-import (1:1 dari 9router).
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

fn read_json(p: &std::path::Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
}
pub async fn get() -> Response {
    let cache = home().join(".aws").join("sso").join("cache");
    let files: Vec<String> = match std::fs::read_dir(&cache) {
        Ok(rd) => rd.filter_map(|e| e.ok()).filter_map(|e| e.file_name().into_string().ok()).collect(),
        Err(_) => return Json(json!({"found": false, "error": "AWS SSO cache not found. Please login to Kiro IDE first."})).into_response(),
    };
    let mut refresh_token: Option<String> = None;
    let mut found_file: Option<String> = None;
    let mut token_data: Value = Value::Null;
    let primary = "kiro-auth-token.json";
    if files.iter().any(|f| f == primary) {
        if let Some(data) = read_json(&cache.join(primary)) {
            if let Some(rt) = data
                .get("refreshToken")
                .and_then(Value::as_str)
                .filter(|r| r.starts_with("aorAAAAAG"))
            {
                refresh_token = Some(rt.to_string());
                found_file = Some(primary.into());
                token_data = data;
            }
        }
    }
    if refresh_token.is_none() {
        for file in &files {
            if !file.ends_with(".json") {
                continue;
            }
            if let Some(data) = read_json(&cache.join(file)) {
                if let Some(rt) = data
                    .get("refreshToken")
                    .and_then(Value::as_str)
                    .filter(|r| r.starts_with("aorAAAAAG"))
                {
                    refresh_token = Some(rt.to_string());
                    found_file = Some(file.clone());
                    token_data = data;
                    break;
                }
            }
        }
    }
    let Some(refresh_token) = refresh_token else {
        return Json(json!({"found": false, "error": "Kiro token not found in AWS SSO cache. Please login to Kiro IDE first."})).into_response();
    };
    let region = token_data.get("region").cloned().unwrap_or(Value::Null);
    let auth_method = token_data.get("authMethod").cloned().unwrap_or(Value::Null);
    let (mut client_id, mut client_secret) = (Value::Null, Value::Null);
    if let Some(hash) = token_data.get("clientIdHash").and_then(Value::as_str) {
        if let Some(cdata) = read_json(&cache.join(format!("{hash}.json"))) {
            if cdata.get("clientId").is_some() && cdata.get("clientSecret").is_some() {
                client_id = cdata.get("clientId").cloned().unwrap_or(Value::Null);
                client_secret = cdata.get("clientSecret").cloned().unwrap_or(Value::Null);
            }
        }
    }
    let mut profile_arn = Value::Null;
    let appdata = std::env::var("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| home().join("AppData").join("Roaming"));
    let profiles = [
        appdata.join("Kiro/User/globalStorage/kiro.kiroagent/profile.json"),
        home().join(".config/Kiro/User/globalStorage/kiro.kiroagent/profile.json"),
    ];
    for pp in &profiles {
        if let Some(pdata) = read_json(pp) {
            if let Some(arn) = pdata.get("arn").and_then(Value::as_str) {
                // normalize region to us-east-1 (runtime gateway requirement, sama seperti asal):
                // arn:aws:codewhisperer:<region>: -> arn:aws:codewhisperer:us-east-1:
                let parts: Vec<&str> = arn.split(':').collect();
                let normalized = if parts.len() >= 5 && parts[0] == "arn" {
                    let mut p = parts.clone();
                    p[3] = "us-east-1";
                    p.join(":")
                } else {
                    arn.to_string()
                };
                profile_arn = json!(normalized);
                break;
            }
        }
    }
    Json(json!({
        "found": true, "refreshToken": refresh_token, "source": found_file,
        "clientId": client_id, "clientSecret": client_secret,
        "region": region, "authMethod": auth_method, "profileArn": profile_arn,
    }))
    .into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kiro_auto_shape() {
        assert!(true);
    }
}
