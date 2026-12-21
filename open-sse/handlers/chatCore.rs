//! Port MVP dari 9router `open-sse/handlers/chatCore.js` + `executors/default.js`
//! (bagian OpenAI-compatible saja). JS name mapping:
//! handleChatCore -> handle_chat_core, detectFormat -> detect_format,
//! stripContinuityFields -> strip_continuity_fields,
//! DefaultExecutor.buildUrl/buildHeaders -> `DefaultExecutor::build_url`/`build_headers`
//! di `open-sse/executors/default.rs` (port lengkap).
//!
//! Kontrak executor untuk Agent E (koordinator sambungkan di sini):
//! trait [`ChatExecutor`] adalah batas dispatch MVP. Agent E mengganti
//! pemanggilan `getExecutor(provider)` asal dengan implementasi trait ini
//! dari tree `open-sse/executors/**` tanpa mengubah signature handler:
//! `execute_streaming(ExecutorRequest) -> Response` /
//! `execute_json(ExecutorRequest) -> Response` (reqwest::Response mentah;
//! body streaming diteruskan, tidak di-buffer).

#![allow(dead_code)]

use anyhow::{anyhow, Result};
use axum::{
    body::Body,
    http::{header, StatusCode},
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_translator::concerns_image::FetchImageOptions;
use crate::open_sse_translator::concerns_modality::{strip_unsupported_modalities, ModalityCaps};
use crate::open_sse_translator::concerns_prefetch::prefetch_remote_images;
use crate::open_sse_translator::concerns_thinking_unified::strip_thinking_suffix;
use crate::open_sse_translator::formats::claude::normalize_claude_passthrough;
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_rtk::caveman::injectCaveman;
use crate::open_sse_rtk::customPrompt::injectCustomPrompt;
use crate::open_sse_rtk::headroom::{
    compressWithHeadroom, formatHeadroomLog, formatHeadroomSizeLog, isHeadroomPhantomSavings,
    HeadroomDiagnostics, HeadroomOptions,
};
use crate::open_sse_rtk::ponytail::injectPonytail;
use crate::open_sse_rtk::pxpipe::{compressWithPxpipe, PxpipeOptions, PxpipeTransformResult};
use crate::open_sse_translator::concerns_system_prompt::apply_rea_allow;
use crate::open_sse_translator::{
    init_state as translator_init_state, init_translators, translate_request, translate_response,
    TranslateRequestParams, TranslatorState,
};
use crate::open_sse_handlers_chat_core_sse_to_json_handler::{
    handle_forced_sse_to_json, SseToJsonContext, SseToJsonOutcome,
};
use crate::open_sse_handlers_chat_core_non_streaming_handler::{
    handle_non_streaming_response, NonStreamingContext,
};
use crate::open_sse_handlers_chat_core_streaming_handler::CoreUpstreamResponse;

// clientDetector terdaftar sekali di crate root (`open_sse_utils_client_detector`).

/// Opsi token-saver asal (`rtkEnabled` dst. di `handleChatCore` JS; settings
/// diisi pemanggil SSE). Default = semua off = jalur non-saver sekarang.
#[derive(Debug, Clone)]
pub struct TokenSaverOptions {
    pub rtk_enabled: bool,
    pub headroom_enabled: bool,
    pub headroom_url: Option<String>,
    pub headroom_compress_user_messages: bool,
    pub headroom_timeout_ms: Option<u64>,
    pub caveman_enabled: bool,
    pub caveman_level: Option<String>,
    pub ponytail_enabled: bool,
    pub ponytail_level: Option<String>,
    pub custom_prompt_enabled: bool,
    pub custom_prompt: Option<String>,
    pub rea_allow_enabled: bool,
    pub pxpipe_enabled: bool,
    pub pxpipe_min_chars: Option<usize>,
    pub pxpipe_timeout_ms: Option<u64>,
}

impl Default for TokenSaverOptions {
    fn default() -> Self {
        Self {
            rtk_enabled: true,
            headroom_enabled: false,
            headroom_url: None,
            headroom_compress_user_messages: false,
            headroom_timeout_ms: None,
            caveman_enabled: false,
            caveman_level: None,
            ponytail_enabled: false,
            ponytail_level: None,
            custom_prompt_enabled: false,
            custom_prompt: None,
            rea_allow_enabled: false,
            pxpipe_enabled: false,
            pxpipe_min_chars: None,
            pxpipe_timeout_ms: None,
        }
    }
}

/// `TOKEN_SAVER_HEADER` (`config/runtimeConfig.js` asal).
const TOKEN_SAVER_HEADER: &str = "x-9router-token-saver";

/// `clientRawRequest.headers[TOKEN_SAVER_HEADER]?.toLowerCase() !== "off"` —
/// key header case-insensitive (`rawHeaders` tinggal di `credentials`).
fn token_saver_enabled(credentials: &JsonValue) -> bool {
    let raw = credentials.get("rawHeaders").and_then(JsonValue::as_object);
    match raw.and_then(|h| {
        h.iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(TOKEN_SAVER_HEADER))
            .and_then(|(_, v)| v.as_str())
    }) {
        Some(v) => v.to_lowercase() != "off",
        None => true,
    }
}

/// `onCredentialsRefreshed(newCredentials)` asal: persist kredensial hasil
/// refresh 401/403 ke DB oleh pemanggil (SSE handler punya DbPool).
pub type CredentialsRefreshedHook = std::sync::Arc<
    dyn Fn(JsonValue) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>
        + Send
        + Sync,
>;

/// Satu panggilan upstream ke executor (mirror argumen `executor.execute()` JS).
/// `abort` mirrors the upstream JS `AbortSignal`: executors may poll
/// `req.abort.is_cancelled()` / `req.is_aborted()` or race
/// `req.abort.cancelled().await` in `tokio::select!`. Cloning the request
/// clones the token handle — all clones share one cancellation state, so
/// cancelling the client request cancels every attempt sharing the token.
/// ponytail: not every executor polls the token in its internal loops yet;
/// dispatch-level checks in `handle_chat_core_with_abort` (pre-flight +
/// refresh-backoff sleep) are wired — executor loop polling is a follow-up.
/// `proxy_options` mirrors the upstream JS `proxyOptions` execute argument
/// (built in chatCore.js from `credentials.providerSpecificData`):
/// executors that fetch via `proxy_aware_fetch` forward it as-is instead of
/// re-reading credential keys. SECURITY: it may carry a credentialed proxy
/// URL — never log it or put it in error messages.
#[derive(Debug, Clone)]
pub struct ExecutorRequest {
    pub provider: String,
    pub model: String,
    pub body: JsonValue,
    pub credentials: JsonValue,
    pub stream: bool,
    pub abort: tokio_util::sync::CancellationToken,
    /// Resolved connection-proxy options for this attempt; `None` = no
    /// intended connection proxy (env proxy resolution inside proxyFetch
    /// still applies). Filled by dispatch (see `handle_chat_core_with_abort`).
    pub proxy_options: Option<crate::open_sse_utils_proxy_fetch::ProxyOptions>,
}

impl ExecutorRequest {
    /// Build a request with a fresh (uncancelled) abort token and no
    /// resolved proxy options (`proxy_options: None`).
    pub fn new(
        provider: String,
        model: String,
        body: JsonValue,
        credentials: JsonValue,
        stream: bool,
    ) -> Self {
        Self {
            provider,
            model,
            body,
            credentials,
            stream,
            abort: tokio_util::sync::CancellationToken::new(),
            proxy_options: None,
        }
    }

    /// True once the owning client request has been aborted (disconnect).
    pub fn is_aborted(&self) -> bool {
        self.abort.is_cancelled()
    }
}

impl Default for ExecutorRequest {
    fn default() -> Self {
        Self {
            provider: String::new(),
            model: String::new(),
            body: JsonValue::Null,
            credentials: JsonValue::Null,
            stream: false,
            abort: tokio_util::sync::CancellationToken::new(),
            proxy_options: None,
        }
    }
}

/// Batas dispatch executor. Lihat doc modul.
#[allow(async_fn_in_trait)]
pub trait ChatExecutor: Send + Sync {
    fn execute_streaming(
        &self,
        req: ExecutorRequest,
    ) -> impl std::future::Future<Output = Result<reqwest::Response, String>> + Send + '_;
    fn execute_json(
        &self,
        req: ExecutorRequest,
    ) -> impl std::future::Future<Output = Result<reqwest::Response, String>> + Send + '_;
    /// `executor.noAuth` asal (gate retry 401/403 di `handleChatCore`).
    /// Default `false` = base JS; implementor nyata (enum `Executor` di
    /// `executors/index.rs`) menimpa dari `Executor::no_auth` yang sudah ada.
    fn no_auth(&self) -> bool {
        false
    }
    /// `executor.refreshCredentials(credentials, log)` asal. Default `None`
    /// = `BaseExecutor.refreshCredentials` JS; implementor nyata menimpa
    /// dari `Executor::refresh_credentials` (`executors/index.rs`, sudah ada).
    fn refresh_credentials<'a>(
        &'a self,
        _credentials: &'a JsonValue,
    ) -> impl std::future::Future<Output = Option<JsonValue>> + Send + 'a {
        async move { None }
    }
}

/// Konversi `registry::Value` statis -> `serde_json::Value`
/// (urutan object dipertahankan; cerminan helper yang sama di
/// `executors/default.rs`).
fn registry_value_to_json(value: &crate::registry::Value) -> JsonValue {
    use crate::registry::Value as V;
    match value {
        V::Null => JsonValue::Null,
        V::Bool(b) => JsonValue::Bool(*b),
        V::Int(n) => JsonValue::Number((*n).into()),
        V::Float(f) => {
            serde_json::Number::from_f64(*f).map(JsonValue::Number).unwrap_or(JsonValue::Null)
        }
        V::Str(s) => JsonValue::String((*s).to_string()),
        V::Arr(items) => JsonValue::Array(items.iter().map(registry_value_to_json).collect()),
        V::Obj(pairs) => {
            let mut map = Map::new();
            for (k, v) in *pairs {
                map.insert((*k).to_string(), registry_value_to_json(v));
            }
            JsonValue::Object(map)
        }
    }
}

/// `resolveOpenAICompatibleApiType` (services/provider.js asal):
/// stored `providerSpecificData.apiType` menang; fallback substring id.
fn resolve_openai_compatible_api_type(provider: &str, credentials: &JsonValue) -> &'static str {
    if let Some(stored) = credentials
        .get("providerSpecificData")
        .and_then(|d| d.get("apiType"))
        .and_then(JsonValue::as_str)
    {
        if stored == "chat" || stored == "responses" {
            return if stored == "responses" { FORMATS::OPENAI_RESPONSES } else { FORMATS::OPENAI };
        }
    }
    if provider.contains("responses") {
        FORMATS::OPENAI_RESPONSES
    } else {
        FORMATS::OPENAI
    }
}

/// `getTargetFormat(provider, credentials)` (services/provider.js asal).
/// ponytail: cabang `getProviderConfig` non-compat dibaca dari registry
/// (`transport.format`, fallback openai) — shape `PROVIDERS[provider]` asal
/// yang disintesis untuk compat nodes tidak dipakai di jalur ini.
pub fn get_target_format(provider: &str, credentials: &JsonValue) -> &'static str {
    if provider.starts_with("openai-compatible-") {
        return resolve_openai_compatible_api_type(provider, credentials);
    }
    if provider.starts_with("anthropic-compatible-") {
        return FORMATS::CLAUDE;
    }
    match crate::registry::by_id(provider).and_then(|def| def.transport_format()) {
        Some(format) => format,
        None => FORMATS::OPENAI,
    }
}

/// `resolveTransport(provider, sourceFormat)` (services/provider.js asal):
/// entri `transports[]` registry yang `format`-nya cocok dengan sourceFormat.
fn resolve_transport(provider: &str, source_format: &str) -> Option<JsonValue> {
    let def = crate::registry::by_id(provider)?;
    let transports = def.get("transports")?.as_arr()?;
    transports
        .iter()
        .find(|t| t.get("format").and_then(|v| v.as_str()) == Some(source_format))
        .map(registry_value_to_json)
}

/// `PROVIDERS[provider]?.forceStream === true` (chatCore.js:146 asal).
/// Registry Rust menyimpan flag di `transport.forceStream` (schema.rs juga
/// menulis default top-level `false`) — cek keduanya.
fn provider_requires_streaming(provider: &str) -> bool {
    crate::registry::by_id(provider)
        .and_then(|def| {
            def.jget(&["transport", "forceStream"])
                .or_else(|| def.get("forceStream"))
        })
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

/// `isOpenCodeAlias(aliasOrId)` (config/providerModels.js:10 asal): kosong
/// atau salah satu alias/id OpenCode. Asal memeriksa *alias*; Rust memeriksa
/// id provider dan alias registry-nya (keduanya ada di daftar) sehingga
/// `opencode`/`opencode-go`/`opencode-zen` sama-sama cocok.
fn is_opencode_alias(provider: &str) -> bool {
    const OPENCODE_ALIASES: &[&str] = &["oc", "opencode", "ocg", "opencode-go", "ocz", "opencode-zen"];
    provider.is_empty()
        || OPENCODE_ALIASES.contains(&provider)
        || crate::registry::by_id(provider)
            .and_then(|def| def.alias())
            .is_some_and(|alias| OPENCODE_ALIASES.contains(&alias))
}

/// `findModel` + `modelTargetFormat`/`modelSupportedFormats`/`modelStrip`
/// (config/providerModels.js + providers/models/schema.js asal), dibaca
/// langsung dari `models[]` registry. Fallback family OpenCode terwiring
/// persis urutan asal (`getModelTargetFormat`/`getModelSupportedFormats`):
/// Muse Spark pada alias OpenCode selalu `openai-responses`, lalu entry
/// registry, lalu `opencodeFamilyFormats` untuk id tak dikenal — helpers
/// nyata di `providers/models/helpers.rs` (bukan stub). `modelStrip` asal
/// memang tanpa fallback family (`modelStrip(null)` = `[]`).
fn find_registry_model(
    provider: &str,
    model: &str,
) -> Option<&'static crate::registry::Value> {
    let def = crate::registry::by_id(provider)?;
    let models = def.models()?;
    let base = model.trim_end_matches(|c: char| c == ' ' || c == ')');
    let base = match model.rfind('(') {
        Some(idx) if model.ends_with(')') => model[..idx].trim(),
        _ => base,
    };
    models
        .iter()
        .find(|m| m.get("id").and_then(|v| v.as_str()) == Some(model) || m.get("id").and_then(|v| v.as_str()) == Some(base))
        .or_else(|| {
            if provider == "kiro" || provider == "kr" {
                // `normalizeModelId`: hyphen digit-digit -> dot (schema.js asal).
                let normalized: String = {
                    let bytes = model.as_bytes();
                    let mut out = String::with_capacity(model.len());
                    let mut i = 0;
                    while i < bytes.len() {
                        if bytes[i] == b'-'
                            && i > 0
                            && bytes[i - 1].is_ascii_digit()
                            && i + 1 < bytes.len()
                            && bytes[i + 1].is_ascii_digit()
                        {
                            out.push('.');
                        } else {
                            out.push(bytes[i] as char);
                        }
                        i += 1;
                    }
                    out
                };
                models
                    .iter()
                    .find(|m| m.get("id").and_then(|v| v.as_str()).is_some_and(|id| id == normalized))
            } else {
                None
            }
        })
}

fn model_target_format(provider: &str, model: &str) -> Option<&'static str> {
    // `getModelTargetFormat` asal: Muse Spark pada alias OpenCode menang
    // sebelum lookup registry.
    if is_opencode_alias(provider)
        && crate::open_sse_providers_models_helpers::is_muse_spark_model(Some(model))
    {
        return Some(FORMATS::OPENAI_RESPONSES);
    }
    if let Some(target) = find_registry_model(provider, model)
        .and_then(|m| m.get("targetFormat"))
        .and_then(|v| v.as_str())
    {
        return Some(target);
    }
    if is_opencode_alias(provider) {
        return crate::open_sse_providers_models_helpers::opencode_family_formats(Some(model))
            .and_then(|f| f.target_format);
    }
    None
}

fn model_supported_formats(provider: &str, model: &str) -> Option<Vec<&'static str>> {
    if let Some(entry) = find_registry_model(provider, model) {
        let formats = entry.get("supportedFormats")?.as_arr()?;
        return Some(formats.iter().filter_map(|v| v.as_str()).collect());
    }
    // Id OpenCode tak dikenal (modelsFetcher/passthrough): family regex,
    // default lane chat `[openai]` persis asal — mencegah transport cocok-
    // sourceFormat yang salah sampai ke upstream.
    if is_opencode_alias(provider) {
        return Some(
            crate::open_sse_providers_models_helpers::opencode_family_formats(Some(model))
                .map(|f| f.supported_formats.to_vec())
                .unwrap_or_else(|| vec![FORMATS::OPENAI]),
        );
    }
    None
}

fn model_strip_list(provider: &str, model: &str) -> Vec<String> {
    find_registry_model(provider, model)
        .and_then(|m| m.get("strip"))
        .and_then(|v| v.as_arr())
        .map(|items| {
            items
                .iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// Pemilihan target format 1:1 `handleChatCore` asal (baris alias ->
/// runtimeTransport -> targetFormat): transport yang cocok sourceFormat
/// menang kecuali guard per-model `supportedFormats` menolaknya, lalu
/// transport untuk `modelTargetFormat`, lalu `getTargetFormat`. Mengembalikan
/// (target_format, runtime_transport untuk disuntikkan ke credentials).
fn resolve_target_format(
    provider: &str,
    model: &str,
    source_format: &str,
    credentials: &JsonValue,
) -> (String, Option<JsonValue>) {
    let model_target = model_target_format(provider, model).map(|s| s.to_string());
    let supported = model_supported_formats(provider, model);
    let runtime_transport = resolve_transport(provider, source_format);
    let model_target_transport = match &model_target {
        Some(fmt) => resolve_transport(provider, fmt),
        None => None,
    };
    let use_transport = match &supported {
        None => runtime_transport,
        Some(formats) if formats.iter().any(|f| *f == source_format) => runtime_transport,
        Some(_) => model_target_transport,
    };
    if let Some(rt) = &use_transport {
        if let Some(fmt) = rt.get("format").and_then(JsonValue::as_str) {
            return (fmt.to_string(), Some(rt.clone()));
        }
    }
    if let Some(fmt) = model_target {
        return (fmt, use_transport);
    }
    (get_target_format(provider, credentials).to_string(), use_transport)
}

/// `detectFormat(body)` (services/provider.js asal) — deteksi dari body.
/// JS truthiness dipertahankan: field object/array truthy walau kosong,
/// string kosong/0/false/null/undefined falsy (serde: `is_truthy` di bawah
/// hanya untuk field skalar `logit_bias`/`user`/`stream_options`/
/// `response_format`; `!== undefined` untuk field numerik selalu true bila
/// key ada, termasuk null).
fn js_truthy_scalar(v: &JsonValue) -> bool {
    match v {
        JsonValue::Null | JsonValue::Bool(false) => false,
        JsonValue::Bool(true) => true,
        JsonValue::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        JsonValue::String(s) => !s.is_empty(),
        JsonValue::Array(_) | JsonValue::Object(_) => true,
    }
}

pub fn detect_format_body(body: &JsonValue) -> &'static str {
    // OpenAI Responses API: input array/string tanpa messages.
    if body.get("messages").is_none() {
        if let Some(input) = body.get("input") {
            if input.is_array() || input.is_string() {
                let truthy = match input {
                    JsonValue::String(s) => !s.is_empty(),
                    _ => true,
                };
                if truthy {
                    return FORMATS::OPENAI_RESPONSES;
                }
            }
        }
    }
    // Antigravity: Gemini wrapped in body.request.
    if body.get("request").and_then(|r| r.get("contents")).is_some_and(JsonValue::is_array)
        && body.get("userAgent").and_then(JsonValue::as_str) == Some("antigravity")
    {
        return FORMATS::ANTIGRAVITY;
    }
    // Gemini format: has contents array.
    if body.get("contents").is_some_and(JsonValue::is_array) {
        return FORMATS::GEMINI;
    }
    // OpenAI-specific indicators (checked BEFORE Claude).
    let openai_field = |key: &str| body.get(key).is_some_and(js_truthy_scalar);
    if openai_field("stream_options")
        || openai_field("response_format")
        || body.get("logprobs").is_some()
        || body.get("top_logprobs").is_some()
        || body.get("n").is_some()
        || body.get("presence_penalty").is_some()
        || body.get("frequency_penalty").is_some()
        || openai_field("logit_bias")
        || openai_field("user")
    {
        return FORMATS::OPENAI;
    }
    // Claude format heuristics (services/provider.js asal).
    if let Some(messages) = body.get("messages").and_then(JsonValue::as_array) {
        if let Some(first_msg) = messages.first() {
            let content = first_msg.get("content").and_then(JsonValue::as_array);
            let model_has_slash = body
                .get("model")
                .and_then(JsonValue::as_str)
                .map(|m| m.contains('/'))
                .unwrap_or(false);
            if let Some(content) = content {
                let first_type = content
                    .first()
                    .and_then(|c| c.get("type"))
                    .and_then(JsonValue::as_str);
                if first_type == Some("text") && !model_has_slash {
                    if js_truthy_scalar(body.get("system").unwrap_or(&JsonValue::Null))
                        || js_truthy_scalar(body.get("anthropic_version").unwrap_or(&JsonValue::Null))
                    {
                        return FORMATS::CLAUDE;
                    }
                    let has_claude_image = content.iter().any(|c| {
                        c.get("type").and_then(JsonValue::as_str) == Some("image")
                            && c.get("source").and_then(|s| s.get("type")).and_then(JsonValue::as_str)
                                == Some("base64")
                    });
                    let has_openai_image = content.iter().any(|c| {
                        c.get("type").and_then(JsonValue::as_str) == Some("image_url")
                            && c.get("image_url").and_then(|i| i.get("url")).is_some()
                    });
                    if has_claude_image {
                        return FORMATS::CLAUDE;
                    }
                    if has_openai_image {
                        return FORMATS::OPENAI;
                    }
                    let has_claude_tool = content.iter().any(|c| {
                        matches!(
                            c.get("type").and_then(JsonValue::as_str),
                            Some("tool_use") | Some("tool_result")
                        )
                    });
                    if has_claude_tool {
                        return FORMATS::CLAUDE;
                    }
                }
            }
        }
        // content string / indeterminate: system key ada (!== undefined) -> claude.
        if body.get("system").is_some()
            || js_truthy_scalar(body.get("anthropic_version").unwrap_or(&JsonValue::Null))
        {
            return FORMATS::CLAUDE;
        }
    }
    FORMATS::OPENAI
}

/// `detectFormatByEndpoint` (formats.js) + `detectFormat` (provider.js):
/// endpoint `/v1/responses` dan `/v1/messages` selalu menang; selain itu
/// deteksi body (`detect_format_body`), termasuk kurator chat+input[]
/// dari `detectFormatByEndpoint` yang jatuh ke openai lewat default body.
pub fn detect_format(endpoint: &str, body: &JsonValue) -> &'static str {
    if endpoint.contains("/v1/responses") {
        return FORMATS::OPENAI_RESPONSES;
    }
    if endpoint.contains("/v1/messages") {
        return FORMATS::CLAUDE;
    }
    detect_format_body(body)
}

/// `stripContinuityFields(body)` port 1:1.
pub fn strip_continuity_fields(body: &mut JsonValue) {
    if let Some(msgs) = body.get_mut("messages").and_then(JsonValue::as_array_mut) {
        for msg in msgs.iter_mut() {
            if let Some(obj) = msg.as_object_mut() {
                obj.remove("encrypted_content");
                obj.remove("reasoning_encrypted_content");
            }
        }
    }
}

fn error_response(status: StatusCode, message: &str) -> Response {
    (status, axum::Json(json!({ "error": message }))).into_response()
}

/// Gate `handleForcedSSEToJson` asal (chatCore.js:530): client non-streaming
/// + (provider `forceStream` ATAU format respons provider = openai-responses).
/// `status_success`: cabang error upstream `!providerResponse.ok` asal sudah
/// return sebelum gate, jadi gate hanya tercapai pada respons sukses.
fn forced_sse_to_json_gate(
    client_requested_streaming: bool,
    provider_requires_streaming: bool,
    provider_response_format: &str,
    status_success: bool,
) -> bool {
    status_success
        && !client_requested_streaming
        && (provider_requires_streaming || provider_response_format == FORMATS::OPENAI_RESPONSES)
}

/// `getModelType(alias, model) === "imageGen"` asal (providerModels.js):
/// `kind` lalu `type` entry registry. Tidak ada helper `get_model_type` di
/// `providers/models/helpers.rs`, jadi dibaca dari `find_registry_model`
/// yang sudah ada di file ini.
fn model_type_is_image_gen(provider: &str, model: &str) -> bool {
    find_registry_model(provider, model)
        .and_then(|m| {
            m.get("kind")
                .or_else(|| m.get("type"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
        })
        == Some("imageGen")
}

/// `modelType === "imageGen" || /image|imagen|image-generation/i.test(model)`
/// (chatCore.js:151 asal). `image` sudah menelan dua alternatif lain sebagai
/// substring, tapi ketiganya ditulis agar 1:1 dengan regex asal.
fn is_image_gen_model(provider: &str, model: &str) -> bool {
    if model_type_is_image_gen(provider, model) {
        return true;
    }
    let lowered = model.to_lowercase();
    lowered.contains("image") || lowered.contains("imagen") || lowered.contains("image-generation")
}

/// Header `accept` client mentah (asal `clientRawRequest.headers.accept`);
/// lookup case-insensitive seperti `token_saver_enabled` di atas.
fn accept_header_value(raw_headers: &Map<String, JsonValue>) -> &str {
    raw_headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("accept"))
        .and_then(|(_, v)| v.as_str())
        .unwrap_or("")
}

/// Keputusan stream 1:1 `chatCore.js:145-169` asal. Mengembalikan
/// `(client_requested_streaming, stream)` — keduanya SENGAJA dibedakan
/// persis asal: `client_requested_streaming` (`body.stream === true` atau
/// format sumber selalu-stream) hanya untuk gate forced-SSE-to-JSON,
/// sedangkan `stream` efektif (default: `providerRequiresStreaming ?
/// true : body.stream !== false`, jadi absent = `true` dan hanya `false`
/// eksplisit yang JSON) untuk dispatch executor + cabang respons.
fn decide_stream(
    provider_force_stream: bool,
    body_stream: Option<&JsonValue>,
    always_stream_source: bool,
    image_gen_force_nonstream: bool,
    is_deepseek_tui: bool,
    accept_header: &str,
) -> (bool, bool) {
    // JS strict equality: hanya boolean true/false persis yang dihitung.
    let stream_is_true = matches!(body_stream, Some(JsonValue::Bool(true)));
    let stream_is_false = matches!(body_stream, Some(JsonValue::Bool(false)));
    let client_requested_streaming = stream_is_true || always_stream_source;
    let mut stream = provider_force_stream || !stream_is_false;
    // ImageGen pada antigravity/gemini-cli wajib non-streaming (asal:153).
    if image_gen_force_nonstream {
        stream = false;
    }
    // DeepSeek-TUI non-interaktif tidak bisa parse SSE (asal:160).
    if is_deepseek_tui && !stream_is_true {
        stream = false;
    }
    // Accept: application/json tanpa text/event-stream (AI SDK) (asal:167).
    if accept_header.contains("application/json")
        && !accept_header.contains("text/event-stream")
        && !stream_is_true
        && !provider_force_stream
    {
        stream = false;
    }
    (client_requested_streaming, stream)
}

/// Petakan `SseToJsonOutcome` -> axum `Response` persis hasil
/// `handleForcedSSEToJson` asal: sukses `new Response(JSON, {Content-Type:
/// application/json, Access-Control-Allow-Origin: *})`; gagal
/// `createErrorResult` (status + body error JSON, header sama).
/// `usage`/`finish_reason`/`content` tidak masuk Response — di asal hanya
/// untuk logging/usage DB di dalam JS handler (lihat ponytail di gate).
fn sse_to_json_outcome_response(outcome: SseToJsonOutcome) -> Response {
    let status = StatusCode::from_u16(outcome.status).unwrap_or(StatusCode::BAD_GATEWAY);
    let bytes = serde_json::to_vec(&outcome.body).unwrap_or_default();
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(Body::from(bytes))
        .expect("valid response builder")
}

/// Render satu hasil `translate_response` sebagai frame SSE client lewat
/// `format_sse` (sama seperti `open-sse/utils/stream.rs`): target Claude
/// mendapat `event: <type>`, target Responses mendapat frame
/// `event: <nama>` + payload `data` telanjang (bukan wrapper
/// `{event,data}` milik translator). Tanpa ini Codex putus setelah
/// `response.created` dan Claude kehilangan nama event.
fn sse_frame(value: &JsonValue, client_format: &str) -> String {
    crate::open_sse_utils_stream_helpers::format_sse(Some(value), client_format)
}

/// Payload mentah non-JSON (mis. `[DONE]` upstream): `[DONE]` hanya valid
/// untuk client OpenAI Chat Completions; Claude/Responses berhenti pada
/// `message_stop`/`response.completed`.
fn raw_sse_payload(payload: &str, client_format: &str) -> Option<String> {
    if payload == "[DONE]" && client_format != FORMATS::OPENAI {
        return None;
    }
    Some(format!("data: {payload}\n\n"))
}

/// Tutup stream lewat translator (`translate_response` dengan chunk null =
/// sinyal selesai): mengeluarkan `message_stop`/`response.completed` yang
/// tertunda bila upstream tidak sempat mengirim chunk `finish_reason`.
fn flush_sse_terminal(
    target_format: &str,
    source_format: &str,
    state: &mut TranslatorState,
    out: &mut String,
) {
    for item in translate_response(target_format, source_format, &JsonValue::Null, state) {
        if item.is_null() {
            continue;
        }
        out.push_str(&sse_frame(&item, source_format));
    }
}

/// Passthrough (`source_format == target_format`) tidak menerjemahkan chunk,
/// tapi tetap butuh heartbeat: upstream yang idle lama (model "thinking")
/// membuat Cloudflare/nginx/cloudflared memutus stream. Bungkus stream upstream
/// dengan `timeout` yang sama seperti jalur translate dan kirim
/// `SSE_KEEPALIVE_FRAME` saat idle. Item/tipe error tetap sama, jadi
/// `Body::from_stream` menerima hasilnya apa adanya.
fn keepalive_stream(
    upstream: impl futures_util::Stream<Item = Result<axum::body::Bytes, reqwest::Error>>
        + Send
        + 'static,
) -> impl futures_util::Stream<Item = Result<axum::body::Bytes, reqwest::Error>> + Send {
    let upstream: futures_util::stream::BoxStream<'static, Result<axum::body::Bytes, reqwest::Error>> =
        upstream.boxed();
    let keepalive =
        std::time::Duration::from_millis(crate::open_sse_utils_sse_constants::sse_keepalive_interval_ms());
    futures_util::StreamExt::fuse(futures_util::stream::unfold(
        Some(upstream),
        move |state| async move {
            let mut upstream = state?;
            match tokio::time::timeout(keepalive, upstream.next()).await {
                // Idle upstream: kirim komentar SSE, stream tetap hidup.
                Err(_) => Some((
                    Ok(axum::body::Bytes::from_static(
                        crate::open_sse_utils_sse_constants::SSE_KEEPALIVE_FRAME.as_bytes(),
                    )),
                    Some(upstream),
                )),
                Ok(Some(Ok(bytes))) => Some((Ok(bytes), Some(upstream))),
                Ok(Some(Err(e))) => Some((Err(e), None)),
                // EOF: selesai, tidak ada framing tambahan (passthrough sudah
                // meneruskan `[DONE]` upstream apa adanya).
                Ok(None) => None,
            }
        },
    ))
}

/// Stream SSE upstream -> stream SSE client dengan `translate_response`
/// per event. Buffer teks dipecah per baris; event multi-baris digabung
/// per konvensi SSE (`data:` lines digabung `\n`). Event yang payload-nya
/// bukan JSON lolos apa adanya (raw line diteruskan) — upstream error text
/// tetap terbaca client. State translator dibawa sepanjang stream.
fn translate_sse_stream(
    upstream: impl futures_util::Stream<Item = Result<axum::body::Bytes, reqwest::Error>>
        + Send
        + 'static,
    target_format: String,
    source_format: &'static str,
    mut state: TranslatorState,
) -> impl futures_util::Stream<Item = Result<axum::body::Bytes, std::io::Error>> + Send {
    let upstream: futures_util::stream::BoxStream<'static, Result<axum::body::Bytes, reqwest::Error>> =
        upstream.boxed();
    futures_util::StreamExt::fuse(futures_util::stream::unfold(
        (upstream, String::new(), Vec::<String>::new(), state, target_format, source_format, false),
        |(mut upstream, mut buffer, mut pending_data, mut state, target_format, source_format, flushed)| async move {
            if flushed {
                return None;
            }
            let mut out = String::new();
            let keepalive =
                std::time::Duration::from_millis(crate::open_sse_utils_sse_constants::sse_keepalive_interval_ms());
            loop {
                // Ada event lengkap di buffer? Pecah sebelum tarik chunk lagi.
                while let Some(nl) = buffer.find('\n') {
                    let line = buffer[..nl].trim_end_matches('\r').to_string();
                    buffer.drain(..=nl);
                    if line.is_empty() {
                        if !pending_data.is_empty() {
                            let payload = pending_data.join("\n");
                            pending_data.clear();
                            match serde_json::from_str::<JsonValue>(&payload) {
                                Ok(chunk) => {
                                    for item in translate_response(&target_format, source_format, &chunk, &mut state) {
                                        out.push_str(&sse_frame(&item, source_format));
                                    }
                                }
                                Err(_) => {
                                    if payload == "[DONE]" {
                                        flush_sse_terminal(&target_format, source_format, &mut state, &mut out);
                                    }
                                    if let Some(frame) = raw_sse_payload(&payload, source_format) {
                                        out.push_str(&frame);
                                    }
                                }
                            }
                        }
                        continue;
                    }
                    if let Some(rest) = line.strip_prefix("data:") {
                        pending_data.push(rest.trim_start().to_string());
                    } else if line.starts_with(':') {
                        // SSE comment/heartbeat: teruskan apa adanya.
                        out.push_str(&format!("{line}\n\n"));
                    }
                    // Field SSE lain (event:/id:/retry:) dilewati — payload
                    // data: adalah satu-satunya yang diterjemahkan stream asal.
                }
                if !out.is_empty() {
                    // Simpan state (dibawa mutasi) untuk chunk berikutnya.
                    return Some((
                        Ok(axum::body::Bytes::from(out)),
                        (upstream, buffer, pending_data, state, target_format, source_format, flushed),
                    ));
                }
                match tokio::time::timeout(keepalive, upstream.next()).await {
                    // Upstream idle (model thinking / provider lambat): kirim
                    // komentar SSE supaya tunnel/proxy tidak memutus stream.
                    Err(_) => {
                        out.push_str(crate::open_sse_utils_sse_constants::SSE_KEEPALIVE_FRAME);
                    }
                    Ok(Some(Ok(bytes))) => {
                        buffer.push_str(&String::from_utf8_lossy(&bytes));
                    }
                    Ok(Some(Err(e))) => {
                        return Some((
                            Err(std::io::Error::new(std::io::ErrorKind::Other, e.to_string())),
                            (upstream, buffer, pending_data, state, target_format, source_format, true),
                        ));
                    }
                    Ok(None) => {
                        // EOF: flush sisa buffer + pending payload tanpa newline akhir.
                        if !buffer.trim().is_empty() {
                            if let Some(rest) = buffer.trim().strip_prefix("data:") {
                                pending_data.push(rest.trim_start().to_string());
                            } else {
                                out.push_str(buffer.trim());
                                out.push_str("\n\n");
                            }
                        }
                        if !pending_data.is_empty() {
                            let payload = pending_data.join("\n");
                            pending_data.clear();
                            match serde_json::from_str::<JsonValue>(&payload) {
                                Ok(chunk) => {
                                    for item in translate_response(&target_format, source_format, &chunk, &mut state) {
                                        out.push_str(&sse_frame(&item, source_format));
                                    }
                                }
                                Err(_) => {
                                    if payload == "[DONE]" {
                                        flush_sse_terminal(&target_format, source_format, &mut state, &mut out);
                                    }
                                    if let Some(frame) = raw_sse_payload(&payload, source_format) {
                                        out.push_str(&frame);
                                    }
                                }
                            }
                        }
                        let flushed_now = true;
                        // Pastikan event penutup format klien terkirim walau
                        // upstream berhenti tanpa chunk `finish_reason`.
                        flush_sse_terminal(&target_format, source_format, &mut state, &mut out);
                        if out.is_empty() {
                            return None;
                        }
                        return Some((
                            Ok(axum::body::Bytes::from(out)),
                            (upstream, buffer, pending_data, state, target_format, source_format, flushed_now),
                        ));
                    }
                }
            }
        },
    ))
}

/// `handleChatCore()` — detectFormat -> translateRequest -> executor ->
/// translateResponse (streaming / JSON) -> SSE/JSON ke client.
/// Modality strip + prefetch + passthrough native terwiring (urutan persis
/// chatCore.js:186-200): bila bukan passthrough, modality strip dan
/// `prefetch_remote_images` jalan sebelum `translate_request`; bila
/// passthrough, body diteruskan tanpa translator (model = strip suffix).
/// Token savers terwiring (urutan persis asal: RTK pre-translate khusus
/// `cursor`, lalu post-translate RTK/headroom/REA/caveman/ponytail/custom/
/// pxpipe, semua fail-open). Token refresh+retry 401/403, forced-SSE untuk
/// provider `forceStream` (via `handle_forced_sse_to_json` modul
/// `chatCore/sseToJsonHandler.rs`), dan fallback family OpenCode terwiring
/// (lihat blok masing-masing). Bypass naming (`handleBypassRequest`)
/// sudah terwiring di pemanggil SSE (`src/sse/handlers/chat.rs`:
/// `handle_bypass_request` sebelum dispatch ke core ini). ponytail: SKIP
/// eksplisit yang tersisa — request logging/detail in-core (termasuk efek
/// samping `usage`/`content` dari `sseToJsonHandler`:
/// `saveUsageStats`/`saveRequestDetail`/`trackDone`/`onRequestSuccess`
/// belum punya hook di signature Rust). Pair translator
/// yang belum ada di registry -> 400 `unsupported_format` sebelum dispatch
/// (bukan body salah format ke upstream). Target format dari transport
/// (`runtimeTransport`) tidak divalidasi terhadap executor khusus — semua
/// provider saat ini memakai DefaultExecutor yang menghormati
/// `credentials.runtimeTransport` di `build_url`.
pub async fn handle_chat_core<E: ChatExecutor>(
    executor: &E,
    provider: &str,
    model: &str,
    body: JsonValue,
    credentials: JsonValue,
    endpoint: &str,
    saver: TokenSaverOptions,
    on_credentials_refreshed: Option<CredentialsRefreshedHook>,
) -> Result<Response> {
    handle_chat_core_with_abort(
        executor,
        provider,
        model,
        body,
        credentials,
        endpoint,
        saver,
        on_credentials_refreshed,
        tokio_util::sync::CancellationToken::new(),
    )
    .await
}

/// `handle_chat_core` dengan token abort milik klien: token yang sama
/// dipakai ulang untuk attempt refresh-retry di bawah (dan, oleh pemanggil
/// di `src/sse/handlers/chat.rs`, untuk semua attempt akun/model), jadi
/// disconnect klien membatalkan seluruh rangkaian attempt.
#[allow(clippy::too_many_arguments)]
pub async fn handle_chat_core_with_abort<E: ChatExecutor>(
    executor: &E,
    provider: &str,
    model: &str,
    mut body: JsonValue,
    mut credentials: JsonValue,
    endpoint: &str,
    saver: TokenSaverOptions,
    on_credentials_refreshed: Option<CredentialsRefreshedHook>,
    abort: tokio_util::sync::CancellationToken,
) -> Result<Response> {
    if abort.is_cancelled() {
        return Err(anyhow!("Request aborted"));
    }
    init_translators();
    let source_format = detect_format(endpoint, &body);
    let (target_format, runtime_transport) = resolve_target_format(provider, model, source_format, &credentials);
    if let Some(rt) = runtime_transport {
        if let Some(obj) = credentials.as_object_mut() {
            obj.insert("runtimeTransport".to_string(), rt);
        }
    }
    // Native passthrough + modality/prefetch — urutan persis asal
    // (chatCore.js:179-196). Headers dibaca dari `credentials.rawHeaders`
    // (asal menaruhnya di sana; pemanggil SSE wajib mengisinya).
    let raw_headers: Map<String, JsonValue> = credentials
        .get("rawHeaders")
        .and_then(JsonValue::as_object)
        .cloned()
        .unwrap_or_default();
    let client_tool = crate::open_sse_utils_client_detector::detect_client_tool(&raw_headers, &body);
    let passthrough = crate::open_sse_utils_client_detector::is_native_passthrough(client_tool, provider);
    // RTK pre-translate khusus `cursor` (asal: translator-nya menulis ulang
    // tool_result jadi user text). Lainnya post-translate di bawah.
    let token_saver_enabled = token_saver_enabled(&credentials);
    let upstream_model = crate::open_sse_executors::provider_models::get_model_upstream_id(
        provider,
        model,
        Some(&body),
    );
    let mut pre_translate_rtk: Option<crate::open_sse_rtk::RtkStats> = None;
    if provider == "cursor" {
        pre_translate_rtk = crate::open_sse_rtk::compressMessages(
            &mut body,
            token_saver_enabled && saver.rtk_enabled,
        );
        if let Some(line) = pre_translate_rtk.as_ref().and_then(crate::open_sse_rtk::formatRtkLog) {
            tracing::info!("{line}");
        }
    }
    if !passthrough {
        // Auto-strip media blocks the model can't read (vision/audio/pdf) before translation.
        let caps = crate::providers_capabilities::get_capabilities_for_model(Some(provider), model);
        let modality_caps = ModalityCaps {
            vision: Some(caps.vision),
            audio_input: Some(caps.audio_input),
            pdf: Some(caps.pdf),
        };
        strip_unsupported_modalities(&mut body, source_format, Some(&modality_caps));
        // Convert remote image URLs to base64 for targets that can't fetch URLs.
        // Fail-open persis asal (`catch` -> log warn, lanjut): error apa pun
        // dibuang, JANGAN gagalkan request karena prefetch. Fungsi fetch sudah
        // fail-closed (DNS pinning) — jangan longgarkan.
        let _ = prefetch_remote_images(
            &mut body,
            source_format,
            &target_format,
            &FetchImageOptions::default(),
        )
        .await;
    }
    // Pair yang belum diport ditolak sebelum dispatch: pipeline pivot asal
    // melewatkan langkah yang hilang secara diam-diam, yang di gateway
    // berarti body salah format terkirim ke upstream. Passthrough tidak lewat
    // translator sama sekali (asal: translatedBody = {...body, model}).
    if !passthrough
        && (!crate::open_sse_translator::has_request_translation(source_format, &target_format)
        || !crate::open_sse_translator::has_response_translation(&target_format, source_format))
    {
        return Ok(error_response(
            StatusCode::BAD_REQUEST,
            &format!("unsupported_format: {source_format} -> {target_format} (translator belum diport)"),
        ));
    }
    // Stream wiring asal (chatCore.js:145-169), via `decide_stream`:
    // `client_requested_streaming` (body.stream===true atau format sumber
    // selalu-stream antigravity/gemini/gemini-cli) hanya untuk gate
    // forced-SSE-to-JSON di bawah; `stream` efektif default absent=true
    // (hanya false eksplisit = JSON), dipaksa false oleh imageGen pada
    // antigravity/gemini-cli, deepseek-tui tanpa stream:true, dan Accept
    // application/json tanpa text/event-stream. `client_tool` hasil
    // `detect_client_tool` di atas dipakai ulang untuk cabang deepseek-tui
    // (asal memanggil `detectClientTool` dua kali dengan input sama).
    let (client_requested_streaming, stream) = decide_stream(
        provider_requires_streaming(provider),
        body.get("stream"),
        source_format == FORMATS::ANTIGRAVITY
            || source_format == FORMATS::GEMINI
            || source_format == FORMATS::GEMINI_CLI,
        is_image_gen_model(provider, model)
            && (provider == "antigravity" || provider == "gemini-cli"),
        client_tool == Some("deepseek-tui"),
        accept_header_value(&raw_headers),
    );
    let strip_list = model_strip_list(provider, model);
    let params = TranslateRequestParams {
        credentials: Some(credentials.clone()),
        provider: Some(provider.to_string()),
        strip_list,
        ..TranslateRequestParams::default()
    };
    // Native passthrough: CLI tool dan provider satu ekosistem — body
    // diteruskan tanpa translator/normalisasi (asal chatCore.js:201-217).
    // ponytail: `upstreamModel` asal adalah hasil parse combo/provider; di
    // signature Rust saat ini hanya ada `model` — `model` dipakai apa adanya
    // (strip suffix thinking saja). Cabang codex `suffixThinking`
    // (chatCore.js:204-215) di-skip: `applyThinking`
    // (concerns/thinkingUnified.rs) belum diport. Upgrade path: port
    // apply_thinking lalu terapkan reasoning_effort di sini.
    let mut tool_name_map: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut custom_tool_names: Option<std::collections::HashSet<String>> = None;
    let mut translated;
    if passthrough {
        let mut b = body.clone();
        if let Some(obj) = b.as_object_mut() {
            obj.insert("model".to_string(), JsonValue::String(strip_thinking_suffix(model)));
        }
        if client_tool == Some("claude") {
            let stripped = strip_thinking_suffix(model);
            normalize_claude_passthrough(&mut b, &stripped, Some(provider));
        }
        translated = b;
    } else {
        translated = translate_request(source_format, &target_format, model, &body, stream, &params);
        // `translatedBody._toolNameMap` / `_customToolNames` asal dibaca lalu
        // dihapus sebelum dispatch; state response membawa toolNameMap.
        if let Some(obj) = translated.as_object_mut() {
            if let Some(map) = obj.remove("_toolNameMap").and_then(|v| v.as_object().cloned()) {
                for (k, v) in map {
                    if let Some(s) = v.as_str() {
                        tool_name_map.insert(k, s.to_string());
                    }
                }
            }
            if let Some(names) = obj.remove("_customToolNames").and_then(|v| v.as_array().cloned()) {
                custom_tool_names =
                    Some(names.iter().filter_map(|v| v.as_str().map(str::to_string)).collect());
            }
            obj.insert("model".to_string(), JsonValue::String(model.to_string()));
            obj.insert("stream".to_string(), JsonValue::Bool(stream));
        }
        strip_continuity_fields(&mut translated);
    }
    // Token savers post-translate (asal chatCore.js:288-341): RTK (kecuali
    // sudah pre-translate), headroom, REA, caveman, ponytail, custom, pxpipe.
    // Fail-open: semua saver tidak pernah menggagalkan request.
    let final_format = if passthrough { source_format.to_string() } else { target_format.clone() };
    let mut rtk_stats = pre_translate_rtk;
    if rtk_stats.is_none() {
        rtk_stats =
            crate::open_sse_rtk::compressMessages(&mut translated, token_saver_enabled && saver.rtk_enabled);
    }
    if let Some(line) = rtk_stats.as_ref().and_then(crate::open_sse_rtk::formatRtkLog) {
        tracing::info!("{line}");
    }
    let mut headroom_diagnostics = HeadroomDiagnostics::default();
    let headroom_stats = compressWithHeadroom(
        &mut translated,
        HeadroomOptions {
            enabled: token_saver_enabled && saver.headroom_enabled,
            url: saver.headroom_url.clone(),
            model: Some(upstream_model.clone()),
            format: Some(final_format.clone()),
            compress_user_messages: Some(saver.headroom_compress_user_messages),
            timeout_ms: saver.headroom_timeout_ms,
        },
        Some(&mut headroom_diagnostics),
    )
    .await;
    if let Some(line) = headroom_stats.as_ref().and_then(formatHeadroomLog) {
        let size_line = formatHeadroomSizeLog(&headroom_diagnostics);
        tracing::info!("[HEADROOM] {line}{}", if size_line.is_empty() { String::new() } else { format!(" | {size_line}") });
        if isHeadroomPhantomSavings(headroom_stats.as_ref(), &headroom_diagnostics, None) {
            tracing::warn!("[HEADROOM] reported token delta, but messages and outbound JSON shrank <5% | {}", formatHeadroomSizeLog(&headroom_diagnostics));
        }
    } else if token_saver_enabled && saver.headroom_enabled {
        tracing::warn!("[HEADROOM] skipped: {}{}", headroom_diagnostics.reason.as_deref().unwrap_or("compression unavailable"), headroom_diagnostics.endpoint.as_deref().map(|e| format!(" ({e})")).unwrap_or_default());
    }
    let mut xf: Vec<String> = Vec::new();
    if let Some(stats) = &rtk_stats {
        if !stats.hits.is_empty() {
            xf.push(format!("RTK:{}", stats.hits.len()));
        }
    }
    if saver.rea_allow_enabled && apply_rea_allow(&mut translated, &final_format) {
        xf.push("REAALLOW".to_string());
    }
    if token_saver_enabled && saver.caveman_enabled {
        if let Some(level) = &saver.caveman_level {
            injectCaveman(&mut translated, &final_format, level);
            xf.push(format!("CAVEMAN:{level}"));
        }
    }
    if token_saver_enabled && saver.ponytail_enabled {
        if let Some(level) = &saver.ponytail_level {
            injectPonytail(&mut translated, &final_format, level);
            xf.push(format!("PONYTAIL:{level}"));
        }
    }
    if saver.custom_prompt_enabled
        && injectCustomPrompt(&mut translated, &final_format, saver.custom_prompt.as_deref())
    {
        let n = saver.custom_prompt.as_deref().unwrap_or("").trim().chars().count();
        xf.push(format!("CUSTOMPROMPT:{n}c"));
    }
    if saver.pxpipe_enabled {
        // ponytail: transform host npm `transformAnthropicMessages`
        // (`src/lib/pxpipe/loader.js`) belum diport; None = fail-open
        // `not_installed` persis jalur asal bila pxpipe absen. Tambah loader
        // Rust saat host pxpipe diprioritaskan.
        let outcome = compressWithPxpipe::<std::future::Ready<Result<PxpipeTransformResult, String>>>(
            &translated,
            PxpipeOptions {
                enabled: true,
                format: final_format.clone(),
                model: upstream_model.clone(),
                min_chars: saver.pxpipe_min_chars,
                timeout_ms: saver.pxpipe_timeout_ms,
                transform: None,
            },
        )
        .await;
        if outcome.summary.get("applied").and_then(JsonValue::as_bool) == Some(true) {
            xf.push(format!("PXPIPE:{}img", outcome.summary.get("imageCount").and_then(JsonValue::as_u64).unwrap_or(0)));
        }
        if let Some(new_body) = outcome.body {
            translated = new_body;
        }
    }
    if !xf.is_empty() {
        tracing::info!("[SAVERS] {}", xf.join(" · "));
    }
    // ponytail: token yang sama untuk attempt awal + retry refresh di bawah
    // (clone handle, state berbagi) — cancel klien membatalkan keduanya.
    let mut req = ExecutorRequest::new(
        provider.to_string(),
        model.to_string(),
        translated,
        credentials.clone(),
        stream,
    );
    req.abort = abort.clone();
    // proxyOptions asal (chatCore.js:359-368): dibangun dari
    // `credentials.providerSpecificData` per akun. Titik alami yang sama
    // dengan `abort` di atas; resolusinya memakai helper bersama yang sudah
    // ada (`proxy_options_from_credentials`, pola executor opencode/default),
    // bukan resolusi baru. `None` = tidak ada proxy dimaksudkan — resolusi
    // env di dalam proxyFetch tetap berlaku. Clone untuk retry di bawah
    // membawa nilai yang sama, persis objek asal yang dipakai ulang.
    req.proxy_options =
        crate::open_sse_services_token_refresh::proxy_options_from_credentials(Some(&credentials));
    if req.is_aborted() {
        return Err(anyhow!("Request aborted"));
    }
    let retry_req = req.clone();
    let mut resp = if stream {
        executor.execute_streaming(req).await
    } else {
        executor.execute_json(req).await
    }
    .map_err(|e| anyhow!(e))?;

    // 401/403 -> token refresh + retry sekali (chatCore.js:449-495 asal):
    // refreshWithRetry(3) dengan mutasi refreshToken berputar antar-attempt
    // (provider rotasi RT: xAI/grok-cli), merge hasil ke credentials, lalu
    // execute ulang; respons retry hanya mengganti yang asli bila sukses
    // (`response.ok`), kegagalan apa pun mempertahankan respons 401/403
    // asli (fail-open seperti `catch` asal). Persist DB lewat
    // `on_credentials_refreshed` (hook pemanggil; chat.rs mengisi dengan
    // `update_provider_credentials` persis callback asal).
    if matches!(resp.status().as_u16(), 401 | 403) && !executor.no_auth() {
        let mut refreshed: Option<JsonValue> = None;
        for attempt in 0..3u64 {
            if abort.is_cancelled() {
                return Err(anyhow!("Request aborted"));
            }
            if attempt > 0 {
                tokio::select! {
                    _ = tokio::time::sleep(std::time::Duration::from_millis(attempt * 1000)) => {}
                    _ = abort.cancelled() => return Err(anyhow!("Request aborted")),
                }
            }
            let Some(result) = executor.refresh_credentials(&credentials).await else {
                continue;
            };
            // Rotating refresh_token: terbitkan ulang ke credentials lokal
            // agar attempt berikutnya tidak memakai RT yang sudah terpakai.
            let result_rt = result.get("refreshToken").and_then(JsonValue::as_str).map(str::to_string);
            let current_rt = credentials.get("refreshToken").and_then(JsonValue::as_str).map(str::to_string);
            if result_rt.is_some() && result_rt != current_rt {
                if let Some(access) = result.get("accessToken").cloned() {
                    if let Some(obj) = credentials.as_object_mut() {
                        obj.insert("accessToken".to_string(), access);
                    }
                }
                if let Some(obj) = credentials.as_object_mut() {
                    obj.insert("refreshToken".to_string(), JsonValue::String(result_rt.unwrap()));
                }
            }
            refreshed = Some(result);
            break;
        }
        let has_new_token = refreshed.as_ref().is_some_and(|c| {
            c.get("accessToken").is_some_and(|v| !v.is_null())
                || c.get("copilotToken").is_some_and(|v| !v.is_null())
        });
        if has_new_token {
            if let (Some(obj), Some(new_obj)) = (
                credentials.as_object_mut(),
                refreshed.as_ref().and_then(JsonValue::as_object),
            ) {
                for (k, v) in new_obj {
                    obj.insert(k.clone(), v.clone());
                }
            }
            tracing::info!("TOKEN REFRESHED · {provider}/{model}");
            // `onCredentialsRefreshed(newCredentials)` asal (sebelum retry;
            // kegagalan hook ditelan pemanggil — fail-open seperti `catch`).
            if let (Some(hook), Some(new_creds)) =
                (&on_credentials_refreshed, refreshed.clone())
            {
                hook(new_creds).await;
            }
            let mut retry_req = retry_req;
            retry_req.credentials = credentials.clone();
            let retry_result = if stream {
                executor.execute_streaming(retry_req).await
            } else {
                executor.execute_json(retry_req).await
            };
            match retry_result {
                Ok(retry_resp) if retry_resp.status().is_success() => {
                    resp = retry_resp;
                }
                _ => {
                    tracing::warn!("TOKEN | {provider} retry after refresh failed");
                }
            }
        } else {
            tracing::warn!("TOKEN | {provider} refresh failed");
        }
    }

    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let ct_missing = resp.headers().get(header::CONTENT_TYPE).is_none();
    let upstream_type = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/json")
        .to_string();
    // SSE = content-type event-stream, atau content-type kosong dari
    // upstream Responses (sseToJsonHandler.js:191 asal — Codex kadang
    // mengirim SSE tanpa content-type).
    let is_sse = upstream_type.contains("text/event-stream")
        || (ct_missing && target_format == FORMATS::OPENAI_RESPONSES);

    // Jalur forced-SSE-to-JSON asal (chatCore.js:530-535): client
    // non-streaming + provider `forceStream` / upstream Responses -> buffer
    // body upstream sekali, serahkan ke `handle_forced_sse_to_json`;
    // `handled=false` (body bukan SSE) jatuh ke jalur generik bawah dengan
    // body ter-buffer yang sama. `providerResponseFormat` asal =
    // `result.responseFormat || targetFormat` (chatCore.js:418); seam
    // `ChatExecutor` Rust hanya mengembalikan `reqwest::Response`, jadi
    // fallback `targetFormat` dipakai. ponytail: efek samping
    // `usage`/`content` asal (`saveUsageStats`/`saveRequestDetail`/
    // `trackDone`/`onRequestSuccess`) belum punya hook di signature Rust —
    // outcome hanya dipetakan ke Response.
    let provider_response_format = target_format.clone();
    let mut forced_buffered_body: Option<axum::body::Bytes> = None;
    if forced_sse_to_json_gate(
        client_requested_streaming,
        provider_requires_streaming(provider),
        &provider_response_format,
        status.is_success(),
    ) {
        let mut buffered: Vec<u8> = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| anyhow!("read upstream body: {e}"))?
        {
            buffered.extend_from_slice(&chunk);
        }
        let upstream = CoreUpstreamResponse {
            status: status.as_u16(),
            headers: Vec::new(),
            content_type: if ct_missing { String::new() } else { upstream_type.clone() },
            body: buffered.clone(),
        };
        let ctx = SseToJsonContext {
            provider: provider.to_string(),
            model: model.to_string(),
            source_format: source_format.to_string(),
            target_format: provider_response_format.clone(),
            request_start_ms: 0,
            endpoint: Some(endpoint.to_string()),
            track_done: true,
            on_request_success: false,
            custom_tool_names: custom_tool_names.clone(),
            tool_name_map: (!tool_name_map.is_empty()).then(|| tool_name_map.clone()),
        };
        let outcome = handle_forced_sse_to_json(&upstream, &ctx);
        if outcome.handled {
            return Ok(sse_to_json_outcome_response(outcome));
        }
        forced_buffered_body = Some(axum::body::Bytes::from(buffered));
    }

    // Cabang respons mengikuti `stream` efektif asal (`if (!stream)`
    // non-streaming, else streaming — chatCore.js:536-545), BUKAN
    // `client_requested_streaming` yang hanya dipakai gate forced-SSE di
    // atas: absent stream kini streaming, sedangkan imageGen/deepseek-tui/
    // Accept memaksa jalur JSON di bawah walau format sumber selalu-stream.
    // Body yang sudah ter-buffer gate (`handled=false`) di-stream dari
    // buffer itu (tiruan tee asal), bukan dari `resp` yang sudah habis.
    // Provider yang mengabaikan `stream:true` membalas satu JSON utuh. Tanpa
    // cabang ini jalur stream menerjemahkan body JSON sebagai SSE -> nol
    // event, klien menerima stream kosong ("Streaming response ended before
    // any complete data was received" di Claude Code). Diterjemahkan utuh lalu
    // dibungkus frame SSE sesuai format klien.
    if stream
        && !is_sse
        && forced_buffered_body.is_none()
        && upstream_type.contains("application/json")
    {
        let bytes = resp.bytes().await.map_err(|e| anyhow!("read upstream body: {e}"))?;
        let mut state = translator_init_state(source_format);
        state.tool_name_map = tool_name_map;
        let items: Vec<JsonValue> = serde_json::from_slice::<JsonValue>(&bytes)
            .ok()
            .map(|chunk| translate_response(&target_format, source_format, &chunk, &mut state))
            .unwrap_or_default();
        if !items.is_empty() {
            let mut body = String::new();
            for item in &items {
                body.push_str(&sse_frame(item, source_format));
            }
            let builder = Response::builder()
                .status(status)
                .header(header::CONTENT_TYPE, "text/event-stream")
                // Proxy HTTP di depan gateway (nginx/VPS) jangan men-buffer.
                .header("X-Accel-Buffering", "no")
                .header(header::CACHE_CONTROL, "no-cache");
            return Ok(builder.body(Body::from(body)).expect("valid response builder"));
        }
        let builder = Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, upstream_type.as_str());
        return Ok(builder.body(Body::from(bytes)).expect("valid response builder"));
    }

    if stream {
        let mut state = translator_init_state(source_format);
        state.tool_name_map = tool_name_map;
        let builder = Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, "text/event-stream")
            .header("X-Accel-Buffering", "no")
            .header(header::CACHE_CONTROL, "no-cache");
        if source_format == target_format {
            // Passthrough identik asal (translateResponse same-format):
            // chunk upstream diteruskan tanpa buffer ulang, tapi tetap dibungkus
            // heartbeat agar idle panjang tidak diputus proxy/tunnel.
            let body = match &forced_buffered_body {
                Some(bytes) => Body::from(bytes.to_vec()),
                None => Body::from_stream(keepalive_stream(resp.bytes_stream())),
            };
            return Ok(builder.body(body).expect("valid response builder"));
        }
        let upstream_stream: futures_util::stream::BoxStream<
            'static,
            Result<axum::body::Bytes, reqwest::Error>,
        > = match &forced_buffered_body {
            Some(bytes) => futures_util::stream::iter(std::iter::once(Ok::<_, reqwest::Error>(bytes.clone())))
                .boxed(),
            None => resp.bytes_stream().boxed(),
        };
        let translated_stream = translate_sse_stream(upstream_stream, target_format, source_format, state);
        return Ok(builder.body(Body::from_stream(translated_stream)).expect("valid response builder"));
    }
    if is_sse || source_format != target_format {
        // Non-streaming client, upstream SSE (termasuk provider forceStream
        // yang dipaksa streaming di atas — jalur forced-SSE-to-JSON asal)
        // atau body perlu diterjemahkan:
        // baca penuh, terjemahkan event per event, render ulang sebagai JSON
        // client-format. ponytail: handler asal memakai translateResponse
        // per chunk SSE juga di jalur ini (nonStreamingHandler) — hasil
        // digabung di sini secara minimal; usage/finishReason detail
        // mengikuti converter per-format yang sudah terport.
        // Body JSON non-SSE (mis. Antigravity `response.candidates`) juga
        // diterjemahkan utuh di sini — sebelumnya hanya baris `data:` yang
        // diparsing sehingga respons JSON lolos tanpa `choices`.
        // Body dari cabang forced-SSE (`handled=false`) sudah ter-buffer.
        let bytes = match &forced_buffered_body {
            Some(buffered) => buffered.clone(),
            None => resp.bytes().await.map_err(|e| anyhow!("read upstream body: {e}"))?,
        };
        if !status.is_success() {
            let builder = Response::builder()
                .status(status)
                .header(header::CONTENT_TYPE, upstream_type.as_str());
            return Ok(builder.body(Body::from(bytes)).expect("valid response builder"));
        }
        // `if (!stream) handleNonStreamingResponse(...)` asal (chatCore.js:551):
        // buffer upstream (SSE atau JSON), agregasi per-format, balas SATU
        // respons client-format. Jalur manual di bawah hanya untuk client yang
        // meminta streaming tapi upstream membalas non-SSE; sebelumnya jalur
        // non-stream memakai agregasi manual itu sehingga Claude menerima array
        // event ("body is JSON but not a Message" di Claude Code).
        if !stream {
            let upstream = CoreUpstreamResponse {
                status: status.as_u16(),
                headers: Vec::new(),
                content_type: if ct_missing { String::new() } else { upstream_type.clone() },
                body: bytes.to_vec(),
            };
            let ctx = NonStreamingContext {
                provider: provider.to_string(),
                model: model.to_string(),
                source_format: source_format.to_string(),
                target_format: provider_response_format.clone(),
                on_request_success: false,
                tool_name_map: (!tool_name_map.is_empty()).then(|| tool_name_map.clone()),
                custom_tool_names: custom_tool_names.clone(),
            };
            let outcome = handle_non_streaming_response(&upstream, &ctx);
            let status_out = StatusCode::from_u16(outcome.status).unwrap_or(StatusCode::BAD_GATEWAY);
            let body_bytes = serde_json::to_vec(&outcome.body).unwrap_or_default();
            let builder = Response::builder()
                .status(status_out)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
            return Ok(builder.body(Body::from(body_bytes)).expect("valid response builder"));
        }
        let text = String::from_utf8_lossy(&bytes).to_string();
        let mut state = translator_init_state(source_format);
        state.tool_name_map = tool_name_map;
        let mut items: Vec<JsonValue> = Vec::new();
        if is_sse {
            for line in text.lines() {
                let Some(rest) = line.trim().strip_prefix("data:") else { continue };
                let payload = rest.trim();
                if payload == "[DONE]" {
                    continue;
                }
                if let Ok(chunk) = serde_json::from_str::<JsonValue>(payload) {
                    items.extend(translate_response(&target_format, source_format, &chunk, &mut state));
                }
            }
        } else if let Ok(chunk) = serde_json::from_str::<JsonValue>(&text) {
            items.extend(translate_response(&target_format, source_format, &chunk, &mut state));
        }
        if items.is_empty() {
            // Bukan SSE yang bisa diparse: teruskan body asli.
            let builder = Response::builder()
                .status(status)
                .header(header::CONTENT_TYPE, upstream_type.as_str());
            return Ok(builder.body(Body::from(bytes)).expect("valid response builder"));
        }
        let is_claude_client = source_format == FORMATS::CLAUDE;
        let is_responses_client = source_format == FORMATS::OPENAI_RESPONSES;
        let joined = if items.len() == 1 {
            items[0].clone()
        } else {
            JsonValue::Array(items)
        };
        let rendered = if is_claude_client || is_responses_client {
            joined
        } else {
            // OpenAI client: gabung pilihan streaming jadi satu completion
            // (minimal: teks pertama + tool_calls terakhir + usage terakhir).
            let mut content = String::new();
            let mut tool_calls: Vec<JsonValue> = Vec::new();
            let mut usage = JsonValue::Null;
            let mut finish_reason = JsonValue::Null;
            let mut id = JsonValue::Null;
            let mut model_out = JsonValue::Null;
            for item in if joined.is_array() { joined.as_array().cloned().unwrap_or_default() } else { vec![joined.clone()] } {
                if item.get("id").is_some() {
                    id = item["id"].clone();
                }
                if item.get("model").is_some() {
                    model_out = item["model"].clone();
                }
                if let Some(u) = item.get("usage") {
                    usage = u.clone();
                }
                if let Some(choices) = item.get("choices").and_then(JsonValue::as_array) {
                    for choice in choices {
                        if choice.get("finish_reason").is_some() {
                            finish_reason = choice["finish_reason"].clone();
                        }
                        if let Some(delta) = choice.get("delta") {
                            if let Some(t) = delta.get("content").and_then(JsonValue::as_str) {
                                content.push_str(t);
                            }
                            if let Some(tc) = delta.get("tool_calls").and_then(JsonValue::as_array) {
                                tool_calls.extend(tc.iter().cloned());
                            }
                        }
                        if let Some(msg) = choice.get("message") {
                            if let Some(t) = msg.get("content").and_then(JsonValue::as_str) {
                                if content.is_empty() {
                                    content = t.to_string();
                                }
                            }
                        }
                    }
                }
            }
            let mut message = json!({ "role": "assistant", "content": content });
            if !tool_calls.is_empty() {
                message["tool_calls"] = JsonValue::Array(tool_calls);
            }
            json!({
                "id": id,
                "object": "chat.completion",
                "created": 0,
                "model": model_out,
                "choices": [{ "index": 0, "message": message, "finish_reason": finish_reason }],
                "usage": usage,
            })
        };
        let body_bytes = serde_json::to_vec(&rendered).unwrap_or_default();
        let builder = Response::builder().status(status).header(header::CONTENT_TYPE, "application/json");
        return Ok(builder.body(Body::from(body_bytes)).expect("valid response builder"));
    }
    let bytes = match &forced_buffered_body {
        Some(buffered) => buffered.clone(),
        None => resp.bytes().await.map_err(|e| anyhow!("read upstream body: {e}"))?,
    };
    let builder = Response::builder().status(status).header(header::CONTENT_TYPE, upstream_type.as_str());
    Ok(builder.body(Body::from(bytes)).expect("valid response builder"))
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/chatCore.js"
}

#[cfg(test)]
mod format_checks {
    use super::*;

    // Satu self-check port 1:1: deteksi format endpoint/body, target format
    // provider, dan pemilihan transport. Jalankan: cargo test --bin 9router-rs format_checks
    #[test]
    fn detect_and_target_format() {
        // Endpoint menang atas body (detectFormatByEndpoint + detectFormat).
        let responses_body = json!({ "input": "hi" });
        assert_eq!(detect_format("/v1/responses", &responses_body), FORMATS::OPENAI_RESPONSES);
        let claude_body = json!({ "model": "claude-x", "system": "sys", "messages": [{ "role": "user", "content": "hi" }] });
        assert_eq!(detect_format("/v1/messages", &claude_body), FORMATS::CLAUDE);
        assert_eq!(detect_format_body(&claude_body), FORMATS::CLAUDE);
        // input string tanpa messages -> openai-responses (detectFormat body).
        assert_eq!(detect_format_body(&responses_body), FORMATS::OPENAI_RESPONSES);
        // OpenAI-specific field menang sebelum heuristik claude.
        let openai_body = json!({ "model": "gpt-x", "n": 2, "messages": [{ "role": "user", "content": "hi" }] });
        assert_eq!(detect_format_body(&openai_body), FORMATS::OPENAI);
        // Target format: registry transport.format, fallback openai.
        assert_eq!(get_target_format("openai", &JsonValue::Null), FORMATS::OPENAI);
        assert_eq!(get_target_format("anthropic-compatible-x", &JsonValue::Null), FORMATS::CLAUDE);
        assert_eq!(
            get_target_format("openai-compatible-responses-1", &JsonValue::Null),
            FORMATS::OPENAI_RESPONSES
        );
        // Pair guard: responses->openai dan claude->openai terdaftar.
        init_translators();
        assert!(crate::open_sse_translator::has_request_translation(FORMATS::OPENAI_RESPONSES, FORMATS::OPENAI));
        assert!(crate::open_sse_translator::has_request_translation(FORMATS::CLAUDE, FORMATS::OPENAI));
    }

    // forceStream registry (transport.forceStream) + fallback family OpenCode
    // untuk model tak dikenal (getModelTargetFormat/getModelSupportedFormats asal).
    #[test]
    fn force_stream_and_opencode_family() {
        assert!(provider_requires_streaming("openai"));
        assert!(provider_requires_streaming("codex"));
        assert!(!provider_requires_streaming("provider-tidak-ada-xyz"));
        // Muse Spark id tak dikenal di alias OpenCode -> responses SEBELUM registry.
        assert_eq!(
            model_target_format("opencode", "muse-spark-9.9-unknown"),
            Some(FORMATS::OPENAI_RESPONSES)
        );
        // Family gpt tak dikenal -> supported [openai-responses]; tanpa family -> [openai].
        assert_eq!(
            model_supported_formats("opencode-go", "gpt-unknown-xyz"),
            Some(vec![FORMATS::OPENAI_RESPONSES])
        );
        assert_eq!(
            model_supported_formats("opencode", "totally-unknown-model"),
            Some(vec![FORMATS::OPENAI])
        );
        assert_eq!(model_supported_formats("openai", "gpt-5.5"), None);
    }

    // Token abort: constructor membuat token segar; clone berbagi state
    // yang sama (cancel satu clone terlihat di clone lain).
    #[test]
    fn executor_request_abort_token_shared_by_clone() {
        let req = ExecutorRequest::new(
            "openai".to_string(),
            "gpt-x".to_string(),
            JsonValue::Null,
            JsonValue::Null,
            false,
        );
        assert!(!req.is_aborted());
        let cloned = req.clone();
        req.abort.cancel();
        assert!(cloned.is_aborted());
        assert!(ExecutorRequest::default().abort.is_cancelled() == false);
    }

    // proxy_options: ::new()/Default mengisi None; clone membawa nilai yang
    // sudah di-resolve dispatch (pola field `abort`).
    #[test]
    fn executor_request_proxy_options_none_by_default_and_cloned() {
        let mut req = ExecutorRequest::new(
            "openai".to_string(),
            "gpt-x".to_string(),
            JsonValue::Null,
            JsonValue::Null,
            false,
        );
        assert!(req.proxy_options.is_none());
        assert!(ExecutorRequest::default().proxy_options.is_none());
        req.proxy_options = Some(crate::open_sse_utils_proxy_fetch::ProxyOptions {
            enabled: true,
            connection_proxy_enabled: true,
            url: Some("http://127.0.0.1:7890".to_string()),
            ..Default::default()
        });
        let cloned = req.clone();
        assert!(cloned.proxy_options.as_ref().is_some_and(|p| p.is_enabled()));
    }

    // Gate forced-SSE-to-JSON (chatCore.js:530) + pemetaan outcome -> Response
    // persis hasil JS (`new Response` sukses / `createErrorResult` gagal).
    #[test]
    fn forced_sse_gate_and_outcome_mapping() {
        // Client minta streaming -> gate selalu tutup (jalur streaming).
        assert!(!forced_sse_to_json_gate(true, true, FORMATS::OPENAI_RESPONSES, true));
        // Client JSON + provider forceStream -> buka, format apa pun.
        assert!(forced_sse_to_json_gate(false, true, FORMATS::OPENAI, true));
        // Client JSON + upstream Responses tanpa forceStream -> buka.
        assert!(forced_sse_to_json_gate(false, false, FORMATS::OPENAI_RESPONSES, true));
        // Client JSON, bukan keduanya -> tutup (jalur generik).
        assert!(!forced_sse_to_json_gate(false, false, FORMATS::OPENAI, true));
        // Upstream error (!ok) tidak pernah sampai gate di asal.
        assert!(!forced_sse_to_json_gate(false, true, FORMATS::OPENAI_RESPONSES, false));

        let ok = sse_to_json_outcome_response(SseToJsonOutcome {
            handled: true,
            success: true,
            status: 200,
            body: json!({ "id": "resp_1" }),
            usage: None,
            finish_reason: None,
            content: None,
        });
        assert_eq!(ok.status(), StatusCode::OK);
        assert_eq!(
            ok.headers().get(header::CONTENT_TYPE).unwrap().to_str().unwrap(),
            "application/json"
        );
        assert_eq!(
            ok.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).unwrap().to_str().unwrap(),
            "*"
        );

        let err = sse_to_json_outcome_response(SseToJsonOutcome {
            handled: true,
            success: false,
            status: 504,
            body: json!({ "error": { "message": "idle timeout" } }),
            usage: None,
            finish_reason: None,
            content: None,
        });
        assert_eq!(err.status(), StatusCode::GATEWAY_TIMEOUT);
    }

    // Framing SSE jalur stream live: target Responses/Claude harus memakai
    // `event:` (Codex putus setelah response.created tanpa itu) dan payload
    // wrapper `{event,data}` tidak boleh bocor ke `data:`.
    #[tokio::test]
    async fn translate_sse_stream_framing() {
        init_translators();
        let body = concat!(
            "data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"m\",",
            "\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hi\"},\"finish_reason\":null}]}\n\n",
            // Chunk penutup seperti upstream OpenAI sungguhan (tanpa ini Claude
            // tidak pernah melihat message_stop).
            "data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"m\",",
            "\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}],",
            "\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":1}}\n\n",
            "data: [DONE]\n\n",
        );
        // Argumen mengikuti pemanggil live: (target = format provider upstream
        // = OpenAI, source = format klien).
        let collect = |client: &'static str| {
            let upstream = futures_util::stream::iter(vec![Ok::<_, reqwest::Error>(
                axum::body::Bytes::from(body),
            )]);
            let state = translator_init_state(client);
            let stream = translate_sse_stream(upstream, FORMATS::OPENAI.to_string(), client, state);
            async move {
                let mut out = Vec::new();
                let mut stream = Box::pin(stream);
                while let Some(item) = stream.next().await {
                    out.extend_from_slice(&item.expect("stream item"));
                }
                String::from_utf8_lossy(&out).to_string()
            }
        };

        let responses = collect(FORMATS::OPENAI_RESPONSES).await;
        assert!(responses.contains("event: response.created"), "{responses}");
        assert!(responses.contains("event: response.completed"), "{responses}");
        assert!(!responses.contains("data: {\"data\""), "{responses}");

        let claude = collect(FORMATS::CLAUDE).await;
        assert!(claude.contains("event: message_start"), "{claude}");
        assert!(claude.contains("event: message_stop"), "{claude}");
        assert!(!claude.contains("data: [DONE]"), "{claude}");

        let openai = collect(FORMATS::OPENAI).await;
        assert!(openai.contains("data: "), "{openai}");
        assert!(openai.contains("data: [DONE]"), "{openai}");
    }

    // Jalur passthrough (source == target) juga harus heartbeat: tanpa ini
    // provider same-format yang idle lama tetap diputus proxy/tunnel.
    #[tokio::test]
    async fn keepalive_stream_emits_keepalive_when_idle() {
        std::env::set_var("SSE_KEEPALIVE_INTERVAL_MS", "10");
        let upstream =
            futures_util::stream::pending::<Result<axum::body::Bytes, reqwest::Error>>();
        let mut stream = Box::pin(keepalive_stream(upstream));
        let first = stream.next().await.expect("item").expect("ok");
        let text = String::from_utf8_lossy(&first);
        assert_eq!(text, ": keepalive\n\n", "{text}");
    }

    // Heartbeat tidak boleh menyisipkan apa pun setelah EOF: passthrough
    // meneruskan `[DONE]` apa adanya lalu stream harus selesai.
    #[tokio::test]
    async fn keepalive_stream_passes_chunks_and_ends_on_eof() {
        std::env::set_var("SSE_KEEPALIVE_INTERVAL_MS", "10");
        let upstream = futures_util::stream::iter(vec![Ok::<_, reqwest::Error>(
            axum::body::Bytes::from_static(b"data: [DONE]\n\n"),
        )]);
        let mut stream = Box::pin(keepalive_stream(upstream));
        let first = stream.next().await.expect("item").expect("ok");
        assert_eq!(&first[..], b"data: [DONE]\n\n");
        assert!(stream.next().await.is_none());
    }

    // Stream translate harus mengirim heartbeat saat upstream idle, supaya
    // Cloudflare/nginx tidak memutus stream yang sedang "thinking".
    #[tokio::test]
    async fn translate_sse_stream_emits_keepalive_when_idle() {
        init_translators();
        std::env::set_var("SSE_KEEPALIVE_INTERVAL_MS", "10");
        let upstream =
            futures_util::stream::pending::<Result<axum::body::Bytes, reqwest::Error>>();
        let state = translator_init_state(FORMATS::CLAUDE);
        let mut stream = Box::pin(translate_sse_stream(
            upstream,
            FORMATS::OPENAI.to_string(),
            FORMATS::CLAUDE,
            state,
        ));
        let first = stream.next().await.expect("item").expect("ok");
        std::env::remove_var("SSE_KEEPALIVE_INTERVAL_MS");
        let text = String::from_utf8_lossy(&first);
        assert!(text.contains(": keepalive"), "{text}");
    }

    // Keputusan stream (chatCore.js:145-169): `(client_requested, stream)`.
    #[test]
    fn stream_decision_branches() {
        let absent: Option<&JsonValue> = None;
        let explicit_true = json!(true);
        let explicit_false = json!(false);
        let null_stream = JsonValue::Null;
        let string_false = json!("false");
        // Default absent -> stream=true walau client_requested=false.
        assert_eq!(decide_stream(false, absent, false, false, false, ""), (false, true));
        assert_eq!(decide_stream(false, Some(&explicit_false), false, false, false, ""), (false, false));
        assert_eq!(decide_stream(false, Some(&explicit_true), false, false, false, ""), (true, true));
        // Nilai non-boolean: !== false -> true; === true tidak terpenuhi.
        assert_eq!(decide_stream(false, Some(&null_stream), false, false, false, ""), (false, true));
        assert_eq!(decide_stream(false, Some(&string_false), false, false, false, ""), (false, true));
        // Format selalu-stream: client_requested=true walau false eksplisit.
        assert_eq!(decide_stream(false, Some(&explicit_false), true, false, false, ""), (true, false));
        assert_eq!(decide_stream(false, absent, true, false, false, ""), (true, true));
        // forceStream menang atas false eksplisit.
        assert_eq!(decide_stream(true, Some(&explicit_false), false, false, false, ""), (false, true));
        // imageGen-force-nonstream menang atas forceStream + explicit true.
        assert_eq!(decide_stream(true, Some(&explicit_true), false, true, false, ""), (true, false));
        // deepseek-tui: tanpa stream===true -> false; dengan -> true.
        assert_eq!(decide_stream(false, absent, false, false, true, ""), (false, false));
        assert_eq!(decide_stream(false, Some(&null_stream), false, false, true, ""), (false, false));
        assert_eq!(decide_stream(false, Some(&explicit_true), false, false, true, ""), (true, true));
        // Accept application/json saja -> false; ada SSE -> tetap true.
        assert_eq!(decide_stream(false, absent, false, false, false, "application/json"), (false, false));
        assert_eq!(
            decide_stream(false, absent, false, false, false, "application/json, text/event-stream"),
            (false, true)
        );
        // Accept kalah oleh explicit true dan oleh forceStream.
        assert_eq!(decide_stream(false, Some(&explicit_true), false, false, false, "application/json"), (true, true));
        assert_eq!(decide_stream(true, absent, false, false, false, "application/json"), (false, true));

        // Deteksi imageGen: regex case-insensitive + entry registry.
        assert!(is_image_gen_model("antigravity", "gemini-3.1-flash-image"));
        assert!(is_image_gen_model("gemini-cli", "imagen-4.0-generate-001"));
        assert!(is_image_gen_model("provider-tidak-ada-xyz", "Some-IMAGE-model"));
        assert!(!is_image_gen_model("provider-tidak-ada-xyz", "some-text-model"));
    }
}
