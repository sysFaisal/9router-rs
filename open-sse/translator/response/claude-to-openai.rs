//! Port dari 9router `open-sse/translator/response/claude-to-openai.js`.
//! Translator: Claude stream chunks -> OpenAI Chat Completions chunks.
//! Mapping nama JS->Rust: `claudeToOpenAIResponse` ->
//! `claude_to_open_ai_response`, `createChunk` (lokal) -> `create_chunk`,
//! `convertStopReason` (lokal) -> `to_open_ai_finish(.., "claude")` langsung.
//!
//! State: field base memakai [`TranslatorState`]; field pair-spesifik
//! (`toolCallIndex`, `serverToolBlockIndex`) disimpan di `extra` dengan
//! nama JS apa adanya (keputusan koordinator; lihat `extra_get`/`extra_set`).

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::open_sse_translator::concerns_chunk::build_chunk;
use crate::open_sse_translator::concerns_finish_reason::to_open_ai_finish;
use crate::open_sse_translator::concerns_reasoning::reasoning_delta;
use crate::open_sse_translator::concerns_usage::to_open_ai_usage;
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{
    CLAUDE_BLOCK, CLAUDE_STOP, OPENAI_BLOCK, OPENAI_FINISH, ROLE,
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

/// `typeof v === "number" ? v : None` — bedakan "tidak ada/tipe lain" dari 0.
fn number_opt(v: Option<&Value>) -> Option<i64> {
    match v {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(0)
            .into(),
        _ => None,
    }
}

/// `typeof v === "number" ? v : 0`.
fn token_num(v: Option<&Value>) -> i64 {
    number_opt(v).unwrap_or(0)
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

/// Key `state.toolCalls` (Map JS berkunci `chunk.index` apa adanya). Field
/// base Rust berkunci i64; index string numerik diparse, index hilang /
/// non-numerik memakai sentinel yang konsisten untuk get/set berikutnya.
fn block_key(chunk: &Value) -> i64 {
    match chunk.get("index") {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(i64::MIN),
        Some(Value::String(s)) => s.parse::<i64>().unwrap_or(i64::MIN),
        _ => i64::MIN,
    }
}

/// `createChunk(state, delta, finishReason = null)` lokal asal. Id memakai
/// `chatcmpl-${state.messageId}` persis (null awal -> "chatcmpl-null").
fn create_chunk(state: &TranslatorState, delta: Value, finish_reason: Option<&Value>) -> Value {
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
    let mut chunk = build_chunk(&id, &created, &model, delta, finish_reason);
    // JS: `model: undefined` hilang saat JSON.stringify — key dibuang, bukan null.
    if state.model.is_none() {
        if let Value::Object(obj) = &mut chunk {
            obj.remove("model");
        }
    }
    chunk
}

/// Bangun `state.usage` dengan urutan key persis asal; field cache hanya
/// ditambahkan bila > 0.
fn build_state_usage(
    prompt_tokens: i64,
    completion_tokens: i64,
    input_tokens: i64,
    output_tokens: i64,
    cache_read_tokens: i64,
    cache_creation_tokens: i64,
) -> Value {
    let mut usage = Map::new();
    usage.insert(
        "prompt_tokens".to_string(),
        Value::from(prompt_tokens),
    );
    usage.insert(
        "completion_tokens".to_string(),
        Value::from(completion_tokens),
    );
    usage.insert(
        "total_tokens".to_string(),
        Value::from(prompt_tokens + completion_tokens),
    );
    usage.insert("input_tokens".to_string(), Value::from(input_tokens));
    usage.insert("output_tokens".to_string(), Value::from(output_tokens));
    if cache_read_tokens > 0 {
        usage.insert(
            "cache_read_input_tokens".to_string(),
            Value::from(cache_read_tokens),
        );
    }
    if cache_creation_tokens > 0 {
        usage.insert(
            "cache_creation_input_tokens".to_string(),
            Value::from(cache_creation_tokens),
        );
    }
    Value::Object(usage)
}

/// `prev.<field> || 0` dari `state.usage` sebelumnya (message_delta).
fn prev_token(state: &TranslatorState, key: &str) -> i64 {
    match state.usage.as_ref().and_then(|u| u.get(key)) {
        Some(v) if is_truthy(v) => token_num(Some(v)),
        _ => 0,
    }
}

/// Convert Claude stream chunk to OpenAI format (`claudeToOpenAIResponse` asal).
pub fn claude_to_open_ai_response(
    chunk: &Value,
    state: &mut TranslatorState,
) -> Option<Vec<Value>> {
    if chunk.is_null() {
        return None;
    }

    let mut results: Vec<Value> = Vec::new();
    let event = chunk.get("type").and_then(|t| t.as_str());

    match event {
        Some("message_start") => {
            let message = chunk.get("message");
            state.message_id = Some(
                message
                    .and_then(|m| m.get("id"))
                    .filter(|v| is_truthy(v))
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_else(|| format!("msg_{}", now_unix_ms())),
            );
            state.model = message
                .and_then(|m| m.get("model"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            state.extra_set("toolCallIndex", json!(0));
            // Claude sends input_tokens + cache_read + cache_creation here; message_delta
            // later carries only the final output_tokens. Capture cache now so the
            // delta (output-only) doesn't reset it to zero.
            let start_usage = message.and_then(|m| m.get("usage"));
            if start_usage.is_some_and(|u| u.is_object() || u.is_array()) {
                let u = start_usage.unwrap();
                let input_tokens = token_num(u.get("input_tokens"));
                let cache_read_tokens = token_num(u.get("cache_read_input_tokens"));
                let cache_creation_tokens =
                    token_num(u.get("cache_creation_input_tokens"));
                let prompt_tokens =
                    input_tokens + cache_read_tokens + cache_creation_tokens;
                state.usage = Some(build_state_usage(
                    prompt_tokens,
                    0,
                    input_tokens,
                    0,
                    cache_read_tokens,
                    cache_creation_tokens,
                ));
            }
            results.push(create_chunk(state, json!({"role": ROLE::ASSISTANT}), None));
        }

        Some("content_block_start") => {
            let block = chunk.get("content_block");
            let block_type = block.and_then(|b| b.get("type")).and_then(|t| t.as_str());
            if block_type == Some(CLAUDE_BLOCK::SERVER_TOOL_USE) {
                // Built-in tool (web search) - Claude handles internally, skip
                state.extra_set(
                    "serverToolBlockIndex",
                    chunk.get("index").cloned().unwrap_or(Value::Null),
                );
            } else if block_type == Some(CLAUDE_BLOCK::TEXT) {
                state.text_block_started = true;
            } else if block_type == Some(CLAUDE_BLOCK::TOOL_USE) {
                let tool_call_index = state
                    .extra_get("toolCallIndex")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                state.extra_set("toolCallIndex", json!(tool_call_index + 1));
                // Restore original tool name from mapping (Claude OAuth)
                let raw_name = block.and_then(|b| b.get("name")).cloned();
                let tool_name_value: Option<Value> = match raw_name.as_ref().and_then(|v| v.as_str()) {
                    Some(name) => Some(
                        state
                            .tool_name_map_get(name)
                            .filter(|mapped| !mapped.is_empty())
                            .map(|mapped| Value::from(mapped))
                            .unwrap_or_else(|| raw_name.clone().unwrap()),
                    ),
                    None => raw_name,
                };
                let mut function = Map::new();
                if let Some(name) = tool_name_value {
                    function.insert("name".to_string(), name);
                }
                function.insert("arguments".to_string(), json!(""));
                let mut tool_call = Map::new();
                tool_call.insert("index".to_string(), json!(tool_call_index));
                if let Some(id) = block.and_then(|b| b.get("id")) {
                    tool_call.insert("id".to_string(), id.clone());
                }
                tool_call.insert(
                    "type".to_string(),
                    Value::from(OPENAI_BLOCK::FUNCTION),
                );
                tool_call.insert("function".to_string(), Value::Object(function));
                let tool_call_value = Value::Object(tool_call);
                state
                    .tool_calls
                    .insert(block_key(chunk), tool_call_value.clone());
                results.push(create_chunk(
                    state,
                    json!({"tool_calls": [tool_call_value]}),
                    None,
                ));
            }
        }

        Some("content_block_delta") => {
            // Skip deltas for built-in server tool blocks (web search)
            let is_server_block = chunk.get("index").cloned()
                == state.extra_get("serverToolBlockIndex").cloned();
            if is_server_block {
                // break (tidak ada hasil)
            } else {
                let delta = chunk.get("delta");
                let delta_type =
                    delta.and_then(|d| d.get("type")).and_then(|t| t.as_str());
                if delta_type == Some("text_delta")
                    && delta
                        .and_then(|d| d.get("text"))
                        .is_some_and(|t| is_truthy(t))
                {
                    let text = delta.unwrap().get("text").cloned().unwrap();
                    results.push(create_chunk(state, json!({"content": text}), None));
                } else if delta_type == Some("thinking_delta")
                    && delta
                        .and_then(|d| d.get("thinking"))
                        .is_some_and(|t| is_truthy(t))
                {
                    // Thinking travels only in reasoning_content. No "<think>" markers in
                    // content: OpenAI-format clients render them as literal text.
                    let thinking = delta.unwrap().get("thinking").cloned().unwrap();
                    let text = thinking.as_str().map(|s| s.to_string()).unwrap_or_else(|| thinking.to_string());
                    results.push(create_chunk(state, reasoning_delta(&text, false), None));
                } else if delta_type == Some("input_json_delta")
                    && delta
                        .and_then(|d| d.get("partial_json"))
                        .is_some_and(|t| is_truthy(t))
                {
                    let partial = delta
                        .unwrap()
                        .get("partial_json")
                        .cloned()
                        .unwrap_or(Value::Null);
                    let partial_str = partial.as_str().map(|s| s.to_string());
                    let mut emitted: Option<(Value, Option<Value>)> = None;
                    if let Some(tool_call) = state.tool_calls.get_mut(&block_key(chunk)) {
                        if let Some(function) =
                            tool_call.get_mut("function").and_then(|f| f.get_mut("arguments"))
                        {
                            if let (Some(args), Some(fragment)) =
                                (function.as_str(), partial_str.as_deref())
                            {
                                let joined = format!("{args}{fragment}");
                                *function = Value::from(joined);
                            } else if let Some(fragment) = partial_str.as_deref() {
                                *function = Value::from(fragment);
                            }
                        }
                        emitted = Some((
                            tool_call.get("index").cloned().unwrap_or(Value::Null),
                            tool_call.get("id").cloned(),
                        ));
                    }
                    if let (Some((index, id)), Some(fragment)) = (emitted, partial_str) {
                        let mut call = Map::new();
                        call.insert("index".to_string(), index);
                        if let Some(id) = id {
                            call.insert("id".to_string(), id);
                        }
                        call.insert(
                            "function".to_string(),
                            json!({"arguments": fragment}),
                        );
                        results.push(create_chunk(
                            state,
                            json!({"tool_calls": [Value::Object(call)]}),
                            None,
                        ));
                    }
                }
            }
        }

        Some("content_block_stop") => {
            // Skip stop for built-in server tool blocks (web search)
            let is_server_block = chunk.get("index").cloned()
                == state.extra_get("serverToolBlockIndex").cloned();
            if is_server_block {
                state.extra_set("serverToolBlockIndex", json!(-1));
            } else {
                // A tool with no input streams no input_json_delta, so its arguments are
                // still "". OpenAI clients parse arguments as JSON and reject "" (the
                // non-streaming path already sends "{}"): close it as an empty object.
                let mut emitted: Option<(Value, Option<Value>)> = None;
                if let Some(tool_call) = state.tool_calls.get_mut(&block_key(chunk)) {
                    let args_empty = tool_call
                        .get("function")
                        .and_then(|f| f.get("arguments"))
                        .is_some_and(|a| a.as_str() == Some(""));
                    if args_empty {
                        if let Some(function) =
                            tool_call.get_mut("function").and_then(|f| f.get_mut("arguments"))
                        {
                            *function = json!("{}");
                        }
                        emitted = Some((
                            tool_call.get("index").cloned().unwrap_or(Value::Null),
                            tool_call.get("id").cloned(),
                        ));
                    }
                }
                if let Some((index, id)) = emitted {
                    let mut call = Map::new();
                    call.insert("index".to_string(), index);
                    if let Some(id) = id {
                        call.insert("id".to_string(), id);
                    }
                    call.insert(
                        "function".to_string(),
                        json!({"arguments": "{}"}),
                    );
                    results.push(create_chunk(
                        state,
                        json!({"tool_calls": [Value::Object(call)]}),
                        None,
                    ));
                }
                state.text_block_started = false;
                state.thinking_block_started = false;
            }
        }

        Some("message_delta") => {
            // Extract usage from message_delta event (Claude native format).
            // Anthropic sends input/cache in message_start and only output here, so
            // fall back to cache captured in message_start when the delta omits it.
            if chunk
                .get("usage")
                .is_some_and(|u| u.is_object() || u.is_array())
            {
                let usage = chunk.get("usage").unwrap().clone();
                let input_tokens =
                    number_opt(usage.get("input_tokens"))
                        .unwrap_or_else(|| prev_token(state, "input_tokens"));
                let output_tokens = token_num(usage.get("output_tokens"));
                let cache_read_tokens =
                    number_opt(usage.get("cache_read_input_tokens"))
                        .unwrap_or_else(|| prev_token(state, "cache_read_input_tokens"));
                let cache_creation_tokens =
                    number_opt(usage.get("cache_creation_input_tokens"))
                        .unwrap_or_else(|| prev_token(state, "cache_creation_input_tokens"));

                // prompt_tokens = input_tokens + cache_read + cache_creation (all prompt-side tokens)
                let prompt_tokens =
                    input_tokens + cache_read_tokens + cache_creation_tokens;
                state.usage = Some(build_state_usage(
                    prompt_tokens,
                    output_tokens,
                    input_tokens,
                    output_tokens,
                    cache_read_tokens,
                    cache_creation_tokens,
                ));
            }

            let stop_reason = chunk
                .get("delta")
                .and_then(|d| d.get("stop_reason"))
                .cloned();
            if stop_reason.as_ref().is_some_and(|v| is_truthy(v)) {
                let stop_reason_str = stop_reason.as_ref().and_then(|v| v.as_str());
                state.finish_reason =
                    Some(to_open_ai_finish(stop_reason_str, FORMATS::CLAUDE));
                // A refusal produces no content blocks at all. Surface Anthropic's own
                // explanation as the message text so the client shows *why* the turn is
                // empty instead of a blank reply.
                let refusal_note = if stop_reason_str == Some(CLAUDE_STOP::REFUSAL) {
                    chunk
                        .get("delta")
                        .and_then(|d| d.get("stop_details"))
                        .and_then(|d| d.get("explanation"))
                        .filter(|v| is_truthy(v))
                        .cloned()
                } else {
                    None
                };
                if let Some(note) = refusal_note {
                    results.push(create_chunk(state, json!({"content": note}), None));
                }
                let finish_value = Value::from(state.finish_reason.clone().unwrap());
                let mut final_chunk =
                    create_chunk(state, json!({}), Some(&finish_value));

                if let Some(usage) = state.usage.clone() {
                    // Build OpenAI usage from the merged state (cache from message_start +
                    // output from message_delta), not the delta chunk alone.
                    let field = |key: &str| {
                        usage.get(key).cloned().unwrap_or_else(|| json!(0))
                    };
                    let raw = json!({
                        "input_tokens": field("input_tokens"),
                        "output_tokens": field("output_tokens"),
                        "cache_read_input_tokens": usage.get("cache_read_input_tokens").cloned().unwrap_or(Value::Null),
                        "cache_creation_input_tokens": usage.get("cache_creation_input_tokens").cloned().unwrap_or(Value::Null)
                    });
                    if let Some(openai_usage) = to_open_ai_usage(&raw, "claude") {
                        if let Value::Object(obj) = &mut final_chunk {
                            obj.insert("usage".to_string(), openai_usage);
                        }
                    }
                }

                results.push(final_chunk);
                state.finish_reason_sent = true;
            }
        }

        Some("message_stop") => {
            if !state.finish_reason_sent {
                let finish_reason = match &state.finish_reason {
                    Some(r) if !r.is_empty() => r.clone(),
                    _ if !state.tool_calls.is_empty() => {
                        OPENAI_FINISH::TOOL_CALLS.to_string()
                    }
                    _ => OPENAI_FINISH::STOP.to_string(),
                };
                let finish_value = Value::from(finish_reason);
                let mut final_chunk =
                    create_chunk(state, json!({}), Some(&finish_value));
                if let Some(usage) = state.usage.as_ref().filter(|u| u.is_object() || u.is_array()) {
                    let prompt_tokens = token_num(usage.get("input_tokens"));
                    let completion_tokens = token_num(usage.get("output_tokens"));
                    let usage_obj = json!({
                        "prompt_tokens": prompt_tokens,
                        "completion_tokens": completion_tokens,
                        "total_tokens": prompt_tokens + completion_tokens
                    });
                    if let Value::Object(obj) = &mut final_chunk {
                        obj.insert("usage".to_string(), usage_obj);
                    }
                }
                results.push(final_chunk);
                state.finish_reason_sent = true;
            }
        }

        _ => {}
    }

    if results.is_empty() {
        None
    } else {
        Some(results)
    }
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.CLAUDE, FORMATS.OPENAI, null, claudeToOpenAIResponse)`.
pub fn register_claude_openai_response() {
    crate::open_sse_translator::register_response(
        FORMATS::CLAUDE,
        FORMATS::OPENAI,
        claude_to_open_ai_response,
    );
}
