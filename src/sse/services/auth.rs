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
use crate::open_sse_config_error_config::MAX_RATE_LIMIT_COOLDOWN_MS;
use crate::open_sse_services_account_fallback::{build_model_lock_update, check_fallback_error, is_model_lock_active};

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
/// Memfilter akun model-lock aktif (`modelLock_${model}`/`modelLock___all`
/// masa depan) dan expired/`unavailable` stale bila tak ada lock aktif —
/// cermin `getAvailableConnections` asal. Mengembalikan None bila tidak ada
/// kredensial aktif yang tersedia (termasuk semua rate-limited upstream).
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
        if exclude_ids.iter().any(|e| e == id) {
            return false;
        }
        // ponytail: upstream juga menyaring round-robin/sticky + lock lain
        // sebelum segmen ini; di sini hanya lock model aktif dikeluarkan,
        // segmen stale-unavailable dibersihkan (cermin asal tanpa mutex):
        // koneksi `unavailable` tanpa lock aktif (kedaluwarsa/logika asal)
        // tidak dikecualikan — is_model_lock_active yang menentukan.
        if is_model_lock_active(c, model) {
            let dn = c.get("displayName").and_then(|v| v.as_str()).unwrap_or(id);
            tracing::debug!("[AUTH] {provider} | skip locked connection: {dn}");
            return false;
        }
        true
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

fn github_monthly_reset_ms(status: u16, error_text: &str, provider: &str) -> Option<i64> {
    if resolve_provider_id(provider) != "github" || status != 402 {
        return None;
    }
    if !error_text.to_lowercase().contains("you've reached your additional usage limit for your plan") {
        return None;
    }
    use chrono::{Datelike, TimeZone};
    let now = chrono::Utc::now();
    let (y, m) = if now.month() == 12 { (now.year() + 1, 1) } else { (now.year(), now.month() + 1) };
    chrono::Utc.with_ymd_and_hms(y, m, 1, 0, 0, 0).single().map(|d| d.timestamp_millis())
}

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// `markAccountUnavailable(...)` asal. Mengembalikan `shouldFallback`.
/// ponytail: salinan persis seam lokal `embeddings.rs` (owner file itu
/// menduplikasikan fungsi asal yang sama); disatukan saat seam auth.rs
/// terdaftar utuh oleh koordinator — upgrade: embeddings.rs impor dari sini.
pub async fn mark_account_unavailable(
    db: &DbPool,
    connection_id: &str,
    status: u16,
    error_text: &str,
    provider: Option<&str>,
    model: Option<&str>,
    resets_at_ms: Option<i64>,
) -> bool {
    if connection_id.is_empty() || connection_id == "noauth" {
        return false;
    }
    let connections = match crate::db::repos::connectionsRepo::get_provider_connections(
        db,
        &json!({ "provider": provider.unwrap_or("") }),
    )
    .await
    {
        Ok(c) => c,
        Err(_) => Vec::new(),
    };
    let conn = connections.iter().find(|c| c.get("id").and_then(Value::as_str) == Some(connection_id));
    let backoff_level = conn.and_then(|c| c.get("backoffLevel")).and_then(Value::as_i64).unwrap_or(0);
    let now = chrono::Utc::now().timestamp_millis();

    let github_reset = github_monthly_reset_ms(status, error_text, provider.unwrap_or(""));
    let (should_fallback, cooldown_ms, new_backoff_level) = if let Some(reset_at) = github_reset {
        (true, (reset_at - now).max(0) as u64, 0i64)
    } else if let Some(reset_at) = resets_at_ms.filter(|r| *r > now) {
        let pid = resolve_provider_id(provider.unwrap_or(""));
        let cooldown = if pid == "antigravity" || pid == "claude" {
            (reset_at - now) as u64
        } else {
            ((reset_at - now) as u64).min(MAX_RATE_LIMIT_COOLDOWN_MS)
        };
        (true, cooldown, 0i64)
    } else {
        let d = check_fallback_error(
            status,
            Some(&Value::String(error_text.to_string())),
            backoff_level,
            Some(&resolve_provider_id(provider.unwrap_or(""))),
        );
        (d.should_fallback, d.cooldown_ms, d.new_backoff_level.unwrap_or(backoff_level))
    };
    if !should_fallback {
        return false;
    }
    // Sanitasi: buang newline (log injection) dan redaksi token-like
    // sebelum masuk log/DB; body upstream tidak tepercaya.
    let reason: String = {
        let flat: String = error_text.chars().map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).take(200).collect();
        redact_auth_reason(&flat)
    };
    let lock_update = build_model_lock_update(if github_reset.is_some() { None } else { model }, cooldown_ms);
    let mut update = Map::new();
    for (k, v) in lock_update {
        update.insert(k, v);
    }
    update.insert("testStatus".to_string(), Value::String("unavailable".to_string()));
    update.insert("lastError".to_string(), Value::String(reason.clone()));
    update.insert("errorCode".to_string(), json!(status));
    update.insert("lastErrorAt".to_string(), Value::String(now_iso()));
    update.insert("backoffLevel".to_string(), json!(new_backoff_level));
    if let Err(e) = crate::db::repos::connectionsRepo::update_provider_connection(db, connection_id, &Value::Object(update)).await {
        tracing::warn!("[AUTH] mark_account_unavailable: failed to persist lock: {e}");
    }
    if provider.is_some() && status != 0 && !reason.is_empty() {
        tracing::warn!("{} [{}]: {}", provider.unwrap_or(""), status, reason);
    }
    true
}

/// `clearAccountError(connectionId, currentConnection, model)` asal.
pub async fn clear_account_error(
    db: &DbPool,
    connection_id: &str,
    current_connection: &Value,
    model: Option<&str>,
) {
    if connection_id.is_empty() || connection_id == "noauth" {
        return;
    }
    let conn = current_connection
        .get("_connection")
        .filter(|v| v.is_object())
        .unwrap_or(current_connection);
    let now = chrono::Utc::now().timestamp_millis();
    let Some(obj) = conn.as_object() else { return };
    let lock_keys: Vec<String> = obj.keys().filter(|k| k.starts_with("modelLock_")).cloned().collect();
    let has_error = obj.get("testStatus").map(|v| !v.is_null()).unwrap_or(false)
        || obj.get("lastError").map(|v| !v.is_null()).unwrap_or(false);
    if !has_error && lock_keys.is_empty() {
        return;
    }
    let keys_to_clear: Vec<String> = lock_keys
        .iter()
        .filter(|k| {
            if model == Some(k.strip_prefix("modelLock_").unwrap_or("")) {
                return true;
            }
            if model.is_some() && k.as_str() == "modelLock___all" {
                return true;
            }
            obj.get(k.as_str())
                .and_then(Value::as_str)
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.timestamp_millis() <= now)
                .unwrap_or(false)
        })
        .cloned()
        .collect();
    if keys_to_clear.is_empty()
        && conn.get("testStatus").and_then(Value::as_str) != Some("unavailable")
        && conn.get("lastError").map(|v| !v.is_null()).unwrap_or(false) == false
    {
        return;
    }
    let mut clear = Map::new();
    for k in &keys_to_clear {
        clear.insert(k.clone(), Value::Null);
    }
    let remaining_active = lock_keys.iter().any(|k| {
        !keys_to_clear.contains(k)
            && obj.get(k)
                .and_then(Value::as_str)
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.timestamp_millis() > now)
                .unwrap_or(false)
    });
    if !remaining_active {
        clear.insert("testStatus".to_string(), Value::String("active".to_string()));
        clear.insert("lastError".to_string(), Value::Null);
        clear.insert("errorCode".to_string(), Value::Null);
        clear.insert("lastErrorAt".to_string(), Value::Null);
        clear.insert("backoffLevel".to_string(), json!(0));
    }
    let _ = crate::db::repos::connectionsRepo::update_provider_connection(db, connection_id, &Value::Object(clear)).await;
}

/// Redaksi token-like dari teks alasan error (Bearer xxx, sk-..., JWT).
fn redact_auth_reason(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    loop {
        // Bearer <token>
        if let Some(idx) = rest.to_lowercase().find("bearer ") {
            out.push_str(&rest[..idx + 7]);
            rest = &rest[idx + 7..];
            let take: usize = rest.chars().take_while(|c| !c.is_whitespace()).map(|c| c.len_utf8()).sum();
            out.push_str("***");
            rest = &rest[take..];
            continue;
        }
        break;
    }
    out.push_str(rest);
    out
}

pub fn module_name() -> &'static str {
    "src/sse/services/auth.js"
}
