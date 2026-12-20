//! Port omp-settings (YAML via crate yaml_serde; kontrak kartu GenericCliToolCard.vue id=omp: providers.9router di ~/.omp/agent/models.yml).
use super::super::common::*;
use crate::AppState;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

fn path() -> std::path::PathBuf {
    jpath(&[".omp/agent/models.yml"])
}

fn read_mapping_strict() -> Result<yaml_serde::Mapping, String> {
    let p = path();
    if !p.exists() {
        return Ok(yaml_serde::Mapping::new());
    }
    let s = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
    if s.trim().is_empty() {
        return Ok(yaml_serde::Mapping::new());
    }
    match yaml_serde::from_str::<yaml_serde::Value>(&s) {
        Ok(yaml_serde::Value::Mapping(m)) => Ok(m),
        Ok(_) => Err("konfigurasi Oh My Pi rusak: format YAML bukan mapping".into()),
        Err(e) => Err(format!("konfigurasi Oh My Pi rusak: {e}")),
    }
}
fn apply(root: &mut yaml_serde::Mapping, base_url: &str, api_key: &str) -> Result<(), String> {
    let mut prov = yaml_serde::Mapping::new();
    prov.insert(
        yaml_serde::Value::String("baseUrl".into()),
        yaml_serde::Value::String(ensure_v1(base_url)),
    );
    prov.insert(
        yaml_serde::Value::String("apiKey".into()),
        yaml_serde::Value::String(api_key.to_string()),
    );
    prov.insert(
        yaml_serde::Value::String("api".into()),
        yaml_serde::Value::String("openai-completions".into()),
    );
    prov.insert(
        yaml_serde::Value::String("authHeader".into()),
        yaml_serde::Value::Bool(true),
    );
    prov.insert(
        yaml_serde::Value::String("disableStrictTools".into()),
        yaml_serde::Value::Bool(true),
    );
    let mut discovery = yaml_serde::Mapping::new();
    discovery.insert(
        yaml_serde::Value::String("type".into()),
        yaml_serde::Value::String("proxy".into()),
    );
    prov.insert(
        yaml_serde::Value::String("discovery".into()),
        yaml_serde::Value::Mapping(discovery),
    );
    let providers_key = yaml_serde::Value::String("providers".into());
    let providers = root
        .entry(providers_key.clone())
        .or_insert_with(|| yaml_serde::Value::Mapping(yaml_serde::Mapping::new()));
    match providers {
        yaml_serde::Value::Mapping(providers) => {
            providers.insert(
                yaml_serde::Value::String("9router".into()),
                yaml_serde::Value::Mapping(prov),
            );
        }
        _ => return Err("konfigurasi Oh My Pi: field providers bukan mapping".into()),
    }
    Ok(())
}
fn write_mapping(root: &yaml_serde::Mapping) -> Result<(), String> {
    let p = path();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let s = yaml_serde::to_string(&yaml_serde::Value::Mapping(root.clone()))
        .map_err(|e| e.to_string())?;
    write_secret_atomic(&p, &s)
}
fn err400(msg: &str) -> Response {
    (
        axum::http::StatusCode::BAD_REQUEST,
        Json(json!({"error": msg})),
    )
        .into_response()
}
fn err500(msg: String) -> Response {
    (
        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({"error": msg})),
    )
        .into_response()
}

pub async fn get(_s: State<AppState>) -> Response {
    if !(which("omp", None).await || exists(&path())) {
        return Json(
            json!({"installed": false, "config": null, "message": "Oh My Pi is not installed"}),
        )
        .into_response();
    }
    let c = std::fs::read_to_string(path()).unwrap_or_default();
    Json(json!({"installed": true, "config": null, "has9Router": c.contains("9router"), "configPath": path().to_string_lossy()})).into_response()
}

pub async fn post(_s: State<AppState>, Json(body): Json<Value>) -> Response {
    let base_url = get_str(&body, "baseUrl").unwrap_or("").trim();
    let api_key = get_str(&body, "apiKey").unwrap_or("").trim();
    if base_url.is_empty() {
        return err400("baseUrl wajib diisi");
    }
    if api_key.is_empty() {
        return err400("apiKey wajib diisi");
    }
    let mut root = match read_mapping_strict() {
        Ok(m) => m,
        Err(e) => return err500(e),
    };
    if let Err(e) = apply(&mut root, base_url, api_key) {
        return err500(e);
    }
    if let Err(e) = write_mapping(&root) {
        return err500(format!("Gagal menulis konfigurasi Oh My Pi: {e}"));
    }
    Json(json!({"success": true, "message": "Settings applied successfully"})).into_response()
}

pub async fn delete(_s: State<AppState>) -> Response {
    let p = path();
    if !p.exists() {
        return Json(json!({"success": true, "message": "No settings file to reset"}))
            .into_response();
    }
    let mut root = match read_mapping_strict() {
        Ok(m) => m,
        Err(e) => return err500(e),
    };
    let providers_key = yaml_serde::Value::String("providers".into());
    if let Some(yaml_serde::Value::Mapping(providers)) = root.get_mut(&providers_key) {
        providers.remove(&yaml_serde::Value::String("9router".into()));
    }
    if let Some(yaml_serde::Value::Mapping(providers)) = root.get(&providers_key).cloned() {
        if providers.is_empty() {
            root.remove(&providers_key);
        }
    }
    if let Err(e) = write_mapping(&root) {
        return err500(format!("Gagal mereset konfigurasi Oh My Pi: {e}"));
    }
    Json(json!({"success": true, "message": "Settings reset successfully"})).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_tools_omp_path() {
        assert!(path().ends_with("models.yml"));
    }
    #[test]
    fn apply_writes_providers_9router_yaml() {
        let mut root = yaml_serde::Mapping::new();
        apply(&mut root, "http://localhost:20228", "sk-test").unwrap();
        let s = yaml_serde::to_string(&yaml_serde::Value::Mapping(root.clone())).unwrap();
        assert!(s.contains("9router"));
        assert!(s.contains("openai-completions"));
        let parsed: yaml_serde::Value = yaml_serde::from_str(&s).unwrap();
        let base = parsed
            .get("providers")
            .and_then(|p| p.get("9router"))
            .and_then(|x| x.get("baseUrl"))
            .and_then(|v| v.as_str());
        assert_eq!(base, Some("http://localhost:20228/v1"));
    }
    #[test]
    fn apply_rejects_non_mapping_parent() {
        let mut root = yaml_serde::Mapping::new();
        root.insert(
            yaml_serde::Value::String("providers".into()),
            yaml_serde::Value::String("x".into()),
        );
        assert!(apply(&mut root, "http://localhost:20228", "sk-test")
            .unwrap_err()
            .contains("bukan mapping"));
    }
}
