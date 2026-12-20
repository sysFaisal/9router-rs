//! Port jcode-settings (TOML via crate toml + env file; kontrak kartu JcodeToolCard.vue: [providers.9router] + ~/.config/jcode/provider-9router.env).
use super::super::common::*;
use crate::AppState;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

fn path() -> std::path::PathBuf {
    jpath(&[".jcode/config.toml"])
}
fn env_path() -> std::path::PathBuf {
    jpath(&[".config/jcode/provider-9router.env"])
}
const ENV_KEY: &str = "JCODE_9ROUTER_API_KEY";

fn read_table_strict() -> Result<toml::Table, String> {
    let p = path();
    if !p.exists() {
        return Ok(toml::Table::new());
    }
    let s = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
    if s.trim().is_empty() {
        return Ok(toml::Table::new());
    }
    match toml::from_str::<toml::Value>(&s) {
        Ok(toml::Value::Table(t)) => Ok(t),
        Ok(_) => Err("konfigurasi jcode rusak: format TOML bukan tabel".into()),
        Err(e) => Err(format!("konfigurasi jcode rusak: {e}")),
    }
}
fn apply(root: &mut toml::Table, base_url: &str, models: &[String]) -> Result<(), String> {
    let mut prov = toml::Table::new();
    prov.insert(
        "type".into(),
        toml::Value::String("openai-compatible".into()),
    );
    prov.insert("base_url".into(), toml::Value::String(ensure_v1(base_url)));
    prov.insert("auth".into(), toml::Value::String("bearer".into()));
    prov.insert("api_key_env".into(), toml::Value::String(ENV_KEY.into()));
    prov.insert(
        "env_file".into(),
        toml::Value::String("provider-9router.env".into()),
    );
    if let Some(first) = models.first() {
        prov.insert("default_model".into(), toml::Value::String(first.clone()));
    }
    prov.insert("requires_api_key".into(), toml::Value::Boolean(true));
    let model_entries: Vec<toml::Value> = models
        .iter()
        .map(|m| {
            let mut e = toml::Table::new();
            e.insert("id".into(), toml::Value::String(m.clone()));
            toml::Value::Table(e)
        })
        .collect();
    prov.insert("models".into(), toml::Value::Array(model_entries));
    let providers = root
        .entry("providers".to_string())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    match providers {
        toml::Value::Table(providers) => {
            providers.insert("9router".into(), toml::Value::Table(prov));
        }
        _ => return Err("konfigurasi jcode: field providers bukan tabel".into()),
    }
    Ok(())
}
fn write_table(root: &toml::Table) -> Result<(), String> {
    let p = path();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let s = toml::to_string(&toml::Value::Table(root.clone())).map_err(|e| e.to_string())?;
    write_secret_atomic(&p, &s)
}
fn write_env(api_key: &str) -> Result<(), String> {
    let p = env_path();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let escaped = api_key.replace('\\', "\\\\").replace('"', "\\\"");
    write_secret_atomic(&p, &format!("{ENV_KEY}=\"{escaped}\"\n"))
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
    if !(which("jcode", npm_path_env()).await || exists(&path())) {
        return Json(
            json!({"installed": false, "config": null, "message": "Jcode CLI is not installed"}),
        )
        .into_response();
    }
    let c = std::fs::read_to_string(path()).ok();
    let mut config = c.as_deref().map(|v| toml_parse(v));
    if let Some(v) = config.as_mut() {
        redact_secrets(v);
    }
    Json(json!({"installed": true, "config": config, "has9Router": c.as_deref().map(|v| v.contains("9router")).unwrap_or(false), "configPath": path().to_string_lossy()})).into_response()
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
    let mut models: Vec<String> = body
        .get("models")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    if models.is_empty() {
        if let Some(m) = get_str(&body, "model")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            models.push(m.to_string());
        }
    }
    if models.is_empty() {
        return err400("models wajib diisi (minimal satu model)");
    }
    let mut root = match read_table_strict() {
        Ok(t) => t,
        Err(e) => return err500(e),
    };
    if let Err(e) = apply(&mut root, base_url, &models) {
        return err500(e);
    }
    if let Err(e) = write_table(&root) {
        return err500(format!("Gagal menulis konfigurasi jcode: {e}"));
    }
    if let Err(e) = write_env(api_key) {
        return err500(format!("Gagal menulis env jcode: {e}"));
    }
    Json(json!({"success": true, "message": "Settings applied successfully"})).into_response()
}

pub async fn delete(_s: State<AppState>) -> Response {
    let p = path();
    if !p.exists() && !env_path().exists() {
        return Json(json!({"success": true, "message": "No settings file to reset"}))
            .into_response();
    }
    let mut root = match read_table_strict() {
        Ok(t) => t,
        Err(e) => return err500(e),
    };
    if let Some(toml::Value::Table(providers)) = root.get_mut("providers") {
        providers.remove("9router");
    }
    if let Some(toml::Value::Table(providers)) = root.get("providers").cloned() {
        if providers.is_empty() {
            root.remove("providers");
        }
    }
    if let Err(e) = write_table(&root) {
        return err500(format!("Gagal mereset konfigurasi jcode: {e}"));
    }
    let _ = std::fs::remove_file(env_path());
    Json(json!({"success": true, "message": "Settings reset successfully"})).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_tools_jcode_settings_path() {
        assert!(path().extension().map(|e| e == "toml").unwrap_or(false));
    }
    #[test]
    fn apply_writes_provider_9router() {
        let mut root = toml::Table::new();
        apply(
            &mut root,
            "http://localhost:20228/v1",
            &["cc/claude-opus-4-7".to_string()],
        )
        .unwrap();
        let s = toml::to_string(&toml::Value::Table(root.clone())).unwrap();
        assert!(s.contains("providers.9router"));
        assert!(s.contains("api_key_env"));
        assert!(s.contains("[[providers.9router.models]]"));
        assert_eq!(
            root.get("providers")
                .and_then(|p| p.get("9router"))
                .and_then(|x| x.get("default_model"))
                .and_then(|v| v.as_str()),
            Some("cc/claude-opus-4-7")
        );
    }
    #[test]
    fn env_path_matches_manual_config() {
        assert!(env_path().ends_with("jcode/provider-9router.env"));
    }
    #[test]
    fn apply_rejects_non_table_parent_and_redacts() {
        let mut root: toml::Table = toml::from_str("providers = \"x\"\n").unwrap();
        assert!(
            apply(&mut root, "http://localhost:20228", &["m".to_string()])
                .unwrap_err()
                .contains("bukan tabel")
        );
        let mut v = toml_parse("[providers.9router]\napi_key = \"SECRET_FIXTURE\"\n");
        redact_secrets(&mut v);
        assert!(!v.to_string().contains("SECRET_FIXTURE"));
    }
}
