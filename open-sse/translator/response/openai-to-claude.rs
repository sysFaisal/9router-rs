//! Port dari 9router `open-sse/translator/response/openai-to-claude.js`.
//! Translator: OpenAI Chat Completions chunks -> Claude stream chunks.
//! Mapping nama JS->Rust: `openaiToClaudeResponse` ->
//! `open_ai_to_claude_response`, `sanitizeToolArgs` -> `sanitize_tool_args`,
//! `sanitizeReadArgs` -> `sanitize_read_args`, `isValidPdfPagesArg` ->
//! `is_valid_pdf_pages_arg`, `stopThinkingBlock` -> `stop_thinking_block`,
//! `stopTextBlock` -> `stop_text_block`, `convertFinishReason` (lokal) ->
//! `from_open_ai_finish(.., FORMATS::CLAUDE)` langsung.
//!
//! State: field base memakai [`TranslatorState`]; field pair-spesifik
//! (`messageStartSent`, `nextBlockIndex`, `thinkingBlockIndex`,
//! `textBlockIndex`, `textBlockClosed`, `toolArgBuffers`) disimpan di
//! `extra` dengan nama JS apa adanya (keputusan koordinator; lihat
//! `extra_get`/`extra_set`). `state.toolCalls` di Rust berupa
//! `HashMap<i64, Value>`, sehingga urutan iterasi saat finish diurutkan
//! berdasarkan `blockIndex` naik agar identik dengan urutan insert Map JS
//! (blockIndex monoton naik per tool call baru).

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::open_sse_translator::concerns_finish_reason::from_open_ai_finish;
use crate::open_sse_translator::concerns_reasoning::extract_reasoning_text;
use crate::open_sse_translator::formats::gemini::extract_text_content;
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{CLAUDE_BLOCK, MODEL_FALLBACK, ROLE};
use crate::open_sse_translator::TranslatorState;

// Legacy "proxy_" prefix used by older request translators. Response strips it
// defensively so tool names from such turns resolve back (e.g. proxy_Read → Read
// for arg sanitization). Current request translator emits no prefix ("") — strip
// is then a no-op. Kept intentionally; do NOT couple to request's empty prefix.
const CLAUDE_OAUTH_TOOL_PREFIX: &str = "proxy_";

fn now_unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `typeof v === "number" ? v : 0`.
fn token_num(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(0),
        _ => 0,
    }
}

/// Truthiness JS atas `Value` (`null`/false/0/"" falsy; sisanya truthy).
fn is_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `state.<key> != null` untuk field ekstra bertipe bool (undefined/null falsy).
fn extra_flag(state: &TranslatorState, key: &str) -> bool {
    state
        .extra_get(key)
        .is_some_and(|v| v.as_bool().unwrap_or(false))
}

/// `state.nextBlockIndex++` (undefined pada state segar dianggap 0 oleh LHS
/// JS yang sudah diinisialisasi cabang message_start; aman untuk dipakai
/// sebelum itu lewat default 0 dan tulis-balik).
fn next_block_index(state: &mut TranslatorState) -> i64 {
    let v = state
        .extra_get("nextBlockIndex")
        .and_then(|x| x.as_i64())
        .unwrap_or(0);
    state.extra_set("nextBlockIndex", json!(v + 1));
    v
}

/// `isValidPdfPagesArg(filePath, pages)` lokal asal.
fn is_valid_pdf_pages_arg(file_path: Option<&Value>, pages: Option<&Value>) -> bool {
    let path_ok = file_path
        .and_then(|v| v.as_str())
        .is_some_and(|s| s.to_lowercase().ends_with(".pdf"));
    let pages_ok = pages
        .and_then(|v| v.as_str())
        .is_some_and(|s| is_valid_pdf_pages_str(s));
    path_ok && pages_ok
}

/// `/^\d+(?:-\d+)?$/` — tanpa dependensi regex baru.
fn is_valid_pdf_pages_str(s: &str) -> bool {
    let (first, rest) = match s.split_once('-') {
        Some((a, b)) => (a, Some(b)),
        None => (s, None),
    };
    if first.is_empty() || !first.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    match rest {
        None => true,
        Some(r) => !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()) && !s[1..].contains('-'),
    }
}

/// `sanitizeReadArgs(args)` lokal asal — mutasi in-place mempertahankan
/// urutan key (insert serde_json preserve_order menempel di akhir untuk
/// key baru; clean byte untuk key yang sudah ada).
fn sanitize_read_args(args: &mut Value) {
    // typeof args.limit === "string" && /^\d+$/.test(args.limit)
    let limit_num: Option<i64> = match args.get("limit") {
        Some(Value::String(s))
            if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) =>
        {
            s.parse::<i64>().ok()
        }
        _ => None,
    };
    if let Some(n) = limit_num {
        if let Value::Object(o) = args {
            o.insert("limit".to_string(), json!(n));
        }
    }
    let offset_num: Option<i64> = match args.get("offset") {
        Some(Value::String(s)) => {
            // /^-?\d+$/
            let digits = s.strip_prefix('-').unwrap_or(s);
            if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                s.parse::<i64>().ok()
            } else {
                None
            }
        }
        _ => None,
    };
    if let Some(n) = offset_num {
        if let Value::Object(o) = args {
            o.insert("offset".to_string(), json!(n));
        }
    }

    let limit_val = args.get("limit").cloned();
    if let Some(Value::Number(n)) = &limit_val {
        let v = n.as_f64().unwrap_or(f64::MAX);
        if v > 2000.0 {
            if let Value::Object(o) = args {
                o.insert("limit".to_string(), json!(2000));
            }
        } else if v < 1.0 {
            if let Value::Object(o) = args {
                o.remove("limit");
            }
        }
    }
    let offset_val = args.get("offset").cloned();
    if let Some(Value::Number(n)) = &offset_val {
        if n.as_f64().unwrap_or(f64::MAX) < 0.0 {
            if let Value::Object(o) = args {
                o.insert("offset".to_string(), json!(0));
            }
        }
    }

    let has_pages = args.get("pages").is_some_and(|p| !p.is_null() || args.as_object().is_some_and(|o| o.contains_key("pages")));
    if has_pages && !is_valid_pdf_pages_arg(args.get("file_path"), args.get("pages")) {
        if let Value::Object(o) = args {
            o.remove("pages");
        }
    }
}

/// Sanitize tool call arguments to fix bad params from non-Anthropic models
/// (`sanitizeToolArgs` lokal asal).
fn sanitize_tool_args(tool_name: &str, args_json: &str) -> String {
    match serde_json::from_str::<Value>(args_json) {
        Ok(mut args) => {
            let name = tool_name
                .strip_prefix(CLAUDE_OAUTH_TOOL_PREFIX)
                .unwrap_or(tool_name);
            if name == "Read" {
                sanitize_read_args(&mut args);
            }
            serde_json::to_string(&args).unwrap_or_else(|_| args_json.to_string())
        }
        Err(_) => args_json.to_string(),
    }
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

/// Convert OpenAI stream chunk to Claude format (`openaiToClaudeResponse` asal).
pub fn open_ai_to_claude_response(
    chunk: &Value,
    state: &mut TranslatorState,
) -> Option<Vec<Value>> {
    if chunk.is_null() {
        return None;
    }
    let choices = chunk.get("choices").and_then(|c| c.as_array())?;
    let choice = choices.first()?;
    if !is_truthy(choice) {
        return None;
    }

    let mut results: Vec<Value> = Vec::new();
    let delta = choice.get("delta").cloned().unwrap_or(Value::Null);

    // Track usage from OpenAI chunk if available
    if chunk
        .get("usage")
        .is_some_and(|u| u.is_object() || u.is_array())
    {
        let usage = chunk.get("usage").unwrap();
        let prompt_tokens = token_num(usage.get("prompt_tokens"));
        let output_tokens = token_num(usage.get("completion_tokens"));

        // Extract cache tokens from prompt_tokens_details
        let details = usage.get("prompt_tokens_details");
        let cached_tokens = details.and_then(|d| d.get("cached_tokens"));
        let cache_creation_tokens = details.and_then(|d| d.get("cache_creation_tokens"));
        let cache_read_tokens = token_num(cached_tokens);
        let cache_create_tokens = token_num(cache_creation_tokens);

        // input_tokens = prompt_tokens - cached_tokens - cache_creation_tokens
        // Because OpenAI's prompt_tokens includes all prompt-side tokens
        let input_tokens = prompt_tokens - cache_read_tokens - cache_create_tokens;

        let mut usage_obj = Map::new();
        usage_obj.insert("input_tokens".to_string(), json!(input_tokens));
        usage_obj.insert("output_tokens".to_string(), json!(output_tokens));

        // Add cache_read_input_tokens if present
        if cache_read_tokens > 0 {
            usage_obj.insert(
                "cache_read_input_tokens".to_string(),
                json!(cache_read_tokens),
            );
        }

        // Add cache_creation_input_tokens if present
        if cache_create_tokens > 0 {
            usage_obj.insert(
                "cache_creation_input_tokens".to_string(),
                json!(cache_create_tokens),
            );
        }
        state.usage = Some(Value::Object(usage_obj));

        // Note: completion_tokens_details.reasoning_tokens is already included in output_tokens
        // No need to add separately as Claude expects total output_tokens
    }

    // First chunk - ALWAYS send message_start first
    if !extra_flag(state, "messageStartSent") {
        state.extra_set("messageStartSent", json!(true));
        let replaced = chunk
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.replacen("chatcmpl-", "", 1));
        let mut message_id = replaced.unwrap_or_default();
        if message_id.is_empty() {
            message_id = format!("msg_{}", now_unix_ms());
        }
        if message_id.is_empty() || message_id == "chat" || message_id.len() < 8 {
            let fallback = chunk
                .get("extend_fields")
                .and_then(|e| e.get("requestId"))
                .filter(|v| is_truthy(v))
                .cloned()
                .or_else(|| {
                    chunk
                        .get("extend_fields")
                        .and_then(|e| e.get("traceId"))
                        .filter(|v| is_truthy(v))
                        .cloned()
                });
            message_id = match fallback {
                Some(Value::String(s)) => s,
                Some(other) => other.to_string(),
                None => format!("msg_{}", now_unix_ms()),
            };
        }
        state.message_id = Some(message_id.clone());
        state.model = Some(
            chunk
                .get("model")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .unwrap_or_else(|| MODEL_FALLBACK.to_string()),
        );
        state.extra_set("nextBlockIndex", json!(0));

        let mut message = Map::new();
        message.insert("id".to_string(), Value::from(message_id));
        message.insert("type".to_string(), json!("message"));
        message.insert("role".to_string(), Value::from(ROLE::ASSISTANT));
        message.insert(
            "model".to_string(),
            Value::from(state.model.clone().unwrap_or_default()),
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

    // Handle reasoning (thinking) across vendor shapes - GLM/DeepSeek/Qwen/MiniMax/etc.
    let reasoning_content = extract_reasoning_text(&delta);
    if !reasoning_content.is_empty() {
        stop_text_block(state, &mut results);

        if !state.thinking_block_started {
            let idx = next_block_index(state);
            state.extra_set("thinkingBlockIndex", json!(idx));
            state.thinking_block_started = true;
            results.push(json!({
                "type": "content_block_start",
                "index": idx,
                "content_block": {"type": CLAUDE_BLOCK::THINKING, "thinking": ""}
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

    // Handle regular content
    let content_val = delta.get("content").cloned().unwrap_or(Value::Null);
    let text_content = extract_text_content(&content_val, None);
    if !text_content.is_empty() {
        stop_thinking_block(state, &mut results);

        if !state.text_block_started {
            let idx = next_block_index(state);
            state.extra_set("textBlockIndex", json!(idx));
            state.text_block_started = true;
            state.extra_set("textBlockClosed", json!(false));
            results.push(json!({
                "type": "content_block_start",
                "index": idx,
                "content_block": {"type": CLAUDE_BLOCK::TEXT, "text": ""}
            }));
        }

        let text_index = state
            .extra_get("textBlockIndex")
            .cloned()
            .unwrap_or(Value::Null);
        results.push(json!({
            "type": "content_block_delta",
            "index": text_index,
            "delta": {"type": "text_delta", "text": text_content}
        }));
    }

    // Tool calls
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

            // GLM/fireworks repeats id+null-name on every arg chunk; open block once per idx
            if tc.get("id").is_some_and(|v| is_truthy(v)) && !state.tool_calls.contains_key(&idx) {
                stop_thinking_block(state, &mut results);
                stop_text_block(state, &mut results);

                let tool_block_index = next_block_index(state);
                let tool_id = tc.get("id").cloned().unwrap_or(Value::Null);
                let tool_name_raw = tc
                    .get("function")
                    .and_then(|f| f.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();

                let mut info = Map::new();
                info.insert("id".to_string(), tool_id.clone());
                info.insert("name".to_string(), Value::from(tool_name_raw.clone()));
                info.insert("blockIndex".to_string(), json!(tool_block_index));
                state.tool_calls.insert(idx, Value::Object(info));

                // Strip prefix from tool name for response
                let tool_name = tool_name_raw
                    .strip_prefix(CLAUDE_OAUTH_TOOL_PREFIX)
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| tool_name_raw.clone());

                results.push(json!({
                    "type": "content_block_start",
                    "index": tool_block_index,
                    "content_block": {
                        "type": CLAUDE_BLOCK::TOOL_USE,
                        "id": tool_id,
                        "name": tool_name,
                        "input": {}
                    }
                }));
            }

            if tc
                .get("function")
                .and_then(|f| f.get("arguments"))
                .is_some_and(|a| is_truthy(a))
            {
                if state.tool_calls.contains_key(&idx) {
                    // Buffer args instead of streaming — sanitize at finish to fix bad params
                    let fragment = tc
                        .get("function")
                        .and_then(|f| f.get("arguments"))
                        .and_then(|a| a.as_str())
                        .map(|s| s.to_string())
                        .unwrap_or_default();
                    // state.toolArgBuffers (Map idx -> string) disimpan sebagai
                    // object JSON di extra dengan key String(idx) — representasi
                    // deterministik untuk Map i64->String pada state ini.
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

    // Finish
    let finish_reason = choice
        .get("finish_reason")
        .cloned()
        .filter(|v| is_truthy(v));
    if let Some(finish) = finish_reason {
        stop_thinking_block(state, &mut results);
        stop_text_block(state, &mut results);

        // Urutan Map JS = insert order; blockIndex monoton naik mengikuti
        // insert order tool call baru, jadi sort blockIndex meniru asal.
        let mut tools: Vec<(i64, i64, Value)> = state
            .tool_calls
            .iter()
            .map(|(idx, info)| {
                let block_idx = info
                    .get("blockIndex")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(i64::MAX);
                (*idx, (block_idx, info.clone()))
            })
            .collect::<Vec<(i64, (i64, Value))>>()
            .into_iter()
            .map(|(idx, (b, info))| (idx, b, info))
            .collect::<Vec<(i64, i64, Value)>>();
        tools.sort_by_key(|(_, b, _)| *b);

        let buffers_snapshot: Map<String, Value> = match state.extra_get("toolArgBuffers") {
            Some(Value::Object(o)) => o.clone(),
            _ => Map::new(),
        };

        for (idx, _block_idx, tool_info) in &tools {
            // Emit buffered + sanitized args as single delta before stop
            let buffered = buffers_snapshot
                .get(&idx.to_string())
                .and_then(|v| v.as_str());
            if let Some(buffered) = buffered.filter(|s| !s.is_empty()) {
                let name = tool_info
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let sanitized = sanitize_tool_args(name, buffered);
                results.push(json!({
                    "type": "content_block_delta",
                    "index": tool_info.get("blockIndex").cloned().unwrap_or(Value::Null),
                    "delta": {"type": "input_json_delta", "partial_json": sanitized}
                }));
            }
            results.push(json!({
                "type": "content_block_stop",
                "index": tool_info.get("blockIndex").cloned().unwrap_or(Value::Null)
            }));
        }

        // Mark finish for later usage injection in stream.js
        state.finish_reason = finish.as_str().map(|s| s.to_string());

        // Use tracked usage (will be estimated in stream.js if not valid)
        let final_usage = state
            .usage
            .clone()
            .unwrap_or_else(|| json!({"input_tokens": 0, "output_tokens": 0}));
        results.push(json!({
            "type": "message_delta",
            "delta": {"stop_reason": from_open_ai_finish(finish.as_str(), FORMATS::CLAUDE)},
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

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.OPENAI, FORMATS.CLAUDE, null, openaiToClaudeResponse)`.
pub fn register_openai_claude_response() {
    crate::open_sse_translator::register_response(
        FORMATS::OPENAI,
        FORMATS::CLAUDE,
        open_ai_to_claude_response,
    );
}
