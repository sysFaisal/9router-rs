//! Port copilot-settings (JSON penuh).
use super::super::common::*;
use super::super::resolveApiKey::resolve_cli_api_key;
use crate::AppState;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
fn path() -> std::path::PathBuf {
    if cfg!(windows) {
        let base = std::env::var("APPDATA")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| home());
        base.join("Code/User/chatLanguageModels.json")
    } else if cfg!(target_os = "macos") {
        jpath(&["Library/Application Support/Code/User/chatLanguageModels.json"])
    } else {
        jpath(&[".config/Code/User/chatLanguageModels.json"])
    }
}
fn entry<'a>(c: &'a Value) -> Option<&'a Value> {
    c.as_array().and_then(|a| {
        a.iter()
            .find(|e| e.get("name").and_then(Value::as_str) == Some("9Router"))
    })
}
pub async fn get(_s: State<AppState>) -> Response {
    let c = read_json(&path());
    let e = c.as_ref().and_then(entry);
    let m = e
        .and_then(|x| x.get("models"))
        .and_then(|x| x.as_array())
        .and_then(|a| a.first());
    Json(json!({"installed":true,"config":c,"has9Router":e.is_some(),"configPath":path().to_string_lossy(),"currentModel":m.and_then(|x|x.get("id")).cloned(),"currentUrl":m.and_then(|x|x.get("url")).cloned()})).into_response()
}
pub async fn post(s: State<AppState>, Json(b): Json<Value>) -> Response {
    let base = get_str(&b, "baseUrl").unwrap_or("");
    let models = b
        .get("models")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if base.is_empty() || models.is_empty() {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            Json(json!({"error":"baseUrl and models are required"})),
        )
            .into_response();
    }
    let mut cfg = read_json(&path())
        .and_then(|v| {
            if v.is_array() {
                Some(v.as_array().cloned().unwrap())
            } else {
                None
            }
        })
        .unwrap_or_default();
    let key = resolve_cli_api_key(&s.db, get_str(&b, "apiKey")).await;
    let url = format!("{base}/chat/completions#models.ai.azure.com");
    let new = json!({"name":"9Router","vendor":"azure","apiKey":key,"models":models.iter().map(|m|json!({"id":m,"name":m,"url":url,"toolCalling":true,"vision":false,"maxInputTokens":128000,"maxOutputTokens":16000})).collect::<Vec<_>>()});
    if let Some(i) = cfg
        .iter()
        .position(|e| e.get("name").and_then(Value::as_str) == Some("9Router"))
    {
        cfg[i] = new;
    } else {
        cfg.push(new);
    }
    if write_json(&path(), &Value::Array(cfg)).is_err() {
        return (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":"Failed to update copilot settings"})),
        )
            .into_response();
    }
    Json(json!({"success":true,"message":"Copilot settings applied! Reload VS Code to take effect.","configPath":path().to_string_lossy()})).into_response()
}
pub async fn delete(_s: State<AppState>) -> Response {
    if !path().exists() {
        return Json(json!({"success":true,"message":"No config file to reset"})).into_response();
    }
    let cfg = read_json_strict(&path()).unwrap_or(json!([]));
    let out: Vec<Value> = cfg
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.get("name").and_then(Value::as_str) != Some("9Router"))
        .collect();
    let _ = write_json(&path(), &Value::Array(out));
    Json(json!({"success":true,"message":"9Router removed from Copilot config"})).into_response()
}
