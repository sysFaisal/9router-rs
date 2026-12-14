//! Port dari 9router `open-sse/translator/request/openai-to-ollama.js`.
//! Translator: OpenAI Chat Completions -> Ollama (request side).
//! Mapping nama JS->Rust: `openaiToOllamaRequest` ->
//! `openai_to_ollama_request`, `normalizeMessages` ->
//! `normalize_messages`, `normalizeContent` -> `normalize_content`,
//! `extractImagesFromContent` -> `extract_images_from_content`.
//!
//! Registrasi dilakukan eksplisit oleh [`super::super::init_translators`]
//! via [`register_openai_ollama_request`] (akhir file asal:
//! `register(FORMATS.OPENAI, FORMATS.OLLAMA, openaiToOllamaRequest, null)`).
//!
//! Dependensi asal (import persis): `parseDataUri`
//! (`concerns/image.js`), `safeParseJSON` (`concerns/json.js`),
//! `ROLE`/`OPENAI_BLOCK` (`schema/index.js`), `FORMATS` (`formats.js`) —
//! semuanya sudah terport dan dipakai apa adanya.
//!
//! Perbedaan yang dipaksa bahasa: `undefined` JS tidak punya beda di
//! `serde_json::Value`: `body.messages` yang hilang menjadi
//! `Value::Null` (di JS key `messages: undefined` hilang saat
//! JSON.stringify), dan `msg.role` yang hilang pada pesan normal
//! menjadi `Value::Null`. JS `arguments`-nya
//! `tc.function?.arguments || {}` dievaluasi mengikuti truthiness asal
//! (string kosong menjadi `"{}"` lalu di-parse). Urutan key JSON
//! mengikuti urutan insert asal persis (serde_json `preserve_order` di
//! crate root).

use std::collections::HashMap;

use serde_json::{json, Map, Value};

use crate::open_sse_translator::concerns_image::parse_data_uri;
use crate::open_sse_translator::concerns_json::safe_parse_json;
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{OPENAI_BLOCK, ROLE};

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

fn js_truthy_opt(v: Option<&Value>) -> bool {
    v.is_some_and(js_truthy)
}

/// Koersi `String(v)` / konversi implisit `join` JS untuk komponen konten.
fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) => a
            .iter()
            .map(|e| if e.is_null() { String::new() } else { js_string(e) })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

/// `result.options = result.options || {}` lokal asal.
fn options_mut(result: &mut Map<String, Value>) -> &mut Map<String, Value> {
    if !result.contains_key("options") {
        result.insert("options".to_string(), Value::Object(Map::new()));
    }
    result
        .get_mut("options")
        .and_then(|v| v.as_object_mut())
        .expect("options inserted as object above")
}

/// Convert OpenAI request to Ollama format (`openaiToOllamaRequest` asal).
pub fn openai_to_ollama_request(model: &str, body: &Value, stream: bool) -> Value {
    let mut result = Map::new();
    result.insert("model".to_string(), Value::from(model));
    result.insert(
        "messages".to_string(),
        normalize_messages(body.get("messages")),
    );
    result.insert("stream".to_string(), Value::from(stream));

    // Temperature (`body.temperature !== undefined` — key hadir, walau null)
    if let Some(temperature) = body.get("temperature") {
        let temperature = temperature.clone();
        options_mut(&mut result).insert("temperature".to_string(), temperature);
    }

    // Max tokens (Ollama uses num_predict)
    if let Some(max_tokens) = body.get("max_tokens") {
        let max_tokens = max_tokens.clone();
        options_mut(&mut result).insert("num_predict".to_string(), max_tokens);
    }

    // Top_p
    if let Some(top_p) = body.get("top_p") {
        let top_p = top_p.clone();
        options_mut(&mut result).insert("top_p".to_string(), top_p);
    }

    // Tools (Ollama supports tools in OpenAI format)
    if body.get("tools").is_some_and(|t| t.is_array()) {
        result.insert(
            "tools".to_string(),
            body.get("tools").unwrap().clone(),
        );
    }

    // Tool choice
    if body.get("tool_choice").is_some_and(js_truthy) {
        result.insert(
            "tool_choice".to_string(),
            body.get("tool_choice").unwrap().clone(),
        );
    }

    Value::Object(result)
}

/// Normalize messages to Ollama format (`normalizeMessages` asal).
fn normalize_messages(messages: Option<&Value>) -> Value {
    let Some(messages) = messages else {
        // JS: `if (!Array.isArray(messages)) return messages;` —
        // undefined menjadi Value::Null (lihat header file).
        return Value::Null;
    };
    let Some(messages) = messages.as_array() else {
        return messages.clone();
    };

    let mut result: Vec<Value> = Vec::new();
    let mut tool_call_map: HashMap<Value, Value> = HashMap::new(); // Map tool_call_id -> tool_name

    // First pass: build tool_call_id -> tool_name map from assistant messages
    for msg in messages {
        if msg.get("role").and_then(|r| r.as_str()) == Some(ROLE::ASSISTANT)
            && js_truthy_opt(msg.get("tool_calls"))
        {
            if let Some(calls) = msg.get("tool_calls").and_then(|t| t.as_array()) {
                for tc in calls {
                    let id = tc.get("id");
                    let name = tc.get("function").and_then(|f| f.get("name"));
                    if js_truthy_opt(id) && js_truthy_opt(name) {
                        tool_call_map.insert(id.unwrap().clone(), name.unwrap().clone());
                    }
                }
            }
        }
    }

    // Second pass: convert messages
    for msg in messages {
        let role = msg.get("role").and_then(|r| r.as_str());

        // Handle tool result messages (OpenAI format -> Ollama format)
        if role == Some(ROLE::TOOL) {
            let content = normalize_content(msg.get("content"));
            if content.is_empty() {
                continue;
            }

            // Get tool_name from map or use msg.name as fallback
            let tool_name = match msg.get("tool_call_id") {
                Some(id) => tool_call_map
                    .get(id)
                    .filter(|v| js_truthy(v))
                    .cloned()
                    .or_else(|| {
                        msg.get("name")
                            .filter(|v| js_truthy(v))
                            .cloned()
                            .or_else(|| Some(Value::from("unknown_tool")))
                    })
                    .unwrap_or_else(|| Value::from("unknown_tool")),
                None => msg
                    .get("name")
                    .filter(|v| js_truthy(v))
                    .cloned()
                    .unwrap_or_else(|| Value::from("unknown_tool")),
            };

            let mut out = Map::new();
            out.insert("role".to_string(), Value::from(ROLE::TOOL));
            out.insert("tool_name".to_string(), tool_name);
            out.insert("content".to_string(), Value::from(content));
            result.push(Value::Object(out));
            continue;
        }

        // Handle assistant messages with tool_calls
        if role == Some(ROLE::ASSISTANT) && js_truthy_opt(msg.get("tool_calls")) {
            let content = normalize_content(msg.get("content"));

            // Convert OpenAI tool_calls format to Ollama format
            let ollama_tool_calls: Vec<Value> = msg
                .get("tool_calls")
                .and_then(|t| t.as_array())
                .map(|calls| {
                    calls
                        .iter()
                        .map(|tc| {
                            let function = tc.get("function");
                            let mut fn_obj = Map::new();
                            fn_obj.insert(
                                "index".to_string(),
                                tc.get("index")
                                    .filter(|v| js_truthy(v))
                                    .cloned()
                                    .unwrap_or_else(|| Value::from(0)),
                            );
                            fn_obj.insert(
                                "name".to_string(),
                                function
                                    .and_then(|f| f.get("name"))
                                    .filter(|v| js_truthy(v))
                                    .cloned()
                                    .unwrap_or_else(|| Value::from("")),
                            );
                            fn_obj.insert(
                                "arguments".to_string(),
                                ollama_arguments(function.and_then(|f| f.get("arguments"))),
                            );
                            let mut call = Map::new();
                            call.insert(
                                "type".to_string(),
                                Value::from(OPENAI_BLOCK::FUNCTION),
                            );
                            call.insert("function".to_string(), Value::Object(fn_obj));
                            Value::Object(call)
                        })
                        .collect()
                })
                .unwrap_or_default();

            let mut out = Map::new();
            out.insert("role".to_string(), Value::from(ROLE::ASSISTANT));
            out.insert("content".to_string(), Value::from(content));
            out.insert("tool_calls".to_string(), Value::Array(ollama_tool_calls));
            result.push(Value::Object(out));
            continue;
        }

        // Normal messages
        let content = normalize_content(msg.get("content"));
        let images = extract_images_from_content(msg.get("content"));

        // Skip empty messages (except assistant)
        if content.is_empty() && role != Some(ROLE::ASSISTANT) {
            continue;
        }

        let mut out = Map::new();
        out.insert(
            "role".to_string(),
            msg.get("role").cloned().unwrap_or(Value::Null),
        );
        out.insert("content".to_string(), Value::from(content));

        if !images.is_empty() {
            out.insert("images".to_string(), Value::Array(images));
        }

        result.push(Value::Object(out));
    }

    Value::Array(result)
}

/// `typeof tc.function?.arguments === "string"
/// ? safeParseJSON(tc.function.arguments || "{}", {})
/// : tc.function?.arguments || {}` lokal asal.
fn ollama_arguments(raw: Option<&Value>) -> Value {
    match raw {
        Some(Value::String(s)) => {
            let text = if s.is_empty() { "{}" } else { s.as_str() };
            safe_parse_json(&Value::from(text), json!({}))
        }
        Some(v) if js_truthy(v) => v.clone(),
        _ => json!({}),
    }
}

/// Normalize content to string (`normalizeContent` asal).
fn normalize_content(content: Option<&Value>) -> String {
    match content {
        Some(v) if v.is_string() => v.as_str().unwrap_or("").to_string(),
        Some(Value::Array(blocks)) => {
            // Extract text from content array
            let text_parts: Vec<String> = blocks
                .iter()
                .filter(|block| {
                    js_truthy(block)
                        && block.get("type").and_then(|t| t.as_str())
                            == Some(OPENAI_BLOCK::TEXT)
                        && js_truthy_opt(block.get("text"))
                })
                .map(|block| js_string(block.get("text").unwrap()))
                .collect();
            text_parts.join("\n")
        }
        _ => String::new(),
    }
}

/// Extract base64 images from OpenAI multimodal content blocks
/// (`extractImagesFromContent` asal).
fn extract_images_from_content(content: Option<&Value>) -> Vec<Value> {
    let Some(Value::Array(blocks)) = content else {
        return Vec::new();
    };

    let mut images: Vec<Value> = Vec::new();

    for block in blocks {
        if !js_truthy(block)
            || block.get("type").and_then(|t| t.as_str()) != Some(OPENAI_BLOCK::IMAGE_URL)
        {
            continue;
        }

        let url: Option<&str> = match block.get("image_url") {
            Some(Value::String(s)) => Some(s.as_str()),
            Some(other) => other.get("url").and_then(|u| u.as_str()),
            None => None,
        };
        let Some(url) = url.filter(|u| !u.is_empty()) else {
            continue;
        };

        if let Some((_mime, base64)) = parse_data_uri(Some(url)) {
            images.push(Value::from(base64));
        }
    }

    images
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.OPENAI, FORMATS.OLLAMA, openaiToOllamaRequest, null)`.
pub fn register_openai_ollama_request() {
    crate::open_sse_translator::register_request(
        FORMATS::OPENAI,
        FORMATS::OLLAMA,
        |model, body, stream, _credentials, _opts| {
            openai_to_ollama_request(model, body, stream)
        },
    );
}
