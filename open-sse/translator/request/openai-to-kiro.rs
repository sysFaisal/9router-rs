//! Port dari 9router `open-sse/translator/request/openai-to-kiro.js`.
//! Translator: OpenAI Chat Completions -> Kiro / AWS CodeWhisperer
//! `GenerateAssistantResponse` payload.
//! Mapping nama JS->Rust: `safeJSONParse` -> `safe_json_parse`,
//! `convertMessages` -> `convert_messages`, `openaiToKiroRequest` ->
//! `open_ai_to_kiro_request`.
//!
//! Registrasi dilakukan eksplisit oleh [`super::super::init_translators`]
//! via [`register_openai_kiro_request`] (`register` di akhir file asal).
//!
//! Dependensi dipakai apa adanya dari modul yang sudah terport:
//! `crate::open_sse_config_kiro_constants`,
//! `crate::open_sse_translator::concerns_kiro_conversation`,
//! `crate::open_sse_translator::concerns_image::parse_data_uri`,
//! `crate::open_sse_utils_kiro_session_replay`,
//! `crate::open_sse_utils_session_manager`, schema `ROLE`/`OPENAI_BLOCK`/
//! `CLAUDE_BLOCK`/`DEFAULT_IMAGE_MIME`, `uuid` v4 untuk `uuidv4()` JS.
//!
//! Perbedaan yang dipaksa bahasa:
//! - Hint non-enumerable JS `Object.defineProperty(payload,
//!   "_kiroUpstreamModel", ...)` tidak ditulis ke `Value` payload (lihat
//!   `claude-to-kiro.rs`).
//! - `_toolNameMap` asal adalah JS `Map`; di Rust diteruskan sebagai object
//!   pada key `_toolNameMap` bila non-kosong (pola `openai-to-claude.rs`).
//! - `continuationId` asal dihitung untuk efek registrasi store-nya tetapi
//!   tidak dipakai payload; dipertahankan sebagai panggilan nyata.
//! - `maxTokens` asal selalu literal `32000` (bukan dari body).

use serde_json::{Map, Value};

use crate::open_sse_config_kiro_constants::{
    apply_kiro_thinking_override, build_kiro_additional_model_request_fields_for_model,
    build_thinking_system_prefix, resolve_default_profile_arn, resolve_kiro_model_intent,
    resolve_kiro_thinking_budget, uses_kiro_native_gpt_effort, KIRO_AGENTIC_SYSTEM_PROMPT,
};
use crate::open_sse_translator::concerns_image::parse_data_uri;
use crate::open_sse_translator::concerns_kiro_conversation::{
    canonicalize_kiro_conversation, kiro_empty_user_content, normalize_kiro_tool_specs,
    CanonicalizeParams,
};
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{CLAUDE_BLOCK, DEFAULT_IMAGE_MIME, OPENAI_BLOCK, ROLE};
use crate::open_sse_translator::TranslationOptions;
use crate::open_sse_utils_kiro_session_replay::{
    apply_kiro_session_replay, ApplyKiroSessionReplayParams,
};
use crate::open_sse_utils_session_manager::{
    resolve_continuation_id, resolve_session_identity, ResolveContinuationOptions,
    ResolveSessionIdentityOptions,
};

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

fn js_join_element(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Array(items) => items
            .iter()
            .map(js_join_element)
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

fn js_join(items: &[Value], sep: &str) -> String {
    items
        .iter()
        .map(js_join_element)
        .collect::<Vec<_>>()
        .join(sep)
}

fn js_string_coerce(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Array(items) => items
            .iter()
            .map(js_join_element)
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

/// `new Date().toISOString()` — format UTC milidetik persis JS.
fn now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// `parsed.mimeType.split("/")[1] || parsed.mimeType` / `mediaType.split("/")[1] || mediaType` asal.
fn image_format(media_type: &str) -> String {
    match media_type.split('/').nth(1) {
        Some(seg) if !seg.is_empty() => seg.to_string(),
        _ => media_type.to_string(),
    }
}

fn credential_string(credentials: Option<&Value>, key: &str) -> Option<String> {
    credentials
        .and_then(|c| c.get(key))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

/// Safely parse JSON string, returning fallback on failure
/// (`safeJSONParse` lokal asal). Non-string dikembalikan apa adanya;
/// `null`/`undefined` menjadi fallback (`str ?? fallback`).
fn safe_json_parse(str_value: Option<&Value>, fallback: Value) -> Value {
    let Some(str_value) = str_value else {
        return fallback;
    };
    let Value::String(s) = str_value else {
        return if str_value.is_null() {
            fallback
        } else {
            str_value.clone()
        };
    };
    serde_json::from_str::<Value>(s).unwrap_or(fallback)
}

/// `flushPending` lokal asal.
#[allow(clippy::too_many_arguments)]
fn flush_pending(
    current_role: Option<&Value>,
    pending_user_content: &mut Vec<Value>,
    pending_assistant_content: &mut Vec<Value>,
    pending_tool_results: &mut Vec<Value>,
    pending_images: &mut Vec<Value>,
    history: &mut Vec<Value>,
    current_message: &mut Option<Value>,
) {
    if current_role == Some(&Value::String(ROLE::USER.to_string())) {
        let joined = js_join(pending_user_content, "\n\n");
        let trimmed = joined.trim();
        let content = if !trimmed.is_empty() {
            trimmed.to_string()
        } else {
            kiro_empty_user_content(!pending_tool_results.is_empty()).to_string()
        };
        let mut user_input = Map::new();
        user_input.insert("content".to_string(), Value::String(content));
        user_input.insert("modelId".to_string(), Value::String(String::new()));
        if !pending_images.is_empty() {
            user_input.insert(
                "images".to_string(),
                Value::Array(std::mem::take(pending_images)),
            );
        }
        if !pending_tool_results.is_empty() {
            let mut context = Map::new();
            context.insert(
                "toolResults".to_string(),
                Value::Array(std::mem::take(pending_tool_results)),
            );
            user_input.insert(
                "userInputMessageContext".to_string(),
                Value::Object(context),
            );
        }
        let user_msg = serde_json::json!({"userInputMessage": Value::Object(user_input)});
        history.push(user_msg.clone());
        *current_message = Some(user_msg);
        pending_user_content.clear();
        pending_tool_results.clear();
        pending_images.clear();
    } else if current_role == Some(&Value::String(ROLE::ASSISTANT.to_string())) {
        let joined = js_join(pending_assistant_content, "\n\n");
        let trimmed = joined.trim();
        let content = if trimmed.is_empty() {
            "...".to_string()
        } else {
            trimmed.to_string()
        };
        history.push(serde_json::json!({
            "assistantResponseMessage": {"content": content}
        }));
        pending_assistant_content.clear();
    }
}

/// Convert OpenAI messages to Kiro format (`convertMessages` asal).
/// Rules: system/tool/user -> user role, merge consecutive same roles.
fn convert_messages(messages: &[Value], model: &str) -> (Vec<Value>, Value) {
    let mut history: Vec<Value> = Vec::new();
    let mut current_message: Option<Value> = None;

    let mut pending_user_content: Vec<Value> = Vec::new();
    let mut pending_assistant_content: Vec<Value> = Vec::new();
    let mut pending_tool_results: Vec<Value> = Vec::new();
    let mut pending_images: Vec<Value> = Vec::new();
    let mut current_role: Option<Value> = None;

    for msg in messages {
        let mut role = msg.get("role").cloned().unwrap_or(Value::Null);

        // Normalize: system/tool -> user
        let was_system = role == Value::String(ROLE::SYSTEM.to_string());
        if role == Value::String(ROLE::SYSTEM.to_string())
            || role == Value::String(ROLE::TOOL.to_string())
        {
            role = Value::String(ROLE::USER.to_string());
        }

        if current_role.is_some() && role != current_role.clone().unwrap() {
            flush_pending(
                current_role.as_ref(),
                &mut pending_user_content,
                &mut pending_assistant_content,
                &mut pending_tool_results,
                &mut pending_images,
                &mut history,
                &mut current_message,
            );
        }
        current_role = Some(role.clone());

        if role == Value::String(ROLE::USER.to_string()) {
            let mut content = String::new();
            match msg.get("content") {
                Some(Value::String(s)) => content = s.clone(),
                Some(Value::Array(parts)) => {
                    let mut text_parts: Vec<Value> = Vec::new();
                    for c in parts {
                        let ctype = c.get("type").and_then(|t| t.as_str());
                        let text_truthy = c.get("text").is_some_and(js_truthy);
                        if ctype == Some(OPENAI_BLOCK::TEXT) || text_truthy {
                            text_parts.push(match c.get("text") {
                                Some(v) if js_truthy(v) => v.clone(),
                                _ => Value::String(String::new()),
                            });
                        } else if ctype == Some(OPENAI_BLOCK::IMAGE_URL) {
                            let url_val = c.get("image_url").and_then(|u| u.get("url"));
                            let url = url_val.and_then(|u| u.as_str()).unwrap_or("");
                            match parse_data_uri(Some(url)) {
                                Some((mime_type, base64)) => {
                                    pending_images.push(serde_json::json!({
                                        "format": image_format(&mime_type),
                                        "source": {"bytes": base64}
                                    }));
                                }
                                None => {
                                    if url.starts_with("http://") || url.starts_with("https://") {
                                        text_parts.push(Value::String(format!("[Image: {url}]")));
                                    }
                                }
                            }
                        } else if ctype == Some(CLAUDE_BLOCK::IMAGE) {
                            let source_ok = c
                                .get("source")
                                .and_then(|s| s.get("type"))
                                .and_then(|t| t.as_str())
                                == Some("base64")
                                && c.get("source")
                                    .and_then(|s| s.get("data"))
                                    .is_some_and(js_truthy);
                            if source_ok {
                                let source = c.get("source").unwrap();
                                let media_type = source
                                    .get("media_type")
                                    .and_then(|t| t.as_str())
                                    .filter(|t| !t.is_empty())
                                    .unwrap_or(DEFAULT_IMAGE_MIME);
                                pending_images.push(serde_json::json!({
                                    "format": image_format(media_type),
                                    "source": {"bytes": source.get("data").cloned().unwrap_or(Value::Null)}
                                }));
                            }
                        }
                    }
                    content = js_join(&text_parts, "\n");

                    // Check for tool_result blocks
                    for block in parts
                        .iter()
                        .filter(|c| c.get("type").and_then(|t| t.as_str()) == Some(CLAUDE_BLOCK::TOOL_RESULT))
                    {
                        let text = match block.get("content") {
                            Some(Value::Array(inner)) => {
                                let texts: Vec<Value> = inner
                                    .iter()
                                    .map(|c| match c.get("text").filter(|t| js_truthy(t)) {
                                        Some(t) => t.clone(),
                                        None => Value::String(String::new()),
                                    })
                                    .collect();
                                js_join(&texts, "\n")
                            }
                            Some(Value::String(s)) => s.clone(),
                            _ => String::new(),
                        };
                        pending_tool_results.push(serde_json::json!({
                            "toolUseId": block.get("tool_use_id").cloned().unwrap_or(Value::Null),
                            "status": if block.get("is_error").is_some_and(js_truthy) {
                                "error"
                            } else {
                                "success"
                            },
                            "content": [{"text": text}]
                        }));
                    }
                }
                _ => {}
            }

            // Handle tool role (from normalized)
            if msg.get("role").and_then(|r| r.as_str()) == Some(ROLE::TOOL) {
                let tool_content = match msg.get("content") {
                    Some(Value::String(s)) => s.clone(),
                    _ => String::new(),
                };
                let is_error = msg.get("is_error").is_some_and(js_truthy)
                    || msg.get("status").and_then(|s| s.as_str()) == Some("error");
                pending_tool_results.push(serde_json::json!({
                    "toolUseId": msg.get("tool_call_id").cloned().unwrap_or(Value::Null),
                    "status": if is_error { "error" } else { "success" },
                    "content": [{"text": tool_content}]
                }));
            } else if !content.is_empty() {
                // <instructions> tags: Claude models treat these as authoritative directives.
                pending_user_content.push(Value::String(if was_system {
                    format!("<instructions>\n{content}\n</instructions>")
                } else {
                    content
                }));
            }
        } else if role == Value::String(ROLE::ASSISTANT.to_string()) {
            let mut text_content = String::new();
            let mut tool_uses: Vec<Value> = Vec::new();

            match msg.get("content") {
                Some(Value::Array(parts)) => {
                    let texts: Vec<Value> = parts
                        .iter()
                        .filter(|c| c.get("type").and_then(|t| t.as_str()) == Some(OPENAI_BLOCK::TEXT))
                        .map(|b| match b.get("text") {
                            Some(v) => v.clone(),
                            None => Value::String("undefined".to_string()),
                        })
                        .collect();
                    text_content = js_join(&texts, "\n").trim().to_string();
                    tool_uses = parts
                        .iter()
                        .filter(|c| c.get("type").and_then(|t| t.as_str()) == Some(CLAUDE_BLOCK::TOOL_USE))
                        .cloned()
                        .collect();
                }
                Some(Value::String(s)) => text_content = s.trim().to_string(),
                _ => {}
            }

            if let Some(calls) = msg.get("tool_calls").and_then(|t| t.as_array()) {
                if !calls.is_empty() {
                    tool_uses = calls.clone();
                }
            }

            if !text_content.is_empty() {
                pending_assistant_content.push(Value::String(text_content));
            }

            if !tool_uses.is_empty() {
                flush_pending(
                    current_role.as_ref(),
                    &mut pending_user_content,
                    &mut pending_assistant_content,
                    &mut pending_tool_results,
                    &mut pending_images,
                    &mut history,
                    &mut current_message,
                );

                let mapped: Vec<Value> = tool_uses
                    .iter()
                    .map(|tc| {
                        let id = match tc.get("id").filter(|v| js_truthy(v)) {
                            Some(v) => v.clone(),
                            None => Value::String(uuid::Uuid::new_v4().to_string()),
                        };
                        match tc.get("function") {
                            Some(function) => serde_json::json!({
                                "toolUseId": id,
                                "name": function.get("name").cloned().unwrap_or(Value::Null),
                                "input": safe_json_parse(function.get("arguments"), serde_json::json!({}))
                            }),
                            None => serde_json::json!({
                                "toolUseId": id,
                                "name": tc.get("name").cloned().unwrap_or(Value::Null),
                                "input": match tc.get("input").filter(|v| js_truthy(v)) {
                                    Some(v) => v.clone(),
                                    _ => serde_json::json!({})
                                }
                            }),
                        }
                    })
                    .collect();
                if let Some(last) = history.last_mut() {
                    let has_assistant = last
                        .get("assistantResponseMessage")
                        .is_some_and(js_truthy);
                    if has_assistant {
                        if let Some(assistant) = last
                            .get_mut("assistantResponseMessage")
                            .and_then(|a| a.as_object_mut())
                        {
                            assistant.insert("toolUses".to_string(), Value::Array(mapped));
                        }
                    }
                }

                current_role = None;
            }
        }
    }

    if current_role.is_some() {
        flush_pending(
            current_role.as_ref(),
            &mut pending_user_content,
            &mut pending_assistant_content,
            &mut pending_tool_results,
            &mut pending_images,
            &mut history,
            &mut current_message,
        );
    }

    for i in (0..history.len()).rev() {
        if history[i].get("userInputMessage").is_some_and(js_truthy) {
            current_message = Some(history.remove(i));
            break;
        }
    }

    for item in history.iter_mut() {
        let clear_empty_context = item
            .get("userInputMessage")
            .and_then(|u| u.get("userInputMessageContext"))
            .and_then(|c| c.as_object())
            .is_some_and(|c| c.is_empty());
        if clear_empty_context {
            if let Some(user) = item
                .get_mut("userInputMessage")
                .and_then(|u| u.as_object_mut())
            {
                user.remove("userInputMessageContext");
            }
        }
        let needs_model = item.get("userInputMessage").is_some()
            && !item
                .get("userInputMessage")
                .and_then(|u| u.get("modelId"))
                .is_some_and(js_truthy);
        if needs_model {
            if let Some(user) = item
                .get_mut("userInputMessage")
                .and_then(|u| u.as_object_mut())
            {
                user.insert("modelId".to_string(), Value::String(model.to_string()));
            }
        }
    }

    let mut merged_history: Vec<Value> = Vec::new();
    for current in history {
        let prev_is_user = merged_history
            .last()
            .and_then(|p| p.get("userInputMessage"))
            .is_some();
        let current_is_user = current.get("userInputMessage").is_some();
        if current_is_user && prev_is_user {
            let prev = merged_history.last_mut().expect("prev user turn");
            let cur_content = current
                .get("userInputMessage")
                .and_then(|u| u.get("content"))
                .map(js_string_coerce)
                .unwrap_or_else(|| "undefined".to_string());
            if let Some(prev_user) = prev
                .get_mut("userInputMessage")
                .and_then(|u| u.as_object_mut())
            {
                let prev_content = prev_user
                    .get("content")
                    .map(js_string_coerce)
                    .unwrap_or_else(|| "undefined".to_string());
                prev_user.insert(
                    "content".to_string(),
                    Value::String(format!("{prev_content}\n\n{cur_content}")),
                );
                let cur_ctx = current
                    .get("userInputMessage")
                    .and_then(|u| u.get("userInputMessageContext"))
                    .cloned();
                if let Some(cur_ctx) = cur_ctx {
                    let prev_has_ctx = prev_user
                        .get("userInputMessageContext")
                        .is_some_and(js_truthy);
                    if !prev_has_ctx {
                        prev_user.insert("userInputMessageContext".to_string(), cur_ctx);
                    } else if let Some(prev_ctx) = prev_user
                        .get_mut("userInputMessageContext")
                        .and_then(|c| c.as_object_mut())
                    {
                        let cur_results = cur_ctx
                            .get("toolResults")
                            .and_then(|r| r.as_array())
                            .cloned();
                        if let Some(cur_results) = cur_results.filter(|r| !r.is_empty()) {
                            let mut merged = prev_ctx
                                .get("toolResults")
                                .and_then(|r| r.as_array())
                                .cloned()
                                .unwrap_or_default();
                            merged.extend(cur_results);
                            prev_ctx.insert("toolResults".to_string(), Value::Array(merged));
                        }
                        let cur_tools = cur_ctx
                            .get("tools")
                            .and_then(|t| t.as_array())
                            .cloned();
                        if let Some(cur_tools) = cur_tools.filter(|t| !t.is_empty()) {
                            let mut merged = prev_ctx
                                .get("tools")
                                .and_then(|t| t.as_array())
                                .cloned()
                                .unwrap_or_default();
                            merged.extend(cur_tools);
                            prev_ctx.insert("tools".to_string(), Value::Array(merged));
                        }
                    }
                }
            }
        } else {
            merged_history.push(current);
        }
    }

    let current_message = current_message.unwrap_or_else(|| {
        serde_json::json!({"userInputMessage": {"content": "", "modelId": model}})
    });

    (merged_history, current_message)
}

/// Build Kiro payload from OpenAI format (`openaiToKiroRequest` asal).
pub fn open_ai_to_kiro_request(
    model: &str,
    body: &Value,
    _stream: bool,
    credentials: Option<&Value>,
    _translation_options: &TranslationOptions,
) -> Value {
    let messages: Vec<Value> = body
        .get("messages")
        .and_then(|m| m.as_array())
        .cloned()
        .filter(|m| js_truthy(&Value::Array(m.clone())))
        .unwrap_or_default();
    let tools: Vec<Value> = body
        .get("tools")
        .and_then(|t| t.as_array())
        .cloned()
        .unwrap_or_default();
    let temperature = body.get("temperature").cloned();
    let top_p = body.get("top_p").cloned();

    let model_intent = resolve_kiro_model_intent(model);
    let upstream_model = model_intent.upstream.clone();
    let agentic = model_intent.agentic;
    let thinking_body = apply_kiro_thinking_override(body, model_intent.thinking_override.as_ref());
    let raw_headers = credentials.and_then(|c| c.get("rawHeaders"));
    let thinking_budget =
        resolve_kiro_thinking_budget(&thinking_body, raw_headers, Some(&model_intent.model));
    let additional_model_request_fields =
        build_kiro_additional_model_request_fields_for_model(&thinking_body, Some(&upstream_model));
    let uses_native_gpt_effort =
        uses_kiro_native_gpt_effort(&thinking_body, Some(&upstream_model));

    let normalized = normalize_kiro_tool_specs(Some(&Value::Array(tools)));
    let tool_specs = normalized.specs;
    let name_map = normalized.name_map;
    let (history, current_message) = convert_messages(&messages, &upstream_model);

    let auth_method = credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|p| p.get("authMethod"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let account_bound_auth = matches!(
        auth_method.as_deref(),
        Some("api_key") | Some("idc") | Some("external_idp")
    );
    let credential_profile_arn = credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|p| p.get("profileArn"))
        .filter(|v| js_truthy(v))
        .cloned();
    let profile_arn: Value = if account_bound_auth {
        credential_profile_arn.unwrap_or_else(|| Value::String(String::new()))
    } else {
        credential_profile_arn.unwrap_or_else(|| {
            Value::String(resolve_default_profile_arn(auth_method.as_deref()).to_string())
        })
    };

    let timestamp = now_iso();

    let mut system_prompt_parts: Vec<String> = Vec::new();
    if thinking_budget.is_some() && !uses_native_gpt_effort {
        system_prompt_parts.push(build_thinking_system_prefix(thinking_budget));
    }
    if agentic {
        system_prompt_parts.push(KIRO_AGENTIC_SYSTEM_PROMPT.to_string());
    }
    let system_prompt = system_prompt_parts
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    let current_time_context = format!("[Context: Current time is {timestamp}]");
    let content_prefix = [system_prompt.clone(), current_time_context.clone()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");

    let connection_id = credential_string(credentials, "connectionId");
    let session_identity = resolve_session_identity(&ResolveSessionIdentityOptions {
        headers: raw_headers.cloned(),
        body: Some(body.clone()),
        connection_id: connection_id.clone(),
        workspace_id: None,
        scope: "kiro".to_string(),
    });
    let conversation_id = session_identity.session_id.clone();
    let _continuation_id = resolve_continuation_id(&ResolveContinuationOptions {
        session_id: Some(conversation_id.clone()),
        connection_id: connection_id.clone(),
        scope: "kiro".to_string(),
        ephemeral: session_identity.ephemeral,
    });
    let replay = apply_kiro_session_replay(&ApplyKiroSessionReplayParams {
        conversation_id: Some(conversation_id.clone()),
        connection_id,
        model_id: Some(upstream_model.clone()),
        system_prompt: system_prompt.clone(),
        content_prefix,
        current_content_prefix: current_time_context,
        history,
        current_message: Some(current_message),
    });
    let canonical = canonicalize_kiro_conversation(&CanonicalizeParams {
        history: Some(Value::Array(replay.history.clone())),
        current_message: Some(replay.current_message.clone()),
        model_id: Some(upstream_model.clone()),
        tool_specs: tool_specs.clone(),
        name_map: name_map.clone(),
    });
    if !canonical.valid {
        let joined = if canonical.errors.is_empty() {
            "unknown".to_string()
        } else {
            canonical.errors.join(", ")
        };
        eprintln!(
            "[Kiro] refusing invalid conversation (openai → kiro): {joined} | turns={}",
            canonical.history.len() + 1
        );
        return Value::Null;
    }
    let replay_current = canonical
        .current_message
        .get("userInputMessage")
        .cloned()
        .unwrap_or(Value::Null);

    let mut user_input_message = Map::new();
    user_input_message.insert(
        "content".to_string(),
        match replay_current.get("content") {
            Some(v) if js_truthy(v) => v.clone(),
            _ => Value::String(String::new()),
        },
    );
    user_input_message.insert(
        "modelId".to_string(),
        Value::String(upstream_model.clone()),
    );
    user_input_message.insert("origin".to_string(), Value::String("AI_EDITOR".to_string()));
    let images_nonempty = replay_current
        .get("images")
        .and_then(|i| i.as_array())
        .is_some_and(|a| !a.is_empty());
    if images_nonempty {
        user_input_message.insert(
            "images".to_string(),
            replay_current.get("images").cloned().unwrap(),
        );
    }
    if let Some(context) = replay_current
        .get("userInputMessageContext")
        .filter(|c| js_truthy(c))
    {
        user_input_message.insert(
            "userInputMessageContext".to_string(),
            context.clone(),
        );
    }

    let mut conversation_state = Map::new();
    conversation_state.insert(
        "chatTriggerType".to_string(),
        Value::String("MANUAL".to_string()),
    );
    conversation_state.insert(
        "conversationId".to_string(),
        Value::String(conversation_id),
    );
    conversation_state.insert(
        "currentMessage".to_string(),
        serde_json::json!({"userInputMessage": Value::Object(user_input_message)}),
    );
    conversation_state.insert(
        "history".to_string(),
        Value::Array(canonical.history.clone()),
    );

    let mut payload = Map::new();
    payload.insert(
        "conversationState".to_string(),
        Value::Object(conversation_state),
    );
    if js_truthy(&profile_arn) {
        payload.insert("profileArn".to_string(), profile_arn);
    }
    if let Some(fields) = &additional_model_request_fields {
        payload.insert("additionalModelRequestFields".to_string(), fields.clone());
    }

    // `maxTokens = 32000` selalu truthy di asal.
    let mut inference_config = Map::new();
    inference_config.insert("maxTokens".to_string(), serde_json::json!(32000));
    if let Some(temperature) = &temperature {
        inference_config.insert("temperature".to_string(), temperature.clone());
    }
    if let Some(top_p) = &top_p {
        inference_config.insert("topP".to_string(), top_p.clone());
    }
    payload.insert(
        "inferenceConfig".to_string(),
        Value::Object(inference_config),
    );

    let restored: Vec<(&String, &String)> = name_map
        .iter()
        .filter(|(original, sanitized)| original != sanitized)
        .map(|(original, sanitized)| (sanitized, original))
        .collect();
    if !restored.is_empty() {
        let mut map = Map::new();
        for (sanitized, original) in restored {
            map.insert(sanitized.clone(), Value::String(original.clone()));
        }
        payload.insert("_toolNameMap".to_string(), Value::Object(map));
    }
    Value::Object(payload)
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.OPENAI, FORMATS.KIRO, openaiToKiroRequest, null)`.
pub fn register_openai_kiro_request() {
    crate::open_sse_translator::register_request(
        FORMATS::OPENAI,
        FORMATS::KIRO,
        |model, body, stream, credentials, opts| {
            open_ai_to_kiro_request(model, body, stream, credentials, opts)
        },
    );
}
