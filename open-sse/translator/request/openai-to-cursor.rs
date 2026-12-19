//! Port dari 9router `open-sse/translator/request/openai-to-cursor.js`.
//! Translator: OpenAI Chat Completions -> Cursor ask/agent format.
//! Mapping nama JS->Rust: `extractContent` -> `extract_content`,
//! `sanitizeToolResultText` -> `sanitize_tool_result_text`,
//! `escapeXml` -> `escape_xml`, `buildToolResultBlock` ->
//! `build_tool_result_block`, `normalizeToolCallId` ->
//! `normalize_tool_call_id`, `convertMessages` -> `convert_messages`,
//! `openaiToCursorRequest` -> `openai_to_cursor_request`.
//!
//! Cursor can loop when tool outputs are sent via protobuf tool_results with
//! partial schema mismatches; for stability, tool outputs are represented as
//! structured text blocks in user messages (komentar asal dipertahankan).
//!
//! Registrasi dilakukan eksplisit oleh [`super::super::init_translators`]
//! via [`register_openai_cursor_request`] (akhir file asal:
//! `register(FORMATS.OPENAI, FORMATS.CURSOR, openaiToCursorRequest, null)`).
//!
//! Dependensi asal (import persis): `register` (`../index.js`), `FORMATS`
//! (`../formats.js`), `ROLE`/`OPENAI_BLOCK`/`CLAUDE_BLOCK`
//! (`../schema/index.js`), `DEFAULT_MIN_TOKENS`
//! (`../../config/runtimeConfig.js`) — semuanya sudah terport dan dipakai
//! apa adanya, kecuali di bawah ini.
//!
//! ponytail: `DEFAULT_MIN_TOKENS` — nilai 32000 disalin inline dari
//! `open-sse/config/runtimeConfig.js:128` asal, dengan nama sama. File
//! config utuh tidak diport di slice ini (lihat pola
//! `formats/maxTokens.rs` 9router-rs yang menyalin konstanta sama).
//! Upgrade path: impor dari modul config runtimeConfig saat file itu
//! diport penuh.
//!
//! Perbedaan yang dipaksa bahasa (JS `undefined` tidak punya beda di
//! `serde_json::Value`): field yang hilang menjadi `Value::Null` dan tetap
//! ditulis di object hasil (di JS `undefined` hilang saat JSON.stringify);
//! gerbang truthiness JS dipertahankan persis (`js_truthy`: string kosong,
//! 0, false, null falsy; object/array truthy walau kosong). `toolCallMetaMap`
//! JS adalah `Map` dengan key tipe apa pun (`tc.id || ""`); di Rust key-nya
//! `Value` apa adanya mengikuti aturan `|| ""` yang sama, dan nilai map
//! adalah nama tool sebagai `String` (`name || "tool"` — nama non-string
//! truthy yang di JS membuat `escapeXml` crash diganti `"tool"` di sini,
//! input nyata selalu string). Urutan key JSON mengikuti urutan insert
//! asal persis (serde_json `preserve_order` di crate root).

use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{CLAUDE_BLOCK, OPENAI_BLOCK, ROLE};

/// ponytail: `DEFAULT_MIN_TOKENS` dari `open-sse/config/runtimeConfig.js:128`
/// asal (nilai 32000) — lihat header file.
pub const DEFAULT_MIN_TOKENS: u64 = 32000;

/// JS truthiness untuk `Value` (untuk gerbang `if (msg.tool_calls)` asal):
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

fn js_truthy_opt(v: Option<&Value>) -> bool {
    v.is_some_and(js_truthy)
}

/// `v || fallback` JS untuk field name/id (truthiness, bukan cek null).
fn or_str<'a>(v: Option<&'a Value>, fallback: &'a str) -> &'a str {
    match v {
        Some(Value::String(s)) if !s.is_empty() => s.as_str(),
        _ => fallback,
    }
}

/// `v || ""` JS sebagai key Map apa adanya (truthy dipakai, sisanya "").
fn map_key(v: Option<&Value>) -> Value {
    match v {
        Some(x) if js_truthy(x) => x.clone(),
        _ => Value::from(""),
    }
}

/// `extractContent(content)` asal.
fn extract_content(content: &Value) -> String {
    if let Some(s) = content.as_str() {
        return s.to_string();
    }
    if let Some(parts) = content.as_array() {
        return parts
            .iter()
            .filter(|part| {
                js_truthy(part)
                    && part.is_object()
                    && part.get("type").and_then(|t| t.as_str()) == Some(OPENAI_BLOCK::TEXT)
                    && part.get("text").and_then(|t| t.as_str()).is_some()
            })
            .map(|part| part.get("text").and_then(|t| t.as_str()).unwrap_or(""))
            .collect::<Vec<_>>()
            .join("");
    }
    String::new()
}

/// `sanitizeToolResultText(text)` asal — strip kontrol non-printable
/// (regex asal `/[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F]/g`).
fn sanitize_tool_result_text(text: &str) -> String {
    text.chars()
        .filter(|c| {
            !matches!(c,
                '\u{0000}'..='\u{0008}'
                | '\u{000b}'
                | '\u{000c}'
                | '\u{000e}'..='\u{001f}'
                | '\u{007f}')
        })
        .collect()
}

/// `escapeXml(text)` asal: `&` dulu, lalu `<`, lalu `>`.
fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `buildToolResultBlock(toolName, toolCallId, resultText)` asal.
fn build_tool_result_block(tool_name: &str, tool_call_id: &Value, result_text: &str) -> String {
    let clean = sanitize_tool_result_text(result_text);
    let id_str = match tool_call_id {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    format!(
        "<tool_result>\n<tool_name>{}</tool_name>\n<tool_call_id>{}</tool_call_id>\n<result>{}</result>\n</tool_result>",
        escape_xml(tool_name),
        escape_xml(&id_str),
        escape_xml(&clean)
    )
}

/// `normalizeToolCallId(id)` asal: string -> sebelum `\n` pertama; lain -> "".
fn normalize_tool_call_id(id: Option<&Value>) -> String {
    match id {
        Some(Value::String(s)) => s.split('\n').next().unwrap_or("").to_string(),
        _ => String::new(),
    }
}

/// `rememberToolMeta(toolCallId, toolName)` lokal asal (closure di
/// `convertMessages`): simpan `{ name }` untuk id mentah dan bentuk
/// ternormalisasi bila berbeda.
fn remember_tool_meta(
    tool_call_id: Option<&Value>,
    tool_name: Option<&Value>,
    map: &mut HashMap<Value, String>,
) {
    let key = map_key(tool_call_id);
    if !js_truthy(&key) {
        return;
    }
    let name = or_str(tool_name, "tool").to_string();
    map.insert(key.clone(), name.clone());
    let normalized = normalize_tool_call_id(tool_call_id);
    if !normalized.is_empty() && Value::from(normalized.clone()) != key {
        map.insert(Value::from(normalized), name);
    }
}

/// `convertMessages(messages)` asal.
fn convert_messages(messages: &[Value]) -> Vec<Value> {
    // Map tool_call_id -> { name } dari assistant tool calls (asal:
    // `toolCallMetaMap`; di Rust nilai map adalah nama string-nya).
    let mut tool_call_meta_map: HashMap<Value, String> = HashMap::new();

    for msg in messages {
        if msg.get("role").and_then(|r| r.as_str()) == Some(ROLE::ASSISTANT)
            && js_truthy_opt(msg.get("tool_calls"))
        {
            if let Some(calls) = msg.get("tool_calls").and_then(|t| t.as_array()) {
                for tc in calls {
                    // `tc.id || ""`, `tc.function?.name || "tool"`
                    let raw_id = tc.get("id").filter(|v| js_truthy(v));
                    let name_val = tc
                        .get("function")
                        .and_then(|f| f.get("name"))
                        .filter(|v| js_truthy(v))
                        .cloned()
                        .unwrap_or_else(|| Value::from("tool"));
                    remember_tool_meta(raw_id, Some(&name_val), &mut tool_call_meta_map);
                }
            }
        }
        if msg.get("role").and_then(|r| r.as_str()) == Some(ROLE::ASSISTANT)
            && msg.get("content").is_some_and(|c| c.is_array())
        {
            if let Some(parts) = msg.get("content").and_then(|c| c.as_array()) {
                for part in parts {
                    if part.get("type").and_then(|t| t.as_str()) != Some(CLAUDE_BLOCK::TOOL_USE) {
                        continue;
                    }
                    // `part.id || ""`, `part.name || "tool"`
                    let raw_id = part.get("id").filter(|v| js_truthy(v));
                    let name_val = part
                        .get("name")
                        .filter(|v| js_truthy(v))
                        .cloned()
                        .unwrap_or_else(|| Value::from("tool"));
                    remember_tool_meta(raw_id, Some(&name_val), &mut tool_call_meta_map);
                }
            }
        }
    }

    let mut result: Vec<Value> = Vec::new();

    for msg in messages {
        let role = msg.get("role").and_then(|r| r.as_str());

        if role == Some(ROLE::SYSTEM) {
            let mut out = Map::new();
            out.insert("role".to_string(), Value::from(ROLE::USER));
            out.insert(
                "content".to_string(),
                Value::from(format!(
                    "[System Instructions]\n{}",
                    extract_content(msg.get("content").unwrap_or(&Value::Null))
                )),
            );
            result.push(Value::Object(out));
            continue;
        }

        if role == Some(ROLE::TOOL) {
            let tool_content =
                extract_content(msg.get("content").unwrap_or(&Value::Null));
            // `msg.tool_call_id || ""`
            let tool_call_id = map_key(msg.get("tool_call_id"));
            // `toolCallMetaMap.get(toolCallId) || {}` lalu
            // `msg.name || toolMeta.name || "tool"`
            let meta_name = tool_call_meta_map.get(&tool_call_id).cloned();
            let tool_name: &str =
                if let Some(Value::String(s)) = msg.get("name").filter(|v| js_truthy(v)) {
                    s.as_str()
                } else if let Some(name) = meta_name.as_deref() {
                    name
                } else {
                    "tool"
                };
            let mut out = Map::new();
            out.insert("role".to_string(), Value::from(ROLE::USER));
            out.insert(
                "content".to_string(),
                Value::from(build_tool_result_block(tool_name, &tool_call_id, &tool_content)),
            );
            result.push(Value::Object(out));
            continue;
        }

        if role == Some(ROLE::USER) || role == Some(ROLE::ASSISTANT) {
            if role == Some(ROLE::USER)
                && msg.get("content").is_some_and(|c| c.is_array())
            {
                let mut parts: Vec<String> = Vec::new();
                if let Some(blocks) = msg.get("content").and_then(|c| c.as_array()) {
                    for block in blocks {
                        if !js_truthy(block) || !block.is_object() {
                            continue;
                        }
                        if block.get("type").and_then(|t| t.as_str())
                            == Some(CLAUDE_BLOCK::TEXT)
                        {
                            if let Some(text) = block.get("text").and_then(|t| t.as_str()) {
                                parts.push(text.to_string());
                            }
                            continue;
                        }
                        if block.get("type").and_then(|t| t.as_str())
                            == Some(CLAUDE_BLOCK::TOOL_RESULT)
                        {
                            // `block.tool_use_id || ""`
                            let tool_call_id = map_key(block.get("tool_use_id"));
                            // `map.get(id) || map.get(normalizeToolCallId(id))`
                            let meta_name = tool_call_meta_map
                                .get(&tool_call_id)
                                .cloned()
                                .or_else(|| {
                                    tool_call_meta_map
                                        .get(&Value::from(normalize_tool_call_id(
                                            block.get("tool_use_id"),
                                        )))
                                        .cloned()
                                })
                                .filter(|n| !n.is_empty());
                            let tool_name = meta_name.as_deref().unwrap_or("tool");
                            let tool_content =
                                extract_content(block.get("content").unwrap_or(&Value::Null));
                            parts.push(build_tool_result_block(
                                tool_name,
                                &tool_call_id,
                                &tool_content,
                            ));
                        }
                    }
                }
                // `parts.filter(Boolean).join("\n")` — filter string kosong.
                let joined = parts
                    .iter()
                    .filter(|p| !p.is_empty())
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n");
                if !joined.is_empty() {
                    let mut out = Map::new();
                    out.insert("role".to_string(), Value::from(ROLE::USER));
                    out.insert("content".to_string(), Value::from(joined));
                    result.push(Value::Object(out));
                }
                continue;
            }

            let content = extract_content(msg.get("content").unwrap_or(&Value::Null));

            if role == Some(ROLE::ASSISTANT)
                && msg
                    .get("tool_calls")
                    .is_some_and(|t| t.as_array().is_some_and(|a| !a.is_empty()))
            {
                let mut assistant_msg = Map::new();
                assistant_msg.insert("role".to_string(), Value::from(ROLE::ASSISTANT));
                assistant_msg.insert("content".to_string(), Value::from(content));
                // `msg.tool_calls.map(tc => { const { index, ...rest } = tc || {}; return rest; })`
                let calls: Vec<Value> = msg
                    .get("tool_calls")
                    .and_then(|t| t.as_array())
                    .map(|arr| {
                        arr.iter()
                            .map(|tc| match tc {
                                Value::Object(obj) => Value::Object(
                                    obj.iter()
                                        .filter(|(k, _)| k.as_str() != "index")
                                        .map(|(k, v)| (k.clone(), v.clone()))
                                        .collect::<Map<_, _>>(),
                                ),
                                _ => Value::Object(Map::new()),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                assistant_msg.insert("tool_calls".to_string(), Value::Array(calls));
                result.push(Value::Object(assistant_msg));
            } else if role == Some(ROLE::ASSISTANT)
                && msg.get("content").is_some_and(|c| c.is_array())
            {
                let extracted: Vec<Value> = msg
                    .get("content")
                    .and_then(|c| c.as_array())
                    .map(|blocks| {
                        blocks
                            .iter()
                            .filter(|b| {
                                b.get("type").and_then(|t| t.as_str())
                                    == Some(CLAUDE_BLOCK::TOOL_USE)
                            })
                            .map(|b| {
                                let mut function = Map::new();
                                function.insert(
                                    "name".to_string(),
                                    Value::from(or_str(b.get("name"), "tool")),
                                );
                                function.insert(
                                    "arguments".to_string(),
                                    Value::from(serde_json::to_string(
                                        b.get("input").filter(|v| js_truthy(v)).unwrap_or(
                                            &Value::Object(Map::new()),
                                        ),
                                    )
                                    .unwrap_or_else(|_| "{}".to_string())),
                                );
                                let mut call = Map::new();
                                call.insert(
                                    "id".to_string(),
                                    Value::from(or_str(b.get("id"), "")),
                                );
                                call.insert(
                                    "type".to_string(),
                                    Value::from(OPENAI_BLOCK::FUNCTION),
                                );
                                call.insert("function".to_string(), Value::Object(function));
                                Value::Object(call)
                            })
                            .filter(|tc| {
                                !tc.get("id")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .is_empty()
                            })
                            .collect()
                    })
                    .unwrap_or_default();

                if !extracted.is_empty() {
                    let mut out = Map::new();
                    out.insert("role".to_string(), Value::from(ROLE::ASSISTANT));
                    out.insert("content".to_string(), Value::from(content));
                    out.insert("tool_calls".to_string(), Value::Array(extracted));
                    result.push(Value::Object(out));
                } else if !content.is_empty() {
                    let mut out = Map::new();
                    out.insert("role".to_string(), Value::from(ROLE::ASSISTANT));
                    out.insert("content".to_string(), Value::from(content));
                    result.push(Value::Object(out));
                }
            } else if !content.is_empty() {
                let mut out = Map::new();
                out.insert(
                    "role".to_string(),
                    role.map(Value::from).unwrap_or(Value::Null),
                );
                out.insert("content".to_string(), Value::from(content));
                result.push(Value::Object(out));
            }
        }
    }

    result
}

/// `openaiToCursorRequest(model, body, stream, credentials)` asal.
/// Signature registry Rust memakai `RequestFn` (model, body, stream,
/// credentials, translation_options); fungsi publik ini mengikuti pasangan
/// asal — `model`/`stream`/`credentials` tidak dipakai asal.
pub fn openai_to_cursor_request(
    _model: &str,
    body: &Value,
    _stream: bool,
    _credentials: Option<&Value>,
) -> Value {
    let messages: Vec<Value> = body
        .get("messages")
        .and_then(|m| m.as_array())
        .cloned()
        .unwrap_or_default();
    let messages = convert_messages(&messages);

    // Strip fields irrelevant to Cursor (destructuring asal membuang
    // user, metadata, tool_choice, stream_options, system; lalu
    // `messages` ditimpa hasil konversi dan `max_tokens` dipaksakan).
    // Urutan key: `...rest` dulu (urutan asal body), lalu messages,
    // lalu max_tokens.
    let mut result = Map::new();
    let stripped: &[&str] = &[
        "user",
        "metadata",
        "tool_choice",
        "stream_options",
        "system",
        "messages",
    ];
    if let Value::Object(obj) = body {
        for (k, v) in obj.iter() {
            if stripped.contains(&k.as_str()) {
                continue;
            }
            result.insert(k.clone(), v.clone());
        }
    }
    result.insert("messages".to_string(), Value::Array(messages));
    result.insert("max_tokens".to_string(), Value::from(DEFAULT_MIN_TOKENS));
    Value::Object(result)
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.OPENAI, FORMATS.CURSOR, openaiToCursorRequest, null)`.
pub fn register_openai_cursor_request() {
    crate::open_sse_translator::register_request(
        FORMATS::OPENAI,
        FORMATS::CURSOR,
        |model, body, stream, credentials, _opts| {
            openai_to_cursor_request(model, body, stream, credentials)
        },
    );
}
