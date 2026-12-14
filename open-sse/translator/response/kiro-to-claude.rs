//! Port dari 9router `open-sse/translator/response/kiro-to-claude.js`.
//! Translator: Kiro -> Claude (direct route, tanpa pivot OpenAI).
//! Mapping nama JS->Rust: `stopThinkingBlock` -> `stop_thinking_block`,
//! `stopTextBlock` -> `stop_text_block`, `convertFinishReason` ->
//! `convert_finish_reason`, `restoreToolName` -> `restore_tool_name`,
//! `kiroToClaudeResponse` -> `kiro_to_claude_response`,
//! `kiroToClaudeNonStreaming` -> `kiro_to_claude_non_streaming`.
//!
//! Registrasi dilakukan eksplisit oleh [`super::super::init_translators`]
//! via [`register_kiro_claude_response`] (`register` di akhir file asal).
//!
//! State: field pair-spesifik (`thinkingBlockIndex`, `textBlockIndex`,
//! `textBlockClosed`, `messageStartSent`, `nextBlockIndex`, `toolArgBuffers`)
//! disimpan di `extra` dengan nama JS apa adanya (keputusan koordinator;
//! lihat `extra_get`/`extra_set`). `state.toolCalls` di Rust berupa
//! `HashMap<i64, Value>`, sehingga urutan iterasi saat finish diurutkan
//! berdasarkan `blockIndex` naik agar identik dengan urutan insert Map JS
//! (blockIndex monoton naik per tool call baru). `restoreToolName` membaca
//! `state.tool_name_map` (JS: `state.toolNameMap || state._toolNameMap` —
//! di pipeline Rust `chatCore` mengisi `tool_name_map` dari `_toolNameMap`
//! request).
//!
//! Perbedaan yang dipaksa bahasa:
//! - Chunk JS bisa berupa string (`data: {...}` atau JSON mentah);
//!   `ResponseFn` di port ini menerima `&Value`, jadi string dibawa sebagai
//!   `Value::String` dan di-parse di sini persis asal (`[DONE]`/kosong ->
//!   `None`, parse gagal -> `None`).
//! - `state.finishReason` asal menyimpan `choice.finish_reason` apa adanya
//!   (string apa pun); di Rust ditulis ke [`TranslatorState::finish_reason`]
//!   hanya bila string, selain itu diabaikan — pipeline Rust hanya membaca
//!   field itu sebagai `Option<String>`.
//! - `convertFinishReason` lokal dipertahankan 1:1 (bukan
//!   `from_open_ai_finish`): `stop` -> `end_turn`, `length` -> `max_tokens`,
//!   `tool_calls` -> `tool_use`, default -> `end_turn`. Nilai
//!   `content_filter` JS jatuh ke default `end_turn` di sini, sedangkan
//!   `from_open_ai_finish(.., CLAUDE)` memetakannya ke `refusal` — perilaku
//!   asal dipertahankan.
//! - Return type Rust adalah `Option<Vec<Value>>` (sama semua pair
//!   response di port ini); JS streaming mengembalikan array event atau
//!   `null`, dan `results.length > 0 ? results : null`.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::TranslatorState;

fn now_unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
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

fn token_num(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(0),
        _ => 0,
    }
}

fn extra_flag(state: &TranslatorState, key: &str) -> bool {
    state.extra_get(key).is_some_and(|v| v.as_bool().unwrap_or(false))
}

fn next_block_index(state: &mut TranslatorState) -> i64 {
    let v = state
        .extra_get("nextBlockIndex")
        .and_then(|x| x.as_i64())
        .unwrap_or(0);
    state.extra_set("nextBlockIndex", json!(v + 1));
    v
}

// Helper: stop thinking block if started (`stopThinkingBlock` lokal asal).
fn stop_thinking_block(state: &mut TranslatorState, results: &mut Vec<Value>) {
    if !state.thinking_block_started {
        return;
    }
    let index = state
        .extra_get("thinkingBlockIndex")
        .cloned()
        .unwrap_or(Value::Null);
    results.push(json!({"type": "content_block_stop", "index": index}));
    state.thinking_block_started = false;
}

// Helper: stop text block if started (`stopTextBlock` lokal asal).
fn stop_text_block(state: &mut TranslatorState, results: &mut Vec<Value>) {
    if !state.text_block_started || extra_flag(state, "textBlockClosed") {
        return;
    }
    state.extra_set("textBlockClosed", json!(true));
    let index = state
        .extra_get("textBlockIndex")
        .cloned()
        .unwrap_or(Value::Null);
    results.push(json!({"type": "content_block_stop", "index": index}));
    state.text_block_started = false;
}

fn convert_finish_reason(reason: Option<&str>) -> &'static str {
    match reason {
        Some("stop") => "end_turn",
        Some("length") => "max_tokens",
        Some("tool_calls") => "tool_use",
        _ => "end_turn",
    }
}

// Kiro only accepts sanitized tool names; the request translator leaves the
// reverse map on the stream state so calls come back under the client's names.
// (`restoreToolName` lokal asal; pada jalur non-streaming membaca
// `data.toolNameMap || data._toolNameMap`.)
fn restore_tool_name_from_map(map: &std::collections::HashMap<String, String>, name: Option<&Value>) -> String {
    let raw = match name {
        Some(Value::String(s)) => s.clone(),
        Some(v) if js_truthy(v) => v.to_string(),
        _ => String::new(),
    };
    match map.get(&raw) {
        Some(restored) => restored.clone(),
        None => raw,
    }
}

fn restore_tool_name(state: &TranslatorState, name: Option<&Value>) -> String {
    restore_tool_name_from_map(&state.tool_name_map, name)
}

fn restore_tool_name_from_data(data: &Value, name: Option<&Value>) -> String {
    let raw = match name {
        Some(Value::String(s)) => s.clone(),
        Some(v) if js_truthy(v) => v.to_string(),
        _ => String::new(),
    };
    // JS: `stateOrData?.toolNameMap || stateOrData?._toolNameMap` dengan
    // `typeof map.get === "function"` — di Rust map bisa object JSON
    // (pola `_toolNameMap` object dari request translator) atau kosong.
    let found = data
        .get("toolNameMap")
        .filter(|m| js_truthy(m))
        .or_else(|| data.get("_toolNameMap").filter(|m| js_truthy(m)))
        .and_then(|m| m.as_object())
        .and_then(|m| m.get(&raw))
        .and_then(|v| v.as_str());
    match found {
        Some(restored) => restored.to_string(),
        None => raw,
    }
}

/// Convert one OpenAI-format chunk (from KiroExecutor) into Claude SSE
/// events (`kiroToClaudeResponse` asal). Returns an array of Claude events,
/// or null when the chunk yields nothing.
pub fn kiro_to_claude_response(
    chunk: &Value,
    state: &mut TranslatorState,
) -> Option<Vec<Value>> {
    // KiroExecutor emits chat.completion.chunk objects; tolerate string chunks
    // by attempting a parse (defensive — the direct path is always objects).
    let mut data_owned: Value = Value::Null;
    let data: &Value = match chunk {
        Value::String(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed == "[DONE]" {
                return None;
            }
            let payload = trimmed.strip_prefix("data:").map(|s| s.trim()).unwrap_or(trimmed);
            match serde_json::from_str::<Value>(payload) {
                Ok(parsed) => {
                    data_owned = parsed;
                    &data_owned
                }
                Err(_) => return None,
            }
        }
        other => other,
    };

    let choices = data.get("choices").and_then(|c| c.as_array())?;
    let choice = choices.first()?;
    if choice.is_null() {
        return None;
    }

    let mut results: Vec<Value> = Vec::new();
    let delta_owned = choice.get("delta").cloned().unwrap_or_else(|| json!({}));
    let delta: &Value = &delta_owned;

    // Track usage if present on the chunk.
    if data
        .get("usage")
        .is_some_and(|u| u.is_object() || u.is_array())
    {
        let usage = data.get("usage").unwrap();
        let prompt_tokens = token_num(usage.get("prompt_tokens"));
        let output_tokens = token_num(usage.get("completion_tokens"));
        let mut usage_obj = Map::new();
        usage_obj.insert("input_tokens".to_string(), json!(prompt_tokens));
        usage_obj.insert("output_tokens".to_string(), json!(output_tokens));
        // Claude clients read cache_read/cache_creation to price a turn and to size
        // their prompt cache. Both spellings are accepted because the Kiro executor
        // emits the Chat shape and passthrough responses use the nested details form.
        let cache_read = match usage.get("cache_read_input_tokens") {
            Some(v) if !v.is_null() => Some(v.clone()),
            _ => usage
                .get("prompt_tokens_details")
                .and_then(|d| d.get("cached_tokens"))
                .cloned(),
        };
        let cache_creation = match usage.get("cache_creation_input_tokens") {
            Some(v) if !v.is_null() => Some(v.clone()),
            _ => usage
                .get("prompt_tokens_details")
                .and_then(|d| d.get("cache_creation_tokens"))
                .cloned(),
        };
        if let Some(v) = cache_read {
            if v.is_number() {
                usage_obj.insert("cache_read_input_tokens".to_string(), v);
            }
        }
        if let Some(v) = cache_creation {
            if v.is_number() {
                usage_obj.insert("cache_creation_input_tokens".to_string(), v);
            }
        }
        state.usage = Some(Value::Object(usage_obj));
    }

    // First chunk → emit message_start.
    if !extra_flag(state, "messageStartSent") {
        state.extra_set("messageStartSent", json!(true));
        let replaced = data
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.replacen("chatcmpl-", "", 1));
        let message_id = match replaced {
            Some(s) if !s.is_empty() => s,
            _ => format!("msg_{}", now_unix_ms()),
        };
        state.message_id = Some(message_id.clone());
        state.model = Some(
            data.get("model")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .unwrap_or_else(|| "kiro".to_string()),
        );
        state.extra_set("nextBlockIndex", json!(0));
        let mut message = Map::new();
        message.insert("id".to_string(), Value::String(message_id));
        message.insert("type".to_string(), json!("message"));
        message.insert("role".to_string(), json!("assistant"));
        message.insert(
            "model".to_string(),
            Value::String(state.model.clone().unwrap_or_default()),
        );
        message.insert("content".to_string(), Value::Array(Vec::new()));
        message.insert("stop_reason".to_string(), Value::Null);
        message.insert("stop_sequence".to_string(), Value::Null);
        let mut usage0 = Map::new();
        usage0.insert("input_tokens".to_string(), json!(0));
        usage0.insert("output_tokens".to_string(), json!(0));
        message.insert("usage".to_string(), Value::Object(usage0));
        results.push(json!({"type": "message_start", "message": Value::Object(message)}));
    }

    // Reasoning / thinking content (Kiro reasoningContentEvent → reasoning_content).
    let reasoning_content: Option<String> = delta
        .get("reasoning_content")
        .filter(|v| js_truthy(v))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| {
            delta
                .get("reasoning")
                .filter(|v| js_truthy(v))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        });
    if let Some(reasoning_content) = reasoning_content {
        stop_text_block(state, &mut results);
        if !state.thinking_block_started {
            let idx = next_block_index(state);
            state.extra_set("thinkingBlockIndex", json!(idx));
            state.thinking_block_started = true;
            results.push(json!({
                "type": "content_block_start",
                "index": idx,
                "content_block": {"type": "thinking", "thinking": ""}
            }));
        }
        let thinking_index = state
            .extra_get("thinkingBlockIndex")
            .cloned()
            .unwrap_or(Value::Null);
        results.push(json!({
            "type": "content_block_delta",
            "index": thinking_index,
            "delta": {"type": "thinking_delta", "thinking": reasoning_content}
        }));
    }

    // Regular text content.
    if let Some(content) = delta.get("content").filter(|v| js_truthy(v)) {
        stop_thinking_block(state, &mut results);
        if !state.text_block_started {
            let idx = next_block_index(state);
            state.extra_set("textBlockIndex", json!(idx));
            state.text_block_started = true;
            state.extra_set("textBlockClosed", json!(false));
            results.push(json!({
                "type": "content_block_start",
                "index": idx,
                "content_block": {"type": "text", "text": ""}
            }));
        }
        let text_index = state
            .extra_get("textBlockIndex")
            .cloned()
            .unwrap_or(Value::Null);
        let text_value = match content {
            Value::String(s) => Value::String(s.clone()),
            other => other.clone(),
        };
        results.push(json!({
            "type": "content_block_delta",
            "index": text_index,
            "delta": {"type": "text_delta", "text": text_value}
        }));
    }

    // Tool calls.
    if let Some(tool_calls) = delta.get("tool_calls").and_then(|t| t.as_array()).cloned() {
        for tc in &tool_calls {
            let idx = tc
                .get("index")
                .and_then(|v| match v {
                    Value::Number(n) => n
                        .as_i64()
                        .or_else(|| n.as_f64().map(|f| f as i64)),
                    Value::String(s) => s.parse::<i64>().ok(),
                    _ => None,
                })
                .unwrap_or(0);
            if tc.get("id").is_some_and(|v| js_truthy(v)) {
                stop_thinking_block(state, &mut results);
                stop_text_block(state, &mut results);
                let tool_block_index = next_block_index(state);
                let tool_id = tc.get("id").cloned().unwrap_or(Value::Null);
                let func_name = tc.get("function").and_then(|f| f.get("name"));
                let restored_name = restore_tool_name(state, func_name);
                let mut info = Map::new();
                info.insert("id".to_string(), tool_id.clone());
                info.insert("name".to_string(), Value::String(restored_name.clone()));
                info.insert("blockIndex".to_string(), json!(tool_block_index));
                state.tool_calls.insert(idx, Value::Object(info));
                results.push(json!({
                    "type": "content_block_start",
                    "index": tool_block_index,
                    "content_block": {
                        "type": "tool_use",
                        "id": tool_id,
                        "name": restored_name,
                        "input": {}
                    }
                }));
            }
            if tc
                .get("function")
                .and_then(|f| f.get("arguments"))
                .is_some_and(|a| js_truthy(a))
            {
                if state.tool_calls.contains_key(&idx) {
                    let fragment = tc
                        .get("function")
                        .and_then(|f| f.get("arguments"))
                        .and_then(|a| a.as_str())
                        .map(|s| s.to_string())
                        .unwrap_or_default();
                    let key = idx.to_string();
                    let mut buffers: Map<String, Value> = match state.extra_get("toolArgBuffers") {
                        Some(Value::Object(o)) => o.clone(),
                        _ => Map::new(),
                    };
                    let prev = buffers
                        .get(&key)
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    buffers.insert(key, Value::from(format!("{prev}{fragment}")));
                    state.extra_set("toolArgBuffers", Value::Object(buffers));
                }
            }
        }
    }

    // Finish.
    if let Some(finish) = choice.get("finish_reason").filter(|v| js_truthy(v)) {
        stop_thinking_block(state, &mut results);
        stop_text_block(state, &mut results);

        if !state.tool_calls.is_empty() {
            let buffers_snapshot: Map<String, Value> = match state.extra_get("toolArgBuffers") {
                Some(Value::Object(o)) => o.clone(),
                _ => Map::new(),
            };
            let mut tools: Vec<(i64, i64, Value)> = state
                .tool_calls
                .iter()
                .map(|(idx, info)| {
                    let block_idx = info
                        .get("blockIndex")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(i64::MAX);
                    (*idx, block_idx, info.clone())
                })
                .collect();
            tools.sort_by_key(|(_, b, _)| *b);
            for (idx, _block_idx, tool_info) in &tools {
                let buffered = buffers_snapshot
                    .get(&idx.to_string())
                    .and_then(|v| v.as_str());
                if let Some(buffered) = buffered.filter(|s| !s.is_empty()) {
                    results.push(json!({
                        "type": "content_block_delta",
                        "index": tool_info.get("blockIndex").cloned().unwrap_or(Value::Null),
                        "delta": {"type": "input_json_delta", "partial_json": buffered}
                    }));
                }
                results.push(json!({
                    "type": "content_block_stop",
                    "index": tool_info.get("blockIndex").cloned().unwrap_or(Value::Null)
                }));
            }
        }

        state.finish_reason = finish.as_str().map(|s| s.to_string());
        let final_usage = state
            .usage
            .clone()
            .unwrap_or_else(|| json!({"input_tokens": 0, "output_tokens": 0}));
        results.push(json!({
            "type": "message_delta",
            "delta": {"stop_reason": convert_finish_reason(finish.as_str())},
            "usage": final_usage
        }));
        results.push(json!({"type": "message_stop"}));
    }

    if results.is_empty() {
        None
    } else {
        Some(results)
    }
}

/// Non-streaming Kiro → Claude (`kiroToClaudeNonStreaming` asal).
/// KiroExecutor only produces a stream, so this is a defensive helper for
/// any non-streaming caller that hands us an aggregated OpenAI-shaped
/// completion.
pub fn kiro_to_claude_non_streaming(data: &Value) -> Value {
    let mut content: Vec<Value> = Vec::new();
    let choice = data
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first());
    let empty_msg = json!({});
    let message = choice.and_then(|c| c.get("message")).unwrap_or(&empty_msg);

    if let Some(c) = message.get("content").filter(|v| js_truthy(v)) {
        content.push(json!({"type": "text", "text": c.clone()}));
    }
    if let Some(tool_calls) = message.get("tool_calls").and_then(|t| t.as_array()).cloned() {
        for tc in &tool_calls {
            let arguments = tc.get("function").and_then(|f| f.get("arguments"));
            let mut input = json!({});
            match arguments {
                Some(Value::String(s)) => {
                    if let Ok(parsed) = serde_json::from_str::<Value>(s) {
                        input = parsed;
                    }
                }
                Some(v) if js_truthy(v) => input = v.clone(),
                _ => {}
            }
            let id = match tc.get("id").filter(|v| js_truthy(v)) {
                Some(v) => v.clone(),
                None => Value::String(format!("toolu_{}", now_unix_ms())),
            };
            let func_name = tc.get("function").and_then(|f| f.get("name"));
            content.push(json!({
                "type": "tool_use",
                "id": id,
                "name": restore_tool_name_from_data(data, func_name),
                "input": input
            }));
        }
    }

    let empty_usage = json!({});
    let usage = data.get("usage").unwrap_or(&empty_usage);
    let finish_reason = choice
        .and_then(|c| c.get("finish_reason"))
        .and_then(|v| v.as_str())
        .unwrap_or("stop");

    let mut usage_obj = Map::new();
    usage_obj.insert("input_tokens".to_string(), json!(token_num(usage.get("prompt_tokens"))));
    usage_obj.insert(
        "output_tokens".to_string(),
        json!(token_num(usage.get("completion_tokens"))),
    );
    // Same cache preservation as the streaming path above.
    let cache_read = match usage.get("cache_read_input_tokens") {
        Some(v) if !v.is_null() => Some(v.clone()),
        _ => usage
            .get("prompt_tokens_details")
            .and_then(|d| d.get("cached_tokens"))
            .cloned(),
    };
    if let Some(v) = cache_read.filter(|v| v.is_number()) {
        usage_obj.insert("cache_read_input_tokens".to_string(), v);
    }
    let cache_creation = match usage.get("cache_creation_input_tokens") {
        Some(v) if !v.is_null() => Some(v.clone()),
        _ => usage
            .get("prompt_tokens_details")
            .and_then(|d| d.get("cache_creation_tokens"))
            .cloned(),
    };
    if let Some(v) = cache_creation.filter(|v| v.is_number()) {
        usage_obj.insert("cache_creation_input_tokens".to_string(), v);
    }

    json!({
        "id": format!("msg_{}", now_unix_ms()),
        "type": "message",
        "role": "assistant",
        "content": content,
        "model": data.get("model").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|s| s.to_string()).unwrap_or_else(|| "kiro".to_string()),
        "stop_reason": convert_finish_reason(Some(finish_reason)),
        "usage": Value::Object(usage_obj)
    })
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.KIRO, FORMATS.CLAUDE, null, kiroToClaudeResponse)`.
pub fn register_kiro_claude_response() {
    crate::open_sse_translator::register_response(
        FORMATS::KIRO,
        FORMATS::CLAUDE,
        kiro_to_claude_response,
    );
}
