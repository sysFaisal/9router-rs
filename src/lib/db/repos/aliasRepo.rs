//! Port dari 9router `src/lib/db/repos/aliasRepo.js`:
//! getModelAliases, setModelAlias, deleteModelAlias, getCustomModels,
//! addCustomModel, deleteCustomModel, getMitmAlias, setMitmAliasAll.
//! Mapping snake_case seperti repo lain.
#![allow(dead_code)]

use anyhow::Result;
use serde_json::{json, Value};
use sqlx::Row;

use super::super::driver::DbPool;
use super::super::helpers::jsonCol::{get_str, obj_or_empty, parse_json, stringify_json};
use super::super::helpers::kvStore::make_kv;
use super::super::helpers::nullBytes::strip_null_bytes;

/// `getModelAliases()`
pub async fn get_model_aliases(db: &DbPool) -> Result<Value> {
    make_kv("modelAliases").get_all(db).await
}

/// `setModelAlias(alias, model)`
pub async fn set_model_alias(db: &DbPool, alias: &str, model: &Value) -> Result<()> {
    make_kv("modelAliases").set(db, alias, model).await
}

/// `deleteModelAlias(alias)`
pub async fn delete_model_alias(db: &DbPool, alias: &str) -> Result<()> {
    make_kv("modelAliases").remove(db, alias).await
}

fn custom_key(provider_alias: &str, id: &str, typ: &str) -> String {
    format!("{provider_alias}|{id}|{typ}")
}

/// `getCustomModels()` — Object.values(getAll()).
pub async fn get_custom_models(db: &DbPool) -> Result<Vec<Value>> {
    let all = make_kv("customModels").get_all(db).await?;
    Ok(all.as_object().map(|m| m.values().cloned().collect()).unwrap_or_default())
}

/// NewCustomModel — argumen addCustomModel destructured JS.
#[derive(Debug, Clone)]
pub struct NewCustomModel {
    pub provider_alias: String,
    pub id: String,
    pub typ: Option<String>,
    pub name: Option<String>,
    pub caps: Option<Value>,
    pub transport: Option<Value>,
    pub upstream_model_id: Option<String>,
}

/// `addCustomModel({...})` → bool added (false bila update existing).
/// Atomic upsert inside transaction.
pub async fn add_custom_model(db: &DbPool, input: &NewCustomModel) -> Result<bool> {
    let typ = input.typ.clone().unwrap_or_else(|| "llm".to_string());
    let k = custom_key(&input.provider_alias, &input.id, &typ);
    let clean_upstream = input
        .upstream_model_id
        .as_ref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let mut tx = crate::db::driver::begin_immediate(db).await?;
    let row = sqlx::query("SELECT value FROM kv WHERE scope = 'customModels' AND key = ?")
        .bind(strip_null_bytes(&k))
        .fetch_optional(&mut *tx)
        .await?;
    if let Some(row) = row {
        let value_str: String = row.get("value");
        let prev = parse_json(Some(&value_str), Value::Null);
        let mut next = obj_or_empty(&prev);
        if let Some(name) = &input.name {
            if !name.is_empty() {
                next.insert("name".into(), Value::String(name.clone()));
            }
        }
        if let Some(caps) = &input.caps {
            if !caps.is_null() {
                next.insert("caps".into(), caps.clone());
            }
        }
        if let Some(transport) = &input.transport {
            if !transport.is_null() {
                next.insert("transport".into(), transport.clone());
            }
        }
        if let Some(u) = &clean_upstream {
            next.insert("upstreamModelId".into(), Value::String(u.clone()));
        }
        sqlx::query("UPDATE kv SET value = ? WHERE scope = 'customModels' AND key = ?")
            .bind(strip_null_bytes(&stringify_json(&Value::Object(next))))
            .bind(strip_null_bytes(&k))
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Ok(false);
    }
    let mut value = serde_json::Map::new();
    value.insert("providerAlias".into(), Value::String(input.provider_alias.clone()));
    value.insert("id".into(), Value::String(input.id.clone()));
    value.insert("type".into(), Value::String(typ.clone()));
    value.insert(
        "name".into(),
        Value::String(input.name.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| input.id.clone())),
    );
    if let Some(caps) = &input.caps {
        if !caps.is_null() {
            value.insert("caps".into(), caps.clone());
        }
    }
    if let Some(transport) = &input.transport {
        if !transport.is_null() {
            value.insert("transport".into(), transport.clone());
        }
    }
    if let Some(u) = &clean_upstream {
        value.insert("upstreamModelId".into(), Value::String(u.clone()));
    }
    sqlx::query("INSERT INTO kv(scope, key, value) VALUES('customModels', ?, ?)")
        .bind(strip_null_bytes(&k))
        .bind(strip_null_bytes(&stringify_json(&Value::Object(value))))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}

/// `deleteCustomModel({providerAlias, id, type})`
pub async fn delete_custom_model(db: &DbPool, provider_alias: &str, id: &str, typ: Option<&str>) -> Result<()> {
    let t = typ.unwrap_or("llm");
    make_kv("customModels").remove(db, &custom_key(provider_alias, id, t)).await
}

/// `getMitmAlias(toolName?)` — dengan toolName → mappings atau {};
/// tanpa → semua.
pub async fn get_mitm_alias(db: &DbPool, tool_name: Option<&str>) -> Result<Value> {
    let kv = make_kv("mitmAlias");
    match tool_name {
        Some(t) if !t.is_empty() => {
            let v = kv.get(db, t, Value::Null).await?;
            Ok(if v.is_null() { json!({}) } else { v })
        }
        _ => kv.get_all(db).await,
    }
}

/// `setMitmAliasAll(toolName, mappings)`
pub async fn set_mitm_alias_all(db: &DbPool, tool_name: &str, mappings: &Value) -> Result<()> {
    let v = if mappings.is_null() { json!({}) } else { mappings.clone() };
    make_kv("mitmAlias").set(db, tool_name, &v).await
}

pub fn module_name() -> &'static str {
    "src/lib/db/repos/aliasRepo.js"
}
