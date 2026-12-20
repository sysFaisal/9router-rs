//! Port codewhale-settings (TOML via crate toml; kontrak kartu GenericCliToolCard.vue id=codewhale: [openai] + penanda managed by 9Router).
use super::super::common::*;
use crate::AppState;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

fn path() -> std::path::PathBuf {
    jpath(&[".codewhale/config.toml"])
}
const HEADER: &str = "# CodeWhale config — managed by 9Router\n\n";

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
        Ok(_) => Err("konfigurasi CodeWhale rusak: format TOML bukan tabel".into()),
        Err(e) => Err(format!("konfigurasi CodeWhale rusak: {e}")),
    }
}
fn apply(root: &mut toml::Table, base_url: &str, api_key: &str, model: &str) -> Result<(), String> {
    if let Some(existing) = root.get("openai") {
        if !existing.is_table() {
            return Err("konfigurasi CodeWhale: field openai bukan tabel".into());
        }
    }
    let mut t = toml::Table::new();
    t.insert("base_url".into(), toml::Value::String(ensure_v1(base_url)));
    t.insert("api_key".into(), toml::Value::String(api_key.to_string()));
    t.insert("model".into(), toml::Value::String(model.to_string()));
    root.insert("openai".into(), toml::Value::Table(t));
    Ok(())
}
fn write_table(root: &toml::Table) -> Result<(), String> {
    let p = path();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let mut s = HEADER.to_string();
    s.push_str(&toml::to_string(&toml::Value::Table(root.clone())).map_err(|e| e.to_string())?);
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
    if !(which("codewhale", npm_path_env()).await || exists(&path())) {
        return Json(json!({"installed": false, "config": null, "message": "CodeWhale CLI is not installed"})).into_response();
    }
    let c = std::fs::read_to_string(path()).ok();
    let mut config = c.as_deref().map(|v| toml_parse(v));
    if let Some(v) = config.as_mut() {
        redact_secrets(v);
    }
    Json(json!({"installed": true, "config": config, "has9Router": c.as_deref().map(|v| v.contains("managed by 9Router")).unwrap_or(false), "configPath": path().to_string_lossy()})).into_response()
}

pub async fn post(_s: State<AppState>, Json(body): Json<Value>) -> Response {
    let base_url = get_str(&body, "baseUrl").unwrap_or("").trim();
    let api_key = get_str(&body, "apiKey").unwrap_or("").trim();
    let model = get_str(&body, "model").unwrap_or("").trim();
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
    if let Err(e) = apply(&mut root, base_url, api_key, model) {
        return err500(e);
    }
    if let Err(e) = write_table(&root) {
        return err500(format!("Gagal menulis konfigurasi CodeWhale: {e}"));
    }
    Json(json!({"success": true, "message": "Settings applied successfully"})).into_response()
}

pub async fn delete(_s: State<AppState>) -> Response {
    let p = path();
    if !p.exists() {
        return Json(json!({"success": true, "message": "No settings file to reset"}))
            .into_response();
    }
    let text = std::fs::read_to_string(&p).map_err(|e| e.to_string());
    let text = match text {
        Ok(t) => t,
        Err(e) => return err500(format!("Gagal membaca konfigurasi CodeWhale: {e}")),
    };
    if !text.contains("managed by 9Router") {
        return Json(
            json!({"success": true, "message": "Konfigurasi bukan milik 9Router, tidak diubah"}),
        )
        .into_response();
    }
    let mut root = match read_table_strict() {
        Ok(t) => t,
        Err(e) => return err500(e),
    };
    root.remove("openai");
    if let Err(e) = write_table(&root) {
        return err500(format!("Gagal mereset konfigurasi CodeWhale: {e}"));
    }
    Json(json!({"success": true, "message": "Settings reset successfully"})).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_tools_codewhale_settings_path() {
        assert!(path().extension().map(|e| e == "toml").unwrap_or(false));
    }
    #[test]
    fn apply_writes_openai_table() {
        let mut root = toml::Table::new();
        apply(
            &mut root,
            "http://localhost:20228",
            "sk-test",
            "provider/model-id",
        )
        .unwrap();
        let s = toml::to_string(&toml::Value::Table(root.clone())).unwrap();
        assert!(s.contains("[openai]"));
        assert_eq!(
            root.get("openai")
                .and_then(|o| o.get("base_url"))
                .and_then(|v| v.as_str()),
            Some("http://localhost:20228/v1")
        );
    }
    #[test]
    fn apply_rejects_non_table_openai_and_redacts() {
        let mut root: toml::Table = toml::from_str("openai = \"x\"\n").unwrap();
        assert!(apply(&mut root, "http://localhost:20228", "sk-test", "m")
            .unwrap_err()
            .contains("field openai bukan tabel"));
        let mut v = toml_parse("[openai]\napi_key = \"SECRET_FIXTURE\"\n");
        redact_secrets(&mut v);
        assert!(!v.to_string().contains("SECRET_FIXTURE"));
    }
}
