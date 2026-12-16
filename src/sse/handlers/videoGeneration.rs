//! Port dari `src/sse/handlers/videoGeneration.js` (`handleVideoCreate`/`handleVideoGet`).
//! ponytail: route axum memakai `Path<String>` action / request_id; body
//! multipart diteruskan mentah (content-type dipertahankan), JSON model prefix
//! di-strip persis asal. `get_provider_credentials` Rust tidak mendukung
//! `preferredConnectionId`/`allRateLimited` — preferred diabaikan di sini.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};

use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

use crate::db::driver::DbPool;
use crate::db::repos::{connectionsRepo, settingsRepo};
use crate::open_sse_handlers_video_core::{
    get_video_config, handle_video_proxy_core, sanitize_secrets, VideoOptions,
};
use crate::open_sse_utils_error::create_error_result;
use crate::sse_handlers::chat::wire_disconnect;
use crate::sse_handlers::embeddings::{
    clear_account_error, mark_account_unavailable,
};
use crate::sse_handlers::tts::raw_to_response;
use crate::sse_services::auth::{all_rate_limited_fields, extract_api_key, get_provider_credentials_with_options, is_valid_api_key, ProviderCredentialsOptions};
use crate::sse_services::key_access::{enforce_key_access_resolved, get_key_access_context};
use crate::sse_services::model::get_model_info;
use crate::sse_services::token_refresh::{check_and_refresh_token, update_provider_credentials};

pub fn module_name() -> &'static str {
    "src/sse/handlers/videoGeneration.js"
}

pub const DEFAULT_VIDEO_PROVIDER: &str = "xai";
const NO_AUTH_VIDEO_PROVIDERS: &[&str] = &["veoaifree-web"];
const CREATE_ROTATION_STATUSES: &[u16] = &[401, 403, 429];

fn err_axum(status: u16, message: &str) -> Response {
    raw_to_response(status, &[("Content-Type".into(), "application/json".into())], serde_json::to_vec(&create_error_result(status, message, None, None).response.body).unwrap_or_default())
}

fn with_connection_header(mut resp: Response, connection_id: &str) -> Response {
    if connection_id.is_empty() { return resp; }
    if let Ok(v) = axum::http::HeaderValue::from_str(connection_id) {
        resp.headers_mut().insert("x-9router-connection-id", v);
    }
    resp
}

async fn require_valid_api_key(db: &DbPool, headers: &HeaderMap) -> Option<Response> {
    let api_key = extract_api_key(headers);
    let settings = match settingsRepo::get_settings(db).await { Ok(s) => s, Err(_) => return Some(err_axum(500, "Internal Server Error")) };
    if settings.get("requireApiKey").and_then(Value::as_bool) == Some(true) {
        let Some(k) = &api_key else { return Some(err_axum(401, "Missing API key")) };
        match is_valid_api_key(db, k).await { Ok(true) => None, Ok(false) => Some(err_axum(401, "Invalid API key")), Err(_) => Some(err_axum(500, "Internal Server Error")) }
    } else { None }
}

/// `resolveGetProvider(request, connectionId)` asal.
pub async fn resolve_get_provider(db: &DbPool, connection_id: Option<&str>, query_provider: Option<&str>) -> String {
    if let Some(cid) = connection_id.filter(|s| !s.is_empty()) {
        if let Ok(Some(conn)) = connectionsRepo::get_provider_connection_by_id(db, cid).await {
            if let Some(p) = conn.get("provider").and_then(Value::as_str) {
                if get_video_config(p).is_some() { return p.to_string(); }
            }
        }
    }
    if let Some(q) = query_provider { if get_video_config(q).is_some() { return q.to_string(); } }
    DEFAULT_VIDEO_PROVIDER.to_string()
}

struct ResolvedVideo { provider: String, model: Option<String> }

async fn resolve_video_provider(db: &DbPool, parsed: Option<&Value>) -> Result<ResolvedVideo, Response> {
    let model_val = parsed.and_then(|b| b.get("model")).filter(|v| !v.is_null());
    let Some(model_val) = model_val else { return Ok(ResolvedVideo { provider: DEFAULT_VIDEO_PROVIDER.to_string(), model: None }); };
    let model_str = model_val.as_str().map(str::to_string).unwrap_or_else(|| model_val.to_string());
    let info = get_model_info(db, &model_str).await.map_err(|_| err_axum(500, "Internal Server Error"))?;
    let Some(provider) = info.provider.clone() else { return Err(err_axum(400, "Combos are not supported for video generation")); };
    if get_video_config(&provider).is_none() {
        if !model_str.contains('/') { return Ok(ResolvedVideo { provider: DEFAULT_VIDEO_PROVIDER.to_string(), model: Some(model_str) }); }
        return Err(err_axum(400, &format!("Provider '{provider}' does not support video generation")));
    }
    Ok(ResolvedVideo { provider, model: info.model.clone() })
}

fn header_str(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get(name).and_then(|v| v.to_str().ok()).map(|s| s.to_string())
}

pub async fn handle_video_create_with_db(db: &DbPool, headers: &HeaderMap, raw_body: &[u8], action: &str) -> Response {
    // Watcher disconnect per client request (pola chat.rs): `rx` ditahan
    // guard lokal selama await generasi — future handler di-drop hyper
    // saat disconnect -> rx drop -> tx.closed() resolve -> token batal
    // (kecuali `finished`, diset tap `wire_disconnect` saat body selesai
    // normal). Watcher dibuat sekali di sini; clone token diteruskan ke
    // jalur no-auth dan tiap attempt loop akun. Respons generasi
    // dipindah ke tap `wire_disconnect` (loop akun: satu titik wire
    // sesudah loop, semua exit loop `break` ke titik itu).
    let abort_token = tokio_util::sync::CancellationToken::new();
    let (watch_tx, disconnect_rx) = tokio::sync::mpsc::channel::<()>(1);
    let disconnect_finished = std::sync::Arc::new(AtomicBool::new(false));
    {
        let finished = disconnect_finished.clone();
        let token = abort_token.clone();
        tokio::spawn(async move {
            watch_tx.closed().await;
            if !finished.load(Ordering::SeqCst) {
                token.cancel();
            }
        });
    }
    if let Some(e) = require_valid_api_key(db, headers).await { return e; }
    let content_type = header_str(headers, "content-type").unwrap_or_default();
    let is_json = content_type.contains("application/json");
    let parsed: Option<Value> = if is_json {
        match serde_json::from_slice::<Value>(raw_body) {
            Ok(v) => Some(v),
            Err(_) => return err_axum(400, "Invalid JSON body"),
        }
    } else { None };
    let resolved = match resolve_video_provider(db, parsed.as_ref()).await { Ok(r) => r, Err(e) => return e };
    let provider = resolved.provider;
    let model = resolved.model;
    let mut key_ctx = match get_key_access_context(db, headers, None).await { Ok(c) => c, Err(_) => return err_axum(500, "Internal Server Error") };
    let requested = parsed.as_ref().and_then(|b| b.get("model")).and_then(Value::as_str).unwrap_or("");
    match enforce_key_access_resolved(db, key_ctx.as_mut(), requested, Some(&provider), model.as_deref()).await { Ok(Some(d)) => return d.to_axum(), Ok(None) => {}, Err(_) => return err_axum(500, "Internal Server Error") }
    let forward_body: Vec<u8> = if let (Some(p), Some(m)) = (&parsed, &model) {
        if p.get("model").and_then(Value::as_str) != Some(m.as_str()) {
            let mut obj = p.clone();
            if let Some(o) = obj.as_object_mut() { o.insert("model".to_string(), Value::String(m.clone())); }
            serde_json::to_vec(&obj).unwrap_or_else(|_| raw_body.to_vec())
        } else { raw_body.to_vec() }
    } else { raw_body.to_vec() };
    let idempotency_key = header_str(headers, "idempotency-key");
    let preferred_connection_id = header_str(headers, "x-connection-id");
    let ct_opt = if content_type.is_empty() { None } else { Some(content_type.as_str()) };

    if NO_AUTH_VIDEO_PROVIDERS.contains(&provider.as_str()) {
        let mut creds = Value::Null;
        let result = handle_video_proxy_core(&provider, Some(action), None, Some(&forward_body), ct_opt, None, &mut creds, None, &VideoOptions { on_credentials_refreshed: None, abort: Some(abort_token.clone()) }).await;
        if result.success { return wire_disconnect(raw_to_response(result.status, &result.headers, result.body), disconnect_rx, disconnect_finished.clone()); }
        return wire_disconnect(err_axum(if result.status == 0 { 502 } else { result.status }, result.error.as_deref().unwrap_or("Video generation failed")), disconnect_rx, disconnect_finished.clone());
    }

    let mut exclude: Vec<String> = Vec::new();
    let mut exclude_set: HashSet<String> = HashSet::new();
    let mut last_error: Option<String> = None;
    let mut last_status: Option<u16> = None;
    let resp = loop {
        let cred_opts = ProviderCredentialsOptions { preferred_connection_id: preferred_connection_id.clone(), ..Default::default() };
        let credentials = match get_provider_credentials_with_options(db, &provider, &exclude, model.as_deref(), &cred_opts).await { Ok(c) => c, Err(_) => break err_axum(500, "Internal Server Error") };
        if let Some(c) = &credentials {
            let label_model = model.as_deref().unwrap_or("video");
            if let Some((status, message, ra, ra_h)) = all_rate_limited_fields(c, &last_error, last_status, &format!("[{provider}/{label_model}]")) {
                let u = crate::open_sse_utils_error::unavailable_response(status, &message, &ra, &ra_h, None);
                let mut resp = (axum::http::StatusCode::from_u16(u.status).unwrap_or(axum::http::StatusCode::SERVICE_UNAVAILABLE), Json(u.body)).into_response();
                for (k, v) in &u.headers { if let (Ok(n), Ok(vv)) = (axum::http::HeaderName::from_bytes(k.as_bytes()), axum::http::HeaderValue::from_str(v)) { resp.headers_mut().insert(n, vv); } }
                break resp;
            }
        }
        let Some(credentials) = credentials else {
            if exclude_set.is_empty() { break err_axum(400, &format!("No credentials for provider: {provider}")); }
            break err_axum(last_status.unwrap_or(503), last_error.as_deref().unwrap_or("All accounts unavailable"));
        };
        let conn_id = credentials.get("connectionId").and_then(Value::as_str).unwrap_or("").to_string();
        let refreshed = check_and_refresh_token(db, &provider, &credentials, false).await;
        let mut creds_mut = refreshed.clone();
        let db_cb = db.clone(); let conn_cb = conn_id.clone();
        let on_refreshed = move |new_creds: &Value| {
            let mut payload = serde_json::Map::new();
            for k in ["accessToken", "refreshToken", "apiKey", "providerSpecificData"] { if let Some(v) = new_creds.get(k) { payload.insert(k.to_string(), v.clone()); } }
            payload.insert("testStatus".to_string(), Value::String("active".to_string()));
            let db2 = db_cb.clone(); let id2 = conn_cb.clone();
            tokio::spawn(async move { let _ = update_provider_credentials(&db2, &id2, &Value::Object(payload)).await; });
        };
        let result = handle_video_proxy_core(&provider, Some(action), None, Some(&forward_body), ct_opt, idempotency_key.as_deref(), &mut creds_mut, None, &VideoOptions { on_credentials_refreshed: Some(&on_refreshed), abort: Some(abort_token.clone()) }).await;
        if result.success {
            clear_account_error(db, &conn_id, &credentials, model.as_deref()).await;
            tracing::info!("[VIDEO] {} | {action} accepted (connection {conn_id})", provider.to_uppercase());
            break with_connection_header(raw_to_response(result.status, &result.headers, result.body), &conn_id);
        }
        let status = if result.status == 0 { 502 } else { result.status };
        let raw_error = result.error.clone().unwrap_or_else(|| "Video generation failed".to_string());
        let sanitized = sanitize_secrets(&raw_error, Some(&refreshed));
        let should_fallback = mark_account_unavailable(db, &conn_id, status, &sanitized, Some(&provider), model.as_deref(), None).await;
        if should_fallback && CREATE_ROTATION_STATUSES.contains(&status) {
            if exclude_set.insert(conn_id.clone()) { exclude.push(conn_id); }
            last_error = Some(raw_error); last_status = Some(status);
            continue;
        }
        if result.body.is_empty() { break err_axum(status, &sanitized); }
        let mut resp = raw_to_response(status, &result.headers, result.body);
        // JS: return result.response verbatim (no connection header on failure)
        break resp;
    };
    wire_disconnect(resp, disconnect_rx, disconnect_finished)
}

pub async fn handle_video_get_with_db(db: &DbPool, headers: &HeaderMap, request_id: &str, query: &HashMap<String, String>) -> Response {
    // Watcher disconnect per client request (pola chat.rs): `rx` ditahan
    // guard lokal selama await generasi — future handler di-drop hyper
    // saat disconnect -> rx drop -> tx.closed() resolve -> token batal
    // (kecuali `finished`, diset tap `wire_disconnect` saat body selesai
    // normal). Watcher dibuat sekali di sini; clone token diteruskan ke
    // core. Respons generasi dipindah ke tap `wire_disconnect`.
    let abort_token = tokio_util::sync::CancellationToken::new();
    let (watch_tx, disconnect_rx) = tokio::sync::mpsc::channel::<()>(1);
    let disconnect_finished = std::sync::Arc::new(AtomicBool::new(false));
    {
        let finished = disconnect_finished.clone();
        let token = abort_token.clone();
        tokio::spawn(async move {
            watch_tx.closed().await;
            if !finished.load(Ordering::SeqCst) {
                token.cancel();
            }
        });
    }
    if let Some(e) = require_valid_api_key(db, headers).await { return e; }
    if request_id.is_empty() { return err_axum(400, "Missing video request id"); }
    let preferred = header_str(headers, "x-connection-id");
    let provider = resolve_get_provider(db, preferred.as_deref(), query.get("provider").map(|s| s.as_str())).await;
    let cred_opts = ProviderCredentialsOptions { preferred_connection_id: preferred.clone(), ..Default::default() };
    let credentials = match get_provider_credentials_with_options(db, &provider, &[], None, &cred_opts).await { Ok(c) => c, Err(_) => return err_axum(500, "Internal Server Error") };
    let Some(credentials) = credentials else { return err_axum(400, &format!("No credentials for provider: {provider}")) };
    if credentials.get("allRateLimited").and_then(Value::as_bool) == Some(true) {
        return err_axum(400, &format!("No credentials for provider: {provider}"));
    }
    let conn_id = credentials.get("connectionId").and_then(Value::as_str).unwrap_or("").to_string();
    let refreshed = check_and_refresh_token(db, &provider, &credentials, false).await;
    let mut creds_mut = refreshed.clone();
    let db_cb = db.clone(); let conn_cb = conn_id.clone();
    let on_refreshed = move |new_creds: &Value| {
        let mut payload = serde_json::Map::new();
        for k in ["accessToken", "refreshToken", "providerSpecificData"] { if let Some(v) = new_creds.get(k) { payload.insert(k.to_string(), v.clone()); } }
        payload.insert("testStatus".to_string(), Value::String("active".to_string()));
        let db2 = db_cb.clone(); let id2 = conn_cb.clone();
        tokio::spawn(async move { let _ = update_provider_credentials(&db2, &id2, &Value::Object(payload)).await; });
    };
    let result = handle_video_proxy_core(&provider, None, Some(request_id), None, None, None, &mut creds_mut, None, &VideoOptions { on_credentials_refreshed: Some(&on_refreshed), abort: Some(abort_token.clone()) }).await;
    if result.success {
        clear_account_error(db, &conn_id, &credentials, None).await;
        return wire_disconnect(with_connection_header(raw_to_response(result.status, &result.headers, result.body), &conn_id), disconnect_rx, disconnect_finished.clone());
    }
    let status = if result.status == 0 { 502 } else { result.status };
    let raw_error = result.error.clone().unwrap_or_else(|| "Video generation failed".to_string());
    let sanitized = sanitize_secrets(&raw_error, Some(&refreshed));
    mark_account_unavailable(db, &conn_id, status, &sanitized, Some(&provider), None, None).await;
    if result.body.is_empty() { return wire_disconnect(err_axum(status, &sanitized), disconnect_rx, disconnect_finished.clone()); }
    wire_disconnect(raw_to_response(status, &result.headers, result.body), disconnect_rx, disconnect_finished)
}

pub async fn handle_video_create(State(state): State<crate::AppState>, Path(action): Path<String>, headers: HeaderMap, body: Bytes) -> Response {
    handle_video_create_with_db(&state.db, &headers, &body, &action).await
}

pub async fn handle_video_get(State(state): State<crate::AppState>, Path(request_id): Path<String>, headers: HeaderMap, Query(query): Query<HashMap<String, String>>) -> Response {
    handle_video_get_with_db(&state.db, &headers, &request_id, &query).await
}
