//! Port dari 9router `src/app/api/usage/[connectionId]/route.js`
//! (`GET /api/usage/{connectionId}` + `refreshAndUpdateCredentials`).
//!
//! ponytail: JS asal memakai `getExecutor(provider).needsRefresh/refreshCredentials`.
//! Di Rust, seam yang sudah terport adalah
//! `crate::sse_services::token_refresh::{should_refresh_credentials,
//! refresh_token_by_provider}` + `merge_refreshed_credentials` (dipakai
//! `check_and_refresh_token`, yang juga melakukan update DB + single-flight).
//! `refresh_and_update_credentials` di sini mengikuti kontrak JS asal
//! (re-read latest → needs check → refresh → unrecoverable? → update DB →
//! return {connection, refreshed}) memakai seam tersebut; proxyOptions JS
//! diteruskan sebagai JSON ke `get_usage_for_provider` (ProxyOptions::from_json).
//! `releaseRateLimitFromUsage` belum terport di Rust — di-port lokal di bawah
//! dari `src/sse/services/auth.js` memakai helper yang sudah ada
//! (`is_claude_usage_available`).

use axum::{
    extract::{Path as AxumPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

const AUTH_EXPIRED_PATTERNS: &[&str] = &["expired", "authentication", "unauthorized", "401", "re-authorize"];

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn is_auth_expired_message(usage: &Value) -> bool {
    let Some(msg) = str_field(usage, "message") else { return false };
    let msg = msg.to_lowercase();
    AUTH_EXPIRED_PATTERNS.iter().any(|p| msg.contains(p))
}

/// Registry filter `features.usageApikey` (asal: `USAGE_APIKEY_PROVIDERS`).
fn usage_apikey_providers() -> Vec<String> {
    crate::registry::all()
        .iter()
        .filter(|d| d.jget(&["features", "usageApikey"]).and_then(|v| v.as_bool()) == Some(true))
        .map(|d| d.id.to_string())
        .collect()
}

fn is_usage_apikey_provider(provider: &str) -> bool {
    usage_apikey_providers().iter().any(|p| p == provider)
}

/// proxyOptions asal dengan `strictProxy: false`.
pub async fn build_proxy_options(db: &crate::db::driver::DbPool, connection: &Value) -> Value {
    let psd = connection.get("providerSpecificData").cloned().unwrap_or(Value::Null);
    let cfg = crate::stub_lib_network_connectionProxy::resolve_connection_proxy_config(db, &psd).await;
    json!({
        "connectionProxyEnabled": cfg.get("connectionProxyEnabled").and_then(Value::as_bool) == Some(true),
        "connectionProxyUrl": cfg.get("connectionProxyUrl").and_then(Value::as_str).unwrap_or(""),
        "connectionNoProxy": cfg.get("connectionNoProxy").and_then(Value::as_str).unwrap_or(""),
        "vercelRelayUrl": cfg.get("vercelRelayUrl").and_then(Value::as_str).unwrap_or(""),
        "strictProxy": false,
    })
}

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn parse_ms(v: Option<&Value>) -> Option<i64> {
    v.and_then(|x| x.as_str())
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.timestamp_millis())
}

/// `refreshAndUpdateCredentials(connection, force, proxyOptions)` asal.
/// Mengembalikan `{ connection, refreshed }` sebagai Value, atau Err(message).
pub async fn refresh_and_update_credentials(
    db: &crate::db::driver::DbPool,
    mut connection: Value,
    force: bool,
    _proxy_options: &Value,
) -> Result<Value, String> {
    // Re-read latest tokens (refresh-token rotation).
    if let Some(id) = str_field(&connection, "id").map(str::to_string) {
        if !id.is_empty() {
            if let Ok(Some(latest)) =
                crate::db::repos::connectionsRepo::get_provider_connection_by_id(db, &id).await
            {
                connection = latest;
            }
        }
    }

    let provider = str_field(&connection, "provider").unwrap_or("").to_string();
    let psd = connection.get("providerSpecificData").cloned().unwrap_or(Value::Null);
    let credentials = json!({
        "accessToken": connection.get("accessToken").cloned().unwrap_or(Value::Null),
        "refreshToken": connection.get("refreshToken").cloned().unwrap_or(Value::Null),
        "idToken": connection.get("idToken").cloned().unwrap_or(Value::Null),
        "expiresAt": connection.get("expiresAt").cloned()
            .filter(|v| !v.is_null())
            .or_else(|| connection.get("tokenExpiresAt").cloned())
            .unwrap_or(Value::Null),
        "lastRefreshAt": connection.get("lastRefreshAt").cloned().unwrap_or(Value::Null),
        "connectionId": connection.get("id").cloned().unwrap_or(Value::Null),
        "providerSpecificData": psd,
        "copilotToken": psd.get("copilotToken").cloned().unwrap_or(Value::Null),
        "copilotTokenExpiresAt": psd.get("copilotTokenExpiresAt").cloned().unwrap_or(Value::Null),
    });

    let needs_refresh = force
        || crate::sse_services::token_refresh::should_refresh_credentials(&provider, Some(&credentials));
    if !needs_refresh {
        return Ok(json!({ "connection": connection, "refreshed": false }));
    }

    // ponytail: JS memanggil executor.refreshCredentials(credentials, console,
    // proxyOptions); seam Rust `refresh_token_by_provider` tidak menerima
    // proxyOptions secara eksplisit (global proxyFetch dipakai di bawahnya).
    let refresh_result = crate::sse_services::token_refresh::refresh_token_by_provider(&provider, &credentials).await;

    if crate::open_sse_services_oauth_credential_manager::is_unrecoverable_refresh_error(refresh_result.as_ref()) {
        return Err("Refresh token invalid or reused. Please re-authorize the connection.".to_string());
    }

    let Some(refresh_result) = refresh_result else {
        if str_field(&connection, "accessToken").is_some_and(|s| !s.is_empty()) {
            return Ok(json!({ "connection": connection, "refreshed": false }));
        }
        return Err("Failed to refresh credentials. Please re-authorize the connection.".to_string());
    };

    let mut update: Map<String, Value> = Map::new();
    update.insert("updatedAt".into(), Value::String(now_iso()));
    for key in ["accessToken", "refreshToken", "idToken", "lastRefreshAt"] {
        if let Some(v) = refresh_result.get(key).filter(|v| !v.is_null()) {
            update.insert(key.into(), v.clone());
        }
    }
    if let Some(expires_in) = refresh_result.get("expiresIn").and_then(Value::as_i64) {
        let at = chrono::Utc::now() + chrono::Duration::milliseconds(expires_in * 1000);
        update.insert("expiresAt".into(), Value::String(at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)));
        update.insert("expiresIn".into(), json!(expires_in));
    } else if let Some(v) = refresh_result.get("expiresAt").filter(|v| !v.is_null()) {
        update.insert("expiresAt".into(), v.clone());
    }

    let mut psd_updates: Map<String, Value> = refresh_result
        .get("providerSpecificData")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Some(v) = refresh_result.get("copilotToken").filter(|v| !v.is_null()) {
        psd_updates.insert("copilotToken".into(), v.clone());
    }
    if let Some(v) = refresh_result.get("copilotTokenExpiresAt").filter(|v| !v.is_null()) {
        psd_updates.insert("copilotTokenExpiresAt".into(), v.clone());
    }
    if !psd_updates.is_empty() {
        let mut base = psd.as_object().cloned().unwrap_or_default();
        for (k, v) in psd_updates {
            base.insert(k, v);
        }
        update.insert("providerSpecificData".into(), Value::Object(base));
    }

    let conn_id = str_field(&connection, "id").unwrap_or("").to_string();
    let _ = crate::db::repos::connectionsRepo::update_provider_connection(
        db,
        &conn_id,
        &Value::Object(update.clone()),
    )
    .await;

    let mut updated = connection.as_object().cloned().unwrap_or_default();
    for (k, v) in &update {
        updated.insert(k.clone(), v.clone());
    }
    if let Some(psd_v) = update.get("providerSpecificData") {
        updated.insert("providerSpecificData".into(), psd_v.clone());
    }

    Ok(json!({ "connection": Value::Object(updated), "refreshed": true }))
}

// ── releaseRateLimitFromUsage (port lokal dari src/sse/services/auth.js) ──

const MODEL_LOCK_PREFIX: &str = "modelLock_";
const MODEL_LOCK_ALL: &str = "modelLock___all";

fn get_window_remaining_percent(window: &Value) -> Option<f64> {
    if !window.is_object() || window.get("unlimited").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    if let Some(r) = window.get("remainingPercentage").and_then(Value::as_f64) {
        return Some(r);
    }
    let total = window.get("total").and_then(Value::as_f64)?;
    let used = window.get("used").and_then(Value::as_f64)?;
    if total > 0.0 {
        Some(((total - used) / total) * 100.0)
    } else {
        None
    }
}

fn has_quota_capacity(quotas: Option<&Value>) -> bool {
    let Some(q) = quotas else { return false };
    let Some(obj) = q.as_object() else { return false };
    let measured: Vec<f64> = obj.values().filter_map(get_window_remaining_percent).collect();
    !measured.is_empty() && measured.iter().all(|v| *v > 0.0)
}

fn is_lock_released_by_usage(provider: &str, usage: &Value, lock_key: &str) -> bool {
    if provider == "codex" {
        return usage.get("limitReached").and_then(Value::as_bool) == Some(false);
    }
    if provider == "claude" {
        let model = if lock_key == MODEL_LOCK_ALL {
            None
        } else {
            Some(lock_key.strip_prefix(MODEL_LOCK_PREFIX).unwrap_or(lock_key))
        };
        return crate::sse_services::claude_quota_recovery::is_claude_usage_available(Some(usage), model);
    }
    has_quota_capacity(usage.get("quotas"))
}

pub async fn release_rate_limit_from_usage(
    db: &crate::db::driver::DbPool,
    connection_id: &str,
    usage: &Value,
    read_started_at_ms: i64,
) -> bool {
    if usage.get("quotas").is_none() || usage.get("message").is_some_and(|m| !m.is_null()) {
        return false;
    }
    let conn = match crate::db::repos::connectionsRepo::get_provider_connection_by_id(db, connection_id).await {
        Ok(Some(c)) => c,
        _ => return false,
    };
    if conn.get("errorCode").and_then(Value::as_i64) != Some(429) {
        return false;
    }
    if parse_ms(conn.get("lastErrorAt")).is_some_and(|t| t > read_started_at_ms) {
        return false;
    }

    let provider = str_field(&conn, "provider").unwrap_or("").to_string();
    let now = chrono::Utc::now().timestamp_millis();
    let Some(obj) = conn.as_object() else { return false };
    let lock_keys: Vec<String> = obj
        .keys()
        .filter(|k| k.starts_with(MODEL_LOCK_PREFIX) && obj.get(*k).is_some_and(|v| !v.is_null()))
        .cloned()
        .collect();
    let active_locks: Vec<String> = lock_keys
        .iter()
        .filter(|k| parse_ms(obj.get(*k)).is_some_and(|t| t > now))
        .cloned()
        .collect();

    let released: Vec<String>;
    if !active_locks.is_empty() {
        released = active_locks
            .iter()
            .filter(|k| is_lock_released_by_usage(&provider, usage, k))
            .cloned()
            .collect();
        if released.is_empty() {
            return false;
        }
    } else {
        if !is_lock_released_by_usage(&provider, usage, MODEL_LOCK_ALL) {
            return false;
        }
        released = Vec::new();
    }

    let mut update = Map::new();
    for k in &lock_keys {
        if released.contains(k) || !active_locks.contains(k) {
            update.insert(k.clone(), Value::Null);
        }
    }
    if released.len() == active_locks.len() {
        update.insert("testStatus".into(), json!("active"));
        update.insert("lastError".into(), Value::Null);
        update.insert("errorCode".into(), Value::Null);
        update.insert("lastErrorAt".into(), Value::Null);
        update.insert("backoffLevel".into(), json!(0));
    }
    let _ = crate::db::repos::connectionsRepo::update_provider_connection(
        db,
        connection_id,
        &Value::Object(update),
    )
    .await;
    true
}

/// `handleConnectionUsage(db, connectionId, query)` — badan GET diekstrak
/// agar lokal non-Send dari cabang refresh tidak masuk future handler axum
/// (handler tetap Send; state tetap hidup selama delegasi sinkron).
async fn handle_connection_usage(
    db: &crate::db::driver::DbPool,
    connection_id: String,
    query: HashMap<String, String>,
) -> Response {
    get_inner(db, &connection_id, query).await
}

async fn get_inner(
    db: &crate::db::driver::DbPool,
    connection_id: &str,
    query: HashMap<String, String>,
) -> Response {
    let force_q = query.get("force").map(|s| s == "1").unwrap_or(false);

    let mut connection = match crate::db::repos::connectionsRepo::get_provider_connection_by_id(db, &connection_id).await {
        Ok(Some(c)) => c,
        _ => {
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "Connection not found" }))).into_response();
        }
    };

    let auth_type = str_field(&connection, "authType").unwrap_or("").to_string();
    let provider = str_field(&connection, "provider").unwrap_or("").to_string();
    let is_oauth = auth_type == "oauth";
    let is_apikey_auth = auth_type == "apikey" || auth_type == "api_key";
    let is_apikey_eligible = is_apikey_auth && is_usage_apikey_provider(&provider);
    let is_lease = crate::open_sse_services_minimax_code_lease::is_lease_connection(Some(&connection));

    if !is_oauth && !is_apikey_eligible && !is_lease {
        return Json(json!({ "message": "Usage not available for this connection" })).into_response();
    }

    let proxy_options = build_proxy_options(db, &connection).await;

    if is_oauth {
        match refresh_and_update_credentials(db, connection.clone(), false, &proxy_options).await {
            Ok(result) => {
                connection = result.get("connection").cloned().unwrap_or(connection);
            }
            Err(e) => {
                tracing::error!("[Usage API] Credential refresh failed: {e}");
                return (StatusCode::UNAUTHORIZED, Json(json!({ "error": format!("Credential refresh failed: {e}") }))).into_response();
            }
        }
    }

    let is_rate_limited = connection.get("errorCode").and_then(Value::as_i64) == Some(429);
    let read_force = force_q || is_rate_limited;
    let read_started_at = chrono::Utc::now().timestamp_millis();

    let mut usage = crate::open_sse_services_usage::get_usage_for_provider(&connection, Some(&proxy_options), read_force).await;

    if is_oauth && is_auth_expired_message(&usage) && str_field(&connection, "refreshToken").is_some_and(|s| !s.is_empty()) {
        match refresh_and_update_credentials(db, connection.clone(), true, &proxy_options).await {
            Ok(result) => {
                connection = result.get("connection").cloned().unwrap_or(connection);
                usage = crate::open_sse_services_usage::get_usage_for_provider(&connection, Some(&proxy_options), read_force).await;
            }
            Err(e) => {
                tracing::warn!("[Usage] {provider}: force refresh failed: {e}");
            }
        }
    }

    if is_rate_limited {
        let conn_id = str_field(&connection, "id").unwrap_or("").to_string();
        let _ = release_rate_limit_from_usage(db, &conn_id, &usage, read_started_at).await;
    }

    Json(usage).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_expired_patterns_match_js() {
        assert!(is_auth_expired_message(&json!({ "message": "Token expired" })));
        assert!(is_auth_expired_message(&json!({ "message": "401 Unauthorized" })));
        assert!(!is_auth_expired_message(&json!({ "message": "quota fine" })));
        assert!(!is_auth_expired_message(&json!({})));
    }

    #[test]
    fn quota_capacity_requires_measured_positive_windows() {
        assert!(has_quota_capacity(Some(&json!({ "a": { "remainingPercentage": 50.0 } }))));
        assert!(!has_quota_capacity(Some(&json!({ "a": { "remainingPercentage": 0.0 } }))));
        assert!(!has_quota_capacity(Some(&json!({ "a": { "unlimited": true } }))));
    }
}

/// `GET /api/usage/{connectionId}` (handler axum tipis Send).
pub async fn get(
    State(state): State<crate::AppState>,
    AxumPath(connection_id): AxumPath<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    handle_connection_usage(&state.db, connection_id, query).await
}
