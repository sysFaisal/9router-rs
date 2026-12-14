//! Port dari 9router `open-sse/translator/response/commandcode-to-openai.js`.
//! CommandCode -> OpenAI response translator
//!
//! CommandCode upstream emits NDJSON-style AI SDK v5 stream events:
//!   {"type":"start"} {"type":"start-step", ...}
//!   {"type":"reasoning-start","id":"..."} {"type":"reasoning-delta","text":"..."}
//!   {"type":"text-start","id":"..."}     {"type":"text-delta","text":"..."}
//!   {"type":"tool-input-start","id","toolName"}
//!   {"type":"tool-input-delta","id","delta"}
//!   {"type":"tool-input-end","id"}
//!   {"type":"tool-call","toolCallId","toolName","input"}
//!   {"type":"finish-step","finishReason","usage": {...}, ...}
//!   {"type":"finish",...}
//!
//! Each upstream "event" arrives as one JSON object per line — we receive it as a string chunk
//! already split per line by the upstream SSE/JSON-line reader in 9router.
//!
//! Mapping nama JS->Rust: `commandCodeToOpenAIResponse` ->
//! `commandcode_to_open_ai_response`, `ensureState` -> `ensure_state`,
//! `makeChunk` -> `make_chunk`, `mapFinishReason` (lokal) ->
//! `to_open_ai_finish(.., FORMATS::COMMANDCODE)` langsung.
//!
//! State: `ensureState` JS menimpa field state asal kosong
//! (`responseId`/`created`/`model`/`chunkIndex`/`toolIndex`/
//! `toolIndexById`/`openTools`/`openText`/`finishReason`/`usage`) dengan
//! nilai baru. Di Rust nilai itu disimpan di `extra` memakai nama field
//! JS apa adanya (keputusan koordinator di `index.rs`); hanya pembentukan
//! chunk memakai [`build_chunk`] dengan `id`/`created`/`model` dari
//! state tersebut. `toolIndexById` JS adalah `Map` (string id -> index);
//! di Rust disimpan sebagai `Value::Object` dengan key-map (preserve_order
//! serde_json di root crate) agar id non-string ikut koersi JS
//! (`Map` JS tidak menormalkan key, tetapi id jalur nyata selalu string;
//! lookup di sini memakai `js_string` untuk semua tipe skalar).
//!
//! Registrasi dilakukan eksplisit oleh [`super::super::init_translators`]
//! via [`register_commandcode_openai_response`] (akhir file asal:
//! `register(FORMATS.COMMANDCODE, FORMATS.OPENAI, null,
//! commandCodeToOpenAIResponse)`).
//!
//! ponytail (perbedaan yang dipaksa bahasa, menunjuk file asal):
//! - Return type Rust adalah `Option<Vec<Value>>` (sama semua pair
//!   response di port ini, lihat `index.rs` `ResponseFn`); JS bisa juga
//!   mengembalikan array `out` (di Rust `Some(out)`) atau null (`None`),
//!   dan mengembalikan chunk object apa adanya untuk passthrough
//!   OpenAI (di Rust `Some(vec![chunk])`).
//! - `throw new Error(...)` pada event `error` asal: di Rust menjadi
//!   `panic!` dengan pesan persis sama (`[CommandCode error: <errStr>]`)
//!   karena signature `ResponseFn` tidak punya jalur `Result` (lihat
//!   header `index.rs`). Upgrade path: bila pipeline menerima
//!   `Result<_, String>` dari ResponseFn, ganti dengan `Err`.
//! - `JSON.stringify(event.input ?? {})` JS memakai `undefined` yang
//!   hilang; di Rust input hilang/null menjadi `"{}"` langsung.
//!
//! Dependensi asal (import persis commandcode-to-openai.js): `buildChunk`
//! (`concerns/chunk.js`), `toOpenAIUsage` (`concerns/usage.js`),
//! `reasoningDelta` (`concerns/reasoning.js`), `fallbackToolCallId`
//! (`concerns/toolCall.js`), `toOpenAIFinish` (`concerns/finishReason.js`)
//! — semuanya sudah terport dan dipakai apa adanya.

use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::open_sse_translator::concerns_chunk::build_chunk;
use crate::open_sse_translator::concerns_finish_reason::to_open_ai_finish;
use crate::open_sse_translator::concerns_reasoning::reasoning_delta;
use crate::open_sse_translator::concerns_tool_call::fallback_tool_call_id;
use crate::open_sse_translator::concerns_usage::to_open_ai_usage;
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{OPENAI_BLOCK, ROLE};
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

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn now_s() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// `String(x)` JS untuk id (key `Map` toolIndexById).
fn js_string_key(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

/// Baca field JS `state.*` pair-spesifik dari `extra` dengan default
/// falsy-aman (state segar: semua field hilang).
fn extra_str(state: &TranslatorState, key: &str) -> Option<String> {
    state.extra_get(key).and_then(|v| v.as_str()).map(|s| s.to_string())
}

fn extra_i64(state: &TranslatorState, key: &str) -> i64 {
    state
        .extra_get(key)
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
        .unwrap_or(0)
}

/// `state.toolIndexById` sebagai object map id -> index (dibuat bila
/// belum ada/bukan object — `new Map()` saat ensureState).
fn tool_index_by_id(state: &TranslatorState) -> Map<String, Value> {
    state
        .extra_get("toolIndexById")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default()
}

fn open_tools(state: &TranslatorState) -> HashSet<String> {
    state
        .extra_get("openTools")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect::<HashSet<_>>()
        })
        .unwrap_or_default()
}

fn ensure_state(state: &mut TranslatorState, model: Option<&str>) {
    if state.extra_get("responseId").is_none_or(|v| !js_truthy(v)) {
        state.extra_set(
            "responseId",
            Value::from(format!("chatcmpl-{}", now_ms())),
        );
        state.extra_set("created", Value::from(now_s()));
        let model_value = match state.extra_get("model").filter(|v| js_truthy(v)) {
            Some(m) => m.clone(),
            None => match model.filter(|m| !m.is_empty()) {
                Some(m) => Value::from(m),
                None => Value::from("commandcode"),
            },
        };
        state.extra_set("model", model_value);
        state.extra_set("chunkIndex", Value::from(0));
        state.extra_set("toolIndex", Value::from(0));
        state.extra_set("toolIndexById", Value::Object(Map::new()));
        state.extra_set("openTools", Value::Array(Vec::new()));
        state.extra_set("openText", Value::Bool(false));
        state.extra_set("finishReason", Value::Null);
        state.extra_set("usage", Value::Null);
    }
}

fn make_chunk(state: &TranslatorState, delta: Value, finish_reason: Option<&Value>) -> Value {
    let id = state
        .extra_get("responseId")
        .cloned()
        .unwrap_or(Value::Null);
    let created = state.extra_get("created").cloned().unwrap_or(Value::Null);
    let model = state.extra_get("model").cloned().unwrap_or(Value::Null);
    build_chunk(&id, &created, &model, delta, finish_reason)
}

fn map_finish_reason(reason: Option<&str>) -> String {
    to_open_ai_finish(reason, FORMATS::COMMANDCODE)
}

/// `v || fallbackStr` JS untuk field string (string kosong falsy).
fn or_str<'a>(v: Option<&'a Value>, fallback: &'a str) -> String {
    match v {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        _ => fallback.to_string(),
    }
}

/// CommandCode -> OpenAI response (lihat header file asal).
pub fn commandcode_to_open_ai_response(
    chunk: &Value,
    state: &mut TranslatorState,
) -> Option<Vec<Value>> {
    if !js_truthy(chunk) {
        return None;
    }

    // Already-OpenAI chunk: pass through
    if chunk.is_object()
        && chunk.get("object").and_then(|o| o.as_str()) == Some("chat.completion.chunk")
    {
        return Some(vec![chunk.clone()]);
    }

    // Parse string lines coming out of upstream
    let mut event: Value = chunk.clone();
    if let Some(raw) = chunk.as_str() {
        let line = raw.trim();
        if line.is_empty() {
            return None;
        }
        // Tolerate raw "data: {...}" framing if the upstream wrapper inserts it
        let json = if let Some(rest) = line.strip_prefix("data:") {
            rest.trim()
        } else {
            line
        };
        if json.is_empty() || json == "[DONE]" {
            return None;
        }
        event = match serde_json::from_str::<Value>(json) {
            Ok(v) => v,
            Err(_) => return None,
        };
    }

    if !event.is_object() {
        return None;
    }
    let event_type: String = match event.get("type").filter(|t| js_truthy(t)) {
        Some(t) => match t {
            Value::String(s) => s.clone(),
            other => js_string_key(other),
        },
        None => return None,
    };

    ensure_state(state, event.get("model").and_then(|m| m.as_str()));
    let mut out: Vec<Value> = Vec::new();

    match event_type.as_str() {
        "text-delta" => {
            let text = or_str(
                event.get("text").filter(|v| js_truthy(v)),
                "",
            );
            let text = if !text.is_empty() {
                text
            } else {
                or_str(event.get("delta"), "")
            };
            if !text.is_empty() {
                let delta = if extra_i64(state, "chunkIndex") == 0 {
                    json!({"role": ROLE::ASSISTANT, "content": text})
                } else {
                    json!({"content": text})
                };
                let idx = extra_i64(state, "chunkIndex");
                state.extra_set("chunkIndex", Value::from(idx + 1));
                state.extra_set("openText", Value::Bool(true));
                out.push(make_chunk(state, delta, None));
            }
        }
        "reasoning-delta" => {
            let text = or_str(event.get("text"), "");
            if !text.is_empty() {
                // Map reasoning to OpenAI "reasoning_content" field (used by deepseek-reasoner-style clients).
                let delta = reasoning_delta(&text, extra_i64(state, "chunkIndex") == 0);
                let idx = extra_i64(state, "chunkIndex");
                state.extra_set("chunkIndex", Value::from(idx + 1));
                out.push(make_chunk(state, delta, None));
            }
        }
        "tool-input-start" => {
            let id = event
                .get("id")
                .filter(|v| js_truthy(v))
                .cloned()
                .or_else(|| event.get("toolCallId").filter(|v| js_truthy(v)).cloned())
                .unwrap_or_else(|| {
                    Value::from(fallback_tool_call_id(Some(extra_i64(state, "toolIndex"))))
                });
            let id_key = js_string_key(&id);
            let mut by_id = tool_index_by_id(state);
            let idx = match by_id.get(&id_key) {
                Some(Value::Number(n)) => n
                    .as_i64()
                    .or_else(|| n.as_f64().map(|f| f as i64))
                    .unwrap_or(0),
                _ => {
                    let next = extra_i64(state, "toolIndex");
                    by_id.insert(id_key.clone(), Value::from(next));
                    state.extra_set("toolIndex", Value::from(next + 1));
                    next
                }
            };
            state.extra_set("toolIndexById", Value::Object(by_id));
            let mut open = open_tools(state);
            open.insert(id_key.clone());
            state.extra_set(
                "openTools",
                Value::Array(
                    open.into_iter()
                        .map(Value::from)
                        .collect::<Vec<Value>>(),
                ),
            );
            let mut delta = Map::new();
            if extra_i64(state, "chunkIndex") == 0 {
                delta.insert("role".to_string(), Value::from(ROLE::ASSISTANT));
            }
            let mut function = Map::new();
            function.insert(
                "name".to_string(),
                Value::from(or_str(event.get("toolName"), "")),
            );
            function.insert("arguments".to_string(), Value::from(""));
            let mut tool_call = Map::new();
            tool_call.insert("index".to_string(), Value::from(idx));
            tool_call.insert("id".to_string(), id);
            tool_call.insert("type".to_string(), Value::from(OPENAI_BLOCK::FUNCTION));
            tool_call.insert("function".to_string(), Value::Object(function));
            delta.insert("tool_calls".to_string(), json!([Value::Object(tool_call)]));
            let cur = extra_i64(state, "chunkIndex");
            state.extra_set("chunkIndex", Value::from(cur + 1));
            out.push(make_chunk(state, Value::Object(delta), None));
        }
        "tool-input-delta" => {
            let id = event
                .get("id")
                .filter(|v| js_truthy(v))
                .cloned()
                .or_else(|| event.get("toolCallId").filter(|v| js_truthy(v)).cloned());
            let Some(id) = id else {
                return done(out);
            };
            let id_key = js_string_key(&id);
            let by_id = tool_index_by_id(state);
            let idx = match by_id.get(&id_key) {
                Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
                _ => None,
            };
            if let Some(idx) = idx {
                let args = event
                    .get("delta")
                    .filter(|v| js_truthy(v))
                    .cloned()
                    .unwrap_or_else(|| {
                        event
                            .get("inputTextDelta")
                            .filter(|v| js_truthy(v))
                            .cloned()
                            .unwrap_or_else(|| Value::from(""))
                    });
                let args_value = match args {
                    Value::String(s) => Value::from(s),
                    other => Value::from(js_string_key(&other)),
                };
                let mut function = Map::new();
                function.insert("arguments".to_string(), args_value);
                let mut tool_call = Map::new();
                tool_call.insert("index".to_string(), Value::from(idx));
                tool_call.insert("function".to_string(), Value::Object(function));
                let delta = json!({"tool_calls": [Value::Object(tool_call)]});
                out.push(make_chunk(state, delta, None));
            }
        }
        "tool-call" => {
            // Final consolidated tool call — only emit if we never saw tool-input-* deltas.
            let id_opt = event.get("toolCallId").cloned();
            let id_key = match &id_opt {
                Some(v) => js_string_key(v),
                None => "undefined".to_string(),
            };
            let by_id = tool_index_by_id(state);
            if !by_id.contains_key(&id_key) {
                let idx = extra_i64(state, "toolIndex");
                let mut by_id = by_id;
                by_id.insert(id_key, Value::from(idx));
                state.extra_set("toolIndexById", Value::Object(by_id));
                state.extra_set("toolIndex", Value::from(idx + 1));
                let args_str = match event.get("input") {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Null) | None => "{}".to_string(),
                    Some(other) => serde_json::to_string(other).unwrap_or_else(|_| "{}".to_string()),
                };
                let mut delta = Map::new();
                if extra_i64(state, "chunkIndex") == 0 {
                    delta.insert("role".to_string(), Value::from(ROLE::ASSISTANT));
                }
                let mut function = Map::new();
                function.insert(
                    "name".to_string(),
                    Value::from(or_str(event.get("toolName"), "")),
                );
                function.insert("arguments".to_string(), Value::from(args_str));
                let mut tool_call = Map::new();
                tool_call.insert("index".to_string(), Value::from(idx));
                tool_call.insert("id".to_string(), id_opt.unwrap_or(Value::Null));
                tool_call.insert(
                    "type".to_string(),
                    Value::from(OPENAI_BLOCK::FUNCTION),
                );
                tool_call.insert("function".to_string(), Value::Object(function));
                delta.insert("tool_calls".to_string(), json!([Value::Object(tool_call)]));
                let cur = extra_i64(state, "chunkIndex");
                state.extra_set("chunkIndex", Value::from(cur + 1));
                out.push(make_chunk(state, Value::Object(delta), None));
            }
        }
        "finish-step" => {
            state.extra_set(
                "finishReason",
                Value::from(map_finish_reason(
                    event.get("finishReason").and_then(|v| v.as_str()),
                )),
            );
            if event.get("usage").is_some_and(js_truthy) {
                state.extra_set("usage", event.get("usage").cloned().unwrap());
            }
        }
        "finish" => {
            let finish_reason = extra_str(state, "finishReason")
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    map_finish_reason(
                        event.get("finishReason").and_then(|v| v.as_str()).or(Some("stop")),
                    )
                });
            let finish_value = Value::from(finish_reason);
            let mut final_chunk = make_chunk(state, json!({}), Some(&finish_value));
            let total_usage = event
                .get("totalUsage")
                .filter(|u| js_truthy(u))
                .cloned()
                .or_else(|| state.extra_get("usage").filter(|u| js_truthy(u)).cloned());
            let usage = total_usage
                .as_ref()
                .and_then(|raw| to_open_ai_usage(raw, "commandcode"));
            if let Some(usage) = usage {
                if let Value::Object(obj) = &mut final_chunk {
                    obj.insert("usage".to_string(), usage);
                }
            }
            out.push(final_chunk);
        }
        "error" => {
            let err_val = event
                .get("error")
                .filter(|v| !v.is_null())
                .cloned()
                .or_else(|| event.get("message").filter(|v| !v.is_null()).cloned())
                .unwrap_or_else(|| Value::from("unknown"));
            let err_str = match &err_val {
                Value::String(s) => s.clone(),
                other => serde_json::to_string(other).unwrap_or_else(|_| "unknown".to_string()),
            };
            // Mid-stream error: throw rather than emitting as fake content with finish_reason: "stop"
            // This ensures the downstream stream handler marks the stream as errored/aborted.
            // ponytail: lihat header file — ResponseFn tidak punya jalur Result.
            panic!("[CommandCode error: {}]", err_str);
        }
        // Silently ignore: start, start-step, reasoning-start, reasoning-end, text-start, text-end,
        // provider-metadata, message-metadata, etc. They carry no client-visible content.
        _ => {}
    }

    done(out)
}

fn done(out: Vec<Value>) -> Option<Vec<Value>> {
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.COMMANDCODE, FORMATS.OPENAI, null, commandCodeToOpenAIResponse)`.
pub fn register_commandcode_openai_response() {
    crate::open_sse_translator::register_response(
        FORMATS::COMMANDCODE,
        FORMATS::OPENAI,
        commandcode_to_open_ai_response,
    );
}
