//! Port dari `src/sse/handlers/search.js` (`handleSearch`).
//! ponytail: konversi registry -> `SearchProvider`/`SearchConfig` subset core;
//! `credentialFallback` dibaca dari registry; lock key `websearch:{providerId}`.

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
use crate::open_sse_handlers_search_chat_search::SearchViaChatConfig;
use crate::open_sse_handlers_search_index::{handle_search_core, SearchConfig, SearchProvider};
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
    "src/sse/handlers/search.js"
}

fn err_axum(status: u16, message: &str) -> Response {
    raw_to_response(status, &[("Content-Type".into(), "application/json".into())], serde_json::to_vec(&create_error_result(status, message, None, None).response.body).unwrap_or_default())
}

fn reg_search_config(provider_id: &str) -> Option<SearchConfig> {
    let def = crate::registry::by_id(provider_id)?;
    let cfg = def.get("searchConfig")?;
    let f64_of = |k: &str| cfg.get(k).and_then(|v| v.as_f64());
    let i64_of = |k: &str| cfg.get(k).and_then(|v| v.as_f64()).map(|f| f as i64);
    let search_types = cfg.get("searchTypes").and_then(|v| v.as_arr()).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let cost = cfg.get("costPerQuery").and_then(|v| match v { crate::registry::Value::Float(f) => Some(json!(*f)), crate::registry::Value::Int(i) => Some(json!(*i)), _ => None });
    Some(SearchConfig {
        auth_type: cfg.get("authType").and_then(|v| v.as_str()).map(str::to_string),
        timeout_ms: f64_of("timeoutMs").map(|f| f as u64),
        default_max_results: i64_of("defaultMaxResults"),
        max_max_results: i64_of("maxMaxResults"),
        search_types,
        cost_per_query: cost,
        credits_per_result: f64_of("creditsPerResult"),
        base_url: cfg.get("baseUrl").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        method: cfg.get("method").and_then(|v| v.as_str()).map(str::to_string),
        max_redirects: i64_of("maxRedirects").map(|n| n as u32),
    })
}

fn reg_search_provider(provider_id: &str) -> Option<SearchProvider> {
    let def = crate::registry::by_id(provider_id)?;
    let via = def.get("searchViaChat").map(|c| SearchViaChatConfig {
        default_model: c.get("defaultModel").and_then(|v| v.as_str()).map(str::to_string),
        endpoint: c.get("endpoint").and_then(|v| v.as_str()).unwrap_or("").to_string(),
    });
    Some(SearchProvider { id: def.id.to_string(), search_via_chat: via })
}

struct SearchComboHandler { db: DbPool }
impl ComboModelHandler for SearchComboHandler {
    fn handle_single_model(&self, body: &Value, model_str: &str, _f: bool) -> Pin<Box<dyn Future<Output = Result<ComboResponse, String>> + Send + 'static>> {
        let db = self.db.clone(); let body = body.clone(); let m = model_str.to_string();
        Box::pin(async move {
            let resp = tokio::task::spawn_blocking({ let db2 = db.clone(); let body2 = body.clone(); let m2 = m.clone(); move || { let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("rt"); rt.block_on(async move { handle_single_provider_search(&db2, &body2, &m2).await }) } }).await.unwrap_or_else(|_| err_axum(500, "Internal Server Error"));
            let status = resp.status().as_u16();
            let bytes = axum::body::to_bytes(resp.into_body(), crate::open_sse_config_runtime_config::MAX_BUFFER_BODY_BYTES).await.map_err(|e| { tracing::error!("[SEARCH] upstream response body unreadable or over limit: {e}"); format!("Upstream response unreadable: {e}") })?;
            let parsed: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            Ok(ComboResponse { status, status_text: String::new(), headers: vec![], body: Some(parsed), sse_chunks: None, live_stream: None })
        })
    }
}

fn search_result_response(result: &crate::open_sse_handlers_search_index::SearchCoreResult) -> Response {
    let body_val = if result.success {
        result.data.clone().unwrap_or_else(|| result.response_body.clone())
    } else {
        result.response_body.clone()
    };
    (axum::http::StatusCode::from_u16(result.status).unwrap_or(axum::http::StatusCode::BAD_GATEWAY), Json(body_val)).into_response()
}

async fn handle_single_provider_search(db: &DbPool, body: &Value, provider_input: &str) -> Response {
    let query_raw = body.get("query").and_then(Value::as_str).unwrap_or("").to_string();
    let provider_id = resolve_provider_id(provider_input);
    let Some(def) = crate::registry::by_id(&provider_id) else {
        tracing::warn!("[SEARCH] Unknown provider {provider_input}");
        return err_axum(400, &format!("Unknown provider: {provider_input}"));
    };
    let provider_config = reg_search_config(&provider_id);
    let supports = provider_config.is_some() || def.get("searchViaChat").is_some();
    if !supports {
        tracing::warn!("[SEARCH] Provider {provider_id} does not support web search");
        return err_axum(400, &format!("Provider {provider_id} does not support web search"));
    }
    if provider_input != provider_id { tracing::info!("[ROUTING] {provider_input} → {provider_id}"); } else { tracing::info!("[ROUTING] Provider: {provider_id}"); }
    let mut core_body = serde_json::Map::new();
    core_body.insert("query".to_string(), Value::String(query_raw.trim().to_string()));
    core_body.insert("provider".to_string(), Value::String(provider_id.clone()));
    for k in ["max_results", "search_type", "country", "language", "time_range", "offset", "domain_filter", "content_options", "provider_options"] {
        if let Some(v) = body.get(k) { core_body.insert(k.to_string(), v.clone()); }
    }
    let core_body = Value::Object(core_body);
    let provider_struct = reg_search_provider(&provider_id).unwrap();
    if def.get("noAuth").and_then(|v| v.as_bool()) == Some(true) {
        let result = handle_search_core(&core_body, &provider_struct, provider_config.as_ref(), &Value::Null).await;
        return search_result_response(&result);
    }
    let fallback_provider_id = def.get("credentialFallback").and_then(|v| v.as_str()).map(str::to_string);
    let search_lock_key = format!("websearch:{provider_id}");
    let mut exclude: Vec<String> = Vec::new();
    let mut exclude_set: HashSet<String> = HashSet::new();
    let mut last_error: Option<String> = None;
    let mut last_status: Option<u16> = None;
    loop {
        let mut credential_provider_id = provider_id.clone();
        let mut credentials = match get_provider_credentials(db, &provider_id, &exclude, Some(&search_lock_key), None).await { Ok(c) => c, Err(_) => return err_axum(500, "Internal Server Error") };
        if credentials.is_none() {
            if let Some(fb) = &fallback_provider_id {
                match get_provider_credentials(db, fb, &exclude, Some(&search_lock_key), None).await {
                    Ok(Some(c)) => { credential_provider_id = fb.clone(); credentials = Some(c); tracing::info!("{provider_id} reusing {fb} credentials"); }
                    Ok(None) => {}
                    Err(_) => return err_axum(500, "Internal Server Error"),
                }
            }
        }
        if let Some(c) = &credentials {
            // Upstream: objek allRateLimited truthy TIDAK memicu fallback provider.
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
        let before = cred_for_core.clone();
        let result = handle_search_core(&core_body, &provider_struct, provider_config.as_ref(), &cred_for_core).await;
        if cred_for_core != before {
            let mut payload = serde_json::Map::new();
            for k in ["accessToken", "refreshToken", "providerSpecificData"] { if let Some(v) = cred_for_core.get(k) { payload.insert(k.to_string(), v.clone()); } }
            payload.insert("testStatus".to_string(), Value::String("active".to_string()));
            let _ = update_provider_credentials(db, &conn_id, &Value::Object(payload)).await;
        }
        if result.success {
            clear_account_error(db, &conn_id, &credentials, Some(&search_lock_key)).await;
            return search_result_response(&result);
        }
        let status = if result.status == 0 { 502 } else { result.status };
        let error_text = result.error.clone().unwrap_or_else(|| "Search failed".to_string());
        if mark_account_unavailable(db, &conn_id, status, &error_text, Some(&credential_provider_id), Some(&search_lock_key), None).await {
            if exclude_set.insert(conn_id.clone()) { exclude.push(conn_id); }
            last_error = Some(error_text); last_status = Some(status);
            continue;
        }
        return search_result_response(&result);
    }
}

pub async fn handle_search_with_db(db: &DbPool, headers: &HeaderMap, raw_body: &[u8], endpoint: &str) -> Response {
    let body: Value = match serde_json::from_slice::<Value>(raw_body) { Ok(v) if v.is_object() => v, _ => { tracing::warn!("[SEARCH] Invalid JSON body"); return err_axum(400, "Invalid JSON body"); } };
    let provider_input = body.get("provider").and_then(Value::as_str).filter(|s| !s.is_empty()).or_else(|| body.get("model").and_then(Value::as_str).filter(|s| !s.is_empty())).unwrap_or("").to_string();
    let query = body.get("query").and_then(Value::as_str).unwrap_or("");
    tracing::info!("[SEARCH] POST {endpoint} | {provider_input}");
    let api_key = extract_api_key(headers);
    match &api_key { Some(k) => tracing::debug!("[AUTH] API Key: {}", mask_key(k)), None => tracing::debug!("[AUTH] No API key provided (local mode)") }
    let settings = match settingsRepo::get_settings(db).await { Ok(s) => s, Err(_) => return err_axum(500, "Internal Server Error") };
    if settings.get("requireApiKey").and_then(Value::as_bool) == Some(true) {
        let Some(k) = &api_key else { return err_axum(401, "Missing API key") };
        match is_valid_api_key(db, k).await { Ok(true) => {}, Ok(false) => return err_axum(401, "Invalid API key"), Err(_) => return err_axum(500, "Internal Server Error") }
    }
    if provider_input.is_empty() { tracing::warn!("[SEARCH] Missing provider/model"); return err_axum(400, "Missing required field: provider (or model)"); }
    if query.trim().is_empty() { tracing::warn!("[SEARCH] Missing query"); return err_axum(400, "Missing required field: query"); }
    let combos = match combosRepo::get_combos(db).await { Ok(c) => c, Err(_) => return err_axum(500, "Internal Server Error") };
    let combos_value = Value::Array(combos);
    let combo_models = get_combo_models_from_data(&provider_input, &combos_value);
    let mut key_ctx = match get_key_access_context(db, headers, None).await { Ok(c) => c, Err(_) => return err_axum(500, "Internal Server Error") };
    match enforce_key_access_provider(db, key_ctx.as_mut(), &provider_input, combo_models.as_deref()).await { Ok(Some(d)) => return d.to_axum(), Ok(None) => {}, Err(_) => return err_axum(500, "Internal Server Error") }
    if let Some(combo_models) = combo_models {
        let strategies = settings.get("comboStrategies").cloned().unwrap_or(json!({}));
        let strategy = strategies.get(&provider_input).and_then(|s| s.get("fallbackStrategy")).and_then(Value::as_str).map(str::to_string).or_else(|| settings.get("comboStrategy").and_then(Value::as_str).map(str::to_string)).unwrap_or_else(|| "fallback".to_string());
        let sticky = settings.get("comboStickyRoundRobinLimit").cloned();
        tracing::info!("[SEARCH] Combo \"{provider_input}\" with {} providers (strategy: {strategy})", combo_models.len());
        let handler = SearchComboHandler { db: db.clone() };
        let options = HandleComboOptions { combo_name: Some(provider_input.clone()), combo_strategy: Some(strategy), combo_sticky_limit: sticky.unwrap_or(json!(1)), ..Default::default() };
        let mut log = ComboLog::noop();
        let result = handle_combo_chat(&body, &combo_models, &handler, &mut log, &options, None).await;
        if let Some(b) = result.body {
            let mut resp = (axum::http::StatusCode::from_u16(result.status).unwrap_or(axum::http::StatusCode::BAD_GATEWAY), Json(b)).into_response();
            for (k, v) in &result.headers { if let (Ok(n), Ok(vv)) = (axum::http::HeaderName::from_bytes(k.as_bytes()), axum::http::HeaderValue::from_str(v)) { resp.headers_mut().insert(n, vv); } }
            return resp;
        }
        if let Some(chunks) = result.sse_chunks { return raw_to_response(result.status, &result.headers, chunks.into_iter().flatten().collect()); }
        return err_axum(if result.status == 0 { 502 } else { result.status }, "Search failed");
    }
    handle_single_provider_search(db, &body, &provider_input).await
}

pub async fn handle_search(State(state): State<crate::AppState>, headers: HeaderMap, body: Bytes) -> Response {
    handle_search_with_db(&state.db, &headers, &body, "/v1/search").await
}
