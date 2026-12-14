//! Port dari 9router `open-sse/translator/response/openai-to-antigravity.js`.
//! Translator: OpenAI Chat Completions chunks -> Antigravity (Gemini
//! envelope) chunks.
//! Mapping nama JS->Rust: `openaiToAntigravityResponse` ->
//! `openai_to_antigravity_response`.
//!
//! State: field base memakai [`TranslatorState`]; field pair-spesifik JS
//! disimpan di `extra` dengan nama JS apa adanya — `_toolCallAccum`
//! (object index -> `{id,name,arguments}` sebagai `Value` object),
//! `_responseId`, `_modelVersion`, `_usage` (keputusan koordinator di
//! `index.rs`; lihat `extra_get`/`extra_set`). `state.toolNameMap` JS
//! (`Map`) di Rust sudah bertipe `HashMap<String,String>` pada
//! [`TranslatorState`] — dibaca via `tool_name_map_get`.
//!
//! Registrasi dilakukan eksplisit oleh [`super::super::init_translators`]
//! via [`register_openai_antigravity_response`] (akhir file asal:
//! `register(FORMATS.OPENAI, FORMATS.ANTIGRAVITY, null,
//! openaiToAntigravityResponse)`).
//!
//! Perbedaan yang dipaksa bahasa:
//! - `chunk.choices?.[0]` JS: `choices` bukan array menghasilkan
//!   `undefined` (jalur usage/null); di Rust sama lewat `as_array`.
//! - Urutan iterasi `Object.keys(state._toolCallAccum)` JS adalah urutan
//!   insert; accum disimpan sebagai `Value::Object` dengan
//!   `preserve_order` (serde_json di crate root), sehingga insert pertama
//!   menang dan iterasi mengikuti urutan insert asal. Index JS
//!   (`tc.index ?? 0`) bisa string/number; key objek selalu string di JS
//!   (`"1"`), di Rust dinormalisasi via [`accum_key`] mengikuti koersi
//!   property akses JS untuk angka/string numerik/integral.
//! - `candidate.finishReason` mengikuti urutan key asal (candidate
//!   dibangun `{content}` lalu `finishReason` ditambah setelahnya).

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::open_sse_translator::concerns_reasoning::extract_reasoning_text;
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{GEMINI_FINISH, GEMINI_ROLE, OPENAI_FINISH};
use crate::open_sse_translator::TranslatorState;

/// JS truthiness untuk `Value`: object/array truthy walau kosong; string
/// kosong, angka 0, false, null falsy.
fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn now_unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `String(x)` JS untuk nilai id/model/index (platform number-to-string
/// serde_json identik untuk integer JSON normal).
fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

/// Koersi key index JS (`tc.index ?? 0`): null/absent -> `"0"`; number
/// dan string numerik dinormalisasi ke bentuk kanonik JS (integer),
/// string lain apa adanya.
fn accum_key(index: Option<&Value>) -> String {
    match index {
        None | Some(Value::Null) => "0".to_string(),
        Some(Value::Number(n)) => {
            let f = n.as_f64().unwrap_or(0.0);
            if f.fract() == 0.0 && f.abs() < 9_007_199_254_740_992.0 {
                format!("{}", f as i64)
            } else {
                js_string(&Value::Number(n.clone()))
            }
        }
        Some(v) => {
            let s = js_string(v);
            // JS: object["01"] !== object[1] — hanya string kanonik
            // numerik yang menormalkan; sisanya dipakai apa adanya.
            if let Ok(i) = s.parse::<i64>() {
                if s == i.to_string() {
                    return s;
                }
            }
            s
        }
    }
}

/// Nilai accum untuk index (dibuat `{id:"",name:"",arguments:""}` bila
/// belum ada, mengikuti `if (!state._toolCallAccum[idx])` asal — entri
/// falsy (null/0/"" dari luar) ditimpa baru).
fn get_or_create_accum<'a>(
    accum_obj: &'a mut Map<String, Value>,
    key: &str,
) -> &'a mut Map<String, Value> {
    let needs_new = accum_obj
        .get(key)
        .map(|v| !js_truthy(v) || !v.is_object())
        .unwrap_or(true);
    if needs_new {
        let mut entry = Map::new();
        entry.insert("id".to_string(), Value::from(""));
        entry.insert("name".to_string(), Value::from(""));
        entry.insert("arguments".to_string(), Value::from(""));
        accum_obj.insert(key.to_string(), Value::Object(entry));
    }
    accum_obj
        .get_mut(key)
        .and_then(|v| v.as_object_mut())
        .expect("accum entry inserted as object above")
}

/// `accum.name += tc.function?.name` — hanya string truthy yang ditempel
/// (JS `if (tc.function?.name)`; nilai non-string truthy di-koersi
/// `+=` JS ke string, jalur nyata selalu string).
fn append_str(accum: &mut Map<String, Value>, key: &str, v: Option<&Value>) {
    let Some(v) = v.filter(|v| js_truthy(v)) else {
        return;
    };
    let text = match v {
        Value::String(s) => s.clone(),
        other => js_string(other),
    };
    let cur = accum
        .get(key)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    accum.insert(key.to_string(), Value::from(format!("{cur}{text}")));
}

/// Convert OpenAI SSE chunk to Antigravity SSE format.
/// Real Antigravity format:
///   data: {"response":{"candidates":[{"content":{"role":"model","parts":[...]}, "finishReason":"STOP"}], "usageMetadata":{...}, "modelVersion":"...", "responseId":"..."}}
/// Tool calls: OpenAI sends incremental args across chunks → accumulate and emit ONCE at finish.
pub fn openai_to_antigravity_response(
    chunk: &Value,
    state: &mut TranslatorState,
) -> Option<Vec<Value>> {
    if !js_truthy(chunk) {
        return None;
    }

    let choice: Option<Value> = chunk
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .cloned();
    let Some(choice) = choice else {
        if chunk.get("usage").is_some_and(js_truthy) {
            state.extra_set("_usage", chunk.get("usage").cloned().unwrap());
        }
        return None;
    };

    let empty_obj = Value::Object(Map::new());
    let delta: &Value = match choice.get("delta").filter(|d| js_truthy(d)) {
        Some(d) => d,
        None => &empty_obj,
    };
    let delta_owned = delta.clone();
    let finish_reason: Option<String> = choice
        .get("finish_reason")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let has_finish = finish_reason
        .as_deref()
        .is_some_and(|r| !r.is_empty());

    // Init state
    // `if (!state._toolCallAccum) state._toolCallAccum = {};` — dipertahankan
    // sebagai object `Value` di `extra`; entri non-object dari luar
    // diperlakukan sebagai belum ada (dibuat baru).
    let accum_present = state
        .extra_get("_toolCallAccum")
        .is_some_and(|v| v.is_object());
    if !accum_present {
        state.extra_set("_toolCallAccum", Value::Object(Map::new()));
    }
    if state.extra_get("_responseId").is_none_or(|v| !js_truthy(v)) {
        let rid = chunk
            .get("id")
            .filter(|v| js_truthy(v))
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => js_string(other),
            })
            .unwrap_or_else(|| format!("resp_{}", now_unix_ms()));
        state.extra_set("_responseId", Value::from(rid));
    }
    if state.extra_get("_modelVersion").is_none_or(|v| !js_truthy(v)) {
        let mv = chunk
            .get("model")
            .filter(|v| js_truthy(v))
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => js_string(other),
            })
            .unwrap_or_default();
        state.extra_set("_modelVersion", Value::from(mv));
    }

    let mut parts: Vec<Value> = Vec::new();

    // Thinking/reasoning → thought part (reasoning_content, plus the vendor
    // aliases `reasoning` / `reasoning_details[]` some lanes — OpenCode Free's
    // MiMo route — stream instead; same extraction the Claude/Responses
    // translators use, so an alias-only chunk is not dropped as empty)
    let reasoning_text = extract_reasoning_text(&delta_owned);
    if !reasoning_text.is_empty() {
        parts.push(json!({"thought": true, "text": reasoning_text}));
    }

    // Text content (`if (delta.content)` — array content truthy ditulis
    // apa adanya mengikuti asal).
    if delta_owned.get("content").is_some_and(js_truthy) {
        parts.push(json!({"text": delta_owned.get("content").unwrap().clone()}));
    }

    // Accumulate tool calls silently (no emit until finish)
    if delta_owned.get("tool_calls").is_some_and(js_truthy) {
        for tc in delta_owned
            .get("tool_calls")
            .and_then(|t| t.as_array())
            .cloned()
            .unwrap_or_default()
        {
            let key = accum_key(tc.get("index"));
            let mut accum_map = state
                .extra_get("_toolCallAccum")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            {
                let accum = get_or_create_accum(&mut accum_map, &key);
                if tc.get("id").is_some_and(js_truthy) {
                    accum.insert("id".to_string(), tc.get("id").cloned().unwrap());
                }
                append_str(
                    accum,
                    "name",
                    tc.get("function").and_then(|f| f.get("name")),
                );
                append_str(
                    accum,
                    "arguments",
                    tc.get("function").and_then(|f| f.get("arguments")),
                );
            }
            state.extra_set("_toolCallAccum", Value::Object(accum_map));
        }
        // Skip emit — wait for finish_reason
        if parts.is_empty() && !has_finish {
            return None;
        }
    }

    // On finish, emit accumulated tool calls as complete functionCall parts
    if has_finish {
        let accum_map = state
            .extra_get("_toolCallAccum")
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        for accum in accum_map.values() {
            let args_raw = accum
                .get("arguments")
                .and_then(|a| a.as_str())
                .unwrap_or("");
            let mut args = Map::new();
            if !args_raw.is_empty() {
                if let Ok(Value::Object(parsed)) = serde_json::from_str::<Value>(args_raw) {
                    args = parsed;
                }
            }
            let accum_name = accum
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or("")
                .to_string();
            // Restore original tool name if it was prefixed during cloaking
            // (`state.toolNameMap?.get(accum.name) || accum.name`).
            let original_name = state
                .tool_name_map_get(&accum_name)
                .filter(|m| !m.is_empty())
                .map(|s| s.to_string())
                .unwrap_or(accum_name);
            parts.push(json!({"functionCall": {"name": original_name, "args": Value::Object(args)}}));
        }
    }

    // Skip empty non-finish chunks
    if parts.is_empty() && !has_finish {
        return None;
    }

    // Ensure at least empty text part on finish with no content
    if parts.is_empty() && has_finish {
        parts.push(json!({"text": ""}));
    }

    // Build candidate
    let mut candidate = json!({"content": {"role": GEMINI_ROLE::MODEL, "parts": parts}});

    // Finish reason mapping
    if let Some(reason) = finish_reason.as_deref().filter(|r| !r.is_empty()) {
        let mapped = match reason {
            OPENAI_FINISH::STOP => GEMINI_FINISH::STOP,
            OPENAI_FINISH::LENGTH => GEMINI_FINISH::MAX_TOKENS,
            OPENAI_FINISH::TOOL_CALLS => GEMINI_FINISH::STOP,
            OPENAI_FINISH::CONTENT_FILTER => GEMINI_FINISH::SAFETY,
            _ => GEMINI_FINISH::STOP,
        };
        if let Value::Object(obj) = &mut candidate {
            obj.insert("finishReason".to_string(), Value::from(mapped));
        }
    }

    // Build response
    let mut response = Map::new();
    response.insert("candidates".to_string(), json!([candidate]));
    response.insert(
        "modelVersion".to_string(),
        state
            .extra_get("_modelVersion")
            .cloned()
            .unwrap_or(Value::Null),
    );
    response.insert(
        "responseId".to_string(),
        state.extra_get("_responseId").cloned().unwrap_or(Value::Null),
    );

    // Usage metadata
    let usage: Option<Value> = chunk
        .get("usage")
        .filter(|u| js_truthy(u))
        .cloned()
        .or_else(|| state.extra_get("_usage").cloned());
    if let Some(usage) = usage {
        let num = |key: &str| -> Value {
            match usage.get(key) {
                Some(Value::Number(n)) => Value::Number(n.clone()),
                _ => Value::from(0),
            }
        };
        let mut usage_meta = Map::new();
        usage_meta.insert("promptTokenCount".to_string(), num("prompt_tokens"));
        usage_meta.insert("candidatesTokenCount".to_string(), num("completion_tokens"));
        usage_meta.insert("totalTokenCount".to_string(), num("total_tokens"));
        if usage
            .get("completion_tokens_details")
            .and_then(|d| d.get("reasoning_tokens"))
            .is_some_and(js_truthy)
        {
            usage_meta.insert(
                "thoughtsTokenCount".to_string(),
                usage
                    .get("completion_tokens_details")
                    .and_then(|d| d.get("reasoning_tokens"))
                    .cloned()
                    .unwrap(),
            );
        }
        if usage
            .get("prompt_tokens_details")
            .and_then(|d| d.get("cached_tokens"))
            .is_some_and(js_truthy)
        {
            usage_meta.insert(
                "cachedContentTokenCount".to_string(),
                usage
                    .get("prompt_tokens_details")
                    .and_then(|d| d.get("cached_tokens"))
                    .cloned()
                    .unwrap(),
            );
        }
        response.insert("usageMetadata".to_string(), Value::Object(usage_meta));
    }

    Some(vec![json!({"response": Value::Object(response)})])
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.OPENAI, FORMATS.ANTIGRAVITY, null, openaiToAntigravityResponse)`.
pub fn register_openai_antigravity_response() {
    crate::open_sse_translator::register_response(
        FORMATS::OPENAI,
        FORMATS::ANTIGRAVITY,
        openai_to_antigravity_response,
    );
}
