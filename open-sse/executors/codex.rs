//! Port dari 9router `open-sse/executors/codex.js` (710 baris).
//!
//! `CodexExecutor extends BaseExecutor("codex", PROVIDERS.codex)`:
//! - `transformRequest`: system→developer, strip server-ID, normalize tools,
//!   Responses-Lite prefix conversion, reasoning-effort suffix strip,
//!   allowlist filter; `_isCompact`/`_currentSessionId` state pada instance.
//!   JS memutasi `body` in-place; Rust menerima clone dan membalas body baru.
//! - `buildHeaders`: `session_id`, `originator: codex_cli_rs`,
//!   `ChatGPT-Account-ID`, lite header.
//! - `buildUrl`: append `/compact` saat `_isCompact`.
//! - `prefetchImages`: inline `image_url` remote → base64 (15s timeout).
//! - `execute`: SSE bootstrap peek/retry (overload/account fallback/503).
//! - `parseError`: 429 `usage_limit_reached` → `resetsAtMs`.
//!
//! ponytail (perbedaan dipaksa kontrak Rust, seam):
//! - `ExecutorRequest` tidak membawa `log`/`proxyOptions`/
//!   `clientRequestedStreaming`/`availableAccountCount`; `signal` dibawa
//!   sebagai token abort ke `ExecuteArgs` + race backoff, sedangkan
//!   `prefetch_images` tetap `signal: None`. Sisanya dibaca dari
//!   `credentials` JSON bila ada (`rawHeaders`, `connectionId`,
//!   `availableAccountCount`), lain-lain no-op. `stream` dari req menentukan
//!   `buffersJson` di peek.
//! - `_currentSessionId`/`_isCompact` adalah field instance JS; Rust trait
//!   `ChatExecutor` immutable (`&self`) — disimpan di `Mutex`/cell field dan
//!   di-set oleh `execute_common` SETELAH `transform_request` (JS order:
//!   transform → headers). Lihat upgrade path: bawa state di request jika
//!   chatCore mendukungnya.
//! - `getThinkingLevels` (`providers/thinkingLevels.rs`) terdaftar global
//!   di crate root (`open_sse_providers_thinking_levels`); seam lokal
//!   `thinking_levels_seam` hanya membatasi provider ke `codex`.
//! - `getProviderModels("cx")` untuk `responsesLite`: providerModels slice
//!   (`crate::open_sse_executors::provider_models`) hanya mengekspos
//!   `get_model_upstream_id`; flag `responsesLite` dibaca langsung dari
//!   registry `codex` via `crate::registry` (nilai identik asal).
//! - Peek meng-buffer SELURUH body upstream lalu me-replay (pola
//!   commandcode.rs): JS menahan handshake events; di sini seluruh body
//!   di-buffer, diklasifikasi per-frame dengan logika persis asal atas teks
//!   yang sama, lalu di-replay. Efek samping: streaming tertunda sampai
//!   upstream selesai; batas waktu bootstrap (heartbeat 4 menit) berlaku
//!   pada klasifikasi, bukan pada rilis stream.
//! - `refresh_credentials`/`needs_refresh` memakai
//!   `open_sse_services_oauth_credential_manager` (sudah terdaftar) +
//!   `open_sse_services_token_refresh_providers::refresh_codex_token`
//!   (sign-nya `(refresh_token) -> Option`); JS sign
//!   `refreshProviderCredentials("codex", credentials, log)` disesuaikan.
//!
//! Mapping nama: `buildHeaders -> build_headers`, `buildUrl -> build_url`,
//! `transformRequest -> transform_request`, `prefetchImages ->
//! prefetch_images`, `_peekSseTransientError -> peek_sse_transient_error`,
//! `parseError -> parse_error`, `isCodexResponsesLiteModel ->
//! is_codex_responses_lite_model`, `convertSystemToDeveloperRole ->
//! convert_system_to_developer_role`, `stripStoredItemReferences ->
//! strip_stored_item_references`, `normalizeCodexTools ->
//! normalize_codex_tools`, `resolveCacheSessionId ->
//! resolve_cache_session_id`, `normalizeReasoningEffort ->
//! normalize_reasoning_effort`, `findNestedMessage -> find_nested_message`,
//! `extractSseErrorMessage -> extract_sse_error_message`,
//! `splitSseFrames -> split_sse_frames`,
//! `extractCodexBootstrapErrorBody -> extract_codex_bootstrap_error_body`,
//! `codexOverloadPattern -> codex_overload_pattern`,
//! `classifyCodexBootstrapFrame -> classify_codex_bootstrap_frame`,
//! `codexSseErrorResponse -> codex_sse_error_response`.

#![allow(dead_code)]

use std::sync::Mutex;

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_executors::base::{credential_str, BaseExecutor, Headers};
use crate::open_sse_executors::default_executor::registry_value_to_json;

// --- konstanta asal (codex.js) ---

/// `CODEX_SSE_RETRY_PATTERNS`.
pub const CODEX_SSE_RETRY_PATTERNS: &[&str] = &["server_is_overloaded", "service_unavailable_error"];
/// `CODEX_SSE_ACCOUNT_FALLBACK_PATTERNS`.
pub const CODEX_SSE_ACCOUNT_FALLBACK_PATTERNS: &[&str] =
    &["selected model is at capacity", "model_at_capacity"];
/// `CODEX_SSE_HANDSHAKE_EVENT_TYPES`.
pub const CODEX_SSE_HANDSHAKE_EVENT_TYPES: &[&str] = &[
    "response.created",
    "response.in_progress",
    "response.metadata",
    "codex.rate_limits",
    "codex.response.metadata",
];
/// `CODEX_SSE_BOOTSTRAP_MAX_EVENTS`.
pub const CODEX_SSE_BOOTSTRAP_MAX_EVENTS: usize = 16;
/// `CODEX_SSE_HEARTBEAT_EVENT_TYPES`.
pub const CODEX_SSE_HEARTBEAT_EVENT_TYPES: &[&str] = &["keepalive"];
/// `CODEX_SSE_BOOTSTRAP_MAX_WAIT_MS`.
pub const CODEX_SSE_BOOTSTRAP_MAX_WAIT_MS: u64 = 4 * 60 * 1000;
/// `CODEX_SSE_USER_OUTPUT_PATTERNS`.
pub const CODEX_SSE_USER_OUTPUT_PATTERNS: &[&str] = &[
    "event: response.output_text.delta",
    "event: response.function_call_arguments.delta",
    "\"type\":\"response.output_text.delta\"",
    "\"type\":\"response.function_call_arguments.delta\"",
];
/// `CODEX_SSE_PEEK_BYTES`.
pub const CODEX_SSE_PEEK_BYTES: usize = 256 * 1024;
/// `CODEX_MODEL_CAPACITY_MESSAGE`.
pub const CODEX_MODEL_CAPACITY_MESSAGE: &str =
    "Selected model is at capacity. Please try a different model.";
/// `CODEX_HOSTED_TOOL_TYPES`.
pub const CODEX_HOSTED_TOOL_TYPES: &[&str] = &[
    "image_generation",
    "web_search",
    "web_search_preview",
    "file_search",
    "computer",
    "computer_use_preview",
    "code_interpreter",
    "mcp",
    "local_shell",
    "tool_search",
];
/// `CODEX_PASSTHROUGH_TOOL_TYPES`.
pub const CODEX_PASSTHROUGH_TOOL_TYPES: &[&str] = &["custom"];
/// `RESPONSES_API_ALLOWLIST`.
pub const RESPONSES_API_ALLOWLIST: &[&str] = &[
    "model",
    "input",
    "instructions",
    "tools",
    "tool_choice",
    "stream",
    "store",
    "reasoning",
    "service_tier",
    "include",
    "prompt_cache_key",
    "client_metadata",
    "text",
    "parallel_tool_calls",
];

/// `SERVER_ID_PATTERN = /^(rs|fc|resp|msg)_/`.
fn server_id_match(value: &str) -> bool {
    value.starts_with("rs_")
        || value.starts_with("fc_")
        || value.starts_with("resp_")
        || value.starts_with("msg_")
}

/// `dbg("CODEX", ...)` asal: tulis ke tracing bila debug aktif (module debugLog
/// terdaftar di crate root).
fn dbg_codex(message: &str) {
    // ponytail: `dbg` asal ter-gate env di util debugLog; di sini tracing
    // selalu tercantum (filter env yang menentukan keterbacaan).
    tracing::debug!(target: "CODEX", "{message}");
}

/// `isCodexResponsesLiteModel(model)` — `getProviderModels("cx")` asal dibaca
/// dari registry `codex` (slice providerModels tidak mengekspos list model).
pub fn is_codex_responses_lite_model(model: &str) -> bool {
    let base_id = model.replace(|c: char| false, "");
    let base_id = {
        let trimmed = model.trim_end();
        match trimmed.rfind('(') {
            Some(idx) if trimmed.ends_with(')') && !trimmed[..idx].contains('(') => {
                trimmed[..idx].trim().to_string()
            }
            _ => base_id.trim_end_matches(|c: char| c == ' ').to_string(),
        }
    };
    let Some(def) = crate::registry::by_id("codex") else {
        return false;
    };
    // getProviderModels("cx") asal: key = alias || id; alias codex = "cx".
    let Some(models) = def.models() else {
        return false;
    };
    models.iter().any(|entry| {
        entry.get("id").and_then(|v| v.as_str()) == Some(base_id.as_str())
            && entry.get("responsesLite").and_then(|v| v.as_bool()) == Some(true)
    })
}

/// `convertSystemToDeveloperRole(body)`.
fn convert_system_to_developer_role(body: &mut JsonValue) {
    let Some(input) = body.get_mut("input").and_then(JsonValue::as_array_mut) else {
        return;
    };
    for item in input.iter_mut() {
        if !item.is_object() {
            continue;
        }
        let is_system_msg = item.get("role").and_then(JsonValue::as_str) == Some("system")
            && !item.get("type").is_some_and(|t| !t.is_null() && t.as_str() != Some("message"));
        if is_system_msg {
            if let Some(obj) = item.as_object_mut() {
                obj.insert("role".to_string(), JsonValue::String("developer".to_string()));
            }
        }
    }
}

/// `stripStoredItemReferences(body, preserveLitePrefix)`.
fn strip_stored_item_references(body: &mut JsonValue, preserve_lite_prefix: bool) {
    let Some(input) = body.get_mut("input").and_then(JsonValue::as_array_mut) else {
        return;
    };
    input.retain_mut(|item| {
        if let Some(s) = item.as_str() {
            return !server_id_match(s);
        }
        if item.is_object() {
            if item.get("type").and_then(JsonValue::as_str) == Some("item_reference") {
                return false;
            }
            if let Some(id) = item.get("id").and_then(JsonValue::as_str).map(str::to_string) {
                let keep = preserve_lite_prefix
                    && item.get("role").and_then(JsonValue::as_str) == Some("developer")
                    && id.starts_with("msg_");
                if server_id_match(&id) && !keep {
                    if let Some(obj) = item.as_object_mut() {
                        obj.remove("id");
                    }
                }
            }
        }
        true
    });
}

/// `normalizeCodexTools(body)` — flatten + filter hosted/passthrough, strip
/// pattern schema via `stripCodexUnsupportedPatterns`.
fn normalize_codex_tools(body: &mut JsonValue) {
    let mut tools_in = match body.get("tools").cloned().and_then(|t| {
        if t.is_array() {
            Some(t.as_array().unwrap().clone())
        } else {
            None
        }
    }) {
        Some(v) => v,
        None => return,
    };
    let mut valid_names: Vec<String> = Vec::new();
    let mut removed: u64 = 0;
    let mut kept: Vec<JsonValue> = Vec::new();
    for tool in tools_in.iter_mut() {
        if !tool.is_object() {
            continue;
        }
        let ty = tool.get("type").and_then(JsonValue::as_str).unwrap_or("").to_string();
        if ty == "namespace" {
            if let Some(subs) = tool.get_mut("tools").and_then(JsonValue::as_array_mut) {
                for st in subs.iter_mut() {
                    let name = st
                        .get("name")
                        .and_then(JsonValue::as_str)
                        .map(|s| s.trim().chars().take(128).collect::<String>())
                        .unwrap_or_default();
                    if !name.is_empty() {
                        valid_names.push(name);
                    }
                    let params = st.get("parameters").cloned();
                    if let Some(p) = params.filter(|p| p.is_object()) {
                        let cleaned = crate::open_sse_utils_codex_tool_schema::strip_codex_unsupported_patterns(&p, &mut removed);
                        if let Some(obj) = st.as_object_mut() {
                            obj.insert("parameters".to_string(), cleaned);
                        }
                    }
                }
            }
            kept.push(tool.clone());
            continue;
        }
        if ty != "function" {
            if CODEX_PASSTHROUGH_TOOL_TYPES.contains(&ty.as_str()) {
                kept.push(tool.clone());
                continue;
            }
            let has_fn = tool.get("function").is_some_and(|f| !f.is_null());
            let has_name = tool.get("name").and_then(JsonValue::as_str).is_some();
            if ty.is_empty() || has_fn || has_name {
                continue;
            }
            if CODEX_HOSTED_TOOL_TYPES.contains(&ty.as_str()) {
                kept.push(tool.clone());
            }
            continue;
        }
        // type === "function"
        let fn_obj = tool
            .get("function")
            .filter(|f| f.is_object())
            .cloned()
            .unwrap_or(JsonValue::Null);
        let raw_name = tool
            .get("name")
            .and_then(JsonValue::as_str)
            .map(str::to_string)
            .or_else(|| fn_obj.get("name").and_then(JsonValue::as_str).map(str::to_string))
            .unwrap_or_default();
        let name = raw_name.trim().to_string();
        if name.is_empty() {
            continue;
        }
        let description = tool
            .get("description")
            .and_then(JsonValue::as_str)
            .map(str::to_string)
            .or_else(|| fn_obj.get("description").and_then(JsonValue::as_str).map(str::to_string))
            .unwrap_or_default();
        let parameters = if tool.get("parameters").is_some_and(|p| p.is_object()) {
            tool.get("parameters").cloned().unwrap()
        } else if fn_obj.get("parameters").is_some_and(|p| p.is_object()) {
            fn_obj.get("parameters").cloned().unwrap()
        } else {
            json!({"type": "object", "properties": {}})
        };
        let strict = tool
            .get("strict")
            .and_then(JsonValue::as_bool)
            .or_else(|| fn_obj.get("strict").and_then(JsonValue::as_bool));
        let mut flat = Map::new();
        flat.insert("type".to_string(), JsonValue::String("function".to_string()));
        flat.insert(
            "name".to_string(),
            JsonValue::String(name.chars().take(128).collect()),
        );
        if !description.is_empty() {
            flat.insert("description".to_string(), JsonValue::String(description));
        }
        flat.insert(
            "parameters".to_string(),
            crate::open_sse_utils_codex_tool_schema::strip_codex_unsupported_patterns(&parameters, &mut removed),
        );
        if let Some(s) = strict {
            flat.insert("strict".to_string(), JsonValue::Bool(s));
        }
        valid_names.push(name);
        kept.push(JsonValue::Object(flat));
    }
    if removed > 0 {
        dbg_codex(&format!("stripped {removed} unsupported tool schema constraint(s)"));
    }
    if let Some(obj) = body.as_object_mut() {
        obj.insert("tools".to_string(), JsonValue::Array(kept));
    }
    // Drop tool_choice if it references an unknown function name.
    let drop_choice = {
        let tc = body.get("tool_choice");
        matches!(tc, Some(v) if v.is_object())
            && tc.and_then(|v| v.get("type")).and_then(JsonValue::as_str) == Some("function")
            && {
                let n = tc
                    .and_then(|v| v.get("name"))
                    .and_then(JsonValue::as_str)
                    .map(str::trim)
                    .unwrap_or("");
                n.is_empty() || !valid_names.iter().any(|v| v == n)
            }
    };
    if drop_choice {
        if let Some(obj) = body.as_object_mut() {
            obj.remove("tool_choice");
        }
    }
}

/// `resolveCacheSessionId(body, credentials)`.
fn resolve_cache_session_id(body: &JsonValue, credentials: &JsonValue) -> String {
    crate::open_sse_utils_session_manager::resolve_session_id(
        &crate::open_sse_utils_session_manager::ResolveSessionIdentityOptions {
            headers: credentials.get("rawHeaders").cloned(),
            body: Some(body.clone()),
            connection_id: credential_str(credentials, "connectionId").map(str::to_string),
            workspace_id: credentials
                .get("providerSpecificData")
                .and_then(|d| d.get("workspaceId"))
                .and_then(JsonValue::as_str)
                .map(str::to_string),
            scope: "codex".to_string(),
        },
    )
}

/// `getThinkingLevels("codex", model)` — modul global terdaftar.
fn thinking_levels_seam(model: &str) -> Option<Vec<String>> {
    crate::open_sse_providers_thinking_levels::get_thinking_levels(Some("codex"), Some(model))
}

/// `normalizeReasoningEffort(model, value)`.
fn normalize_reasoning_effort(model: &str, value: &str) -> String {
    let supported = thinking_levels_seam(model);
    if supported.as_ref().is_some_and(|l| l.iter().any(|x| x == value)) {
        return value.to_string();
    }
    if is_codex_responses_lite_model(model) && (value == "none" || value == "minimal") {
        return "low".to_string();
    }
    if value == "ultra" && supported.as_ref().is_some_and(|l| l.iter().any(|x| x == "max")) {
        return "max".to_string();
    }
    if value == "max" || value == "ultra" {
        return "xhigh".to_string();
    }
    value.to_string()
}

/// `findNestedMessage(value, depth)`.
fn find_nested_message(value: &JsonValue, depth: usize) -> Option<String> {
    if depth > 6 || value.is_string() || value.is_null() {
        return None;
    }
    if let Some(arr) = value.as_array() {
        for item in arr {
            if let Some(found) = find_nested_message(item, depth + 1) {
                return Some(found);
            }
        }
        return None;
    }
    if !value.is_object() {
        return None;
    }
    if let Some(m) = value.get("message").and_then(JsonValue::as_str) {
        if !m.trim().is_empty() {
            return Some(m.to_string());
        }
    }
    if let Some(m) = value
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(JsonValue::as_str)
    {
        if !m.trim().is_empty() {
            return Some(m.to_string());
        }
    }
    if let Some(m) = value
        .get("response")
        .and_then(|r| r.get("error"))
        .and_then(|e| e.get("message"))
        .and_then(JsonValue::as_str)
    {
        if !m.trim().is_empty() {
            return Some(m.to_string());
        }
    }
    if let Some(obj) = value.as_object() {
        for child in obj.values() {
            if let Some(found) = find_nested_message(child, depth + 1) {
                return Some(found);
            }
        }
    }
    None
}

/// `extractSseErrorMessage(text, fallback)`.
fn extract_sse_error_message(text: &str, fallback: &str) -> String {
    let lower = text.to_ascii_lowercase();
    if let Some(idx) = lower.find("selected model is at capacity. please try a different model.") {
        return text[idx..idx + "Selected model is at capacity. Please try a different model.".len()].to_string();
    }
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        if !line.starts_with("data:") {
            continue;
        }
        let data = line[5..].trim();
        if data.is_empty() || data == "[DONE]" {
            continue;
        }
        if let Ok(parsed) = serde_json::from_str::<JsonValue>(data) {
            if let Some(message) = find_nested_message(&parsed, 0) {
                return message;
            }
        }
    }
    if fallback.is_empty() {
        CODEX_MODEL_CAPACITY_MESSAGE.to_string()
    } else {
        fallback.to_string()
    }
}

/// `splitSseFrames(state, decoded)` — state: pending string.
fn split_sse_frames<'a>(pending: &mut String, decoded: &str) -> Vec<String> {
    pending.push_str(decoded);
    let mut body = pending.clone();
    let tail_cr = if body.ends_with('\r') {
        body.pop();
        "\r"
    } else {
        ""
    };
    let normalized = body.replace("\r\n", "\n").replace('\r', "\n");
    let mut parts: Vec<String> = normalized.split("\n\n").map(str::to_string).collect();
    let last = parts.pop().unwrap_or_default();
    *pending = format!("{last}{tail_cr}");
    parts
}

fn extract_codex_bootstrap_error_body<'a>(payload: &'a JsonValue, event_type: &str) -> Option<&'a JsonValue> {
    if !payload.is_object() {
        return None;
    }
    if event_type == "response.failed" {
        return payload
            .get("response")
            .and_then(|r| r.get("error"))
            .filter(|e| !e.is_null())
            .or_else(|| payload.get("error").filter(|e| !e.is_null()));
    }
    payload
        .get("error")
        .filter(|e| !e.is_null())
        .or_else(|| {
            if payload.get("type").and_then(JsonValue::as_str) == Some("error") {
                Some(payload)
            } else {
                None
            }
        })
}

/// `codexOverloadPattern(errorBody)` — mengembalikan pattern yang cocok.
fn codex_overload_pattern(error_body: Option<&JsonValue>) -> Option<String> {
    let text = match error_body {
        Some(v) if v.is_string() => v.as_str().unwrap_or("").to_string(),
        Some(v) => [v.get("type"), v.get("code"), v.get("message")]
            .iter()
            .filter_map(|o| o.and_then(JsonValue::as_str))
            .collect::<Vec<_>>()
            .join(" "),
        None => String::new(),
    };
    let text = text.to_lowercase();
    if text.is_empty() {
        return None;
    }
    let ty = error_body
        .and_then(|v| v.get("type"))
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_lowercase();
    let code = error_body
        .and_then(|v| v.get("code"))
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_lowercase();
    if ty == "service_unavailable_error" || code == "server_is_overloaded" {
        return Some(if !code.is_empty() { code } else { ty });
    }
    if ty == "rate_limit_error" || code == "rate_limit_exceeded" {
        return Some(if !code.is_empty() { code } else { ty });
    }
    CODEX_SSE_ACCOUNT_FALLBACK_PATTERNS
        .iter()
        .find(|p| text.contains(**p))
        .map(|p| p.to_string())
        .or_else(|| {
            CODEX_SSE_RETRY_PATTERNS
                .iter()
                .find(|p| text.contains(**p))
                .map(|p| p.to_string())
        })
}

/// Kind hasil `classifyCodexBootstrapFrame`.
#[derive(Debug, Clone, PartialEq)]
pub enum BootstrapKind {
    Comment,
    Heartbeat,
    Handshake,
    Overload,
    Terminal,
    Output,
}

/// Hasil `classifyCodexBootstrapFrame`.
#[derive(Debug, Clone)]
pub struct BootstrapFrame {
    pub kind: BootstrapKind,
    pub matched: Option<String>,
    pub message: Option<String>,
}

/// `classifyCodexBootstrapFrame(frame)`.
pub fn classify_codex_bootstrap_frame(frame: &str) -> BootstrapFrame {
    let lines: Vec<&str> = frame.split('\n').collect();
    let data_lines: Vec<&&str> = lines.iter().filter(|l| l.starts_with("data:")).collect();
    if data_lines.is_empty() {
        return BootstrapKind::Comment.into();
    }
    let data = data_lines
        .iter()
        .map(|l| l[5..].trim_start())
        .collect::<Vec<_>>()
        .join("\n");
    if data.trim().is_empty() {
        return BootstrapKind::Comment.into();
    }
    let payload: JsonValue = match serde_json::from_str(&data) {
        Ok(p) => p,
        Err(_) => return BootstrapKind::Output.into(),
    };
    let event_type = lines
        .iter()
        .find(|l| l.starts_with("event:"))
        .map(|l| l[6..].trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| payload.get("type").and_then(JsonValue::as_str).map(str::to_string))
        .unwrap_or_default();
    let error_body = extract_codex_bootstrap_error_body(&payload, &event_type).cloned();
    if error_body.is_some() || event_type == "error" || event_type == "response.failed" {
        if let Some(matched) = codex_overload_pattern(error_body.as_ref()) {
            let message = extract_sse_error_message(frame, &matched);
            return BootstrapFrame {
                kind: BootstrapKind::Overload,
                matched: Some(matched),
                message: Some(message),
            };
        }
        return BootstrapKind::Terminal.into();
    }
    if CODEX_SSE_HEARTBEAT_EVENT_TYPES.contains(&event_type.as_str()) {
        return BootstrapKind::Heartbeat.into();
    }
    if CODEX_SSE_HANDSHAKE_EVENT_TYPES.contains(&event_type.as_str()) {
        return BootstrapKind::Handshake.into();
    }
    BootstrapKind::Output.into()
}

impl From<BootstrapKind> for BootstrapFrame {
    fn from(kind: BootstrapKind) -> Self {
        BootstrapFrame {
            kind,
            matched: None,
            message: None,
        }
    }
}

/// `codexSseErrorResponse(status, message)`.
pub fn codex_sse_error_response(status: u16, message: &str) -> JsonValue {
    json!({
        "error": {
            "message": message,
            "type": if status >= 500 { "server_error" } else { "invalid_request_error" },
            "code": if status == 503 { "service_unavailable" } else { "upstream_error" },
        }
    })
}

/// ponytail: rebuild `reqwest::Response` dari status/headers/bytes via
/// `axum::http::Response` (pola commandcode.rs).
fn rebuild_response(status: u16, headers: &[(String, String)], body: Vec<u8>) -> reqwest::Response {
    let mut builder = axum::http::Response::builder().status(status);
    for (k, v) in headers {
        builder = builder.header(k.as_str(), v.as_bytes());
    }
    reqwest::Response::from(builder.body(body).expect("valid response builder"))
}

fn json_error_response(status: u16, value: &JsonValue) -> reqwest::Response {
    let body = serde_json::to_string(value).unwrap_or_default().into_bytes();
    rebuild_response(
        status,
        &[("Content-Type".to_string(), "application/json".to_string())],
        body,
    )
}

/// `CodexExecutor` (codex.js) — `BaseExecutor("codex", PROVIDERS.codex)`.
#[derive(Clone)]
pub struct CodexExecutor {
    pub base: BaseExecutor,
    /// `this._currentSessionId` — di Rust trait `&self`, disimpan di Mutex.
    pub current_session_id: std::sync::Arc<Mutex<Option<String>>>,
    /// `this._isCompact`.
    pub is_compact: std::sync::Arc<Mutex<bool>>,
}

/// Hasil `_peekSseTransientError` (module level; JS memakai plain object).
pub struct PeekResult {
    pub matched: Option<String>,
    pub message: Option<String>,
    pub account_fallback: bool,
    pub startup_overload: bool,
    pub replacement_body: Option<Vec<u8>>,
    pub timeout_error: Option<String>,
}

impl CodexExecutor {
    /// `constructor()`: `super("codex", PROVIDERS.codex)`.
    pub fn new() -> Self {
        let config = crate::registry::by_id("codex")
            .and_then(|d| d.transport())
            .map(registry_value_to_json);
        CodexExecutor {
            base: BaseExecutor::new("codex", config),
            current_session_id: std::sync::Arc::new(Mutex::new(None)),
            is_compact: std::sync::Arc::new(Mutex::new(false)),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `buildUrl(model, stream, urlIndex, credentials)` — append `/compact`.
    pub fn build_url(
        &self,
        model: &str,
        stream: bool,
        url_index: usize,
        credentials: &JsonValue,
    ) -> Result<String, String> {
        let base = self.base.build_url(model, stream, url_index, credentials)?;
        let compact = *self.is_compact.lock().unwrap_or_else(|e| e.into_inner());
        Ok(if compact { format!("{base}/compact") } else { base })
    }

    /// `buildHeaders(credentials, stream, _url, model, body)` — port 1:1.
    pub fn build_headers(
        &self,
        credentials: &JsonValue,
        stream: bool,
        _url: &str,
        model: Option<&str>,
        body: Option<&JsonValue>,
    ) -> Headers {
        let mut headers = self.base.build_headers(credentials, stream);
        let upstream_model = model.map(|m| get_model_upstream_id("cx", m));
        let has_web_search = body
            .and_then(|b| b.get("tools"))
            .and_then(JsonValue::as_array)
            .is_some_and(|arr| {
                arr.iter()
                    .any(|t| t.get("type").and_then(JsonValue::as_str) == Some("web_search"))
            });
        if upstream_model
            .as_deref()
            .is_some_and(is_codex_responses_lite_model)
            && !has_web_search
        {
            headers.set("x-openai-internal-codex-responses-lite", "true");
        }
        let session = self
            .current_session_id
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .or_else(|| credential_str(credentials, "connectionId").map(str::to_string))
            .unwrap_or_else(|| "default".to_string());
        headers.set("session_id", &session);
        if !headers.contains("originator") {
            headers.set("originator", "codex_cli_rs");
        }
        let account_id = credentials
            .get("providerSpecificData")
            .and_then(|d| {
                d.get("workspaceId")
                    .or_else(|| d.get("chatgptAccountId"))
                    .or_else(|| d.get("accountId"))
            })
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty());
        if let Some(account_id) = account_id {
            if !headers.contains("ChatGPT-Account-ID") {
                headers.set("ChatGPT-Account-ID", account_id);
            }
        }
        headers
    }

    /// `refreshCredentials(credentials, log)`.
    pub async fn refresh_credentials(&self, credentials: &JsonValue) -> Option<JsonValue> {
        let refresh_token = credential_str(credentials, "refreshToken")?;
        // JS: refreshProviderCredentials("codex", credentials, log) — manager
        // Rust meniru gate `should_refresh_credentials` + provider fn.
        let _ = crate::open_sse_services_oauth_credential_manager::get_refresh_lead_ms("codex");
        let proxy_options =
            crate::open_sse_services_token_refresh::proxy_options_from_credentials(Some(credentials));
        crate::open_sse_services_token_refresh_providers::refresh_codex_token(
            refresh_token,
            proxy_options.as_ref(),
        )
        .await
    }

    /// `needsRefresh(credentials)`.
    pub fn needs_refresh(&self, credentials: &JsonValue) -> bool {
        crate::open_sse_services_oauth_credential_manager::should_refresh_credentials(
            "codex",
            Some(credentials),
            None,
        )
    }

    /// `prefetchImages(body)` — mutasi `body.input` in-place asal; di Rust
    /// body dimutasi lewat `&mut JsonValue`.
    pub async fn prefetch_images(&self, body: &mut JsonValue) {
        let Some(input_clone) = body.get("input").cloned() else {
            return;
        };
        let Some(items) = input_clone.as_array().cloned() else {
            return;
        };
        let mut out_items: Vec<JsonValue> = Vec::with_capacity(items.len());
        for item in items {
            let mut item = item;
            let content = item.get("content").cloned();
            if let Some(content_arr) = content.and_then(|c| c.as_array().cloned()) {
                let mut new_content = Vec::with_capacity(content_arr.len());
                for c in content_arr {
                    let ty = c.get("type").and_then(JsonValue::as_str).unwrap_or("").to_string();
                    let image_url_val = c.get("image_url").cloned();
                    let detail = image_url_val
                        .as_ref()
                        .and_then(|v| v.get("detail"))
                        .and_then(JsonValue::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    let url = match &image_url_val {
                        Some(JsonValue::String(s)) if !s.is_empty() => Some(s.clone()),
                        Some(v) => v
                            .get("url")
                            .and_then(JsonValue::as_str)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string),
                        None => None,
                    };
                    if ty != "image_url" || url.is_none() {
                        new_content.push(c);
                        continue;
                    }
                    let url = url.unwrap();
                    let detail = detail.unwrap_or_else(|| "auto".to_string());
                    if url.starts_with("data:") {
                        new_content.push(json!({"type": "input_image", "image_url": url, "detail": detail}));
                        continue;
                    }
                    let fetched = crate::open_sse_translator::concerns_image::fetch_image_as_base64(
                        &url,
                        crate::open_sse_translator::concerns_image::FetchImageOptions {
                            signal: None,
                            timeout_ms: Some(15_000),
                            max_bytes: None,
                        },
                    )
                    .await;
                    let final_url = fetched.map(|f| f.url).unwrap_or(url);
                    new_content.push(json!({"type": "input_image", "image_url": final_url, "detail": detail}));
                }
                if let Some(obj) = item.as_object_mut() {
                    obj.insert("content".to_string(), JsonValue::Array(new_content));
                }
            }
            out_items.push(item);
        }
        if let Some(obj) = body.as_object_mut() {
            obj.insert("input".to_string(), JsonValue::Array(out_items));
        }
    }

    /// `transformRequest(model, body, stream, credentials)` — port 1:1 (body
    /// dimutasi & dikembalikan; JS memutasi in-place).
    pub fn transform_request(&self, model: &str, body: &JsonValue, _stream: bool, credentials: &JsonValue) -> JsonValue {
        let mut body = if body.is_object() { body.clone() } else { json!({}) };
        let is_compact = body.get("_compact").is_some_and(|v| !v.is_null() && v.as_bool() != Some(false));
        if let Some(obj) = body.as_object_mut() {
            obj.remove("_compact");
        }
        *self.is_compact.lock().unwrap_or_else(|e| e.into_inner()) = is_compact;

        let session_id = resolve_cache_session_id(&body, credentials);
        *self.current_session_id.lock().unwrap_or_else(|e| e.into_inner()) = Some(session_id.clone());

        if let Some(normalized) = body.get("input").cloned().and_then(|i| {
            crate::open_sse_translator::formats::responses_api::normalize_responses_input(&i)
        }) {
            if let Some(obj) = body.as_object_mut() {
                obj.insert("input".to_string(), JsonValue::Array(normalized));
            }
        }

        let upstream_model = {
            let m = body
                .get("model")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| model.to_string());
            get_model_upstream_id("cx", &m)
        };

        let auto_web_search = body.get("_autoCodexWebSearch").and_then(JsonValue::as_bool) == Some(true);
        if let Some(obj) = body.as_object_mut() {
            obj.remove("_autoCodexWebSearch");
        }
        let has_web_search = |b: &JsonValue| {
            b.get("tools")
                .and_then(JsonValue::as_array)
                .is_some_and(|arr| arr.iter().any(|t| t.get("type").and_then(JsonValue::as_str) == Some("web_search")))
        };
        if auto_web_search && !has_web_search(&body) {
            let mut tools = body
                .get("tools")
                .and_then(JsonValue::as_array)
                .cloned()
                .unwrap_or_default();
            tools.push(json!({"type": "web_search"}));
            if let Some(obj) = body.as_object_mut() {
                obj.insert("tools".to_string(), JsonValue::Array(tools));
            }
        }

        let mut converted_lite_prefix = false;
        let lite_with_search = is_codex_responses_lite_model(&upstream_model)
            && matches!(body.get("input"), Some(JsonValue::Array(_)))
            && (has_web_search(&body)
                || body
                    .get("input")
                    .and_then(JsonValue::as_array)
                    .is_some_and(|arr| {
                        arr.iter().any(|item| {
                            item.get("type").and_then(JsonValue::as_str) == Some("additional_tools")
                                && item
                                    .get("tools")
                                    .and_then(JsonValue::as_array)
                                    .is_some_and(|tools| {
                                        tools.iter().any(|t| {
                                            t.get("type").and_then(JsonValue::as_str) == Some("web_search")
                                        })
                                    })
                        })
                    }));
        if lite_with_search {
            let mut tools = body
                .get("tools")
                .and_then(JsonValue::as_array)
                .cloned()
                .unwrap_or_default();
            let mut seen: Vec<String> = tools
                .iter()
                .map(|t| {
                    format!(
                        "{}:{}",
                        t.get("type").and_then(JsonValue::as_str).unwrap_or(""),
                        t.get("name")
                            .and_then(JsonValue::as_str)
                            .or_else(|| t.get("function").and_then(|f| f.get("name")).and_then(JsonValue::as_str))
                            .unwrap_or("")
                    )
                })
                .collect();
            if let Some(input) = body.get("input").and_then(JsonValue::as_array).cloned() {
                converted_lite_prefix = input
                    .iter()
                    .any(|item| item.get("type").and_then(JsonValue::as_str) == Some("additional_tools"));
                for item in &input {
                    if item.get("type").and_then(JsonValue::as_str) != Some("additional_tools") {
                        continue;
                    }
                    if let Some(item_tools) = item.get("tools").and_then(JsonValue::as_array) {
                        for tool in item_tools {
                            let name = format!(
                                "{}:{}",
                                tool.get("type").and_then(JsonValue::as_str).unwrap_or(""),
                                tool.get("name")
                                    .and_then(JsonValue::as_str)
                                    .or_else(|| tool.get("function").and_then(|f| f.get("name")).and_then(JsonValue::as_str))
                                    .unwrap_or("")
                            );
                            if !seen.contains(&name) {
                                seen.push(name);
                                tools.push(tool.clone());
                            }
                        }
                    }
                }
            }
            if let Some(obj) = body.as_object_mut() {
                obj.insert("tools".to_string(), JsonValue::Array(tools));
            }
            if let Some(input) = body.get_mut("input").and_then(JsonValue::as_array_mut) {
                input.retain(|item| item.get("type").and_then(JsonValue::as_str) != Some("additional_tools"));
            }
        }

        let responses_lite = is_codex_responses_lite_model(&upstream_model) && !has_web_search(&body);

        let input_missing = match body.get("input") {
            None | Some(JsonValue::Null) => true,
            Some(JsonValue::Array(arr)) => arr.is_empty(),
            Some(_) => false,
        };
        if input_missing {
            if let Some(obj) = body.as_object_mut() {
                obj.insert(
                    "input".to_string(),
                    json!([{"type": "message", "role": "user", "content": [{"type": "input_text", "text": "..."}]}]),
                );
            }
        }

        convert_system_to_developer_role(&mut body);
        strip_stored_item_references(&mut body, responses_lite);
        normalize_codex_tools(&mut body);

        if let Some(obj) = body.as_object_mut() {
            obj.insert("stream".to_string(), JsonValue::Bool(true));
        }

        let needs_instructions = !responses_lite
            && !converted_lite_prefix
            && body
                .get("instructions")
                .and_then(JsonValue::as_str)
                .map(|s| s.trim().is_empty())
                .unwrap_or(true);
        if needs_instructions {
            if let Some(obj) = body.as_object_mut() {
                obj.insert(
                    "instructions".to_string(),
                    JsonValue::String(crate::open_sse_config_codex_instructions::codex_default_instructions.to_string()),
                );
            }
        }

        if let Some(obj) = body.as_object_mut() {
            obj.insert("store".to_string(), JsonValue::Bool(false));
            let no_cache_key = obj.get("prompt_cache_key").is_none_or(|v| v.is_null());
            if no_cache_key {
                obj.insert("prompt_cache_key".to_string(), JsonValue::String(session_id.clone()));
            }
            obj.insert("model".to_string(), JsonValue::String(upstream_model.clone()));
        }

        if responses_lite {
            let mut input_arr = match body.get("input").cloned() {
                Some(JsonValue::Array(a)) => a,
                Some(other) => vec![other],
                None => vec![],
            };
            let has_lite_prefix = input_arr
                .iter()
                .any(|item| item.get("type").and_then(JsonValue::as_str) == Some("additional_tools"));
            if !has_lite_prefix {
                let instructions = body
                    .get("instructions")
                    .and_then(JsonValue::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        crate::open_sse_config_codex_instructions::codex_default_instructions.to_string()
                    });
                let tools_val = body.get("tools").cloned().unwrap_or(JsonValue::Null);
                let mut prefix = vec![json!({
                    "type": "additional_tools",
                    "role": "developer",
                    "tools": if tools_val.is_array() { tools_val } else { json!([]) },
                })];
                if !instructions.is_empty() {
                    prefix.push(json!({
                        "type": "message",
                        "role": "developer",
                        "content": [{"type": "input_text", "text": instructions}],
                    }));
                }
                let mut merged = prefix;
                merged.extend(input_arr);
                input_arr = merged;
            }
            if let Some(obj) = body.as_object_mut() {
                obj.insert("input".to_string(), JsonValue::Array(input_arr));
                obj.insert("instructions".to_string(), JsonValue::String(String::new()));
                obj.insert("tools".to_string(), JsonValue::Null);
                if obj.get("tool_choice").is_none_or(|v| v.is_null()) {
                    obj.insert("tool_choice".to_string(), JsonValue::String("auto".to_string()));
                }
                obj.insert("parallel_tool_calls".to_string(), JsonValue::Bool(false));
            }
        } else if let Some(obj) = body.as_object_mut() {
            obj.remove("parallel_tool_calls");
        }

        // Extract thinking level from model name suffix.
        const EFFORT_LEVELS: &[&str] = &["none", "minimal", "low", "medium", "high", "xhigh"];
        let mut model_effort: Option<String> = None;
        if let Some(obj) = body.as_object_mut() {
            if let Some(model_str) = obj.get("model").and_then(JsonValue::as_str).map(str::to_string) {
                for level in EFFORT_LEVELS {
                    let suffix = format!("-{level}");
                    if model_str.ends_with(&suffix) {
                        model_effort = Some(level.to_string());
                        let stripped = model_str[..model_str.len() - suffix.len()].to_string();
                        obj.insert("model".to_string(), JsonValue::String(stripped));
                        break;
                    }
                }
            }
        }

        // Priority: reasoning.effort > reasoning_effort > model suffix > default.
        let current_model = body
            .get("model")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        let has_reasoning = body.get("reasoning").is_some_and(|r| r.is_object());
        if !has_reasoning {
            let raw_effort = body
                .get("reasoning_effort")
                .and_then(JsonValue::as_str)
                .map(str::to_string)
                .or_else(|| model_effort.clone())
                .unwrap_or_else(|| if responses_lite { "medium" } else { "low" }.to_string());
            let effort = normalize_reasoning_effort(&current_model, &raw_effort);
            if let Some(obj) = body.as_object_mut() {
                let reasoning = if responses_lite {
                    json!({"effort": effort})
                } else {
                    json!({"effort": effort, "summary": "auto"})
                };
                obj.insert("reasoning".to_string(), reasoning);
            }
        } else {
            let raw_effort = body
                .get("reasoning")
                .and_then(|r| r.get("effort"))
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string();
            let effort = normalize_reasoning_effort(&current_model, &raw_effort);
            if let Some(reasoning) = body.get_mut("reasoning").and_then(JsonValue::as_object_mut) {
                reasoning.insert("effort".to_string(), JsonValue::String(effort));
                if !responses_lite && reasoning.get("summary").is_none_or(|v| v.is_null()) {
                    reasoning.insert("summary".to_string(), JsonValue::String("auto".to_string()));
                }
            }
        }
        if responses_lite {
            if let Some(reasoning) = body.get_mut("reasoning").and_then(JsonValue::as_object_mut) {
                reasoning.insert("context".to_string(), JsonValue::String("all_turns".to_string()));
            }
        }
        if let Some(obj) = body.as_object_mut() {
            obj.remove("reasoning_effort");
        }

        let effort_now = body
            .get("reasoning")
            .and_then(|r| r.get("effort"))
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        if !effort_now.is_empty() && effort_now != "none" {
            if let Some(obj) = body.as_object_mut() {
                obj.insert("include".to_string(), json!(["reasoning.encrypted_content"]));
            }
        }

        const REMOVE_UNSUPPORTED: &[&str] = &[
            "temperature",
            "top_p",
            "frequency_penalty",
            "presence_penalty",
            "logprobs",
            "top_logprobs",
            "n",
            "seed",
            "max_tokens",
            "max_completion_tokens",
            "max_output_tokens",
            "user",
            "prompt_cache_retention",
            "metadata",
            "stream_options",
            "safety_identifier",
            "previous_response_id",
        ];
        if let Some(obj) = body.as_object_mut() {
            for k in REMOVE_UNSUPPORTED {
                obj.remove(*k);
            }
            if obj.get("service_tier").and_then(JsonValue::as_str) == Some("fast") {
                obj.insert("service_tier".to_string(), JsonValue::String("priority".to_string()));
            }
            if obj.get("service_tier").is_some_and(|v| !v.is_null())
                && obj.get("service_tier").and_then(JsonValue::as_str) != Some("priority")
            {
                obj.remove("service_tier");
            }
            let keys: Vec<String> = obj.keys().cloned().collect();
            for k in keys {
                if !RESPONSES_API_ALLOWLIST.contains(&k.as_str()) {
                    obj.remove(&k);
                }
            }
        }
        body
    }

    /// `parseError(response, bodyText)` — atas `(status, bodyText)`.
    pub fn parse_error(status: u16, body_text: &str) -> JsonValue {
        if status == 429 && !body_text.is_empty() {
            if let Ok(parsed) = serde_json::from_str::<JsonValue>(body_text) {
                let err = parsed.get("error").cloned();
                if err
                    .as_ref()
                    .and_then(|e| e.get("type").and_then(JsonValue::as_str).map(str::to_string))
                    .as_deref()
                    == Some("usage_limit_reached")
                {
                    let now_ms = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as i64)
                        .unwrap_or(0);
                    let mut resets_at_ms: Option<i64> = None;
                    if let Some(secs) = err
                        .as_ref()
                        .and_then(|e| e.get("resets_at"))
                        .and_then(JsonValue::as_f64)
                    {
                        if secs > 0.0 {
                            let ms = (secs * 1000.0) as i64;
                            if ms > now_ms {
                                resets_at_ms = Some(ms);
                            }
                        }
                    }
                    if resets_at_ms.is_none() {
                        if let Some(secs) = err
                            .as_ref()
                            .and_then(|e| e.get("resets_in_seconds"))
                            .and_then(JsonValue::as_f64)
                        {
                            if secs > 0.0 {
                                resets_at_ms = Some(now_ms + (secs * 1000.0) as i64);
                            }
                        }
                    }
                    if let Some(resets) = resets_at_ms {
                        let message = err
                            .as_ref()
                            .and_then(|e| e.get("message").and_then(JsonValue::as_str).map(str::to_string))
                            .unwrap_or_else(|| body_text.to_string());
                        return json!({"status": 429, "message": message, "resetsAtMs": resets});
                    }
                }
            }
        }
        BaseExecutor::parse_error(status, body_text)
    }

    /// `_peekSseTransientError(response, buffersJson)` atas byte penuh
    /// (ponytail: lihat header modul — body di-buffer lalu di-replay).
    pub async fn peek_sse_transient_error_pub(
        &self,
        response: reqwest::Response,
        buffers_json: bool,
    ) -> (PeekResult, Option<reqwest::Response>) {
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let content_type = headers
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        if !response.status().is_success() {
            return (
                PeekResult {
                    matched: None,
                    message: None,
                    account_fallback: false,
                    startup_overload: false,
                    replacement_body: None,
                    timeout_error: None,
                },
                Some(rebuild_response(status, &header_pairs(&headers), Vec::new())),
            );
        }
        let bytes = match response.bytes().await {
            Ok(b) => b.to_vec(),
            Err(_) => Vec::new(),
        };
        let text = String::from_utf8_lossy(&bytes).to_string();
        let is_sse = content_type.is_empty() || content_type.contains("text/event-stream");
        let mut matched: Option<String> = None;
        let mut message: Option<String> = None;
        let mut account_fallback = false;
        let mut startup_overload = false;
        if is_sse {
            let mut pending = String::new();
            let mut buffered_handshakes = 0usize;
            let hold_started = std::time::Instant::now();
            let mut frames = split_sse_frames(&mut pending, &text);
            frames.push(pending.clone());
            for frame in frames {
                if frame.trim().is_empty() {
                    continue;
                }
                let classified = classify_codex_bootstrap_frame(&frame);
                match classified.kind {
                    BootstrapKind::Overload => {
                        account_fallback = classified
                            .matched
                            .as_deref()
                            .is_some_and(|m| CODEX_SSE_ACCOUNT_FALLBACK_PATTERNS.contains(&m));
                        startup_overload = true;
                        matched = classified.matched.clone();
                        message = classified.message.clone();
                        break;
                    }
                    BootstrapKind::Comment | BootstrapKind::Heartbeat => {
                        if matches!(classified.kind, BootstrapKind::Handshake) {
                            buffered_handshakes += 1;
                            if buffered_handshakes > CODEX_SSE_BOOTSTRAP_MAX_EVENTS {
                                break;
                            }
                        }
                        if hold_started.elapsed().as_millis() as u64 > CODEX_SSE_BOOTSTRAP_MAX_WAIT_MS {
                            break;
                        }
                    }
                    BootstrapKind::Handshake => {
                        buffered_handshakes += 1;
                        if buffered_handshakes > CODEX_SSE_BOOTSTRAP_MAX_EVENTS {
                            break;
                        }
                        if hold_started.elapsed().as_millis() as u64 > CODEX_SSE_BOOTSTRAP_MAX_WAIT_MS {
                            break;
                        }
                    }
                    BootstrapKind::Terminal | BootstrapKind::Output => break,
                }
                let _ = buffers_json;
            }
            if matched.is_none() && is_sse {
                // exhaustion tail already classified above via final frame
            }
        } else {
            let lower = text.to_lowercase();
            if let Some(hit) = CODEX_SSE_ACCOUNT_FALLBACK_PATTERNS.iter().find(|p| lower.contains(**p)) {
                matched = Some(hit.to_string());
                account_fallback = true;
            } else if let Some(hit) = CODEX_SSE_RETRY_PATTERNS.iter().find(|p| lower.contains(**p)) {
                matched = Some(hit.to_string());
            } else if CODEX_SSE_USER_OUTPUT_PATTERNS.iter().any(|p| lower.contains(*p)) {
                // matched stays None: release stream
            }
            let _ = buffers_json;
        }
        if let Some(m) = &matched {
            let msg = message.clone().unwrap_or_else(|| extract_sse_error_message(&text, m));
            return (
                PeekResult {
                    matched: Some(m.clone()),
                    message: Some(msg),
                    account_fallback,
                    startup_overload,
                    replacement_body: None,
                    timeout_error: None,
                },
                None,
            );
        }
        let rebuilt = rebuild_response(status, &header_pairs(&headers), bytes);
        (
            PeekResult {
                matched: None,
                message: None,
                account_fallback: false,
                startup_overload: false,
                replacement_body: Some(Vec::new()),
                timeout_error: None,
            },
            Some(rebuilt),
        )
    }

    /// `execute(args)` — port 1:1 atas kontrak trait (lihat header modul).
    pub async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        buffers_json: bool,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        let img_count = body
            .get("input")
            .and_then(JsonValue::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|it| it.get("content").and_then(JsonValue::as_array))
                    .map(|c| c.iter().filter(|x| x.get("type").and_then(JsonValue::as_str) == Some("image_url")).count())
                    .sum::<usize>()
            })
            .unwrap_or(0);
        let input_len = body.get("input").and_then(JsonValue::as_array).map(|a| a.len()).unwrap_or(0);
        let pending_session = self
            .current_session_id
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| "pending".to_string());
        dbg_codex(&format!(
            "execute start | inputItems={input_len} | images={img_count} | sessionId={pending_session}"
        ));
        let mut body_owned: JsonValue = body.clone();
        let t0 = std::time::Instant::now();
        self.prefetch_images(&mut body_owned).await;
        if img_count > 0 {
            dbg_codex(&format!("prefetchImages done | {}ms", t0.elapsed().as_millis()));
        }

        // Retry config 503 (resolveRetryEntry): provider retry menang atas default.
        let retry_cfg = self.base.cfg("retry");
        let (attempts, delay_ms) = retry_entry_503(retry_cfg);
        let account_count = credentials
            .get("availableAccountCount")
            .and_then(|v| v.as_f64());
        let single_account = account_count.is_some_and(|n| n <= 1.0);
        let mut attempt: u32 = 0;
        loop {
            let result = self.execute_once(model, &body_owned, stream, credentials, abort.clone()).await?;
            let (peek, rebuilt) = self.peek_sse_transient_error_pub(result, buffers_json).await;
            if let Some(timeout_msg) = &peek.timeout_error {
                let err = crate::open_sse_utils_error::error_response(504, Some(timeout_msg), None);
                let body_str = serde_json::to_string(&err.body).unwrap_or_default();
                return Ok(rebuild_response(504, &[("Content-Type".to_string(), "application/json".to_string())], body_str.into_bytes()));
            }
            if peek.matched.is_none() {
                if let Some(response) = rebuilt {
                    return Ok(response);
                }
                // ponytail: peek tanpa replacement hanya terjadi pada status !ok
                // (body sudah terbuang); kembalikan response kosong status asal.
                return Ok(rebuild_response(200, &[], Vec::new()));
            }
            let matched = peek.matched.clone().unwrap_or_default();
            if peek.startup_overload && !single_account {
                tracing::warn!(target: "RETRY", "CODEX | SSE startup overload \"{}\" → account failover", peek.message.as_deref().unwrap_or(""));
                let msg = peek.message.clone().unwrap_or_else(|| CODEX_MODEL_CAPACITY_MESSAGE.to_string());
                return Ok(json_error_response(503, &codex_sse_error_response(503, &msg)));
            }
            if peek.account_fallback {
                tracing::warn!(target: "RETRY", "CODEX | SSE account fallback \"{}\"", peek.message.as_deref().unwrap_or(""));
                let msg = peek.message.clone().unwrap_or_else(|| CODEX_MODEL_CAPACITY_MESSAGE.to_string());
                return Ok(json_error_response(503, &codex_sse_error_response(503, &msg)));
            }
            if attempt >= attempts {
                tracing::warn!(target: "RETRY", "CODEX | SSE overloaded \"{matched}\" — retries exhausted ({attempt}/{attempts})");
                let msg = peek.message.clone().unwrap_or_else(|| matched.clone());
                return Ok(json_error_response(503, &codex_sse_error_response(503, &msg)));
            }
            attempt += 1;
            tracing::debug!(target: "RETRY", "CODEX | SSE \"{matched}\" retry {attempt}/{attempts} after {}s", delay_ms as f64 / 1000.0);
            dbg_codex(&format!("SSE overloaded \"{matched}\" → retry {attempt}/{attempts} in {delay_ms}ms"));
            if delay_ms > 0 {
                match &abort {
                    Some(token) => tokio::select! {
                        biased;
                        _ = token.cancelled() => return Err("Request aborted".to_string()),
                        _ = tokio::time::sleep(std::time::Duration::from_millis(delay_ms)) => {},
                    },
                    None => tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await,
                }
            }
        }
    }

    async fn execute_once(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        let me = self.clone();
        let result = self
            .base
            .execute_with(
                crate::open_sse_executors::base::ExecuteArgs {
                    model,
                    body,
                    stream,
                    credentials,
                    provider_overrides: None,
                    abort,
                },
                {
                    let me = me.clone();
                    move |m, s, idx, c| me.build_url(m, s, idx, c)
                },
                {
                    let me = me.clone();
                    move |c, s, url, m, b| {
                        // transform_request sudah berjalan di execute_with TETAPI
                        // header butuh body tertransform; JS order: transform lalu
                        // headers. execute_with memanggil transform sebelum headers,
                        // jadi `b` di sini adalah body tertransform.
                        Ok(me.build_headers(c, s, url, Some(m), Some(b)))
                    }
                },
                {
                    let me = me.clone();
                    move |m, b, s, c| me.transform_request(m, b, s, c)
                },
            )
            .await?;
        Ok(result.response)
    }
}

fn header_pairs(headers: &reqwest::header::HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .map(|(k, v)| (k.as_str().to_string(), v.to_str().unwrap_or("").to_string()))
        .collect()
}

/// `resolveRetryEntry(retryConfig[503])` — `{...DEFAULT_RETRY_CONFIG, ...config.retry}`.
fn retry_entry_503(retry_cfg: Option<&JsonValue>) -> (u32, u64) {
    // Default 503: attempts=3, delayMs=2000 (runtimeConfig DEFAULT_RETRY_CONFIG).
    let entry = retry_cfg.and_then(|r| r.get("503"));
    let _ = crate::open_sse_executors::base::resolve_retry_entry(entry.or(Some(&JsonValue::Null)));
    match entry {
        Some(v) => {
            let attempts = v.get("attempts").and_then(JsonValue::as_u64);
            let delay = v.get("delayMs").and_then(JsonValue::as_u64);
            if let Some(a) = attempts {
                return (a as u32, delay.unwrap_or(2000));
            }
            if let Some(n) = v.as_u64() {
                return (n as u32, 2000);
            }
            (3, 2000)
        }
        None => (3, 2000),
    }
}

/// `getModelUpstreamId(alias, model)` — slice providerModels terdaftar di
/// tree-root executors (`crate::open_sse_executors::provider_models`); path
/// absolut dipakai agar file ini juga terkompilasi bila didaftarkan sebagai
/// modul crate-root terpisah oleh koordinator.
fn get_model_upstream_id(alias: &str, model: &str) -> String {
    crate::open_sse_executors::provider_models::get_model_upstream_id(alias, model, None)
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for CodexExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, true, &req.credentials, false, Some(req.abort.clone()))
            .await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        // JS: buffersJson = (clientRequestedStreaming === false)
        self.execute_common(&req.model, &req.body, false, &req.credentials, true, Some(req.abort.clone()))
            .await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/codex.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lite_model_detection() {
        // Model tanpa entry registry / suffix aneh → bukan lite.
        assert!(!is_codex_responses_lite_model("gpt-5.3-codex"));
        assert!(!is_codex_responses_lite_model(""));
    }

    #[test]
    fn server_id_pattern_matches() {
        assert!(server_id_match("rs_123"));
        assert!(server_id_match("fc_123"));
        assert!(server_id_match("resp_123"));
        assert!(server_id_match("msg_123"));
        assert!(!server_id_match("user_123"));
        assert!(!server_id_match(""));
    }

    #[test]
    fn transform_strips_unsupported_and_sets_defaults() {
        let exec = CodexExecutor::new();
        let body = json!({
            "model": "gpt-5.3-codex",
            "input": "hello",
            "temperature": 0.7,
            "max_output_tokens": 100,
            "user": "someone",
            "metadata": {"a": 1},
            "reasoning_effort": "high"
        });
        let creds = json!({});
        let out = exec.transform_request("gpt-5.3-codex", &body, true, &creds);
        assert_eq!(out["store"], json!(false));
        assert!(out.get("temperature").is_none());
        assert!(out.get("max_output_tokens").is_none());
        assert!(out.get("user").is_none());
        assert!(out.get("metadata").is_none());
        assert!(out.get("reasoning_effort").is_none());
        assert_eq!(out["stream"], json!(true));
        assert_eq!(out["reasoning"]["effort"], json!("high"));
        assert_eq!(out["reasoning"]["summary"], json!("auto"));
        assert_eq!(out["include"], json!(["reasoning.encrypted_content"]));
        assert!(out["instructions"].as_str().is_some_and(|s| !s.is_empty()));
    }

    #[test]
    fn transform_model_effort_suffix_stripped() {
        let exec = CodexExecutor::new();
        let body = json!({"model": "gpt-5.3-codex-high", "input": []});
        let out = exec.transform_request("gpt-5.3-codex-high", &body, true, &json!({}));
        assert_eq!(out["model"], json!("gpt-5.3-codex"));
        assert_eq!(out["reasoning"]["effort"], json!("high"));
    }

    #[test]
    fn transform_system_to_developer_and_strip_ids() {
        let exec = CodexExecutor::new();
        let body = json!({
            "model": "gpt-5.3-codex",
            "input": [
                {"type": "message", "role": "system", "content": [{"type": "input_text", "text": "sys"}]},
                {"type": "message", "role": "user", "id": "msg_abc", "content": [{"type": "input_text", "text": "hi"}]},
                {"type": "item_reference", "id": "item_1"},
                "rs_stored_id"
            ]
        });
        let out = exec.transform_request("gpt-5.3-codex", &body, true, &json!({}));
        let input = out["input"].as_array().unwrap();
        assert_eq!(input.len(), 2);
        assert_eq!(input[0]["role"], json!("developer"));
        assert!(input[1].get("id").is_none());
    }

    #[test]
    fn bootstrap_frame_classification() {
        let handshake = classify_codex_bootstrap_frame(
            "event: response.created\ndata: {\"type\":\"response.created\"}\n",
        );
        assert_eq!(handshake.kind, BootstrapKind::Handshake);
        let overload = classify_codex_bootstrap_frame(
            "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"server_is_overloaded\",\"message\":\"busy\"}}\n",
        );
        assert_eq!(overload.kind, BootstrapKind::Overload);
        assert_eq!(overload.matched.as_deref(), Some("server_is_overloaded"));
        let comment = classify_codex_bootstrap_frame(": keep-alive\n");
        assert_eq!(comment.kind, BootstrapKind::Comment);
        let heartbeat = classify_codex_bootstrap_frame(
            "event: keepalive\ndata: {\"type\":\"keepalive\"}\n",
        );
        assert_eq!(heartbeat.kind, BootstrapKind::Heartbeat);
        let output = classify_codex_bootstrap_frame(
            "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"hi\"}\n",
        );
        assert_eq!(output.kind, BootstrapKind::Output);
    }

    #[test]
    fn parse_error_usage_limit() {
        let body = json!({"error": {"type": "usage_limit_reached", "message": "quota", "resets_in_seconds": 3600}});
        let out = CodexExecutor::parse_error(429, &body.to_string());
        assert_eq!(out["status"], json!(429));
        assert_eq!(out["message"], json!("quota"));
        assert!(out["resetsAtMs"].as_i64().is_some_and(|v| v > 0));
    }

    #[test]
    fn normalize_reasoning_effort_mapping() {
        // Non-lite model: ultra/max → xhigh.
        assert_eq!(normalize_reasoning_effort("gpt-5.3-codex", "ultra"), "xhigh");
        assert_eq!(normalize_reasoning_effort("gpt-5.3-codex", "max"), "xhigh");
        assert_eq!(normalize_reasoning_effort("gpt-5.3-codex", "low"), "low");
    }
}
