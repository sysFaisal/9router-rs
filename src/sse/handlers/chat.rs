//! Port MVP dari 9router `src/sse/handlers/chat.js`.
//! JS name mapping: handleChat -> handle_chat, handleSingleModelChat ->
//! handle_single_model_chat, stripModelContextMarker ->
//! strip_model_context_marker, errorResponse -> error_response.
//!
//! ponytail: SKIP eksplisit di MVP (belum diport, jangan setengah jalan):
//! keyAccess (per-key ACL), bypass naming/warmup, session identity,
//! combo strategies fusion/smart/sticky + capacity-adapter augmentation
//! (combo MVP = fallback sekuensial sederhana antar member),
//! checkAndRefreshToken/token refresh proaktif, projectId antigravity/
//! gemini-cli, markAccountUnavailable/clearAccountError (model lock),
//! request
//! logging/usage detail, anthropic-beta header forwarding (cloaking).
//! Fallback akun di MVP hanya mengulang kredensial berikutnya untuk
//! status retryable (401/403/429/5xx) tanpa mengunci akun di DB.

#![allow(dead_code)]

use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

use crate::db::driver::DbPool;
use crate::open_sse_handlers::chat_core::{handle_chat_core, TokenSaverOptions};
use crate::sse_services::auth::{extract_api_key, get_provider_credentials, is_valid_api_key, mask_key};
use crate::sse_services::token_refresh::check_and_refresh_token;
use crate::sse_services::model::{get_combo_models, get_model_info};

/// `errorResponse(status, message)` gaya asal: `{"error": message}`.
fn error_response(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

/// `stripModelContextMarker(modelStr)` (modelMarkers.js): trim, potong suffix
/// `[1m]` (case-insensitive) hanya bila cocok di akhir; selain itu kembalikan
/// string asal apa adanya. Mengembalikan (model, marker lowercase tanpa bracket).
pub fn strip_model_context_marker(model_str: &str) -> (String, Option<String>) {
    let trimmed = model_str.trim();
    if trimmed.len() >= 4 && trimmed[trimmed.len() - 4..].eq_ignore_ascii_case("[1m]") {
        let marker = trimmed[trimmed.len() - 3..trimmed.len() - 1].to_lowercase();
        return (trimmed[..trimmed.len() - 4].to_string(), Some(marker));
    }
    (model_str.to_string(), None)
}

fn is_retryable(status: StatusCode) -> bool {
    status == StatusCode::UNAUTHORIZED
        || status == StatusCode::FORBIDDEN
        || status == StatusCode::TOO_MANY_REQUESTS
        || status.is_server_error()
}

/// Axum handler untuk route `/v1/chat/completions` (koordinator mendaftarkan
/// di proxy router dengan State<AppState>).
pub async fn handle_chat(
    State(state): State<crate::AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    handle_chat_with_db(&state.db, &headers, &body, "/v1/chat/completions").await
}

/// Inti `handleChat(request)` MVP. `endpoint` diteruskan ke chatCore untuk
/// detectFormat (openai-responses/claude -> Err unsupported_format eksplisit).
pub async fn handle_chat_with_db(
    db: &DbPool,
    headers: &HeaderMap,
    raw_body: &[u8],
    endpoint: &str,
) -> Response {
    handle_chat_with_db_and_raw_headers(db, headers, raw_body, endpoint, None).await
}

/// Inti `handleChat(request)` MVP dengan raw headers klien (padanan
/// `clientRawRequest` asal). `raw_headers` diteruskan ke `handle_chat_core`
/// persis (`credentials.rawHeaders = clientRawRequest.headers`, chatCore.js:183);
/// None = headers kosong.
pub async fn handle_chat_with_db_and_raw_headers(
    db: &DbPool,
    headers: &HeaderMap,
    raw_body: &[u8],
    endpoint: &str,
    raw_headers: Option<Value>,
) -> Response {
    let mut body: Value = match serde_json::from_slice::<Value>(raw_body) {
        Ok(v) if v.is_object() => v,
        _ => {
            tracing::warn!("[CHAT] Invalid JSON body");
            return error_response(StatusCode::BAD_REQUEST, "Invalid JSON body");
        }
    };

    // Marker [1m]: hanya annotation sisi client; capability dibawa header
    // anthropic-beta yang diteruskan apa adanya oleh jalur cloaking (belum MVP).
    let (model_str, _context_marker) = match body.get("model").and_then(Value::as_str) {
        Some(m) => strip_model_context_marker(m),
        None => (String::new(), None),
    };
    if body.get("model").and_then(Value::as_str).is_some() {
        body["model"] = Value::String(model_str.clone());
    }

    let settings = match crate::db::repos::settingsRepo::get_settings(db).await {
        Ok(s) => s,
        Err(e) => {
            tracing::error!("[CHAT] getSettings failed: {e}");
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error");
        }
    };

    // `getSettings()` asal dibaca sekali di handleChat dan diteruskan ke
    // handleSingleModelChat -> handleChatCore (rtkEnabled dst.).
    let saver = TokenSaverOptions {
        rtk_enabled: settings.get("rtkEnabled").and_then(Value::as_bool).unwrap_or(false),
        headroom_enabled: settings.get("headroomEnabled").and_then(Value::as_bool).unwrap_or(false),
        headroom_url: settings
            .get("headroomUrl")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        headroom_compress_user_messages: settings
            .get("headroomCompressUserMessages")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        headroom_timeout_ms: settings.get("headroomTimeoutMs").and_then(Value::as_u64),
        caveman_enabled: settings.get("cavemanEnabled").and_then(Value::as_bool).unwrap_or(false),
        caveman_level: Some(
            settings
                .get("cavemanLevel")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("full")
                .to_string(),
        ),
        ponytail_enabled: settings.get("ponytailEnabled").and_then(Value::as_bool).unwrap_or(false),
        ponytail_level: Some(
            settings
                .get("ponytailLevel")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("full")
                .to_string(),
        ),
        custom_prompt_enabled: settings.get("customPromptEnabled").and_then(Value::as_bool).unwrap_or(false),
        custom_prompt: settings.get("customPrompt").and_then(Value::as_str).map(str::to_string),
        rea_allow_enabled: settings.get("reaAllowEnabled").and_then(Value::as_bool).unwrap_or(false),
        pxpipe_enabled: settings.get("pxpipeEnabled").and_then(Value::as_bool).unwrap_or(false),
        pxpipe_min_chars: settings.get("pxpipeMinChars").and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok()),
        pxpipe_timeout_ms: settings.get("pxpipeTimeoutMs").and_then(Value::as_u64),
    };

    let api_key = extract_api_key(headers);
    match (headers.get("Authorization"), &api_key) {
        (Some(_), Some(key)) => tracing::debug!("[AUTH] API Key: {}", mask_key(key)),
        _ => tracing::debug!("[AUTH] No API key provided (local mode)"),
    }

    if settings.get("requireApiKey").and_then(Value::as_bool) == Some(true) {
        let Some(key) = &api_key else {
            tracing::warn!("[AUTH] Missing API key (requireApiKey=true)");
            return error_response(StatusCode::UNAUTHORIZED, "Missing API key");
        };
        match is_valid_api_key(db, key).await {
            Ok(true) => {}
            Ok(false) => {
                tracing::warn!("[AUTH] Invalid API key (requireApiKey=true)");
                return error_response(StatusCode::UNAUTHORIZED, "Invalid API key");
            }
            Err(e) => {
                tracing::error!("[AUTH] validateApiKey failed: {e}");
                return error_response(StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error");
            }
        }
    }

    if model_str.is_empty() {
        tracing::warn!("[CHAT] Missing model");
        return error_response(StatusCode::BAD_REQUEST, "Missing model");
    }

    // Combo MVP: fallback sekuensial sederhana (strategi fusion/smart/sticky
    // dan capacity-adapter SKIP — lihat doc modul).
    match get_combo_models(db, &model_str).await {
        Ok(Some(models)) => {
            tracing::info!("[CHAT] Combo \"{model_str}\" with {} models (strategy: fallback-sequential MVP)", models.len());
            let mut last: Option<Response> = None;
            for member in &models {
                let resp = handle_single_model_chat(db, &body, member, endpoint, 0, &saver, raw_headers.as_ref()).await;
                if resp.status().is_success() {
                    return resp;
                }
                last = Some(resp);
            }
            return last.unwrap_or_else(|| {
                error_response(StatusCode::BAD_REQUEST, "Invalid model format")
            });
        }
        Ok(None) => {}
        Err(e) => {
            tracing::error!("[CHAT] getComboModels failed: {e}");
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error");
        }
    }

    handle_single_model_chat(db, &body, &model_str, endpoint, 0, &saver, raw_headers.as_ref()).await
}

/// `handleSingleModelChat()` MVP. `depth` adalah batas nesting combo.
pub async fn handle_single_model_chat(
    db: &DbPool,
    body: &Value,
    model_str: &str,
    endpoint: &str,
    depth: usize,
    saver: &TokenSaverOptions,
    raw_headers: Option<&Value>,
) -> Response {
    let info = match get_model_info(db, model_str).await {
        Ok(info) => info,
        Err(e) => {
            tracing::error!("[CHAT] getModelInfo failed: {e}");
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error");
        }
    };

    let (Some(provider), Some(model)) = (info.provider.clone(), info.model.clone()) else {
        // Provider null: bisa jadi nested combo.
        if depth < 3 {
            if let Ok(Some(models)) = get_combo_models(db, model_str).await {
                let mut last: Option<Response> = None;
                for member in &models {
                    // ponytail: boxing untuk nested-combo recursion (depth < 3).
                    let resp = Box::pin(handle_single_model_chat(db, body, member, endpoint, depth + 1, saver, raw_headers)).await;
                    if resp.status().is_success() {
                        return resp;
                    }
                    last = Some(resp);
                }
                if let Some(resp) = last {
                    return resp;
                }
            }
        }
        tracing::warn!("[CHAT] Invalid model format: {model_str}");
        return error_response(StatusCode::BAD_REQUEST, "Invalid model format");
    };

    // Account fallback loop MVP: coba kredensial berikutnya untuk status
    // retryable. ponytail: markAccountUnavailable/clearAccountError (model
    // lock di DB) belum diport — kegagalan tidak mengunci akun.
    // Token direfresh proaktif sebelum dispatch (checkAndRefreshToken asal):
    // tanpa ini accessToken OAuth yang kedaluwarsa dikirim apa adanya dan
    // upstream membalas 401 invalid credentials.
    let mut exclude_ids: Vec<String> = Vec::new();
    let mut last_response: Option<Response> = None;
    let mut last_status: Option<StatusCode> = None;
    let mut last_error: Option<String> = None;

    loop {
        let credentials = match get_provider_credentials(db, &provider, &exclude_ids, Some(&model), None).await {
            Ok(c) => c,
            Err(e) => {
                tracing::error!("[AUTH] getProviderCredentials failed: {e}");
                return error_response(StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error");
            }
        };
        let Some(credentials) = credentials else {
            if exclude_ids.is_empty() {
                tracing::warn!("[AUTH] No active credentials for provider: {provider}");
                return error_response(
                    StatusCode::NOT_FOUND,
                    &format!("No active credentials for provider: {provider}"),
                );
            }
            if let Some(resp) = last_response.take() {
                return resp;
            }
            return error_response(
                last_status.unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
                last_error.as_deref().unwrap_or("All accounts unavailable"),
            );
        };

        let conn_id = credentials
            .get("connectionId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let mut upstream_body = body.clone();
        if let Some(obj) = upstream_body.as_object_mut() {
            obj.insert("model".to_string(), Value::String(format!("{provider}/{model}")));
        }

        let executor = crate::open_sse_executors::get_executor(&provider);
        // Asal: `checkAndRefreshToken(provider, credentials)` sebelum dispatch —
        // refresh bila expiresAt sudah lewat lead time; gagal refresh tetap
        // memakai kredensial tersimpan, error upstream tampil apa adanya.
        let credentials = check_and_refresh_token(db, &provider, &credentials, false).await;
        // Asal: `credentials.rawHeaders = clientRawRequest.headers` (chatCore.js:183).
        let mut credentials = credentials;
        if let Some(obj) = credentials.as_object_mut() {
            obj.insert(
                "rawHeaders".to_string(),
                raw_headers.cloned().unwrap_or_else(|| Value::Object(Default::default())),
            );
        }
        // ponytail: pending/usage tracking — jalur chat utama sebelumnya tidak
        // pernah mencatat usage (saveUsageStats hanya terpanggil dari
        // streamingHandler yang tidak terhubung), sehingga Usage selalu
        // statis. Sekarang pending ditandai sebelum dispatch dan usage
        // disimpan sesudah response sukses, persis chatCore.js asal.
        // Upgrade path: requestDetail (tab Details) bila jalur itu diprioritaskan.
        crate::db::repos::usageRepo::track_pending_request(&model, &provider, &conn_id, true, false);
        let result = handle_chat_core(
            &executor,
            &provider,
            &model,
            upstream_body,
            credentials,
            endpoint,
            saver.clone(),
        )
        .await;

        match result {
            Ok(resp) => {
                // ponytail: pending dibersihkan SESUDAH body selesai (callback
                // record_response_usage / jalur non-sukses di bawah), bukan di
                // sini. handle_chat_core mengembalikan Response sebelum body
                // streaming mengalir, jadi membersihkan di sini membuat
                // activeRequests selalu kosong selama stream berjalan dan
                // edge elektrik topology tidak pernah muncul. Asal membersihkan
                // di flush akhir stream (open-sse/utils/stream).
                let status = resp.status();
                if status.is_success() || !is_retryable(status) || conn_id.is_empty() || conn_id == "noauth" {
                    if status.is_success() {
                        let db_usage = db.clone();
                        let provider_c = provider.clone();
                        let model_c = model.clone();
                        let conn_c = conn_id.clone();
                        let endpoint_c = endpoint.to_string();
                        let pending_guard = PendingStreamGuard {
                            model: model.clone(),
                            provider: provider.clone(),
                            connection_id: conn_id.clone(),
                            armed: true,
                        };
                        return record_response_usage(
                            resp,
                            move |usage| async move {
                                crate::db::repos::usageRepo::track_pending_request(&model_c, &provider_c, &conn_c, false, false);
                                save_usage_stats_entry(
                                    &db_usage,
                                    &provider_c,
                                    &model_c,
                                    usage.as_ref(),
                                    Some(&conn_c),
                                    None,
                                    Some(&endpoint_c),
                                )
                                .await;
                            },
                            Some(pending_guard),
                        )
                        .await;
                    }
                    crate::db::repos::usageRepo::track_pending_request(&model, &provider, &conn_id, false, false);
                    return resp;
                }
                crate::db::repos::usageRepo::track_pending_request(&model, &provider, &conn_id, false, false);
                tracing::warn!(
                    "[FALLBACK] {provider}/{model} status {status} -> next account"
                );
                exclude_ids.push(conn_id);
                last_status = Some(status);
                last_error = Some(format!("{provider}/{model} failed with status {status}"));
                last_response = Some(resp);
            }
            Err(e) => {
                crate::db::repos::usageRepo::track_pending_request(&model, &provider, &conn_id, false, true);
                tracing::error!("[CHAT] handleChatCore failed for {provider}/{model}: {e}");
                return error_response(StatusCode::BAD_GATEWAY, &format!("{e}"));
            }
        }
    }
}

pub fn module_name() -> &'static str {
    "src/sse/handlers/chat.js"
}

/// `extractUsageFromResponse` lokal — mirror port di
/// open-sse/handlers/chatCore/requestDetail.rs, tetapi modul itu tidak
/// terdaftar di tree main.rs (chatCore lama tidak memakai file-file
/// chatCore/*.rs itu), jadi jalur hidup ini memakai salinan lokal.
/// ponytail: lompatkan ke modul requestDetail bila chatCore lama diganti.
fn extract_usage_from_response(response_body: Option<&Value>) -> Option<Value> {
    let response_body = response_body?;
    if !response_body.is_object() { return None; }
    let usage = response_body.get("usage")?;
    if usage.is_null() { return None; }
    let get = |k: &str| usage.get(k).cloned().filter(|v| !v.is_null());
    let mut m = serde_json::Map::new();
    if let Some(inp) = get("input_tokens") {
        let cached = get("cached_tokens")
            .or_else(|| usage.get("input_tokens_details").and_then(|d| d.get("cached_tokens")).cloned().filter(|v| !v.is_null()));
        m.insert("prompt_tokens".into(), inp);
        m.insert("completion_tokens".into(), get("output_tokens").unwrap_or(Value::Null));
        m.insert("cached_tokens".into(), cached.unwrap_or(Value::Null));
        m.insert("cache_creation_input_tokens".into(), get("cache_creation_input_tokens").unwrap_or(Value::Null));
        return Some(Value::Object(m));
    }
    if usage.get("prompt_tokens").is_some_and(|v| !v.is_null()) {
        m.insert("prompt_tokens".into(), get("prompt_tokens").unwrap_or(Value::Null));
        m.insert("completion_tokens".into(), get("completion_tokens").unwrap_or(Value::Null));
        m.insert("cached_tokens".into(), get("cached_tokens").unwrap_or(Value::Null));
        m.insert("cache_creation_input_tokens".into(), get("cache_creation_input_tokens").unwrap_or(Value::Null));
        return Some(Value::Object(m));
    }
    if let Some(md) = usage.get("usageMetadata") {
        let md_get = |k: &str| md.get(k).cloned().filter(|v| !v.is_null());
        m.insert("prompt_tokens".into(), md_get("promptTokenCount").unwrap_or(Value::Null));
        m.insert("completion_tokens".into(), md_get("candidatesTokenCount").unwrap_or(Value::Null));
        m.insert("cached_tokens".into(), md_get("cachedContentTokenCount").unwrap_or(Value::Null));
        m.insert("thoughts_tokens".into(), md_get("thoughtsTokenCount").unwrap_or(Value::Null));
        return Some(Value::Object(m));
    }
    if usage.get("prompt_eval_count").is_some() || usage.get("eval_count").is_some() {
        m.insert("prompt_tokens".into(), get("prompt_eval_count").unwrap_or(Value::Null));
        m.insert("completion_tokens".into(), get("eval_count").unwrap_or(Value::Null));
        m.insert("total_tokens".into(), get("total_tokens").unwrap_or(Value::Null));
        return Some(Value::Object(m));
    }
    Some(usage.clone())
}

/// `saveUsageStats` lokal — mirror port requestDetail.rs (lihat catatan di
/// atas) yang memanggil `usageRepo::save_request_usage`, yang di ujungnya
/// emit "update" ke stats emitter (sumber SSE /api/usage/stream).
async fn save_usage_stats_entry(
    db: &DbPool,
    provider: &str,
    model: &str,
    tokens: Option<&Value>,
    connection_id: Option<&str>,
    api_key: Option<&str>,
    endpoint: Option<&str>,
) {
    let Some(tokens) = tokens else { return };
    if !tokens.is_object() { return; }
    let tok = |keys: &[&str]| -> i64 {
        keys.iter().find_map(|k| tokens.get(*k)).and_then(Value::as_i64).unwrap_or(0)
    };
    if tok(&["input_tokens", "prompt_tokens"]) == 0 && tok(&["output_tokens", "completion_tokens"]) == 0 { return; }
    let normalized = json!({
        "prompt_tokens": tok(&["prompt_tokens", "input_tokens"]),
        "completion_tokens": tok(&["completion_tokens", "output_tokens"]),
        "cached_tokens": tok(&["cached_tokens", "cache_read_input_tokens"]),
        "cache_creation_input_tokens": tok(&["cache_creation_input_tokens", "cache_creation_tokens"]),
    });
    let entry = json!({
        "provider": provider,
        "model": model,
        "tokens": normalized,
        "timestamp": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "connectionId": connection_id,
        "apiKey": api_key,
        "endpoint": endpoint,
    });
    let _ = crate::db::repos::usageRepo::save_request_usage(db, &entry, &json!({})).await;
}

/// Ambil usage dari `data:` terakhir stream yang berisi objek `usage`
/// (chunk penutup OpenAI SSE), lalu tulis via `on_usage` — saveUsageStats
/// adalah fire-and-forget di JS asal, hazardous bila sinkron menahan stream.
fn extract_stream_usage(text: &str) -> Option<Value> {
    let mut found: Option<Value> = None;
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix("data:") else { continue };
        let payload = rest.trim();
        if payload.is_empty() || payload == "[DONE]" { continue; }
        if let Ok(chunk) = serde_json::from_str::<Value>(payload) {
            if chunk.get("usage").is_some_and(|u| !u.is_null()) {
                if let Some(u) = extract_usage_from_response(Some(&chunk)) {
                    found = Some(u);
                }
            }
        }
    }
    found
}

/// Guard pending jalur stream: callback akhir `record_response_usage`
/// membersihkan pending bila stream selesai normal; bila klien putus di
/// tengah, body dibuang tanpa memanggil branch akhir unfold. Guard ini
/// hanya membersihkan pending sinkron (usage tidak ditulis dari buffer
/// yang belum lengkap) dan tanpa-op bila callback sudah berjalan.
struct PendingStreamGuard {
    model: String,
    provider: String,
    connection_id: String,
    armed: bool,
}

impl PendingStreamGuard {
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for PendingStreamGuard {
    fn drop(&mut self) {
        if self.armed {
            crate::db::repos::usageRepo::track_pending_request(
                &self.model,
                &self.provider,
                &self.connection_id,
                false,
                false,
            );
        }
    }
}

/// Setelah response sukses: JSON dibaca penuh lalu usage-nya disimpan;
/// SSE ("text/event-stream") dibungkus stream tap yang menyimpan usage
/// saat stream selesai, tanpa mengubah bytes yang diteruskan ke klien.
async fn record_response_usage<F, Fut>(
    resp: Response,
    on_usage: F,
    pending_guard: Option<PendingStreamGuard>,
) -> Response
where
    F: FnOnce(Option<Value>) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let (parts, body) = resp.into_parts();
    let content_type = parts
        .headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    if content_type.contains("text/event-stream") {
        let buf: Vec<u8> = Vec::new();
        let stream = axum::body::Body::into_data_stream(body);
        let mut tapped = futures_util::stream::unfold(
            (stream, buf, Some(on_usage), pending_guard),
            |(mut s, mut buf, cb, mut guard)| async move {
                const TAP_CAP: usize = 1 << 20;
                match futures_util::StreamExt::next(&mut s).await {
                    Some(Ok(chunk)) => {
                        if buf.len() < TAP_CAP {
                            let room = TAP_CAP - buf.len();
                            buf.extend_from_slice(&chunk[..chunk.len().min(room)]);
                        }
                        Some((Ok::<_, axum::Error>(chunk), (s, buf, cb, guard)))
                    }
                    other => {
                        if let Some(cb) = cb {
                            if let Some(g) = guard.as_mut() {
                                g.disarm();
                            }
                            let usage = extract_stream_usage(&String::from_utf8_lossy(&buf));
                            cb(usage).await;
                        }
                        match other {
                            Some(Err(e)) => Some((Err::<_, axum::Error>(e), (s, buf, None, guard))),
                            _ => None,
                        }
                    }
                }
            },
        );
        let _ = &mut tapped;
        return Response::from_parts(parts, axum::body::Body::from_stream(tapped));
    }
    let status = parts.status;
    let bytes = match axum::body::to_bytes(body, usize::MAX).await {
        Ok(b) => b,
        Err(_) => return Response::from_parts(parts, axum::body::Body::empty()),
    };
    // Guard hanya dipakai jalur stream; jalur JSON selesai di sini dan
    // callback tetap membersihkan pending persis seperti sebelumnya.
    drop(pending_guard);
    if status.is_success() {
        if let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
            let usage = extract_usage_from_response(Some(&v));
            on_usage(usage).await;
        }
    }
    Response::from_parts(parts, axum::body::Body::from(bytes))
}
