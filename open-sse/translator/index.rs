//! Port dari 9router `open-sse/translator/index.js` — registry + pipeline pivot OpenAI.
//!
//! Tree root area ini adalah file ini sendiri; koordinator mendaftarkannya
//! di `src/main.rs` sebagai:
//!
//! ```ignore
//! #[path = "../open-sse/translator/index.rs"]
//! pub mod open_sse_translator;
//! ```
//!
//! Path publik hasil deklarasi: `crate::open_sse_translator::...`.
//! Referensi silang di dalam translator memakai `super::`/`crate::open_sse_translator::`
//! sesuai pola executors (`super::base::...`); `crate::registry::by_id` sudah
//! terdaftar di crate root (`src/main.rs`) dan dipakai untuk quirks provider.
//!
//! Perbedaan yang dipaksa bahasa (PLAN.md prinsip 5):
//! - Registry JS memakai `Map` + closure bebas; di Rust berupa
//!   `Mutex<HashMap<String, Arc<RequestFn>>>` dengan fn pointer bertipe
//!   [`RequestFn`]/[`ResponseFn`] (bukan `Box<dyn Fn>` generik) supaya
//!   registrasi dari modul pair tetap sederhana dan thread-safe.
//! - `translate_request`/`translate_response` di JS menerima argumen posisional
//!   panjang; di Rust param opsional dibundel dalam [`TranslateRequestParams`]
//!   dan [`TranslateResponseParams`] agar signature tetap dapat dibaca.
//!   Urutan langkah pipeline dipertahankan 1:1 dari asal.
//! - State streaming JS adalah object bebas; di Rust berupa struct
//!   [`TranslatorState`] dengan field yang dipetakan jelas (nama field Rust
//!   snake_case, komentar menyebut nama field JS asal).
//! - Langkah pipeline yang bergantung file stub Fase 0 di luar scope slice
//!   ini (kini hanya blok cloaking Antigravity yang nonaktif di asal)
//!   dilewati eksplisit dengan komentar `ponytail:` (fungsi + file asal).
//!
//! Langkah pipeline yang kini terhubung (semua helper sudah terport):
//! - `normalizeThinkingConfig` (`services/provider.rs` ->
//!   `crate::open_sse_services_provider::normalize_thinking_config`)
//! - `captureSessionId` (`utils/sessionManager.rs` ->
//!   `crate::open_sse_utils_session_manager::capture_session_id`; ditulis ke
//!   `credentials._clientSessionId` bila credentials ada, scope = targetFormat)
//! - `applyThinking` (`concerns/thinkingUnified.rs::apply_thinking`, intent
//!   dari `captureThinking` pre-translation; dilewati hanya untuk kiro
//!   openai/claude persis asal)
//! - `cloakClaudeTools`/`decloakStreamChunk` (`utils/claudeCloaking.rs`),
//!   bersama `restoreToolNames` (`utils/opencodeFingerprint.rs`) — ketiganya
//!   terhubung konsisten: cloak hanya untuk provider quirk
//!   `cloakToolsOnOAuth` + token OAuth `sk-ant-oat`; decloak/restore aktif
//!   di semua jalur `translate_response` (no-op bila map kosong).
//! - `ensureStreamToolCallIds` (`utils/streamHelpers.rs`) di jalur
//!   same-format `translate_response`, state `stream_tool_call_ids`
//!   menjembatani tipe `HashMap<i64, String>` state ke `HashMap<Number, String>`
//!   helper (index non-integer dikumpulkan apa adanya seperti Map JS).
//!
//! Langkah yang masih dilewati eksplisit:
//! - `AntigravityExecutor.cloakTools` (komentar nonaktif di asal; `executors/antigravity.rs` stub)
//! - `reqLogger.logOpenAIRequest` (logger param; di Rust diteruskan sebagai
//!   closure opsional di [`TranslateRequestParams::req_logger`], default None)

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

#[path = "formats.rs"]
pub mod formats;
#[path = "schema/index.rs"]
pub mod schema;
#[path = "errors.rs"]
pub mod errors;
#[path = "concerns/toolCall.rs"]
pub mod concerns_tool_call;
#[path = "concerns/thinkingUnified.rs"]
pub mod concerns_thinking_unified;
#[path = "concerns/chunk.rs"]
pub mod concerns_chunk;
#[path = "concerns/image.rs"]
pub mod concerns_image;
#[path = "concerns/json.rs"]
pub mod concerns_json;
#[path = "concerns/message.rs"]
pub mod concerns_message;
#[path = "concerns/finishReason.rs"]
pub mod concerns_finish_reason;
#[path = "concerns/usage.rs"]
pub mod concerns_usage;
#[path = "concerns/reasoning.rs"]
pub mod concerns_reasoning;
#[path = "concerns/claudeMessage.rs"]
pub mod concerns_claude_message;
#[path = "concerns/paramSupport.rs"]
pub mod concerns_param_support;
#[path = "concerns/systemPrompt.rs"]
pub mod concerns_system_prompt;
#[path = "concerns/thinking.rs"]
pub mod concerns_thinking;
#[path = "concerns/kiroConversation.rs"]
pub mod concerns_kiro_conversation;
#[path = "concerns/modality.rs"]
pub mod concerns_modality;
#[path = "concerns/prefetch.rs"]
pub mod concerns_prefetch;

pub use formats::FORMATS;

use concerns_thinking_unified::{apply_thinking, capture_thinking};
use concerns_tool_call::{ensure_tool_call_ids, fix_missing_tool_responses};
use formats::claude::{ensure_trailing_user_turn, prepare_claude_request, PrepareClaudeParams};
use formats::openai::{filter_to_openai_format, FilterOptions};
use schema::{GEMINI_ROLE, ROLE};

// ---------------------------------------------------------------------------
// Registry (register / requestRegistry / responseRegistry asal)
// ---------------------------------------------------------------------------

/// Signature translator request asal:
/// `(model, body, stream, credentials, translationOptions?) -> body`.
/// `stream` dan `translation_options` mengikuti asal (passthrough).
pub type RequestFn = fn(
    model: &str,
    body: &Value,
    stream: bool,
    credentials: Option<&Value>,
    translation_options: &TranslationOptions,
) -> Value;

/// Signature translator response asal: `(chunk, state) -> chunk | chunk[] | null`.
pub type ResponseFn = fn(chunk: &Value, state: &mut TranslatorState) -> Option<Vec<Value>>;

/// `translationOptions` asal (index.js): hanya `preserveCacheControl` di slice ini.
#[derive(Debug, Clone, Copy, Default)]
pub struct TranslationOptions {
    pub preserve_cache_control: bool,
}

static REQUEST_REGISTRY: RwLock<Vec<(String, String, RequestFn)>> = RwLock::new(Vec::new());
static RESPONSE_REGISTRY: RwLock<Vec<(String, String, ResponseFn)>> = RwLock::new(Vec::new());

fn upsert_pair<F>(entries: &mut Vec<(String, String, F)>, from: &str, to: &str, f: F) {
    if let Some(existing) = entries.iter_mut().find(|(a, b, _)| a == from && b == to) {
        existing.2 = f;
    } else {
        entries.push((from.to_string(), to.to_string(), f));
    }
}

/// `register(from, to, requestFn, responseFn)` — Register translator.
/// Di Rust closure dibatasi fn pointer (bukan closure menangkap state) —
/// translator pair tidak menangkap environment, mengikuti asal.
pub fn register(
    from: &str,
    to: &str,
    request_fn: Option<RequestFn>,
    response_fn: Option<ResponseFn>,
) {
    if let Some(f) = request_fn {
        let mut guard = REQUEST_REGISTRY.write().unwrap_or_else(|e| e.into_inner());
        upsert_pair(&mut guard, from, to, f);
    }
    if let Some(f) = response_fn {
        let mut guard = RESPONSE_REGISTRY.write().unwrap_or_else(|e| e.into_inner());
        upsert_pair(&mut guard, from, to, f);
    }
}

/// Registrasi request saja (helper untuk modul pair request-only, mis.
/// `request/openai-responses.js` asal yang mendaftarkan request fn + null).
pub fn register_request(from: &str, to: &str, request_fn: RequestFn) {
    register(from, to, Some(request_fn), None);
}

/// Registrasi response saja (helper untuk modul pair response-only).
pub fn register_response(from: &str, to: &str, response_fn: ResponseFn) {
    register(from, to, None, Some(response_fn));
}

fn get_request_fn(from: &str, to: &str) -> Option<RequestFn> {
    let guard = REQUEST_REGISTRY.read().unwrap_or_else(|e| e.into_inner());
    guard
        .iter()
        .find(|(a, b, _)| a == from && b == to)
        .map(|(_, _, f)| *f)
}

fn get_response_fn(from: &str, to: &str) -> Option<ResponseFn> {
    let guard = RESPONSE_REGISTRY.read().unwrap_or_else(|e| e.into_inner());
    guard
        .iter()
        .find(|(a, b, _)| a == from && b == to)
        .map(|(_, _, f)| *f)
}

/// Cek ketersediaan pair request untuk `source -> target` mengikuti pipeline
/// pivot asal: direct route persis, atau source->openai lalu openai->target
/// (langkah yang formatnya openai dilewati). Dipakai handler untuk menolak
/// format yang pair-nya belum diport sebelum dispatch ke upstream —
/// `translate_request` asal diam-diam melewatkan langkah yang fn-nya hilang,
/// yang di gateway berarti body salah format terkirim ke upstream.
pub fn has_request_translation(source: &str, target: &str) -> bool {
    if source == target {
        return true;
    }
    if get_request_fn(source, target).is_some() {
        return true;
    }
    let step1 = source == FORMATS::OPENAI || get_request_fn(source, FORMATS::OPENAI).is_some();
    let step2 = target == FORMATS::OPENAI || get_request_fn(FORMATS::OPENAI, target).is_some();
    step1 && step2
}

/// Cek ketersediaan pair response untuk `target -> source` (arah sebaliknya),
/// dengan logika pivot yang sama seperti [`has_request_translation`].
pub fn has_response_translation(target: &str, source: &str) -> bool {
    if source == target {
        return true;
    }
    if get_response_fn(target, source).is_some() {
        return true;
    }
    let step1 = target == FORMATS::OPENAI || get_response_fn(target, FORMATS::OPENAI).is_some();
    let step2 = source == FORMATS::OPENAI || get_response_fn(FORMATS::OPENAI, source).is_some();
    step1 && step2
}

// No-op: translators self-register via the static imports at the bottom of this file.
// Di Rust self-register dilakukan `init_translators()` (lihat bawah) yang
// memanggil register_* dari modul pair yang diport.
fn ensure_initialized() {}

/// `initTranslators()` — Kept for backward compatibility; translators are
/// already registered at import time (di Rust: di sini, dari modul pair
/// yang sudah diport di slice ini).
pub fn init_translators() {
    ensure_initialized();
    register_request_openai_responses();
    register_response_claude_openai();
    register_response_openai_claude();
    crate::open_sse_translator::request::claude_to_openai::register_claude_openai_request();
    crate::open_sse_translator::request::openai_to_claude::register_openai_claude_request();
    crate::open_sse_translator::request::gemini_to_openai::register_gemini_openai_request();
    crate::open_sse_translator::request::openai_to_gemini::register_openai_gemini_request();
    crate::open_sse_translator::request::openai_to_vertex::register_openai_vertex_request();
    crate::open_sse_translator::response::gemini_to_openai::register_gemini_openai_response();
    crate::open_sse_translator::response::openai_to_antigravity::register_openai_antigravity_response();
    crate::open_sse_translator::response::commandcode_to_openai::register_commandcode_openai_response();
    crate::open_sse_translator::request::openai_to_ollama::register_openai_ollama_request();
    crate::open_sse_translator::response::ollama_to_openai::register_ollama_openai_response();
    crate::open_sse_translator::request::openai_to_cursor::register_openai_cursor_request();
    crate::open_sse_translator::response::cursor_to_openai::register_cursor_openai_response();
    crate::open_sse_translator::request::antigravity_to_openai::register_antigravity_openai_request();
    crate::open_sse_translator::request::claude_to_kiro::register_claude_kiro_request();
    crate::open_sse_translator::request::openai_to_kiro::register_openai_kiro_request();
    crate::open_sse_translator::response::kiro_to_openai::register_kiro_openai_response();
    crate::open_sse_translator::response::kiro_to_claude::register_kiro_claude_response();
    crate::open_sse_translator::request::openai_to_commandcode::register_openai_commandcode_request();
    register_response_openai_responses();
}

fn register_response_openai_responses() {
    crate::open_sse_translator::response::openai_responses::register_openai_responses_response();
}

fn register_response_claude_openai() {
    crate::open_sse_translator::response::claude_to_openai::register_claude_openai_response();
}

fn register_response_openai_claude() {
    crate::open_sse_translator::response::openai_to_claude::register_openai_claude_response();
}

fn register_request_openai_responses() {
    // Semua 30 pair upstream (16 request + 14 response) terdaftar di
    // `init_translators` di atas; helper ini hanya request openai-responses.
    crate::open_sse_translator::request::openai_responses::register_openai_responses_request();
}

// ---------------------------------------------------------------------------
// Quirks provider (PROVIDERS[provider]?.quirks asal)
// ---------------------------------------------------------------------------

pub fn provider_quirk_bool(provider: Option<&str>, key: &str) -> bool {
    let Some(provider) = provider else { return false };
    let Some(def) = crate::registry::by_id(provider) else { return false };
    // JS asal: PROVIDERS[id] = buildTransport(transport) — `quirks` hidup di
    // transport (`transport.quirks`), bukan top-level registry entry. Cek
    // transport dulu (bentuk registry saat ini), lalu top-level (bila pindah).
    let in_quirks = |q: Option<&crate::registry::Value>| -> Option<bool> {
        q.and_then(|q| q.get(key)).and_then(|v| v.as_bool())
    };
    in_quirks(def.jget(&["transport", "quirks"]))
        .or_else(|| in_quirks(def.get("quirks")))
        .unwrap_or(false)
}

/// `PROVIDERS[provider]?.quirks?.preserveCacheControl`
pub fn provider_preserve_cache_control(provider: Option<&str>) -> bool {
    provider_quirk_bool(provider, "preserveCacheControl")
}

/// `PROVIDERS[provider]?.quirks?.cloakToolsOnOAuth`
pub fn provider_cloak_tools_on_oauth(provider: Option<&str>) -> bool {
    provider_quirk_bool(provider, "cloakToolsOnOAuth")
}

// ---------------------------------------------------------------------------
// stripContentTypes + detectClientLastRole (lokal index.js asal)
// ---------------------------------------------------------------------------

/// `stripContentTypes(body, stripList)` — Strip specific content types from
/// messages (explicit opt-in via strip[] in PROVIDER_MODELS).
/// Mutasi in-place mengikuti asal.
pub fn strip_content_types(body: &mut Value, strip_list: &[&str]) {
    if strip_list.is_empty() {
        return;
    }
    let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) else {
        return;
    };
    let strip_image = strip_list.contains(&"image");
    let strip_audio = strip_list.contains(&"audio");
    let should_strip = |type_: Option<&str>| -> bool {
        match type_ {
            Some("image_url") | Some("image") => strip_image,
            Some("audio_url") | Some("input_audio") => strip_audio,
            _ => false,
        }
    };
    for msg in messages.iter_mut() {
        let Some(content) = msg.get_mut("content") else { continue };
        let Some(arr) = content.as_array().cloned() else {
            continue;
        };
        let filtered: Vec<Value> = arr
            .into_iter()
            .filter(|part| !should_strip(part.get("type").and_then(|t| t.as_str())))
            .collect();
        let new_content = if filtered.is_empty() {
            json!("")
        } else {
            Value::Array(filtered)
        };
        if let Value::Object(o) = msg {
            o.insert("content".to_string(), new_content);
        }
    }
}

/// `detectClientLastRole(body)` — Role the client's conversation actually ended
/// on, in the source format's own shape. Hanya trailing model/assistant eksplisit
/// yang merupakan prefill asli dan harus diteruskan ke `ensureTrailingUserTurn`
/// sebagai `ROLE.ASSISTANT`; tail lain tetap None.
pub fn detect_client_last_role(body: &Value) -> Option<String> {
    if let Some(messages) = body.get("messages").and_then(|m| m.as_array()) {
        return messages
            .last()
            .and_then(|m| m.get("role"))
            .and_then(|r| r.as_str())
            .map(|s| s.to_string());
    }
    let items = if body.get("contents").is_some_and(|v| v.is_array()) {
        body.get("contents").and_then(|v| v.as_array())
    } else if body.get("input").is_some_and(|v| v.is_array()) {
        body.get("input").and_then(|v| v.as_array())
    } else {
        None
    };
    let items = items?;
    let role = items
        .last()
        .and_then(|m| m.get("role"))
        .and_then(|r| r.as_str());
    match role {
        Some(ROLE::ASSISTANT) | Some(GEMINI_ROLE::MODEL) => Some(ROLE::ASSISTANT.to_string()),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// translateRequest
// ---------------------------------------------------------------------------

/// Parameter opsional `translateRequest` asal selain lima pertama
/// (source, target, model, body, stream). Urutan field mengikuti urutan
/// parameter asal: credentials, provider, reqLogger, stripList, connectionId, clientTool.
#[derive(Clone, Default)]
pub struct TranslateRequestParams {
    /// `credentials` asal (object dengan accessToken/apiKey/rawHeaders; di Rust `Value` opsional).
    pub credentials: Option<Value>,
    /// `provider` asal (id provider, mis. "claude").
    pub provider: Option<String>,
    /// `reqLogger` asal — di Rust berupa closure opsional yang dipanggil
    /// dengan body perantara OpenAI (asal: `reqLogger?.logOpenAIRequest?.(result)`).
    pub req_logger: Option<Arc<dyn Fn(&Value) + Send + Sync>>,
    /// `stripList` asal — content types yang di-strip (mis. ["image"]).
    pub strip_list: Vec<String>,
    /// `connectionId` asal.
    pub connection_id: Option<String>,
    /// `clientTool` asal (diteruskan apa adanya; tidak dipakai pipeline slice ini).
    pub client_tool: Option<Value>,
    /// Sesuai `prepareClaudeRequest` asal: caps/quirks/session untuk target claude.
    /// None = default JS (caps undefined, sessionId dari resolveSessionId stub).
    pub prepare_claude: Option<PrepareClaudeParams>,
}

/// `translateRequest(sourceFormat, targetFormat, model, body, stream, …)` —
/// Translate request: source -> openai -> target.
pub fn translate_request(
    source_format: &str,
    target_format: &str,
    model: &str,
    body: &Value,
    stream: bool,
    params: &TranslateRequestParams,
) -> Value {
    ensure_initialized();
    let mut result = body.clone();
    // Role the client actually ended on, before any translator drops an emptied turn.
    let client_last_role = detect_client_last_role(body);

    // Strip explicit content types (opt-in via strip[] in PROVIDER_MODELS entry)
    let strip_refs: Vec<&str> = params.strip_list.iter().map(|s| s.as_str()).collect();
    strip_content_types(&mut result, &strip_refs);

    // Normalize thinking config while preserving user and tool-result turns.
    crate::open_sse_services_provider::normalize_thinking_config(&mut result);

    // Always ensure tool_calls have id (some providers require it)
    ensure_tool_call_ids(&mut result);

    // Kiro performs stricter source-aware reconciliation after session replay.
    // The generic helper inserts OpenAI `role: tool` messages, which a direct
    // Claude→Kiro translator cannot consume and which cannot repair partial
    // parallel tool results.
    if target_format != FORMATS::KIRO {
        fix_missing_tool_responses(&mut result);
    }

    // Capture thinking intent from the original (pre-translation) body, before any
    // format conversion strips/renames the fields. Applied after translation.
    let thinking_intent = capture_thinking(&result);

    // Capture session id from the original body (envelope still intact, e.g. antigravity request.sessionId)
    // JS: captureSessionId(result, credentials, connectionId, targetFormat);
    // credentials diteruskan immutable di Rust — tulis `_clientSessionId` ke
    // salinan lokal untuk translator hilir (gemini-cli/antigravity envelope).
    let client_session_id = crate::open_sse_utils_session_manager::capture_session_id(
        Some(&result),
        params.credentials.as_ref(),
        params.connection_id.as_deref(),
        target_format,
    );
    let mut credentials_with_session: Option<Value> = params.credentials.clone();
    if let Some(creds) = credentials_with_session.as_mut() {
        if let Some(obj) = creds.as_object_mut() {
            obj.insert(
                "_clientSessionId".to_string(),
                Value::String(client_session_id.clone()),
            );
        }
    }
    let credentials_ref: Option<&Value> = credentials_with_session.as_ref();

    let translation_options = TranslationOptions {
        preserve_cache_control: target_format == FORMATS::OPENAI
            && provider_preserve_cache_control(params.provider.as_deref()),
    };

    // If same format, skip translation steps
    if source_format != target_format {
        // Direct route: if a translator is registered for this exact source:target
        // pair, use it instead of pivoting through OpenAI. This is lossless for
        // pairs like claude:kiro (avoids the claude->openai->kiro double-hop).
        let direct_fn = get_request_fn(source_format, target_format);
        if let Some(direct_fn) = direct_fn {
            result = direct_fn(
                model,
                &result,
                stream,
                credentials_ref,
                &translation_options,
            );
        } else {
            // Step 1: source -> openai (if source is not openai)
            if source_format != FORMATS::OPENAI {
                if let Some(to_openai) = get_request_fn(source_format, FORMATS::OPENAI) {
                    result = to_openai(
                        model,
                        &result,
                        stream,
                        credentials_ref,
                        &translation_options,
                    );
                    // Log OpenAI intermediate format
                    if let Some(logger) = &params.req_logger {
                        logger(&result);
                    }
                }
            }

            // Step 2: openai -> target (if target is not openai)
            if target_format != FORMATS::OPENAI {
                if let Some(from_openai) = get_request_fn(FORMATS::OPENAI, target_format) {
                    let empty_options = TranslationOptions::default();
                    result = from_openai(
                        model,
                        &result,
                        stream,
                        credentials_ref,
                        &empty_options,
                    );
                }
            }
        }
    }

    // Normalize thinking to the target provider-native format (config-driven, capability-aware).
    // Kiro's GenerateAssistantResponse request does not accept the generic top-level
    // `thinking` field; its translators map thinking intent to KAS-compatible
    // systemPrompt/additionalModelRequestFields instead.
    let kiro_thinking_mapped_by_translator = target_format == FORMATS::KIRO
        && (source_format == FORMATS::OPENAI || source_format == FORMATS::CLAUDE);
    if !kiro_thinking_mapped_by_translator {
        apply_thinking(
            target_format,
            model,
            &mut result,
            params.provider.as_deref(),
            thinking_intent.as_ref(),
        );
    }

    // Always normalize to clean OpenAI format when target is OpenAI
    // This handles hybrid requests (e.g., OpenAI messages + Claude tools)
    if target_format == FORMATS::OPENAI {
        let opts = FilterOptions {
            preserve_cache_control: translation_options.preserve_cache_control,
        };
        filter_to_openai_format(&mut result, &opts);
    }

    // Final step: prepare request for Claude format endpoints
    if target_format == FORMATS::CLAUDE {
        let api_key = credentials_api_key(params.credentials.as_ref());
        let raw_headers = params
            .credentials
            .as_ref()
            .and_then(|c| c.get("rawHeaders"))
            .cloned();
        let prepare = params.prepare_claude.clone().unwrap_or_default();
        let mut prepare = prepare;
        if prepare.session_id.is_none() {
            prepare.session_id = Some(client_session_id.clone());
        }
        prepare_claude_request(
            &mut result,
            params.provider.as_deref(),
            api_key.as_deref(),
            params.connection_id.as_deref(),
            raw_headers.as_ref(),
            prepare.session_id.as_deref(),
            &prepare,
        );
        if result.get("messages").is_some_and(|m| m.is_array()) {
            let mut messages = result
                .get("messages")
                .and_then(|m| m.as_array())
                .cloned()
                .unwrap_or_default();
            ensure_trailing_user_turn(&mut messages, client_last_role.as_deref());
            if let Value::Object(o) = &mut result {
                o.insert("messages".to_string(), Value::Array(messages));
            }
        }
    }

    // Claude cloaking: rename client tools with CLAUDE_TOOL_SUFFIX (anti-ban)
    // quirk: only providers flagged cloakToolsOnOAuth, and only with an OAuth token.
    // JS: cloakClaudeTools(result) returns {body, toolNameMap}; map non-empty
    // ditulis ke `_toolNameMap` (chatCore membacanya ke state response untuk
    // decloak/restore — lihat translate_response).
    if provider_cloak_tools_on_oauth(params.provider.as_deref()) {
        let api_key = credentials_api_key(params.credentials.as_ref());
        if api_key.as_deref().is_some_and(|k| k.contains("sk-ant-oat")) {
            let (cloaked_body, tool_name_map) =
                crate::open_sse_utils_claude_cloaking::cloak_claude_tools(&result);
            result = cloaked_body;
            if let Some(map) = tool_name_map {
                if !map.is_empty() {
                    let obj_map: serde_json::Map<String, Value> = map
                        .into_iter()
                        .map(|(k, v)| (k, Value::String(v)))
                        .collect();
                    if let Some(obj) = result.as_object_mut() {
                        obj.insert("_toolNameMap".to_string(), Value::Object(obj_map));
                    }
                }
            }
        }
    }

    // Antigravity cloaking disabled
    // if (provider === FORMATS.ANTIGRAVITY && body.userAgent !== FORMATS.ANTIGRAVITY) {
    //   const { cloakedBody, toolNameMap } = AntigravityExecutor.cloakTools(result);
    //   result = cloakedBody;
    //   if (toolNameMap?.size > 0) {
    //     result._toolNameMap = toolNameMap;
    //   }
    // }
    // ponytail: blok di atas nonaktif di asal (komentar) dan
    // `AntigravityExecutor` (`executors/antigravity.js`) masih stub Fase 0 —
    // dipertahankan sebagai komentar 1:1, tidak dijalankan.

    result
}

fn credentials_api_key(credentials: Option<&Value>) -> Option<String> {
    let credentials = credentials?;
    credentials
        .get("accessToken")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| credentials.get("apiKey").and_then(|v| v.as_str()).map(|s| s.to_string()))
}

// ---------------------------------------------------------------------------
// translateResponse + state
// ---------------------------------------------------------------------------

/// Parameter opsional `translateResponse` asal: hanya `state` (object bebas di JS).
/// Di Rust state bertipe [`TranslatorState`]; field tambahan translator pair
/// (mis. `toolCallIndex`, `functionIndex`) disimpan di `extra`.
#[derive(Debug, Clone, Default)]
pub struct TranslateResponseParams {}

/// State streaming asal (`initState`) — field JS dipetakan ke field Rust
/// snake_case; field khusus `openai-responses` hanya terisi bila
/// `source_format == "openai-responses"` (dan None/default bila tidak).
#[derive(Debug, Clone)]
pub struct TranslatorState {
    // --- base (semua format) ---
    /// `messageId` (state.messageId, null awal)
    pub message_id: Option<String>,
    /// `model`
    pub model: Option<String>,
    /// `textBlockStarted`
    pub text_block_started: bool,
    /// `thinkingBlockStarted`
    pub thinking_block_started: bool,
    /// `inThinkingBlock`
    pub in_thinking_block: bool,
    /// `currentBlockIndex`
    pub current_block_index: Option<i64>,
    /// `toolCalls` (Map index -> info tool call)
    pub tool_calls: HashMap<i64, Value>,
    /// `streamToolCallIds` — Tool-call ids already emitted to the client, keyed
    /// by tool-call index. A fragment that opens a NEW index without an id
    /// breaks strict OpenAI-compatible clients (#4992).
    pub stream_tool_call_ids: HashMap<i64, String>,
    /// `finishReason`
    pub finish_reason: Option<String>,
    /// `finishReasonSent`
    pub finish_reason_sent: bool,
    /// `usage`
    pub usage: Option<Value>,
    /// `contentBlockIndex` (awal -1)
    pub content_block_index: i64,
    /// `toolNameMap` — ditulis translate_request cloaking (`_toolNameMap` pada
    /// body hasil translate_request; chatCore memindahkannya ke state ini).
    /// Dipakai translate_response untuk restore/decloak.
    pub tool_name_map: HashMap<String, String>,
    /// Field state tambahan dari translator pair (mis. `toolCallIndex`,
    /// `functionIndex`, `geminiToolCallCount`, `sessionId`) yang tidak masuk
    /// base asal — disimpan sebagai Value agar pair lain tidak perlu mengubah
    /// struct ini. Akses via `extra_get`/`extra_set`.
    pub extra: HashMap<String, Value>,

    // --- khusus openai-responses (hanya bila sourceFormat === "openai-responses") ---
    /// `seq` (hanya responses)
    pub seq: Option<i64>,
    /// `responseId` (hanya responses) — `resp_<Date.now()>` saat init.
    pub response_id: Option<String>,
    /// `created` (hanya responses) — detik unix saat init.
    pub created: Option<i64>,
    /// `started` (hanya responses)
    pub started: Option<bool>,
    /// `msgTextBuf` (hanya responses, object per message id)
    pub msg_text_buf: Option<HashMap<String, Value>>,
    /// `msgItemAdded` (hanya responses)
    pub msg_item_added: Option<HashMap<String, Value>>,
    /// `msgContentAdded` (hanya responses)
    pub msg_content_added: Option<HashMap<String, Value>>,
    /// `msgItemDone` (hanya responses)
    pub msg_item_done: Option<HashMap<String, Value>>,
    /// `reasoningId` (hanya responses)
    pub reasoning_id: Option<String>,
    /// `reasoningIndex` (hanya responses, awal -1)
    pub reasoning_index: Option<i64>,
    /// `reasoningBuf` (hanya responses)
    pub reasoning_buf: Option<String>,
    /// `reasoningPartAdded` (hanya responses)
    pub reasoning_part_added: Option<bool>,
    /// `reasoningDone` (hanya responses)
    pub reasoning_done: Option<bool>,
    /// `inThinking` (hanya responses)
    pub in_thinking: Option<bool>,
    /// `funcArgsBuf` (hanya responses)
    pub func_args_buf: Option<HashMap<String, Value>>,
    /// `funcNames` (hanya responses)
    pub func_names: Option<HashMap<String, Value>>,
    /// `funcCallIds` (hanya responses)
    pub func_call_ids: Option<HashMap<String, Value>>,
    /// `funcItemAdded` (hanya responses)
    pub func_item_added: Option<HashMap<String, Value>>,
    /// `funcArgsDone` (hanya responses)
    pub func_args_done: Option<HashMap<String, Value>>,
    /// `funcItemDone` (hanya responses)
    pub func_item_done: Option<HashMap<String, Value>>,
    /// `customToolNames` (hanya responses, Set)
    pub custom_tool_names: Option<Vec<String>>,
    /// `responsesUsage` (hanya responses) — Chat Completions usage for
    /// response.completed. Not state.usage.
    pub responses_usage: Option<Value>,
    /// `completionPending` (hanya responses) — finish_reason arrived before usage.
    pub completion_pending: Option<bool>,
    /// `completedSent` (hanya responses)
    pub completed_sent: Option<bool>,
}

impl TranslatorState {
    /// Baca field ekstra (mis. `toolCallIndex`).
    pub fn extra_get(&self, key: &str) -> Option<&Value> {
        self.extra.get(key)
    }
    /// Tulis field ekstra.
    pub fn extra_set(&mut self, key: &str, value: Value) {
        self.extra.insert(key.to_string(), value);
    }
    /// `state.toolNameMap.get(name)` untuk restore/decloak (asal: Map.get).
    pub fn tool_name_map_get(&self, name: &str) -> Option<&str> {
        self.tool_name_map.get(name).map(|s| s.as_str())
    }
}

fn now_unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}
fn now_unix_s() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// `initState(sourceFormat)` — Initialize state for streaming response based on format.
pub fn init_state(source_format: &str) -> TranslatorState {
    // Base state for all formats
    let base = TranslatorState {
        message_id: None,
        model: None,
        text_block_started: false,
        thinking_block_started: false,
        in_thinking_block: false,
        current_block_index: None,
        tool_calls: HashMap::new(),
        stream_tool_call_ids: HashMap::new(),
        finish_reason: None,
        finish_reason_sent: false,
        usage: None,
        content_block_index: -1,
        tool_name_map: HashMap::new(),
        extra: HashMap::new(),
        seq: None,
        response_id: None,
        created: None,
        started: None,
        msg_text_buf: None,
        msg_item_added: None,
        msg_content_added: None,
        msg_item_done: None,
        reasoning_id: None,
        reasoning_index: None,
        reasoning_buf: None,
        reasoning_part_added: None,
        reasoning_done: None,
        in_thinking: None,
        func_args_buf: None,
        func_names: None,
        func_call_ids: None,
        func_item_added: None,
        func_args_done: None,
        func_item_done: None,
        custom_tool_names: None,
        responses_usage: None,
        completion_pending: None,
        completed_sent: None,
    };

    // Add openai-responses specific fields
    if source_format == FORMATS::OPENAI_RESPONSES {
        return TranslatorState {
            seq: Some(0),
            response_id: Some(format!("resp_{}", now_unix_ms())),
            created: Some(now_unix_s()),
            started: Some(false),
            msg_text_buf: Some(HashMap::new()),
            msg_item_added: Some(HashMap::new()),
            msg_content_added: Some(HashMap::new()),
            msg_item_done: Some(HashMap::new()),
            reasoning_id: Some(String::new()),
            reasoning_index: Some(-1),
            reasoning_buf: Some(String::new()),
            reasoning_part_added: Some(false),
            reasoning_done: Some(false),
            in_thinking: Some(false),
            func_args_buf: Some(HashMap::new()),
            func_names: Some(HashMap::new()),
            func_call_ids: Some(HashMap::new()),
            func_item_added: Some(HashMap::new()),
            func_args_done: Some(HashMap::new()),
            func_item_done: Some(HashMap::new()),
            custom_tool_names: Some(Vec::new()),
            responses_usage: None,
            completion_pending: Some(false),
            completed_sent: Some(false),
            ..base
        };
    }

    base
}

/// `needsTranslation(sourceFormat, targetFormat)`
pub fn needs_translation(source_format: &str, target_format: &str) -> bool {
    source_format != target_format
}

/// `restoreToolNames(results, toolNameMap)` lokal-pipeline (index.js asal
/// memanggilnya di semua jalur return translate_response) — kini diteruskan
/// ke helper terport `utils/opencodeFingerprint.rs::restore_tool_names`
/// per elemen (map kosong = passthrough apa adanya, mis. jalur non-cloak).
fn restore_tool_names(results: Vec<Value>, tool_name_map: &HashMap<String, String>) -> Vec<Value> {
    if tool_name_map.is_empty() {
        return results;
    }
    results
        .into_iter()
        .map(|r| crate::open_sse_utils_opencode_fingerprint::restore_tool_names(&r, tool_name_map))
        .collect()
}

/// Jembatan tipe state `HashMap<i64, String>` -> helper streamHelpers
/// `HashMap<Number, String>`: muat state ke map Number, panggil helper,
/// tulis balik index integer. Index non-integer pada chunk tetap diproses
/// helper (seperti Map JS) tapi tidak round-trip ke state integer-typed.
fn ensure_stream_tool_call_ids_state(chunk: &mut Value, state: &mut TranslatorState) {
    let mut seen: HashMap<serde_json::Number, String> = state
        .stream_tool_call_ids
        .iter()
        .map(|(idx, id)| (serde_json::Number::from(*idx), id.clone()))
        .collect();
    crate::open_sse_utils_stream_helpers::ensure_stream_tool_call_ids(chunk, &mut seen);
    for (num, id) in seen {
        if let Some(idx) = num.as_i64() {
            state.stream_tool_call_ids.insert(idx, id);
        }
    }
}

/// `translateResponse(targetFormat, sourceFormat, chunk, state)` —
/// Translate response chunk: target -> openai -> source.
pub fn translate_response(
    target_format: &str,
    source_format: &str,
    chunk: &Value,
    state: &mut TranslatorState,
) -> Vec<Value> {
    ensure_initialized();
    // If same format, return as-is — except the tool name may still be cloaked:
    // translateRequest() suffixes client tools for OAuth-cloaked Claude providers
    // even when no format conversion is needed, so streamed tool_use blocks must
    // be decloaked here or the client sees an unknown ("_ide"-suffixed) tool.
    if source_format == target_format {
        // Same-format (openai→openai) passthrough: the upstream chunk reaches the
        // client as-is. A fragment that opens a new tool-call index without an id
        // aborts strict OpenAI-compatible clients (#4992) — mint/reuse one first.
        let mut working = chunk.clone();
        ensure_stream_tool_call_ids_state(&mut working, state);
        // JS: restoreToolNames(decloakStreamChunk(chunk, state.toolNameMap),
        // state.toolNameMap) — decloak hanya untuk chunk claude content_block_start.
        let map_ref = if state.tool_name_map.is_empty() {
            None
        } else {
            Some(&state.tool_name_map)
        };
        let decloaked =
            crate::open_sse_utils_claude_cloaking::decloak_stream_chunk(&working, map_ref);
        return restore_tool_names(vec![decloaked], &state.tool_name_map);
    }

    let mut results: Vec<Value> = vec![chunk.clone()];
    let mut openai_results: Option<Vec<Value>> = None; // Store OpenAI intermediate results

    // Direct route: if a response translator is registered for this exact
    // target:source pair, use it instead of pivoting through OpenAI. Mirrors the
    // request-side direct route (e.g. kiro:claude — KiroExecutor already emits
    // OpenAI-shaped chunks, so this converts them straight to Claude SSE).
    if let Some(direct_fn) = get_response_fn(target_format, source_format) {
        let converted = direct_fn(chunk, state);
        let direct_results = converted.unwrap_or_default();
        return restore_tool_names(direct_results, &state.tool_name_map);
    }

    // Step 1: target -> openai (if target is not openai)
    if target_format != FORMATS::OPENAI {
        if let Some(to_openai) = get_response_fn(target_format, FORMATS::OPENAI) {
            results = Vec::new();
            if let Some(converted) = to_openai(chunk, state) {
                results = converted;
                openai_results = Some(results.clone()); // Store OpenAI intermediate
            }
        }
    }

    // Step 2: openai -> source (if source is not openai)
    if source_format != FORMATS::OPENAI {
        if let Some(from_openai) = get_response_fn(FORMATS::OPENAI, source_format) {
            let mut final_results: Vec<Value> = Vec::new();
            for r in &results {
                if let Some(converted) = from_openai(r, state) {
                    final_results.extend(converted);
                }
            }
            results = final_results;
        }
    }

    results = restore_tool_names(results, &state.tool_name_map);

    // Attach OpenAI intermediate results for logging
    // JS asal: `results._openaiIntermediate = openaiResults` (property pada Array).
    // Di Rust Vec tidak punya property bebas — intermediate disimpan di
    // state.extra["_openaiIntermediate"] mengikuti kontrak yang sama
    // (hanya bila kedua format bukan openai dan intermediate ada).
    if let Some(intermediate) = openai_results {
        if source_format != FORMATS::OPENAI && target_format != FORMATS::OPENAI {
            state.extra_set("_openaiIntermediate", Value::Array(intermediate));
        }
    }

    results
}

// ---------------------------------------------------------------------------
// Subtree modul yang diisi slice ini
// ---------------------------------------------------------------------------

#[path = "request/mod.rs"]
pub mod request;
#[path = "response/mod.rs"]
pub mod response;

// ponytail (koordinator): helper tool-call web-cookie (bukan translator
// pair, tanpa registri) — `utils/tagBlocks.rs` dideklarasikan SATU kali
// lokal di sini agar `webTools.rs` bisa import via
// `crate::open_sse_translator::open_sse_utils_tag_blocks`; hoist ke
// deklarasi crate root (`open_sse_utils_tag_blocks`) di `src/main.rs`
// bila pemakai lain muncul.
#[path = "../utils/tagBlocks.rs"]
pub mod open_sse_utils_tag_blocks;

#[path = "webTools.rs"]
pub mod web_tools;

#[path = "deepseekWebTools.rs"]
pub mod deepseek_web_tools;
#[path = "deepseekWebToolBinding.rs"]
pub mod deepseek_web_tool_binding;

#[cfg(test)]
#[path = "behavioural_tests.rs"]
mod behavioural_tests;

#[cfg(test)]
mod pipeline_tests {
    use super::*;

    fn last_str<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
        v.get(key).and_then(|x| x.as_str())
    }

    #[test]
    fn translate_response_same_format_ensures_tool_call_ids() {
        init_translators();
        let mut state = init_state(FORMATS::OPENAI);
        let chunk = json!({
            "choices": [{
                "delta": { "tool_calls": [{ "index": 0, "function": {"name": "read", "arguments": "{}"} }] }
            }]
        });
        let out = translate_response(FORMATS::OPENAI, FORMATS::OPENAI, &chunk, &mut state);
        assert_eq!(out.len(), 1);
        let tc = &out[0]["choices"][0]["delta"]["tool_calls"][0];
        let id = tc.get("id").and_then(|v| v.as_str()).expect("minted id");
        assert!(!id.is_empty(), "ensureStreamToolCallIds must mint an id");

        // Second fragment same index without id reuses the minted id.
        let out2 = translate_response(FORMATS::OPENAI, FORMATS::OPENAI, &chunk, &mut state);
        let id2 = out2[0]["choices"][0]["delta"]["tool_calls"][0]
            .get("id")
            .and_then(|v| v.as_str())
            .expect("reused id");
        assert_eq!(id, id2);
    }

    #[test]
    fn translate_request_applies_thinking_intent_to_openai() {
        init_translators();
        let body = json!({
            "messages": [{ "role": "user", "content": "hi" }],
            "reasoning_effort": "high",
            "thinking": {"type": "enabled"}
        });
        // normalizeThinkingConfig keeps thinking (last role user); capture
        // reads effort=high; applyThinking rewrites to reasoning_effort.
        let params = TranslateRequestParams {
            provider: Some("openai".to_string()),
            ..TranslateRequestParams::default()
        };
        let result = translate_request(
            FORMATS::OPENAI,
            FORMATS::OPENAI,
            "gpt-5",
            &body,
            false,
            &params,
        );
        assert_eq!(last_str(&result, "reasoning_effort"), Some("high"));
        assert!(result.get("thinking").is_none());
    }

    #[test]
    fn translate_request_normalizes_thinking_when_last_turn_not_user() {
        init_translators();
        let body = json!({
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "assistant", "content": "ok"}
            ],
            "thinking": {"type": "enabled", "budget_tokens": 4096}
        });
        let params = TranslateRequestParams::default();
        let result = translate_request(
            FORMATS::OPENAI,
            FORMATS::OPENAI,
            "gpt-5",
            &body,
            false,
            &params,
        );
        // normalizeThinkingConfig strips `thinking` (non-user tail) before
        // capture; no intent remains, so no reasoning_effort is applied.
        assert!(result.get("thinking").is_none());
        assert!(result.get("reasoning_effort").is_none());
    }

    #[test]
    fn cloak_roundtrip_via_translate_response_same_format() {
        init_translators();
        // Provider "claude" carries transport.quirks.cloakToolsOnOAuth=true;
        // OAuth token sk-ant-oat is the upstream gate.
        let body = json!({
            "messages": [{
                "role": "user",
                "content": [{ "type": "text", "text": "hi" }]
            }],
            "tools": [{
                "name": "my_custom_tool",
                "description": "d",
                "input_schema": {"type": "object", "properties": {}}
            }]
        });
        let params = TranslateRequestParams {
            credentials: Some(json!({ "accessToken": "sk-ant-oat-test" })),
            provider: Some("claude".to_string()),
            ..TranslateRequestParams::default()
        };
        let result = translate_request(
            FORMATS::CLAUDE,
            FORMATS::CLAUDE,
            "claude-sonnet-4-5",
            &body,
            false,
            &params,
        );
        let tools = result.get("tools").and_then(|t| t.as_array()).expect("tools");
        assert!(
            tools.iter().any(|t| {
                t.get("name").and_then(|v| v.as_str()) == Some("my_custom_tool_ide")
                    || t.get("name").and_then(|v| v.as_str())
                        .map(|n| n.ends_with("_ide"))
                        .unwrap_or(false)
            }),
            "cloakClaudeTools must suffix client tools: {tools:?}"
        );
        let map_obj = result
            .get("_toolNameMap")
            .and_then(|m| m.as_object())
            .expect("_toolNameMap written");
        let suffixed: String = map_obj
            .keys()
            .find(|k| k.ends_with("_ide") && map_obj.get(*k).and_then(|v| v.as_str()) == Some("my_custom_tool"))
            .cloned()
            .expect("suffixed->original entry");

        // Seed state like chatCore does from `_toolNameMap`, then a streamed
        // claude tool_use block carrying the cloaked name must decloak back.
        let mut state = init_state(FORMATS::CLAUDE);
        for (k, v) in map_obj {
            if let Some(s) = v.as_str() {
                let _ = s;
                state.tool_name_map.insert(k.clone(), v.as_str().unwrap_or("").to_string());
            }
        }
        let chunk = json!({
            "type": "content_block_start",
            "index": 0,
            "content_block": {"type": "tool_use", "id": "toolu_1", "name": suffixed, "input": {}}
        });
        let out = translate_response(FORMATS::CLAUDE, FORMATS::CLAUDE, &chunk, &mut state);
        assert_eq!(out.len(), 1);
        let name = out[0]["content_block"]["name"].as_str().expect("name");
        assert_eq!(name, "my_custom_tool");
    }

    #[test]
    fn no_cloak_without_oauth_token() {
        init_translators();
        let body = json!({
            "messages": [{ "role": "user", "content": [{ "type": "text", "text": "hi" }] }],
            "tools": [{
                "name": "my_custom_tool",
                "description": "d",
                "input_schema": {"type": "object", "properties": {}}
            }]
        });
        let params = TranslateRequestParams {
            credentials: Some(json!({ "apiKey": "sk-ant-api03-not-oauth" })),
            provider: Some("claude".to_string()),
            ..TranslateRequestParams::default()
        };
        let result = translate_request(
            FORMATS::CLAUDE,
            FORMATS::CLAUDE,
            "claude-sonnet-4-5",
            &body,
            false,
            &params,
        );
        assert!(result.get("_toolNameMap").is_none());
        let tools = result.get("tools").and_then(|t| t.as_array()).expect("tools");
        assert!(tools.iter().all(|t| {
            t.get("name").and_then(|v| v.as_str()) != Some("my_custom_tool_ide")
        }));
    }
}
