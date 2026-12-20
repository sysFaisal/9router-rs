//! Port openclaw-settings (JSON ~/.openclaw/openclaw.json).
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
    jpath(&[".openclaw/openclaw.json"])
}
pub async fn get(_s: State<AppState>) -> Response {
    if !(which("openclaw", npm_path_env()).await || exists(&path())) {
        return Json(
            json!({"installed":false,"settings":null,"message":"Open Claw CLI is not installed"}),
        )
        .into_response();
    }
    let s = read_json(&path());
    let has = s
        .as_ref()
        .map(|v| v.to_string().contains("9router"))
        .unwrap_or(false);
    Json(json!({"installed":true,"settings":s,"has9Router":has,"settingsPath":path().to_string_lossy()})).into_response()
}
pub async fn post(s: State<AppState>, Json(b): Json<Value>) -> Response {
    let base = get_str(&b, "baseUrl").unwrap_or("");
    let model = get_str(&b, "model").unwrap_or("");
    if base.is_empty() || model.is_empty() {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            Json(json!({"error":"baseUrl and model are required"})),
        )
            .into_response();
    }
    let mut cur = read_json(&path()).unwrap_or(json!({}));
    let key = resolve_cli_api_key(&s.db, get_str(&b, "apiKey")).await;
    let m = cur.as_object_mut().unwrap();
    m.insert("provider".into(), json!("9router"));
    m.insert("baseUrl".into(), json!(ensure_v1(base)));
    m.insert("apiKey".into(), json!(key));
    m.insert("model".into(), json!(model));
    if write_json(&path(), &cur).is_err() {
        return (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":"Failed to update openclaw settings"})),
        )
            .into_response();
    }
    Json(json!({"success":true,"message":"OpenClaw settings applied successfully!","settingsPath":path().to_string_lossy()})).into_response()
}
pub async fn delete(_s: State<AppState>) -> Response {
    if !path().exists() {
        return Json(json!({"success":true,"message":"No settings file to reset"})).into_response();
    }
    let mut cur = read_json_strict(&path()).unwrap_or(json!({}));
    if let Some(m) = cur.as_object_mut() {
        m.remove("provider");
        m.remove("baseUrl");
        m.remove("apiKey");
        m.remove("model");
    }
    let _ = write_json(&path(), &cur);
    Json(json!({"success":true,"message":"9Router removed from OpenClaw"})).into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_tools_openclaw_path() {
        assert!(path().ends_with("openclaw.json"));
    }
}
