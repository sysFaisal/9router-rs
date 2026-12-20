//! Port deepseek-tui-settings (TOML via crate toml; kontrak POST kartu DeepSeekTuiToolCard.vue: [providers.openai]).
use super::super::common::*;
use crate::AppState;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

fn path() -> std::path::PathBuf {
    jpath(&[".deepseek/config.toml"])
}

fn is_9router_base_url(u: &str) -> bool {
    // Kartu Vue menulis effectiveBaseUrl (default http://localhost:20228/v1, dapat tunnel/tailscale/cloud/custom);
    // host localhost/127.0.0.1 port 20228 atau port legacy 20128, atau mengandung 9router. JANGAN "/v1" saja (terlalu longgar).
    let low = u.to_ascii_lowercase();
    low.contains("9router")
        || low.contains("127.0.0.1:20228")
        || low.contains("localhost:20228")
        || low.contains("127.0.0.1:20128")
        || low.contains("localhost:20128")
}
fn is_ours(root: &toml::Table) -> bool {
    root.get("providers")
        .and_then(|p| p.get("openai"))
        .and_then(|o| o.get("base_url"))
        .and_then(|v| v.as_str())
        .map(is_9router_base_url)
        .unwrap_or(false)
        || std::fs::read_to_string(path())
            .map(|s| s.contains("9router"))
            .unwrap_or(false)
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
        Ok(_) => Err("konfigurasi DeepSeek TUI rusak: format TOML bukan tabel".into()),
        Err(e) => Err(format!("konfigurasi DeepSeek TUI rusak: {e}")),
    }
}
fn apply(root: &mut toml::Table, base_url: &str, api_key: &str, model: &str) -> Result<(), String> {
    let mut prov = toml::Table::new();
    prov.insert("base_url".into(), toml::Value::String(ensure_v1(base_url)));
    prov.insert("api_key".into(), toml::Value::String(api_key.to_string()));
    prov.insert("model".into(), toml::Value::String(model.to_string()));
    let providers = root
        .entry("providers".to_string())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    match providers {
        toml::Value::Table(providers) => {
            providers.insert("openai".into(), toml::Value::Table(prov));
        }
        _ => return Err("konfigurasi DeepSeek TUI: field providers bukan tabel".into()),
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
    if !(which("deepseek-tui", npm_path_env()).await || exists(&path())) {
        return Json(
            json!({"installed": false, "config": null, "message": "DeepSeek TUI is not installed"}),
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
        return err500(format!("Gagal menulis konfigurasi DeepSeek TUI: {e}"));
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
    if !is_ours(&root) {
        return Json(
            json!({"success": true, "message": "Konfigurasi bukan milik 9Router, tidak diubah"}),
        )
        .into_response();
    }
    if let Some(toml::Value::Table(providers)) = root.get_mut("providers") {
        providers.remove("openai");
    }
    if let Some(toml::Value::Table(providers)) = root.get("providers").cloned() {
        if providers.is_empty() {
            root.remove("providers");
        }
    }
    if let Err(e) = write_table(&root) {
        return err500(format!("Gagal mereset konfigurasi DeepSeek TUI: {e}"));
    }
    Json(json!({"success": true, "message": "Settings reset successfully"})).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_tools_deepseek_tui_settings_path() {
        assert!(path().extension().map(|e| e == "toml").unwrap_or(false));
    }
    #[test]
    fn apply_writes_openai_provider() {
        let mut root = toml::Table::new();
        apply(
            &mut root,
            "http://localhost:20228",
            "sk-test",
            "provider/model-id",
        )
        .unwrap();
        let s = toml::to_string(&toml::Value::Table(root.clone())).unwrap();
        assert!(s.contains("providers.openai"));
        assert_eq!(
            root.get("providers")
                .and_then(|p| p.get("openai"))
                .and_then(|o| o.get("base_url"))
                .and_then(|v| v.as_str()),
            Some("http://localhost:20228/v1")
        );
        let _ = s;
    }
    #[test]
    fn is_9router_base_url_narrow() {
        assert!(is_9router_base_url("http://localhost:20228/v1"));
        assert!(is_9router_base_url("http://127.0.0.1:20228/v1"));
        assert!(is_9router_base_url("https://example.com/9router/v1"));
        assert!(!is_9router_base_url("https://api.openai.com/v1"));
        assert!(!is_9router_base_url("http://localhost:9999/v1"));
    }
    #[test]
    fn apply_rejects_non_table_parent_and_redacts() {
        let mut root: toml::Table = toml::from_str("providers = \"x\"\n").unwrap();
        assert!(apply(&mut root, "http://localhost:20228", "sk-test", "m")
            .unwrap_err()
            .contains("bukan tabel"));
        let mut v = toml_parse("[providers.openai]\napi_key = \"SECRET_FIXTURE\"\n");
        redact_secrets(&mut v);
        assert!(!v.to_string().contains("SECRET_FIXTURE"));
    }
}
