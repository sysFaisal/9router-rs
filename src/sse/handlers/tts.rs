//! Port dari `src/sse/handlers/tts.js` (`handleTts`/`handleSingleModelTts`).
//! ponytail: seam akun `mark_account_unavailable`/`clear_account_error`
//! dirujuk dari `crate::sse_handlers::embeddings` (auth.rs di luar scope batch ini).
//! ponytail: `getProviderCredentials` Rust tidak mengembalikan objek
//! `allRateLimited`; cabang rate-limited memakai `lastError` terakhir + retry
//! dari DB (pola sama embeddings.rs).

#![allow(dead_code)]

use std::collections::HashSet;
use std::sync::Arc;

use axum::{
    body::Bytes,
    extract::{Query, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::db::driver::DbPool;
use crate::db::repos::settingsRepo;
use crate::open_sse_handlers_tts_core::{handle_tts_core, HandleTtsArgs};
use crate::open_sse_services_lazy_runtime::ComboLog;
use crate::open_sse_services_combo::{
    handle_combo_chat, ComboModelHandler, ComboResponse, HandleComboOptions,
};
use crate::open_sse_utils_error::create_error_result;
use crate::sse_handlers::embeddings::{
    clear_account_error, mark_account_unavailable,
};
use crate::sse_services::auth::{all_rate_limited_fields, extract_api_key, get_provider_credentials, is_valid_api_key};
use crate::sse_services::key_access::{enforce_key_access, get_key_access_context};
use crate::sse_services::model::{get_combo_models, get_model_info};
use std::future::Future;
use std::pin::Pin;

pub fn module_name() -> &'static str {
    "src/sse/handlers/tts.js"
}

/// `CREDENTIALED_PROVIDERS` asal: serviceKinds ⊇ tts && !noAuth && ttsConfig.authType !== "none".
fn is_credentialed_tss_provider(provider: &str) -> bool {
    let Some(def) = crate::registry::by_id(provider) else {
        return false;
    };
    let kinds = def.get("serviceKinds").and_then(|v| v.as_arr());
    let has_tts = kinds.map(|a| a.iter().any(|k| k.as_str() == Some("tts"))).unwrap_or(false);
    let no_auth = def.get("noAuth").and_then(|v| v.as_bool()) == Some(true);
    let tts_auth_none = def.jget(&["ttsConfig", "authType"]).and_then(|v| v.as_str()) == Some("none");
    has_tts && !no_auth && !tts_auth_none
}

pub(crate) fn raw_to_response(status: u16, headers: &[(String, String)], body: Vec<u8>) -> Response {
    let mut resp = (
        axum::http::StatusCode::from_u16(status).unwrap_or(axum::http::StatusCode::BAD_GATEWAY),
        body,
    )
        .into_response();
    for (k, v) in headers {
        if let (Ok(name), Ok(val)) = (
            axum::http::HeaderName::from_bytes(k.as_bytes()),
            axum::http::HeaderValue::from_str(v),
        ) {
            resp.headers_mut().insert(name, val);
        }
    }
    resp
}

fn err_axum(status: u16, message: &str) -> Response {
    raw_to_response(status, &[("Content-Type".into(), "application/json".into())], serde_json::to_vec(&create_error_result(status, message, None, None).response.body).unwrap_or_default())
}

fn unavailable_axum(status: u16, message: &str) -> Response {
    let u = crate::open_sse_utils_error::unavailable_response(status, message, "", "", None);
    let mut resp = (axum::http::StatusCode::from_u16(u.status).unwrap_or(axum::http::StatusCode::SERVICE_UNAVAILABLE), Json(u.body)).into_response();
    for (k, v) in &u.headers {
        if let (Ok(name), Ok(val)) = (axum::http::HeaderName::from_bytes(k.as_bytes()), axum::http::HeaderValue::from_str(v)) {
            resp.headers_mut().insert(name, val);
        }
    }
    resp
}

pub async fn handle_single_model_tts_inner(
    db: &DbPool,
    body: &Value,
    model_str: &str,
    response_format: &str,
    language: &str,
    style: &str,
) -> Result<Response, String> {
    let info = get_model_info(db, model_str).await.map_err(|e| e.to_string())?;
    let (Some(provider), Some(model)) = (info.provider.clone(), info.model.clone()) else {
        return Ok(err_axum(400, "Invalid model format"));
    };
    tracing::info!("[ROUTING] Provider: {provider}, Voice: {model}");
    let input = body.get("input").and_then(Value::as_str).unwrap_or("");
    if !is_credentialed_tss_provider(&provider) {
        let result = handle_tts_core(&HandleTtsArgs {
            provider: &provider,
            model: Some(&model),
            input: Some(input),
            credentials: None,
            response_format: Some(response_format),
            language: Some(language),
            style: Some(style),
            options: None,
        })
        .await;
        if result.success {
            return Ok(raw_to_response(result.status, &result.headers, result.body));
        }
        return Ok(err_axum(if result.status == 0 { 502 } else { result.status }, result.error.as_deref().unwrap_or("TTS failed")));
    }
    let mut exclude: Vec<String> = Vec::new();
    let mut exclude_set: HashSet<String> = HashSet::new();
    let mut last_error: Option<String> = None;
    let mut last_status: Option<u16> = None;
    loop {
        let auth_type = if provider == "xai" { Some("apikey") } else { None };
        let credentials = get_provider_credentials(db, &provider, &exclude, Some(&model), auth_type).await.map_err(|e| e.to_string())?;
        if let Some(c) = &credentials {
            if let Some((status, message, ra, ra_h)) = all_rate_limited_fields(c, &last_error, last_status, &format!("[{provider}/{model}]")) {
                let u = crate::open_sse_utils_error::unavailable_response(status, &message, &ra, &ra_h, None);
                let mut resp = (axum::http::StatusCode::from_u16(u.status).unwrap_or(axum::http::StatusCode::SERVICE_UNAVAILABLE), Json(u.body)).into_response();
                for (k, v) in &u.headers {
                    if let (Ok(n), Ok(vv)) = (axum::http::HeaderName::from_bytes(k.as_bytes()), axum::http::HeaderValue::from_str(v)) { resp.headers_mut().insert(n, vv); }
                }
                return Ok(resp);
            }
        }
        let Some(credentials) = credentials else {
            if exclude_set.is_empty() && provider == "ollama-local" {
                let result = handle_tts_core(&HandleTtsArgs { provider: &provider, model: Some(&model), input: Some(input), credentials: None, response_format: Some(response_format), language: Some(language), style: Some(style), options: None }).await;
                if result.success { return Ok(raw_to_response(result.status, &result.headers, result.body)); }
                return Ok(err_axum(if result.status == 0 { 502 } else { result.status }, result.error.as_deref().unwrap_or("TTS failed")));
            }
            if exclude_set.is_empty() {
                return Ok(err_axum(400, &format!("No credentials for provider: {provider}")));
            }
            return Ok(err_axum(last_status.unwrap_or(503), last_error.as_deref().unwrap_or("All accounts unavailable")));
        };
        let conn_id = credentials.get("connectionId").and_then(Value::as_str).unwrap_or("").to_string();
        let conn_name = credentials.get("connectionName").and_then(Value::as_str).unwrap_or("").to_string();
        tracing::info!("Using {provider} account: {conn_name}");
        let result = handle_tts_core(&HandleTtsArgs {
            provider: &provider,
            model: Some(&model),
            input: Some(input),
            credentials: Some(&credentials),
            response_format: Some(response_format),
            language: Some(language),
            style: Some(style),
            options: Some(body),
        })
        .await;
        if result.success {
            clear_account_error(db, &conn_id, &credentials, Some(&model)).await;
            return Ok(raw_to_response(result.status, &result.headers, result.body));
        }
        let status = if result.status == 0 { 502 } else { result.status };
        let error_text = result.error.clone().unwrap_or_else(|| "TTS failed".to_string());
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

struct TtsComboHandler {
    db: DbPool,
    response_format: String,
    language: String,
    style: String,
}
impl ComboModelHandler for TtsComboHandler {
    fn handle_single_model(&self, body: &Value, model_str: &str, _force_non_streaming: bool) -> Pin<Box<dyn Future<Output = Result<ComboResponse, String>> + Send + 'static>> {
        let db = self.db.clone();
        let body = body.clone();
        let model_str = model_str.to_string();
        let rf = self.response_format.clone();
        let lang = self.language.clone();
        let style = self.style.clone();
        Box::pin(async move {
            let resp = handle_single_model_tts_inner(&db, &body, &model_str, &rf, &lang, &style).await?;
            let status = resp.status().as_u16();
            let bytes = axum::body::to_bytes(resp.into_body(), crate::open_sse_config_runtime_config::MAX_BUFFER_BODY_BYTES).await.map_err(|e| { tracing::error!("[TTS] upstream response body unreadable or over limit: {e}"); format!("Upstream response unreadable: {e}") })?;
            let parsed: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            Ok(ComboResponse { status, status_text: String::new(), headers: vec![], body: Some(parsed), sse_chunks: None, live_stream: None })
        })
    }
}

pub async fn handle_tts_with_db(db: &DbPool, headers: &HeaderMap, raw_body: &[u8], _endpoint: &str, query: &HashMap<String, String>) -> Response {
    let body: Value = match serde_json::from_slice::<Value>(raw_body) {
        Ok(v) if v.is_object() => v,
        _ => return err_axum(400, "Invalid JSON body"),
    };
    let model_str = body.get("model").and_then(Value::as_str).unwrap_or("").to_string();
    let response_format = query.get("response_format").cloned().or_else(|| body.get("response_format").and_then(Value::as_str).map(str::to_string)).unwrap_or_else(|| "mp3".to_string());
    let language = body.get("language").and_then(Value::as_str).unwrap_or("").to_string();
    let style = body.get("style").and_then(Value::as_str).unwrap_or("").to_string();
    tracing::info!("[TTS] POST | {model_str} | format={response_format}");
    let settings = match settingsRepo::get_settings(db).await { Ok(s) => s, Err(_) => return err_axum(500, "Internal Server Error") };
    if settings.get("requireApiKey").and_then(Value::as_bool) == Some(true) {
        let Some(api_key) = extract_api_key(headers) else { return err_axum(401, "Missing API key") };
        match is_valid_api_key(db, &api_key).await { Ok(true) => {}, Ok(false) => return err_axum(401, "Invalid API key"), Err(_) => return err_axum(500, "Internal Server Error") }
    }
    if model_str.is_empty() { return err_axum(400, "Missing model"); }
    if body.get("input").map(|v| v.is_null()).unwrap_or(true) { return err_axum(400, "Missing required field: input"); }
    let mut key_ctx = match get_key_access_context(db, headers, None).await { Ok(c) => c, Err(_) => return err_axum(500, "Internal Server Error") };
    match enforce_key_access(db, key_ctx.as_mut(), &model_str).await {
        Ok(Some(denied)) => return denied.to_axum(),
        Ok(None) => {}
        Err(_) => return err_axum(500, "Internal Server Error"),
    }
    let combo_models = match get_combo_models(db, &model_str).await { Ok(c) => c, Err(_) => return err_axum(500, "Internal Server Error") };
    if let Some(combo_models) = combo_models {
        let strategies = settings.get("comboStrategies").cloned().unwrap_or(json!({}));
        let strategy = strategies.get(&model_str).and_then(|s| s.get("fallbackStrategy")).and_then(Value::as_str).map(str::to_string).or_else(|| settings.get("comboStrategy").and_then(Value::as_str).map(str::to_string)).unwrap_or_else(|| "fallback".to_string());
        let sticky = settings.get("comboStickyRoundRobinLimit").cloned();
        tracing::info!("[TTS] Combo \"{model_str}\" with {} models (strategy: {strategy})", combo_models.len());
        let handler = TtsComboHandler { db: db.clone(), response_format: response_format.clone(), language: language.clone(), style: style.clone() };
        let options = HandleComboOptions { combo_name: Some(model_str.clone()), combo_strategy: Some(strategy), combo_sticky_limit: sticky.unwrap_or(json!(1)), ..Default::default() };
        let mut log = ComboLog::noop();
        let result = handle_combo_chat(&body, &combo_models, &handler, &mut log, &options, None).await;
        if let Some(b) = result.body {
            let mut resp = (axum::http::StatusCode::from_u16(result.status).unwrap_or(axum::http::StatusCode::BAD_GATEWAY), Json(b)).into_response();
            for (k, v) in &result.headers { if let (Ok(n), Ok(vv)) = (axum::http::HeaderName::from_bytes(k.as_bytes()), axum::http::HeaderValue::from_str(v)) { resp.headers_mut().insert(n, vv); } }
            return resp;
        }
        if let Some(chunks) = result.sse_chunks {
            let bytes: Vec<u8> = chunks.into_iter().flatten().collect();
            return raw_to_response(result.status, &result.headers, bytes);
        }
        return err_axum(if result.status == 0 { 502 } else { result.status }, "TTS failed");
    }
    match handle_single_model_tts_inner(db, &body, &model_str, &response_format, &language, &style).await {
        Ok(r) => r,
        Err(_) => err_axum(500, "Internal Server Error"),
    }
}

pub async fn handle_tts(State(state): State<crate::AppState>, headers: HeaderMap, Query(query): Query<HashMap<String, String>>, body: Bytes) -> Response {
    handle_tts_with_db(&state.db, &headers, &body, "/v1/audio/speech", &query).await
}
