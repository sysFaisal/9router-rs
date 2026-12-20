//! Port smelt-settings (JSON ~/.smelt/config.json).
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
    jpath(&[".smelt/config.json"])
}
pub async fn get(_s: State<AppState>) -> Response {
    if !(which("smelt", None).await || exists(&path())) {
        return Json(
            json!({"installed":false,"config":null,"message":"Smelt CLI is not installed"}),
        )
        .into_response();
    }
    let c = read_json(&path());
    let has = c
        .as_ref()
        .map(|v| v.to_string().contains("9router"))
        .unwrap_or(false);
    Json(
        json!({"installed":true,"config":c,"has9Router":has,"configPath":path().to_string_lossy()}),
    )
    .into_response()
}
pub async fn post(s: State<AppState>, Json(b): Json<Value>) -> Response {
    let base = get_str(&b, "baseUrl").unwrap_or("");
    let model = get_str(&b, "model").unwrap_or("");
    if base.is_empty() || model.is_empty() {
        return err_wrap(400, "baseUrl and model are required".into());
    }
    let mut cur = read_json(&path()).unwrap_or(json!({}));
    let key = resolve_cli_api_key(&s.db, get_str(&b, "apiKey")).await;
    let m = cur.as_object_mut().unwrap();
    m.insert("provider".into(), json!("9router"));
    m.insert("baseUrl".into(), json!(ensure_v1(base)));
    m.insert("apiKey".into(), json!(key));
    m.insert("model".into(), json!(model));
    if write_json(&path(), &cur).is_err() {
        return err_wrap(500, "Failed to update smelt settings".into());
    }
    Json(json!({"success":true,"message":"Smelt settings applied successfully!","configPath":path().to_string_lossy()})).into_response()
}
pub async fn delete(_s: State<AppState>) -> Response {
    if !path().exists() {
        return Json(json!({"success":true,"message":"No config file to reset"})).into_response();
    }
    let mut cur = read_json_strict(&path()).unwrap_or(json!({}));
    if let Some(m) = cur.as_object_mut() {
        for k in ["provider", "baseUrl", "apiKey", "model"] {
            m.remove(k);
        }
    }
    let _ = write_json(&path(), &cur);
    Json(json!({"success":true,"message":"9Router removed from Smelt"})).into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_tools_smelt_path() {
        assert!(path().ends_with("config.json"));
    }
}
