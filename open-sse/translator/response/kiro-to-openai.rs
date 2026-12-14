//! Port dari 9router `open-sse/translator/response/kiro-to-openai.js`.
//! Translator: Kiro / AWS CodeWhisperer streaming events -> OpenAI SSE
//! chunks.
//! Mapping nama JS->Rust: `chunkMeta` -> `chunk_meta`,
//! `restoreToolName` -> `restore_tool_name`, `kiroToOpenAIResponse` ->
//! `kiro_to_open_ai_response`.
//!
//! Registrasi dilakukan eksplisit oleh [`super::super::init_translators`]
//! via [`register_kiro_openai_response`] (`register` di akhir file asal).
//!
//! State: `responseId`/`created`/`model`/`chunkIndex`/`hadToolUse`/
//! `finishReason`/`usage` memakai field [`TranslatorState`] bila ada
//! (`response_id`, `created`, `model`, `finish_reason`, `usage`); sisanya
//! (`chunkIndex`, `hadToolUse`) disimpan di `extra` dengan nama JS apa
//! adanya (keputusan koordinator; lihat `extra_get`/`extra_set`).
//! `restoreToolName` membaca `state.tool_name_map` (field khusus
//! [`TranslatorState`], diisi `chatCore` dari `_toolNameMap` request).
//!
//! Perbedaan yang dipaksa bahasa:
//! - Chunk JS bisa berupa string SSE mentah (`event:...\ndata:...`);
//!   `ResponseFn` di port ini menerima `&Value`, jadi string SSE dibawa
//!   sebagai `Value::String` dan di-parse di sini persis asal (termasuk
//!   cabang event `:event-type:` dan raw JSON).
//! - `data._eventType = eventType` asal ditulis pada object hasil parse;
//!   di Rust disimpan di variabel lokal `event_type_override` dan dibaca
//!   lewat `data._eventType || data.event || ""` yang sama.
//! - Return type Rust adalah `Option<Vec<Value>>` (sama semua pair
//!   response di port ini); JS mengembalikan chunk object atau `null`.
//! - `state.usage` pada cabang finish ditulis ke chunk hasil sebagai key
//!   `usage` terakhir (urutan insert preserve_order seperti assignment JS).
//! - Penanganan `!chunk` asal: hanya `Value::Null` yang sampai ke port ini
//!   sebagai falsy dari pipeline; string kosong ditangani di jalur string
//!   (`eventData` kosong -> `None`), persis asal.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};

use crate::open_sse_translator::concerns_chunk::build_chunk;
use crate::open_sse_translator::concerns_finish_reason::to_open_ai_finish;
use crate::open_sse_translator::concerns_reasoning::reasoning_delta;
use crate::open_sse_translator::concerns_tool_call::fallback_tool_call_id;
use crate::open_sse_translator::concerns_usage::to_open_ai_usage;
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{OPENAI_BLOCK, ROLE};
use crate::open_sse_translator::TranslatorState;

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

fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `state.chunkIndex` di `extra` (undefined pada state segar diperlakukan
/// `undefined === 0` palsu di asal, lalu `state.chunkIndex++` menghasilkan
/// `NaN`... — di port ini default 0 dipakai untuk pembacaan pertama dan
/// nilai ditulis-balik, mengikuti pola pair lain; harga yang dibayar tidak
/// pernah terlihat karena init di blok bawah selalu menulis 0 lebih dulu
/// sebelum pembacaan non-pertama).
fn chunk_index(state: &TranslatorState) -> i64 {
    state.extra_get("chunkIndex").and_then(|v| v.as_i64()).unwrap_or(0)
}

fn inc_chunk_index(state: &mut TranslatorState) {
    let v = chunk_index(state);
    state.extra_set("chunkIndex", serde_json::json!(v + 1));
}

fn extra_flag(state: &TranslatorState, key: &str) -> bool {
    state.extra_get(key).is_some_and(|v| v.as_bool().unwrap_or(false))
}

// Build chunk meta for current kiro state (`chunkMeta` lokal asal).
fn chunk_meta(state: &TranslatorState) -> (Value, Value, Value) {
    let id = state
        .response_id
        .clone()
        .map(Value::String)
        .unwrap_or(Value::Null);
    let created = state.created.map(Value::from).unwrap_or(Value::Null);
    let model = match &state.model {
        Some(m) if !m.is_empty() => Value::String(m.clone()),
        // JS: `state.model || "kiro"` — model kosong juga jatuh ke "kiro".
        _ => {
            if state.model.as_deref() == Some("") {
                Value::String("kiro".to_string())
            } else {
                Value::String("kiro".to_string())
            }
        }
    };
    (id, created, model)
}

// Kiro only accepts sanitized tool names; the request translator leaves the
// reverse map on the stream state so calls come back under the client's names.
// (`restoreToolName` lokal asal.)
fn restore_tool_name(state: &TranslatorState, name: Option<&Value>) -> String {
    let raw = match name {
        Some(Value::String(s)) => s.clone(),
        Some(v) if js_truthy(v) => v.to_string(),
        _ => String::new(),
    };
    // JS: map && typeof map.get === "function" && map.has(raw) ? get : raw.
    match state.tool_name_map.get(&raw) {
        Some(restored) => restored.clone(),
        None => raw,
    }
}

/// Parse Kiro SSE event and convert to OpenAI format (`kiroToOpenAIResponse`
/// asal). Kiro events: assistantResponseEvent, codeEvent,
/// supplementaryWebLinksEvent, etc.
pub fn kiro_to_open_ai_response(
    chunk: &Value,
    state: &mut TranslatorState,
) -> Option<Vec<Value>> {
    if chunk.is_null() {
        return None;
    }

    // If chunk is already in OpenAI format (from executor transform), return it
    // with the client's tool names restored.
    if chunk.get("object").and_then(|v| v.as_str()) == Some("chat.completion.chunk")
        && chunk.get("choices").is_some()
    {
        if state.tool_name_map.is_empty() {
            return Some(vec![chunk.clone()]);
        }
        let choices = chunk.get("choices").and_then(|c| c.as_array()).cloned();
        let Some(choices) = choices else {
            return Some(vec![chunk.clone()]);
        };
        let new_choices: Vec<Value> = choices
            .iter()
            .map(|choice| {
                let calls = choice
                    .get("delta")
                    .and_then(|d| d.get("tool_calls"))
                    .and_then(|t| t.as_array());
                let Some(calls) = calls else {
                    return choice.clone();
                };
                let new_calls: Vec<Value> = calls
                    .iter()
                    .map(|tc| {
                        let name = tc
                            .get("function")
                            .and_then(|f| f.get("name"))
                            .filter(|n| js_truthy(n));
                        match name {
                            Some(n) => {
                                let restored = restore_tool_name(state, Some(n));
                                let mut new_tc = tc.as_object().cloned().unwrap_or_default();
                                let mut new_fn = tc
                                    .get("function")
                                    .and_then(|f| f.as_object())
                                    .cloned()
                                    .unwrap_or_default();
                                new_fn.insert("name".to_string(), Value::String(restored));
                                new_tc.insert("function".to_string(), Value::Object(new_fn));
                                Value::Object(new_tc)
                            }
                            None => tc.clone(),
                        }
                    })
                    .collect();
                let mut new_choice = choice.as_object().cloned().unwrap_or_default();
                let mut new_delta = choice
                    .get("delta")
                    .and_then(|d| d.as_object())
                    .cloned()
                    .unwrap_or_default();
                new_delta.insert("tool_calls".to_string(), Value::Array(new_calls));
                new_choice.insert("delta".to_string(), Value::Object(new_delta));
                Value::Object(new_choice)
            })
            .collect();
        let mut out = chunk.as_object().cloned().unwrap_or_default();
        out.insert("choices".to_string(), Value::Array(new_choices));
        return Some(vec![Value::Object(out)]);
    }

    // Handle string chunk (raw SSE data)
    #[allow(unused_assignments)]
    let mut data_owned: Value;
    let mut event_type_override: Option<String> = None;
    let data: &Value = match chunk {
        Value::String(raw) => {
            let mut event_type = String::new();
            let mut event_data = String::new();
            for line in raw.split('\n') {
                if let Some(rest) = line.strip_prefix("event:") {
                    event_type = rest.trim().to_string();
                } else if let Some(rest) = line.strip_prefix(":event-type:") {
                    event_type = rest.trim().to_string();
                } else if let Some(rest) = line.strip_prefix("data:") {
                    event_data = rest.trim().to_string();
                } else if line.starts_with(":content-type:") {
                    // Skip content-type header
                } else if !line.trim().is_empty() && !line.starts_with(':') {
                    // Raw JSON data
                    event_data = line.trim().to_string();
                }
            }
            if event_data.is_empty() {
                return None;
            }
            match serde_json::from_str::<Value>(&event_data) {
                Ok(parsed) => {
                    event_type_override = Some(event_type);
                    data_owned = parsed;
                }
                Err(_) => {
                    // Not JSON, might be raw text
                    event_type_override = Some(event_type.clone());
                    let mut obj = Map::new();
                    obj.insert("text".to_string(), Value::String(event_data.clone()));
                    obj.insert("_eventType".to_string(), Value::String(event_type));
                    data_owned = Value::Object(obj);
                }
            }
            &data_owned
        }
        other => other,
    };

    // Initialize state if needed
    if state.response_id.is_none() {
        state.response_id = Some(format!("chatcmpl-{}", now_ms()));
        state.created = Some(now_s());
        state.extra_set("chunkIndex", serde_json::json!(0));
    }

    let event_type: String = match &event_type_override {
        Some(t) if !t.is_empty() => t.clone(),
        _ => data
            .get("_eventType")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .or_else(|| {
                data.get("event")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
            })
            .unwrap_or_default(),
    };

    // Handle different Kiro event types
    if event_type == "assistantResponseEvent" || data.get("assistantResponseEvent").is_some() {
        let content = if let Some(c) = data
            .get("assistantResponseEvent")
            .and_then(|e| e.get("content"))
            .filter(|c| js_truthy(c))
        {
            c.as_str().map(|s| s.to_string()).unwrap_or_else(|| c.to_string())
        } else {
            match data.get("content") {
                Some(Value::String(s)) => s.clone(),
                _ => String::new(),
            }
        };
        if content.is_empty() {
            return None;
        }

        let (id, created, model) = chunk_meta(state);
        let mut delta = Map::new();
        if chunk_index(state) == 0 {
            delta.insert("role".to_string(), Value::from(ROLE::ASSISTANT));
        }
        delta.insert("content".to_string(), Value::String(content));
        let openai_chunk = build_chunk(&id, &created, &model, Value::Object(delta), None);

        inc_chunk_index(state);
        return Some(vec![openai_chunk]);
    }

    // Handle reasoning/thinking events.
    // Kiro emits reasoningContentEvent when the request enabled thinking via
    // the <thinking_mode>enabled</thinking_mode> system-prompt tag. We surface
    // this as OpenAI delta.reasoning_content so downstream translators can map
    // it to Claude thinking blocks / Anthropic reasoning / etc.
    if event_type == "reasoningContentEvent" || data.get("reasoningContentEvent").is_some() {
        let reasoning = data.get("reasoningContentEvent").unwrap_or(data);
        let content: String = match reasoning {
            Value::String(s) => s.clone(),
            _ => {
                let picked = reasoning
                    .get("text")
                    .filter(|v| js_truthy(v))
                    .or_else(|| reasoning.get("content").filter(|v| js_truthy(v)))
                    .or_else(|| data.get("content").filter(|v| js_truthy(v)));
                picked
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_default()
            }
        };
        if content.is_empty() {
            return None;
        }

        let (id, created, model) = chunk_meta(state);
        let openai_chunk = build_chunk(
            &id,
            &created,
            &model,
            reasoning_delta(&content, chunk_index(state) == 0),
            None,
        );

        inc_chunk_index(state);
        return Some(vec![openai_chunk]);
    }

    // Handle tool use events
    if event_type == "toolUseEvent" || data.get("toolUseEvent").is_some() {
        state.extra_set("hadToolUse", serde_json::json!(true));
        let tool_use = data.get("toolUseEvent").unwrap_or(data);
        let tool_call_id = match tool_use.get("toolUseId").filter(|v| js_truthy(v)) {
            Some(v) => v
                .as_str()
                .map(|s| s.to_string())
                .unwrap_or_else(|| v.to_string()),
            None => fallback_tool_call_id(None),
        };
        let tool_name = restore_tool_name(state, tool_use.get("name"));
        let tool_input = match tool_use.get("input").filter(|v| js_truthy(v)) {
            Some(v) => v.clone(),
            None => serde_json::json!({}),
        };

        let (id, created, model) = chunk_meta(state);
        let mut delta = Map::new();
        if chunk_index(state) == 0 {
            delta.insert("role".to_string(), Value::from(ROLE::ASSISTANT));
        }
        delta.insert(
            "tool_calls".to_string(),
            serde_json::json!([{
                "index": 0,
                "id": tool_call_id,
                "type": OPENAI_BLOCK::FUNCTION,
                "function": {
                    "name": tool_name,
                    "arguments": serde_json::to_string(&tool_input).unwrap_or_default()
                }
            }]),
        );
        let openai_chunk = build_chunk(&id, &created, &model, Value::Object(delta), None);

        inc_chunk_index(state);
        return Some(vec![openai_chunk]);
    }

    // Handle completion/done events
    if event_type == "messageStopEvent" || event_type == "done" || data.get("messageStopEvent").is_some() {
        // tool_calls when a tool was used this turn, else stop (kiro upstream has no explicit reason)
        let reason = if extra_flag(state, "hadToolUse") {
            "tool_use"
        } else {
            "stop"
        };
        let finish_reason = to_open_ai_finish(Some(reason), FORMATS::KIRO);
        state.finish_reason = Some(finish_reason.clone()); // Mark for usage injection in stream.js

        let (id, created, model) = chunk_meta(state);
        let finish_value = Value::String(finish_reason);
        let mut openai_chunk =
            build_chunk(&id, &created, &model, serde_json::json!({}), Some(&finish_value));

        // Include usage in final chunk if available
        if let Some(usage) = &state.usage {
            if usage.is_object() {
                if let Value::Object(obj) = &mut openai_chunk {
                    obj.insert("usage".to_string(), usage.clone());
                }
            }
        }

        return Some(vec![openai_chunk]);
    }

    // Handle usage events
    if event_type == "usageEvent" || data.get("usageEvent").is_some() {
        let source = data.get("usageEvent").unwrap_or(data);
        if let Some(usage) = to_open_ai_usage(source, FORMATS::KIRO) {
            state.usage = Some(usage);
        }
        return None;
    }

    // Unknown event type - skip
    None
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.KIRO, FORMATS.OPENAI, null, kiroToOpenAIResponse)`.
pub fn register_kiro_openai_response() {
    crate::open_sse_translator::register_response(
        FORMATS::KIRO,
        FORMATS::OPENAI,
        kiro_to_open_ai_response,
    );
}
