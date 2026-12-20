//! Port droid-settings (JSON ~/.factory/settings.json; field 9router customModels).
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
    jpath(&[".factory/settings.json"])
}

pub async fn get(_s: State<AppState>) -> Response {
    if !(which("droid", npm_path_env()).await || exists(&path())) {
        return Json(json!({"installed":false,"settings":null,"message":"Factory Droid CLI is not installed"})).into_response();
    }
    let s = read_json(&path());
    let has = s
        .as_ref()
        .and_then(|v| v.get("customModels"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter().any(|m| {
                m.get("baseUrl")
                    .and_then(Value::as_str)
                    .map(|u| u.contains("20228") || u.contains("20128") || u.contains("9router"))
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false);
    Json(json!({"installed":true,"settings":s,"has9Router":has,"settingsPath":path().to_string_lossy()})).into_response()
}
pub async fn post(s: State<AppState>, Json(b): Json<Value>) -> Response {
    let base = get_str(&b, "baseUrl").unwrap_or("");
    let model = get_str(&b, "model").unwrap_or("");
    let api = get_str(&b, "apiKey").unwrap_or("");
    if base.is_empty() || model.is_empty() {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            Json(json!({"error":"baseUrl and model are required"})),
        )
            .into_response();
    }
    let mut cur = read_json(&path()).unwrap_or(json!({}));
    let key = resolve_cli_api_key(&s.db, Some(api)).await;
    let entry = json!({"provider":"9router","model":model,"baseUrl":ensure_v1(base),"apiKey":key});
    let arr = cur.get_mut("customModels");
    match arr {
        Some(Value::Array(a)) => {
            if let Some(i) = a
                .iter()
                .position(|m| m.get("provider").and_then(Value::as_str) == Some("9router"))
            {
                a[i] = entry;
            } else {
                a.push(entry);
            }
        }
        Some(other) => {
            *other = json!([entry]);
        }
        None => {
            cur.as_object_mut()
                .unwrap()
                .insert("customModels".into(), json!([entry]));
        }
    }
    if write_json(&path(), &cur).is_err() {
        return (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":"Failed to update droid settings"})),
        )
            .into_response();
    }
    Json(json!({"success":true,"message":"Droid settings applied successfully!","settingsPath":path().to_string_lossy()})).into_response()
}
pub async fn delete(_s: State<AppState>) -> Response {
    if !path().exists() {
        return Json(json!({"success":true,"message":"No settings file to reset"})).into_response();
    }
    let mut cur = read_json_strict(&path()).unwrap_or(json!({}));
    if let Some(a) = cur.get_mut("customModels").and_then(Value::as_array_mut) {
        a.retain(|m| m.get("provider").and_then(Value::as_str) != Some("9router"));
    }
    let _ = write_json(&path(), &cur);
    Json(json!({"success":true,"message":"9Router removed from Droid"})).into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_tools_droid_path() {
        assert!(path().ends_with("settings.json"));
    }
}
