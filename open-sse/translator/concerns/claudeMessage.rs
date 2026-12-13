//! Port dari 9router `open-sse/translator/concerns/claudeMessage.js`.
//! Mapping nama JS->Rust: `openAICompletionToClaudeMessage` ->
//! `open_ai_completion_to_claude_message`, `parseToolArguments` (lokal JS,
//! tidak diekspor) -> `parse_tool_arguments`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `Date.now()` -> unix millis `SystemTime` (pola `now_unix_ms` index.rs).
//! - `String(...).replace(/^chatcmpl-/, "")` -> `strip_prefix("chatcmpl-")`.
//! - Truthiness JS dipertahankan: `||` chains mengabaikan string kosong,
//!   angka 0 dan null, tapi object/array kosong tetap truthy.
//! - Urutan key object hasil persis asal (serde_json preserve_order).

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};

use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{CLAUDE_BLOCK, MODEL_FALLBACK, RESPONSES_ITEM, ROLE};

use crate::open_sse_translator::concerns_finish_reason::from_open_ai_finish;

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

/// `String(x)` JS untuk id: hanya string/angka yang bermakna di sini —
/// pemakaian nyata selalu string id atau fallback. Non-string non-angka
/// menjadi string kosong (jatuh ke strip_prefix tanpa perubahan).
fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn now_unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `parseToolArguments(value)` (lokal JS asal) — parse tool argument string,
/// object passthrough, falsy/error -> `{}`.
fn parse_tool_arguments(value: Option<&Value>) -> Value {
    match value {
        None => return Value::Object(Map::new()),
        Some(v) if !js_truthy(v) => return Value::Object(Map::new()),
        Some(v) if v.is_object() || v.is_array() => return v.clone(),
        Some(Value::String(s)) => {
            return serde_json::from_str(s).unwrap_or_else(|_| Value::Object(Map::new()))
        }
        // JS JSON.parse(value) meng-coerce angka ke string ("5" -> 5);
        // boolean melempar -> {}.
        Some(Value::Number(n)) => {
            return serde_json::from_str(&n.to_string())
                .unwrap_or_else(|_| Value::Object(Map::new()))
        }
        Some(_) => Value::Object(Map::new()),
    }
}

/// `openAICompletionToClaudeMessage(responseBody)`.
pub fn open_ai_completion_to_claude_message(response_body: &Value) -> Value {
    let Some(choice) = response_body
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .filter(|v| js_truthy(*v))
    else {
        return response_body.clone();
    };
    let empty_message = Value::Object(Map::new());
    let message = choice.get("message").filter(|m| js_truthy(m)).unwrap_or(&empty_message);

    let mut content: Vec<Value> = Vec::new();

    // `reasoning` (string) is the vendor alias some OpenAI-compatible upstreams use (SenseNova, OpenRouter).
    let provider_reasoning = message
        .get("provider_specific_fields")
        .and_then(|p| p.get("reasoning_content"));
    let reasoning_direct = message.get("reasoning_content").filter(|v| js_truthy(v));
    let reasoning_alias = match message.get("reasoning") {
        Some(v @ Value::String(_)) => Some(v.clone()),
        _ => None,
    };
    let reasoning = reasoning_direct
        .cloned()
        .filter(|v| js_truthy(v))
        .or_else(|| provider_reasoning.cloned())
        .filter(|v| js_truthy(v))
        .or(reasoning_alias)
        .unwrap_or(Value::Null);
    if js_truthy(&reasoning) {
        let mut block = Map::new();
        block.insert("type".to_string(), Value::from(CLAUDE_BLOCK::THINKING));
        block.insert("thinking".to_string(), reasoning.clone());
        content.push(Value::Object(block));
    }
    if let Some(text) = message.get("content").and_then(|c| c.as_str()) {
        if !text.is_empty() {
            let mut block = Map::new();
            block.insert("type".to_string(), Value::from(CLAUDE_BLOCK::TEXT));
            block.insert("text".to_string(), Value::from(text));
            content.push(Value::Object(block));
        }
    }
    if let Some(tool_calls) = message
        .get("tool_calls")
        .filter(|v| js_truthy(v))
        .and_then(|v| v.as_array())
    {
        for tool_call in tool_calls {
            let empty_fn = Value::Object(Map::new());
            let func = tool_call
                .get("function")
                .filter(|f| js_truthy(f))
                .unwrap_or(&empty_fn);
            let id = match tool_call.get("id").filter(|v| js_truthy(v)) {
                Some(v) => js_string(v),
                None => format!("toolu_{}_{}", now_unix_ms(), content.len()),
            };
            let name = match func.get("name").filter(|v| js_truthy(v)) {
                Some(v) => js_string(v),
                None => match tool_call.get("name").filter(|v| js_truthy(v)) {
                    Some(v) => js_string(v),
                    None => String::new(),
                },
            };
            let arguments = func
                .get("arguments")
                .filter(|v| js_truthy(v))
                .or_else(|| tool_call.get("arguments"));
            let mut block = Map::new();
            block.insert("type".to_string(), Value::from(CLAUDE_BLOCK::TOOL_USE));
            block.insert("id".to_string(), Value::from(id));
            block.insert("name".to_string(), Value::from(name));
            block.insert("input".to_string(), parse_tool_arguments(arguments));
            content.push(Value::Object(block));
        }
    }
    if content.is_empty() {
        let mut block = Map::new();
        block.insert("type".to_string(), Value::from(CLAUDE_BLOCK::TEXT));
        block.insert("text".to_string(), Value::from(""));
        content.push(Value::Object(block));
    }

    let empty_usage = Value::Object(Map::new());
    let usage = response_body
        .get("usage")
        .filter(|u| js_truthy(u))
        .unwrap_or(&empty_usage);
    let prompt = usage
        .get("prompt_tokens")
        .filter(|v| js_truthy(v))
        .or_else(|| usage.get("input_tokens"))
        .filter(|v| js_truthy(v))
        .cloned()
        .unwrap_or_else(|| Value::from(0));
    let completion = usage
        .get("completion_tokens")
        .filter(|v| js_truthy(v))
        .or_else(|| usage.get("output_tokens"))
        .filter(|v| js_truthy(v))
        .cloned()
        .unwrap_or_else(|| Value::from(0));

    let raw_id = response_body
        .get("id")
        .filter(|v| js_truthy(v))
        .map(js_string)
        .unwrap_or_else(|| format!("msg_{}", now_unix_ms()));
    let id = raw_id
        .strip_prefix("chatcmpl-")
        .map(|s| s.to_string())
        .unwrap_or(raw_id);
    let model = response_body
        .get("model")
        .filter(|v| js_truthy(v))
        .map(js_string)
        .unwrap_or_else(|| MODEL_FALLBACK.to_string());

    let mut usage_obj = Map::new();
    usage_obj.insert("input_tokens".to_string(), prompt);
    usage_obj.insert("output_tokens".to_string(), completion);

    let finish = choice.get("finish_reason").and_then(|v| v.as_str());
    let mut out = Map::new();
    out.insert("id".to_string(), Value::from(id));
    out.insert(
        "type".to_string(),
        Value::from(RESPONSES_ITEM::MESSAGE),
    );
    out.insert("role".to_string(), Value::from(ROLE::ASSISTANT));
    out.insert("model".to_string(), Value::from(model));
    out.insert("content".to_string(), Value::Array(content));
    out.insert(
        "stop_reason".to_string(),
        Value::from(from_open_ai_finish(finish, FORMATS::CLAUDE)),
    );
    out.insert("stop_sequence".to_string(), Value::Null);
    out.insert("usage".to_string(), Value::Object(usage_obj));
    Value::Object(out)
}
