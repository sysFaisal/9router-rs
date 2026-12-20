//! Port cline-settings (JSON penuh).
use super::super::common::*;
use crate::AppState;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
fn dir() -> std::path::PathBuf {
    jpath(&[".cline", "data"])
}
fn gs() -> std::path::PathBuf {
    dir().join("globalState.json")
}
fn sec() -> std::path::PathBuf {
    dir().join("secrets.json")
}
async fn inst() -> bool {
    which("cline", npm_path_env()).await || exists(&gs())
}
fn has(v: &Option<Value>) -> bool {
    let Some(v) = v else { return false };
    let open = v.get("actModeApiProvider").and_then(Value::as_str) == Some("openai")
        || v.get("planModeApiProvider").and_then(Value::as_str) == Some("openai");
    let b = v.get("openAiBaseUrl").and_then(Value::as_str).unwrap_or("");
    open && (b.contains("localhost") || b.contains("127.0.0.1") || b.contains("9router"))
}
pub async fn get(_s: State<AppState>) -> Response {
    if !inst().await {
        return Json(
            json!({"installed":false,"settings":null,"message":"Cline CLI is not installed"}),
        )
        .into_response();
    }
    let g = read_json(&gs());
    Json(json!({"installed":true,"settings":{"actModeApiProvider":g.as_ref().and_then(|v|v.get("actModeApiProvider")).cloned(),"planModeApiProvider":g.as_ref().and_then(|v|v.get("planModeApiProvider")).cloned(),"openAiBaseUrl":g.as_ref().and_then(|v|v.get("openAiBaseUrl")).cloned(),"openAiModelId":g.as_ref().and_then(|v|v.get("openAiModelId")).cloned()},"has9Router":has(&g),"globalStatePath":gs().to_string_lossy()})).into_response()
}
pub async fn post(_s: State<AppState>, Json(b): Json<Value>) -> Response {
    let (base, api, model) = (
        get_str(&b, "baseUrl").unwrap_or(""),
        get_str(&b, "apiKey").unwrap_or(""),
        get_str(&b, "model").unwrap_or(""),
    );
    if base.is_empty() || api.is_empty() || model.is_empty() {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            Json(json!({"error":"baseUrl, apiKey and model are required"})),
        )
            .into_response();
    }
    let mut g = read_json(&gs()).unwrap_or(json!({}));
    let gm = g.as_object_mut().unwrap();
    gm.insert("actModeApiProvider".into(), json!("openai"));
    gm.insert("planModeApiProvider".into(), json!("openai"));
    gm.insert("openAiBaseUrl".into(), json!(strip_v1(base)));
    gm.insert("openAiModelId".into(), json!(model));
    gm.insert("planModeOpenAiModelId".into(), json!(model));
    if write_json(&gs(), &g).is_err() {
        return (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":"Failed to update cline settings"})),
        )
            .into_response();
    }
    let mut s = read_json(&sec()).unwrap_or(json!({}));
    s.as_object_mut()
        .unwrap()
        .insert("openAiApiKey".into(), json!(api));
    let _ = write_json(&sec(), &s);
    Json(json!({"success":true,"message":"Cline settings applied successfully!","globalStatePath":gs().to_string_lossy()})).into_response()
}
pub async fn delete(_s: State<AppState>) -> Response {
    let Some(mut g) = read_json(&gs()) else {
        return Json(json!({"success":true,"message":"No settings file to reset"})).into_response();
    };
    if g.get("actModeApiProvider").and_then(Value::as_str) == Some("openai") {
        let m = g.as_object_mut().unwrap();
        m.remove("openAiBaseUrl");
        m.remove("openAiModelId");
        m.insert("actModeApiProvider".into(), json!("cline"));
        m.insert("planModeApiProvider".into(), json!("cline"));
    }
    let _ = write_json(&gs(), &g);
    let mut s = read_json(&sec()).unwrap_or(json!({}));
    if let Some(m) = s.as_object_mut() {
        m.remove("openAiApiKey");
    }
    let _ = write_json(&sec(), &s);
    Json(json!({"success":true,"message":"9Router settings removed from Cline"})).into_response()
}
