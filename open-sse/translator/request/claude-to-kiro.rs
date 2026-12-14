//! Port dari 9router `open-sse/translator/request/claude-to-kiro.js`.
//! Translator: Claude Messages API -> Kiro / AWS CodeWhisperer
//! `GenerateAssistantResponse` payload (direct route `claude:kiro`, tanpa
//! pivot OpenAI).
//! Mapping nama JS->Rust: `convertClaudeMessagesToKiro` ->
//! `convert_claude_messages_to_kiro`, `extractClaudeSystemText` ->
//! `extract_claude_system_text`, `claudeToKiroRequest` ->
//! `claude_to_kiro_request`.
//!
//! Registrasi dilakukan eksplisit oleh [`super::super::init_translators`]
//! via [`register_claude_kiro_request`] (`register` di akhir file asal).
//!
//! Dependensi dipakai apa adanya dari modul yang sudah terport:
//! `crate::open_sse_config_kiro_constants`,
//! `crate::open_sse_translator::concerns_kiro_conversation`,
//! `crate::open_sse_utils_kiro_session_replay`,
//! `crate::open_sse_utils_session_manager`, schema `ROLE`/`CLAUDE_BLOCK`/
//! `DEFAULT_IMAGE_MIME`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - Hint non-enumerable JS `Object.defineProperty(payload,
//!   "_kiroUpstreamModel", ...)` tidak ditulis ke `Value` payload di sini —
//!   `Value::Object` selalu enumerable sehingga key itu akan bocor ke JSON
//!   upstream bila ditulis. ponytail: executor Kiro membaca model upstream
//!   dari frame EventStream/conversationState, bukan dari hint ini; bila
//!   kelak dibutuhkan, bawa lewat state terpisah seperti `_toolNameMap`.
//! - `_toolNameMap` asal adalah JS `Map` (sanitized -> original); di Rust
//!   diteruskan sebagai object `{"sanitized": "original"}` pada key
//!   `_toolNameMap` bila non-kosong (pola `openai-to-claude.rs`;
//!   `chatCore.rs` membacanya kembali ke `state.tool_name_map`).
//! - `continuationId` asal dihitung (efek samping registrasi store di
//!   `resolveContinuationId`) tetapi tidak dipakai payload; dipertahankan
//!   sebagai panggilan nyata yang hasilnya dibuang.

use serde_json::{json, Map, Value};

use crate::open_sse_config_kiro_constants::{
    apply_kiro_thinking_override, build_kiro_additional_model_request_fields_for_model,
    build_thinking_system_prefix, resolve_default_profile_arn, resolve_kiro_model_intent,
    resolve_kiro_thinking_budget, uses_kiro_native_gpt_effort, KIRO_AGENTIC_SYSTEM_PROMPT,
};
use crate::open_sse_translator::concerns_kiro_conversation::{
    canonicalize_kiro_conversation, kiro_empty_user_content, normalize_kiro_tool_specs,
    CanonicalizeParams,
};
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{CLAUDE_BLOCK, DEFAULT_IMAGE_MIME, ROLE};
use crate::open_sse_translator::TranslationOptions;
use crate::open_sse_utils_kiro_session_replay::{
    apply_kiro_session_replay, ApplyKiroSessionReplayParams,
};
use crate::open_sse_utils_session_manager::{
    resolve_continuation_id, resolve_session_identity, ResolveContinuationOptions,
    ResolveSessionIdentityOptions,
};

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

/// Koersi elemen `Array.join` JS: null/undefined -> "", sisanya `String(x)`
/// (array bergabung dengan koma, object -> "[object Object]").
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

/// `arr.join(sep)` JS atas elemen `Value`.
fn js_join(items: &[Value], sep: &str) -> String {
    items
        .iter()
        .map(js_join_element)
        .collect::<Vec<_>>()
        .join(sep)
}

/// `String(x)` JS untuk konkatinasi `+=` (null -> "null", undefined hilang
/// ditangani pemanggil sebagai argumen `Option`).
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

fn json_stringify(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

/// `new Date().toISOString()` — format UTC milidetik persis JS.
fn now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// `mediaType.split("/")[1] || mediaType` asal.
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

/// `flushPending` lokal asal — flush konten tertunda sesuai `currentRole`.
// ponytail: JS memakai closure atas variabel lokal dan aliasing object antara
// `history` dan `currentMessage`; di Rust keduanya clone terpisah. Nilai akhir
// identik untuk jalur yang dipakai (modelId ditulis di flush; mutasi history
// sesudah pop hanya menyentuh history).
#[allow(clippy::too_many_arguments)]
fn flush_pending(
    current_role: Option<&Value>,
    pending_user_content: &mut Vec<Value>,
    pending_assistant_content: &mut Vec<Value>,
    pending_tool_results: &mut Vec<Value>,
    pending_images: &mut Vec<Value>,
    history: &mut Vec<Value>,
    current_message: &mut Option<Value>,
    model: &str,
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
        user_input.insert("modelId".to_string(), Value::String(model.to_string()));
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
        let user_msg = json!({"userInputMessage": Value::Object(user_input)});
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
        history.push(json!({
            "assistantResponseMessage": {"content": content}
        }));
        pending_assistant_content.clear();
    }
}

/// Convert Claude messages to Kiro history + currentMessage
/// (`convertClaudeMessagesToKiro` asal). Kiro requires alternating
/// user/assistant turns; consecutive same-role messages are merged.
fn convert_claude_messages_to_kiro(messages: &[Value], model: &str) -> (Vec<Value>, Value) {
    let mut history: Vec<Value> = Vec::new();
    let mut current_message: Option<Value> = None;

    let mut pending_user_content: Vec<Value> = Vec::new();
    let mut pending_assistant_content: Vec<Value> = Vec::new();
    let mut pending_tool_results: Vec<Value> = Vec::new();
    let mut pending_images: Vec<Value> = Vec::new();
    // `None` mewakili `currentRole = null` asal; `Some(Null)` mewakili role
    // yang hilang (`undefined` JS) pada pesan tanpa field role.
    let mut current_role: Option<Value> = None;

    for msg in messages {
        let role = msg.get("role").cloned().unwrap_or(Value::Null);
        if current_role.is_some() && role != *current_role.as_ref().unwrap() {
            flush_pending(
                current_role.as_ref(),
                &mut pending_user_content,
                &mut pending_assistant_content,
                &mut pending_tool_results,
                &mut pending_images,
                &mut history,
                &mut current_message,
                model,
            );
        }
        current_role = Some(role.clone());

        if role == Value::String(ROLE::USER.to_string()) {
            match msg.get("content") {
                Some(Value::String(s)) => pending_user_content.push(Value::String(s.clone())),
                Some(Value::Array(blocks)) => {
                    for block in blocks {
                        let block_type = block.get("type").and_then(|t| t.as_str());
                        if block_type == Some(CLAUDE_BLOCK::TEXT) {
                            pending_user_content
                                .push(block.get("text").cloned().unwrap_or(Value::Null));
                        } else if block_type == Some(CLAUDE_BLOCK::IMAGE)
                            && block
                                .get("source")
                                .and_then(|s| s.get("type"))
                                .and_then(|t| t.as_str())
                                == Some("base64")
                        {
                            let source = block.get("source").unwrap();
                            let media_type = source
                                .get("media_type")
                                .and_then(|t| t.as_str())
                                .filter(|t| !t.is_empty())
                                .unwrap_or(DEFAULT_IMAGE_MIME);
                            pending_images.push(json!({
                                "format": image_format(media_type),
                                "source": {"bytes": source.get("data").cloned().unwrap_or(Value::Null)}
                            }));
                        } else if block_type == Some(CLAUDE_BLOCK::TOOL_RESULT) {
                            let mut result_content = String::new();
                            match block.get("content") {
                                Some(Value::String(s)) => result_content = s.clone(),
                                Some(Value::Array(inner)) => {
                                    // Images a tool returned (screenshots) ride along as user
                                    // images; Kiro tool results are text-only.
                                    let mut has_image = false;
                                    for c in inner {
                                        if c.get("type").and_then(|t| t.as_str())
                                            == Some(CLAUDE_BLOCK::IMAGE)
                                            && c.get("source")
                                                .and_then(|s| s.get("type"))
                                                .and_then(|t| t.as_str())
                                                == Some("base64")
                                        {
                                            has_image = true;
                                            let source = c.get("source").unwrap();
                                            let image_type = source
                                                .get("media_type")
                                                .and_then(|t| t.as_str())
                                                .filter(|t| !t.is_empty())
                                                .unwrap_or(DEFAULT_IMAGE_MIME);
                                            pending_images.push(json!({
                                                "format": image_format(image_type),
                                                "source": {"bytes": source.get("data").cloned().unwrap_or(Value::Null)}
                                            }));
                                        }
                                    }
                                    let text_values: Vec<Value> = inner
                                        .iter()
                                        .filter(|c| {
                                            c.get("type").and_then(|t| t.as_str())
                                                == Some(CLAUDE_BLOCK::TEXT)
                                        })
                                        .map(|c| c.get("text").cloned().unwrap_or(Value::Null))
                                        .collect();
                                    let joined = js_join(&text_values, "\n");
                                    result_content = if !joined.is_empty() {
                                        joined
                                    } else if has_image {
                                        "(image attached)".to_string()
                                    } else {
                                        json_stringify(block.get("content").unwrap())
                                    };
                                }
                                Some(other) if js_truthy(other) => {
                                    result_content = json_stringify(other);
                                }
                                _ => {}
                            }
                            pending_tool_results.push(json!({
                                "toolUseId": block.get("tool_use_id").cloned().unwrap_or(Value::Null),
                                "status": if block.get("is_error").is_some_and(js_truthy) {
                                    "error"
                                } else {
                                    "success"
                                },
                                "content": [{"text": result_content}]
                            }));
                        }
                    }
                }
                _ => {}
            }
        } else if role == Value::String(ROLE::ASSISTANT.to_string()) {
            let mut text_content = String::new();
            let mut tool_uses: Vec<Value> = Vec::new();
            match msg.get("content") {
                Some(Value::String(s)) => text_content = s.clone(),
                Some(Value::Array(blocks)) => {
                    for block in blocks {
                        let block_type = block.get("type").and_then(|t| t.as_str());
                        if block_type == Some(CLAUDE_BLOCK::TEXT) {
                            match block.get("text") {
                                Some(v) => text_content.push_str(&js_string_coerce(v)),
                                None => text_content.push_str("undefined"),
                            }
                        } else if block_type == Some(CLAUDE_BLOCK::TOOL_USE) {
                            tool_uses.push(json!({
                                "toolUseId": block.get("id").cloned().unwrap_or(Value::Null),
                                "name": block.get("name").cloned().unwrap_or(Value::Null),
                                "input": match block.get("input") {
                                    Some(v) if js_truthy(v) => v.clone(),
                                    _ => json!({})
                                }
                            }));
                        }
                    }
                }
                _ => {}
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
                    model,
                );
                if let Some(last) = history.last_mut() {
                    // JS: `lastMsg.assistantResponseMessage.toolUses = toolUses`
                    // (guard `lastMsg?.assistantResponseMessage`).
                    let has_assistant = last
                        .get("assistantResponseMessage")
                        .is_some_and(js_truthy);
                    if has_assistant {
                        if let Some(assistant) = last
                            .get_mut("assistantResponseMessage")
                            .and_then(|a| a.as_object_mut())
                        {
                            assistant.insert("toolUses".to_string(), Value::Array(tool_uses));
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
            model,
        );
    }

    // Pop the last user turn as currentMessage (skip trailing assistant turns).
    for i in (0..history.len()).rev() {
        if history[i].get("userInputMessage").is_some_and(js_truthy) {
            current_message = Some(history.remove(i));
            break;
        }
    }

    for item in history.iter_mut() {
        let clear_empty_context = item
            .get("userInputMessageContext")
            .is_none()
            && item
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

    // Merge consecutive user turns (Kiro requires alternating roles).
    let mut merged_history: Vec<Value> = Vec::new();
    for current in history {
        let prev_is_user = merged_history
            .last()
            .and_then(|p| p.get("userInputMessage"))
            .is_some_and(js_truthy);
        let current_is_user = current.get("userInputMessage").is_some_and(js_truthy);
        // JS: `current.userInputMessage && prev?.userInputMessage` — truthiness
        // object; klon `current` dipindah, jadi uji sebelum push.
        let current_has_user = current.get("userInputMessage").is_some();
        if current_has_user && current_is_user && prev_is_user {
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
                if let Some(cur_ctx) = cur_ctx.filter(|c| js_truthy(c)) {
                    let prev_has_ctx = prev_user
                        .get("userInputMessageContext")
                        .is_some_and(js_truthy)
                        .then_some(());
                    if prev_has_ctx.is_none() {
                        prev_user.insert(
                            "userInputMessageContext".to_string(),
                            cur_ctx,
                        );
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
        json!({"userInputMessage": {"content": "", "modelId": model}})
    });

    (merged_history, current_message)
}

/// `extractClaudeSystemText(system)` lokal asal.
fn extract_claude_system_text(system: Option<&Value>) -> String {
    let Some(system) = system.filter(|v| js_truthy(v)) else {
        return String::new();
    };
    if let Value::String(s) = system {
        return s.clone();
    }
    if let Value::Array(items) = system {
        return items
            .iter()
            .map(|s| {
                if let Value::String(text) = s {
                    text.clone()
                } else {
                    match s.get("text").filter(|t| js_truthy(t)) {
                        Some(t) => js_join_element(t),
                        None => String::new(),
                    }
                }
            })
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
    }
    String::new()
}

/// Build a Kiro payload directly from a Claude Messages API request body
/// (`claudeToKiroRequest` asal).
pub fn claude_to_kiro_request(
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
        .unwrap_or_default();
    let tools: Vec<Value> = body
        .get("tools")
        .and_then(|t| t.as_array())
        .cloned()
        .unwrap_or_default();
    let max_tokens: Value = match body.get("max_tokens") {
        Some(v) if js_truthy(v) => v.clone(),
        _ => json!(32000),
    };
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
    let (history, current_message) =
        convert_claude_messages_to_kiro(&messages, &upstream_model);

    // api_key / idc / external_idp must never use the shared default ARN (belongs
    // to another account → 403 "bearer token invalid"); OAuth/social fall back to it.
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

    // The system prompt travels inside the first user turn's content (contentPrefix):
    // the CodeWhisperer surface rejects a top-level `systemPrompt` with
    // 400 REQUEST_BODY_INVALID, so the value below is only a replay cache key.
    let timestamp = now_iso();
    let mut system_prompt_parts: Vec<String> = Vec::new();
    if thinking_budget.is_some() && !uses_native_gpt_effort {
        system_prompt_parts.push(build_thinking_system_prefix(thinking_budget));
    }
    if agentic {
        system_prompt_parts.push(KIRO_AGENTIC_SYSTEM_PROMPT.to_string());
    }
    let system_instruction = extract_claude_system_text(body.get("system"));
    if !system_instruction.is_empty() {
        system_prompt_parts.push(system_instruction);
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
    // canonicalizeKiroConversation() already ran its second-chance repair (flatten
    // every structured tool turn to text, then re-validate). A body that is STILL
    // invalid here cannot be made shippable, and Kiro answers it with
    // 400 {"message":"Improperly formed request.","reason":"REQUEST_BODY_INVALID"}.
    // Fail locally instead: chatCore turns a falsy return into a 400 without
    // spending an upstream call or a per-account cooldown. The taxonomy
    // (role:N | pair:N | id:N | spec:N | orphan:0 | current) names the offending
    // turn so the shape can be diagnosed from the log alone.
    if !canonical.valid {
        let joined = if canonical.errors.is_empty() {
            "unknown".to_string()
        } else {
            canonical.errors.join(", ")
        };
        eprintln!(
            "[Kiro] refusing invalid conversation (claude → kiro): {joined} | turns={}",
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
    if let Some(context) = replay_current
        .get("userInputMessageContext")
        .filter(|c| js_truthy(c))
    {
        user_input_message.insert(
            "userInputMessageContext".to_string(),
            context.clone(),
        );
    }
    if let Some(images) = replay_current.get("images").filter(|c| js_truthy(c)) {
        user_input_message.insert("images".to_string(), images.clone());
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
        json!({"userInputMessage": Value::Object(user_input_message)}),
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

    if js_truthy(&max_tokens) || temperature.is_some() || top_p.is_some() {
        let mut inference_config = Map::new();
        if js_truthy(&max_tokens) {
            inference_config.insert("maxTokens".to_string(), max_tokens.clone());
        }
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
    }

    // Kiro tool specs get sanitized names (`mcp__a__b` → `mcp_a_b`); keep the
    // reverse map so tool calls stream back under the client's own names.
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
/// `register(FORMATS.CLAUDE, FORMATS.KIRO, claudeToKiroRequest, null)`.
pub fn register_claude_kiro_request() {
    crate::open_sse_translator::register_request(
        FORMATS::CLAUDE,
        FORMATS::KIRO,
        |model, body, stream, credentials, opts| {
            claude_to_kiro_request(model, body, stream, credentials, opts)
        },
    );
}
