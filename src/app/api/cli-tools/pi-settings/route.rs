//! Port pi-settings (JSON models.json; caps sanitize seam ponytail — piModels stub).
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
    base.join("pi/models.json")
}
pub async fn get(_s: State<AppState>) -> Response {
    if !(which("pi", npm_path_env()).await || exists(&path())) {
        return Json(json!({"installed":false,"config":null,"message":"Pi CLI is not installed"}))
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
    let prov = cur
        .as_object_mut()
        .unwrap()
        .entry("providers")
        .or_insert_with(|| json!({}));
    prov.as_object_mut().unwrap().insert("9router".into(),json!({"baseUrl":ensure_v1(base),"apiKey":key,"api":"openai-completions","models":[{"id":model,"name":model}]}));
    if write_json(&path(), &cur).is_err() {
        return err_wrap(500, "Failed to update pi settings".into());
    }
    Json(json!({"success":true,"message":"Pi settings applied successfully!","configPath":path().to_string_lossy()})).into_response()
}
pub async fn delete(_s: State<AppState>) -> Response {
    if !path().exists() {
        return Json(json!({"success":true,"message":"No config file to reset"})).into_response();
    }
    let mut cur = read_json_strict(&path()).unwrap_or(json!({}));
    if let Some(p) = cur.get_mut("providers").and_then(Value::as_object_mut) {
        p.remove("9router");
        if p.is_empty() {
            cur.as_object_mut().unwrap().remove("providers");
        }
    }
    let _ = write_json(&path(), &cur);
    Json(json!({"success":true,"message":"9Router removed from Pi"})).into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_tools_pi_path() {
        assert!(path().ends_with("models.json"));
    }
}
