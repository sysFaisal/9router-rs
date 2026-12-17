//! Port dari 9router `src/sse/handlers/embeddings.js` (`handleEmbeddings`).
//! JS name mapping: handleEmbeddings -> handle_embeddings,
//! exactEmbeddingUsage -> exact_embedding_usage.
//!
//! Handler axum: `(State, headers, raw body bytes) -> Response`, inti
//! `handle_embeddings_with_db(db, headers, raw_body, endpoint)` pola `chat.rs`.
//!
//! ponytail: `markAccountUnavailable`/`clearAccountError` pindah ke
//! `keyAccess.rs`? Tidak — di sini mereka adalah seam lokal di handler ini
//! (auth.rs milik owner lain, lihat header `src/sse/services/keyAccess.rs`
//! untuk diskusi). Sebaliknya: `mark_account_unavailable`/`clear_account_error`
//! diport 1:1 di `keyAccess.rs`? — lihat catatan di file tersebut. Handler
//! ini memanggil seam lokal [`mark_account_unavailable`] /
//! [`clear_account_error`] yang bekerja di atas `connectionsRepo` persis
//! seperti `auth.js` asal.
//!
//! ponytail #2: cabang rate-limited membaca objek `allRateLimited` nyata
//! dari `get_provider_credentials` (auth.rs sudah port penuh).

#![allow(dead_code)]

use anyhow::Result;
use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

use crate::db::driver::DbPool;
use crate::db::repos::{connectionsRepo, settingsRepo, usageRepo};
use crate::open_sse_config_error_config::MAX_RATE_LIMIT_COOLDOWN_MS;
use crate::open_sse_handlers_embeddings_core::{
    handle_embeddings_core, HandleEmbeddingsParams, TracingEmbeddingsLogger,
};
use crate::open_sse_services_account_fallback::{
    build_model_lock_update, check_fallback_error,
};
use crate::open_sse_utils_error::{error_response, unavailable_response};
// ponytail: chat.rs `error_response` privat; helper gaya asal di bawah.
use crate::sse_services::auth::{extract_api_key, get_provider_credentials, is_valid_api_key, mask_key, resolve_provider_id};
use crate::sse_services::key_access::{
    enforce_key_access_resolved, get_key_access_context,
};
use crate::sse_services::model::get_model_info;
use crate::sse_services::token_refresh::{check_and_refresh_token, update_provider_credentials};

fn error_response_axum(status: u16, message: &str) -> Response {
    let err = error_response(status, Some(message), None);
    (
        StatusCode::from_u16(err.status).unwrap_or(StatusCode::BAD_GATEWAY),
        err.headers.iter().find(|(k, _)| k == "Content-Type").map(|_| ()),
        Json(err.body),
    )
        .into_response()
}

fn unavailable_axum(status: u16, message: &str, retry_after: &str, retry_after_human: &str) -> Response {
    let u = unavailable_response(status, message, retry_after, retry_after_human, None);
    let mut resp = (
        StatusCode::from_u16(u.status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
        Json(u.body),
    )
        .into_response();
    for (k, v) in &u.headers {
        if let (Ok(name), Ok(val)) = (
            axum::http::HeaderName::from_bytes(k.as_bytes()),
            axum::http::HeaderValue::from_str(v),
        ) {
            resp.headers_mut().insert(name, val);
        }
    }
    resp
}

/// Cabang `credentials.allRateLimited` persis embeddings.js asal:
/// `status = lastStatus || Number(credentials.lastErrorCode) || 503`.
fn all_rate_limited_response(
    credentials: &Value,
    last_error: &Option<String>,
    last_status: Option<u16>,
    provider: &str,
    model: &str,
) -> Response {
    let limited = |k: &str| credentials.get(k).filter(|v| !v.is_null()).cloned();
    let msg = last_error
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| limited("lastError").and_then(|v| v.as_str().map(str::to_string)))
        .unwrap_or_else(|| "Unavailable".to_string());
    let status = last_status
        .filter(|s| *s != 0)
        .or_else(|| limited("lastErrorCode").and_then(|v| v.as_u64()).and_then(|n| u16::try_from(n).ok()).filter(|s| *s != 0))
        .unwrap_or(503);
    let ra = limited("retryAfter").and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    let ra_h = limited("retryAfterHuman").and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    tracing::warn!("[EMBEDDINGS] [{provider}/{model}] {msg} ({ra_h})");
    unavailable_axum(status, &format!("[{provider}/{model}] {msg}"), &ra, &ra_h)
}

/// `exactEmbeddingUsage(raw)` asal: hanya usage non-estimated yang valid.
pub fn exact_embedding_usage(raw: Option<&Value>) -> Option<Value> {
    let raw = raw?;
    if !raw.is_object() || raw.get("estimated").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let get_i64 = |keys: &[&str]| -> Option<i64> {
        for k in keys {
            if let Some(v) = raw.get(*k) {
                if let Some(i) = v.as_i64() {
                    // JS Number.isSafeInteger: as_i64 serde sudah int; f64 di luar
                    // rentang aman ditolak oleh as_i64 untuk nilai non-int.
                    return Some(i);
                }
                if let Some(f) = v.as_f64() {
                    if f.fract() == 0.0 && f.abs() <= 9_007_199_254_740_991.0 {
                        return Some(f as i64);
                    }
                }
                return None;
            }
        }
        None
    };
    let prompt = get_i64(&["prompt_tokens", "input_tokens"])?;
    let completion = get_i64(&["completion_tokens", "output_tokens"]).unwrap_or(0);
    let total = raw.get("total_tokens").and_then(Value::as_i64).or_else(|| {
        raw.get("total_tokens").and_then(Value::as_f64).filter(|f| f.fract() == 0.0).map(|f| f as i64)
    })?;
    if prompt <= 0 || completion != 0 || total != prompt {
        return None;
    }
    Some(json!({
        "prompt_tokens": prompt,
        "completion_tokens": 0,
        "total_tokens": total,
    }))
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

/// `markAccountUnavailable(...)` asal (seam lokal; auth.rs di luar scope).
/// Mengembalikan `shouldFallback`.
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
    let connections = match connectionsRepo::get_provider_connections(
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
    let reason: String = error_text.chars().take(200).collect();
    let lock_update = build_model_lock_update(if github_reset.is_some() { None } else { model }, cooldown_ms);
    let mut update = serde_json::Map::new();
    for (k, v) in lock_update {
        update.insert(k, v);
    }
    update.insert("testStatus".to_string(), Value::String("unavailable".to_string()));
    update.insert("lastError".to_string(), Value::String(reason.clone()));
    update.insert("errorCode".to_string(), json!(status));
    update.insert("lastErrorAt".to_string(), Value::String(now_iso()));
    update.insert("backoffLevel".to_string(), json!(new_backoff_level));
    let _ = connectionsRepo::update_provider_connection(db, connection_id, &Value::Object(update)).await;
    if provider.is_some() && status != 0 && !reason.is_empty() {
        eprintln!("❌ {} [{}]: {}", provider.unwrap_or(""), status, reason);
    }
    true
}

/// `clearAccountError(connectionId, currentConnection, model)` asal (seam lokal).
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
    let mut clear = serde_json::Map::new();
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
    let _ = connectionsRepo::update_provider_connection(db, connection_id, &Value::Object(clear)).await;
}

/// Axum handler route embeddings (koordinator daftarkan di proxy router).
pub async fn handle_embeddings(
    State(state): State<crate::AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    handle_embeddings_with_db(&state.db, &headers, &body, "/v1/embeddings").await
}

/// Inti `handleEmbeddings(request)` asal.
pub async fn handle_embeddings_with_db(
    db: &DbPool,
    headers: &HeaderMap,
    raw_body: &[u8],
    endpoint: &str,
) -> Response {
    let body: Value = match serde_json::from_slice::<Value>(raw_body) {
        Ok(v) if v.is_object() => v,
        _ => {
            tracing::warn!("[EMBEDDINGS] Invalid JSON body");
            return error_response_axum(400, "Invalid JSON body");
        }
    };
    let model_str = body.get("model").and_then(Value::as_str).unwrap_or("").to_string();
    tracing::info!("[EMBEDDINGS] POST {} | {}", endpoint, model_str);

    let api_key = extract_api_key(headers);
    match &api_key {
        Some(k) => tracing::debug!("[AUTH] API Key: {}", mask_key(k)),
        None => tracing::debug!("[AUTH] No API key provided (local mode)"),
    }

    let settings = match settingsRepo::get_settings(db).await {
        Ok(s) => s,
        Err(e) => {
            tracing::error!("[EMBEDDINGS] getSettings failed: {e}");
            return error_response_axum(500, "Internal Server Error");
        }
    };
    let require_key = settings.get("requireApiKey").and_then(Value::as_bool) == Some(true)
        && !crate::stub_dashboardGuard::session_same_origin(&headers);
    if require_key {
        let Some(key) = &api_key else {
            tracing::warn!("[AUTH] Missing API key (requireApiKey=true)");
            return error_response_axum(401, "Missing API key");
        };
        match is_valid_api_key(db, key).await {
            Ok(true) => {}
            Ok(false) => {
                tracing::warn!("[AUTH] Invalid API key (requireApiKey=true)");
                return error_response_axum(401, "Invalid API key");
            }
            Err(e) => {
                tracing::error!("[EMBEDDINGS] validateApiKey failed: {e}");
                return error_response_axum(500, "Internal Server Error");
            }
        }
    }

    if model_str.is_empty() {
        tracing::warn!("[EMBEDDINGS] Missing model");
        return error_response_axum(400, "Missing model");
    }
    if body.get("input").map(|v| v.is_null()).unwrap_or(true) {
        tracing::warn!("[EMBEDDINGS] Missing input");
        return error_response_axum(400, "Missing required field: input");
    }

    let info = match get_model_info(db, &model_str).await {
        Ok(i) => i,
        Err(e) => {
            tracing::error!("[EMBEDDINGS] getModelInfo failed: {e}");
            return error_response_axum(500, "Internal Server Error");
        }
    };
    let (Some(provider), Some(model)) = (info.provider.clone(), info.model.clone()) else {
        tracing::warn!("[EMBEDDINGS] Invalid model format");
        return error_response_axum(400, "Invalid model format");
    };

    let mut key_ctx = match get_key_access_context(db, headers, None).await {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("[EMBEDDINGS] getKeyAccessContext failed: {e}");
            return error_response_axum(500, "Internal Server Error");
        }
    };
    match enforce_key_access_resolved(db, key_ctx.as_mut(), &model_str, Some(&provider), Some(&model)).await {
        Ok(Some(denied)) => return denied.to_axum(),
        Ok(None) => {}
        Err(e) => {
            tracing::error!("[EMBEDDINGS] enforceKeyAccessResolved failed: {e}");
            return error_response_axum(500, "Internal Server Error");
        }
    }

    if model_str != format!("{provider}/{model}") {
        tracing::info!("[ROUTING] {} → {provider}/{model}", model_str);
    } else {
        tracing::info!("[ROUTING] Provider: {provider}, Model: {model}");
    }

    let mut exclude_ids: Vec<String> = Vec::new();
    let mut last_error: Option<String> = None;
    let mut last_status: Option<u16> = None;

    loop {
        let credentials = match get_provider_credentials(db, &provider, &exclude_ids, Some(&model), None).await {
            Ok(c) => c,
            Err(e) => {
                tracing::error!("[EMBEDDINGS] getProviderCredentials failed: {e}");
                return error_response_axum(500, "Internal Server Error");
            }
        };
        if let Some(c) = &credentials {
            if c.get("allRateLimited").and_then(Value::as_bool) == Some(true) {
                return all_rate_limited_response(c, &last_error, last_status, &provider, &model);
            }
        }
        let Some(credentials) = credentials else {
            if exclude_ids.is_empty() {
                tracing::error!("[AUTH] No credentials for provider: {provider}");
                return error_response_axum(400, &format!("No credentials for provider: {provider}"));
            }
            tracing::warn!("[EMBEDDINGS] No more accounts available");
            return error_response_axum(last_status.unwrap_or(503), last_error.as_deref().unwrap_or("All accounts unavailable"));
        };

        let conn_id = credentials.get("connectionId").and_then(Value::as_str).unwrap_or("").to_string();
        let conn_name = credentials.get("connectionName").and_then(Value::as_str).unwrap_or("").to_string();
        tracing::info!("\x1b[32mUsing {provider} account: {conn_name}\x1b[0m");

        let refreshed = check_and_refresh_token(db, &provider, &credentials, false).await;

        let mut core_body = body.clone();
        if let Some(obj) = core_body.as_object_mut() {
            obj.insert("model".to_string(), Value::String(format!("{provider}/{model}")));
        }
        let logger = TracingEmbeddingsLogger;
        let on_refreshed_psd: Value = credentials.get("providerSpecificData").cloned().unwrap_or(Value::Null);
        let db_for_cb = db.clone();
        let conn_id_cb = conn_id.clone();
        let on_credentials_refreshed = move |new_creds: &Value| {
            let mut merged = new_creds.as_object().cloned().unwrap_or_default();
            merged.insert("existingProviderSpecificData".to_string(), on_refreshed_psd.clone());
            merged.insert("testStatus".to_string(), Value::String("active".to_string()));
            let db2 = db_for_cb.clone();
            let id2 = conn_id_cb.clone();
            tokio::spawn(async move {
                let _ = update_provider_credentials(&db2, &id2, &Value::Object(merged)).await;
            });
        };
        let db_for_success = db.clone();
        let conn_id_success = conn_id.clone();
        let credentials_for_success = credentials.clone();
        let model_success = model.clone();
        let on_request_success = move || {
            let db3 = db_for_success.clone();
            let id3 = conn_id_success.clone();
            let creds3 = credentials_for_success.clone();
            let m3 = model_success.clone();
            tokio::spawn(async move {
                clear_account_error(&db3, &id3, &creds3, Some(&m3)).await;
            });
        };

        let mut params = HandleEmbeddingsParams::new(core_body, provider.clone(), model.clone(), refreshed, &logger);
        params.on_credentials_refreshed = Some(&on_credentials_refreshed);
        params.on_request_success = Some(&on_request_success);
        let result = handle_embeddings_core(params).await;

        match result {
            Ok(result) if result.success => {
                if let Some(usage) = exact_embedding_usage(result.usage.as_ref()) {
                    let entry = json!({
                        "provider": provider,
                        "model": model,
                        "connectionId": conn_id,
                        "apiKey": api_key,
                        "endpoint": endpoint,
                        "tokens": usage,
                        "status": "success",
                    });
                    let db_usage = db.clone();
                    tokio::spawn(async move {
                        let _ = usageRepo::save_request_usage(&db_usage, &entry, &json!({})).await;
                    });
                }
                let mut resp = (StatusCode::from_u16(result.response.status).unwrap_or(StatusCode::OK), result.response.body).into_response();
                for (k, v) in &result.response.headers {
                    if let (Ok(name), Ok(val)) = (axum::http::HeaderName::from_bytes(k.as_bytes()), axum::http::HeaderValue::from_str(v)) {
                        resp.headers_mut().insert(name, val);
                    }
                }
                return resp;
            }
            Ok(result) => {
                let status = result.response.status;
                let error_text = result.response.body.clone();
                let should_fallback = mark_account_unavailable(db, &conn_id, status, &error_text, Some(&provider), Some(&model), None).await;
                if should_fallback {
                    tracing::warn!("[AUTH] Account {conn_name} unavailable ({status}), trying fallback");
                    exclude_ids.push(conn_id);
                    last_error = Some(error_text);
                    last_status = Some(status);
                    continue;
                }
                let mut resp = (StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY), result.response.body).into_response();
                for (k, v) in &result.response.headers {
                    if let (Ok(name), Ok(val)) = (axum::http::HeaderName::from_bytes(k.as_bytes()), axum::http::HeaderValue::from_str(v)) {
                        resp.headers_mut().insert(name, val);
                    }
                }
                return resp;
            }
            Err(e) => {
                let status = e.status;
                let error_text = e.error.clone();
                let should_fallback = mark_account_unavailable(db, &conn_id, status, &error_text, Some(&provider), Some(&model), e.resets_at_ms).await;
                if should_fallback {
                    tracing::warn!("[AUTH] Account {conn_name} unavailable ({status}), trying fallback");
                    exclude_ids.push(conn_id);
                    last_error = Some(error_text);
                    last_status = Some(status);
                    continue;
                }
                return error_response_axum(status, &error_text);
            }
        }
    }
}

/// Retry-after dari lock terdekat — seam legacy untuk handler yang belum
/// membaca objek `allRateLimited` langsung. Handler yang sudah bermigrasi
/// memakai field `retryAfter`/`retryAfterHuman` dari auth.rs.
pub async fn credentials_retry_after_pub(db: &DbPool, provider: &str) -> (String, String) {
    credentials_retry_after(db, provider).await
}

async fn credentials_retry_after(db: &DbPool, provider: &str) -> (String, String) {
    let pid = resolve_provider_id(provider);
    let Ok(conns) = connectionsRepo::get_provider_connections(db, &json!({ "provider": pid, "isActive": true })).await else {
        return (String::new(), String::new());
    };
    let mut earliest: Option<(i64, String)> = None;
    for conn in &conns {
        if let Some(obj) = conn.as_object() {
            for (k, v) in obj {
                if k.starts_with("modelLock_") {
                    if let Some(s) = v.as_str() {
                        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
                            let ms = dt.timestamp_millis();
                            if earliest.as_ref().map(|(e, _)| ms < *e).unwrap_or(true) {
                                earliest = Some((ms, s.to_string()));
                            }
                        }
                    }
                }
            }
        }
    }
    match earliest {
        Some((ms, iso)) => {
            let secs = ((ms - chrono::Utc::now().timestamp_millis()) / 1000).max(0);
            (iso, format!("retry after {secs}s"))
        }
        None => (String::new(), String::new()),
    }
}

pub fn module_name() -> &'static str {
    "src/sse/handlers/embeddings.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_usage_rules() {
        assert!(exact_embedding_usage(Some(&json!({"prompt_tokens":10,"completion_tokens":0,"total_tokens":10}))).is_some());
        assert!(exact_embedding_usage(Some(&json!({"prompt_tokens":10,"completion_tokens":1,"total_tokens":11}))).is_none());
        assert!(exact_embedding_usage(Some(&json!({"prompt_tokens":10,"total_tokens":10,"estimated":true}))).is_none());
        assert!(exact_embedding_usage(None).is_none());
    }
}
