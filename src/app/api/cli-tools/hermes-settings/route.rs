//! Port hermes-settings (YAML string-block IO via hermesYaml; tanpa crate YAML).
use super::super::common::*;
use super::hermesProfiles::*;
use super::hermesYaml::*;
use crate::AppState;
use axum::{
    extract::{Query, State},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;
fn cfg_path(profile: Option<&str>) -> std::path::PathBuf {
    let p = match profile {
        Some(pr) if !pr.is_empty() && pr != "default" => resolve_hermes_home(pr, None),
        _ => get_hermes_root(None),
    };
    p.join("config.yaml")
}
pub async fn get(_s: State<AppState>, Query(q): Query<HashMap<String, String>>) -> Response {
    let prof = q.get("profile").map(|s| s.as_str());
    let p = cfg_path(prof);
    let text = std::fs::read_to_string(&p).unwrap_or_default();
    let installed = which("hermes", npm_path_env()).await || p.exists();
    if !installed {
        return Json(
            json!({"installed":false,"config":null,"message":"Hermes Agent is not installed"}),
        )
        .into_response();
    }
    let model = parse_model_block(&text);
    Json(json!({"installed":true,"config":text,"has9Router":has9_router_config(model.as_deref()),"configPath":p.to_string_lossy(),"profiles":list_profiles(None)})).into_response()
}
pub async fn post(_s: State<AppState>, Json(b): Json<Value>) -> Response {
    let base = get_str(&b, "baseUrl").unwrap_or("");
    let model = get_str(&b, "model").unwrap_or("");
    if base.is_empty() || model.is_empty() {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            Json(json!({"error":"baseUrl and model are required"})),
        )
            .into_response();
    }
    let p = cfg_path(get_str(&b, "profile"));
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let mut text = std::fs::read_to_string(&p).unwrap_or_default();
    text = upsert_model_block(&text, &build_model_block(model, &ensure_v1(base)));
    if std::fs::write(&p, text).is_err() {
        return (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":"Failed to update hermes settings"})),
        )
            .into_response();
    }
    Json(json!({"success":true,"message":"Hermes settings applied successfully!","configPath":p.to_string_lossy()})).into_response()
}
pub async fn delete(_s: State<AppState>, Query(q): Query<HashMap<String, String>>) -> Response {
    let p = cfg_path(q.get("profile").map(|s| s.as_str()));
    if !p.exists() {
        return Json(json!({"success":true,"message":"No config file to reset"})).into_response();
    }
    let text = std::fs::read_to_string(&p).unwrap_or_default();
    let _ = std::fs::write(&p, remove_model_block(&text));
    Json(json!({"success":true,"message":"9Router removed from Hermes"})).into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_tools_hermes_path() {
        assert!(cfg_path(None).ends_with("config.yaml"));
    }
}
