//! Port dari `src/sse/handlers/fetch.js` (`handleFetch`).
//! SECURITY: SSRF guard `assertPublicUrlResolved` di JS (DNS resolve + literal)
//! adalah stub `stub_shared_utils_ssrfGuard` di tree Rust. Seam lokal
//! [`assert_public_url_resolved`] memakai `assert_public_url` layer-1 dari
//! search/callers (fail-closed literal internal) dan menolak semua host bila
//! DNS tidak tersedia — jangan pernah longgarkan tanpa port penuh.
//! ponytail: `get_provider_credentials` Rust tidak mengembalikan
//! `allRateLimited`; cabang rate-limited memakai lastError terakhir.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;

use axum::{
    body::Bytes,
    extract::State,
    http::HeaderMap,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

use crate::db::driver::DbPool;
use crate::db::repos::{combosRepo, settingsRepo};
use crate::open_sse_handlers_fetch_index::{handle_fetch_core, FetchProviderConfig};
use crate::open_sse_services_lazy_runtime::ComboLog;
use crate::open_sse_services_combo::{
    get_combo_models_from_data, handle_combo_chat, ComboModelHandler, ComboResponse,
    HandleComboOptions,
};
use crate::open_sse_utils_error::create_error_result;
use crate::sse_handlers::embeddings::{
    clear_account_error, mark_account_unavailable,
};
use crate::sse_handlers::tts::raw_to_response;
use crate::sse_services::auth::{all_rate_limited_fields, extract_api_key, get_provider_credentials, is_valid_api_key, mask_key, resolve_provider_id};
use crate::sse_services::key_access::{enforce_key_access_provider, get_key_access_context};
use crate::sse_services::token_refresh::{check_and_refresh_token, update_provider_credentials};

pub fn module_name() -> &'static str {
    "src/sse/handlers/fetch.js"
}

/// Seam SSRF (lihat header modul): layer-1 literal + DNS `lookup_host`.
/// ponytail: redirect-layer guard adalah tanggung jawab `fetchPublic` penuh;
/// di sini redirect reqwest core mengikuti redirect — seam ini hanya lapisan
/// validasi URL awal yang fail-closed.
fn is_private_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            v4.is_private() || v4.is_loopback() || v4.is_link_local() || v4.is_unspecified() || v4.is_broadcast()
        }
        std::net::IpAddr::V6(v6) => v6.is_loopback() || v6.is_unspecified() || (v6.segments()[0] & 0xfe00) == 0xfc00 || (v6.segments()[0] & 0xffc0) == 0xfe80,
    }
}

pub async fn assert_public_url_resolved(raw_url: &str) -> Result<(), String> {
    crate::open_sse_handlers_search_callers::assert_public_url(raw_url)?;
    let parsed = url::Url::parse(raw_url).map_err(|_| "Invalid URL".to_string())?;
    let host: String = parsed.host_str().unwrap_or("").to_string();
    let port = parsed.port().unwrap_or(if parsed.scheme() == "https" { 443 } else { 80 });
    let parsed_host = host.clone();
    drop(parsed);
    let _ = parsed_host;
    if host.is_empty() {
        return Err("Blocked URL: internal host".to_string());
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        if is_private_ip(ip) {
            return Err("Blocked URL: internal host".to_string());
        }
        return Ok(());
    }
    use tokio::net::lookup_host;
    let host_for_lookup = host.clone();
    let resolution = lookup_host((host_for_lookup.as_str(), port)).await;
    match resolution {
        Ok(addrs) => {
            let addrs: Vec<std::net::SocketAddr> = addrs.collect();
            for a in &addrs {
                if is_private_ip(a.ip()) {
                    return Err("Blocked URL: internal host".to_string());
                }
            }
            Ok(())
        }
        Err(_) => Err("Blocked URL: cannot resolve host".to_string()),
    }
}

fn err_axum(status: u16, message: &str) -> Response {
    raw_to_response(status, &[("Content-Type".into(), "application/json".into())], serde_json::to_vec(&create_error_result(status, message, None, None).response.body).unwrap_or_default())
}

fn reg_str(def: &crate::registry::ProviderDef, key: &str) -> Option<String> {
    def.get(key).and_then(|v| v.as_str()).map(str::to_string)
}

fn fetch_config_from_def(provider_id: &str) -> Option<FetchProviderConfig> {
    let def = crate::registry::by_id(provider_id)?;
    let cfg = def.get("fetchConfig")?;
    let formats = cfg.get("formats").and_then(|v| v.as_arr()).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect::<Vec<_>>());
    let timeout_ms = cfg.get("timeoutMs").and_then(|v| v.as_f64()).map(|f| f as u64);
    let cost = cfg.get("costPerQuery").and_then(|v| match v {
        crate::registry::Value::Float(f) => Some(json!(*f)),
        crate::registry::Value::Int(i) => Some(json!(*i)),
        _ => None,
    });
    let base_url = cfg.get("baseUrl").and_then(|v| v.as_str()).map(str::to_string);
    Some(FetchProviderConfig { formats, timeout_ms, cost_per_query: cost, base_url })
}

struct FetchComboHandler { db: DbPool, api_key: Option<String>, settings: Value }
impl ComboModelHandler for FetchComboHandler {
    fn handle_single_model(&self, body: &Value, model_str: &str, _f: bool) -> Pin<Box<dyn Future<Output = Result<ComboResponse, String>> + Send + 'static>> {
        let db = self.db.clone(); let body = body.clone(); let m = model_str.to_string();
        let ak = self.api_key.clone(); let settings = self.settings.clone();
        Box::pin(async move {
            let resp = tokio::task::spawn_blocking({ let db2 = db.clone(); let body2 = body.clone(); let m2 = m.clone(); let ak = ak.clone(); let settings = settings.clone(); move || { let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("rt"); rt.block_on(async move { handle_single_provider_fetch(&db2, &body2, &m2, ak.as_deref(), &settings).await }) } }).await.unwrap_or_else(|_| err_axum(500, "Internal Server Error"));
            let status = resp.status().as_u16();
            let bytes = axum::body::to_bytes(resp.into_body(), crate::open_sse_config_runtime_config::MAX_BUFFER_BODY_BYTES).await.map_err(|e| { tracing::error!("[FETCH] upstream response body unreadable or over limit: {e}"); format!("Upstream response unreadable: {e}") })?;
            let parsed: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            Ok(ComboResponse { status, status_text: String::new(), headers: vec![], body: Some(parsed), sse_chunks: None, live_stream: None })
        })
    }
}

async fn handle_single_provider_fetch(db: &DbPool, body: &Value, provider_input: &str, _api_key: Option<&str>, _settings: &Value) -> Response {
    let target_url = body.get("url").and_then(Value::as_str).unwrap_or("").to_string();
    let format = body.get("format").and_then(Value::as_str).map(|s| s.to_string());
    let max_characters = body.get("max_characters").and_then(Value::as_i64);
    let provider_id = resolve_provider_id(provider_input);
    let Some(def) = crate::registry::by_id(&provider_id) else {
        tracing::warn!("[FETCH] Unknown provider {provider_input}");
        return err_axum(400, &format!("Unknown provider: {provider_input}"));
    };
    let Some(provider_config) = fetch_config_from_def(&provider_id) else {
        tracing::warn!("[FETCH] Provider {provider_id} does not support web fetch");
        return err_axum(400, &format!("Provider {provider_id} does not support web fetch"));
    };
    let resolved_id = def.id.to_string();
    if provider_input != provider_id { tracing::info!("[ROUTING] {provider_input} → {provider_id}"); } else { tracing::info!("[ROUTING] Provider: {provider_id}"); }
    if def.get("noAuth").and_then(|v| v.as_bool()) == Some(true) {
        let result = handle_fetch_core(Some(&target_url), format.as_deref(), max_characters, Some(&resolved_id), Some(&provider_config), &Value::Null).await;
        if result.success {
            let data = result.data.unwrap_or(Value::Null);
            let mut resp = (axum::http::StatusCode::OK, Json(data)).into_response();
            resp.headers_mut().insert("access-control-allow-origin", axum::http::HeaderValue::from_static("*"));
            return resp;
        }
        return err_axum(result.status.unwrap_or(502), result.error.as_deref().unwrap_or("Fetch failed"));
    }
    let fetch_lock_key = format!("webfetch:{provider_id}");
    let mut exclude: Vec<String> = Vec::new();
    let mut exclude_set: HashSet<String> = HashSet::new();
    let mut last_error: Option<String> = None;
    let mut last_status: Option<u16> = None;
    loop {
        let credentials = match get_provider_credentials(db, &provider_id, &exclude, Some(&fetch_lock_key), None).await { Ok(c) => c, Err(_) => return err_axum(500, "Internal Server Error") };
        if let Some(c) = &credentials {
            if let Some((status, message, ra, ra_h)) = all_rate_limited_fields(c, &last_error, last_status, &format!("[{provider_id}]")) {
                let u = crate::open_sse_utils_error::unavailable_response(status, &message, &ra, &ra_h, None);
                let mut resp = (axum::http::StatusCode::from_u16(u.status).unwrap_or(axum::http::StatusCode::SERVICE_UNAVAILABLE), Json(u.body)).into_response();
                for (k, v) in &u.headers { if let (Ok(n), Ok(vv)) = (axum::http::HeaderName::from_bytes(k.as_bytes()), axum::http::HeaderValue::from_str(v)) { resp.headers_mut().insert(n, vv); } }
                return resp;
            }
        }
        let Some(credentials) = credentials else {
            if exclude_set.is_empty() { return err_axum(400, &format!("No credentials for provider: {provider_id}")); }
            return err_axum(last_status.unwrap_or(503), last_error.as_deref().unwrap_or("All accounts unavailable"));
        };
        let conn_id = credentials.get("connectionId").and_then(Value::as_str).unwrap_or("").to_string();
        let conn_name = credentials.get("connectionName").and_then(Value::as_str).unwrap_or("").to_string();
        tracing::info!("Using {provider_id} account: {conn_name}");
        let refreshed = check_and_refresh_token(db, &provider_id, &credentials, false).await;
        let mut cred_for_core = refreshed.clone();
        // onCredentialsRefreshed seam: core fetch tidak mengekspos callback;
        // kredensial berubah di-place dari fetch core dibaca setelah panggilan.
        let before_access = cred_for_core.get("accessToken").cloned();
        let result = handle_fetch_core(Some(&target_url), format.as_deref(), max_characters, Some(&resolved_id), Some(&provider_config), &cred_for_core).await;
        if cred_for_core.get("accessToken") != before_access.as_ref() {
            let mut payload = serde_json::Map::new();
            for k in ["accessToken", "refreshToken", "providerSpecificData"] { if let Some(v) = cred_for_core.get(k) { payload.insert(k.to_string(), v.clone()); } }
            payload.insert("testStatus".to_string(), Value::String("active".to_string()));
            let _ = update_provider_credentials(db, &conn_id, &Value::Object(payload)).await;
        }
        if result.success {
            clear_account_error(db, &conn_id, &credentials, Some(&fetch_lock_key)).await;
            let data = result.data.unwrap_or(Value::Null);
            let mut resp = (axum::http::StatusCode::OK, Json(data)).into_response();
            resp.headers_mut().insert("access-control-allow-origin", axum::http::HeaderValue::from_static("*"));
            return resp;
        }
        let status = result.status.unwrap_or(502);
        let error_text = result.error.clone().unwrap_or_else(|| "Fetch failed".to_string());
        if mark_account_unavailable(db, &conn_id, status, &error_text, Some(&provider_id), Some(&fetch_lock_key), None).await {
            if exclude_set.insert(conn_id.clone()) { exclude.push(conn_id); }
            last_error = Some(error_text); last_status = Some(status);
            continue;
        }
        return err_axum(status, &error_text);
    }
}

pub async fn handle_fetch_with_db(db: &DbPool, headers: &HeaderMap, raw_body: &[u8], endpoint: &str) -> Response {
    let body: Value = match serde_json::from_slice::<Value>(raw_body) { Ok(v) if v.is_object() => v, _ => { tracing::warn!("[FETCH] Invalid JSON body"); return err_axum(400, "Invalid JSON body"); } };
    let provider_input = body.get("provider").and_then(Value::as_str).filter(|s| !s.is_empty()).or_else(|| body.get("model").and_then(Value::as_str).filter(|s| !s.is_empty())).unwrap_or("").to_string();
    let target_url = body.get("url").and_then(Value::as_str).unwrap_or("").to_string();
    tracing::info!("[FETCH] POST {endpoint} | {provider_input}");
    let api_key = extract_api_key(headers);
    match &api_key { Some(k) => tracing::debug!("[AUTH] API Key: {}", mask_key(k)), None => tracing::debug!("[AUTH] No API key provided (local mode)") }
    let settings = match settingsRepo::get_settings(db).await { Ok(s) => s, Err(_) => return err_axum(500, "Internal Server Error") };
    if settings.get("requireApiKey").and_then(Value::as_bool) == Some(true) {
        let Some(k) = &api_key else { return err_axum(401, "Missing API key") };
        match is_valid_api_key(db, k).await { Ok(true) => {}, Ok(false) => return err_axum(401, "Invalid API key"), Err(_) => return err_axum(500, "Internal Server Error") }
    }
    if provider_input.is_empty() || body.get("provider").and_then(Value::as_str).is_none() && body.get("model").and_then(Value::as_str).is_none() {
        // JS: !providerInput || typeof !== "string" — nilai kosong/falsy ditolak.
        if provider_input.is_empty() { tracing::warn!("[FETCH] Missing provider/model"); return err_axum(400, "Missing required field: provider (or model)"); }
    }
    if target_url.is_empty() || body.get("url").and_then(Value::as_str).is_none() {
        tracing::warn!("[FETCH] Missing url");
        return err_axum(400, "Missing required field: url");
    }
    if url::Url::parse(&target_url).is_err() { tracing::warn!("[FETCH] Invalid URL"); return err_axum(400, "Invalid URL format"); }
    if let Err(e) = assert_public_url_resolved(&target_url).await {
        tracing::warn!("[FETCH] Blocked URL");
        return err_axum(400, &e);
    }
    let combos = match combosRepo::get_combos(db).await { Ok(c) => c, Err(_) => return err_axum(500, "Internal Server Error") };
    let combos_value = Value::Array(combos);
    let combo_models = get_combo_models_from_data(&provider_input, &combos_value);
    let mut key_ctx = match get_key_access_context(db, headers, None).await { Ok(c) => c, Err(_) => return err_axum(500, "Internal Server Error") };
    match enforce_key_access_provider(db, key_ctx.as_mut(), &provider_input, combo_models.as_deref()).await { Ok(Some(d)) => return d.to_axum(), Ok(None) => {}, Err(_) => return err_axum(500, "Internal Server Error") }
    if let Some(combo_models) = combo_models {
        let strategies = settings.get("comboStrategies").cloned().unwrap_or(json!({}));
        let strategy = strategies.get(&provider_input).and_then(|s| s.get("fallbackStrategy")).and_then(Value::as_str).map(str::to_string).or_else(|| settings.get("comboStrategy").and_then(Value::as_str).map(str::to_string)).unwrap_or_else(|| "fallback".to_string());
        let sticky = settings.get("comboStickyRoundRobinLimit").cloned();
        tracing::info!("[FETCH] Combo \"{provider_input}\" with {} providers (strategy: {strategy})", combo_models.len());
        let handler = FetchComboHandler { db: db.clone(), api_key: api_key.clone(), settings: settings.clone() };
        let options = HandleComboOptions { combo_name: Some(provider_input.clone()), combo_strategy: Some(strategy), combo_sticky_limit: sticky.unwrap_or(json!(1)), ..Default::default() };
        let mut log = ComboLog::noop();
        let result = handle_combo_chat(&body, &combo_models, &handler, &mut log, &options, None).await;
        if let Some(b) = result.body {
            let mut resp = (axum::http::StatusCode::from_u16(result.status).unwrap_or(axum::http::StatusCode::BAD_GATEWAY), Json(b)).into_response();
            for (k, v) in &result.headers { if let (Ok(n), Ok(vv)) = (axum::http::HeaderName::from_bytes(k.as_bytes()), axum::http::HeaderValue::from_str(v)) { resp.headers_mut().insert(n, vv); } }
            return resp;
        }
        if let Some(chunks) = result.sse_chunks { return raw_to_response(result.status, &result.headers, chunks.into_iter().flatten().collect()); }
        return err_axum(if result.status == 0 { 502 } else { result.status }, "Fetch failed");
    }
    handle_single_provider_fetch(db, &body, &provider_input, api_key.as_deref(), &settings).await
}

pub async fn handle_fetch(State(state): State<crate::AppState>, headers: HeaderMap, body: Bytes) -> Response {
    handle_fetch_with_db(&state.db, &headers, &body, "/v1/fetch").await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ssrf_blocks_localhost_literal() {
        // assert_public_url_resolved async (DNS) — cek helper privat di sini.
        assert!(is_private_ip("127.0.0.1".parse().unwrap()));
        assert!(is_private_ip("10.0.0.1".parse().unwrap()));
        assert!(!is_private_ip("8.8.8.8".parse().unwrap()));
    }
}
