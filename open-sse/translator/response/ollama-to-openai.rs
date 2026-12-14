//! Port dari 9router `open-sse/translator/response/ollama-to-openai.js`.
//! Translator: Ollama NDJSON response chunks -> OpenAI Chat Completions
//! chunks, plus body non-streaming Ollama -> OpenAI `chat.completion`.
//! Mapping nama JS->Rust: `ollamaToOpenAIResponse` ->
//! `ollama_to_open_ai_response`, `extractUsage` -> `to_open_ai_usage(..,
//! "ollama")` langsung (dengan [`extract_usage`] lokal sebagai padanan
//! nama), `convertToolCalls` -> `convert_tool_calls`,
//! `ollamaBodyToOpenAI` -> `ollama_body_to_open_ai`.
//!
//! State: field base memakai [`TranslatorState`]; field pair-spesifik
//! (`ollama`, `hadToolCalls`, `accumulatedContent`,
//! `accumulatedThinking`) disimpan di `extra` dengan nama JS apa adanya
//! (keputusan koordinator di `index.rs`; lihat `extra_get`/`extra_set`).
//! `state.ollama` adalah object `{ id, created, model }` lokal asal.
//!
//! Registrasi dilakukan eksplisit oleh [`super::super::init_translators`]
//! via [`register_ollama_openai_response`] (akhir file asal:
//! `register(FORMATS.OLLAMA, FORMATS.OPENAI, null,
//! ollamaToOpenAIResponse)`).
//!
//! Dependensi asal (import persis): `buildChunk`
//! (`concerns/chunk.js`), `toOpenAIUsage` (`concerns/usage.js`),
//! `fallbackToolCallId` (`concerns/toolCall.js`), `toOpenAIFinish`
//! (`concerns/finishReason.js`), `ROLE`/`OPENAI_BLOCK`/`OPENAI_FINISH`
//! (`schema/index.js`) — semuanya sudah terport dan dipakai apa adanya.
//!
//! Perbedaan yang dipaksa bahasa: `state.model` JS yang belum ter-set
//! adalah `undefined` (hilang saat JSON.stringify), bukan
//! `Value::Null`, sehingga key `"model"` dibuang dari chunk hasil
//! [`build_chunk`] — mengikuti pola `claude-to-openai.rs`/`create_chunk`.
//! Return type Rust adalah `Option<Vec<Value>>` (sama semua pair
//! response di port ini, lihat `index.rs` `ResponseFn`); JS
//! mengembalikan chunk object atau null. `ollamaBodyToOpenAI` memakai
//! `chunk.model`/`state.model` sebagai `Value` apa adanya (string
//! kosong tidak menggantikan model di asal, mengikuti truthiness `||`).

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::open_sse_translator::concerns_chunk::build_chunk;
use crate::open_sse_translator::concerns_finish_reason::to_open_ai_finish;
use crate::open_sse_translator::concerns_tool_call::fallback_tool_call_id;
use crate::open_sse_translator::concerns_usage::to_open_ai_usage;
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{OPENAI_BLOCK, OPENAI_FINISH, ROLE};
use crate::open_sse_translator::TranslatorState;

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

/// `typeof chunk !== "object" || !chunk` -> antara di Rust: non-object
/// (scalar/string/array) atau null tidak pernah valid untuk path ini.
/// JS menerima array sebagai object, tetapi `chunk.done`/`chunk.model`
/// pada array selalu undefined, sehingga guard berikutnya menangani —
/// di Rust array diperlakukan tidak valid sejak awal.
fn is_object_chunk(chunk: &Value) -> bool {
    chunk.is_object()
}

/// `state.ollama.model || state.model` (truthiness `||`): model chunk
/// menang bila truthy, selain itu `state.model` (None -> hilang).
fn ollama_model(chunk_model: Option<&Value>, state_model: Option<&String>) -> Option<Value> {
    if let Some(m) = chunk_model.filter(|v| js_truthy(v)) {
        return Some(m.clone());
    }
    state_model.map(|s| Value::from(s.as_str()))
}

/// Bangun chunk dari `state.ollama` lokal `{ id, created, model }` +
/// pembuangan key `"model"` bila undefined (lihat header file).
fn ollama_chunk(state: &TranslatorState, delta: Value, finish_reason: Option<&Value>) -> Value {
    let ollama = state.extra_get("ollama").cloned().unwrap_or(Value::Null);
    let id = ollama.get("id").cloned().unwrap_or(Value::Null);
    let created = ollama.get("created").cloned().unwrap_or(Value::Null);
    let model = ollama.get("model").cloned().unwrap_or(Value::Null);
    let mut chunk = build_chunk(&id, &created, &model, delta, finish_reason);
    if ollama.get("model").is_none() {
        if let Value::Object(obj) = &mut chunk {
            obj.remove("model");
        }
    }
    chunk
}

/// Convert Ollama NDJSON response to OpenAI SSE format
/// (`ollamaToOpenAIResponse` asal).
pub fn ollama_to_open_ai_response(
    chunk: &Value,
    state: &mut TranslatorState,
) -> Option<Vec<Value>> {
    if !is_object_chunk(chunk) {
        return None;
    }

    // Initialize state on first chunk
    if !js_truthy_opt(state.extra_get("ollama")) {
        let model = ollama_model(chunk.get("model"), state.model.as_ref());
        let mut ollama = Map::new();
        ollama.insert(
            "id".to_string(),
            Value::from(format!("chatcmpl-{}", now_unix_ms())),
        );
        ollama.insert("created".to_string(), Value::from(now_unix_s()));
        if let Some(model) = model {
            ollama.insert("model".to_string(), model);
        }
        state.extra_set("ollama", Value::Object(ollama));
    }

    // Final chunk with done=true
    if chunk.get("done").is_some_and(js_truthy) {
        let usage = extract_usage(chunk);

        // Determine finish_reason: map upstream done_reason, override to
        // tool_calls if tools used
        let mut finish_reason_str =
            to_open_ai_finish(chunk.get("done_reason").and_then(|v| v.as_str()), "ollama");
        let had_tools = state
            .extra_get("hadToolCalls")
            .is_some_and(|v| v.as_bool().unwrap_or(false));
        if chunk.get("done_reason").and_then(|v| v.as_str()) == Some(OPENAI_FINISH::TOOL_CALLS)
            || had_tools
        {
            finish_reason_str = OPENAI_FINISH::TOOL_CALLS.to_string();
        }

        let finish_reason = Value::from(finish_reason_str);
        let mut done_chunk = ollama_chunk(state, json!({}), Some(&finish_reason));
        // `doneChunk.usage = usage;` selalu ditimpa (null bila extractor
        // menolak raw non-object; chunk selalu object di gerbang atas,
        // jadi usage selalu terisi di sini).
        if let Value::Object(obj) = &mut done_chunk {
            obj.insert("usage".to_string(), usage.unwrap_or(Value::Null));
        }
        return Some(vec![done_chunk]);
    }

    // Content chunk
    let message = chunk.get("message")?;
    if !js_truthy(message) {
        return None;
    }

    let content = match message.get("content") {
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    };
    let thinking = match message.get("thinking") {
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    };
    let tool_calls_val = message.get("tool_calls").filter(|v| v.is_array());
    let has_tool_calls = tool_calls_val.is_some();

    // Skip empty chunks
    if content.is_empty() && thinking.is_empty() && !has_tool_calls {
        return None;
    }

    // Accumulate content in state
    if !content.is_empty() {
        let prev = state
            .extra_get("accumulatedContent")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        state.extra_set(
            "accumulatedContent",
            Value::from(format!("{prev}{content}")),
        );
    }
    if !thinking.is_empty() {
        let prev = state
            .extra_get("accumulatedThinking")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        state.extra_set(
            "accumulatedThinking",
            Value::from(format!("{prev}{thinking}")),
        );
    }

    let mut delta = Map::new();
    if !content.is_empty() {
        delta.insert("content".to_string(), Value::from(content));
    }
    if !thinking.is_empty() {
        delta.insert("reasoning_content".to_string(), Value::from(thinking));
    }

    // Convert Ollama tool_calls to OpenAI format
    if let Some(calls) = tool_calls_val {
        state.extra_set("hadToolCalls", Value::from(true));
        delta.insert(
            "tool_calls".to_string(),
            Value::Array(convert_tool_calls(calls.as_array().unwrap())),
        );
    }

    Some(vec![ollama_chunk(state, Value::Object(delta), None)])
}

fn js_truthy_opt(v: Option<&Value>) -> bool {
    v.is_some_and(js_truthy)
}

/// Extract usage stats from Ollama response (`extractUsage` lokal asal).
fn extract_usage(ollama_chunk: &Value) -> Option<Value> {
    to_open_ai_usage(ollama_chunk, "ollama")
}

/// Convert tool_calls from Ollama format to OpenAI format
/// (`convertToolCalls` lokal asal).
fn convert_tool_calls(tool_calls: &[Value]) -> Vec<Value> {
    tool_calls
        .iter()
        .enumerate()
        .map(|(i, tc)| {
            let function = tc.get("function");
            let index = match function.and_then(|f| f.get("index")) {
                Some(v) if !v.is_null() => v.clone(),
                _ => Value::from(i),
            };
            let id = tc
                .get("id")
                .filter(|v| js_truthy(v))
                .cloned()
                .unwrap_or_else(|| Value::from(fallback_tool_call_id(Some(i as i64))));
            let arguments = match function.and_then(|f| f.get("arguments")) {
                Some(Value::String(s)) => Value::from(s.clone()),
                Some(v) if js_truthy(v) => {
                    Value::from(serde_json::to_string(v).unwrap_or_else(|_| "{}".to_string()))
                }
                _ => Value::from("{}"),
            };
            let mut fn_obj = Map::new();
            fn_obj.insert(
                "name".to_string(),
                function
                    .and_then(|f| f.get("name"))
                    .filter(|v| js_truthy(v))
                    .cloned()
                    .unwrap_or_else(|| Value::from("")),
            );
            fn_obj.insert("arguments".to_string(), arguments);
            let mut call = Map::new();
            call.insert("index".to_string(), index);
            call.insert("id".to_string(), id);
            call.insert("type".to_string(), Value::from(OPENAI_BLOCK::FUNCTION));
            call.insert("function".to_string(), Value::Object(fn_obj));
            Value::Object(call)
        })
        .collect()
}

/// Convert Ollama non-streaming response body to OpenAI chat.completion
/// format (`ollamaBodyToOpenAI` asal).
pub fn ollama_body_to_open_ai(body: &Value) -> Value {
    let msg_empty = Value::Object(Map::new());
    let msg = body.get("message").unwrap_or(&msg_empty);
    let content = msg.get("content").filter(|v| js_truthy(v)).cloned();
    let thinking = msg.get("thinking").filter(|v| js_truthy(v)).cloned();
    let tool_calls: Vec<Value> = msg
        .get("tool_calls")
        .and_then(|t| t.as_array())
        .cloned()
        .unwrap_or_default();

    let mut message = Map::new();
    message.insert("role".to_string(), Value::from(ROLE::ASSISTANT));
    if let Some(content) = &content {
        message.insert("content".to_string(), content.clone());
    }
    if let Some(thinking) = &thinking {
        message.insert("reasoning_content".to_string(), thinking.clone());
    }
    if !tool_calls.is_empty() {
        message.insert(
            "tool_calls".to_string(),
            Value::Array(convert_tool_calls(&tool_calls)),
        );
    }
    if !message.contains_key("content") && !message.contains_key("tool_calls") {
        message.insert("content".to_string(), Value::from(""));
    }

    let mut finish_reason_str =
        to_open_ai_finish(body.get("done_reason").and_then(|v| v.as_str()), "ollama");
    if !tool_calls.is_empty() {
        finish_reason_str = OPENAI_FINISH::TOOL_CALLS.to_string();
    }

    let model = body
        .get("model")
        .filter(|v| js_truthy(v))
        .cloned()
        .unwrap_or_else(|| Value::from("ollama"));

    let mut result = Map::new();
    result.insert(
        "id".to_string(),
        Value::from(format!("chatcmpl-{}", now_unix_ms())),
    );
    result.insert("object".to_string(), Value::from("chat.completion"));
    result.insert("created".to_string(), Value::from(now_unix_s()));
    result.insert("model".to_string(), model);
    result.insert(
        "choices".to_string(),
        Value::Array(vec![json!({
            "index": 0,
            "message": Value::Object(message),
            "finish_reason": finish_reason_str
        })]),
    );
    result.insert(
        "usage".to_string(),
        extract_usage(body).unwrap_or(Value::Null),
    );
    Value::Object(result)
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.OLLAMA, FORMATS.OPENAI, null, ollamaToOpenAIResponse)`.
pub fn register_ollama_openai_response() {
    crate::open_sse_translator::register_response(
        FORMATS::OLLAMA,
        FORMATS::OPENAI,
        ollama_to_open_ai_response,
    );
}
