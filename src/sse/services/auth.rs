//! Port MVP dari 9router `src/sse/services/auth.js`.
//! JS name mapping: extractApiKey -> extract_api_key,
//! isValidApiKey -> is_valid_api_key, getProviderCredentials ->
//! get_provider_credentials, resolveProviderId -> resolve_provider_id,
//! maskKey (logger.js) -> mask_key.
//!
//! ponytail: SKIP eksplisit di MVP (belum diport, jangan setengah jalan):
//! selection mutex, round-robin/sticky strategy + lastUsedAt update,
//! model-lock/accountFallback, azure deployment pool, codex enabledModels,
//! antigravity quota cache, rate-limit recovery (codex/claude),
//! proxy pool resolution, preferredConnectionId. Yang diport: resolve alias,
//! connection aktif fill-first (sudah terurut priority di repo), exclude ids,
//! filter authType opsional, virtual connection `noauth` untuk provider
//! registry `noAuth` + category `free`, token refresh TIDAK diport di sini
//! (lihat tokenRefresh) — kredensial dikembalikan apa adanya dari DB.

#![allow(dead_code)]

use anyhow::Result;
use axum::http::HeaderMap;
use serde_json::{json, Map, Value};

use crate::db::driver::DbPool;

/// `extractApiKey(request)`: Authorization Bearer -> x-api-key -> null.
pub fn extract_api_key(headers: &HeaderMap) -> Option<String> {
    if let Some(auth) = headers.get("Authorization").and_then(|v| v.to_str().ok()) {
        if let Some(key) = auth.strip_prefix("Bearer ") {
            return Some(key.to_string());
        }
    }
    headers
        .get("x-api-key")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}

/// `maskKey(key)` (logger.js): <8 char -> "***", selain itu 4 awal...4 akhir.
pub fn mask_key(key: &str) -> String {
    if key.len() < 8 {
        return "***".to_string();
    }
    format!("{}...{}", &key[..4], &key[key.len() - 4..])
}

/// `isValidApiKey(apiKey)` via apiKeysRepo.
pub async fn is_valid_api_key(db: &DbPool, api_key: &str) -> Result<bool> {
    if api_key.is_empty() {
        return Ok(false);
    }
    crate::db::repos::apiKeysRepo::validate_api_key(db, api_key).await
}

/// Alias media-only tanpa registry transport (open-sse/services/model.js).
const MEDIA_ONLY_ALIASES: &[(&str, &str)] = &[
    ("el", "elevenlabs"),
    ("jina", "jina-ai"),
    ("jina-ai", "jina-ai"),
    ("polly", "aws-polly"),
    ("aws-polly", "aws-polly"),
];

/// `resolveProviderAlias` / `resolveProviderId`: alias|id -> provider id.
/// Mencari di registry statis (id, alias, uiAlias, aliases[]) lalu media-only.
pub fn resolve_provider_id(alias_or_id: &str) -> String {
    for (alias, id) in MEDIA_ONLY_ALIASES {
        if *alias == alias_or_id {
            return id.to_string();
        }
    }
    for def in crate::registry::all() {
        if def.id == alias_or_id {
            return def.id.to_string();
        }
        if def.alias() == Some(alias_or_id) || def.ui_alias() == Some(alias_or_id) {
            return def.id.to_string();
        }
        if let Some(list) = def.get("aliases").and_then(|v| v.as_arr()) {
            if list.iter().any(|v| v.as_str() == Some(alias_or_id)) {
                return def.id.to_string();
            }
        }
    }
    alias_or_id.to_string()
}

fn conn_str<'a>(conn: &'a Value, key: &str) -> Option<&'a str> {
    conn.get(key).and_then(Value::as_str)
}

fn is_noauth_free(provider_id: &str) -> bool {
    crate::registry::by_id(provider_id)
        .map(|def| {
            def.get("noAuth").and_then(|v| v.as_bool()).unwrap_or(false)
                && def.category() == Some("free")
        })
        .unwrap_or(false)
}

/// `getProviderCredentials(provider, excludeConnectionIds, model, options)`
/// MVP: `model`/`options` hanya authType (MVP tidak memfilter model-lock).
/// Mengembalikan None bila tidak ada kredensial aktif yang tersedia.
pub async fn get_provider_credentials(
    db: &DbPool,
    provider: &str,
    exclude_ids: &[String],
    model: Option<&str>,
    auth_type: Option<&str>,
) -> Result<Option<Value>> {
    let provider_id = resolve_provider_id(provider);

    // Virtual connection untuk noauth free providers (Id "noauth", token "public").
    if is_noauth_free(&provider_id) {
        return Ok(Some(json!({
            "id": "noauth",
            "connectionName": "Public",
            "connectionId": "noauth",
            "isActive": true,
            "authType": "none",
            "accessToken": "public",
            "providerSpecificData": {},
            "availableAccountCount": 1,
        })));
    }

    let filter = json!({ "provider": provider_id, "isActive": true });
    let mut connections =
        crate::db::repos::connectionsRepo::get_provider_connections(db, &filter).await?;
    if let Some(required) = auth_type {
        connections.retain(|c| conn_str(c, "authType") == Some(required));
    }
    let total = connections.len();
    connections.retain(|c| {
        let id = conn_str(c, "id").unwrap_or("");
        !exclude_ids.iter().any(|e| e == id)
    });
    tracing::debug!(
        "[AUTH] {provider} | total: {total}, exclude: {}, model: {}",
        exclude_ids.join(","),
        model.unwrap_or("any")
    );
    let available_count = connections.len();
    let Some(connection) = connections.into_iter().next() else {
        tracing::warn!("[AUTH] No credentials for {provider}");
        return Ok(None);
    };

    let psd = connection
        .get("providerSpecificData")
        .cloned()
        .filter(|v| v.is_object())
        .unwrap_or_else(|| Value::Object(Map::new()));
    let conn_id = conn_str(&connection, "id").unwrap_or("").to_string();
    let name = ["displayName", "name", "email"]
        .iter()
        .find_map(|k| conn_str(&connection, k))
        .unwrap_or(&conn_id)
        .to_string();
    Ok(Some(json!({
        "authType": connection.get("authType").cloned().unwrap_or(Value::Null),
        "apiKey": connection.get("apiKey").cloned().unwrap_or(Value::Null),
        "accessToken": connection.get("accessToken").cloned().unwrap_or(Value::Null),
        "refreshToken": connection.get("refreshToken").cloned().unwrap_or(Value::Null),
        "idToken": connection.get("idToken").cloned().unwrap_or(Value::Null),
        "expiresAt": connection.get("expiresAt").cloned().unwrap_or(Value::Null),
        "expiresIn": connection.get("expiresIn").cloned().unwrap_or(Value::Null),
        "lastRefreshAt": connection.get("lastRefreshAt").cloned().unwrap_or(Value::Null),
        "projectId": connection.get("projectId").cloned().unwrap_or(Value::Null),
        "connectionName": name,
        "copilotToken": psd.get("copilotToken").cloned().unwrap_or(Value::Null),
        "providerSpecificData": psd,
        "connectionId": conn_id,
        "availableAccountCount": available_count,
        "testStatus": connection.get("testStatus").cloned().unwrap_or(Value::Null),
        "lastError": connection.get("lastError").cloned().unwrap_or(Value::Null),
        "_connection": connection,
    })))
}

pub fn module_name() -> &'static str {
    "src/sse/services/auth.js"
}
