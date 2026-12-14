//! port dari 9router `open-sse/utils/bypassHandler.js` — 1:1.
//!
//! ponytail (jujur): `services/provider.js` (`detectFormat`) belum terport
//! di worktree ini, jadi deteksi format direplikasi lokal di
//! [`detect_format`] dengan logika persis asal (terverifikasi baris-per-
//! baris terhadap `provider.js:35-112`); bila `provider.rs` landing, fungsi
//! lokal ini diganti delegasi satu baris. `SKIP_PATTERNS` dibaca dari
//! `config/runtimeConfig.js` asal — file config Rust saat ini belum
//! mengekspornya, jadi nilainya ditulis di sini persis asal dengan rujukan.
//! `translateResponse`/`initState` memakai `crate::open_sse_translator`
//! yang sudah terdaftar (chunk null di JS = `Value::Null` di Rust);
//! `formatSSE` dari `crate::open_sse_utils_stream_helpers`. Respons HTTP
//! (`new Response(...)`) direpresentasikan sebagai
//! [`BypassHttpResponse`] { status, headers, body } agar pemanggil bisa
//! memetakannya ke `axum::Response` tanpa mengarang bentuk baru.

#![allow(dead_code)]

use serde_json::{json, Value};

use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::{init_state, translate_response};
use crate::open_sse_utils_stream_helpers::format_sse;

/// `SKIP_PATTERNS` asal (`config/runtimeConfig.js:158-160`).
pub const SKIP_PATTERNS: &[&str] = &["Please write a 5-10 word title for the following conversation:"];

/// `DEFAULT_BYPASS_TEXT` asal.
const DEFAULT_BYPASS_TEXT: &str = "CLI Command Execution: Clear Terminal";

/// Respons HTTP asal `new Response(body, { headers })`: status selalu 200.
#[derive(Debug, Clone, PartialEq)]
pub struct BypassHttpResponse {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: String,
}

/// Hasil `handleBypassRequest` asal: `{ success: true, response }`.
#[derive(Debug, Clone, PartialEq)]
pub struct BypassResult {
    pub success: bool,
    pub response: BypassHttpResponse,
}

/// `detectFormat(body)` asal (`services/provider.js:35-`) — port lokal
/// persis (lihat doc modul).
pub fn detect_format(body: &Value) -> String {
    let get = |key: &str| body.get(key);
    let truthy = |key: &str| -> bool {
        match get(key) {
            Some(Value::Null) | None => false,
            Some(Value::Bool(b)) => *b,
            Some(Value::String(s)) => !s.is_empty(),
            Some(Value::Array(a)) => !a.is_empty(),
            Some(Value::Object(o)) => !o.is_empty(),
            Some(_) => true,
        }
    };

    // OpenAI Responses API: has input (array or string) instead of messages[]
    if (get("input").is_some_and(|v| v.is_array() || v.is_string())) && get("messages").is_none() {
        return "openai-responses".to_string();
    }

    // Antigravity format: Gemini wrapped in body.request
    if get("request").and_then(|r| r.get("contents")).is_some() && truthy("userAgent")
        && get("userAgent").and_then(Value::as_str) == Some("antigravity") {
        return "antigravity".to_string();
    }

    // Gemini format: has contents array
    if get("contents").is_some_and(|c| c.is_array()) {
        return "gemini".to_string();
    }

    // OpenAI-specific indicators (check BEFORE Claude)
    if truthy("stream_options")
        || truthy("response_format")
        || get("logprobs").is_some()
        || get("top_logprobs").is_some()
        || get("n").is_some()
        || get("presence_penalty").is_some()
        || get("frequency_penalty").is_some()
        || truthy("logit_bias")
        || truthy("user") {
        return "openai".to_string();
    }

    // Claude format: messages with content as array of objects with type
    if let Some(messages) = get("messages").and_then(Value::as_array) {
        let first_msg = messages.first();
        if let Some(content) = first_msg.and_then(|m| m.get("content")).and_then(Value::as_array) {
            let first_content = content.first();
            let model_has_slash = get("model").and_then(Value::as_str).is_some_and(|m| m.contains('/'));
            if first_content.and_then(|c| c.get("type")).and_then(Value::as_str) == Some("text") && !model_has_slash {
                // Could be Claude or OpenAI multimodal
                if truthy("system") || truthy("anthropic_version") {
                    return "claude".to_string();
                }
                let has_claude_image = content.iter().any(|c| {
                    c.get("type").and_then(Value::as_str) == Some("image")
                        && c.get("source").and_then(|s| s.get("type")).and_then(Value::as_str) == Some("base64")
                });
                let has_openai_image = content.iter().any(|c| {
                    c.get("type").and_then(Value::as_str) == Some("image_url")
                        && c.get("image_url").and_then(|i| i.get("url")).is_some()
                });
                if has_claude_image {
                    return "claude".to_string();
                }
                if has_openai_image {
                    return "openai".to_string();
                }

                // If still unclear, check for tool format
                let has_claude_tool = content.iter().any(|c| {
                    matches!(c.get("type").and_then(Value::as_str), Some("tool_use") | Some("tool_result"))
                });
                if has_claude_tool {
                    return "claude".to_string();
                }
            }
        }

        // If content is string, it's likely OpenAI (Claude also supports this)
        if get("system").is_some() || truthy("anthropic_version") {
            return "claude".to_string();
        }
    }

    // Default to OpenAI format
    "openai".to_string()
}

fn get_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter(|c| c.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|c| c.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/**
 * Check for bypass patterns - return fake response without calling provider
 * Only works for Claude CLI requests
 */
pub fn handle_bypass_request(
    body: &Value,
    model: &str,
    user_agent: &str,
    cc_filter_naming: bool,
) -> Option<BypassResult> {
    if !user_agent.contains("claude-cli") {
        return None;
    }
    let messages = body.get("messages").and_then(Value::as_array)?;
    if messages.is_empty() {
        return None;
    }

    let mut should_bypass = false;
    let mut naming_bypass = false;

    // Pattern 1: Title extraction (assistant message = "{")
    if let Some(last_msg) = messages.last() {
        if last_msg.get("role").and_then(Value::as_str) == Some("assistant") {
            let first_text = last_msg
                .get("content")
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(|c| c.get("text"))
                .and_then(Value::as_str);
            if first_text == Some("{") {
                should_bypass = true;
            }
        }
    }

    // Pattern 2: Warmup
    if !should_bypass {
        let first_text = get_text(messages.first().and_then(|m| m.get("content")));
        if first_text == "Warmup" {
            should_bypass = true;
        }
    }

    // Pattern 3: Count
    if !should_bypass && messages.len() == 1
        && messages[0].get("role").and_then(Value::as_str) == Some("user") {
        let first_text = get_text(messages[0].get("content"));
        if first_text == "count" {
            should_bypass = true;
        }
    }

    // Pattern 4: Skip patterns
    if !should_bypass && !SKIP_PATTERNS.is_empty() {
        let user_text = messages
            .iter()
            .filter(|m| m.get("role").and_then(Value::as_str) == Some("user"))
            .map(|m| get_text(m.get("content")))
            .collect::<Vec<_>>()
            .join(" ");
        if SKIP_PATTERNS.iter().any(|p| user_text.contains(p)) {
            should_bypass = true;
        }
    }

    // Pattern 5: CC naming request (topic title extraction by Claude Code CLI)
    // Claude format: system is top-level body.system field, not inside messages
    if !should_bypass && cc_filter_naming {
        let system_from_messages = messages
            .iter()
            .find(|m| m.get("role").and_then(Value::as_str) == Some("system"))
            .map(|m| get_text(m.get("content")))
            .unwrap_or_default();
        let system_from_body = match body.get("system") {
            Some(Value::Array(blocks)) => blocks
                .iter()
                .filter(|s| s.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|s| s.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join(" "),
            Some(Value::String(s)) => s.clone(),
            _ => String::new(),
        };
        let system_text = if !system_from_messages.is_empty() { system_from_messages } else { system_from_body };
        if system_text.contains("isNewTopic") {
            should_bypass = true;
            naming_bypass = true;
        }
    }

    if !should_bypass {
        return None;
    }

    let source_format = detect_format(body);
    let stream = body.get("stream").map(|v| !matches!(v, Value::Bool(false))).unwrap_or(true);

    // For naming bypass, generate title from user message
    if naming_bypass {
        let user_text = messages
            .iter()
            .find(|m| m.get("role").and_then(Value::as_str) == Some("user"))
            .map(|m| get_text(m.get("content")))
            .unwrap_or_default();
        let trimmed = user_text.trim();
        let title = trimmed.split_whitespace().take(3).collect::<Vec<_>>().join(" ");
        let naming_text = serde_json::to_string(&json!({"isNewTopic": true, "title": title})).unwrap_or_default();
        return Some(if stream {
            create_streaming_response(&source_format, model, Some(&naming_text))
        } else {
            create_non_streaming_response(&source_format, model, Some(&naming_text))
        });
    }

    Some(if stream {
        create_streaming_response(&source_format, model, None)
    } else {
        create_non_streaming_response(&source_format, model, None)
    })
}

/**
 * Create OpenAI standard format response
 */
fn create_openai_response(model: &str, text: Option<&str>) -> Value {
    let text = text.unwrap_or(DEFAULT_BYPASS_TEXT);
    let ms = now_ms();
    json!({
        "id": format!("chatcmpl-{ms}"),
        "object": "chat.completion",
        "created": (ms / 1000) as u64,
        "model": model,
        "choices": [{
            "index": 0,
            "message": {
                "role": "assistant",
                "content": text,
            },
            "finish_reason": "stop",
        }],
        "usage": {
            "prompt_tokens": 1,
            "completion_tokens": 1,
            "total_tokens": 2,
        },
    })
}

fn json_response(body: &Value) -> BypassResult {
    BypassResult {
        success: true,
        response: BypassHttpResponse {
            status: 200,
            headers: vec![
                ("Content-Type", "application/json".to_string()),
                ("Access-Control-Allow-Origin", "*".to_string()),
            ],
            body: serde_json::to_string(body).unwrap_or_default(),
        },
    }
}

/**
 * Create non-streaming response with translation
 * Use translator to convert OpenAI → sourceFormat
 */
fn create_non_streaming_response(source_format: &str, model: &str, text: Option<&str>) -> BypassResult {
    // JS: static imports di translator/index.js mendaftarkan pair saat modul
    // dimuat. Padanan Rust: init_translators() idempoten (insert overwrite
    // fn pointer yang sama), dipanggil di sini agar jalur bypass tidak
    // bergantung pada pemanggil yang ingat menginisialisasi registry.
    crate::open_sse_translator::init_translators();
    let openai_response = create_openai_response(model, text);

    // If sourceFormat is OpenAI, return directly
    if source_format == FORMATS::OPENAI {
        return json_response(&openai_response);
    }

    // Use translator to convert: simulate streaming then collect all chunks
    let mut state = init_state(source_format);
    state.model = Some(model.to_string());

    let openai_chunks = create_openai_streaming_chunks(&openai_response);
    let mut all_translated: Vec<Value> = Vec::new();

    for chunk in &openai_chunks {
        let translated = translate_response(FORMATS::OPENAI, source_format, chunk, &mut state);
        all_translated.extend(translated);
    }

    // Flush remaining (chunk null di JS = Value::Null)
    let flushed = translate_response(FORMATS::OPENAI, source_format, &Value::Null, &mut state);
    all_translated.extend(flushed);

    // For non-streaming, merge all chunks into final response
    let final_response = merge_chunks_to_response(&all_translated, source_format);

    json_response(&final_response)
}

/**
 * Create streaming response with translation
 * Use translator to convert OpenAI chunks → sourceFormat
 */
fn create_streaming_response(source_format: &str, model: &str, text: Option<&str>) -> BypassResult {
    crate::open_sse_translator::init_translators();
    let openai_response = create_openai_response(model, text);
    let mut state = init_state(source_format);
    state.model = Some(model.to_string());

    // Create OpenAI streaming chunks
    let openai_chunks = create_openai_streaming_chunks(&openai_response);

    // Translate each chunk to sourceFormat using translator
    let mut translated_chunks: Vec<String> = Vec::new();

    for chunk in &openai_chunks {
        let translated = translate_response(FORMATS::OPENAI, source_format, chunk, &mut state);
        for item in &translated {
            if item.is_null() {
                // JS: formatSSE(item...) tetap dipanggil untuk item non-null saja
                // karena loop asal menjaga `translated?.length > 0` dan item
                // null tidak ada di Vec<Value> Rust; null diteruskan sebagai
                // Null dan di-skip di sini agar setara.
                continue;
            }
            translated_chunks.push(format_sse(Some(item), source_format));
        }
    }

    // Flush remaining events
    let flushed = translate_response(FORMATS::OPENAI, source_format, &Value::Null, &mut state);
    for item in &flushed {
        if item.is_null() {
            continue;
        }
        translated_chunks.push(format_sse(Some(item), source_format));
    }

    // Add [DONE]
    translated_chunks.push("data: [DONE]\n\n".to_string());

    BypassResult {
        success: true,
        response: BypassHttpResponse {
            status: 200,
            headers: vec![
                ("Content-Type", "text/event-stream".to_string()),
                ("Cache-Control", "no-cache".to_string()),
                ("Connection", "keep-alive".to_string()),
                ("Access-Control-Allow-Origin", "*".to_string()),
            ],
            body: translated_chunks.join(""),
        },
    }
}

/**
 * Merge translated chunks into final response object (for non-streaming)
 * Takes the last complete chunk as the final response
 */
fn merge_chunks_to_response(chunks: &[Value], source_format: &str) -> Value {
    if chunks.is_empty() {
        return create_openai_response("unknown", None);
    }

    // For most formats, the last chunk before done contains the complete response
    // Find the most complete chunk (usually the last one with content)
    let mut final_chunk = chunks[chunks.len() - 1].clone();

    // For Claude format, find the message_stop or final message
    if source_format == FORMATS::CLAUDE {
        let has_message_stop = chunks.iter().any(|c| c.get("type").and_then(Value::as_str) == Some("message_stop"));
        if has_message_stop {
            // Reconstruct complete message from chunks
            let content_delta = chunks.iter().find(|c| c.get("type").and_then(Value::as_str) == Some("content_block_delta"));
            let _ = content_delta; // asal membaca lalu tidak memakainya selain keberadaan
            let message_delta = chunks.iter().find(|c| c.get("type").and_then(Value::as_str) == Some("message_delta"));
            let message_start = chunks.iter().find(|c| c.get("type").and_then(Value::as_str) == Some("message_start"));

            if let Some(message_start) = message_start {
                if let Some(message) = message_start.get("message") {
                    final_chunk = message.clone();
                    // message_start.usage has input + cache; message_delta.usage has the
                    // final output_tokens. Merge so cache survives (delta omits it).
                    let start_usage = message.get("usage");
                    let delta_usage = message_delta.and_then(|d| d.get("usage"));
                    if start_usage.is_some() || delta_usage.is_some() {
                        let mut usage = serde_json::Map::new();
                        if let Some(u) = start_usage.and_then(Value::as_object) {
                            for (k, v) in u {
                                usage.insert(k.clone(), v.clone());
                            }
                        }
                        if let Some(u) = delta_usage.and_then(Value::as_object) {
                            for (k, v) in u {
                                usage.insert(k.clone(), v.clone());
                            }
                        }
                        if let Some(v) = start_usage.and_then(|u| u.get("cache_read_input_tokens")) {
                            if !v.is_null() {
                                usage.insert("cache_read_input_tokens".to_string(), v.clone());
                            }
                        }
                        if let Some(v) = start_usage.and_then(|u| u.get("cache_creation_input_tokens")) {
                            if !v.is_null() {
                                usage.insert("cache_creation_input_tokens".to_string(), v.clone());
                            }
                        }
                        if let Some(v) = start_usage.and_then(|u| u.get("input_tokens")) {
                            if !v.is_null() {
                                usage.insert("input_tokens".to_string(), v.clone());
                            }
                        }
                        if let Some(obj) = final_chunk.as_object_mut() {
                            obj.insert("usage".to_string(), Value::Object(usage));
                        }
                    }
                }
            }
        }
    }

    final_chunk
}

/**
 * Create OpenAI streaming chunks from complete response
 */
fn create_openai_streaming_chunks(complete_response: &Value) -> Vec<Value> {
    let id = complete_response.get("id").cloned().unwrap_or(Value::Null);
    let created = complete_response.get("created").cloned().unwrap_or(Value::Null);
    let model = complete_response.get("model").cloned().unwrap_or(Value::Null);
    let content = complete_response
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .cloned()
        .unwrap_or(Value::Null);
    let usage = complete_response.get("usage").cloned().unwrap_or(Value::Null);

    vec![
        // Chunk with content
        json!({
            "id": id,
            "object": "chat.completion.chunk",
            "created": created,
            "model": model,
            "choices": [{
                "index": 0,
                "delta": {
                    "role": "assistant",
                    "content": content,
                },
                "finish_reason": Value::Null,
            }],
        }),
        // Final chunk with finish_reason
        json!({
            "id": id,
            "object": "chat.completion.chunk",
            "created": created,
            "model": model,
            "choices": [{
                "index": 0,
                "delta": {},
                "finish_reason": "stop",
            }],
            "usage": usage,
        }),
    ]
}

pub fn module_name() -> &'static str {
    "open-sse/utils/bypassHandler.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_claude_cli_never_bypasses() {
        let body = json!({"messages": [{"role": "user", "content": "Warmup"}]});
        assert!(handle_bypass_request(&body, "m", "curl/1.0", false).is_none());
        assert!(handle_bypass_request(&body, "m", "claude-cli/2.0", false).is_some());
    }

    #[test]
    fn warmup_and_count_patterns() {
        let warmup = json!({"messages": [{"role": "user", "content": "Warmup"}]});
        let result = handle_bypass_request(&warmup, "m", "claude-cli/2.0", false).expect("bypass");
        assert!(result.success);
        assert!(result.response.body.contains("[DONE]"));

        let count = json!({"messages": [{"role": "user", "content": "count"}], "stream": false});
        let result = handle_bypass_request(&count, "m", "claude-cli/2.0", false).expect("bypass");
        assert!(result.response.body.contains("CLI Command Execution"));

        let other = json!({"messages": [{"role": "user", "content": "hello there"}]});
        assert!(handle_bypass_request(&other, "m", "claude-cli/2.0", false).is_none());
    }

    #[test]
    fn naming_bypass_extracts_title() {
        let body = json!({
            "system": "You generate titles. isNewTopic handling",
            "messages": [{"role": "user", "content": "Fix login bug today please"}],
        });
        let result = handle_bypass_request(&body, "m", "claude-cli/2.0", true).expect("bypass");
        assert!(result.response.body.contains("Fix login bug"));
        // Di dalam text_delta Claude, JSON namingText ter-escape `\"` —
        // sama seperti JS (payload SSE membawa string JSON sebagai text).
        assert!(result.response.body.contains("\\\"isNewTopic\\\":true"));
    }

    #[test]
    fn detect_format_basics() {
        assert_eq!(detect_format(&json!({"contents": []})), "gemini");
        assert_eq!(detect_format(&json!({"input": "hi"})), "openai-responses");
        assert_eq!(detect_format(&json!({"messages": [{"role": "user", "content": "hi"}], "system": "s"})), "claude");
        assert_eq!(detect_format(&json!({"messages": [{"role": "user", "content": "hi"}]})), "openai");
    }
}
