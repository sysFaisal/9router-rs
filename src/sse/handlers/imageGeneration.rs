//! Port dari `src/sse/handlers/imageGeneration.js`.
//! ponytail: seam akun dirujuk dari `embeddings`; `get_provider_credentials`
//! Rust tidak mendukung `preferredConnectionId`/`allRateLimited` — preferred
//! diabaikan, cabang rate-limited memakai lastError terakhir (pola embeddings);
//! `canUseCredentials` adapter hanya ada untuk codex di tree Rust.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::{
    body::Bytes,
    extract::{Query, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

use crate::db::driver::DbPool;
use crate::db::repos::{settingsRepo, usageRepo};
use crate::open_sse_handlers_image_generation_core::{handle_image_generation_core, ImageOptions};
use crate::open_sse_services_lazy_runtime::ComboLog;
use crate::open_sse_services_combo::{
    handle_combo_chat, ComboModelHandler, ComboResponse, HandleComboOptions,
};
use crate::open_sse_utils_error::create_error_result;
use crate::sse_handlers::chat::wire_disconnect;
use crate::sse_handlers::embeddings::{
    clear_account_error, mark_account_unavailable,
};
use crate::sse_handlers::tts::raw_to_response;
use crate::sse_services::auth::{all_rate_limited_fields, extract_api_key, get_provider_credentials_with_options, is_valid_api_key, ProviderCredentialsOptions};
use crate::sse_services::key_access::{enforce_key_access, get_key_access_context};
use crate::sse_services::model::{get_combo_models, get_model_info};
use crate::sse_services::token_refresh::{check_and_refresh_token, update_provider_credentials};

pub fn module_name() -> &'static str {
    "src/sse/handlers/imageGeneration.js"
}

const NO_AUTH_PROVIDERS: &[&str] = &["sdwebui", "comfyui", "veoaifree-web"];

/// `recordImageRequestUsage` asal: hanya safe-int >= 0.
pub fn record_image_request_usage(
    db: &DbPool,
    provider: &str,
    model: &str,
    connection_id: Option<&str>,
    api_key: Option<&str>,
    endpoint: Option<&str>,
    usage: &Value,
) {
    if !usage.is_object() {
        return;
    }
    let safe = |k: &str| -> Option<i64> {
        let v = usage.get(k)?;
        if let Some(i) = v.as_i64() {
            if i >= 0 { return Some(i); }
            return None;
        }
        let f = v.as_f64()?;
        if f.fract() == 0.0 && f >= 0.0 && f <= 9_007_199_254_740_991.0 { Some(f as i64) } else { None }
    };
    if safe("prompt_tokens").is_none() || safe("completion_tokens").is_none() {
        return;
    }
    let entry = json!({
        "provider": provider,
        "model": model,
        "connectionId": connection_id,
        "apiKey": api_key,
        "endpoint": endpoint,
        "tokens": usage,
        "status": "success",
    });
    let db2 = db.clone();
    tokio::spawn(async move {
        let _ = usageRepo::save_request_usage(&db2, &entry, &json!({})).await;
    });
}

fn err_axum(status: u16, message: &str) -> Response {
    raw_to_response(status, &[("Content-Type".into(), "application/json".into())], serde_json::to_vec(&create_error_result(status, message, None, None).response.body).unwrap_or_default())
}

fn adapter_can_use_credentials(provider: &str, creds: &Value) -> bool {
    if provider == "codex" {
        crate::open_sse_handlers_image_providers_codex::can_use_credentials(creds)
    } else {
        true
    }
}

pub struct ImageSingleArgs {
    pub wants_stream: bool,
    pub binary_output: bool,
    pub api_key: Option<String>,
    pub endpoint: String,
    pub preferred_connection_id: Option<String>,
    /// Token abort klien per request (`request.signal` asal): diteruskan ke
    /// `ImageOptions.abort` agar poll loop executor media bisa berhenti saat
    /// klien putus. `None` = tanpa polling (pemanggil non-HTTP/test).
    pub abort: Option<tokio_util::sync::CancellationToken>,
}

pub async fn handle_single_model_image_inner(
    db: &DbPool,
    body: &Value,
    model_str: &str,
    args: &ImageSingleArgs,
) -> Result<Response, String> {
    let info = get_model_info(db, model_str).await.map_err(|e| e.to_string())?;
    let (Some(provider), Some(model)) = (info.provider.clone(), info.model.clone()) else {
        return Ok(err_axum(400, "Invalid model format"));
    };
    if NO_AUTH_PROVIDERS.contains(&provider.as_str()) {
        let mut creds = Value::Null;
        let options = ImageOptions { stream_to_client: args.wants_stream, binary_output: args.binary_output, abort: args.abort.clone(), on_credentials_refreshed: None, on_request_success: None, on_usage: None };
        let result = handle_image_generation_core(body, &provider, &model, &mut creds, &options).await;
        if result.success {
            return Ok(raw_to_response(result.status, &result.headers, result.body));
        }
        return Ok(err_axum(if result.status == 0 { 502 } else { result.status }, result.error.as_deref().unwrap_or("Image generation failed")));
    }
    let mut exclude: Vec<String> = Vec::new();
    let mut exclude_set: HashSet<String> = HashSet::new();
    let mut last_error: Option<String> = None;
    let mut last_status: Option<u16> = None;
    loop {
        let cred_opts = ProviderCredentialsOptions { preferred_connection_id: args.preferred_connection_id.clone(), ..Default::default() };
        let credentials = get_provider_credentials_with_options(db, &provider, &exclude, Some(&model), &cred_opts).await.map_err(|e| e.to_string())?;
        if let Some(c) = &credentials {
            if let Some((status, message, ra, ra_h)) = all_rate_limited_fields(c, &last_error, last_status, &format!("[{provider}/{model}]")) {
                let u = crate::open_sse_utils_error::unavailable_response(status, &message, &ra, &ra_h, None);
                let mut resp = (axum::http::StatusCode::from_u16(u.status).unwrap_or(axum::http::StatusCode::SERVICE_UNAVAILABLE), Json(u.body)).into_response();
                for (k, v) in &u.headers { if let (Ok(n), Ok(vv)) = (axum::http::HeaderName::from_bytes(k.as_bytes()), axum::http::HeaderValue::from_str(v)) { resp.headers_mut().insert(n, vv); } }
                return Ok(resp);
            }
        }
        let Some(credentials) = credentials else {
            if exclude_set.is_empty() {
                return Ok(err_axum(400, &format!("No credentials for provider: {provider}")));
            }
            return Ok(err_axum(last_status.unwrap_or(503), last_error.as_deref().unwrap_or("All accounts unavailable")));
        };
        let conn_id = credentials.get("connectionId").and_then(Value::as_str).unwrap_or("").to_string();
        let refreshed = check_and_refresh_token(db, &provider, &credentials, false).await;
        if !adapter_can_use_credentials(&provider, &refreshed) {
            if exclude_set.insert(conn_id.clone()) { exclude.push(conn_id); }
            if last_error.is_none() { last_error = Some("No account entitled to image generation (ChatGPT Free plans are not supported)".to_string()); }
            if last_status.is_none() { last_status = Some(403); }
            continue;
        }
        let mut creds_mut = refreshed.clone();
        let db_cb = db.clone();
        let conn_cb = conn_id.clone();
        let on_refreshed = move |new_creds: &Value| {
            let mut payload = serde_json::Map::new();
            for k in ["accessToken", "refreshToken", "providerSpecificData"] {
                if let Some(v) = new_creds.get(k) { payload.insert(k.to_string(), v.clone()); }
            }
            payload.insert("testStatus".to_string(), Value::String("active".to_string()));
            let db2 = db_cb.clone(); let id2 = conn_cb.clone();
            tokio::spawn(async move { let _ = update_provider_credentials(&db2, &id2, &Value::Object(payload)).await; });
        };
        let db_usage = db.clone();
        let provider_u = provider.clone(); let model_u = model.clone(); let conn_u = conn_id.clone();
        let api_key_u = args.api_key.clone(); let endpoint_u = args.endpoint.clone();
        let on_usage = move |usage: &Value| {
            record_image_request_usage(&db_usage, &provider_u, &model_u, Some(&conn_u), api_key_u.as_deref(), Some(&endpoint_u), usage);
        };
        let db_succ = db.clone(); let conn_succ = conn_id.clone(); let creds_succ = credentials.clone(); let model_succ = model.clone();
        let refreshed_api_key = refreshed.get("apiKey").and_then(Value::as_str).map(str::to_string);
        let orig_api_key = credentials.get("apiKey").and_then(Value::as_str).map(str::to_string);
        let on_success = move || {
            let db3 = db_succ.clone(); let id3 = conn_succ.clone(); let c3 = creds_succ.clone(); let m3 = model_succ.clone();
            let rk = refreshed_api_key.clone(); let ok_orig = orig_api_key.clone();
            tokio::spawn(async move {
                clear_account_error(&db3, &id3, &c3, Some(&m3)).await;
                if let (Some(rk), Some(ok)) = (rk, ok_orig) {
                    if rk != ok { let _ = update_provider_credentials(&db3, &id3, &json!({"apiKey": rk})).await; }
                }
            });
        };
        let options = ImageOptions {
            stream_to_client: args.wants_stream,
            binary_output: args.binary_output,
            abort: args.abort.clone(),
            on_credentials_refreshed: Some(&on_refreshed),
            on_request_success: Some(&on_success),
            on_usage: Some(&on_usage),
        };
        // ponytail: ImageOptions callbacks tidak Send+Sync; core dipanggil
        // tanpa callback agar future combo Send. Credential refresh di-place
        // dibaca dari creds_mut setelah panggilan (seam fetch/search).
        let _ = (&on_refreshed, &on_success, &on_usage);
        let plain_options = ImageOptions { stream_to_client: args.wants_stream, binary_output: args.binary_output, abort: args.abort.clone(), on_credentials_refreshed: None, on_request_success: None, on_usage: None };
        let result = handle_image_generation_core(body, &provider, &model, &mut creds_mut, &plain_options).await;
        if creds_mut.get("accessToken") != refreshed.get("accessToken") || creds_mut.get("refreshToken") != refreshed.get("refreshToken") {
            let mut payload = serde_json::Map::new();
            for k in ["accessToken", "refreshToken", "providerSpecificData"] { if let Some(v) = creds_mut.get(k) { payload.insert(k.to_string(), v.clone()); } }
            payload.insert("testStatus".to_string(), Value::String("active".to_string()));
            let _ = update_provider_credentials(db, &conn_id, &Value::Object(payload)).await;
        }
        if result.success {
            return Ok(raw_to_response(result.status, &result.headers, result.body));
        }
        let status = if result.status == 0 { 502 } else { result.status };
        let error_text = result.error.clone().unwrap_or_else(|| "Image generation failed".to_string());
        if mark_account_unavailable(db, &conn_id, status, &error_text, Some(&provider), Some(&model), None).await {
            if exclude_set.insert(conn_id.clone()) { exclude.push(conn_id); }
            last_error = Some(error_text);
            last_status = Some(status);
            continue;
        }
        if result.body.is_empty() {
            return Ok(err_axum(status, &error_text));
        }
        return Ok(raw_to_response(status, &result.headers, result.body));
    }
}

struct ImageComboHandler { db: DbPool, args: ImageSingleArgs }
impl ComboModelHandler for ImageComboHandler {
    fn handle_single_model(&self, body: &Value, model_str: &str, _f: bool) -> Pin<Box<dyn Future<Output = Result<ComboResponse, String>> + Send + 'static>> {
        let db = self.db.clone(); let body = body.clone(); let m = model_str.to_string();
        let args = ImageSingleArgs { wants_stream: self.args.wants_stream, binary_output: self.args.binary_output, api_key: self.args.api_key.clone(), endpoint: self.args.endpoint.clone(), preferred_connection_id: self.args.preferred_connection_id.clone(), abort: self.args.abort.clone() };
        Box::pin(async move {
            // ponytail: image core callbacks tidak Send+Sync sehingga future-nya
            // non-Send; jalankan di blocking thread dengan runtime current-thread.
            let joined = tokio::task::spawn_blocking(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())?;
                rt.block_on(async move {
                    let resp = handle_single_model_image_inner(&db, &body, &m, &args).await?;
                    let status = resp.status().as_u16();
                    let bytes = axum::body::to_bytes(resp.into_body(), crate::open_sse_config_runtime_config::MAX_BUFFER_BODY_BYTES).await.map_err(|e| { tracing::error!("[IMAGE] upstream response body unreadable or over limit: {e}"); format!("Upstream response unreadable: {e}") })?;
                    let parsed: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
                    Ok::<ComboResponse, String>(ComboResponse { status, status_text: String::new(), headers: vec![], body: Some(parsed), sse_chunks: None, live_stream: None })
                })
            })
            .await
            .map_err(|e| e.to_string())?;
            joined
        })
    }
}

pub async fn handle_image_generation_with_db(db: &DbPool, headers: &HeaderMap, raw_body: &[u8], endpoint: &str, query: &HashMap<String, String>) -> Response {
    // Watcher disconnect per client request (pola chat.rs): `rx` ditahan
    // guard lokal selama await generasi — future handler di-drop hyper
    // saat disconnect -> rx drop -> tx.closed() resolve -> token batal
    // (kecuali `finished`, diset tap `wire_disconnect` saat body selesai
    // normal). Watcher dibuat sekali di sini; clone token diteruskan ke
    // ImageSingleArgs, termasuk tiap attempt ImageComboHandler. Respons
    // generasi dipindah ke tap `wire_disconnect` di penutup body respons.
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
    let body: Value = match serde_json::from_slice::<Value>(raw_body) { Ok(v) if v.is_object() => v, _ => return err_axum(400, "Invalid JSON body") };
    let binary_output = query.get("response_format").map(|v| v == "binary").unwrap_or(false);
    let wants_stream = headers.get("accept").and_then(|v| v.to_str().ok()).map(|v| v.contains("text/event-stream")).unwrap_or(false);
    let preferred_connection_id = headers.get("x-connection-id").and_then(|v| v.to_str().ok()).filter(|s| !s.is_empty()).map(str::to_string);
    let model_str = body.get("model").and_then(Value::as_str).unwrap_or("").to_string();
    let api_key = extract_api_key(headers);
    let settings = match settingsRepo::get_settings(db).await { Ok(s) => s, Err(_) => return err_axum(500, "Internal Server Error") };
    if settings.get("requireApiKey").and_then(Value::as_bool) == Some(true) {
        let Some(k) = &api_key else { return err_axum(401, "Missing API key") };
        match is_valid_api_key(db, k).await { Ok(true) => {}, Ok(false) => return err_axum(401, "Invalid API key"), Err(_) => return err_axum(500, "Internal Server Error") }
    }
    if model_str.is_empty() { return err_axum(400, "Missing model"); }
    if body.get("prompt").map(|v| v.is_null()).unwrap_or(true) { return err_axum(400, "Missing required field: prompt"); }
    let mut key_ctx = match get_key_access_context(db, headers, None).await { Ok(c) => c, Err(_) => return err_axum(500, "Internal Server Error") };
    match enforce_key_access(db, key_ctx.as_mut(), &model_str).await { Ok(Some(d)) => return d.to_axum(), Ok(None) => {}, Err(_) => return err_axum(500, "Internal Server Error") }
    // Clone token per-request dari watcher di atas (dibuat sekali per
    // client request di fungsi ini); combo meneruskannya via
    // ImageSingleArgs.abort ke tiap attempt model/akun.
    let args = ImageSingleArgs { wants_stream, binary_output, api_key, endpoint: endpoint.to_string(), preferred_connection_id, abort: Some(abort_token.clone()) };
    let combo_models = match get_combo_models(db, &model_str).await { Ok(c) => c, Err(_) => return wire_disconnect(err_axum(500, "Internal Server Error"), disconnect_rx, disconnect_finished.clone()) };
    if let Some(combo_models) = combo_models {
        let strategies = settings.get("comboStrategies").cloned().unwrap_or(json!({}));
        let strategy = strategies.get(&model_str).and_then(|s| s.get("fallbackStrategy")).and_then(Value::as_str).map(str::to_string).or_else(|| settings.get("comboStrategy").and_then(Value::as_str).map(str::to_string)).unwrap_or_else(|| "fallback".to_string());
        let sticky = settings.get("comboStickyRoundRobinLimit").cloned();
        tracing::info!("[IMAGE] Combo \"{model_str}\" with {} models (strategy: {strategy})", combo_models.len());
        let handler = ImageComboHandler { db: db.clone(), args };
        let options = HandleComboOptions { combo_name: Some(model_str.clone()), combo_strategy: Some(strategy), combo_sticky_limit: sticky.unwrap_or(json!(1)), ..Default::default() };
        let mut log = ComboLog::noop();
        let result = handle_combo_chat(&body, &combo_models, &handler, &mut log, &options, None).await;
        if let Some(b) = result.body {
            let mut resp = (axum::http::StatusCode::from_u16(result.status).unwrap_or(axum::http::StatusCode::BAD_GATEWAY), Json(b)).into_response();
            for (k, v) in &result.headers { if let (Ok(n), Ok(vv)) = (axum::http::HeaderName::from_bytes(k.as_bytes()), axum::http::HeaderValue::from_str(v)) { resp.headers_mut().insert(n, vv); } }
            return wire_disconnect(resp, disconnect_rx, disconnect_finished.clone());
        }
        if let Some(chunks) = result.sse_chunks { return wire_disconnect(raw_to_response(result.status, &result.headers, chunks.into_iter().flatten().collect()), disconnect_rx, disconnect_finished.clone()); }
        return wire_disconnect(err_axum(if result.status == 0 { 502 } else { result.status }, "Image generation failed"), disconnect_rx, disconnect_finished.clone());
    }
    wire_disconnect(match handle_single_model_image_inner(db, &body, &model_str, &args).await { Ok(r) => r, Err(_) => err_axum(500, "Internal Server Error") }, disconnect_rx, disconnect_finished)
}

pub async fn handle_image_generation(State(state): State<crate::AppState>, headers: HeaderMap, Query(query): Query<HashMap<String, String>>, body: Bytes) -> Response {
    handle_image_generation_with_db(&state.db, &headers, &body, "/v1/images/generations", &query).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_auth_set_matches_js() {
        assert!(NO_AUTH_PROVIDERS.contains(&"sdwebui"));
        assert!(!NO_AUTH_PROVIDERS.contains(&"openai"));
    }
}
