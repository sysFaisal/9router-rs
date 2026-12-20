//! Port grok-build-settings (TOML via crate toml; kontrak kartu GrokBuildToolCard.vue: [models]/[model.9router]/[subagents.models]).
use super::super::common::*;
use crate::AppState;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

fn path() -> std::path::PathBuf {
    jpath(&[".grok/config.toml"])
}
const SUBAGENT_SLOTS: [&str; 3] = ["general-purpose", "explore", "plan"];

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
        Ok(_) => Err("konfigurasi Grok Build rusak: format TOML bukan tabel".into()),
        Err(e) => Err(format!("konfigurasi Grok Build rusak: {e}")),
    }
}
fn model_entry(model: &str, base_url: &str, api_key: &str, name: &str) -> toml::Value {
    let mut t = toml::Table::new();
    t.insert("model".into(), toml::Value::String(model.to_string()));
    t.insert("base_url".into(), toml::Value::String(ensure_v1(base_url)));
    t.insert("name".into(), toml::Value::String(name.to_string()));
    t.insert(
        "description".into(),
        toml::Value::String("Routed via 9Router gateway".into()),
    );
    t.insert(
        "api_backend".into(),
        toml::Value::String("chat_completions".into()),
    );
    t.insert("api_key".into(), toml::Value::String(api_key.to_string()));
    t.insert("context_window".into(), toml::Value::Integer(200_000));
    toml::Value::Table(t)
}
fn apply(
    root: &mut toml::Table,
    base_url: &str,
    api_key: &str,
    model: &str,
    subagents: &serde_json::Map<String, Value>,
) -> Result<(), String> {
    let mut models = toml::Table::new();
    models.insert("default".into(), toml::Value::String("9router".into()));
    root.insert("models".into(), toml::Value::Table(models));
    let mut mappings = toml::Table::new();
    for slot in SUBAGENT_SLOTS {
        let sub_model = subagents
            .get(slot)
            .and_then(|v| v.get("model"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if sub_model.is_empty() {
            continue;
        }
        mappings.insert(slot.into(), toml::Value::String(format!("9router-{slot}")));
    }
    {
        let model_table = root
            .entry("model".to_string())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        let model_table = match model_table {
            toml::Value::Table(t) => t,
            _ => return Err("konfigurasi Grok Build: field model bukan tabel".into()),
        };
        model_table.insert(
            "9router".into(),
            model_entry(model, base_url, api_key, "9Router"),
        );
        for slot in SUBAGENT_SLOTS {
            let sub_model = subagents
                .get(slot)
                .and_then(|v| v.get("model"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if sub_model.is_empty() {
                continue;
            }
            model_table.insert(
                format!("9router-{slot}"),
                model_entry(sub_model, base_url, api_key, &format!("9Router {slot}")),
            );
        }
    }
    if !mappings.is_empty() {
        root.insert("subagents".into(), {
            let mut sub = toml::Table::new();
            sub.insert("models".into(), toml::Value::Table(mappings));
            toml::Value::Table(sub)
        });
    } else {
        root.remove("subagents");
    }
    Ok(())
}
// DELETE selektif: hapus hanya entri 9Router (models.default bila "9router", subagents.models slot 9router-*), tabel induk bila kosong.
fn reset_9router(root: &mut toml::Table) {
    if let Some(toml::Value::Table(models)) = root.get_mut("models") {
        if models.get("default").and_then(|v| v.as_str()) == Some("9router") {
            models.remove("default");
        }
    }
    if let Some(toml::Value::Table(models)) = root.get("models").cloned() {
        if models.is_empty() {
            root.remove("models");
        }
    }
    if let Some(toml::Value::Table(subagents)) = root.get_mut("subagents") {
        if let Some(toml::Value::Table(mappings)) = subagents.get_mut("models") {
            for slot in SUBAGENT_SLOTS {
                let is_ours = mappings
                    .get(slot)
                    .and_then(|v| v.as_str())
                    .map(|v| v.starts_with("9router"))
                    .unwrap_or(false);
                if is_ours {
                    mappings.remove(slot);
                }
            }
        }
    }
    if let Some(toml::Value::Table(subagents)) = root.get_mut("subagents") {
        if let Some(toml::Value::Table(mappings)) = subagents.get("models").cloned() {
            if mappings.is_empty() {
                subagents.remove("models");
            }
        }
    }
    if let Some(toml::Value::Table(subagents)) = root.get("subagents").cloned() {
        if subagents.is_empty() {
            root.remove("subagents");
        }
    }
    if let Some(toml::Value::Table(model_table)) = root.get_mut("model") {
        model_table.remove("9router");
        for slot in SUBAGENT_SLOTS {
            model_table.remove(&format!("9router-{slot}"));
        }
    }
    if let Some(toml::Value::Table(model_table)) = root.get("model").cloned() {
        if model_table.is_empty() {
            root.remove("model");
        }
    }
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
    if !(which("grok", npm_path_env()).await || exists(&path())) {
        return Json(
            json!({"installed": false, "config": null, "message": "Grok Build is not installed"}),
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
    let subagents = body
        .get("subagentModels")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Some(bad) = subagents
        .keys()
        .find(|k| !SUBAGENT_SLOTS.contains(&k.as_str()))
    {
        return err400(&format!("subagentModels tidak dikenal: {bad}"));
    }
    for (slot, v) in &subagents {
        let m = v
            .get("model")
            .and_then(Value::as_str)
            .map(|s| s.trim())
            .unwrap_or("");
        if m.is_empty() {
            return err400(&format!("subagentModels.{slot}.model wajib diisi"));
        }
    }
    let mut root = match read_table_strict() {
        Ok(t) => t,
        Err(e) => return err500(e),
    };
    if let Err(e) = apply(&mut root, base_url, api_key, model, &subagents) {
        return err500(e);
    }
    if let Err(e) = write_table(&root) {
        return err500(format!("Gagal menulis konfigurasi Grok Build: {e}"));
    }
    Json(json!({"success": true, "message": "Main and subagent models applied successfully"}))
        .into_response()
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
    reset_9router(&mut root);
    if let Err(e) = write_table(&root) {
        return err500(format!("Gagal mereset konfigurasi Grok Build: {e}"));
    }
    Json(json!({"success": true, "message": "Settings reset successfully"})).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_tools_grok_build_settings_path() {
        assert!(path().extension().map(|e| e == "toml").unwrap_or(false));
    }
    #[test]
    fn apply_writes_main_and_subagent_models() {
        let mut root = toml::Table::new();
        let subs = json!({"explore": {"model": "cx/gpt-5-mini", "contextWindow": null}})
            .as_object()
            .cloned()
            .unwrap();
        apply(
            &mut root,
            "http://localhost:20228",
            "sk-test",
            "cc/claude-sonnet-4-5",
            &subs,
        )
        .unwrap();
        let s = toml::to_string(&toml::Value::Table(root.clone())).unwrap();
        assert!(s.contains("model.9router"));
        assert!(s.contains("model.9router-explore"));
        assert!(s.contains("subagents.models"));
        assert_eq!(
            root.get("models")
                .and_then(|m| m.get("default"))
                .and_then(|v| v.as_str()),
            Some("9router")
        );
    }
    #[test]
    fn apply_rejects_non_table_parent_and_redacts() {
        let mut root: toml::Table = toml::from_str("model = \"x\"\n").unwrap();
        assert!(apply(
            &mut root,
            "http://localhost:20228",
            "sk-test",
            "m",
            &serde_json::Map::new()
        )
        .unwrap_err()
        .contains("field model bukan tabel"));
        let mut v = toml_parse("[model.9router]\napi_key = \"SECRET_FIXTURE\"\n");
        redact_secrets(&mut v);
        assert!(!v.to_string().contains("SECRET_FIXTURE"));
    }
    #[test]
    fn reset_keeps_user_entries() {
        let mut root: toml::Table = toml::from_str("models.default = \"9router\"\nmodels.keep = \"me\"\n[subagents.models]\nexplore = \"9router-explore\"\nplan = \"mine\"\n[model.9router]\nmodel = \"x\"\n[model.mine]\nmodel = \"y\"\n").unwrap();
        reset_9router(&mut root);
        assert_eq!(
            root.get("models")
                .and_then(|m| m.get("keep"))
                .and_then(|v| v.as_str()),
            Some("me")
        );
        assert!(root.get("models").and_then(|m| m.get("default")).is_none());
        assert!(root
            .get("subagents")
            .and_then(|s| s.get("models"))
            .and_then(|m| m.get("explore"))
            .is_none());
        assert_eq!(
            root.get("subagents")
                .and_then(|s| s.get("models"))
                .and_then(|m| m.get("plan"))
                .and_then(|v| v.as_str()),
            Some("mine")
        );
        assert!(root.get("model").and_then(|m| m.get("9router")).is_none());
        assert!(root.get("model").and_then(|m| m.get("mine")).is_some());
    }
}
