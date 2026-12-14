//! Port dari `src/sse/handlers/stt.js` (`handleStt`).
//! ponytail: multipart diparse manual (axum tanpa feature multipart) —
//! field teks + file pertama dipertahankan; `resolveConnectionProxyConfig`
//! adalah stub — `build_proxy_options` membaca field legacy providerSpecificData
//! (pola quota recovery batch ini) dan mengembalikan `ProxyOptions::from_json`.
//! ponytail: `get_provider_credentials` tidak mengembalikan `allRateLimited`.

#![allow(dead_code)]

use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use axum::{
    body::Bytes,
    extract::State,
    http::HeaderMap,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

use crate::db::driver::DbPool;
use crate::db::repos::{aliasRepo, settingsRepo};
use crate::open_sse_handlers_codex_stt_audio::SttFile;
use crate::open_sse_handlers_stt_core::{
    handle_stt_core, resolve_model_transport, FormData, HandleSttParams,
};
use crate::open_sse_utils_error::create_error_result;
use crate::open_sse_utils_proxy_fetch::ProxyOptions;
use crate::sse_handlers::embeddings::{
    clear_account_error, credentials_retry_after_pub, mark_account_unavailable,
};
use crate::sse_handlers::tts::raw_to_response;
use crate::sse_services::auth::{extract_api_key, get_provider_credentials, is_valid_api_key};
use crate::sse_services::key_access::{enforce_key_access_resolved, get_key_access_context};
use crate::sse_services::model::get_model_info;
use crate::sse_services::token_refresh::check_and_refresh_token;

pub fn module_name() -> &'static str {
    "src/sse/handlers/stt.js"
}

fn err_axum(status: u16, message: &str) -> Response {
    raw_to_response(status, &[("Content-Type".into(), "application/json".into())], serde_json::to_vec(&create_error_result(status, message, None, None).response.body).unwrap_or_default())
}

/// `CREDENTIALED_PROVIDERS` asal: serviceKinds ⊇ stt && !noAuth && sttConfig.authType !== "none".
fn is_credentialed_stt_provider(provider: &str) -> bool {
    let Some(def) = crate::registry::by_id(provider) else { return false };
    let has_stt = def.get("serviceKinds").and_then(|v| v.as_arr()).map(|a| a.iter().any(|k| k.as_str() == Some("stt"))).unwrap_or(false);
    let no_auth = def.get("noAuth").and_then(|v| v.as_bool()) == Some(true);
    let none_auth = def.jget(&["sttConfig", "authType"]).and_then(|v| v.as_str()) == Some("none");
    has_stt && !no_auth && !none_auth
}

async fn resolve_custom_model_transport(db: &DbPool, provider: &str, model: &str) -> Option<String> {
    let custom = aliasRepo::get_custom_models(db).await.ok()?;
    for c in &custom {
        if c.get("type").and_then(Value::as_str) != Some("stt") { continue; }
        if c.get("providerAlias").and_then(Value::as_str) != Some(provider) { continue; }
        if c.get("id").and_then(Value::as_str) != Some(model) { continue; }
        if let Some(t) = c.get("transport").and_then(Value::as_str) {
            let t = t.trim();
            if !t.is_empty() { return Some(t.to_string()); }
        }
    }
    None
}

/// `resolveConnectionProxyConfig(psd)` seam lokal (legacy fields).
fn build_proxy_options(credentials: &Value) -> Option<ProxyOptions> {
    let psd = credentials.get("_connection").and_then(|c| c.get("providerSpecificData")).filter(|v| v.is_object())
        .or_else(|| credentials.get("providerSpecificData").filter(|v| v.is_object()));
    psd.map(|p| ProxyOptions::from_json(Some(p)))
}

/// Parse multipart manual: teks + file. `Err` padanan throw `request.formData()`.
pub fn parse_multipart(content_type: &str, body: &[u8]) -> Result<FormData, String> {
    let boundary = content_type.split("boundary=").nth(1).map(|s| s.trim().trim_matches('"').to_string())
        .ok_or_else(|| "missing boundary".to_string())?;
    let delim = format!("--{boundary}");
    let text = String::from_utf8_lossy(body);
    // Operasi pada bytes untuk file biner: pecah per delim di level byte.
    let body_str = text.as_ref();
    let mut form = FormData::default();
    for part in body_str.split(&delim) {
        let part = part.trim_start_matches(['\r', '\n']);
        if part.is_empty() || part.starts_with("--") { continue; }
        let Some(sep) = part.find("\r\n\r\n").or_else(|| part.find("\n\n")) else { continue };
        let (headers, raw_value) = part.split_at(sep);
        let value = raw_value.trim_start_matches(['\r', '\n']).trim_end_matches(['\r', '\n']);
        let mut name: Option<String> = None;
        let mut filename: Option<String> = None;
        let mut ctype = "application/octet-stream".to_string();
        for line in headers.lines() {
            let lower = line.to_lowercase();
            if lower.starts_with("content-disposition:") {
                for seg in line.split(';') {
                    let seg = seg.trim();
                    if let Some(v) = seg.strip_prefix("name=") { name = Some(v.trim_matches('"').to_string()); }
                    if let Some(v) = seg.strip_prefix("filename=") { filename = Some(v.trim_matches('"').to_string()); }
                }
            } else if lower.starts_with("content-type:") {
                ctype = line.split(':').nth(1).map(|s| s.trim().to_string()).unwrap_or(ctype);
            }
        }
        let Some(name) = name else { continue };
        if let Some(fname) = filename {
            if form.file.is_none() && name == "file" {
                form.fields.push((name.clone(), fname.clone()));
                form.file = Some(SttFile::new(value.as_bytes().to_vec(), fname, ctype));
                continue;
            }
            if form.file.is_none() { form.file = Some(SttFile::new(value.as_bytes().to_vec(), fname, ctype)); continue; }
        }
        form.fields.push((name, value.to_string()));
    }
    Ok(form)
}

struct SttOutcome {
    status: u16,
    error: Option<String>,
    response: Option<Response>,
}

fn core_outcome_to_response(status: u16, error: Option<String>, response: Option<Response>) -> SttOutcome {
    SttOutcome { status, error, response }
}

async fn call_stt_core(
    provider: &str,
    model: &str,
    form_data: &FormData,
    credentials: Option<Value>,
    stt_config: Option<Value>,
    transport: Option<String>,
    cancelled: Arc<AtomicBool>,
    proxy_options: Option<ProxyOptions>,
) -> SttOutcome {
    let params = HandleSttParams {
        provider: provider.to_string(),
        model: model.to_string(),
        form_data: form_data.clone(),
        credentials,
        stt_config,
        transport,
        cancelled,
        proxy_options,
    };
    match handle_stt_core(params).await {
        Ok(r) => {
            let mut resp = (axum::http::StatusCode::from_u16(r.response.status).unwrap_or(axum::http::StatusCode::OK), r.response.body).into_response();
            for (k, v) in &r.response.headers {
                if let (Ok(n), Ok(vv)) = (axum::http::HeaderName::from_bytes(k.as_bytes()), axum::http::HeaderValue::from_str(v)) { resp.headers_mut().insert(n, vv); }
            }
            core_outcome_to_response(r.response.status, None, Some(resp))
        }
        Err(e) => core_outcome_to_response(e.status, Some(e.error.clone()), Some({
            let mut resp = (axum::http::StatusCode::from_u16(e.status).unwrap_or(axum::http::StatusCode::BAD_GATEWAY), Json(e.response.body)).into_response();
            for (k, v) in &e.response.headers { if let (Ok(n), Ok(vv)) = (axum::http::HeaderName::from_bytes(k.as_bytes()), axum::http::HeaderValue::from_str(v)) { resp.headers_mut().insert(n, vv); } }
            resp
        })),
    }
}

pub async fn handle_stt_with_db(db: &DbPool, headers: &HeaderMap, raw_body: &[u8], cancelled: Arc<AtomicBool>) -> Response {
    let content_type = headers.get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let form_data = match parse_multipart(&content_type, raw_body) {
        Ok(f) => f,
        Err(_) => return err_axum(400, "Invalid multipart form data"),
    };
    let model_str = form_data.get("model").unwrap_or_default();
    tracing::info!("[STT] POST /v1/audio/transcriptions | {model_str}");
    let settings = match settingsRepo::get_settings(db).await { Ok(s) => s, Err(_) => return err_axum(500, "Internal Server Error") };
    if settings.get("requireApiKey").and_then(Value::as_bool) == Some(true) {
        let Some(k) = extract_api_key(headers) else { return err_axum(401, "Missing API key") };
        match is_valid_api_key(db, &k).await { Ok(true) => {}, Ok(false) => return err_axum(401, "Invalid API key"), Err(_) => return err_axum(500, "Internal Server Error") }
    }
    if model_str.is_empty() { return err_axum(400, "Missing model"); }
    if form_data.file().is_none() { return err_axum(400, "Missing required field: file"); }
    let info = match get_model_info(db, &model_str).await { Ok(i) => i, Err(_) => return err_axum(500, "Internal Server Error") };
    let (Some(provider), Some(model)) = (info.provider.clone(), info.model.clone()) else { return err_axum(400, "Invalid model format"); };
    if provider == "codex" && model != "transcribe" { return err_axum(400, "Use model cx/transcribe for Codex STT"); }
    let mut key_ctx = match get_key_access_context(db, headers, None).await { Ok(c) => c, Err(_) => return err_axum(500, "Internal Server Error") };
    match enforce_key_access_resolved(db, key_ctx.as_mut(), &model_str, Some(&provider), Some(&model)).await { Ok(Some(d)) => return d.to_axum(), Ok(None) => {}, Err(_) => return err_axum(500, "Internal Server Error") }
    tracing::info!("[ROUTING] Provider: {provider}, Model: {model}");
    let custom_transport = resolve_custom_model_transport(db, &provider, &model).await;
    let transport = custom_transport.or_else(|| resolve_model_transport(&provider, &model));
    let stt_config = crate::registry::by_id(&provider).and_then(|d| d.get("sttConfig")).map(|v| match v {
        crate::registry::Value::Obj(_) => {
            // Konversi subset: baseUrl/authType/authHeader/format ke serde_json object.
            let mut m = serde_json::Map::new();
            for k in ["baseUrl", "authType", "authHeader", "format"] {
                if let Some(s) = v.get(k).and_then(|x| x.as_str()) { m.insert(k.to_string(), Value::String(s.to_string())); }
            }
            Value::Object(m)
        }
        _ => Value::Null,
    });

    if !is_credentialed_stt_provider(&provider) {
        let outcome = call_stt_core(&provider, &model, &form_data, None, stt_config, transport, cancelled, None).await;
        if let Some(r) = outcome.response { return r; }
        return err_axum(if outcome.status == 0 { 502 } else { outcome.status }, outcome.error.as_deref().unwrap_or("STT failed"));
    }

    let is_xai = provider == "xai";
    let is_codex = provider == "codex";
    let mut exclude: Vec<String> = Vec::new();
    let mut exclude_set: HashSet<String> = HashSet::new();
    let mut last_error: Option<String> = None;
    let mut last_status: Option<u16> = None;
    loop {
        let auth_type = if is_xai { Some("apikey") } else { None };
        let credentials = match get_provider_credentials(db, &provider, &exclude, Some(&model), auth_type).await { Ok(c) => c, Err(_) => return err_axum(500, "Internal Server Error") };
        let Some(mut credentials) = credentials else {
            if let Some(msg) = &last_error {
                let status = last_status.unwrap_or(503);
                let (ra, ra_h) = credentials_retry_after_pub(db, &provider).await;
                let u = crate::open_sse_utils_error::unavailable_response(status, &format!("[{provider}/{model}] {msg}"), &ra, &ra_h, None);
                let mut resp = (axum::http::StatusCode::from_u16(u.status).unwrap_or(axum::http::StatusCode::SERVICE_UNAVAILABLE), Json(u.body)).into_response();
                for (k, v) in &u.headers { if let (Ok(n), Ok(vv)) = (axum::http::HeaderName::from_bytes(k.as_bytes()), axum::http::HeaderValue::from_str(v)) { resp.headers_mut().insert(n, vv); } }
                return resp;
            }
            if exclude_set.is_empty() { return err_axum(400, &format!("No credentials for provider: {provider}")); }
            return err_axum(last_status.unwrap_or(503), last_error.as_deref().unwrap_or("All accounts unavailable"));
        };
        let conn_id = credentials.get("connectionId").and_then(Value::as_str).unwrap_or("").to_string();
        let conn_name = credentials.get("connectionName").and_then(Value::as_str).unwrap_or("").to_string();
        tracing::info!("Using {provider} account: {conn_name}");

        let outcome: SttOutcome = {
            let mut creds = credentials.clone();
            if is_codex { creds = check_and_refresh_token(db, &provider, &creds, false).await; }
            let proxy = if is_codex || is_xai { build_proxy_options(&creds) } else { None };
            let mut oc = call_stt_core(&provider, &model, &form_data, Some(creds.clone()), stt_config.clone(), transport.clone(), cancelled.clone(), proxy).await;
            if is_codex && oc.status == 401 && creds.get("refreshToken").and_then(Value::as_str).map(|s| !s.is_empty()).unwrap_or(false) && !cancelled.load(std::sync::atomic::Ordering::SeqCst) {
                let previous = creds.get("accessToken").cloned();
                let refreshed = check_and_refresh_token(db, &provider, &creds, true).await;
                if refreshed.get("accessToken") != previous.as_ref() {
                    credentials = refreshed.clone();
                    let proxy2 = build_proxy_options(&refreshed);
                    oc = call_stt_core(&provider, &model, &form_data, Some(refreshed), stt_config.clone(), transport.clone(), cancelled.clone(), proxy2).await;
                } else {
                    credentials = creds;
                }
            } else {
                credentials = creds;
            }
            oc
        };
        if outcome.error.is_none() {
            if is_codex { clear_account_error(db, &conn_id, &credentials, Some(&model)).await; }
            if let Some(r) = outcome.response { return r; }
            return err_axum(502, "STT failed");
        }
        if cancelled.load(std::sync::atomic::Ordering::SeqCst) { return err_axum(504, "Transcription cancelled"); }
        if is_codex && [400, 413, 504].contains(&outcome.status) {
            if let Some(r) = outcome.response { return r; }
            return err_axum(outcome.status, outcome.error.as_deref().unwrap_or("STT failed"));
        }
        if is_xai && [400, 413, 415, 422, 504].contains(&outcome.status) {
            if let Some(r) = outcome.response { return r; }
            return err_axum(outcome.status, outcome.error.as_deref().unwrap_or("STT failed"));
        }
        let error_text = outcome.error.clone().unwrap_or_else(|| "STT failed".to_string());
        if mark_account_unavailable(db, &conn_id, outcome.status, &error_text, Some(&provider), Some(&model), None).await {
            if exclude_set.insert(conn_id.clone()) { exclude.push(conn_id); }
            last_error = Some(error_text); last_status = Some(outcome.status);
            continue;
        }
        if let Some(r) = outcome.response { return r; }
        return err_axum(outcome.status, &error_text);
    }
}

pub async fn handle_stt(State(state): State<crate::AppState>, headers: HeaderMap, body: Bytes) -> Response {
    handle_stt_with_db(&state.db, &headers, &body, Arc::new(AtomicBool::new(false))).await
}
