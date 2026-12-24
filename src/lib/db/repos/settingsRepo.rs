//! Settings repository returning raw JSON `Value` to preserve arbitrary keys.
#![allow(dead_code)]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::Result;
use serde_json::{json, Map, Value};
use sqlx::Row;

use super::super::driver::DbPool;
use super::super::helpers::jsonCol::{now_iso, parse_json, stringify_json};
use super::super::helpers::nullBytes::strip_null_bytes;

// Default local router port for 9router-rs.
const DEFAULT_MITM_ROUTER_BASE: &str = "http://localhost:20228";

fn cap_entry(enabled: bool) -> Value {
    let mut m = Map::new();
    m.insert("enabled".into(), Value::Bool(enabled));
    m.insert("roundRobin".into(), Value::Bool(false));
    m.insert("models".into(), Value::Array(vec![]));
    Value::Object(m)
}

fn default_settings() -> Value {
    let headroom_url = std::env::var("HEADROOM_URL").unwrap_or_else(|_| "http://localhost:8787".to_string());
    let mut capacity = Map::new();
    capacity.insert("vision".into(), cap_entry(true));
    capacity.insert("pdf".into(), cap_entry(false));
    capacity.insert("audioInput".into(), cap_entry(true));
    capacity.insert("videoInput".into(), cap_entry(false));

    let mut m = Map::new();
    let s = |v: &str| Value::String(v.to_string());
    let b = Value::Bool;
    let n = |v: i64| Value::Number(v.into());
    let empty = || Value::Object(Map::new());
    m.insert("cloudEnabled".into(), b(false));
    m.insert("tunnelEnabled".into(), b(false));
    m.insert("tunnelUrl".into(), s(""));
    m.insert("tunnelProvider".into(), s("cloudflare"));
    m.insert("tailscaleEnabled".into(), b(false));
    m.insert("tailscaleUrl".into(), s(""));
    m.insert("stickyRoundRobinLimit".into(), n(3));
    m.insert("providerStrategies".into(), empty());
    m.insert("quotaVisibility".into(), empty());
    m.insert("comboStrategy".into(), s("fallback"));
    m.insert("comboStickyRoundRobinLimit".into(), n(1));
    m.insert("comboStrategies".into(), empty());
    m.insert("capacityAdapter".into(), Value::Object(capacity));
    m.insert("requireLogin".into(), b(true));
    m.insert("requireApiKey".into(), b(true));
    m.insert("tunnelDashboardAccess".into(), b(true));
    m.insert("authMode".into(), s("password"));
    m.insert("ssoType".into(), s("oidc"));
    m.insert("oidcIssuerUrl".into(), s(""));
    m.insert("oidcClientId".into(), s(""));
    m.insert("oidcClientSecret".into(), s(""));
    m.insert("oidcScopes".into(), s("openid profile email"));
    m.insert("oidcLoginLabel".into(), s("Sign in with OIDC"));
    m.insert("samlEntryPoint".into(), s(""));
    m.insert("samlIssuer".into(), s("urn:9router:sp"));
    m.insert("samlCert".into(), s(""));
    m.insert("samlLoginLabel".into(), s("Sign in with SAML SSO"));
    m.insert("samlAttributeEmail".into(), s("email"));
    m.insert("samlAttributeName".into(), s("name"));
    // ponytail: default mengikuti OBSERVABILITY_ENABLED (default true), sama
    // dengan `.env.example` dan fallback `build_config`. Sebelumnya hardcoded
    // false sehingga requestDetails tidak pernah ditulis meski env
    // OBSERVABILITY_ENABLED=true (settings menang atas env).
    m.insert(
        "enableObservability".into(),
        b(std::env::var("OBSERVABILITY_ENABLED").map(|v| v != "false").unwrap_or(true)),
    );
    m.insert("observabilityMaxRecords".into(), n(1000));
    m.insert("observabilityBatchSize".into(), n(20));
    m.insert("observabilityFlushIntervalMs".into(), n(5000));
    m.insert("observabilityMaxJsonSize".into(), n(5));
    m.insert("outboundProxyEnabled".into(), b(false));
    m.insert("outboundProxyUrl".into(), s(""));
    m.insert("outboundNoProxy".into(), s(""));
    m.insert("mitmRouterBaseUrl".into(), s(DEFAULT_MITM_ROUTER_BASE));
    m.insert("dnsToolEnabled".into(), empty());
    m.insert("rtkEnabled".into(), b(true));
    m.insert("headroomEnabled".into(), b(false));
    m.insert("headroomUrl".into(), Value::String(headroom_url));
    m.insert("headroomCompressUserMessages".into(), b(false));
    m.insert("headroomTimeoutMs".into(), n(3000));
    m.insert("cavemanEnabled".into(), b(false));
    m.insert("cavemanLevel".into(), s("full"));
    m.insert("ponytailEnabled".into(), b(false));
    m.insert("ponytailLevel".into(), s("full"));
    m.insert("customPromptEnabled".into(), b(false));
    m.insert("customPrompt".into(), s(""));
    m.insert("reaAllowEnabled".into(), b(false));
    m.insert("pxpipeEnabled".into(), b(false));
    m.insert("pxpipeAutoInstall".into(), b(true));
    m.insert("pxpipeMinChars".into(), n(25000));
    m.insert("pxpipeTimeoutMs".into(), n(15000));
    m.insert("providerOverrides".into(), empty());
    Value::Object(m)
}

async fn read_raw(db: &DbPool) -> Result<Value> {
    let row = sqlx::query("SELECT data FROM settings WHERE id = 1")
        .fetch_optional(db)
        .await?;
    Ok(match row {
        Some(r) => parse_json(Some(&r.get::<String, _>("data")), json!({})),
        None => json!({}),
    })
}

/// Merges raw settings with defaults.
pub fn merge_with_defaults(raw: &Value) -> Value {
    let defaults = default_settings();
    let mut merged = defaults.as_object().cloned().unwrap_or_default();
    if let Some(r) = raw.as_object() {
        for (k, v) in r {
            merged.insert(k.clone(), v.clone());
        }
    }
    for (key, def_val) in defaults.as_object().cloned().unwrap_or_default() {
        if !merged.contains_key(&key) {
            if key == "outboundProxyEnabled"
                && merged
                    .get("outboundProxyUrl")
                    .and_then(Value::as_str)
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false)
            {
                merged.insert(key.clone(), Value::Bool(true));
            } else {
                merged.insert(key.clone(), def_val);
            }
        }
    }
    // capacityAdapter model rename (oc/mimo-v2.5-free → oc/mimo-v2.6-flash-free)
    if let Some(cap) = merged.get_mut("capacityAdapter").and_then(Value::as_object_mut) {
        for (_, entry) in cap.iter_mut() {
            if let Some(models) = entry.get_mut("models").and_then(Value::as_array_mut) {
                for m in models.iter_mut() {
                    if m.as_str() == Some("oc/mimo-v2.5-free") {
                        *m = Value::String("oc/mimo-v2.6-flash-free".to_string());
                    }
                }
            }
        }
    }
    Value::Object(merged)
}

const SETTINGS_CACHE_TTL: Duration = Duration::from_secs(5);

type SettingsCache = Mutex<HashMap<PathBuf, (Instant, Value)>>;

fn settings_cache() -> &'static SettingsCache {
    static CACHE: OnceLock<SettingsCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cache_key(db: &DbPool) -> Option<PathBuf> {
    let path = db.connect_options().get_filename().to_path_buf();
    let s = path.to_string_lossy();
    if s.is_empty() || s == ":memory:" {
        None
    } else {
        Some(path)
    }
}

/// Drop cached settings for `db` after direct table mutations outside `update_settings`.
pub fn invalidate_settings_cache(db: &DbPool) {
    let Some(key) = cache_key(db) else { return };
    if let Ok(mut guard) = settings_cache().lock() {
        guard.remove(&key);
    }
}

/// Returns settings merged with defaults (cached briefly per DB file; invalidated on writes).
pub async fn get_settings(db: &DbPool) -> Result<Value> {
    let key = cache_key(db);
    if let Some(ref k) = key {
        if let Ok(guard) = settings_cache().lock() {
            if let Some((at, ref val)) = guard.get(k) {
                if at.elapsed() < SETTINGS_CACHE_TTL {
                    return Ok(val.clone());
                }
            }
        }
    }
    let raw = read_raw(db).await?;
    let merged = merge_with_defaults(&raw);
    if let Some(k) = key {
        if let Ok(mut guard) = settings_cache().lock() {
            guard.insert(k, (Instant::now(), merged.clone()));
        }
    }
    Ok(merged)
}

/// Atomically merges updates into persisted settings.
pub async fn update_settings(db: &DbPool, updates: &Value) -> Result<Value> {
    let mut tx = crate::db::driver::begin_immediate(db).await?;
    let row = sqlx::query("SELECT data FROM settings WHERE id = 1")
        .fetch_optional(&mut *tx)
        .await?;
    let current = match row {
        Some(r) => parse_json(Some(&r.get::<String, _>("data")), json!({})),
        None => json!({}),
    };
    let mut next_map: Map<String, Value> = current.as_object().cloned().unwrap_or_default();
    if let Some(u) = updates.as_object() {
        for (k, v) in u {
            next_map.insert(k.clone(), v.clone());
        }
    }
    let next = Value::Object(next_map);
    sqlx::query("INSERT INTO settings(id, data) VALUES(1, ?) ON CONFLICT(id) DO UPDATE SET data = excluded.data")
        .bind(strip_null_bytes(&stringify_json(&next)))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let merged = merge_with_defaults(&next);
    if let Some(k) = cache_key(db) {
        if let Ok(mut guard) = settings_cache().lock() {
            guard.insert(k, (Instant::now(), merged.clone()));
        }
    }
    let _ = now_iso();
    Ok(merged)
}

/// Returns whether cloud mode is enabled.
pub async fn is_cloud_enabled(db: &DbPool) -> Result<bool> {
    let s = get_settings(db).await?;
    Ok(s.get("cloudEnabled").and_then(Value::as_bool) == Some(true))
}

/// Returns the cloud URL from settings or env (`CLOUD_URL`, `NEXT_PUBLIC_CLOUD_URL`).
pub async fn get_cloud_url(db: &DbPool) -> Result<String> {
    let s = get_settings(db).await?;
    if let Some(u) = s.get("cloudUrl").and_then(Value::as_str) {
        if !u.is_empty() {
            return Ok(u.to_string());
        }
    }
    if let Ok(u) = std::env::var("CLOUD_URL") {
        if !u.is_empty() {
            return Ok(u);
        }
    }
    if let Ok(u) = std::env::var("NEXT_PUBLIC_CLOUD_URL") {
        if !u.is_empty() {
            return Ok(u);
        }
    }
    Ok(String::new())
}

/// Returns raw persisted settings without defaults applied.
pub async fn export_settings(db: &DbPool) -> Result<Value> {
    read_raw(db).await
}

pub fn module_name() -> &'static str {
    "src/lib/db/repos/settingsRepo.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cache_isolates_db_files_and_refreshes_on_update() {
        let dir = std::env::temp_dir().join(format!("9r-settings-cache-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db1 = crate::db::driver::opts_pool(dir.join("a.sqlite")).await.unwrap();
        let db2 = crate::db::driver::opts_pool(dir.join("b.sqlite")).await.unwrap();
        crate::db::migrate::sync_schema_from_tables(&db1).await.unwrap();
        crate::db::migrate::sync_schema_from_tables(&db2).await.unwrap();

        update_settings(&db1, &json!({ "comboStrategy": "round-robin" })).await.unwrap();
        update_settings(&db2, &json!({ "comboStrategy": "fallback" })).await.unwrap();

        assert_eq!(get_settings(&db1).await.unwrap()["comboStrategy"], "round-robin");
        assert_eq!(get_settings(&db2).await.unwrap()["comboStrategy"], "fallback");

        // Direct SQL write without update_settings stays hidden until invalidation.
        sqlx::query("UPDATE settings SET data = ? WHERE id = 1")
            .bind(r#"{"comboStrategy":"direct-sql"}"#)
            .execute(&db1)
            .await
            .unwrap();
        assert_eq!(get_settings(&db1).await.unwrap()["comboStrategy"], "round-robin");
        invalidate_settings_cache(&db1);
        assert_eq!(get_settings(&db1).await.unwrap()["comboStrategy"], "direct-sql");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
