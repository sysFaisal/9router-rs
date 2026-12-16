//! Port dari 9router `src/lib/db/repos/disabledModelsRepo.js`:
//! getDisabledModels, getDisabledByProvider, disableModels, enableModels.
//! Mapping snake_case seperti repo lain. Scope kv: "disabledModels".
#![allow(dead_code)]

use anyhow::Result;
use serde_json::{Map, Value};
use sqlx::Row;

use super::super::driver::DbPool;
use super::super::helpers::jsonCol::{parse_json, stringify_json};
use super::super::helpers::nullBytes::strip_null_bytes;

const SCOPE: &str = "disabledModels";

/// `getDisabledModels()` → { providerAlias: [ids] }
pub async fn get_disabled_models(db: &DbPool) -> Result<Value> {
    let rows = sqlx::query("SELECT key, value FROM kv WHERE scope = ?")
        .bind(SCOPE)
        .fetch_all(db)
        .await?;
    let mut out = Map::new();
    for r in rows {
        let k: String = r.get("key");
        let v: String = r.get("value");
        out.insert(k, parse_json(Some(&v), Value::Array(vec![])));
    }
    Ok(Value::Object(out))
}

/// `getDisabledByProvider(providerAlias)` → [ids]
pub async fn get_disabled_by_provider(db: &DbPool, provider_alias: &str) -> Result<Vec<Value>> {
    let row = sqlx::query("SELECT value FROM kv WHERE scope = ? AND key = ?")
        .bind(SCOPE)
        .bind(provider_alias)
        .fetch_optional(db)
        .await?;
    Ok(match row {
        Some(r) => {
            let v: String = r.get("value");
            parse_json(Some(&v), Value::Array(vec![])).as_array().cloned().unwrap_or_default()
        }
        None => Vec::new(),
    })
}

/// `disableModels(providerAlias, ids)` — atomic merge dalam transaction.
pub async fn disable_models(db: &DbPool, provider_alias: &str, ids: &[Value]) -> Result<()> {
    if provider_alias.is_empty() {
        return Ok(());
    }
    let mut tx = crate::db::driver::begin_immediate(db).await?;
    let row = sqlx::query("SELECT value FROM kv WHERE scope = ? AND key = ?")
        .bind(SCOPE)
        .bind(provider_alias)
        .fetch_optional(&mut *tx)
        .await?;
    let mut merged: Vec<Value> = match row {
        Some(r) => {
            let v: String = r.get("value");
            parse_json(Some(&v), Value::Array(vec![])).as_array().cloned().unwrap_or_default()
        }
        None => Vec::new(),
    };
    // [...new Set([...current, ...ids])] — dedup berdasarkan JSON string.
    let mut seen: Vec<String> = Vec::new();
    let mut deduped: Vec<Value> = Vec::new();
    for v in merged.iter().chain(ids.iter()) {
        let key = stringify_json(v);
        if !seen.contains(&key) {
            seen.push(key);
            deduped.push(v.clone());
        }
    }
    merged = deduped;
    sqlx::query("INSERT INTO kv(scope, key, value) VALUES(?, ?, ?) ON CONFLICT(scope, key) DO UPDATE SET value = excluded.value")
        .bind(SCOPE)
        .bind(strip_null_bytes(provider_alias))
        .bind(strip_null_bytes(&stringify_json(&Value::Array(merged))))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// `enableModels(providerAlias, ids)`
pub async fn enable_models(db: &DbPool, provider_alias: &str, ids: &[Value]) -> Result<()> {
    if provider_alias.is_empty() {
        return Ok(());
    }
    let mut tx = crate::db::driver::begin_immediate(db).await?;
    if ids.is_empty() {
        sqlx::query("DELETE FROM kv WHERE scope = ? AND key = ?")
            .bind(SCOPE)
            .bind(provider_alias)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Ok(());
    }
    let row = sqlx::query("SELECT value FROM kv WHERE scope = ? AND key = ?")
        .bind(SCOPE)
        .bind(provider_alias)
        .fetch_optional(&mut *tx)
        .await?;
    let current: Vec<Value> = match row {
        Some(r) => {
            let v: String = r.get("value");
            parse_json(Some(&v), Value::Array(vec![])).as_array().cloned().unwrap_or_default()
        }
        None => Vec::new(),
    };
    let remove_keys: Vec<String> = ids.iter().map(stringify_json).collect();
    let next: Vec<Value> = current.into_iter().filter(|id| !remove_keys.contains(&stringify_json(id))).collect();
    if next.is_empty() {
        sqlx::query("DELETE FROM kv WHERE scope = ? AND key = ?")
            .bind(SCOPE)
            .bind(provider_alias)
            .execute(&mut *tx)
            .await?;
    } else {
        sqlx::query("INSERT INTO kv(scope, key, value) VALUES(?, ?, ?) ON CONFLICT(scope, key) DO UPDATE SET value = excluded.value")
            .bind(SCOPE)
            .bind(strip_null_bytes(provider_alias))
            .bind(strip_null_bytes(&stringify_json(&Value::Array(next))))
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub fn module_name() -> &'static str {
    "src/lib/db/repos/disabledModelsRepo.js"
}
