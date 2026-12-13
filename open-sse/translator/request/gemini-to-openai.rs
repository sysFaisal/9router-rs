//! Port dari 9router `open-sse/translator/request/gemini-to-openai.js`.
//! Convert Gemini request to OpenAI format.
//! Mapping nama JS->Rust: `geminiToOpenAIRequest` -> `gemini_to_open_ai_request`,
//! `convertGeminiContent` -> `convert_gemini_content`,
//! `extractGeminiText` -> `extract_gemini_text`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `result` JS object bebas -> `serde_json::Map` dengan urutan key persis
//!   asal (model, messages, stream, lalu max_tokens/temperature/top_p?,
//!   tools? di akhir). `stream` ditulis apa adanya (bool dari pipeline);
//!   `model` ditulis sebagai string.
//! - `tempBody` untuk `adjustMaxTokens` dibangun sebagai
//!   `{"max_tokens": config.maxOutputTokens, "tools": body.tools}` — key
//!   `tools` hilang bila `body.tools` undefined (JS: key ada dengan nilai
//!   undefined; `adjustMaxTokens` memeriksa keberadaan tools array — hasil
//!   identik).
//! - `part.inlineData.mimeType`/`.data` dan field functionCall/funcResponse
//!   yang hilang menjadi `Value::Null` mengikuti semantik JS (`undefined`
//!   di dalam template string menjadi "undefined" — kasus mudahnya tidak
//!   terjadi pada input Gemini nyata; `encodeDataUri(undefined, undefined)`
//!   di JS menghasilkan `"data:undefined;base64,undefined"`).

use serde_json::{json, Map, Value};

use crate::open_sse_translator::concerns_image::encode_data_uri;
use crate::open_sse_translator::concerns_message::collapse_text_parts;
use crate::open_sse_translator::formats::max_tokens::adjust_max_tokens;
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{GEMINI_ROLE, OPENAI_BLOCK, ROLE};

/// JS truthiness untuk `Value` (untuk gerbang `if (body.x)` asal):
/// object/array truthy walau kosong; string kosong, 0, false, null falsy.
fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `v || fallback` JS (truthiness): nilai truthy dipakai, sisanya fallback
/// (untuk `func.description || ""`, `func.parameters || {type:"object",…}`).
fn or_fallback<'a>(v: Option<&'a Value>, fallback: &'a Value) -> &'a Value {
    match v {
        Some(x) if js_truthy(x) => x,
        _ => fallback,
    }
}

/// `JSON.stringify(v || {})` asal.
fn stringify_or_empty_obj(v: Option<&Value>) -> String {
    let fallback = Value::Object(Map::new());
    let chosen = or_fallback(v, &fallback);
    serde_json::to_string(chosen).unwrap_or_else(|_| "{}".to_string())
}

/// Convert Gemini request to OpenAI format (`geminiToOpenAIRequest` asal).
/// Signature registry Rust memakai `RequestFn` (model, body, stream,
/// credentials, translation_options); fungsi publik ini mengikuti pasangan
/// asal `(model, body, stream)`.
pub fn gemini_to_open_ai_request(model: &str, body: &Value, stream: bool) -> Value {
    let mut result = Map::new();
    result.insert("model".to_string(), Value::from(model));
    result.insert("messages".to_string(), Value::Array(Vec::new()));
    result.insert("stream".to_string(), Value::from(stream));

    // Generation config
    if body.get("generationConfig").is_some_and(js_truthy) {
        let config = body.get("generationConfig").cloned().unwrap_or(Value::Null);
        if config.get("maxOutputTokens").is_some_and(js_truthy) {
            let temp_body = match body.get("tools") {
                Some(tools) => json!({
                    "max_tokens": config.get("maxOutputTokens").cloned().unwrap_or(Value::Null),
                    "tools": tools.clone()
                }),
                None => json!({
                    "max_tokens": config.get("maxOutputTokens").cloned().unwrap_or(Value::Null)
                }),
            };
            let adjusted = adjust_max_tokens(&temp_body, None);
            result.insert("max_tokens".to_string(), Value::from(adjusted));
        }
        if config.get("temperature").is_some_and(|v| !v.is_null()) {
            result.insert(
                "temperature".to_string(),
                config.get("temperature").cloned().unwrap(),
            );
        }
        if config.get("topP").is_some_and(|v| !v.is_null()) {
            result.insert("top_p".to_string(), config.get("topP").cloned().unwrap());
        }
    }

    // System instruction
    if body.get("systemInstruction").is_some_and(js_truthy) {
        let system_text = extract_gemini_text(body.get("systemInstruction").unwrap());
        if js_truthy(&Value::from(system_text.clone())) {
            if let Some(messages) = result.get_mut("messages").and_then(|m| m.as_array_mut()) {
                let mut msg = Map::new();
                msg.insert("role".to_string(), Value::from(ROLE::SYSTEM));
                msg.insert("content".to_string(), Value::from(system_text));
                messages.push(Value::Object(msg));
            }
        }
    }

    // Convert contents to messages
    if let Some(contents) = body.get("contents").and_then(|c| c.as_array()) {
        for content in contents {
            match convert_gemini_content(content) {
                Some(Value::Array(converted)) => {
                    if let Some(messages) =
                        result.get_mut("messages").and_then(|m| m.as_array_mut())
                    {
                        messages.extend(converted);
                    }
                }
                Some(single) => {
                    if let Some(messages) =
                        result.get_mut("messages").and_then(|m| m.as_array_mut())
                    {
                        messages.push(single);
                    }
                }
                None => {}
            }
        }
    }

    // Tools
    if let Some(tools) = body.get("tools").and_then(|t| t.as_array()) {
        let mut out_tools: Vec<Value> = Vec::new();
        for tool in tools {
            // `if (tool.functionDeclarations)` — truthiness JS atas fieldnya.
            if let Some(decls) = tool
                .get("functionDeclarations")
                .filter(|v| js_truthy(v))
                .and_then(|v| v.as_array().cloned())
            {
                for func in &decls {
                    let default_params = json!({"type": "object", "properties": {}});
                    let description = func
                        .get("description")
                        .filter(|v| js_truthy(v))
                        .cloned()
                        .unwrap_or_else(|| Value::from(""));
                    let parameters = func
                        .get("parameters")
                        .filter(|v| js_truthy(v))
                        .cloned()
                        .unwrap_or(default_params);
                    // Urutan key persis asal:
                    // { type, function: { name, description, parameters } }.
                    let mut function = Map::new();
                    function.insert(
                        "name".to_string(),
                        func.get("name").cloned().unwrap_or(Value::Null),
                    );
                    function.insert("description".to_string(), description);
                    function.insert("parameters".to_string(), parameters);
                    let mut entry = Map::new();
                    entry.insert(
                        "type".to_string(),
                        Value::from(OPENAI_BLOCK::FUNCTION),
                    );
                    entry.insert("function".to_string(), Value::Object(function));
                    out_tools.push(Value::Object(entry));
                }
            }
        }
        result.insert("tools".to_string(), Value::Array(out_tools));
    }

    Value::Object(result)
}

/// Convert Gemini content to OpenAI message (`convertGeminiContent` asal).
/// Return: `None` untuk null JS, `Some(Value::Array(..))` untuk return array
/// (`[...toolResults, message]` / `toolResults`), `Some(single)` untuk message.
fn convert_gemini_content(content: &Value) -> Option<Value> {
    let role = if content.get("role").and_then(|r| r.as_str()) == Some(GEMINI_ROLE::USER) {
        ROLE::USER
    } else {
        ROLE::ASSISTANT
    };

    let parts_input = content.get("parts").and_then(|p| p.as_array())?;
    let mut parts: Vec<Value> = Vec::new();
    let mut tool_calls: Vec<Value> = Vec::new();
    let mut tool_results: Vec<Value> = Vec::new();

    for part in parts_input {
        // `if (part.text !== undefined)` — key ada dan bukan null (undefined
        // diwakili tidak ada di Value JSON).
        if let Some(text) = part.get("text").filter(|v| !v.is_null()) {
            let mut p = Map::new();
            p.insert("type".to_string(), Value::from(OPENAI_BLOCK::TEXT));
            p.insert("text".to_string(), text.clone());
            parts.push(Value::Object(p));
        }

        if part.get("inlineData").is_some_and(js_truthy) {
            let inline = part.get("inlineData").cloned().unwrap_or(Value::Null);
            let mime = inline
                .get("mimeType")
                .and_then(|v| v.as_str())
                .unwrap_or("undefined");
            let data = inline
                .get("data")
                .and_then(|v| v.as_str())
                .unwrap_or("undefined");
            let url = encode_data_uri(mime, data);
            let mut image_url = Map::new();
            image_url.insert("url".to_string(), Value::from(url));
            let mut p = Map::new();
            p.insert("type".to_string(), Value::from(OPENAI_BLOCK::IMAGE_URL));
            p.insert("image_url".to_string(), Value::Object(image_url));
            parts.push(Value::Object(p));
        }

        if part.get("functionCall").is_some_and(js_truthy) {
            let fc = part.get("functionCall").cloned().unwrap_or(Value::Null);
            // `part.functionCall.id || \`call_${part.functionCall.name}\``
            let id_value = fc.get("id").filter(|v| js_truthy(v)).cloned();
            let id = match id_value {
                Some(v) => v,
                None => {
                    let name = fc
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("undefined");
                    Value::from(format!("call_{name}"))
                }
            };
            let mut function = Map::new();
            function.insert(
                "name".to_string(),
                fc.get("name").cloned().unwrap_or(Value::Null),
            );
            function.insert(
                "arguments".to_string(),
                Value::from(stringify_or_empty_obj(fc.get("args"))),
            );
            let mut call = Map::new();
            call.insert("id".to_string(), id);
            call.insert("type".to_string(), Value::from(OPENAI_BLOCK::FUNCTION));
            call.insert("function".to_string(), Value::Object(function));
            tool_calls.push(Value::Object(call));
        }

        if part.get("functionResponse").is_some_and(js_truthy) {
            let fr = part.get("functionResponse").cloned().unwrap_or(Value::Null);
            // `part.functionResponse.id || \`call_${part.functionResponse.name}\``
            let id_value = fr.get("id").filter(|v| js_truthy(v)).cloned();
            let tool_call_id = match id_value {
                Some(v) => v,
                None => {
                    let name = fr
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("undefined");
                    Value::from(format!("call_{name}"))
                }
            };
            // `JSON.stringify(fr.response?.result || fr.response || {})`
            let response = fr.get("response");
            let result_field = response.and_then(|r| r.get("result"));
            let chosen = match (result_field, response) {
                (Some(r), _) if js_truthy(r) => r.clone(),
                (_, Some(r)) if js_truthy(r) => r.clone(),
                _ => Value::Object(Map::new()),
            };
            let content_str =
                serde_json::to_string(&chosen).unwrap_or_else(|_| "{}".to_string());
            let mut msg = Map::new();
            msg.insert("role".to_string(), Value::from(ROLE::TOOL));
            msg.insert("tool_call_id".to_string(), tool_call_id);
            msg.insert("content".to_string(), Value::from(content_str));
            tool_results.push(Value::Object(msg));
        }
    }

    let mut message: Option<Value> = None;
    if !tool_calls.is_empty() {
        let mut msg = Map::new();
        msg.insert("role".to_string(), Value::from(ROLE::ASSISTANT));
        if !parts.is_empty() {
            let content_val = if parts.len() == 1 {
                parts[0].get("text").cloned().unwrap_or(Value::Null)
            } else {
                Value::Array(parts.clone())
            };
            msg.insert("content".to_string(), content_val);
        }
        msg.insert("tool_calls".to_string(), Value::Array(tool_calls));
        message = Some(Value::Object(msg));
    } else if !parts.is_empty() {
        let mut msg = Map::new();
        msg.insert("role".to_string(), Value::from(role));
        msg.insert(
            "content".to_string(),
            collapse_text_parts(&parts, false),
        );
        message = Some(Value::Object(msg));
    }

    // Complete the parts scan before returning: parallel results must all precede
    // any co-located follow-up text or calls in the OpenAI message sequence.
    if !tool_results.is_empty() {
        let mut combined = tool_results;
        if let Some(m) = message {
            combined.push(m);
        }
        return Some(Value::Array(combined));
    }
    message
}

/// Extract text from Gemini content (`extractGeminiText` asal):
/// string -> dirinya; `{parts:[{text}]}` -> gabungan `p.text || ""`.
fn extract_gemini_text(content: &Value) -> String {
    if let Some(s) = content.as_str() {
        return s.to_string();
    }
    if let Some(parts) = content.get("parts").and_then(|p| p.as_array()) {
        return parts
            .iter()
            .map(|p| p.get("text").and_then(|t| t.as_str()).unwrap_or(""))
            .collect::<Vec<_>>()
            .join("");
    }
    String::new()
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.GEMINI, FORMATS.OPENAI, geminiToOpenAIRequest, null)` dan
/// `register(FORMATS.GEMINI_CLI, FORMATS.OPENAI, geminiToOpenAIRequest, null)`.
pub fn register_gemini_openai_request() {
    crate::open_sse_translator::register_request(
        FORMATS::GEMINI,
        FORMATS::OPENAI,
        |model, body, stream, _credentials, _opts| {
            gemini_to_open_ai_request(model, body, stream)
        },
    );
    crate::open_sse_translator::register_request(
        FORMATS::GEMINI_CLI,
        FORMATS::OPENAI,
        |model, body, stream, _credentials, _opts| {
            gemini_to_open_ai_request(model, body, stream)
        },
    );
}
