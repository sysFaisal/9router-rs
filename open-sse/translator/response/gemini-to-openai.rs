//! Port dari 9router `open-sse/translator/response/gemini-to-openai.js`.
//! Convert Gemini response chunk to OpenAI format.
//! Mapping nama JS->Rust: `geminiToOpenAIResponse` -> `gemini_to_open_ai_response`,
//! `chunkMeta` -> `chunk_meta`, `emitFunctionCall` -> `emit_function_call`.
//!
//! State: field base memakai [`TranslatorState`]; field pair-spesifik
//! (`functionIndex`, `pendingThoughtSignature`, `geminiToolCallCount`,
//! `sessionId`) disimpan di `extra` dengan nama JS apa adanya (keputusan
//! koordinator; lihat `extra_get`/`extra_set`).
//!
//! ponytail: `storeGeminiThoughtSignature` dari
//! `../../services/thoughtSignatureStore.js` BELUM terport utuh (file
//! `open-sse/services/thoughtSignatureStore.rs` masih stub Fase 0 dan di
//! luar scope slice ini). Di file ini diimplementasikan lokal minimal
//! ([`store_gemini_thought_signature_local`]): in-memory map per proses
//! saja (HashMap statis + Mutex), 1 jam TTL mengikuti `MEMORY_TTL_MS` asal,
//! cap 2000 entri dengan prune tertua mengikuti `MAX_SIGNATURES` asal.
//! Batasnya (kontrak asal lebih dari sekadar store/get dalam memori):
//! - Tanpa persistence SQLite (`makeKv` scope `gemini_thought_signatures`,
//!   TTL 7 hari, prune berkala tiap 100 store) — signature hilang saat
//!   proses restart dan tidak terlihat lintas proses.
//! - Tanpa `signatureFamily`/`isCompatible` (filter keluarga model
//!   claude/gemini: signature Claude yang direplay ke Gemini ditolak 400
//!   di asal) dan tanpa get (`getGeminiThoughtSignature`/
//!   `getGeminiThoughtSignatureSync` tidak dipakai file ini, tapi dipakai
//!   translator lain).
//! Upgrade path: port `open-sse/services/thoughtSignatureStore.rs` utuh
//! (RAM + SQLite kv + family) lalu ganti pemanggilan lokal di file ini.

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::open_sse_translator::concerns_chunk::build_chunk;
use crate::open_sse_translator::concerns_finish_reason::to_open_ai_finish;
use crate::open_sse_translator::concerns_image::encode_data_uri;
use crate::open_sse_translator::concerns_reasoning::reasoning_delta;
use crate::open_sse_translator::concerns_usage::to_open_ai_usage;
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{
    DEFAULT_IMAGE_MIME, OPENAI_BLOCK, OPENAI_FINISH, ROLE,
};
use crate::open_sse_translator::TranslatorState;

fn now_unix_s() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn now_unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// JS truthiness untuk `Value`: object/array truthy walau kosong; string
/// kosong, 0, false, null falsy.
fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

// ---------------------------------------------------------------------------
// ponytail: storeGeminiThoughtSignature lokal minimal (lihat header file).
// Kontrak asal (`services/thoughtSignatureStore.js:86`):
// `storeGeminiThoughtSignature(toolCallId, signature, sessionId = null,
// model = null)` — no-op bila toolCallId/signature bukan string non-kosong;
// menulis key `${sessionId}:${toolCallId}` (bila sessionId string) DAN
// `toolCallId` polos ke RAM map (+ SQLite async di asal) dengan
// `expiresAt = now + MEMORY_TTL_MS` (1 jam); prune expired + cap
// `MAX_SIGNATURES` (2000, buang tertua) sebelum tulis.
// ---------------------------------------------------------------------------

/// `MAX_SIGNATURES` lokal (`services/thoughtSignatureStore.js` asal).
const LOCAL_MAX_SIGNATURES: usize = 2000;
/// `MEMORY_TTL_MS` lokal (`services/thoughtSignatureStore.js` asal): 1 jam.
const LOCAL_MEMORY_TTL_MS: u128 = 1000 * 60 * 60;

static LOCAL_THOUGHT_SIGNATURES: Mutex<Option<std::collections::HashMap<String, (String, u128)>>> =
    Mutex::new(None);

/// Versi lokal minimal `storeGeminiThoughtSignature` (RAM saja; lihat header).
/// Urutan operasi mengikuti asal: validasi string -> prune -> tulis kedua key.
pub fn store_gemini_thought_signature_local(
    tool_call_id: &str,
    signature: &str,
    session_id: Option<&str>,
    _model: Option<&str>,
) {
    if tool_call_id.is_empty() || signature.is_empty() {
        return;
    }
    let now = now_unix_ms();
    let mut guard = LOCAL_THOUGHT_SIGNATURES
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(std::collections::HashMap::new);
    // pruneMemoryExpired asal: buang expired, lalu tertua sampai <= cap.
    map.retain(|_, (_, expires_at)| *expires_at > now);
    while map.len() > LOCAL_MAX_SIGNATURES {
        let oldest = map
            .iter()
            .min_by_key(|(_, (_, exp))| *exp)
            .map(|(k, _)| k.clone());
        match oldest {
            Some(k) => {
                map.remove(&k);
            }
            None => break,
        }
    }
    let expires_at = now + LOCAL_MEMORY_TTL_MS;
    if let Some(session) = session_id.filter(|s| !s.is_empty()) {
        map.insert(
            format!("{session}:{tool_call_id}"),
            (signature.to_string(), expires_at),
        );
    }
    map.insert(
        tool_call_id.to_string(),
        (signature.to_string(), expires_at),
    );
}

/// `chunkMeta(state)` — `{ id: \`chatcmpl-${state.messageId}\`, created: …,
///  model: state.model }`. `created` di-refresh per chunk (asal: Date.now()
/// per panggilan). `model` yang belum ter-set menjadi `Value::Null`
/// (JS: undefined — hilang saat JSON.stringify; dibuang seperti pola
/// `create_chunk` di claude-to-openai.rs).
fn chunk_meta(state: &TranslatorState) -> (Value, Value, Value) {
    let id = Value::String(format!(
        "chatcmpl-{}",
        state.message_id.as_deref().unwrap_or("null")
    ));
    let created = Value::from(now_unix_s());
    let model = state
        .model
        .as_ref()
        .map(|m| Value::String(m.clone()))
        .unwrap_or(Value::Null);
    (id, created, model)
}

/// `buildChunk(chunkMeta(state), delta, finishReason)` dengan pembuangan key
/// `model` bila state.model belum ter-set (JS undefined -> hilang).
fn make_chunk(
    state: &TranslatorState,
    delta: Value,
    finish_reason: Option<&Value>,
) -> Value {
    let (id, created, model) = chunk_meta(state);
    let mut chunk = build_chunk(&id, &created, &model, delta, finish_reason);
    if state.model.is_none() {
        if let Value::Object(obj) = &mut chunk {
            obj.remove("model");
        }
    }
    chunk
}

/// Baca integer JS dari `extra` (`state.functionIndex++`/`state.geminiToolCallCount`).
fn extra_int(state: &TranslatorState, key: &str) -> i64 {
    state
        .extra_get(key)
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
        .unwrap_or(0)
}

/// `emitFunctionCall(functionCall, state, signature = null)` asal.
fn emit_function_call(
    function_call: &Value,
    state: &mut TranslatorState,
    signature: Option<&str>,
) -> Value {
    let raw_name = function_call.get("name").cloned();
    // Restore original tool name from mapping (AG cloaking):
    // `state.toolNameMap?.get(rawName) || rawName`.
    let fc_name: Value = match raw_name.as_ref().and_then(|v| v.as_str()) {
        Some(name) => state
            .tool_name_map_get(name)
            .filter(|mapped| !mapped.is_empty())
            .map(Value::from)
            .unwrap_or_else(|| raw_name.clone().unwrap()),
        None => raw_name.unwrap_or(Value::Null),
    };
    let fc_args = function_call
        .get("args")
        .filter(|v| js_truthy(v))
        .cloned()
        .unwrap_or_else(|| Value::Object(Map::new()));
    let tool_call_index = extra_int(state, "functionIndex");
    state.extra_set("functionIndex", json!(tool_call_index + 1));
    // `functionCall.id || \`${fcName}-${Date.now()}-${toolCallIndex}\``
    let call_id: Value = match function_call.get("id").filter(|v| js_truthy(v)) {
        Some(v) => v.clone(),
        None => {
            let name_str = fc_name.as_str().unwrap_or("");
            Value::from(format!("{name_str}-{}-{tool_call_index}", now_unix_ms()))
        }
    };
    if let Some(sig) = signature.filter(|s| !s.is_empty()) {
        let call_id_str = call_id.as_str().unwrap_or("");
        let session_id = state
            .extra_get("sessionId")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let model = state.model.clone();
        store_gemini_thought_signature_local(
            call_id_str,
            sig,
            session_id.as_deref(),
            model.as_deref(),
        );
    }
    let mut function = Map::new();
    function.insert("name".to_string(), fc_name);
    function.insert(
        "arguments".to_string(),
        Value::from(
            serde_json::to_string(&fc_args).unwrap_or_else(|_| "{}".to_string()),
        ),
    );
    let mut tool_call = Map::new();
    tool_call.insert("id".to_string(), call_id);
    tool_call.insert("index".to_string(), json!(tool_call_index));
    tool_call.insert("type".to_string(), Value::from(OPENAI_BLOCK::FUNCTION));
    tool_call.insert("function".to_string(), Value::Object(function));
    // Keep Gemini bookkeeping separate from the shared translator state.toolCalls map.
    let gemini_count = extra_int(state, "geminiToolCallCount");
    state.extra_set("geminiToolCallCount", json!(gemini_count + 1));
    make_chunk(state, json!({"tool_calls": [Value::Object(tool_call)]}), None)
}

/// Convert Gemini response chunk to OpenAI format (`geminiToOpenAIResponse` asal).
pub fn gemini_to_open_ai_response(
    chunk: &Value,
    state: &mut TranslatorState,
) -> Option<Vec<Value>> {
    if chunk.is_null() {
        return None;
    }

    // Handle Antigravity wrapper: `const response = chunk.response || chunk`.
    let response_owned;
    let response: &Value = match chunk.get("response").filter(|v| js_truthy(v)) {
        Some(r) => r,
        None => {
            response_owned = chunk.clone();
            &response_owned
        }
    };
    if !js_truthy(response)
        || response
            .get("candidates")
            .and_then(|c| c.as_array())
            .and_then(|a| a.first())
            .is_none()
    {
        return None;
    }

    let mut results: Vec<Value> = Vec::new();
    let candidate = response
        .get("candidates")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .cloned()
        .unwrap_or(Value::Null);
    let content = candidate.get("content").cloned();

    // Initialize state: `if (!state.messageId)`.
    if state.message_id.is_none() {
        let response_id = response
            .get("responseId")
            .filter(|v| js_truthy(v))
            .cloned();
        state.message_id = Some(match response_id {
            Some(v) => match v.as_str() {
                Some(s) => s.to_string(),
                None => v.to_string(),
            },
            None => format!("msg_{}", now_unix_ms()),
        });
        state.model = Some(
            response
                .get("modelVersion")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .or_else(|| state.model.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "gemini".to_string()),
        );
        state.extra_set("functionIndex", json!(0));
        state.extra_set("geminiToolCallCount", json!(0));
        results.push(make_chunk(state, json!({"role": ROLE::ASSISTANT}), None));
    }

    // Process parts
    if let Some(parts) = content
        .as_ref()
        .and_then(|c| c.get("parts"))
        .filter(|p| js_truthy(p))
        .and_then(|p| p.as_array().cloned())
    {
        for part in &parts {
            let has_thought_sig: Option<String> = ["thoughtSignature", "thought_signature"]
                .iter()
                .find_map(|key| {
                    part.get(*key)
                        .filter(|v| js_truthy(v) && v.as_str().is_some())
                        .and_then(|v| v.as_str().map(|s| s.to_string()))
                });
            if let Some(sig) = &has_thought_sig {
                if !sig.is_empty() {
                    // `typeof hasThoughtSig === "string"` — string kosong pun
                    // truthy-check JS gagal di atas ("" falsy), jadi di sini
                    // sig selalu non-kosong; tetap diset sesuai asal.
                    state.extra_set(
                        "pendingThoughtSignature",
                        Value::from(sig.clone()),
                    );
                }
            }
            let is_thought = part.get("thought").is_some_and(|v| v == &Value::Bool(true));

            // Handle thought signature (thinking mode)
            if has_thought_sig.is_some() {
                // `part.text !== undefined && part.text !== ""` — text null di
                // JS ("undefined" hanya untuk key hilang) ikut di sini sebagai
                // `!== undefined` true; JSON nyata selalu string.
                let text_val = part.get("text");
                let has_text_content = text_val.is_some_and(|t| {
                    t.as_str().map(|s| !s.is_empty()).unwrap_or(false)
                });
                let has_function_call = part.get("functionCall").is_some_and(js_truthy);

                // Standalone thoughtSignature part (no text, no functionCall):
                // keep pending for next functionCall.
                if !has_text_content && !has_function_call {
                    continue;
                }

                if has_text_content {
                    let text_clone = text_val.cloned().unwrap();
                    let text_str = text_clone.as_str().unwrap_or("").to_string();
                    let delta = if is_thought {
                        reasoning_delta(&text_str, false)
                    } else {
                        json!({"content": text_clone})
                    };
                    results.push(make_chunk(state, delta, None));
                }

                if has_function_call {
                    let fc = part.get("functionCall").cloned().unwrap_or(Value::Null);
                    let sig = has_thought_sig.clone();
                    results.push(emit_function_call(&fc, state, sig.as_deref()));
                    state.extra_set("pendingThoughtSignature", Value::Null);
                }
                continue;
            }

            // Text content. Gemini marks model-internal thinking with `thought: true`.
            if part
                .get("text")
                .is_some_and(|t| t.as_str().map(|s| !s.is_empty()).unwrap_or(false))
            {
                let text_clone = part.get("text").cloned().unwrap();
                let text_str = text_clone.as_str().unwrap_or("").to_string();
                let delta = if is_thought {
                    reasoning_delta(&text_str, false)
                } else {
                    json!({"content": text_clone})
                };
                results.push(make_chunk(state, delta, None));
            }

            // Function call: `state.pendingThoughtSignature || null`.
            if part.get("functionCall").is_some_and(js_truthy) {
                let sig = state
                    .extra_get("pendingThoughtSignature")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string());
                let fc = part.get("functionCall").cloned().unwrap_or(Value::Null);
                results.push(emit_function_call(&fc, state, sig.as_deref()));
                state.extra_set("pendingThoughtSignature", Value::Null);
            }

            // Inline data (images): `part.inlineData || part.inline_data`.
            let inline_data = part
                .get("inlineData")
                .filter(|v| js_truthy(v))
                .or_else(|| part.get("inline_data").filter(|v| js_truthy(v)));
            if let Some(inline) = inline_data.filter(|d| {
                d.get("data").is_some_and(js_truthy)
            }) {
                let mime_type = inline
                    .get("mimeType")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        inline
                            .get("mime_type")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.is_empty())
                    })
                    .unwrap_or(DEFAULT_IMAGE_MIME);
                let data_str = inline
                    .get("data")
                    .and_then(|v| v.as_str())
                    .unwrap_or("undefined");
                let url = encode_data_uri(mime_type, data_str);
                let mut image_url = Map::new();
                image_url.insert("url".to_string(), Value::from(url));
                let mut image_entry = Map::new();
                image_entry.insert(
                    "type".to_string(),
                    Value::from(OPENAI_BLOCK::IMAGE_URL),
                );
                image_entry.insert("image_url".to_string(), Value::Object(image_url));
                results.push(make_chunk(
                    state,
                    json!({"images": [Value::Object(image_entry)]}),
                    None,
                ));
            }
        }
    }

    // Usage metadata - extract before finish reason so we can include it:
    // `response.usageMetadata || chunk.usageMetadata`.
    let usage_meta = response
        .get("usageMetadata")
        .filter(|v| js_truthy(v))
        .or_else(|| chunk.get("usageMetadata").filter(|v| js_truthy(v)));
    if let Some(meta) = usage_meta {
        if let Some(gemini_usage) = to_open_ai_usage(meta, "gemini") {
            state.usage = Some(gemini_usage);
        }
    }

    // Finish reason - include usage in final chunk
    if candidate.get("finishReason").is_some_and(js_truthy) {
        let mut finish_reason = to_open_ai_finish(
            candidate
                .get("finishReason")
                .and_then(|v| v.as_str()),
            "gemini",
        );
        if finish_reason == OPENAI_FINISH::STOP
            && extra_int(state, "geminiToolCallCount") > 0
        {
            finish_reason = OPENAI_FINISH::TOOL_CALLS.to_string();
        }

        let finish_value = Value::from(finish_reason.clone());
        let mut final_chunk = make_chunk(state, json!({}), Some(&finish_value));

        // Include usage in final chunk for downstream translators
        if let Some(usage) = state.usage.clone() {
            if let Value::Object(obj) = &mut final_chunk {
                obj.insert("usage".to_string(), usage);
            }
        }

        results.push(final_chunk);
        state.finish_reason = Some(finish_reason);
    }

    if results.is_empty() {
        None
    } else {
        Some(results)
    }
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.GEMINI, FORMATS.OPENAI, null, geminiToOpenAIResponse)`,
/// `GEMINI_CLI`, `ANTIGRAVITY`, `VERTEX` — semuanya ke OPENAI.
pub fn register_gemini_openai_response() {
    for from in [
        FORMATS::GEMINI,
        FORMATS::GEMINI_CLI,
        FORMATS::ANTIGRAVITY,
        FORMATS::VERTEX,
    ] {
        crate::open_sse_translator::register_response(
            from,
            FORMATS::OPENAI,
            gemini_to_open_ai_response,
        );
    }
}
