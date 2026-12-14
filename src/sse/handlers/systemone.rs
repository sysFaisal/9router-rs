//! Port dari `src/sse/handlers/systemone.js` (`handleSystemone`).
//! ponytail: seam akun dirujuk dari `embeddings`; pasangan state+usage persis asal.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};

use axum::{
    body::Bytes,
    extract::State,
    http::HeaderMap,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

use crate::db::driver::DbPool;
use crate::db::repos::{aliasRepo, settingsRepo, usageRepo};
use crate::open_sse_handlers_systemone_core::{
    handle_systemone_core, validate_systemone_payload, SystemoneModelInfo, SystemoneResult,
};
use crate::open_sse_utils_error::create_error_result;
use crate::sse_handlers::embeddings::{
    clear_account_error, credentials_retry_after_pub, mark_account_unavailable,
};
use crate::sse_handlers::tts::raw_to_response;
use crate::sse_services::auth::{extract_api_key, get_provider_credentials, is_valid_api_key, mask_key};
use crate::sse_services::key_access::{enforce_key_access_resolved, get_key_access_context};
use crate::sse_services::model::get_model_info;
use crate::sse_services::token_refresh::check_and_refresh_token;

pub fn module_name() -> &'static str {
    "src/sse/handlers/systemone.js"
}

fn err_axum(status: u16, message: &str) -> Response {
    raw_to_response(status, &[("Content-Type".into(), "application/json".into())], serde_json::to_vec(&create_error_result(status, message, None, None).response.body).unwrap_or_default())
}

async fn resolve_custom_upstream_model_id(db: &DbPool, provider: &str, model: &str) -> Option<String> {
    let mut accepted: HashSet<String> = HashSet::new();
    accepted.insert(provider.to_string());
    let def = crate::registry::all().iter().find(|p| p.id == provider || p.alias() == Some(provider));
    if let Some(d) = def {
        accepted.insert(d.id.to_string());
        if let Some(a) = d.alias() { accepted.insert(a.to_string()); }
        if let Some(u) = d.ui_alias() { accepted.insert(u.to_string()); }
        if let Some(list) = d.get("aliases").and_then(|v| v.as_arr()) {
            for a in list { if let Some(s) = a.as_str() { accepted.insert(s.to_string()); } }
        }
    }
    let custom = aliasRepo::get_custom_models(db).await.ok()?;
    for c in &custom {
        if c.get("type").and_then(Value::as_str) != Some("systemone") { continue; }
        let pa = c.get("providerAlias").and_then(Value::as_str).unwrap_or("");
        if !accepted.contains(pa) { continue; }
        if c.get("id").and_then(Value::as_str) != Some(model) { continue; }
        if let Some(up) = c.get("upstreamModelId").and_then(Value::as_str) {
            let t = up.trim();
            if !t.is_empty() { return Some(t.to_string()); }
        }
    }
    None
}

pub async fn handle_systemone_with_db(db: &DbPool, headers: &HeaderMap, raw_body: &[u8], endpoint: &str) -> Response {
    let body: Value = match serde_json::from_slice::<Value>(raw_body) {
        Ok(v) if v.is_object() => v,
        _ => { tracing::warn!("[SYSTEMONE] Invalid JSON body"); return err_axum(400, "Invalid JSON body"); }
    };
    let model_str = body.get("model").and_then(Value::as_str).unwrap_or("").to_string();
    tracing::info!("[SYSTEMONE] POST {endpoint} | {model_str}");
    let api_key = extract_api_key(headers);
    match &api_key {
        Some(k) => tracing::debug!("[AUTH] API Key: {}", mask_key(k)),
        None => tracing::debug!("[AUTH] No API key provided (local mode)"),
    }
    let settings = match settingsRepo::get_settings(db).await { Ok(s) => s, Err(_) => return err_axum(500, "Internal Server Error") };
    if settings.get("requireApiKey").and_then(Value::as_bool) == Some(true) {
        let Some(k) = &api_key else { tracing::warn!("[AUTH] Missing API key (requireApiKey=true)"); return err_axum(401, "Missing API key"); };
        match is_valid_api_key(db, k).await { Ok(true) => {}, Ok(false) => { tracing::warn!("[AUTH] Invalid API key"); return err_axum(401, "Invalid API key"); }, Err(_) => return err_axum(500, "Internal Server Error") }
    }
    if model_str.is_empty() { tracing::warn!("[SYSTEMONE] Missing model"); return err_axum(400, "Missing model"); }
    if body.get("state").map(|v| v.is_null()).unwrap_or(true) { return err_axum(400, "Missing required field: state"); }
    let info = match get_model_info(db, &model_str).await { Ok(i) => i, Err(_) => return err_axum(500, "Internal Server Error") };
    let (Some(provider), Some(model)) = (&info.provider, &info.model) else { tracing::warn!("[SYSTEMONE] Invalid model format"); return err_axum(400, "Invalid model format"); };
    let provider = provider.clone(); let model = model.clone();
    let custom_upstream = resolve_custom_upstream_model_id(db, &provider, &model).await;
    if let Some(payload_error) = validate_systemone_payload(Some(&body), &provider, &model, None) {
        return err_axum(400, &payload_error);
    }
    let mut key_ctx = match get_key_access_context(db, headers, None).await { Ok(c) => c, Err(_) => return err_axum(500, "Internal Server Error") };
    match enforce_key_access_resolved(db, key_ctx.as_mut(), &model_str, Some(&provider), Some(&model)).await { Ok(Some(d)) => return d.to_axum(), Ok(None) => {}, Err(_) => return err_axum(500, "Internal Server Error") }
    if model_str != format!("{provider}/{model}") { tracing::info!("[ROUTING] {model_str} → {provider}/{model}"); } else { tracing::info!("[ROUTING] Provider: {provider}, Model: {model}"); }

    let mut exclude: Vec<String> = Vec::new();
    let mut exclude_set: HashSet<String> = HashSet::new();
    let mut last_error: Option<String> = None;
    let mut last_status: Option<u16> = None;
    loop {
        let credentials = match get_provider_credentials(db, &provider, &exclude, Some(&model), None).await { Ok(c) => c, Err(_) => return err_axum(500, "Internal Server Error") };
        let Some(credentials) = credentials else {
            if let Some(msg) = &last_error {
                let status = last_status.unwrap_or(503);
                let (ra, ra_h) = credentials_retry_after_pub(db, &provider).await;
                let message = format!("[{provider}/{model}] {msg}");
                let u = crate::open_sse_utils_error::unavailable_response(status, &message, &ra, &ra_h, None);
                let mut resp = (axum::http::StatusCode::from_u16(u.status).unwrap_or(axum::http::StatusCode::SERVICE_UNAVAILABLE), Json(u.body)).into_response();
                for (k, v) in &u.headers { if let (Ok(n), Ok(vv)) = (axum::http::HeaderName::from_bytes(k.as_bytes()), axum::http::HeaderValue::from_str(v)) { resp.headers_mut().insert(n, vv); } }
                return resp;
            }
            if exclude_set.is_empty() { tracing::error!("[AUTH] No credentials for provider: {provider}"); return err_axum(400, &format!("No credentials for provider: {provider}")); }
            return err_axum(last_status.unwrap_or(503), last_error.as_deref().unwrap_or("All accounts unavailable"));
        };
        let conn_id = credentials.get("connectionId").and_then(Value::as_str).unwrap_or("").to_string();
        let conn_name = credentials.get("connectionName").and_then(Value::as_str).unwrap_or("").to_string();
        tracing::info!("Using {provider} account: {conn_name}");
        let refreshed = check_and_refresh_token(db, &provider, &credentials, false).await;
        let model_info = SystemoneModelInfo { provider: provider.clone(), model: model.clone(), upstream_model_id: custom_upstream.clone(), payload_shape: None };
        let db_succ = db.clone(); let conn_succ = conn_id.clone(); let creds_succ = credentials.clone(); let model_succ = model.clone();
        let on_success = async move { clear_account_error(&db_succ, &conn_succ, &creds_succ, Some(&model_succ)).await; };
        let result = handle_systemone_core(&body, &model_info, &refreshed, None, Some(on_success)).await;
        match result {
            SystemoneResult::Ok { usage, body: resp_body } => {
                if let Some(usage) = usage {
                    let prompt = usage.get("prompt_tokens").and_then(Value::as_i64).unwrap_or(0);
                    let completion = usage.get("completion_tokens").and_then(Value::as_i64).unwrap_or(0);
                    let mut tokens = usage.clone();
                    if let Some(o) = tokens.as_object_mut() { o.insert("total_tokens".to_string(), json!(prompt + completion)); }
                    let entry = json!({ "provider": provider, "model": model, "connectionId": conn_id, "apiKey": api_key, "endpoint": endpoint, "tokens": tokens, "status": "success" });
                    let db_usage = db.clone();
                    tokio::spawn(async move { let _ = usageRepo::save_request_usage(&db_usage, &entry, &json!({})).await; });
                }
                return (axum::http::StatusCode::OK, Json(resp_body)).into_response();
            }
            SystemoneResult::Err(e) => {
                let status = e.status;
                let error_text = e.error.clone();
                if mark_account_unavailable(db, &conn_id, status, &error_text, Some(&provider), Some(&model), e.resets_at_ms).await {
                    if exclude_set.insert(conn_id.clone()) { exclude.push(conn_id); }
                    last_error = Some(error_text); last_status = Some(status);
                    continue;
                }
                let mut resp = (axum::http::StatusCode::from_u16(status).unwrap_or(axum::http::StatusCode::BAD_GATEWAY), Json(e.response.body)).into_response();
                for (k, v) in &e.response.headers { if let (Ok(n), Ok(vv)) = (axum::http::HeaderName::from_bytes(k.as_bytes()), axum::http::HeaderValue::from_str(v)) { resp.headers_mut().insert(n, vv); } }
                return resp;
            }
        }
    }
}

pub async fn handle_systemone(State(state): State<crate::AppState>, headers: HeaderMap, body: Bytes) -> Response {
    handle_systemone_with_db(&state.db, &headers, &body, "/v1/systemone").await
}
