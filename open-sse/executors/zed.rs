//! Port dari 9router `open-sse/executors/zed.js` (318 baris).
//!
//! `ZedExecutor extends BaseExecutor` dengan `super("zed")`; `execute`
//! di-override penuh (tidak memakai pipeline DefaultExecutor) karena wire
//! Zed (`{thread_id, prompt_id, provider, model, provider_request}` ke
//! `POST /completions`, tukar LLM-token, frame NDJSON status) tidak cocok
//! dengan kontrak generik. Provider request diterjemahkan per upstream Zed
//! (Anthropic/OpenAI-Responses/Google/xAI) memakai translator yang sudah
//! terport, lalu chunk provider diterjemahkan balik ke OpenAI Chat
//! Completions.
//!
//! Pasangan translator yang dipakai persis asal:
//! - request: `openaiToClaudeRequest` (anthropic) -> `open_ai_to_claude_request`;
//!   `openaiToGeminiRequest` lalu hapus `safetySettings` (google) ->
//!   `openai_to_gemini_request`; `openaiToOpenAIResponsesRequest(model, body,
//!   true, credentials)` (open_ai) -> `openai_to_openai_responses_request`;
//!   xAI diteruskan apa adanya dengan `model`/`stream` diset.
//! - response: `claudeToOpenAIResponse` -> `claude_to_open_ai_response`;
//!   `geminiToOpenAIResponse` -> `gemini_to_open_ai_response`;
//!   `openaiResponsesToOpenAIResponse` ->
//!   `open_ai_responses_to_open_ai_response`; xAI diteruskan apa adanya.
//! Pasangan-pasangan itu sudah terport di `crate::open_sse_translator`;
//! tidak ada pasangan yang perlu ditolak sebagai `unsupported_format`.
//! State translator memakai `init_state(FORMATS::*)` persis `initState` asal
//! (xAI: state.model diset eksplisit).
//!
//! `wrapZedCompletionStream` asal adalah `TransformStream` JS; di Rust
//! stream reqwest dibaca per baris (buffer UTF-8 lossy, padanan
//! `TextDecoder` asal) dan dibungkus ulang via `reqwest::Body::wrap_stream`
//! (pola yang sama dengan `normalize_codebuddy_stream`). Body non-ok
//! diteruskan mentah, persis asal (`if (!response.ok || !response.body)
//! return response`). LLM token tidak pernah masuk log; header di log hanya
//! status/provider.
//!
//! ponytail (abort): `signal` JS kini dibawa sebagai
//! `Option<CancellationToken>` dari `req.abort` (clone di trait
//! `execute_streaming`/`execute_json`) dan dipoll di kepala
//! `execute_with_abort`/`resolve_model_with_abort` serta kepala loop
//! unfold `wrap_zed_stream_internal`; `None` = perilaku lama (jalur
//! publik `execute`/`resolve_model`/`wrap_zed_completion_stream`
//! mempertahankan signature dan mendelegasikan dengan `None`). Fetch
//! katalog `resolve_zed_models` dan `zed_llm_fetch` tidak di-race —
//! abort terlihat pada cek sebelum/sesudahnya, error konstan
//! values-free `"Request aborted"`.
//!
//! Nama fungsi mengikuti mapping JS: `normalizeZedProvider ->
//! normalize_zed_provider`, `buildProviderRequest -> build_provider_request`,
//! `initProviderState -> init_provider_state`, `convertProviderEvent ->
//! convert_provider_event`, `createErrorChunk -> create_error_chunk`,
//! `enqueueSseObject -> enqueue_sse_object`, `unwrapZedLine ->
//! unwrap_zed_line`, `normalizeStatus -> normalize_status`,
//! `wrapZedCompletionStream -> wrap_zed_completion_stream`,
//! `resolveModel -> resolve_model`, `parseError -> parse_error`.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use futures_util::StreamExt;

use super::base::BaseExecutor;
use crate::open_sse_shared_zed_auth as zed_auth;

use crate::open_sse_translator::{
    formats::FORMATS, init_state, TranslatorState,
};

/// `true` bila token abort klien sudah ter-cancel; `None` = tidak pernah
/// abort (perilaku lama persis).
fn is_aborted(abort: &Option<tokio_util::sync::CancellationToken>) -> bool {
    abort.as_ref().is_some_and(|t| t.is_cancelled())
}

/// `ZED_PROVIDER` (zed.js): nilai wire field `provider` POST /completions.
/// Bukan display name — `cloud.zed.dev` mencocokkan persis; nilai tak dikenal
/// gagal 500 sebelum model dibaca.
pub mod ZED_PROVIDER {
    pub const ANTHROPIC: &str = "anthropic";
    pub const OPENAI: &str = "open_ai";
    pub const GOOGLE: &str = "google";
    pub const XAI: &str = "x_ai";
}

/// `normalizeZedProvider(value, model)` — port 1:1. `value` adalah provider
/// katalog (`raw.provider`) bila ada, selain itu inferensi dari id model.
pub fn normalize_zed_provider(value: Option<&str>, model: &str) -> &'static str {
    let raw = value.unwrap_or("").to_lowercase();
    match raw.as_str() {
        "anthropic" => return ZED_PROVIDER::ANTHROPIC,
        "openai" | "open_ai" => return ZED_PROVIDER::OPENAI,
        "google" | "gemini" => return ZED_PROVIDER::GOOGLE,
        "xai" | "x_ai" | "x-ai" => return ZED_PROVIDER::XAI,
        _ => {}
    }
    let m = model.to_lowercase();
    if m.contains("claude") {
        ZED_PROVIDER::ANTHROPIC
    } else if m.contains("gemini") {
        ZED_PROVIDER::GOOGLE
    } else if m.contains("grok") || m.contains("xai") {
        ZED_PROVIDER::XAI
    } else {
        ZED_PROVIDER::OPENAI
    }
}

/// `buildProviderRequest(provider, model, body, stream, credentials)` — 1:1.
/// Stream diteruskan `true` untuk jalur translator persis asal
/// (`openaiToClaudeRequest(model, body, true)` dst.).
pub fn build_provider_request(
    provider: &str,
    model: &str,
    body: &JsonValue,
    stream: bool,
    credentials: &JsonValue,
) -> JsonValue {
    if provider == ZED_PROVIDER::ANTHROPIC {
        return crate::open_sse_translator::request::openai_to_claude::open_ai_to_claude_request(
            model, body, true,
        );
    }
    if provider == ZED_PROVIDER::GOOGLE {
        let mut gemini_request =
            crate::open_sse_translator::request::openai_to_gemini::openai_to_gemini_request(
                model, body, true,
            );
        // Backend Gemini hosted Zed memakai kosakata safety Vertex, bukan
        // enum API publik — drop `safetySettings` khusus jalur ini persis asal.
        if let Some(obj) = gemini_request.as_object_mut() {
            obj.remove("safetySettings");
        }
        return gemini_request;
    }
    if provider == ZED_PROVIDER::OPENAI {
        return crate::open_sse_translator::request::openai_responses::openai_to_openai_responses_request(
            model,
            body,
            true,
            Some(credentials),
        );
    }
    // xAI OpenAI-shaped — teruskan apa adanya (model/stream diset).
    let mut out = body.clone();
    if let Some(obj) = out.as_object_mut() {
        obj.insert("model".to_string(), JsonValue::String(model.to_string()));
        obj.insert("stream".to_string(), JsonValue::Bool(stream));
    }
    out
}

/// `initProviderState(provider, model)` — 1:1. xAI: `state.model = model`.
pub fn init_provider_state(provider: &str, model: &str) -> TranslatorState {
    if provider == ZED_PROVIDER::ANTHROPIC {
        return init_state(FORMATS::CLAUDE);
    }
    if provider == ZED_PROVIDER::GOOGLE {
        return init_state(FORMATS::GEMINI);
    }
    if provider == ZED_PROVIDER::OPENAI {
        return init_state(FORMATS::OPENAI_RESPONSES);
    }
    let mut state = init_state(FORMATS::OPENAI);
    state.model = Some(model.to_string());
    state
}

/// `convertProviderEvent(provider, event, state)` — 1:1. `event` null dipakai
/// untuk flush akhir stream (kontrak translator asal untuk chunk null).
pub fn convert_provider_event(
    provider: &str,
    event: &JsonValue,
    state: &mut TranslatorState,
) -> Option<Vec<JsonValue>> {
    if provider == ZED_PROVIDER::ANTHROPIC {
        return crate::open_sse_translator::response::claude_to_openai::claude_to_open_ai_response(
            event, state,
        );
    }
    if provider == ZED_PROVIDER::GOOGLE {
        return crate::open_sse_translator::response::gemini_to_openai::gemini_to_open_ai_response(
            event, state,
        );
    }
    if provider == ZED_PROVIDER::OPENAI {
        return crate::open_sse_translator::response::openai_responses::open_ai_responses_to_open_ai_response(
            event, state,
        );
    }
    if event.is_null() {
        return None;
    }
    Some(vec![event.clone()])
}

fn now_unix_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `createErrorChunk(model, message)` — 1:1 (id berbasis waktu persis asal).
pub fn create_error_chunk(model: &str, message: &str) -> JsonValue {
    let now_ms_val = now_unix_ms();
    json!({
        "id": format!("chatcmpl-zed-error-{now_ms_val}"),
        "object": "chat.completion.chunk",
        "created": (now_ms_val / 1000) as u64,
        "model": model,
        "choices": [
            { "index": 0, "delta": { "content": format!("[Zed error] {message}") }, "finish_reason": "stop" },
        ],
    })
}

/// `enqueueSseObject(controller, encoder, chunk)` — 1:1: null dilewati,
/// array di-flatten satu frame per item.
fn enqueue_sse_object(out: &mut String, chunk: &Option<Vec<JsonValue>>) {
    let Some(items) = chunk else { return };
    for item in items {
        if item.is_null() {
            continue;
        }
        out.push_str(&format!("data: {}\n\n", serde_json::to_string(item).unwrap_or_default()));
    }
}

pub enum ZedLine {
    Done,
    Event(JsonValue),
    Status(JsonValue),
}

/// `unwrapZedLine(line)` — 1:1: strip `\r`, trim, prefix `data:`, `[DONE]`,
/// lalu `{event}`/`{status}`/bare JSON; parse gagal -> None.
pub fn unwrap_zed_line(line: &str) -> Option<ZedLine> {
    let mut text = line.strip_suffix('\r').unwrap_or(line).trim().to_string();
    if text.is_empty() {
        return None;
    }
    if let Some(rest) = text.strip_prefix("data:") {
        text = rest.trim_start().to_string();
    }
    if text == "[DONE]" {
        return Some(ZedLine::Done);
    }
    let parsed: JsonValue = serde_json::from_str(&text).ok()?;
    if let Some(obj) = parsed.as_object() {
        if obj.contains_key("event") {
            return Some(ZedLine::Event(obj.get("event").cloned().unwrap_or(JsonValue::Null)));
        }
        if obj.contains_key("status") {
            return Some(ZedLine::Status(obj.get("status").cloned().unwrap_or(JsonValue::Null)));
        }
    }
    Some(ZedLine::Event(parsed))
}

/// `normalizeStatus(status)` — 1:1: string -> `{type}`, object berisi satu
/// key object -> `{type: key, ...value}`, object lain diteruskan.
pub fn normalize_status(status: &JsonValue) -> Option<JsonValue> {
    if status.is_null() {
        return None;
    }
    if let Some(s) = status.as_str() {
        return Some(json!({ "type": s }));
    }
    if let Some(obj) = status.as_object() {
        if let Some((key, value)) = obj.iter().next() {
            if value.is_object() {
                let mut out = Map::new();
                out.insert("type".to_string(), JsonValue::String(key.clone()));
                for (k, v) in value.as_object().unwrap() {
                    out.insert(k.clone(), v.clone());
                }
                return Some(JsonValue::Object(out));
            }
        }
        return Some(status.clone());
    }
    None
}

/// `wrapZedCompletionStream(response, provider, model)` — 1:1 lewat
/// `reqwest::Body::wrap_stream`. Non-ok diteruskan mentah (body tidak
/// disentuh), persis cabang asal.
pub fn wrap_zed_completion_stream(
    response: reqwest::Response,
    provider: &str,
    model: &str,
) -> reqwest::Response {
    if !response.status().is_success() {
        return response;
    }
    wrap_zed_stream_internal(response, provider, model, None)
}

/// `ZedExecutor` (zed.js) — `BaseExecutor("zed")` dengan `execute` penuh.
#[derive(Clone)]
pub struct ZedExecutor {
    pub base: BaseExecutor,
}

impl ZedExecutor {
    /// `constructor()`: `super("zed")`.
    pub fn new() -> Self {
        ZedExecutor {
            base: BaseExecutor::new("zed", None),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `resolveModel(model, credentials, signal, log)` — 1:1: katalog live;
    /// model tak ditemukan -> force-refresh sekali; error katalog -> infer
    /// dari id model (log warn, tanpa token).
    pub async fn resolve_model(
        &self,
        model: &str,
        credentials: &JsonValue,
    ) -> (&'static str, Option<JsonValue>) {
        self.resolve_model_with_abort(model, credentials, &None).await
    }

    async fn resolve_model_with_abort(
        &self,
        model: &str,
        credentials: &JsonValue,
        abort: &Option<tokio_util::sync::CancellationToken>,
    ) -> (&'static str, Option<JsonValue>) {
        if is_aborted(abort) {
            return (normalize_zed_provider(None, model), None);
        }
        let options = zed_auth::ZedFetchOptions {
            config: self.base.config.clone(),
            ..Default::default()
        };
        match zed_auth::resolve_zed_models(credentials, &options).await {
            Ok(catalog) => {
                let raw = catalog
                    .as_ref()
                    .and_then(|c| c.raw_by_id.get(model).cloned());
                if raw.is_none() {
                    if is_aborted(abort) {
                        return (normalize_zed_provider(None, model), None);
                    }
                    let mut refresh = options.clone();
                    refresh.force_refresh = true;
                    if let Ok(refreshed) = zed_auth::resolve_zed_models(credentials, &refresh).await {
                        let raw2 = refreshed
                            .as_ref()
                            .and_then(|c| c.raw_by_id.get(model).cloned());
                        let provider = normalize_zed_provider(
                            raw2.as_ref().and_then(|r| r.get("provider")).and_then(JsonValue::as_str),
                            model,
                        );
                        return (provider, raw2);
                    }
                }
                let provider = normalize_zed_provider(
                    raw.as_ref().and_then(|r| r.get("provider")).and_then(JsonValue::as_str),
                    model,
                );
                (provider, raw)
            }
            Err(error) => {
                tracing::warn!(target: "ZED", "model catalog unavailable, inferring provider for {model}: {}", error.message);
                (normalize_zed_provider(None, model), None)
            }
        }
    }

    /// `execute({model, body, stream, credentials, signal, log,
    /// proxyOptions})` — 1:1. `body` di sini adalah body yang sudah
    /// diterjemahkan chatCore ke format target provider (openai); executor
    /// menerjemahkannya lagi ke bentuk provider Zed persis asal.
    pub async fn execute(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> Result<(reqwest::Response, JsonValue), String> {
        self.execute_with_abort(model, body, stream, credentials, None).await
    }

    async fn execute_with_abort(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<(reqwest::Response, JsonValue), String> {
        if is_aborted(&abort) {
            return Err("Request aborted".to_string());
        }
        let (provider, _raw) = self.resolve_model_with_abort(model, credentials, &abort).await;
        if is_aborted(&abort) {
            return Err("Request aborted".to_string());
        }
        let provider_request = build_provider_request(provider, model, body, stream, credentials);
        let thread_id = body
            .get("thread_id")
            .cloned()
            .filter(|v| !v.is_null() && !matches!(v, JsonValue::Bool(false)) && v != &JsonValue::String(String::new()))
            .or_else(|| {
                credentials
                    .get("_clientSessionId")
                    .and_then(JsonValue::as_str)
                    .filter(|s| !s.is_empty())
                    .map(|s| JsonValue::String(s.to_string()))
            })
            .unwrap_or(JsonValue::Null);
        let prompt_id = body.get("prompt_id").cloned().unwrap_or(JsonValue::Null);
        let payload = json!({
            "thread_id": thread_id,
            "prompt_id": prompt_id,
            "provider": provider,
            "model": model,
            "provider_request": provider_request,
        });

        let mut headers = super::base::Headers::new();
        headers.set("Content-Type", "application/json");
        headers.set("Accept", "application/x-ndjson, text/event-stream, */*");
        headers.set("User-Agent", "9router/zed");
        let version = self
            .base
            .cfg_str("appVersion")
            .map(str::to_string)
            .or_else(|| {
                self.base
                    .cfg("appVersion")
                    .map(|v| match v {
                        JsonValue::String(s) => s.clone(),
                        other => other.to_string(),
                    })
            })
            .unwrap_or_else(|| "0.200.0".to_string());
        headers.set("x-zed-version", &version);
        headers.set(zed_auth::ZED_HEADERS::CLIENT_SUPPORTS_STATUS, "true");
        headers.set(zed_auth::ZED_HEADERS::CLIENT_SUPPORTS_STREAM_ENDED, "true");

        let fetch_options = crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions {
            method: Some("POST".to_string()),
            headers,
            body: Some(payload.to_string().into_bytes()),
            ..Default::default()
        };
        let options = zed_auth::ZedFetchOptions {
            config: self.base.config.clone(),
            proxy_options: credentials
                .get("_proxyOptions")
                .filter(|v| v.is_object())
                .cloned(),
            ..Default::default()
        };
        let response = zed_auth::zed_llm_fetch(credentials, "/completions", &options, &fetch_options)
            .await
            .map_err(|e| e.message)?;
        if is_aborted(&abort) {
            return Err("Request aborted".to_string());
        }
        let wrapped = if response.status().is_success() {
            wrap_zed_stream_internal(response, provider, model, abort.clone())
        } else {
            response
        };
        Ok((wrapped, payload))
    }

    /// `parseError(response, bodyText)` — 1:1. Mengembalikan None bila parse
    /// JSON gagal total dan tidak ada pesan (kontrak pemanggil asal memakai
    /// `parsed?.`).
    pub fn parse_error(&self, status: u16, body_text: &str) -> Option<JsonValue> {
        parse_zed_error(status, body_text)
    }

    /// `refreshCredentials()` asal: `return null` (token long-lived).
    pub async fn refresh_credentials(&self, _credentials: &JsonValue) -> Option<JsonValue> {
        None
    }

    /// `needsRefresh()` asal: `return false`.
    pub fn needs_refresh(&self) -> bool {
        false
    }

    async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        if is_aborted(&abort) {
            return Err("Request aborted".to_string());
        }
        let (response, _payload) = self.execute_with_abort(model, body, stream, credentials, abort).await?;
        Ok(response)
    }
}

/// `parseError(response, bodyText)` asal sebagai fungsi bebas (dipakai trait
/// dispatch maupun pemanggil langsung).
pub fn parse_zed_error(status: u16, body_text: &str) -> Option<JsonValue> {
    let parsed: JsonValue = serde_json::from_str(if body_text.is_empty() { "{}" } else { body_text })
        .unwrap_or(JsonValue::Null);
    let error_obj = parsed.get("error").filter(|v| !v.is_null());
    let code = parsed
        .get("code")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| error_obj.and_then(|e| e.get("code")).and_then(JsonValue::as_str))
        .unwrap_or("");
    let raw_message = parsed
        .get("message")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| error_obj.and_then(|e| e.get("message")).and_then(JsonValue::as_str))
        .or_else(|| if body_text.is_empty() { None } else { Some(body_text) })
        .map(str::to_string);
    if code == "trial_blocked" {
        let msg = raw_message.unwrap_or_default();
        return Some(json!({
            "status": status,
            "message": format!(
                "Zed trial access is blocked upstream. The account can list hosted models, but Zed is refusing completions until trial/billing access is enabled or unblocked. Zed says: {msg}"
            ),
        }));
    }
    if !code.is_empty() {
        let msg = raw_message.unwrap_or_default();
        return Some(json!({ "status": status, "message": format!("Zed {code}: {msg}") }));
    }
    let message = raw_message.unwrap_or_else(|| format!("Zed upstream error: {status}"));
    Some(json!({ "status": status, "message": message }))
}

/// Implementasi riil `wrapZedCompletionStream`: state translator dibawa utuh
/// antar poll unfold (upstream, buffer teks, state translator, provider,
/// model, done). EOF menjalankan `finish` persis asal.
fn wrap_zed_stream_internal(
    response: reqwest::Response,
    provider: &str,
    model: &str,
    abort: Option<tokio_util::sync::CancellationToken>,
) -> reqwest::Response {
    let status = response.status();
    let provider_owned = provider.to_string();
    let model_owned = model.to_string();
    let translator = init_provider_state(provider, model);

    type State<S> = (
        S,
        String,
        TranslatorState,
        String,
        String,
        bool,
        bool,
        Option<tokio_util::sync::CancellationToken>,
    );
    let initial: State<_> = (
        Box::pin(response.bytes_stream()),
        String::new(),
        translator,
        provider_owned,
        model_owned,
        false,
        false,
        abort,
    );

    fn process_line(
        line: &str,
        out: &mut String,
        finished: &mut bool,
        provider: &str,
        model: &str,
        state: &mut TranslatorState,
    ) {
        if *finished {
            return;
        }
        let Some(payload) = unwrap_zed_line(line) else { return };
        match payload {
            ZedLine::Done => {
                let final_chunk = convert_provider_event(provider, &JsonValue::Null, state);
                enqueue_sse_object(out, &final_chunk);
                out.push_str("data: [DONE]\n\n");
                *finished = true;
            }
            ZedLine::Status(status_value) => {
                let status = normalize_status(&status_value);
                let stype = status
                    .as_ref()
                    .and_then(|s| s.get("type"))
                    .and_then(JsonValue::as_str)
                    .map(str::to_string);
                let has_failed = status.as_ref().is_some_and(|s| {
                    s.get("failed").is_some_and(|v| !v.is_null() && !matches!(v, JsonValue::Bool(false)))
                });
                if stype.as_deref() == Some("failed") || has_failed {
                    let failed = status
                        .as_ref()
                        .and_then(|s| {
                            s.get("failed")
                                .filter(|v| !v.is_null() && !matches!(v, JsonValue::Bool(false)))
                                .cloned()
                        })
                        .unwrap_or_else(|| status.clone().unwrap_or(JsonValue::Null));
                    let message = failed
                        .get("message")
                        .and_then(JsonValue::as_str)
                        .map(str::to_string)
                        .or_else(|| failed.get("error").and_then(JsonValue::as_str).map(str::to_string))
                        .or_else(|| failed.get("code").and_then(JsonValue::as_str).map(str::to_string))
                        .unwrap_or_else(|| "request failed".to_string());
                    let chunk = create_error_chunk(model, &message);
                    enqueue_sse_object(out, &Some(vec![chunk]));
                    let final_chunk = convert_provider_event(provider, &JsonValue::Null, state);
                    enqueue_sse_object(out, &final_chunk);
                    out.push_str("data: [DONE]\n\n");
                    *finished = true;
                } else if stype.as_deref() == Some("stream_ended") {
                    let final_chunk = convert_provider_event(provider, &JsonValue::Null, state);
                    enqueue_sse_object(out, &final_chunk);
                    out.push_str("data: [DONE]\n\n");
                    *finished = true;
                }
            }
            ZedLine::Event(event) => {
                let converted = convert_provider_event(provider, &event, state);
                enqueue_sse_object(out, &converted);
            }
        }
    }

    let stream = futures_util::StreamExt::fuse(futures_util::stream::unfold(initial, move |state| async move {
        let (mut upstream, mut buffer, mut translator_state, provider, model, mut done, finished, abort) = state;
        if done {
            return None;
        }
        let mut out = String::new();
        let mut finished_now = finished;
        loop {
            if is_aborted(&abort) {
                // SECURITY: pesan konstan values-free; buffer parsial
                // dibuang, bukan EOF bersih (pola windsurf/trae).
                done = true;
                let next: State<_> = (upstream, buffer, translator_state, provider, model, done, finished_now, abort);
                return Some((
                    Err(std::io::Error::new(std::io::ErrorKind::Other, "Request aborted")),
                    next,
                ));
            }
            // Proses semua baris lengkap yang sudah terbuffer sebelum poll
            // upstream berikutnya (persis loop `while indexOf("\n")` asal).
            let mut progressed = false;
            while let Some(nl) = buffer.find('\n') {
                let line = buffer[..nl].to_string();
                buffer.drain(..=nl);
                process_line(&line, &mut out, &mut finished_now, &provider, &model, &mut translator_state);
                progressed = true;
                if finished_now {
                    break;
                }
            }
            if finished_now {
                done = true;
                let next: State<_> = (upstream, buffer, translator_state, provider, model, done, finished_now, abort);
                if out.is_empty() {
                    return None;
                }
                return Some((Ok(axum::body::Bytes::from(out)), next));
            }
            if !out.is_empty() {
                let next: State<_> = (upstream, buffer, translator_state, provider, model, done, finished_now, abort);
                return Some((Ok(axum::body::Bytes::from(out)), next));
            }
            let _ = progressed;
            let abort_token = abort.clone();
            let next_item = match abort_token {
                Some(token) => tokio::select! {
                    biased;
                    _ = token.cancelled() => {
                        done = true;
                        let next: State<_> = (upstream, buffer, translator_state, provider, model, done, finished_now, abort);
                        return Some((
                            Err(std::io::Error::new(std::io::ErrorKind::Other, "Request aborted")),
                            next,
                        ));
                    }
                    item = upstream.next() => item,
                },
                None => upstream.next().await,
            };
            match next_item {
                Some(Ok(bytes)) => {
                    buffer.push_str(&String::from_utf8_lossy(&bytes));
                }
                Some(Err(e)) => {
                    let next: State<_> = (upstream, buffer, translator_state, provider, model, true, finished_now, abort);
                    return Some((Err(std::io::Error::new(std::io::ErrorKind::Other, e.to_string())), next));
                }
                None => {
                    // EOF: `flush(controller)` asal — proses sisa buffer lalu finish.
                    if !buffer.is_empty() {
                        let rest = std::mem::take(&mut buffer);
                        process_line(&rest, &mut out, &mut finished_now, &provider, &model, &mut translator_state);
                    }
                    if !finished_now {
                        let final_chunk = convert_provider_event(&provider, &JsonValue::Null, &mut translator_state);
                        enqueue_sse_object(&mut out, &final_chunk);
                        out.push_str("data: [DONE]\n\n");
                        finished_now = true;
                    }
                    done = true;
                    let next: State<_> = (upstream, buffer, translator_state, provider, model, done, finished_now, abort);
                    if out.is_empty() {
                        return None;
                    }
                    return Some((Ok(axum::body::Bytes::from(out)), next));
                }
            }
        }
    }));

    let mut builder = axum::http::Response::builder()
        .status(status.as_u16())
        .header("Content-Type", "text/event-stream")
        .header("Cache-Control", "no-cache");
    if let Some(headers) = builder.headers_mut() {
        let _ = headers;
    }
    let body = reqwest::Body::wrap_stream(stream);
    match builder.body(body) {
        Ok(http_response) => reqwest::Response::from(http_response),
        Err(_) => {
            // Header statis di atas selalu valid; fallback defensif tanpa
            // pernah panic keluar jalur.
            let fallback = axum::http::Response::builder()
                .status(200)
                .body(reqwest::Body::from(Vec::<u8>::new()))
                .expect("valid fallback response");
            reqwest::Response::from(fallback)
        }
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for ZedExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, true, &req.credentials, Some(req.abort.clone())).await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, false, &req.credentials, Some(req.abort.clone())).await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/zed.js"
}
