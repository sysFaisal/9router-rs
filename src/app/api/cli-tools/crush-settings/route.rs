//! Port crush-settings (JSON penuh).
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
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| jpath(&[".config"]));
    base.join("crush/crush.json")
}
fn has(v: &Option<Value>) -> bool {
    let Some(v) = v else { return false };
    let Some(p) = v.get("providers").and_then(Value::as_object) else {
        return false;
    };
    if p.get("9router").and_then(|x| x.get("base_url")).is_some() {
        return true;
    }
    p.values().any(|x| {
        x.get("base_url")
            .and_then(Value::as_str)
            .map(|s| s.contains("20228") || s.contains("20128"))
            .unwrap_or(false)
    })
}
pub async fn get(_s: State<AppState>) -> Response {
    if !(which("crush", None).await || exists(&path())) {
        return Json(
            json!({"installed":false,"config":null,"message":"Crush CLI is not installed"}),
        )
        .into_response();
    }
    let c = read_json(&path());
    Json(json!({"installed":true,"config":c.clone(),"has9Router":has(&c),"configPath":path().to_string_lossy()})).into_response()
}
pub async fn post(
    s: State<AppState>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let b: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => return err_wrap(400, "Invalid JSON body".into()),
    };
    let _ = headers;
    let base = get_str(&b, "baseUrl").unwrap_or("");
    if base.is_empty() {
        return err_wrap(400, "baseUrl is required".into());
    }
    let mut ex = read_json(&path()).unwrap_or(json!({}));
    if ex.get("providers").is_none() {
        ex.as_object_mut()
            .unwrap()
            .insert("providers".into(), json!({}));
    }
    let model = get_str(&b, "model").unwrap_or("provider/model-id");
    let key = resolve_cli_api_key(&s.db, get_str(&b, "apiKey")).await;
    ex.as_object_mut().unwrap().get_mut("providers").unwrap().as_object_mut().unwrap().insert("9router".into(),json!({"type":"openai-compat","base_url":ensure_v1(base),"api_key":key,"models":[{"id":model,"name":model,"context_window":128000}]}));
    if write_json(&path(), &ex).is_err() {
        return err_wrap(500, "Failed to update crush settings".into());
    }
    Json(json!({"success":true,"message":"Crush settings applied successfully!","configPath":path().to_string_lossy()})).into_response()
}
pub async fn delete(_s: State<AppState>) -> Response {
    if !path().exists() {
        return Json(json!({"success":true,"message":"No config file to reset"})).into_response();
    }
    let mut ex = read_json_strict(&path()).unwrap_or(json!({}));
    if let Some(p) = ex.get_mut("providers").and_then(Value::as_object_mut) {
        p.remove("9router");
        if p.is_empty() {
            ex.as_object_mut().unwrap().remove("providers");
        }
    }
    let _ = write_json(&path(), &ex);
    Json(json!({"success":true,"message":"9Router removed from Crush"})).into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_tools_crush_has() {
        assert!(has(&Some(
            json!({"providers":{"9router":{"base_url":"http://x"}}})
        )));
    }
}
