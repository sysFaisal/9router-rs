//! Port kilo-settings (JSON auth + VSCode settings).
use super::super::common::*;
use crate::AppState;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
fn auth() -> std::path::PathBuf {
    jpath(&[".local/share/kilo/auth.json"])
}
fn vs() -> std::path::PathBuf {
    jpath(&[".config/Code/User/settings.json"])
}
pub async fn get(_s: State<AppState>) -> Response {
    if !(which("kilo", npm_path_env()).await || exists(&auth())) {
        return Json(
            json!({"installed":false,"settings":null,"message":"Kilo Code CLI is not installed"}),
        )
        .into_response();
    }
    let a = read_json(&auth());
    let has = a
        .as_ref()
        .map(|v| v.to_string().contains("9router"))
        .unwrap_or(false);
    Json(
        json!({"installed":true,"settings":a,"has9Router":has,"authPath":auth().to_string_lossy()}),
    )
    .into_response()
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
    let mut a = read_json(&auth()).unwrap_or(json!({}));
    a.as_object_mut().unwrap().insert(
        "9router".into(),
        json!({"apiKey":api,"baseUrl":ensure_v1(base),"model":model}),
    );
    let _ = write_json(&auth(), &a);
    let mut s = read_json(&vs()).unwrap_or(json!({}));
    s.as_object_mut()
        .unwrap()
        .insert("kilo.apiProvider".into(), json!("9router"));
    let _ = write_json(&vs(), &s);
    Json(json!({"success":true,"message":"Kilo settings applied successfully!"})).into_response()
}
pub async fn delete(_s: State<AppState>) -> Response {
    let mut a = read_json(&auth()).unwrap_or(json!({}));
    if let Some(m) = a.as_object_mut() {
        m.remove("9router");
    }
    let _ = write_json(&auth(), &a);
    Json(json!({"success":true,"message":"9Router removed from Kilo"})).into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_tools_kilo_auth() {
        assert!(auth().ends_with("auth.json"));
    }
}
