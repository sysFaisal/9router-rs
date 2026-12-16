//! Port dari 9router `open-sse/executors/chatgpt-web/adapter.js` (516 baris).
//!
//! Validasi storage-state, flatten prompt, resolve seleksi model/provider.
//! Fungsi murni diport 1:1; jalur browser (`create_default_session`,
//! `execute_chat_gpt_web_clean_room`) nyata lewat pool CDP (`browserPool`):
//! acquire context ter-pool, ambil page seam-nya, lalu sesi page-backed.
//!
//! ponytail: `prepare_tool_messages` memakai
//! `crate::open_sse_translator::web_tools` langsung; `build_tool_mode_response`
//! memakai `crate::open_sse_executors::chatgpt_web_tools`.

#![allow(dead_code)]

use std::collections::HashSet;
use std::path::Path;

use serde_json::{json, Value as JsonValue};

use super::attachments::{
    extract_chat_gpt_web_attachment_sources, is_chat_gpt_web_attachment_content_part,
    resolve_chat_gpt_web_attachments, AttachmentSource, ResolvedAttachment,
};
use super::browserSession::{run_chat_gpt_web_browser_turn, BrowserTurnRequest, PlaywrightChatGptWebBrowserSession};
use crate::open_sse_executors::chatgpt_web_tools::{build_tool_mode_response, ToolModeMeta};
use crate::open_sse_translator::web_tools::prepare_tool_messages;

/// `CHATGPT_WEB_PAGE_URL` asal.
pub const CHATGPT_WEB_PAGE_URL: &str = "https://chatgpt.com/?temporary-chat=true";
/// `MAX_PROMPT_BYTES` asal.
pub const MAX_PROMPT_BYTES: usize = 4 * 1024 * 1024;
/// `FIRST_PARTY_COOKIE_HOSTS` asal.
pub const FIRST_PARTY_COOKIE_HOSTS: &[&str] = &["chatgpt.com", "openai.com"];

fn is_record(value: &JsonValue) -> bool {
    value.is_object()
}

fn is_first_party_host(value: &str) -> bool {
    let host = value.to_lowercase();
    let host = host.strip_prefix('.').unwrap_or(&host);
    FIRST_PARTY_COOKIE_HOSTS
        .iter()
        .any(|allowed| host == *allowed || host.ends_with(&format!(".{allowed}")))
}

fn validate_cookie(value: &JsonValue) -> Result<(), String> {
    let same_site_ok = matches!(
        value.get("sameSite").and_then(JsonValue::as_str),
        Some("Strict" | "Lax" | "None")
    );
    let path_ok = value
        .get("path")
        .and_then(JsonValue::as_str)
        .map(|p| p.starts_with('/'))
        .unwrap_or(false);
    let expires_ok = value
        .get("expires")
        .and_then(JsonValue::as_f64)
        .map(|f| f.is_finite())
        .unwrap_or(false);
    let valid = is_record(value)
        && value.get("name").and_then(JsonValue::as_str).map(|s| !s.is_empty()).unwrap_or(false)
        && value.get("value").and_then(JsonValue::as_str).is_some()
        && value.get("domain").and_then(JsonValue::as_str).is_some()
        && value.get("path").and_then(JsonValue::as_str).is_some()
        && path_ok
        && expires_ok
        && value.get("httpOnly").and_then(JsonValue::as_bool).is_some()
        && value.get("secure").and_then(JsonValue::as_bool).is_some()
        && same_site_ok;
    if !valid {
        return Err(
            "ChatGPT Web browser storage state contains an invalid cookie".to_string(),
        );
    }
    let domain = value.get("domain").and_then(JsonValue::as_str).unwrap_or("");
    if !is_first_party_host(domain) {
        return Err(
            "ChatGPT Web browser storage state contains a foreign cookie domain".to_string(),
        );
    }
    Ok(())
}

fn validate_origin(value: &JsonValue) -> Result<(), String> {
    let valid_shape = is_record(value)
        && value.get("origin").and_then(JsonValue::as_str).is_some()
        && value.get("localStorage").and_then(JsonValue::as_array).is_some();
    if !valid_shape {
        return Err("ChatGPT Web browser storage state contains an invalid origin".to_string());
    }
    let origin = value.get("origin").and_then(JsonValue::as_str).unwrap_or("");
    let (Some(protocol), Some(host)) = (origin.split_once("://").map(|(p, _)| p), origin_host(origin)) else {
        return Err("ChatGPT Web browser storage state contains an invalid origin".to_string());
    };
    if protocol != "https" || !is_first_party_host(&host) {
        return Err("ChatGPT Web browser storage state contains a foreign origin".to_string());
    }
    for entry in value.get("localStorage").and_then(JsonValue::as_array).unwrap() {
        if !is_record(entry)
            || entry.get("name").and_then(JsonValue::as_str).is_none()
            || entry.get("value").and_then(JsonValue::as_str).is_none()
        {
            return Err(
                "ChatGPT Web browser storage state contains invalid local storage".to_string(),
            );
        }
    }
    Ok(())
}

fn origin_host(origin: &str) -> Option<String> {
    let rest = origin.split_once("://")?.1;
    let host = rest.split('/').next().unwrap_or("");
    if host.is_empty() {
        return None;
    }
    Some(host.rsplit('@').next().unwrap_or(host).to_string())
}

/// `normalizeChatGptWebStorageState(value)` asal.
pub fn normalize_chat_gpt_web_storage_state(value: &JsonValue) -> Result<JsonValue, String> {
    let valid = is_record(value)
        && value.get("cookies").and_then(JsonValue::as_array).is_some()
        && value.get("origins").and_then(JsonValue::as_array).is_some();
    if !valid {
        return Err("ChatGPT Web browser storage state is invalid".to_string());
    }
    for cookie in value.get("cookies").and_then(JsonValue::as_array).unwrap() {
        validate_cookie(cookie)?;
    }
    for origin in value.get("origins").and_then(JsonValue::as_array).unwrap() {
        validate_origin(origin)?;
    }
    let mut state = value.clone();
    // `__Host-` cookies must be host-only: no Domain attribute, Path=/, Secure.
    if let Some(cookies) = state.get_mut("cookies").and_then(JsonValue::as_array_mut) {
        for cookie in cookies {
            let name = cookie.get("name").and_then(JsonValue::as_str).unwrap_or("");
            if !name.starts_with("__Host-") {
                continue;
            }
            if let Some(domain) = cookie.get_mut("domain").and_then(|v: &mut JsonValue| v.as_str().map(|s| s.to_string())) {
                let stripped = domain.strip_prefix('.').unwrap_or(&domain).to_string();
                cookie["domain"] = json!(stripped);
            }
            cookie["path"] = json!("/");
            cookie["secure"] = json!(true);
        }
    }
    Ok(state)
}

/// `chatGptWebStorageStateFromCookieHeader(raw)` asal.
pub fn chat_gpt_web_storage_state_from_cookie_header(raw: &str) -> Result<JsonValue, String> {
    let header = raw.trim().trim_start_matches("Cookie:").trim_start_matches("cookie:").trim();
    if header.is_empty() {
        return Err("ChatGPT Web Cookie header is empty".to_string());
    }
    // Bare session-token value (no `name=` prefix at all).
    if !header.contains('=') {
        return normalize_chat_gpt_web_storage_state(&json!({
            "cookies": [{
                "name": "__Secure-next-auth.session-token",
                "value": header,
                "domain": ".chatgpt.com",
                "path": "/",
                "expires": -1,
                "httpOnly": true,
                "secure": true,
                "sameSite": "Lax",
            }],
            "origins": [],
        }));
    }
    let mut cookies: Vec<(String, String)> = Vec::new();
    for part in header.split(';') {
        let part = part.trim();
        let Some(sep) = part.find('=') else {
            // pola asal: separator <= 0 -> error; part tanpa "=" -> indexOf = -1 <= 0
            return Err("ChatGPT Web Cookie header contains an invalid cookie".to_string());
        };
        if sep == 0 {
            return Err("ChatGPT Web Cookie header contains an invalid cookie".to_string());
        }
        cookies.push((part[..sep].trim().to_string(), part[sep + 1..].to_string()));
    }
    let has_session = cookies.iter().any(|(name, _)| {
        let base = "__Secure-next-auth.session-token";
        if name == base {
            return true;
        }
        name.strip_prefix(base)
            .map(|rest| rest.len() > 1 && rest.starts_with('.') && rest[1..].chars().all(|c| c.is_ascii_digit()))
            .unwrap_or(false)
    });
    if !has_session {
        if header.contains(';') || header.contains('=') {
            return Err(
                "ChatGPT Web Cookie header is missing __Secure-next-auth.session-token".to_string(),
            );
        }
        cookies.clear();
        cookies.push(("__Secure-next-auth.session-token".to_string(), header.to_string()));
    }
    let cookie_values: Vec<JsonValue> = cookies
        .iter()
        .map(|(name, value)| {
            json!({
                "name": name,
                "value": value,
                "domain": ".chatgpt.com",
                "path": "/",
                "expires": -1,
                "httpOnly": name.starts_with("__Secure-") || name.starts_with("__Host-"),
                "secure": true,
                "sameSite": "Lax",
            })
        })
        .collect();
    normalize_chat_gpt_web_storage_state(&json!({"cookies": cookie_values, "origins": []}))
}

fn content_text(value: &JsonValue) -> Result<String, String> {
    match value {
        JsonValue::Null => Ok(String::new()),
        JsonValue::String(s) => Ok(s.clone()),
        JsonValue::Array(parts) => {
            let mut out = String::new();
            for part in parts {
                if is_record(part)
                    && matches!(part.get("type").and_then(JsonValue::as_str), Some("text" | "input_text"))
                    && part.get("text").and_then(JsonValue::as_str).is_some()
                {
                    out.push_str(part.get("text").and_then(JsonValue::as_str).unwrap());
                    continue;
                }
                if is_chat_gpt_web_attachment_content_part(part) {
                    continue;
                }
                return Err("ChatGPT Web clean-room adapter received unsupported content".to_string());
            }
            Ok(out)
        }
        _ => Err("ChatGPT Web clean-room adapter supports text content only".to_string()),
    }
}

/// `flattenMessages(messages)` asal (adapter) — pemanggil utama chatgpt-web.
fn flatten_messages(messages: &[JsonValue]) -> Result<Vec<String>, String> {
    let mut call_name_by_id: std::collections::HashMap<String, String> = Default::default();
    let mut system_lines: Vec<String> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    let mut saw_tool_activity = false;
    for value in messages {
        if !is_record(value) || value.get("role").and_then(JsonValue::as_str).is_none() {
            return Err("ChatGPT Web clean-room adapter received an invalid message".to_string());
        }
        let role = value.get("role").and_then(JsonValue::as_str).unwrap().to_string();
        let text = content_text(value.get("content").unwrap_or(&JsonValue::Null))?.trim().to_string();
        match role.as_str() {
            "system" | "developer" => {
                if !text.is_empty() {
                    system_lines.push(text);
                }
            }
            "user" => {
                if !text.is_empty() {
                    lines.push(format!("User:\n{text}"));
                }
            }
            "assistant" => {
                let mut parts: Vec<String> = Vec::new();
                if !text.is_empty() {
                    parts.push(text);
                }
                let calls = value.get("tool_calls").and_then(JsonValue::as_array).cloned().unwrap_or_default();
                for call in &calls {
                    let name = call
                        .get("function")
                        .and_then(|f| f.get("name"))
                        .and_then(JsonValue::as_str)
                        .unwrap_or("")
                        .to_string();
                    let raw_args = call
                        .get("function")
                        .and_then(|f| f.get("arguments"))
                        .cloned()
                        .unwrap_or(JsonValue::Null);
                    let args = match &raw_args {
                        JsonValue::String(s) if !s.is_empty() => s.clone(),
                        other => serde_json::to_string(other).unwrap_or_default(),
                    };
                    if let Some(id) = call.get("id").and_then(JsonValue::as_str) {
                        if !id.is_empty() {
                            call_name_by_id.insert(id.to_string(), name.clone());
                        }
                    }
                    parts.push(format!("<tool>{{\"name\": {}, \"arguments\": {}}}</tool>", json!(name), args));
                    saw_tool_activity = true;
                }
                if !parts.is_empty() {
                    lines.push(format!("Assistant:\n{}", parts.join("\n")));
                }
            }
            "tool" => {
                let id = value.get("tool_call_id").and_then(JsonValue::as_str);
                let resolved = id
                    .and_then(|i| call_name_by_id.get(i))
                    .cloned()
                    .or_else(|| value.get("name").and_then(JsonValue::as_str).map(str::to_string))
                    .unwrap_or_else(|| "tool".to_string());
                lines.push(format!(
                    "Tool result ({resolved}): {}",
                    if text.is_empty() { "(no output)".to_string() } else { text }
                ));
                saw_tool_activity = true;
            }
            other => {
                return Err(format!(
                    "ChatGPT Web clean-room adapter does not support the \"{other}\" role"
                ));
            }
        }
    }
    if saw_tool_activity {
        lines.push(
            "Continue the task using the tool results above. Do NOT repeat tool calls that already succeeded; perform the next step or give the final answer."
                .to_string(),
        );
    }
    let mut all = system_lines;
    all.extend(lines);
    Ok(all)
}

/// Hasil `buildPrompt(body)` asal.
#[derive(Debug, Clone)]
pub struct BuiltPrompt {
    pub prompt: String,
    pub has_tools: bool,
    pub requested_tools: JsonValue,
}

fn build_prompt(body: &JsonValue) -> Result<BuiltPrompt, String> {
    let messages = body.get("messages").and_then(JsonValue::as_array);
    let Some(messages) = messages.filter(|m| !m.is_empty()) else {
        return Err("ChatGPT Web clean-room adapter requires messages".to_string());
    };
    let only = &messages[0];
    let has_tools_field = body
        .get("tools")
        .and_then(JsonValue::as_array)
        .map(|t| !t.is_empty())
        .unwrap_or(false);
    let is_plain_turn = messages.len() == 1
        && is_record(only)
        && only.get("role").and_then(JsonValue::as_str) == Some("user")
        && !has_tools_field;
    let (prompt, has_tools, requested_tools) = if is_plain_turn {
        (
            content_text(only.get("content").unwrap_or(&JsonValue::Null))?,
            false,
            JsonValue::Null,
        )
    } else {
        let effective = prepare_tool_messages(body, messages);
        let prompt = flatten_messages(&effective.effective_messages)?.join("\n\n");
        (prompt, effective.has_tools, effective.requested_tools.clone())
    };
    if prompt.trim().is_empty() {
        return Err("ChatGPT Web clean-room adapter requires non-empty text".to_string());
    }
    if prompt.len() > MAX_PROMPT_BYTES {
        return Err("ChatGPT Web clean-room adapter prompt is too large".to_string());
    }
    Ok(BuiltPrompt {
        prompt,
        has_tools,
        requested_tools,
    })
}

fn reasoning_effort(body: &JsonValue) -> Option<String> {
    if let Some(s) = body.get("reasoning_effort").and_then(JsonValue::as_str) {
        return Some(s.to_lowercase());
    }
    if is_record(body.get("reasoning").unwrap_or(&JsonValue::Null)) {
        if let Some(s) = body
            .get("reasoning")
            .and_then(|r| r.get("effort"))
            .and_then(JsonValue::as_str)
        {
            return Some(s.to_lowercase());
        }
    }
    None
}

fn effort_index(effort: Option<&str>) -> Result<u64, String> {
    match effort {
        None | Some("medium") => Ok(1),
        Some("none" | "off" | "minimal" | "low") => Ok(0),
        Some("high") => Ok(2),
        Some("xhigh" | "max") => Ok(3),
        Some(other) => Err(format!(
            "ChatGPT Web clean-room adapter does not support reasoning effort {other}"
        )),
    }
}

fn normalized_model(value: &str) -> String {
    let lowered = value.trim().to_lowercase();
    let lowered = lowered.strip_prefix("chatgpt-web/").unwrap_or(&lowered).to_string();
    let lowered = lowered.strip_prefix("cgpt-web/").unwrap_or(&lowered).to_string();
    lowered.replace('.', "-")
}

/// Seleksi asal (`resolveSelection`).
#[derive(Debug, Clone, PartialEq)]
pub enum Selection {
    Free { think_enabled: bool },
    Picker { model_label: String, effort_index: u64 },
}

impl Selection {
    pub fn to_json(&self) -> JsonValue {
        match self {
            Selection::Free { think_enabled } => {
                json!({"kind": "free", "thinkEnabled": think_enabled})
            }
            Selection::Picker { model_label, effort_index } => {
                json!({"kind": "picker", "modelLabel": model_label, "effortIndex": effort_index})
            }
        }
    }
}

/// `resolveSelection(model, body)` asal.
pub fn resolve_selection(model: &str, body: &JsonValue) -> Result<Selection, String> {
    let normalized = normalized_model(model);
    match normalized.as_str() {
        "gpt-5-6-luna-free" => Ok(Selection::Free { think_enabled: false }),
        "gpt-5-6-luna-free-thinking" => Ok(Selection::Free { think_enabled: true }),
        "gpt-5-6-pro" => Ok(Selection::Picker { model_label: "GPT-5.6 Sol".into(), effort_index: 4 }),
        "gpt-5-6-instant" | "gpt-5-6" => {
            Ok(Selection::Picker { model_label: "GPT-5.6 Sol".into(), effort_index: 0 })
        }
        "gpt-5-6-thinking" | "gpt-5-6-sol" => Ok(Selection::Picker {
            model_label: "GPT-5.6 Sol".into(),
            effort_index: effort_index(reasoning_effort(body).as_deref())?,
        }),
        "gpt-5-5-pro" => Ok(Selection::Picker { model_label: "GPT-5.5".into(), effort_index: 4 }),
        "gpt-5-5-instant" => Ok(Selection::Picker { model_label: "GPT-5.5".into(), effort_index: 0 }),
        "gpt-5-5" | "gpt-5-5-thinking" => Ok(Selection::Picker {
            model_label: "GPT-5.5".into(),
            effort_index: effort_index(reasoning_effort(body).as_deref())?,
        }),
        _ => Err(format!(
            "ChatGPT Web clean-room adapter received an unsupported model: {model}"
        )),
    }
}

/// Hasil `prepareChatGptWebBrowserRequest(model, body)` asal.
#[derive(Debug, Clone)]
pub struct PreparedBrowserRequest {
    pub prompt: String,
    pub selection: Selection,
    pub attachments: Vec<AttachmentSource>,
    pub has_tools: bool,
    pub requested_tools: JsonValue,
}

/// `prepareChatGptWebBrowserRequest(model, body)` asal.
pub fn prepare_chat_gpt_web_browser_request(
    model: &str,
    body: &JsonValue,
) -> Result<PreparedBrowserRequest, String> {
    if !is_record(body) {
        return Err("ChatGPT Web clean-room adapter requires an object body".to_string());
    }
    let built = build_prompt(body)?;
    let messages = body
        .get("messages")
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default();
    let attachments = extract_chat_gpt_web_attachment_sources(&messages)
        .map_err(|e| e.message)?;
    Ok(PreparedBrowserRequest {
        prompt: built.prompt,
        selection: resolve_selection(model, body)?,
        attachments,
        has_tools: built.has_tools,
        requested_tools: built.requested_tools,
    })
}

/// `resolveChatGptWebPluginHints(value)` asal.
pub fn resolve_chat_gpt_web_plugin_hints(value: Option<&JsonValue>) -> Vec<String> {
    let Some(value) = value else { return Vec::new() };
    let list: Vec<String> = match value {
        JsonValue::Array(items) => items
            .iter()
            .map(|v| match v {
                JsonValue::String(s) => s.clone(),
                _ => String::new(),
            })
            .collect(),
        JsonValue::String(s) => s.split([',', '\n']).map(|p| p.to_string()).collect(),
        _ => Vec::new(),
    };
    let mut seen: HashSet<String> = HashSet::new();
    let mut hints = Vec::new();
    for raw in list {
        let hint = raw.trim().to_string();
        if !is_plugin_hint(&hint) || seen.contains(&hint) {
            continue;
        }
        seen.insert(hint.clone());
        hints.push(hint);
    }
    hints
}

fn is_plugin_hint(hint: &str) -> bool {
    // /^plugin:[A-Za-z0-9_-]+$/
    match hint.strip_prefix("plugin:") {
        Some(rest) => {
            !rest.is_empty()
                && rest
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        }
        None => false,
    }
}

/// `readStorageState(credentials)` asal.
pub fn read_storage_state(credentials: &JsonValue) -> Result<JsonValue, String> {
    let provider_data = credentials.get("providerSpecificData");
    let raw = provider_data
        .and_then(|p| p.get("storageState"))
        .or_else(|| credentials.get("apiKey"));
    if let Some(JsonValue::String(raw)) = raw {
        let trimmed = raw.trim();
        if trimmed.starts_with('{') {
            let parsed: JsonValue = serde_json::from_str(trimmed).map_err(|_| {
                "ChatGPT Web browser storage state JSON is invalid".to_string()
            })?;
            return normalize_chat_gpt_web_storage_state(&parsed);
        }
        return chat_gpt_web_storage_state_from_cookie_header(trimmed);
    }
    normalize_chat_gpt_web_storage_state(raw.unwrap_or(&JsonValue::Null))
}

fn optional_string(value: Option<&JsonValue>) -> Option<String> {
    match value {
        Some(JsonValue::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
        _ => None,
    }
}

/// `resolveChatGptWebChromeExecutable(explicit)` asal.
pub fn resolve_chat_gpt_web_chrome_executable(explicit: Option<&str>) -> Option<String> {
    let mut candidates: Vec<Option<String>> = vec![
        explicit.map(str::to_string),
        std::env::var("CHATGPT_WEB_CHROME_PATH").ok(),
        std::env::var("CHROME_PATH").ok(),
        Some("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".to_string()),
        Some("/usr/bin/google-chrome".to_string()),
        Some("/usr/bin/google-chrome-stable".to_string()),
        Some("/usr/bin/chromium".to_string()),
        Some("/usr/bin/chromium-browser".to_string()),
    ];
    for var in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"] {
        if let Ok(value) = std::env::var(var) {
            candidates.push(Some(
                Path::new(&value)
                    .join("Google")
                    .join("Chrome")
                    .join("Application")
                    .join("chrome.exe")
                    .to_string_lossy()
                    .to_string(),
            ));
        }
    }
    candidates.into_iter().find_map(|candidate| {
        candidate.filter(|s| {
            let trimmed = s.trim();
            !trimmed.is_empty() && Path::new(trimmed).exists()
        })
    })
}

/// Input `createDefaultSession(input)` asal.
#[derive(Debug, Clone)]
pub struct DefaultSessionInput {
    pub connection_id: String,
    pub storage_state: JsonValue,
    pub selection: Selection,
    pub user_agent: Option<String>,
    pub locale: Option<String>,
    pub timezone: Option<String>,
    pub chrome_executable_path: Option<String>,
}

/// Digest pool-key asal (`createHash("sha256")...slice(0,16)` secara konseptual;
/// di asal digest hex penuh dipakai sebagai nama konteks pool).
pub fn session_pool_digest(connection_id: &str, storage_state: &JsonValue) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(connection_id.as_bytes());
    hasher.update(b"\0");
    hasher.update(serde_json::to_string(storage_state).unwrap_or_default().as_bytes());
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// `createDefaultSession(input)` asal — lewat pool CDP (`browserPool`).
pub async fn create_default_session(
    input: &DefaultSessionInput,
) -> Result<PlaywrightChatGptWebBrowserSession, String> {
    let digest = session_pool_digest(&input.connection_id, &input.storage_state);
    let key = format!("chatgpt-web-cleanroom:{digest}");
    let options = crate::open_sse_services_browser_pool::BrowserContextOptions {
        cookie_domain: Some("chatgpt.com".to_string()),
        storage_state: Some(input.storage_state.clone()),
        user_agent: input.user_agent.clone(),
        locale: input.locale.clone(),
        timezone: input.timezone.clone(),
        warmup_url: Some(CHATGPT_WEB_PAGE_URL.to_string()),
        headless: Some(true),
        executable_path: resolve_chat_gpt_web_chrome_executable(
            input.chrome_executable_path.as_deref(),
        ),
        ..Default::default()
    };
    let launcher = crate::open_sse_services_browser_pool::default_browser_launcher();
    let _ = crate::open_sse_services_browser_pool::acquire_browser_context(
        &key,
        &options,
        &launcher,
    )
    .await?;
    let page = crate::open_sse_services_browser_pool::open_page_for_key(&key, true).await?;
    // ponytail: model per-proses W1 — warmup page ADALAH target utama yang
    // sama dengan hasil open_page_for_key, jadi hasil mark_warmup_page_used
    // tidak mengubah handle (asal: pooled.warmupPage ?? await openPage(pooled)).
    let _ = crate::open_sse_services_browser_pool::mark_warmup_page_used(&key, true);
    Ok(PlaywrightChatGptWebBrowserSession::new_with_page(
        page,
        Some(CHATGPT_WEB_PAGE_URL),
        Some(input.selection.to_json()),
        false,
    ))
}

fn now_sec() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// `buildChatGptWebOpenAiResponse(model, result, stream, metadata?)` asal.
pub fn build_chat_gpt_web_open_ai_response(
    model: &str,
    text: &str,
    stream: bool,
    metadata_id: Option<&str>,
    metadata_created: Option<i64>,
) -> reqwest::Response {
    let id = metadata_id
        .map(str::to_string)
        .unwrap_or_else(|| format!("chatcmpl-{}", uuid::Uuid::new_v4()));
    let created = metadata_created.unwrap_or_else(now_sec);
    if !stream {
        let body = json!({
            "id": id,
            "object": "chat.completion",
            "created": created,
            "model": model,
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": text},
                "finish_reason": "stop",
            }],
        });
        return rebuild_response(200, &[("Content-Type", "application/json")], body.to_string());
    }
    let chunks = [
        json!({
            "id": id, "object": "chat.completion.chunk", "created": created, "model": model,
            "choices": [{"index": 0, "delta": {"role": "assistant"}, "finish_reason": null}],
        }),
        json!({
            "id": id, "object": "chat.completion.chunk", "created": created, "model": model,
            "choices": [{"index": 0, "delta": {"content": text}, "finish_reason": null}],
        }),
        json!({
            "id": id, "object": "chat.completion.chunk", "created": created, "model": model,
            "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
        }),
    ];
    let mut body = String::new();
    for chunk in &chunks {
        body.push_str(&format!("data: {}\n\n", serde_json::to_string(chunk).unwrap_or_default()));
    }
    body.push_str("data: [DONE]\n\n");
    rebuild_response(
        200,
        &[("Content-Type", "text/event-stream; charset=utf-8")],
        body,
    )
}

fn rebuild_response(status: u16, headers: &[(&str, &str)], body: String) -> reqwest::Response {
    let mut builder = axum::http::Response::builder().status(status);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let http_response = builder.body(body).expect("valid response builder");
    reqwest::Response::from(http_response)
}

/// Input `executeChatGptWebCleanRoom(input)` asal.
#[derive(Debug, Clone)]
/// Input clean room (`executeChatGptWebCleanRoom`). `abort` adalah
/// token pembatalan per-request klien (`ExecutorRequest.abort` dari
/// `ChatExecutor`); `None` hanya untuk pemanggil tanpa jalur klien.
pub struct CleanRoomInput {
    pub model: String,
    pub body: JsonValue,
    pub stream: bool,
    pub credentials: JsonValue,
    pub abort: Option<tokio_util::sync::CancellationToken>,
}

/// Nilai attachment untuk sesi browser, persis field hasil
/// `resolveChatGptWebAttachments` asal (`attachments.js:222-239`): `data`
/// adalah byte mentah (`Buffer` asal; di sini array angka JSON via
/// `to_value(Vec<u8>)`, yang dibaca `attachmentBytes(...data)` in-page
/// firstParty sebagai `Uint8Array`). `size` diambil dari panjang `data`
/// aktual agar selalu konsisten dengan byte yang dikirim.
fn attachment_values(attachments: &[ResolvedAttachment]) -> Vec<JsonValue> {
    attachments
        .iter()
        .map(|a| match a {
            ResolvedAttachment::Image { name, mime_type, width, height, data, .. } => json!({
                "kind": "image",
                "name": name,
                "mimeType": mime_type,
                "size": data.len(),
                "data": serde_json::to_value(data).unwrap_or(JsonValue::Null),
                "width": width,
                "height": height,
            }),
            ResolvedAttachment::File { name, mime_type, data, .. } => json!({
                "kind": "file",
                "name": name,
                "mimeType": mime_type,
                "size": data.len(),
                "data": serde_json::to_value(data).unwrap_or(JsonValue::Null),
            }),
        })
        .collect()
}

/// `executeChatGptWebCleanRoom(input)` asal — HTTP-less browser path; sesi
/// dibuat `create_default_session` setelah validasi/preparasi persis asal.
pub async fn execute_chat_gpt_web_clean_room(input: &CleanRoomInput) -> Result<reqwest::Response, String> {
    let prepared = prepare_chat_gpt_web_browser_request(&input.model, &input.body)?;
    let attachments: Vec<ResolvedAttachment> =
        resolve_chat_gpt_web_attachments(&prepared.attachments).map_err(|e| e.message)?;
    let storage_state = read_storage_state(&input.credentials)?;
    let connection_id = optional_string(input.credentials.get("connectionId"))
        .ok_or_else(|| "ChatGPT Web clean-room adapter requires a connection ID".to_string())?;
    let provider_data = input.credentials.get("providerSpecificData").cloned().unwrap_or(JsonValue::Null);
    let session = create_default_session(&DefaultSessionInput {
        connection_id: connection_id.clone(),
        storage_state: storage_state.clone(),
        selection: prepared.selection.clone(),
        user_agent: optional_string(provider_data.get("customUserAgent")),
        locale: optional_string(provider_data.get("locale")),
        timezone: optional_string(provider_data.get("timezone")),
        chrome_executable_path: resolve_chat_gpt_web_chrome_executable(
            optional_string(provider_data.get("chromeExecutablePath")).as_deref(),
        ),
    })
    .await?;
    let plugin_hints = resolve_chat_gpt_web_plugin_hints(provider_data.get("pluginHints"));
    let attachment_values = attachment_values(&attachments);
    let result = run_chat_gpt_web_browser_turn(
        &session,
        &BrowserTurnRequest {
            prompt: prepared.prompt.clone(),
            attachments: attachment_values,
            plugin_hints,
            timeout_ms: None,
            abort: input.abort.clone(),
        },
    )
    .await?;
    if !prepared.has_tools {
        return Ok(build_chat_gpt_web_open_ai_response(&input.model, &result.text, input.stream, None, None));
    }
    let buffered = build_chat_gpt_web_open_ai_response(&input.model, &result.text, false, None, None);
    let requested = prepared
        .requested_tools
        .as_array()
        .cloned()
        .unwrap_or_default();
    Ok(build_tool_mode_response(
        buffered,
        Some(&requested),
        input.stream,
        &ToolModeMeta {
            id_seed: Some("cgpt".to_string()),
            cid: format!("chatcmpl-{}", uuid::Uuid::new_v4()),
            created: now_sec(),
            model: input.model.clone(),
        },
    )
    .await)
}

pub fn module_name() -> &'static str {
    "open-sse/executors/chatgpt-web/adapter.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_state_from_cookie_header() {
        let mut state = chat_gpt_web_storage_state_from_cookie_header("__Secure-next-auth.session-token=abc; other=1").unwrap();
        let cookies = state["cookies"].as_array().unwrap();
        assert_eq!(cookies.len(), 2);
        assert_eq!(cookies[0]["name"], "__Secure-next-auth.session-token");
        assert_eq!(cookies[0]["httpOnly"], true);
        // Bare token tanpa "=".
        let bare = chat_gpt_web_storage_state_from_cookie_header("bare-token-value").unwrap();
        assert_eq!(bare["cookies"][0]["value"], "bare-token-value");
        // Cookie tanpa session token -> error persis asal.
        let err = chat_gpt_web_storage_state_from_cookie_header("a=1; b=2").unwrap_err();
        assert!(err.contains("missing __Secure-next-auth.session-token"), "{err}");
        // __Host- dinormalisasi host-only.
        let host_state = normalize_chat_gpt_web_storage_state(&json!({
            "cookies": [{
                "name": "__Host-x", "value": "v", "domain": ".chatgpt.com", "path": "/x",
                "expires": -1, "httpOnly": true, "secure": false, "sameSite": "Lax"
            }],
            "origins": []
        }))
        .unwrap();
        assert_eq!(host_state["cookies"][0]["domain"], "chatgpt.com");
        assert_eq!(host_state["cookies"][0]["path"], "/");
        assert_eq!(host_state["cookies"][0]["secure"], true);
        let _ = &mut state;
    }

    #[test]
    fn selection_mapping() {
        assert_eq!(
            resolve_selection("chatgpt-web/gpt-5.6-pro", &json!({})).unwrap(),
            Selection::Picker { model_label: "GPT-5.6 Sol".into(), effort_index: 4 }
        );
        assert_eq!(
            resolve_selection("gpt-5.5-thinking", &json!({"reasoning_effort": "high"})).unwrap(),
            Selection::Picker { model_label: "GPT-5.5".into(), effort_index: 2 }
        );
        assert!(resolve_selection("gpt-4o", &json!({})).unwrap_err().contains("unsupported model"));
        assert!(resolve_selection("gpt-5-6-thinking", &json!({"reasoning_effort": "banana"}))
            .unwrap_err()
            .contains("does not support reasoning effort banana"));
    }

    #[test]
    fn prompt_prepare_plain_vs_multi() {
        let body = json!({"messages": [{"role": "user", "content": "hello"}]});
        let p = prepare_chat_gpt_web_browser_request("gpt-5.6", &body).unwrap();
        assert_eq!(p.prompt, "hello");
        assert!(!p.has_tools);

        let body = json!({"messages": [
            {"role": "system", "content": "sys"},
            {"role": "user", "content": "q"},
        ]});
        let p = prepare_chat_gpt_web_browser_request("gpt-5.6", &body).unwrap();
        assert!(p.prompt.starts_with("sys"), "{}", p.prompt);
        assert!(p.prompt.contains("User:\nq"), "{}", p.prompt);
    }

    #[test]
    fn plugin_hints_dedupe_and_filter() {
        let hints = resolve_chat_gpt_web_plugin_hints(Some(&json!(["plugin:a", "plugin:a", "junk", "plugin:b_c-1"])));
        assert_eq!(hints, vec!["plugin:a".to_string(), "plugin:b_c-1".to_string()]);
        let hints = resolve_chat_gpt_web_plugin_hints(Some(&json!("plugin:x,plugin:y\n")));
        assert_eq!(hints.len(), 2);
    }

    #[test]
    fn foreign_cookie_rejected() {
        let bad = json!({
            "cookies": [{
                "name": "x", "value": "v", "domain": ".evil.com", "path": "/",
                "expires": -1, "httpOnly": false, "secure": true, "sameSite": "Lax"
            }],
            "origins": []
        });
        assert!(normalize_chat_gpt_web_storage_state(&bad)
            .unwrap_err()
            .contains("foreign cookie domain"));
    }
}
