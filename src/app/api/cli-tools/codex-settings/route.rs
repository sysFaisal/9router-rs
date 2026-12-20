//! Port codex-settings (TOML via crate toml; kontrak POST kartu CodexToolCard.vue).
use super::super::common::*;
use crate::AppState;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

fn path() -> std::path::PathBuf {
    jpath(&[".codex/config.toml"])
}
const PROVIDER: &str = "9router";

fn tstr(v: &toml::Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}
fn remove_path(root: &mut toml::Table, keys: &[&str]) {
    if keys.len() == 1 {
        root.remove(keys[0]);
        return;
    }
    if let Some(toml::Value::Table(t)) = root.get_mut(keys[0]) {
        remove_path(t, &keys[1..]);
    }
    if let Some(toml::Value::Table(t)) = root.get(keys[0]) {
        if t.is_empty() {
            root.remove(keys[0]);
        }
    }
}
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
        Ok(_) => Err("konfigurasi Codex rusak: format TOML bukan tabel".into()),
        Err(e) => Err(format!("konfigurasi Codex rusak: {e}")),
    }
}
fn apply(
    root: &mut toml::Table,
    base_url: &str,
    api_key: &str,
    model: &str,
    subagent: &str,
) -> Result<(), String> {
    root.insert("model".into(), toml::Value::String(model.to_string()));
    root.insert(
        "model_provider".into(),
        toml::Value::String(PROVIDER.into()),
    );
    let mut prov = toml::Table::new();
    prov.insert("name".into(), toml::Value::String("9Router".into()));
    prov.insert("base_url".into(), toml::Value::String(ensure_v1(base_url)));
    prov.insert("wire_api".into(), toml::Value::String("responses".into()));
    let mut headers = toml::Table::new();
    headers.insert(
        "Authorization".into(),
        toml::Value::String(format!("Bearer {api_key}")),
    );
    prov.insert("http_headers".into(), toml::Value::Table(headers));
    let providers = root
        .entry("model_providers".to_string())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    match providers {
        toml::Value::Table(providers) => {
            providers.insert(PROVIDER.into(), toml::Value::Table(prov));
        }
        _ => return Err("konfigurasi Codex: field model_providers bukan tabel".into()),
    }
    if !subagent.is_empty() {
        let agents = root
            .entry("agents".to_string())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        match agents {
            toml::Value::Table(agents) => {
                agents.insert(
                    "default_subagent_model".into(),
                    toml::Value::String(subagent.to_string()),
                );
            }
            _ => return Err("konfigurasi Codex: field agents bukan tabel".into()),
        }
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
    if !(which("codex", npm_path_env()).await || exists(&path())) {
        return Json(
            json!({"installed": false, "config": null, "message": "Codex CLI is not installed"}),
        )
        .into_response();
    }
    let c = std::fs::read_to_string(path()).ok();
    let mut config = c.as_deref().map(|v| toml_parse(v));
    if let Some(v) = config.as_mut() {
        redact_secrets(v);
    }
    Json(json!({"installed": true, "config": config, "has9Router": c.as_deref().map(|v| v.contains("model_provider = \"9router\"")).unwrap_or(false), "configPath": path().to_string_lossy()})).into_response()
}

pub async fn post(_s: State<AppState>, Json(body): Json<Value>) -> Response {
    let base_url = get_str(&body, "baseUrl").unwrap_or("").trim();
    let api_key = get_str(&body, "apiKey").unwrap_or("").trim();
    let model = get_str(&body, "model").unwrap_or("").trim();
    let subagent = get_str(&body, "subagentModel").unwrap_or("").trim();
    if base_url.is_empty() {
        return err400("baseUrl wajib diisi");
    }
    if api_key.is_empty() {
        return err400("apiKey wajib diisi");
    }
    if model.is_empty() {
        return err400("model wajib diisi");
    }
    let mut root = match read_table_strict() {
        Ok(t) => t,
        Err(e) => return err500(e),
    };
    if let Err(e) = apply(&mut root, base_url, api_key, model, subagent) {
        return err500(e);
    }
    if let Err(e) = write_table(&root) {
        return err500(format!("Gagal menulis konfigurasi Codex: {e}"));
    }
    Json(json!({"success": true, "message": "Settings applied successfully"})).into_response()
}

pub async fn delete(_s: State<AppState>) -> Response {
    let p = path();
    if !p.exists() {
        return Json(json!({"success": true, "message": "No settings file to reset"}))
            .into_response();
    }
    let mut root = match read_table_strict() {
        Ok(t) => t,
        Err(e) => return err500(e),
    };
    root.remove("model_provider");
    remove_path(&mut root, &["model_providers", PROVIDER]);
    if let Some(toml::Value::Table(agents)) = root.get_mut("agents") {
        agents.remove("default_subagent_model");
    }
    if let Some(toml::Value::Table(agents)) = root.get("agents").cloned() {
        if agents.is_empty() {
            root.remove("agents");
        }
    }
    if let Err(e) = write_table(&root) {
        return err500(format!("Gagal mereset konfigurasi Codex: {e}"));
    }
    Json(json!({"success": true, "message": "Settings reset successfully"})).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_tools_codex_settings_path() {
        assert!(path().extension().map(|e| e == "toml").unwrap_or(false));
    }
    #[test]
    fn apply_writes_9router_provider() {
        let mut root = toml::Table::new();
        apply(
            &mut root,
            "http://127.0.0.1:20228",
            "sk-test",
            "cc/claude-sonnet-4-5",
            "cx/gpt-5",
        )
        .unwrap();
        let s = toml::to_string(&toml::Value::Table(root)).unwrap();
        assert!(s.contains("model_providers.9router"));
        assert!(s.contains("wire_api = \"responses\""));
        assert!(s.contains("default_subagent_model"));
        let back: toml::Value = toml::from_str(&s).unwrap();
        assert_eq!(tstr(back.get("model").unwrap()), "cc/claude-sonnet-4-5");
    }
    #[test]
    fn reset_removes_9router_only() {
        let mut root: toml::Table = toml::from_str("model = \"x\"\nmodel_provider = \"9router\"\n[model_providers.9router]\nname = \"9Router\"\n").unwrap();
        root.remove("model_provider");
        remove_path(&mut root, &["model_providers", PROVIDER]);
        assert_eq!(tstr(root.get("model").unwrap()), "x");
        assert!(root.get("model_providers").is_none());
    }
    #[test]
    fn apply_rejects_non_table_parent() {
        let mut root: toml::Table = toml::from_str("model_providers = \"x\"\n").unwrap();
        let err = apply(&mut root, "http://127.0.0.1:20228", "sk-test", "m", "").unwrap_err();
        assert!(err.contains("model_providers"));
        assert!(err.contains("bukan tabel"));
    }
    #[test]
    fn get_config_redacts_authorization() {
        let mut v = toml_parse(
            "[model_providers.9router.http_headers]\nAuthorization = \"Bearer SECRET_FIXTURE\"\n",
        );
        redact_secrets(&mut v);
        let s = v.to_string();
        assert!(!s.contains("SECRET_FIXTURE") && s.contains("\"***\""));
    }
}
