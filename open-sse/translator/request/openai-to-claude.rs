//! Port dari 9router `open-sse/translator/request/openai-to-claude.js`.
//! Translator: OpenAI Chat Completions -> Claude Messages API (request side).
//! Mapping nama JS->Rust: `openaiToClaudeRequest` -> `open_ai_to_claude_request`,
//! `openaiToClaudeRequestForAntigravity` -> `open_ai_to_claude_request_for_antigravity`,
//! `getContentBlocksFromMessage` -> `get_content_blocks_from_message`,
//! `convertToolResultContent` -> `convert_tool_result_content`,
//! `resolveToolResultIsError` -> `resolve_tool_result_is_error`,
//! `buildToolResultBlock` -> `build_tool_result_block`,
//! `convertOpenAIToolChoice` -> `convert_open_ai_tool_choice`.
//!
//! ponytail (dependensi belum terport — lokal minimal, menunjuk file asal):
//! - `parseDataUri` dari `open-sse/translator/concerns/image.js:8-13`:
//!   fn privat `parse_data_uri` di file ini (logika regex identik manual).
//!   `fetchImageAsBase64`/`isPrivateIp`/`resolvePinnedIps`/`detectImageMime`
//!   tidak ikut slice ini. Upgrade path: import `concerns_image` saat diport.
//! - `CLAUDE_SYSTEM_PROMPT` dari `config/appConstants.js:190` (nilai persis
//!   `"You are Claude Code, Anthropic's official CLI for Claude."`):
//!   konstanta lokal `CLAUDE_SYSTEM_PROMPT` di bawah. `appConstants.rs`
//!   utuh tidak diport di slice ini. Upgrade path: import config saat diport.
//! - `getCapabilitiesForModel` dari `providers/capabilities.js` (tabel ~1307
//!   baris): TIDAK ditiru. Di slice ini hanya field `maxOutput` yang dibaca
//!   file asal (`getCapabilitiesForModel(null, model).maxOutput || undefined`
//!   -> ceiling `adjustMaxTokens`); sisanya disederhanakan ke
//!   `DEFAULT_CAPABILITIES` asal (vision:false, tools:true, reasoning:false,
//!   contextWindow:200000, maxOutput:64000). `maxOutput` dibaca dari
//!   `crate::registry` `models[]` bila `provider/model` cocok (field
//!   `maxOutputTokens`/`maxOutput` pada entri model; model juga di-match
//!   terhadap `id`/`upstreamModelId` dan suffix sesudah `/` terakhir mengikuti
//!   baseModel `capabilities.js`). Field capability lain (vision, pdf,
//!   audioInput, videoInput, imageOutput, audioOutput, search, tools,
//!   reasoning, thinkingFormat, thinkingCanDisable, thinkingRange,
//!   thinkingEffortSupported, thinkingOffType, forcedToolChoice) tidak
//!   dibaca file asal dan tidak disimulasikan di sini. Upgrade path: port
//!   `providers/capabilities.rs` lalu ganti `model_ceiling` lokal ini.
//! - `_toolNameMap` asal adalah JS `Map`; `Map` tidak bisa di-encode ke JSON
//!   upstream (JSON.stringify Map = `{}`), jadi di Rust diteruskan sebagai
//!   object `{"nama": "asal"}` pada key `_toolNameMap` bila non-kosong
//!   (urutan insert dipertahankan via preserve_order seperti Map JS).
//!   Konsumen string-field di 9router-rs (`formats/claude.rs` caps,
//!   `concerns/claudeMessage.rs`) membaca object ini saat tersedia.
//!   Upgrade path: bawa Map terpisah di state TranslatorState saat pipeline
//!   translate_request dihubungkan penuh.
//!
//! Registrasi dilakukan eksplisit oleh [`super::super::init_translators`]
//! via [`register_openai_claude_request`] (`register` di akhir file asal).
//!
//! Catatan 1:1 (task test "reasoning_content->thinking bila ada"): file asal
//! TIDAK memetakan `reasoning_content` — assistant content non-string masuk
//! `extractTextContent(msg.content, "\n")` (hanya part `type:"text"`), dan
//! thinking hanya lewat block `type:"thinking"` apa adanya (cache_control
//! di-strip). Perilaku itu dipertahankan persis.

use serde_json::{json, Map, Value};

use crate::open_sse_translator::concerns_json::safe_parse_json;
use crate::open_sse_translator::concerns_message::strip_anthropic_billing_header;
use crate::open_sse_translator::formats::gemini::extract_text_content_with;
use crate::open_sse_translator::formats::max_tokens::adjust_max_tokens;
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{CLAUDE_BLOCK, OPENAI_BLOCK, ROLE};

// ponytail: lihat header file — `CLAUDE_SYSTEM_PROMPT` dari
// `config/appConstants.js:190` asal; port config utuh belum ada di 9router-rs.
const CLAUDE_SYSTEM_PROMPT: &str = "You are Claude Code, Anthropic's official CLI for Claude.";

// Empty prefix matches real Claude Code behavior (no tool name prefix).
// Previously "proxy_" was used but this is a detectable fingerprint difference.
const CLAUDE_OAUTH_TOOL_PREFIX: &str = "";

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

fn js_truthy_opt(v: Option<&Value>) -> bool {
    v.is_some_and(js_truthy)
}

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(|x| x.as_str())
}

fn type_is(v: &Value, expected: &str) -> bool {
    str_field(v, "type") == Some(expected)
}

/// ponytail: `parseDataUri(url)` dari
/// `open-sse/translator/concerns/image.js:8-13` — implementasi lokal fn
/// privat (regex `^data:([^;]+);base64,([\s\S]+)$` manual; `[\s\S]+`
/// mencakup newline di payload). Upgrade path: pindahkan ke
/// `concerns/image.rs` saat diport.
fn parse_data_uri(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("data:")?;
    let sep = rest.find(";base64,")?;
    let mime_type = &rest[..sep];
    if mime_type.is_empty() {
        return None;
    }
    let base64 = &rest[sep + ";base64,".len()..];
    if base64.is_empty() {
        return None;
    }
    Some((mime_type.to_string(), base64.to_string()))
}

/// ponytail: potongan minimal `getCapabilitiesForModel` (lihat header file) —
/// hanya `maxOutput`; sumber pertama: `crate::registry` `models[]` bila
/// `provider/model` cocok. JS: `getCapabilitiesForModel(null, model).maxOutput
/// || undefined` (null provider -> step 1 dilewati, exact/pattern/catalog lalu
/// DEFAULT 64000). Di sini: registry `maxOutputTokens`/`maxOutput` entri
/// model yang cocok (provider dari prefix sebelum `/` pertama bila ada,
/// model = sisa sesudah `/` pertama; juga coba suffix sesudah `/` terakhir
/// sebagai baseModel seperti `capabilities.js`), selain itu
/// `DEFAULT_CAPABILITIES.maxOutput` = 64000. Registry 9router-rs saat ini tidak
/// membawa field maxOutput di entri model claude (hanya sebagian provider),
/// jadi untuk model claude hasilnya sama dengan DEFAULT — perilaku request
/// utama (clamp 64000) tetap 1:1 untuk kasus umum.
fn model_ceiling(model: &str) -> Option<u64> {
    const DEFAULT_MAX_OUTPUT: u64 = 64000;
    if model.is_empty() {
        return Some(DEFAULT_MAX_OUTPUT);
    }
    let mut candidates: Vec<(Option<&str>, &str)> = Vec::new();
    if let Some((provider, rest)) = model.split_once('/') {
        candidates.push((Some(provider), rest));
        if let Some(base) = rest.rsplit('/').next() {
            if base != rest {
                candidates.push((Some(provider), base));
            }
        }
    }
    candidates.push((None, model));
    if let Some(base) = model.rsplit('/').next() {
        if base != model {
            candidates.push((None, base));
        }
    }

    for (provider, model_id) in &candidates {
        let providers: Vec<&crate::registry::ProviderDef> = match provider {
            Some(p) => crate::registry::by_id(p).into_iter().collect(),
            None => crate::registry::all().iter().copied().collect(),
        };
        for def in providers {
            let Some(models) = def.models() else { continue };
            for entry in models {
                let id_matches = entry.get("id").and_then(|v| v.as_str()) == Some(model_id)
                    || entry.get("upstreamModelId").and_then(|v| v.as_str()) == Some(model_id);
                if !id_matches {
                    continue;
                }
                for key in ["maxOutputTokens", "maxOutput"] {
                    if let Some(v) = entry.get(key) {
                        if let Some(n) = v.as_i64().filter(|n| *n > 0) {
                            return Some(n as u64);
                        }
                    }
                }
            }
        }
        // Provider spesifik sudah dicek — jangan ulangi untuk kandidat polos
        // dengan provider yang sama? Kandidat berikutnya (None) tetap perlu
        // scan semua provider untuk baseModel.
    }
    Some(DEFAULT_MAX_OUTPUT)
}

/// `openaiToClaudeRequest(model, body, stream)` — Convert OpenAI request to
/// Claude format.
pub fn open_ai_to_claude_request(model: &str, body: &Value, stream: bool) -> Value {
    // Tool name mapping for Claude OAuth (capitalizedName -> originalName)
    let mut tool_name_map: Vec<(String, String)> = Vec::new();
    // Cap max_tokens at the model's real output ceiling (e.g. Opus 4.8 = 128000),
    // not the conservative 64000 default — otherwise a high-output model is
    // pre-clamped here before prepareClaudeRequest's model-aware step runs.
    // ponytail: hanya `maxOutput` dari getCapabilitiesForModel — lihat header.
    let model_ceiling = model_ceiling(model);
    let mut result = Map::new();
    result.insert("model".to_string(), json!(model));
    result.insert(
        "max_tokens".to_string(),
        json!(adjust_max_tokens(body, model_ceiling)),
    );
    result.insert("stream".to_string(), json!(stream));

    // Temperature
    if body.get("temperature").is_some() {
        result.insert(
            "temperature".to_string(),
            body.get("temperature").unwrap().clone(),
        );
    }

    // Messages
    let mut messages: Vec<Value> = Vec::new();
    let mut system_parts: Vec<String> = Vec::new();

    if body.get("messages").is_some_and(|m| m.is_array()) {
        let body_messages = body.get("messages").and_then(|m| m.as_array()).unwrap();

        // Extract system messages
        for msg in body_messages {
            if str_field(msg, "role") == Some(ROLE::SYSTEM) {
                let text_parts: Vec<Value> = match msg.get("content") {
                    Some(Value::Array(arr)) => arr
                        .iter()
                        .filter(|part| type_is(part, OPENAI_BLOCK::TEXT))
                        .map(|part| part.get("text").cloned().unwrap_or(Value::Null))
                        .collect(),
                    other => vec![other.cloned().unwrap_or(Value::Null)],
                };
                for part in &text_parts {
                    let stripped = strip_anthropic_billing_header(part.as_str());
                    if !stripped.is_empty() {
                        system_parts.push(stripped);
                    }
                }
            }
        }

        // Filter out system messages for separate processing
        let non_system_messages: Vec<&Value> = body_messages
            .iter()
            .filter(|m| str_field(m, "role") != Some(ROLE::SYSTEM))
            .collect();

        // Process messages with merging logic
        // CRITICAL: tool_result must be in separate message immediately after tool_use
        let mut current_role: Option<String> = None;
        let mut current_parts: Vec<Value> = Vec::new();

        macro_rules! flush_current {
            () => {
                if current_role.is_some() && !current_parts.is_empty() {
                    messages.push(json!({
                        "role": current_role.clone().unwrap(),
                        "content": std::mem::take(&mut current_parts)
                    }));
                }
            };
        }

        for msg in &non_system_messages {
            let new_role = if str_field(msg, "role") == Some(ROLE::USER)
                || str_field(msg, "role") == Some(ROLE::TOOL)
            {
                ROLE::USER
            } else {
                ROLE::ASSISTANT
            };
            let blocks = get_content_blocks_from_message(msg, &tool_name_map);
            let has_tool_use = blocks.iter().any(|b| type_is(b, CLAUDE_BLOCK::TOOL_USE));
            let has_tool_result = blocks.iter().any(|b| type_is(b, CLAUDE_BLOCK::TOOL_RESULT));

            // Separate tool_result from other content
            if has_tool_result {
                let tool_result_blocks: Vec<Value> = blocks
                    .iter()
                    .filter(|b| type_is(b, CLAUDE_BLOCK::TOOL_RESULT))
                    .cloned()
                    .collect();
                let other_blocks: Vec<Value> = blocks
                    .into_iter()
                    .filter(|b| !type_is(b, CLAUDE_BLOCK::TOOL_RESULT))
                    .collect();

                flush_current!();

                if !tool_result_blocks.is_empty() {
                    messages.push(json!({"role": ROLE::USER, "content": tool_result_blocks}));
                }

                if !other_blocks.is_empty() {
                    current_role = Some(new_role.to_string());
                    current_parts.extend(other_blocks);
                }
                continue;
            }

            if current_role.as_deref() != Some(new_role) {
                flush_current!();
                current_role = Some(new_role.to_string());
            }

            current_parts.extend(blocks);

            if has_tool_use {
                flush_current!();
            }
        }

        flush_current!();

        // Add cache_control to last assistant message
        for i in (0..messages.len()).rev() {
            let message = &messages[i];
            if str_field(message, "role") == Some(ROLE::ASSISTANT)
                && message.get("content").is_some_and(|c| c.as_array().is_some_and(|a| !a.is_empty()))
            {
                // Find the last block that can have cache_control (not thinking blocks)
                let valid_block_types = [
                    CLAUDE_BLOCK::TEXT,
                    CLAUDE_BLOCK::TOOL_USE,
                    CLAUDE_BLOCK::TOOL_RESULT,
                    CLAUDE_BLOCK::IMAGE,
                ];
                let content_len = message
                    .get("content")
                    .and_then(|c| c.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                for j in (0..content_len).rev() {
                    let block_type = messages[i]["content"][j]["type"]
                        .as_str()
                        .unwrap_or("")
                        .to_string();
                    if valid_block_types.contains(&block_type.as_str()) {
                        if let Value::Object(block_map) =
                            &mut messages[i]["content"][j]
                        {
                            block_map.insert(
                                "cache_control".to_string(),
                                json!({"type": "ephemeral"}),
                            );
                        }
                        break;
                    }
                }
                break;
            }
        }
    }

    result.insert("messages".to_string(), Value::Array(messages));

    // Handle response_format for JSON mode
    if js_truthy_opt(body.get("response_format")) {
        let response_format = body.get("response_format").unwrap();
        let rf_type = response_format.get("type");
        if rf_type.and_then(|t| t.as_str()) == Some("json_schema")
            && response_format
                .get("json_schema")
                .and_then(|s| s.get("schema"))
                .is_some_and(js_truthy)
        {
            let schema = response_format
                .get("json_schema")
                .and_then(|s| s.get("schema"))
                .unwrap();
            let schema_json =
                serde_json::to_string_pretty(schema).unwrap_or_else(|_| "null".to_string());
            system_parts.push(format!(
                "You must respond with valid JSON that strictly follows this JSON schema:\n```json\n{schema_json}\n```\nRespond ONLY with the JSON object, no other text."
            ));
        } else if rf_type.and_then(|t| t.as_str()) == Some("json_object") {
            system_parts.push(
                "You must respond with valid JSON. Respond ONLY with a JSON object, no other text."
                    .to_string(),
            );
        }
    }

    // System with Claude Code prompt and cache_control
    let claude_code_prompt = json!({"type": CLAUDE_BLOCK::TEXT, "text": CLAUDE_SYSTEM_PROMPT});

    if !system_parts.is_empty() {
        let system_text = system_parts.join("\n");
        result.insert(
            "system".to_string(),
            json!([
                claude_code_prompt,
                {"type": CLAUDE_BLOCK::TEXT, "text": system_text, "cache_control": {"type": "ephemeral", "ttl": "1h"}}
            ]),
        );
    } else {
        result.insert("system".to_string(), json!([claude_code_prompt]));
    }

    // Tools - convert from OpenAI format to Claude format with prefix for OAuth
    if body.get("tools").is_some_and(|t| js_truthy(t) && t.is_array()) {
        let tools_src = body.get("tools").and_then(|t| t.as_array()).unwrap().clone();
        let mut tools: Vec<Value> = Vec::new();
        for tool in &tools_src {
            // Pass-through built-in tools (e.g. web_search_20250305) without prefix or conversion
            let tool_type = tool.get("type").and_then(|t| t.as_str());
            if let Some(tool_type) = tool_type {
                if tool_type != OPENAI_BLOCK::FUNCTION {
                    tools.push(tool.clone());
                    continue;
                }
            }

            // Function-shaped tools arrive in two flavors from real clients:
            //   (a) openai-spec: { type: "function", function: { name, ... } }
            //   (b) legacy/loose: { function: { name, ... } }   (no parent `type`)
            // Both must yield toolData.name = "echo". Treat the bare-function shape
            // as a function tool too — Anthropic-compatible gateways (notably
            // MiniMax M3 at api.minimaxi.com) reject payloads where this branch
            // falls through with `toolData.name === undefined`, returning their
            // upstream code (2013) "invalid tool type". See #2435.
            let tool_data: &Value = match tool.get("function").filter(|f| !f.is_null()) {
                Some(f) => f,
                None => tool,
            };
            let original_name = tool_data.get("name").cloned().unwrap_or(Value::Null);

            // Claude OAuth requires prefixed tool names to avoid conflicts
            let tool_name = format!(
                "{}{}",
                CLAUDE_OAUTH_TOOL_PREFIX,
                match &original_name {
                    Value::String(s) => s.clone(),
                    Value::Null => "undefined".to_string(),
                    other => other.to_string(),
                }
            );

            // Store mapping for response translation (prefixed -> original)
            tool_name_map.push((tool_name.clone(), original_name_to_string(&original_name)));

            tools.push(json!({
                "name": tool_name,
                "description": match tool_data.get("description").filter(|d| js_truthy(d)) {
                    Some(Value::String(s)) => s.clone(),
                    Some(other) => match other {
                        Value::Null => "undefined".to_string(),
                        v => v.to_string(),
                    },
                    None => String::new(),
                },
                "input_schema": match tool_data.get("parameters").filter(|p| js_truthy(p)) {
                    Some(p) => p.clone(),
                    None => match tool_data.get("input_schema").filter(|p| js_truthy(p)) {
                        Some(p) => p.clone(),
                        None => json!({"type": "object", "properties": {}, "required": []}),
                    },
                }
            }));
        }

        if !tools.is_empty() {
            if let Some(last) = tools.last_mut() {
                if let Value::Object(o) = last {
                    o.insert(
                        "cache_control".to_string(),
                        json!({"type": "ephemeral", "ttl": "1h"}),
                    );
                }
            }
        }
        result.insert("tools".to_string(), Value::Array(tools));
    }

    // Tool choice
    if js_truthy_opt(body.get("tool_choice")) {
        result.insert(
            "tool_choice".to_string(),
            convert_open_ai_tool_choice(body.get("tool_choice").unwrap()),
        );
    }

    // Thinking is normalized centrally by applyThinking (thinkingUnified.js) after translation.

    // Attach toolNameMap to result for response translation
    // ponytail: JS Map -> object JSON di sini (lihat header file).
    if !tool_name_map.is_empty() {
        let mut map = Map::new();
        for (k, v) in &tool_name_map {
            map.insert(k.clone(), json!(v));
        }
        result.insert("_toolNameMap".to_string(), Value::Object(map));
    }

    Value::Object(result)
}

fn original_name_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "undefined".to_string(),
        other => other.to_string(),
    }
}

/// `convertToolResultContent(content)` — A tool message may carry an OpenAI
/// content array (text + image_url parts). Claude tool_result content
/// accepts image blocks, but not OpenAI image_url parts. Strings are passed
/// through untouched.
fn convert_tool_result_content(content: &Value) -> Value {
    let Value::Array(arr) = content else {
        return content.clone();
    };

    let mut parts: Vec<Value> = Vec::new();
    for part in arr {
        if type_is(part, OPENAI_BLOCK::TEXT) && js_truthy_opt(part.get("text")) {
            parts.push(json!({
                "type": CLAUDE_BLOCK::TEXT,
                "text": part.get("text").cloned().unwrap_or(Value::Null)
            }));
        } else if type_is(part, OPENAI_BLOCK::IMAGE_URL)
            && part.get("image_url").is_some_and(js_truthy)
            && js_truthy_opt(part.get("image_url").and_then(|u| u.get("url")))
        {
            let url = part
                .get("image_url")
                .and_then(|u| u.get("url"))
                .and_then(|u| u.as_str())
                .unwrap_or("")
                .to_string();
            if let Some((mime_type, base64)) = parse_data_uri(&url) {
                parts.push(json!({
                    "type": CLAUDE_BLOCK::IMAGE,
                    "source": {"type": "base64", "media_type": mime_type, "data": base64}
                }));
            } else if url.starts_with("http://") || url.starts_with("https://") {
                parts.push(json!({
                    "type": CLAUDE_BLOCK::IMAGE,
                    "source": {"type": "url", "url": url}
                }));
            }
        } else if type_is(part, CLAUDE_BLOCK::IMAGE) && js_truthy_opt(part.get("source")) {
            parts.push(json!({
                "type": CLAUDE_BLOCK::IMAGE,
                "source": part.get("source").cloned().unwrap_or(Value::Null)
            }));
        }
    }

    // Nothing convertible: keep the original payload rather than sending an empty result.
    if parts.is_empty() {
        content.clone()
    } else {
        Value::Array(parts)
    }
}

/// Zed's Anthropic wire types (and other strict serde parsers) require
/// `is_error` as a non-optional bool on every tool_result. Anthropic's
/// public API treats it as optional (default false), so always emitting is
/// safe for all Claude targets.
fn resolve_tool_result_is_error(source: Option<&Value>) -> bool {
    let Some(source) = source.filter(|s| s.is_object()) else {
        return false;
    };
    if source.get("is_error").and_then(|v| v.as_bool()) == Some(true) {
        return true;
    }
    if source.get("status").and_then(|v| v.as_str()) == Some("error") {
        return true;
    }
    false
}

fn build_tool_result_block(tool_use_id: Option<&Value>, content: &Value, source: Option<&Value>) -> Value {
    json!({
        "type": CLAUDE_BLOCK::TOOL_RESULT,
        "tool_use_id": tool_use_id.cloned().unwrap_or(Value::Null),
        "content": content.clone(),
        "is_error": resolve_tool_result_is_error(source)
    })
}

/// `getContentBlocksFromMessage(msg, toolNameMap = new Map())` — Get content
/// blocks from single message.
fn get_content_blocks_from_message(msg: &Value, _tool_name_map: &[(String, String)]) -> Vec<Value> {
    let mut blocks: Vec<Value> = Vec::new();
    let role = str_field(msg, "role");

    if role == Some(ROLE::TOOL) {
        let content = msg.get("content").cloned().unwrap_or(Value::Null);
        let converted = convert_tool_result_content(&content);
        blocks.push(build_tool_result_block(msg.get("tool_call_id"), &converted, Some(msg)));
    } else if role == Some(ROLE::USER) {
        match msg.get("content") {
            Some(Value::String(s)) => {
                if !s.is_empty() {
                    blocks.push(json!({"type": CLAUDE_BLOCK::TEXT, "text": s}));
                }
            }
            Some(Value::Array(parts)) => {
                for part in parts {
                    if type_is(part, OPENAI_BLOCK::TEXT) && js_truthy_opt(part.get("text")) {
                        blocks.push(json!({
                            "type": CLAUDE_BLOCK::TEXT,
                            "text": part.get("text").cloned().unwrap_or(Value::Null)
                        }));
                    } else if type_is(part, CLAUDE_BLOCK::TOOL_RESULT) {
                        let content = part.get("content").cloned().unwrap_or(Value::Null);
                        blocks.push(build_tool_result_block(
                            part.get("tool_use_id"),
                            &content,
                            Some(part),
                        ));
                    } else if type_is(part, OPENAI_BLOCK::IMAGE_URL) {
                        let url_val = part.get("image_url").and_then(|u| u.get("url"));
                        let url = url_val.and_then(|u| u.as_str()).unwrap_or("");
                        if let Some((mime_type, base64)) = parse_data_uri(url) {
                            blocks.push(json!({
                                "type": CLAUDE_BLOCK::IMAGE,
                                "source": {"type": "base64", "media_type": mime_type, "data": base64}
                            }));
                        } else if url.starts_with("http://") || url.starts_with("https://") {
                            blocks.push(json!({
                                "type": CLAUDE_BLOCK::IMAGE,
                                "source": {"type": "url", "url": url}
                            }));
                        }
                    } else if type_is(part, OPENAI_BLOCK::IMAGE) && js_truthy_opt(part.get("source")) {
                        blocks.push(json!({
                            "type": CLAUDE_BLOCK::IMAGE,
                            "source": part.get("source").cloned().unwrap_or(Value::Null)
                        }));
                    } else if type_is(part, OPENAI_BLOCK::FILE) && js_truthy_opt(part.get("file")) {
                        // OpenAI file block -> Claude document (PDF only; Claude rejects other mimes).
                        let file_data = part.get("file").and_then(|f| f.get("file_data"));
                        let parsed = file_data.and_then(|v| v.as_str()).and_then(parse_data_uri);
                        if let Some((mime_type, base64)) = parsed {
                            if mime_type == "application/pdf" {
                                blocks.push(json!({
                                    "type": CLAUDE_BLOCK::DOCUMENT,
                                    "source": {"type": "base64", "media_type": mime_type, "data": base64}
                                }));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    } else if role == Some(ROLE::ASSISTANT) {
        if let Some(Value::Array(parts)) = msg.get("content").filter(|c| c.is_array()) {
            let parts = parts.clone();
            for part in &parts {
                if type_is(part, OPENAI_BLOCK::TEXT) && js_truthy_opt(part.get("text")) {
                    blocks.push(json!({
                        "type": CLAUDE_BLOCK::TEXT,
                        "text": part.get("text").cloned().unwrap_or(Value::Null)
                    }));
                } else if type_is(part, CLAUDE_BLOCK::TOOL_USE) {
                    // Tool name already has prefix from tool declarations, keep as-is
                    blocks.push(json!({
                        "type": CLAUDE_BLOCK::TOOL_USE,
                        "id": part.get("id").cloned().unwrap_or(Value::Null),
                        "name": part.get("name").cloned().unwrap_or(Value::Null),
                        "input": part.get("input").cloned().unwrap_or(Value::Null)
                    }));
                } else if type_is(part, CLAUDE_BLOCK::THINKING) {
                    // Include thinking block but strip cache_control (not allowed on thinking blocks)
                    let mut thinking_block = part.as_object().cloned().unwrap_or_default();
                    thinking_block.remove("cache_control");
                    blocks.push(Value::Object(thinking_block));
                }
            }
        } else if js_truthy_opt(msg.get("content")) {
            let content = msg.get("content").unwrap();
            let text = match content {
                Value::String(s) => s.clone(),
                _ => extract_text_content_with(content, "\n"),
            };
            if !text.is_empty() {
                blocks.push(json!({"type": CLAUDE_BLOCK::TEXT, "text": text}));
            }
        }

        if msg.get("tool_calls").is_some_and(|t| t.is_array()) {
            let tool_calls = msg.get("tool_calls").and_then(|t| t.as_array()).unwrap().clone();
            for tc in &tool_calls {
                if type_is(tc, OPENAI_BLOCK::FUNCTION) {
                    // Apply prefix to tool name
                    let func = tc.get("function");
                    let name_val = func.and_then(|f| f.get("name"));
                    let tool_name = format!(
                        "{}{}",
                        CLAUDE_OAUTH_TOOL_PREFIX,
                        match name_val {
                            Some(Value::String(s)) => s.clone(),
                            Some(Value::Null) | None => "undefined".to_string(),
                            Some(other) => other.to_string(),
                        }
                    );
                    let arguments = func
                        .and_then(|f| f.get("arguments"))
                        .cloned()
                        .unwrap_or(Value::Null);
                    blocks.push(json!({
                        "type": CLAUDE_BLOCK::TOOL_USE,
                        "id": tc.get("id").cloned().unwrap_or(Value::Null),
                        "name": tool_name,
                        "input": safe_parse_json(&arguments, arguments.clone())
                    }));
                }
            }
        }
    }

    blocks
}

// Convert OpenAI tool choice to Claude format.
// Claude only accepts tool_choice.type of "auto" | "any" | "tool" | "none";
// anything else (e.g. OpenAI's "function") triggers a 400, so we never pass an
// unrecognized type through.
const CLAUDE_TOOL_CHOICE_TYPES: &[&str] = &["auto", "any", "tool", "none"];

fn convert_open_ai_tool_choice(choice: &Value) -> Value {
    if !js_truthy(choice) {
        return json!({"type": "auto"});
    }

    // OpenAI string forms: "auto" | "none" | "required"
    if let Value::String(s) = choice {
        if s == "required" {
            return json!({"type": "any"});
        }
        return json!({"type": "auto"}); // "auto", "none", or anything unexpected
    }

    if choice.is_object() {
        // OpenAI forced tool: { type: "function", function: { name } }.
        // Checked before the native pass-through below, because the OpenAI shape
        // also carries a `.type` ("function") that Claude rejects.
        if let Some(name) = choice
            .get("function")
            .and_then(|f| f.get("name"))
            .filter(|n| js_truthy(n))
        {
            return json!({"type": "tool", "name": name.clone()});
        }
        // Already Claude-native — only pass through types Claude actually accepts,
        // so a malformed or unknown type can never leak into the upstream request.
        if str_field(choice, "type").is_some_and(|t| CLAUDE_TOOL_CHOICE_TYPES.contains(&t)) {
            return choice.clone();
        }
    }

    json!({"type": "auto"})
}

/// `openaiToClaudeRequestForAntigravity(model, body, stream)` — OpenAI ->
/// Claude format for Antigravity (without system prompt modifications).
pub fn open_ai_to_claude_request_for_antigravity(model: &str, body: &Value, stream: bool) -> Value {
    let mut result = open_ai_to_claude_request(model, body, stream);
    let Some(result_obj) = result.as_object_mut() else {
        return result;
    };

    // Remove Claude Code system prompt, keep only user's system messages
    if result_obj
        .get("system")
        .is_some_and(|s| s.is_array())
    {
        let system_arr = result_obj
            .get("system")
            .and_then(|s| s.as_array())
            .unwrap()
            .clone();
        let filtered: Vec<Value> = system_arr
            .into_iter()
            .filter(|block| {
                let text = block.get("text").and_then(|t| t.as_str());
                !(text.is_some_and(|t| t.contains("You are Claude Code")))
            })
            .collect();
        if filtered.is_empty() {
            result_obj.remove("system");
        } else {
            result_obj.insert("system".to_string(), Value::Array(filtered));
        }
    }

    // Strip prefix from tool names for Antigravity (doesn't use Claude OAuth)
    if result_obj.get("tools").is_some_and(|t| t.is_array()) {
        let tools = result_obj
            .get("tools")
            .and_then(|t| t.as_array())
            .unwrap()
            .clone();
        let updated: Vec<Value> = tools
            .into_iter()
            .map(|tool| {
                let name_owned = tool
                    .get("name")
                    .and_then(|n| n.as_str())
                    .filter(|n| n.starts_with(CLAUDE_OAUTH_TOOL_PREFIX))
                    .map(|s| s.to_string());
                match name_owned {
                    Some(name) => {
                        let mut tool = tool;
                        if let Value::Object(o) = &mut tool {
                            o.insert(
                                "name".to_string(),
                                json!(&name[CLAUDE_OAUTH_TOOL_PREFIX.len()..]),
                            );
                        }
                        tool
                    }
                    None => tool,
                }
            })
            .collect();
        result_obj.insert("tools".to_string(), Value::Array(updated));
    }

    // Strip prefix from tool_use in messages
    if result_obj.get("messages").is_some_and(|m| m.is_array()) {
        let messages = result_obj
            .get("messages")
            .and_then(|m| m.as_array())
            .unwrap()
            .clone();
        let updated: Vec<Value> = messages
            .into_iter()
            .map(|msg| {
                if !msg.get("content").is_some_and(|c| c.is_array()) {
                    return msg;
                }
                let mut msg = msg;
                let content = msg
                    .get("content")
                    .and_then(|c| c.as_array())
                    .unwrap()
                    .clone();
                let updated_content: Vec<Value> = content
                    .into_iter()
                    .map(|block| {
                        let name_owned = block
                            .get("name")
                            .and_then(|n| n.as_str())
                            .filter(|n| n.starts_with(CLAUDE_OAUTH_TOOL_PREFIX))
                            .map(|s| s.to_string());
                        let is_tool_use = type_is(&block, CLAUDE_BLOCK::TOOL_USE);
                        match (is_tool_use, name_owned) {
                            (true, Some(name)) => {
                                let mut block = block;
                                if let Value::Object(o) = &mut block {
                                    o.insert(
                                        "name".to_string(),
                                        json!(&name[CLAUDE_OAUTH_TOOL_PREFIX.len()..]),
                                    );
                                }
                                block
                            }
                            _ => block,
                        }
                    })
                    .collect();
                if let Value::Object(o) = &mut msg {
                    o.insert("content".to_string(), Value::Array(updated_content));
                }
                msg
            })
            .collect();
        result_obj.insert("messages".to_string(), Value::Array(updated));
    }

    result
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.OPENAI, FORMATS.CLAUDE, openaiToClaudeRequest, null)`.
pub fn register_openai_claude_request() {
    crate::open_sse_translator::register_request(
        FORMATS::OPENAI,
        FORMATS::CLAUDE,
        |model, body, stream, _credentials, _opts| {
            open_ai_to_claude_request(model, body, stream)
        },
    );
}
