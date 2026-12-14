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
    // ponytail: checkAndRefreshToken belum diport — token kedaluwarsa
    // diteruskan apa adanya; upstream 401 akan terasa sebagai kegagalan nyata.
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
        // Asal: `credentials.rawHeaders = clientRawRequest.headers` (chatCore.js:183).
        let mut credentials = credentials;
        if let Some(obj) = credentials.as_object_mut() {
            obj.insert(
                "rawHeaders".to_string(),
                raw_headers.cloned().unwrap_or_else(|| Value::Object(Default::default())),
            );
        }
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
                let status = resp.status();
                if status.is_success() || !is_retryable(status) || conn_id.is_empty() || conn_id == "noauth" {
                    return resp;
                }
                tracing::warn!(
                    "[FALLBACK] {provider}/{model} status {status} -> next account"
                );
                exclude_ids.push(conn_id);
                last_status = Some(status);
                last_error = Some(format!("{provider}/{model} failed with status {status}"));
                last_response = Some(resp);
            }
            Err(e) => {
                tracing::error!("[CHAT] handleChatCore failed for {provider}/{model}: {e}");
                return error_response(StatusCode::BAD_GATEWAY, &format!("{e}"));
            }
        }
    }
}

pub fn module_name() -> &'static str {
    "src/sse/handlers/chat.js"
}
