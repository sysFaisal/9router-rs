//! Port MVP dari 9router `src/sse/handlers/chat.js`.
//! JS name mapping: handleChat -> handle_chat, handleSingleModelChat ->
//! handle_single_model_chat, stripModelContextMarker ->
//! strip_model_context_marker, errorResponse -> error_response.
//!
//! ponytail: keyAccess + bypass naming/warmup + combo delegation
//! (`handle_combo_chat`/`handle_fusion_chat` via `ComboModelHandler`
//! adapter) + capacity-adapter augmentation + markAccountUnavailable/
//! clearAccountError (model lock DB) + projectId antigravity/gemini-cli
//! (getProjectIdForConnection + persist fire-and-forget) + live quota-reset
//! antigravity (handleAntigravityQuotaError pada 409/429) sekarang terhubung
//! persis urutan asal; `mark_account_unavailable` memakai resetsAtMs body
//! upstream bila ada.
//! anthropic-beta diteruskan via `rawHeaders` ke executor: merge untuk
//! provider `anthropic`, `applyClaudeRequestHeaders` penuh (executor
//! default) untuk `claude`/`anthropic-compatible-*` model claude.

#![allow(dead_code)]

use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::db::driver::DbPool;
use crate::open_sse_handlers::chat_core::{
    handle_chat_core_with_abort, CredentialsRefreshedHook, TokenSaverOptions,
};
use crate::open_sse_services_combo::{
    detect_required_capabilities, handle_combo_chat, handle_fusion_chat, ComboModelHandler,
    ComboResponse, ComboStream, FusionTuning, HandleComboOptions, SmartChoiceResolver,
};
use crate::open_sse_services_capacity_adapter::{
    augment_models_with_capacity_adapter, get_active_adapter_strategy, with_capacity_adapter_stripping_body,
};
use crate::open_sse_services_lazy_runtime::ComboLog;
use crate::open_sse_utils_bypass_handler::handle_bypass_request;
use crate::open_sse_utils_session_manager::{resolve_session_identity, ResolveSessionIdentityOptions};
use crate::sse_services::auth::{
    clear_account_error, extract_api_key, get_provider_credentials, is_valid_api_key, mark_account_unavailable,
    mask_key,
};
use crate::sse_services::key_access::{enforce_key_access, filter_adapter_models, get_key_access_context, KeyAccessContext};
use crate::sse_services::token_refresh::{check_and_refresh_token, update_provider_credentials};
use crate::sse_services::model::{get_combo_models, get_model_info};

/// `errorResponse(status, message)` gaya asal: `{"error": message}`.
fn error_response(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

/// Bungkus body respons dengan penjaga disconnect (pola watcher yang sama
/// dengan `src/app/api/mcp/[plugin]/sse/route.rs`: channel `tx.closed()`
/// di watcher terpisah). `rx` disimpan di state stream: bila klien putus
/// di tengah, body dibuang -> `rx` drop -> watcher membatalkan token
/// (kecuali stream sudah selesai normal — flag `finished`). Drop saat
/// selesai normal tidak membatalkan: token bersama dipakai attempt
/// combo/akun berikutnya oleh pemanggil lain.
pub(crate) fn wire_disconnect(
    resp: Response,
    rx: tokio::sync::mpsc::Receiver<()>,
    finished: std::sync::Arc<AtomicBool>,
) -> Response {
    let (parts, body) = resp.into_parts();
    let stream = axum::body::Body::into_data_stream(body);
    let tapped = futures_util::StreamExt::fuse(futures_util::stream::unfold(
        (stream, rx, finished, false),
        |(mut s, rx, finished, done)| async move {
            if done {
                return None;
            }
            match futures_util::StreamExt::next(&mut s).await {
                Some(Ok(chunk)) => Some((Ok::<_, axum::Error>(chunk), (s, rx, finished, false))),
                other => {
                    finished.store(true, Ordering::SeqCst);
                    match other {
                        Some(Err(e)) => Some((Err(e), (s, rx, finished, true))),
                        _ => None,
                    }
                }
            }
        },
    ));
    Response::from_parts(parts, axum::body::Body::from_stream(tapped))
}

/// Ambil `rx` keluar dari slot `ChatCtx.disconnect_rx` (P2-2) lalu tap
/// seperti `wire_disconnect`. Bila slot sudah kosong (jalur wire ganda,
/// `rx` sudah diambil titik wire sebelumnya), respons dikembalikan apa
/// adanya dan `None` diabaikan.
fn wire_disconnect_taken(
    resp: Response,
    slot: &std::sync::Arc<std::sync::Mutex<Option<tokio::sync::mpsc::Receiver<()>>>>,
    finished: std::sync::Arc<AtomicBool>,
) -> Response {
    match slot.lock().ok().and_then(|mut g| g.take()) {
        Some(rx) => wire_disconnect(resp, rx, finished),
        None => resp,
    }
}

/// Status untuk error executor jalur chat: pesan abort persis konstan
/// `"Request aborted"` (match exact, tanpa substring) -> 499 client
/// closed request; error lain tetap 502 seperti semula.
fn chat_error_status(message: &str) -> StatusCode {
    if message == "Request aborted" {
        StatusCode::from_u16(499).unwrap_or(StatusCode::BAD_GATEWAY)
    } else {
        StatusCode::BAD_GATEWAY
    }
}

/// Konteks per-request `handleChat` asal: keyAccess + bypass + combo
/// delegation di utas `handle_chat_with_db_and_raw_headers`. Dibagi ke
/// nested-combo di `handle_single_model_chat` (dipanggil ulang dari sana
/// hanya bila perlu, sesuai asal yang menghitung ulang ctx).
#[derive(Clone)]
struct ChatCtx {
    db: DbPool,
    endpoint: String,
    saver: TokenSaverOptions,
    raw_headers: Option<Value>,
    /// API key klien (Bearer/x-api-key) apa adanya. Dicatat ke usageHistory
    /// supaya limit per-key (tokens/cost) terhitung; `None` bila request tanpa
    /// key (mode lokal).
    api_key: Option<String>,
    // Clone per panggilan combo (ctx asli tetap untuk single-model path);
    // `get_key_access_context` Rust sudah merge limit-denied ke dalam ctx.
    key_ctx: Option<KeyAccessContext>,
    /// `handleSingleModelChat(b, m, cleanRawReq, request, apiKey)` asal:
    /// panel fusion meng-strip tools dari cleanRawReq.body — di Rust body
    /// panel sudah di-strip di `handle_fusion_chat`, jadi flag ini cukup
    /// dibawa untuk paritas signature.
    #[allow(dead_code)]
    panel_clean: bool,
    /// Token abort per client request (mirror JS `request.signal`):
    /// satu token untuk semua attempt akun/model/combo dari request ini;
    /// watcher di `handle_chat_with_db_and_raw_headers` membatalkannya
    /// saat klien putus. Clone handle = state berbagi.
    abort: tokio_util::sync::CancellationToken,
    /// Slot guard disconnect pre-response (P2-2): `rx` watcher disimpan
    /// di sini sejak token dibuat, sebelum respons ada. Clone ctx ke
    /// fase pre-response (combo expansion, lookup kredensial) ikut
    /// menahan `rx` — future handler di-drop hyper saat disconnect ->
    /// `rx` drop -> watcher cancel token walau respons belum jadi.
    /// `wire_disconnect_taken` mengambilnya keluar (`take()`) sekali
    /// saat respons di-wire ke body; `None` sesudah itu diabaikan.
    disconnect_rx: std::sync::Arc<std::sync::Mutex<Option<tokio::sync::mpsc::Receiver<()>>>>,
}

struct ChatComboHandler {
    ctx: ChatCtx,
    adapter_models: Vec<String>,
}

impl ComboModelHandler for ChatComboHandler {
    fn handle_single_model(
        &self,
        body: &Value,
        model_str: &str,
        force_non_streaming: bool,
    ) -> Pin<Box<dyn Future<Output = Result<ComboResponse, String>> + Send + 'static>> {
        let ctx = self.ctx.clone();
        let body = with_capacity_adapter_stripping_body(body, model_str, &self.adapter_models);
        let model_str = model_str.to_string();
        Box::pin(async move {
            let resp = match handle_single_model_chat_ctx(&ctx, &body, &model_str, force_non_streaming).await {
                Ok(r) => r,
                Err(e) => return Err(e),
            };
            let status = resp.status().as_u16();
            let headers: Vec<(String, String)> = resp
                .headers()
                .iter()
                .filter_map(|(k, v)| v.to_str().ok().map(|s| (k.as_str().to_string(), s.to_string())))
                .collect();
            let ct = resp
                .headers()
                .get(axum::http::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string())
                .unwrap_or_default();
            if (200..300).contains(&status) && ct.contains("text/event-stream") {
                use futures_util::StreamExt;
                let stream = resp
                    .into_body()
                    .into_data_stream()
                    .map(|res| res.map(|b| b.to_vec()).map_err(|e| e.to_string()));
                return Ok(ComboResponse {
                    status,
                    status_text: String::new(),
                    headers,
                    body: None,
                    sse_chunks: None,
                    live_stream: Some(ComboStream::new(Box::pin(stream))),
                });
            }
            // Non-streaming atau error JSON dibaca penuh sebagai Value.
            let bytes = axum::body::to_bytes(resp.into_body(), 32 * 1024 * 1024)
                .await
                .map_err(|e| e.to_string())?;
            if ct.contains("text/event-stream") {
                Ok(ComboResponse {
                    status,
                    status_text: String::new(),
                    headers,
                    body: None,
                    sse_chunks: Some(vec![bytes.to_vec()]),
                    live_stream: None,
                })
            } else {
                let parsed: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
                Ok(ComboResponse {
                    status,
                    status_text: String::new(),
                    headers,
                    body: Some(parsed),
                    sse_chunks: None,
                    live_stream: None,
                })
            }
        })
    }
}

struct ChatSmartResolver {
    db: DbPool,
    router_model: Option<String>,
}

impl SmartChoiceResolver for ChatSmartResolver {
    fn resolve_smart_choice(
        &self,
        body: &Value,
        models: &[String],
    ) -> Pin<Box<dyn Future<Output = Result<Option<crate::open_sse_services_systemone_router::SystemOneRouteAnswer>, String>> + Send + 'static>> {
        let db = self.db.clone();
        let body = body.clone();
        let models = models.to_vec();
        let router_model = self.router_model.clone();
        Box::pin(async move {
            Ok(crate::sse_services::systemone_router::resolve_smart_choice(
                &db,
                &body,
                &models,
                router_model.as_deref(),
                None,
            )
            .await)
        })
    }
}

fn combo_response_to_axum(result: ComboResponse) -> Response {
    let status = StatusCode::from_u16(result.status).unwrap_or(StatusCode::BAD_GATEWAY);
    if let Some(b) = result.body {
        let mut resp = (status, Json(b)).into_response();
        for (k, v) in &result.headers {
            if k.eq_ignore_ascii_case("content-type") {
                continue;
            }
            if let (Ok(n), Ok(vv)) = (
                axum::http::HeaderName::from_bytes(k.as_bytes()),
                axum::http::HeaderValue::from_str(v),
            ) {
                resp.headers_mut().insert(n, vv);
            }
        }
        return resp;
    }
    if result.live_stream.is_some() || result.sse_chunks.is_some() {
        let head_chunks = result.sse_chunks.unwrap_or_default();
        let body = if let Some(holder) = result.live_stream {
            use futures_util::StreamExt;
            let initial = futures_util::stream::iter(
                head_chunks
                    .into_iter()
                    .map(|c| Ok::<axum::body::Bytes, std::io::Error>(axum::body::Bytes::from(c))),
            );
            let tail = futures_util::stream::once(async move {
                match holder.take().await {
                    Some(stream) => stream
                        .map(|r| {
                            r.map(axum::body::Bytes::from)
                                .map_err(std::io::Error::other)
                        })
                        .left_stream(),
                    None => futures_util::stream::empty().right_stream(),
                }
            })
            .flatten();
            axum::body::Body::from_stream(initial.chain(tail))
        } else {
            let bytes: Vec<u8> = head_chunks.into_iter().flatten().collect();
            axum::body::Body::from(bytes)
        };
        let mut resp = Response::new(body);
        *resp.status_mut() = status;
        for (k, v) in &result.headers {
            if k.eq_ignore_ascii_case("content-length")
                || k.eq_ignore_ascii_case("transfer-encoding")
            {
                continue;
            }
            if let (Ok(n), Ok(vv)) = (
                axum::http::HeaderName::from_bytes(k.as_bytes()),
                axum::http::HeaderValue::from_str(v),
            ) {
                resp.headers_mut().insert(n, vv);
            }
        }
        return resp;
    }
    error_response(
        if result.status == 0 { StatusCode::BAD_GATEWAY } else { status },
        "All models in combo failed",
    )
}

fn fusion_tuning_from(cfg: &Value) -> Option<FusionTuning> {
    let t = cfg.get("fusionTuning")?;
    if !t.is_object() {
        return None;
    }
    let mut out = FusionTuning::default();
    if let Some(n) = t.get("minPanel").and_then(Value::as_u64) {
        out.min_panel = n as usize;
    }
    if let Some(n) = t.get("stragglerGraceMs").and_then(Value::as_u64) {
        out.straggler_grace_ms = n;
    }
    if let Some(n) = t.get("panelHardTimeoutMs").and_then(Value::as_u64) {
        out.panel_hard_timeout_ms = n;
    }
    Some(out)
}

/// Delegasi combo asal (`handleComboChat`/`handleFusionChat`): strategi,
/// sticky, smart resolver, capacity-adapter augmentation + key-access
/// filter. `models` = member combo mentah; augmentation ditambah di sini.
async fn dispatch_combo(
    ctx: &ChatCtx,
    body: &Value,
    model_str: &str,
    settings: &Value,
    models: &[String],
) -> Response {
    let strategies = settings.get("comboStrategies").cloned().unwrap_or_else(|| json!({}));
    let cfg = strategies.get(model_str).cloned().unwrap_or_else(|| json!({}));
    let strategy = cfg
        .get("fallbackStrategy")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| settings.get("comboStrategy").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_else(|| "fallback".to_string());
    let required = detect_required_capabilities(body);
    let augmented = augment_models_with_capacity_adapter(models, Some(&required.iter().cloned().collect::<Vec<_>>()), Some(settings));
    let mut key_ctx = ctx.key_ctx.clone();
    let augmented = match filter_adapter_models(&ctx.db, key_ctx.as_mut(), augmented, models).await {
        Ok(v) => v,
        Err(_) => models.to_vec(),
    };
    let adapter_added: Vec<String> = augmented.iter().filter(|m| !models.contains(m)).cloned().collect();

    if strategy == "fusion" {
        tracing::info!("[CHAT] Combo \"{model_str}\" with {} models (strategy: fusion)", models.len());
        let handler = ChatComboHandler { ctx: ctx.clone(), adapter_models: vec![] };
        let mut log = ComboLog::noop();
        let result = handle_fusion_chat(
            body,
            models,
            &handler,
            &mut log,
            Some(model_str),
            cfg.get("judgeModel").and_then(Value::as_str),
            fusion_tuning_from(&cfg).as_ref(),
        )
        .await;
        return combo_response_to_axum(result);
    }

    let handler = ChatComboHandler { ctx: ctx.clone(), adapter_models: adapter_added };
    let smart = ChatSmartResolver {
        db: ctx.db.clone(),
        router_model: cfg.get("routerModel").and_then(Value::as_str).map(str::to_string),
    };
    let smart_ref: Option<&dyn SmartChoiceResolver> = if strategy == "smart" { Some(&smart) } else { None };
    let options = HandleComboOptions {
        combo_name: Some(model_str.to_string()),
        combo_strategy: Some(strategy.clone()),
        combo_sticky_limit: settings.get("comboStickyRoundRobinLimit").cloned().unwrap_or_else(|| json!(1)),
        auto_switch: true,
        session_id: ctx_session_id(ctx, body),
        smart_policy: cfg.get("smartPolicy").and_then(Value::as_str).unwrap_or("smart").to_string(),
        session_sticky: cfg.get("sessionSticky").and_then(Value::as_bool) != Some(false),
        confidence_threshold: cfg.get("confidenceThreshold").and_then(Value::as_f64).unwrap_or(0.8),
    };
    tracing::info!(
        "[CHAT] Combo \"{model_str}\" with {} models (strategy: {strategy})",
        augmented.len()
    );
    let mut log = ComboLog::noop();
    let result = handle_combo_chat(body, &augmented, &handler, &mut log, &options, smart_ref).await;
    combo_response_to_axum(result)
}

fn ctx_session_id(_ctx: &ChatCtx, body: &Value) -> Option<String> {
    // ponytail: session identity asal dari headers+body; di Rust headers
    // mentah klien tersedia via ctx.raw_headers. Bila tak ada, combo sticky
    // jatuh ke per-model tanpa sesi (fail-open seperti asal tanpa sesi).
    let opts = ResolveSessionIdentityOptions {
        headers: _ctx.raw_headers.clone(),
        body: Some(body.clone()),
        connection_id: None,
        workspace_id: None,
        scope: String::new(),
    };
    let id = resolve_session_identity(&opts).session_id;
    if id.trim().is_empty() { None } else { Some(id) }
}

/// `stripModelContextMarker(modelStr)` (modelMarkers.js): trim, potong suffix
/// `[1m]` (case-insensitive) hanya bila cocok di akhir; selain itu kembalikan
/// string asal apa adanya. Mengembalikan (model, marker lowercase tanpa bracket).
pub fn strip_model_context_marker(model_str: &str) -> (String, Option<String>) {
    let trimmed = model_str.trim();
    // Char-boundary-safe: hitung dari belakang per CHAR, bukan byte, supaya
    // model dengan emoji/multibyte (mis. "🦀x") tidak panic saat slice.
    let n = trimmed.chars().count();
    if n >= 4 {
        if let Some((idx, _)) = trimmed.char_indices().nth(n - 4) {
            let (head, tail) = trimmed.split_at(idx);
            if tail.eq_ignore_ascii_case("[1m]") {
                return (head.to_string(), Some(tail[1..3].to_lowercase()));
            }
        }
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

    // Satu CancellationToken per client request (mirror `request.signal`
    // asal). Watcher (pola `tx.closed()` di route.rs MCP SSE): `rx`
    // ditahan di slot `disconnect_rx_slot` — lokal handler ini dan, lewat
    // clone `ChatCtx.disconnect_rx`, juga di fase pre-response (combo
    // expansion, lookup kredensial) sebelum respons jadi (P2-2). Future
    // handler di-drop hyper saat disconnect -> `rx` drop -> tx.closed()
    // resolve -> token dibatalkan, kecuali stream sudah selesai normal
    // (flag `finished`). Saat respons jadi, `wire_disconnect_taken`
    // mengambil `rx` keluar dari slot ke penutup body respons. Early
    // return apa pun men-drop slot di sini sehingga watcher selalu selesai.
    let abort = tokio_util::sync::CancellationToken::new();
    let (watch_tx, disconnect_rx) = tokio::sync::mpsc::channel::<()>(1);
    let disconnect_rx_slot =
        std::sync::Arc::new(std::sync::Mutex::new(Some(disconnect_rx)));
    let disconnect_finished = std::sync::Arc::new(AtomicBool::new(false));
    {
        let finished = disconnect_finished.clone();
        let token = abort.clone();
        tokio::spawn(async move {
            watch_tx.closed().await;
            if !finished.load(Ordering::SeqCst) {
                token.cancel();
            }
        });
    }

    // Marker [1m]: hanya annotation sisi client; capability dibawa header
    // anthropic-beta, diteruskan via credentials.rawHeaders ke executor
    // (merge untuk `anthropic`; cloaking penuh di executor default).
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

    if settings.get("requireApiKey").and_then(Value::as_bool) == Some(true)
        && !crate::stub_dashboardGuard::session_same_origin(&headers)
    {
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

    // Per-key access control asal: satu cek pada target diminta, sebelum
    // bypass/combo expansion/credential lookup. Fail-closed: error DB saat
    // konteks dibuat -> 500 (bukan bypass palsu ke combo).
    let mut key_ctx = match get_key_access_context(db, headers, None).await {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("[AUTH] getKeyAccessContext failed: {e}");
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error");
        }
    };
    match enforce_key_access(db, key_ctx.as_mut(), &model_str).await {
        Ok(Some(denied)) => return denied.to_axum(),
        Ok(None) => {}
        Err(e) => {
            tracing::error!("[AUTH] enforceKeyAccess failed: {e}");
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error");
        }
    }

    // Bypass naming/warmup asal (claude-cli UA saja; hasil 200 langsung).
    let user_agent = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if let Some(bypass) = handle_bypass_request(
        &body,
        &model_str,
        user_agent,
        settings.get("ccFilterNaming").and_then(Value::as_bool) == Some(true),
    ) {
        let mut resp = (
            StatusCode::from_u16(bypass.response.status).unwrap_or(StatusCode::OK),
            bypass.response.body,
        )
            .into_response();
        for (k, v) in &bypass.response.headers {
            if let (Ok(n), Ok(vv)) = (
                axum::http::HeaderName::from_bytes(k.as_bytes()),
                axum::http::HeaderValue::from_str(v),
            ) {
                resp.headers_mut().insert(n, vv);
            }
        }
        return resp;
    }

    let ctx = ChatCtx {
        db: db.clone(),
        endpoint: endpoint.to_string(),
        saver: saver.clone(),
        raw_headers: raw_headers.clone(),
        api_key: api_key.clone(),
        key_ctx,
        panel_clean: false,
        abort: abort.clone(),
        disconnect_rx: disconnect_rx_slot.clone(),
    };

    let resp = match get_combo_models(db, &model_str).await {
        Ok(Some(models)) => dispatch_combo(&ctx, &body, &model_str, &settings, &models).await,
        Ok(None) => {
            // Single model: capacity-adapter augmentation asal (bila target
            // tak mampu kapabilitas wajib, adapter ditambah di depan).
            let required = detect_required_capabilities(&body);
            let solo = [model_str.clone()];
            let augmented = augment_models_with_capacity_adapter(
                &solo,
                Some(&required.iter().cloned().collect::<Vec<_>>()),
                Some(&settings),
            );
            if augmented.len() > 1 {
                let mut key_ctx2 = ctx.key_ctx.clone();
                let augmented = match filter_adapter_models(db, key_ctx2.as_mut(), augmented, &solo).await {
                    Ok(v) => v,
                    Err(_) => solo.to_vec(),
                };
                if augmented.len() > 1 {
                    let handler = ChatComboHandler {
                        ctx: ctx.clone(),
                        adapter_models: augmented.iter().filter(|m| *m != &model_str).cloned().collect(),
                    };
                    let options = HandleComboOptions {
                        combo_name: Some(model_str.clone()),
                        combo_strategy: Some(
                            get_active_adapter_strategy(
                                Some(&required.iter().cloned().collect::<Vec<_>>()),
                                Some(&settings),
                            )
                            .to_string(),
                        ),
                        ..Default::default()
                    };
                    let mut log = ComboLog::noop();
                    let result =
                        handle_combo_chat(&body, &augmented, &handler, &mut log, &options, None).await;
                    return wire_disconnect_taken(
                        combo_response_to_axum(result),
                        &ctx.disconnect_rx,
                        disconnect_finished.clone(),
                    );
                }
            }
            match handle_single_model_chat_ctx(&ctx, &body, &model_str, false).await {
                Ok(r) => r,
                Err(e) => error_response(chat_error_status(&e), &e),
            }
        }
        Err(e) => {
            tracing::error!("[CHAT] getComboModels failed: {e}");
            error_response(StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error")
        }
    };
    wire_disconnect_taken(resp, &ctx.disconnect_rx, disconnect_finished)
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
    let ctx = ChatCtx {
        db: db.clone(),
        endpoint: endpoint.to_string(),
        saver: saver.clone(),
        raw_headers: raw_headers.cloned(),
        api_key: None,
        key_ctx: None,
        panel_clean: false,
        // ponytail: jalur publik tanpa handler axum — token segar tanpa
        // watcher disconnect (tidak ada body respons untuk dijaga).
        abort: tokio_util::sync::CancellationToken::new(),
        disconnect_rx: std::sync::Arc::new(std::sync::Mutex::new(None)),
    };
    let _ = depth;
    match handle_single_model_chat_ctx(&ctx, body, model_str, false).await {
        Ok(r) => r,
        Err(e) => error_response(chat_error_status(&e), &e),
    }
}

/// Inti `handleSingleModelChat` asal dengan ctx per-request.
async fn handle_single_model_chat_ctx(
    ctx: &ChatCtx,
    body: &Value,
    model_str: &str,
    force_non_streaming: bool,
) -> Result<Response, String> {
    let db = &ctx.db;
    let _ = force_non_streaming; // cast ke combo seam: body tetap apa adanya (ponytail di ChatComboHandler)
    let info = match get_model_info(db, model_str).await {
        Ok(info) => info,
        Err(e) => {
            tracing::error!("[CHAT] getModelInfo failed: {e}");
            return Ok(error_response(StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error"));
        }
    };

    let (Some(provider), Some(model)) = (info.provider.clone(), info.model.clone()) else {
        // Provider null: nested combo — delegasi persis asal (filter
        // adapter models saja; keputusan akses sudah di target luar).
        if let Ok(Some(models)) = get_combo_models(db, model_str).await {
            if crate::db::repos::settingsRepo::get_settings(db).await.is_ok() {
                let settings = crate::db::repos::settingsRepo::get_settings(db).await.unwrap_or_else(|_| json!({}));
                return Ok(dispatch_combo(ctx, body, model_str, &settings, &models).await);
            }
        }
        tracing::warn!("[CHAT] Invalid model format: {model_str}");
        return Ok(error_response(StatusCode::BAD_REQUEST, "Invalid model format"));
    };

    // Per-model quota juga berlaku untuk member combo/fusion dan model adapter
    // yang sudah ter-resolve. Sebelumnya gate hanya dicek pada nama model yang
    // diminta di `handle_chat_with_db_and_raw_headers`, sehingga combo bisa
    // melewati limit per-model.
    match crate::sse_services::key_access::enforce_model_limits(
        db,
        ctx.key_ctx.as_ref(),
        model_str,
        Some(&provider),
        Some(&model),
    )
    .await
    {
        Ok(Some(denied)) => return Ok(denied.to_axum()),
        Ok(None) => {}
        Err(e) => {
            tracing::error!("[AUTH] enforceModelLimits failed: {e}");
            return Ok(error_response(StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error"));
        }
    }

    // Account fallback loop asal: markAccountUnavailable (model lock DB)
    // menentukan shouldFallback; clearAccountError di onRequestSuccess.
    // Token direfresh proaktif sebelum dispatch (checkAndRefreshToken asal):
    // tanpa ini accessToken OAuth yang kedaluwarsa dikirim apa adanya dan
    // upstream membalas 401 invalid credentials.
    let endpoint = ctx.endpoint.as_str();
    let saver = &ctx.saver;
    let raw_headers = &ctx.raw_headers;
    let mut exclude_ids: Vec<String> = Vec::new();
    let mut last_response: Option<Response> = None;
    let mut last_status: Option<StatusCode> = None;
    let mut last_error: Option<String> = None;
    let mut last_headers: Option<std::collections::HashMap<String, String>> = None;

    loop {
        let requested_model = crate::sse_services::auth::ProviderCredentialsOptions {
            requested_model: Some(model.clone()),
            ..Default::default()
        };
        let credentials = match crate::sse_services::auth::get_provider_credentials_with_options(db, &provider, &exclude_ids, Some(&model), &requested_model).await {
            Ok(c) => c,
            Err(e) => {
                tracing::error!("[AUTH] getProviderCredentials failed: {e}");
                return Ok(error_response(StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error"));
            }
        };
        if let Some(c) = &credentials {
            if c.get("allRateLimited").and_then(Value::as_bool) == Some(true) {
                let limited = |k: &str| c.get(k).filter(|v| !v.is_null()).cloned();
                let error_msg = last_error
                    .clone()
                    .filter(|s| !s.is_empty())
                    .or_else(|| limited("lastError").and_then(|v| v.as_str().map(str::to_string)))
                    .unwrap_or_else(|| "Unavailable".to_string());
                let retry_after = limited("retryAfter").and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
                let retry_after_human = limited("retryAfterHuman").and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
                tracing::warn!("[CHAT] [{provider}/{model}] {error_msg} ({retry_after_human})");
                let extra: Vec<(String, String)> = last_headers
                    .iter()
                    .flat_map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())))
                    .collect();
                let u = crate::open_sse_utils_error::unavailable_response(
                    StatusCode::SERVICE_UNAVAILABLE.as_u16(),
                    &format!("[{provider}/{model}] {error_msg}"),
                    &retry_after,
                    &retry_after_human,
                    if extra.is_empty() { None } else { Some(&extra[..]) },
                );
                let mut resp = (StatusCode::from_u16(u.status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE), Json(u.body)).into_response();
                for (k, v) in &u.headers {
                    if let (Ok(name), Ok(val)) = (axum::http::HeaderName::from_bytes(k.as_bytes()), axum::http::HeaderValue::from_str(v)) {
                        resp.headers_mut().insert(name, val);
                    }
                }
                return Ok(resp);
            }
        }
        let Some(credentials) = credentials else {
            if exclude_ids.is_empty() {
                tracing::warn!("[AUTH] No active credentials for provider: {provider}");
                return Ok(error_response(
                    StatusCode::NOT_FOUND,
                    &format!("No active credentials for provider: {provider}"),
                ));
            }
            if let Some(resp) = last_response.take() {
                return Ok(resp);
            }
            return Ok(error_response(
                last_status.unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
                last_error.as_deref().unwrap_or("All accounts unavailable"),
            ));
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
        let mut credentials = credentials;
        // Asal (chat.js:328-336): projectId asli untuk antigravity/gemini-cli
        // dijamin sebelum dispatch (cold miss), lalu dipersist fire-and-forget
        // (`.catch(() => {})` -> tokio::spawn, abaikan hasilnya).
        if (provider == "antigravity" || provider == "gemini-cli")
            && !credentials
                .get("projectId")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty())
        {
            let access_token = credentials
                .get("accessToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if let Some(pid) = crate::open_sse_services_project_id::get_project_id_for_connection_http(
                Some(&conn_id),
                access_token.as_deref(),
                &provider,
            )
            .await
            {
                if let Some(obj) = credentials.as_object_mut() {
                    obj.insert("projectId".to_string(), Value::String(pid.clone()));
                }
                let db_spawn = db.clone();
                let conn_spawn = conn_id.clone();
                tokio::spawn(async move {
                    let _ = update_provider_credentials(&db_spawn, &conn_spawn, &json!({ "projectId": pid })).await;
                });
            }
        }
        // Asal: `credentials.rawHeaders = clientRawRequest.headers` (chatCore.js:183).
        if let Some(obj) = credentials.as_object_mut() {
            obj.insert(
                "rawHeaders".to_string(),
                raw_headers.clone().unwrap_or_else(|| Value::Object(Default::default())),
            );
        }
        // ponytail: pending/usage tracking — jalur chat utama sebelumnya tidak
        // pernah mencatat usage (saveUsageStats hanya terpanggil dari
        // streamingHandler yang tidak terhubung), sehingga Usage selalu
        // statis. Sekarang pending ditandai sebelum dispatch dan usage
        // disimpan sesudah response sukses, persis chatCore.js asal.
        // Upgrade path: requestDetail (tab Details) bila jalur itu diprioritaskan.
        crate::db::repos::usageRepo::track_pending_request(&model, &provider, &conn_id, true, false);
        let credentials_for_clear = credentials.clone();
        // `onCredentialsRefreshed` asal (chat.js:347): persist kredensial
        // hasil refresh 401/403 dengan psd lama + testStatus active.
        // Token tidak pernah di-log (update_provider_credentials fail-open).
        let existing_psd = credentials
            .get("providerSpecificData")
            .cloned()
            .unwrap_or(Value::Null);
        let db_hook = db.clone();
        let conn_hook = conn_id.clone();
        let on_credentials_refreshed: CredentialsRefreshedHook = std::sync::Arc::new(
            move |new_creds: Value| {
                let db = db_hook.clone();
                let conn_id = conn_hook.clone();
                let existing_psd = existing_psd.clone();
                Box::pin(async move {
                    let mut payload = new_creds.as_object().cloned().unwrap_or_default();
                    payload.insert(
                        "existingProviderSpecificData".to_string(),
                        existing_psd,
                    );
                    payload.insert("testStatus".to_string(), Value::String("active".to_string()));
                    let _ = update_provider_credentials(
                        &db,
                        &conn_id,
                        &Value::Object(payload),
                    )
                    .await;
                })
            },
        );
        // ponytail: request logging (tab Usage → Logs) sebelumnya tidak
        // terhubung di jalur chat nyata (saveRequestDetail hanya dipanggil
        // dari streamingHandler yang tidak dieksekusi). Catat detail di sini
        // memakai body klien + usage yang ditangkap record_response_usage.
        let request_start_ms = chrono::Utc::now().timestamp_millis().max(0) as u128;
        let detail_request = crate::open_sse_handlers_chat_core_request_detail::extract_request_config(
            body,
            &body.get("stream").cloned().unwrap_or(Value::Null),
        );
        let is_stream = body.get("stream").and_then(Value::as_bool).unwrap_or(false);
        let result = handle_chat_core_with_abort(
            &executor,
            &provider,
            &model,
            upstream_body,
            credentials,
            endpoint,
            saver.clone(),
            Some(on_credentials_refreshed),
            ctx.abort.clone(),
        )
        .await;

        match result {
            Ok(resp) => {
                // onRequestSuccess asal: clear lock/error akun ini.
                if resp.status().is_success() {
                    clear_account_error(db, &conn_id, &credentials_for_clear, Some(&model)).await;
                    crate::sse_services::antigravity_quota::clear_antigravity_strikes(&conn_id, &model);
                }
                // ponytail: pending dibersihkan SESUDAH body selesai (callback
                // record_response_usage / jalur non-sukses di bawah), bukan di
                // sini. handle_chat_core mengembalikan Response sebelum body
                // streaming mengalir, jadi membersihkan di sini membuat
                // activeRequests selalu kosong selama stream berjalan dan
                // edge elektrik topology tidak pernah muncul. Asal membersihkan
                // di flush akhir stream (open-sse/utils/stream).
                let status = resp.status();
                // Antigravity 409 (di luar is_retryable) tetap masuk jalur gagal
                // di bawah, persis asal yang memeriksa quota pada 409/429.
                let antigravity_quota_status =
                    provider == "antigravity" && (status.as_u16() == 409 || status.as_u16() == 429);
                if status.is_success()
                    || (!is_retryable(status) && !antigravity_quota_status)
                    || conn_id.is_empty()
                    || conn_id == "noauth"
                {
                    if status.is_success() {
                        let db_usage = db.clone();
                        let db_detail = db.clone();
                        let provider_c = provider.clone();
                        let model_c = model.clone();
                        let conn_c = conn_id.clone();
                        let endpoint_c = endpoint.to_string();
                        let detail_request_c = detail_request.clone();
                        let request_start_ms_c = request_start_ms;
                        // apiKey klien ikut dicatat: limit per-key (tokens/cost)
                        // dihitung dari usageHistory WHERE apiKey = ?, jadi
                        // mengirim None membuat limit tidak pernah tercapai.
                        let api_key_c = ctx.api_key.clone();
                        let pending_guard = PendingStreamGuard {
                            model: model.clone(),
                            provider: provider.clone(),
                            connection_id: conn_id.clone(),
                            armed: true,
                        };
                        return Ok(record_response_usage(
                            resp,
                            move |usage| async move {
                                crate::db::repos::usageRepo::track_pending_request(&model_c, &provider_c, &conn_c, false, false);
                                save_usage_stats_entry(
                                    &db_usage,
                                    &provider_c,
                                    &model_c,
                                    usage.as_ref(),
                                    Some(&conn_c),
                                    api_key_c.as_deref(),
                                    Some(&endpoint_c),
                                )
                                .await;
                                let total = (chrono::Utc::now().timestamp_millis().max(0) as u128)
                                    .saturating_sub(request_start_ms_c) as i64;
                                let detail = build_chat_request_detail(
                                    &provider_c,
                                    &model_c,
                                    &conn_c,
                                    &detail_request_c,
                                    usage.as_ref(),
                                    json!({ "ttft": 0, "total": total }),
                                    "success",
                                    is_stream,
                                );
                                if let Err(e) =
                                    crate::db::repos::requestDetailsRepo::save_request_detail(
                                        &db_detail,
                                        &detail,
                                    )
                                    .await
                                {
                                    tracing::error!("[RequestDetail] save failed: {e}");
                                }
                            },
                            Some(pending_guard),
                        )
                        .await);
                    }
                    crate::db::repos::usageRepo::track_pending_request(&model, &provider, &conn_id, false, false);
                    let total = (chrono::Utc::now().timestamp_millis().max(0) as u128)
                        .saturating_sub(request_start_ms) as i64;
                    let detail = build_chat_request_detail(
                        &provider,
                        &model,
                        &conn_id,
                        &detail_request,
                        None,
                        json!({ "ttft": 0, "total": total }),
                        "error",
                        is_stream,
                    );
                    if let Err(e) = crate::db::repos::requestDetailsRepo::save_request_detail(db, &detail).await {
                        tracing::error!("[RequestDetail] save failed: {e}");
                    }
                    return Ok(resp);
                }
                // Gagal retryable: lock akun USB (upstream body dibaca untuk
                // error text + resetsAtMs bila ada). Buffer eksplisit —
                // ponytail: respons upstream gagal dibaca penuh; jalur sukses
                // tetap streaming tanpa buffer (record_response_usage).
                let (parts, resp_body) = resp.into_parts();
                {
                    let hdrs: Vec<(String, String)> = parts
                        .headers
                        .iter()
                        .filter_map(|(n, v)| v.to_str().ok().map(|s| (n.as_str().to_string(), s.to_string())))
                        .collect();
                    last_headers = Some(crate::open_sse_utils_upstream_headers::upstream_response_headers(Some(&hdrs)));
                }
                let bytes = match axum::body::to_bytes(
                    resp_body,
                    crate::open_sse_config_runtime_config::MAX_BUFFER_BODY_BYTES,
                )
                .await
                {
                    Ok(b) => b,
                    Err(e) => {
                        tracing::warn!(
                            "[CHAT] upstream error body {provider}/{model} unreadable or over limit: {e}"
                        );
                        Default::default()
                    }
                };
                let text = String::from_utf8_lossy(&bytes).to_string();
                let mut resets_at_ms = serde_json::from_slice::<Value>(&bytes)
                    .ok()
                    .and_then(|v| extract_resets_at_ms(&v));
                // Asal (chat.js:408-421): quota live antigravity pada 409/429
                // menimpa resetsAtMs body; bila didapat, fallback TANPA
                // markAccountUnavailable (model hanya diblokir di RAM cache).
                let mut quota_reset_ms: Option<i64> = None;
                if antigravity_quota_status {
                    let ag_access_token = credentials_for_clear
                        .get("accessToken")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let ag_psd = credentials_for_clear
                        .get("providerSpecificData")
                        .filter(|v| !v.is_null());
                    quota_reset_ms = crate::sse_services::antigravity_quota::handle_antigravity_quota_error(
                        &conn_id,
                        status.as_u16(),
                        &model,
                        ag_access_token,
                        ag_psd,
                    )
                    .await;
                    if let Some(q) = quota_reset_ms {
                        resets_at_ms = Some(q);
                    }
                }
                crate::db::repos::usageRepo::track_pending_request(&model, &provider, &conn_id, false, false);
                let rebuilt = Response::from_parts(parts, axum::body::Body::from(bytes));
                let should_fallback = if antigravity_quota_status && quota_reset_ms.is_some() {
                    true
                } else {
                    mark_account_unavailable(
                        db,
                        &conn_id,
                        status.as_u16(),
                        &text,
                        Some(&provider),
                        Some(&model),
                        resets_at_ms,
                    )
                    .await
                };
                if !should_fallback {
                    return Ok(rebuilt);
                }
                tracing::warn!(
                    "[FALLBACK] {provider}/{model} status {status} -> next account"
                );
                exclude_ids.push(conn_id);
                last_status = Some(status);
                last_error = Some(text.chars().take(200).collect::<String>());
                last_response = Some(rebuilt);
            }
            Err(e) => {
                crate::db::repos::usageRepo::track_pending_request(&model, &provider, &conn_id, false, true);
                tracing::error!("[CHAT] handleChatCore failed for {provider}/{model}: {e}");
                // Abort = klien putus (pesan konstan "Request aborted",
                // match exact di chat_error_status): 499 dan return
                // langsung di sini — tanpa fallback akun berikutnya.
                return Ok(error_response(chat_error_status(&e.to_string()), &format!("{e}")));
            }
        }
    }
}

fn extract_resets_at_ms(v: &Value) -> Option<i64> {
    for key in ["resetsAtMs", "resetAtMs", "resets_at", "reset_at"] {
        if let Some(n) = v.get(key).and_then(Value::as_i64) {
            return Some(n);
        }
        if let Some(s) = v.get(key).and_then(Value::as_str) {
            if let Ok(n) = s.parse::<i64>() {
                return Some(n);
            }
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
                return Some(dt.timestamp_millis());
            }
        }
    }
    v.get("error").and_then(extract_resets_at_ms)
}

pub fn module_name() -> &'static str {
    "src/sse/handlers/chat.js"
}

/// Ekstraksi usage lintas format (OpenAI Chat `prompt_tokens_details.cached_tokens`,
/// DeepSeek `prompt_cache_hit_tokens`, Claude `message_start`/`message_delta`,
/// OpenAI Responses `response.completed`, Gemini `usageMetadata`, Ollama) memakai
/// implementasi kanonik tunggal `open-sse/utils/usageTracking.rs`.
fn extract_usage_from_response(response_body: Option<&Value>) -> Option<Value> {
    crate::open_sse_utils_usage_tracking::extract_usage(response_body?)
}

fn canonicalize_for_storage(tokens: &Value) -> Value {
    crate::open_sse_utils_usage_tracking::canonicalize_usage(tokens)
        .unwrap_or_else(|| tokens.clone())
}

/// `saveUsageStats` lokal — canonicalize usage lebih dulu agar cache_read /
/// cache_creation (Claude) terlipat ke prompt_tokens konsisten dengan
/// `usageRepo::calculate_cost_from_tokens`.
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
    let normalized = canonicalize_for_storage(tokens);
    let has_tokens = ["prompt_tokens", "completion_tokens", "cached_tokens"]
        .iter()
        .any(|k| normalized.get(*k).and_then(Value::as_f64).map(|n| n > 0.0).unwrap_or(false));
    if !has_tokens { return; }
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

/// Detail satu request untuk tab Usage → Logs (`requestDetails`).
///
/// ponytail: jalur chat ini tidak mengakumulasi content/thinking (SseUsageTap
/// hanya menangkap usage), dan `GET /api/usage/request-details` meredaksi
/// `request`/`response`/`providerRequest`/`providerResponse`, jadi UI memang
/// tidak menampilkan isi percakapan. Field yang dibutuhkan tab Logs
/// (provider/model/connectionId/tokens/status/latency/timestamp) lengkap.
fn build_chat_request_detail(
    provider: &str,
    model: &str,
    connection_id: &str,
    request_config: &Value,
    tokens: Option<&Value>,
    latency: Value,
    status: &str,
    is_stream: bool,
) -> Value {
    let tokens = tokens
        .map(canonicalize_for_storage)
        .unwrap_or_else(|| json!({ "prompt_tokens": 0, "completion_tokens": 0 }));
    crate::open_sse_handlers_chat_core_request_detail::build_request_detail(
        &json!({
            "provider": provider,
            "model": model,
            "connectionId": if connection_id.is_empty() {
                Value::Null
            } else {
                Value::String(connection_id.to_string())
            },
            "latency": latency,
            "tokens": tokens,
            "request": request_config,
            "providerRequest": Value::Null,
            "providerResponse": Value::Null,
            "response": {
                "content": Value::Null,
                "thinking": Value::Null,
                "type": if is_stream { "streaming" } else { "json" },
            },
            "pxpipe": Value::Null,
            "status": status,
        }),
        None,
    )
}

/// Scanner SSE inkremental untuk usage tracking tanpa batas ukuran stream:
/// mem-parse hanya baris `data:` yang menyebut usage dan menggabungkannya
/// lewat `merge_usage` (penting untuk Claude `message_start` + `message_delta`
/// dan stream > 1 MB).
#[derive(Default)]
struct SseUsageTap {
    pending: Vec<u8>,
    usage: Option<Value>,
}

impl SseUsageTap {
    fn feed_line(&mut self, raw_line: &[u8]) {
        let line = String::from_utf8_lossy(raw_line);
        let Some(rest) = line.trim().strip_prefix("data:") else { return };
        let payload = rest.trim();
        if payload.is_empty() || payload == "[DONE]" { return; }
        // Quick byte-level filter so content-only chunks never allocate JSON AST.
        if !payload.contains("usage") && !payload.contains("prompt_eval_count") { return; }
        if let Ok(chunk) = serde_json::from_str::<Value>(payload) {
            if let Some(u) = extract_usage_from_response(Some(&chunk)) {
                self.usage = crate::open_sse_utils_usage_tracking::merge_usage(
                    self.usage.as_ref(),
                    Some(&u),
                );
            }
        }
    }

    fn push_chunk(&mut self, chunk: &[u8]) {
        const MAX_PENDING_LINE: usize = 2 * 1024 * 1024;
        for &b in chunk {
            if b == b'\n' {
                let line = std::mem::take(&mut self.pending);
                self.feed_line(&line);
            } else if self.pending.len() < MAX_PENDING_LINE {
                self.pending.push(b);
            }
        }
    }

    fn finish(mut self) -> Option<Value> {
        if !self.pending.is_empty() {
            let line = std::mem::take(&mut self.pending);
            self.feed_line(&line);
        }
        self.usage
    }
}

#[cfg(test)]
fn extract_stream_usage(text: &str) -> Option<Value> {
    let mut tap = SseUsageTap::default();
    tap.push_chunk(text.as_bytes());
    tap.finish()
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
        let tap = SseUsageTap::default();
        let stream = axum::body::Body::into_data_stream(body);
        let mut tapped = futures_util::StreamExt::fuse(futures_util::stream::unfold(
            (stream, Some(tap), Some(on_usage), pending_guard),
            |(mut s, mut tap_opt, cb, mut guard)| async move {
                match futures_util::StreamExt::next(&mut s).await {
                    Some(Ok(chunk)) => {
                        if let Some(t) = tap_opt.as_mut() {
                            t.push_chunk(&chunk);
                        }
                        Some((Ok::<_, axum::Error>(chunk), (s, tap_opt, cb, guard)))
                    }
                    other => {
                        if let Some(cb) = cb {
                            if let Some(g) = guard.as_mut() {
                                g.disarm();
                            }
                            let usage = tap_opt.take().and_then(SseUsageTap::finish);
                            cb(usage).await;
                        }
                        match other {
                            Some(Err(e)) => Some((Err::<_, axum::Error>(e), (s, None, None, guard))),
                            _ => None,
                        }
                    }
                }
            },
        ));
        let _ = &mut tapped;
        return Response::from_parts(parts, axum::body::Body::from_stream(tapped));
    }
    let status = parts.status;
    let bytes = match axum::body::to_bytes(
        body,
        crate::open_sse_config_runtime_config::MAX_BUFFER_BODY_BYTES,
    )
    .await
    {
        Ok(b) => b,
        Err(e) => {
            tracing::error!("[CHAT] upstream response body unreadable or over limit: {e}");
            return error_response(
                axum::http::StatusCode::BAD_GATEWAY,
                &format!("Upstream response unreadable: {e}"),
            );
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    #[test]
    fn build_chat_request_detail_has_log_fields() {
        let cfg = json!({"messages": [], "model": "m", "stream": false});
        let tokens = json!({"prompt_tokens": 10, "completion_tokens": 20});
        let d = build_chat_request_detail(
            "prov",
            "mod",
            "conn-1",
            &cfg,
            Some(&tokens),
            json!({"ttft": 5, "total": 42}),
            "success",
            false,
        );
        assert_eq!(d["provider"], "prov");
        assert_eq!(d["model"], "mod");
        assert_eq!(d["connectionId"], "conn-1");
        assert_eq!(d["status"], "success");
        assert_eq!(d["tokens"]["prompt_tokens"], 10);
        assert_eq!(d["latency"]["total"], 42);
        assert!(d.get("timestamp").is_some());
    }

    #[test]
    fn strip_model_context_marker_multibyte_no_panic() {
        // Bug: slice byte mentah pada model multibyte (mis. emoji) panic.
        assert_eq!(strip_model_context_marker("🦀x"), ("🦀x".to_string(), None));
        assert_eq!(
            strip_model_context_marker("gpt-4o[1m]"),
            ("gpt-4o".to_string(), Some("1m".to_string()))
        );
        assert_eq!(
            strip_model_context_marker("模型[1M]"),
            ("模型".to_string(), Some("1m".to_string()))
        );
        assert_eq!(strip_model_context_marker("[1m]"), ("".to_string(), Some("1m".to_string())));
    }

    #[tokio::test]
    async fn wire_disconnect_fused_does_not_panic_past_eof() {
        let (_tx, rx) = tokio::sync::mpsc::channel::<()>(1);
        let finished = Arc::new(AtomicBool::new(false));
        let resp = Response::new(axum::body::Body::from(r#"{"ok":true}"#));
        let wired = wire_disconnect(resp, rx, finished.clone());
        let mut stream = axum::body::Body::into_data_stream(wired.into_body());
        while futures_util::StreamExt::next(&mut stream).await.is_some() {}
        // Polling again after Poll::Ready(None) must not panic (previously hit futures_util unfold panic).
        let extra = futures_util::StreamExt::next(&mut stream).await;
        assert!(extra.is_none());
        assert!(finished.load(Ordering::SeqCst));
    }

    #[test]
    fn stream_usage_extracts_cached_tokens_across_formats_and_over_1mb() {
        // 1) OpenAI Chat Completions with prompt_tokens_details.cached_tokens past 1 MiB of chunks
        let filler = format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"{}\"}}}}]}}\n\n", "a".repeat(2048));
        let mut big_sse = filler.repeat(600); // > 1.2 MB
        big_sse.push_str(
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":1200,\"completion_tokens\":55,\"prompt_tokens_details\":{\"cached_tokens\":900}}}\n\ndata: [DONE]\n\n",
        );
        let u_openai = canonicalize_for_storage(&extract_stream_usage(&big_sse).unwrap());
        assert_eq!(u_openai["cached_tokens"], 900);
        assert_eq!(u_openai["prompt_tokens"], 1200);
        assert_eq!(u_openai["completion_tokens"], 55);

        // 2) DeepSeek prompt_cache_hit_tokens
        let deepseek = "data: {\"usage\":{\"prompt_tokens\":500,\"completion_tokens\":10,\"prompt_cache_hit_tokens\":420}}\n\n";
        let u_ds = canonicalize_for_storage(&extract_stream_usage(deepseek).unwrap());
        assert_eq!(u_ds["cached_tokens"], 420);

        // 3) Claude message_start + message_delta merge & cache folding
        let claude_sse = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":50,\"output_tokens\":1,\"cache_read_input_tokens\":1000,\"cache_creation_input_tokens\":200}}}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":88}}\n\n",
        );
        let u_claude = canonicalize_for_storage(&extract_stream_usage(claude_sse).unwrap());
        assert_eq!(u_claude["cached_tokens"], 1000);
        assert_eq!(u_claude["cache_creation_input_tokens"], 200);
        assert_eq!(u_claude["prompt_tokens"], 1250);
        assert_eq!(u_claude["completion_tokens"], 88);

        // 4) OpenAI Responses API response.completed
        let responses_sse = "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":700,\"output_tokens\":33,\"input_tokens_details\":{\"cached_tokens\":650}}}}\n\n";
        let u_resp = canonicalize_for_storage(&extract_stream_usage(responses_sse).unwrap());
        assert_eq!(u_resp["cached_tokens"], 650);
        assert_eq!(u_resp["prompt_tokens"], 700);

        // 5) Gemini usageMetadata
        let gemini_sse = "data: {\"candidates\":[],\"usageMetadata\":{\"promptTokenCount\":400,\"candidatesTokenCount\":25,\"cachedContentTokenCount\":320}}\n\n";
        let u_gem = canonicalize_for_storage(&extract_stream_usage(gemini_sse).unwrap());
        assert_eq!(u_gem["cached_tokens"], 320);
        assert_eq!(u_gem["prompt_tokens"], 400);
    }
}
