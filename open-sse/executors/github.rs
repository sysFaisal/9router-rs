//! Port dari 9router `open-sse/executors/github.js` (434 baris).
//!
//! `GithubExecutor extends BaseExecutor` dengan
//! `super("github", PROVIDERS.github)`. Routing:
//! - model claude* -> `executeWithMessagesEndpoint` (`/v1/messages`,
//!   translasi OpenAI->Claude sendiri, `_toolNameMap` dibuang),
//! - model yang sudah dikenal membutuhkan `/responses` (cache per instance
//!   `knownCodexModels`) -> `executeWithResponsesEndpoint`,
//! - sisanya `super.execute` ke `/chat/completions` dengan sanitasi content;
//!   HTTP 400 dengan pesan "not accessible via the /chat/completions
//!   endpoint"/"The requested model is not supported" -> cache model lalu
//!   eskalasi ke `/responses` dengan options asal.
//!
//! Perbedaan yang dipaksa port:
//! - `crypto.randomUUID?.()` -> `uuid::Uuid::new_v4()` (crate `uuid` v4
//!   sudah ada di Cargo.toml; fallback timestamp-random asal tidak pernah
//!   terpicu karena `randomUUID` selalu ada di Node).
//! - `config.responsesUrl`/`messagesUrl`/`clientId`/`clientSecret` dibaca
//!   dari registry `crate::registry` (origin `providers/index.js`
//!   menginjeksi field oauth ke transport: `clientId`/`clientSecret`/
//!   `tokenUrl`); `GITHUB_COPILOT.*` dari `transport.copilot` registry
//!   (asal `config/appConstants.js` menurunkan dari `PROVIDERS.github.copilot`);
//!   `OAUTH_ENDPOINTS.github.token` dari `oauth.tokenUrl` registry
//!   (asal `PROVIDER_OAUTH.github.tokenUrl`).
//! - TransformStream JS -> `futures_util::stream::unfold` di atas
//!   `bytes_stream()` upstream; buffer baris, `parseSSELine`, done ->
//!   `SSE_DONE` hanya bila `stream === true`, flush memproses sisa buffer.
//!   Response dibangun ulang via `axum::http::Response` (pola
//!   `claude.rs::rebuild_response`); body kosong upstream -> response
//!   kosong dengan status/header asal.
//! - `knownCodexModels` adalah `Set` per instance JS; di Rust disimpan di
//!   struct executor (dispatch membuat instance baru per panggilan melalui
//!   `get_executor`, jadi cache hanya hidup selama satu `execute` — sama
//!   seperti perilaku asal bila instance dibuat ulang per request).
//! - `proxyAwareFetch` lewat `crate::open_sse_utils_proxy_fetch` (pattern
//!   `vertex.rs`); `proxyOptions` dari `ExecutorRequest` belum ada
//!   field-nya di kontrak chatCore, jadi selalu `None` (direct/env proxy).
//!   ponytail: sambungkan saat kontrak membawa proxyOptions.
//! - `signal` (AbortSignal) dibawa sebagai token abort ke `ExecuteArgs`
//!   cabang chat/completions; cabang messages/responses lewat
//!   `proxy_aware_fetch` tanpa signal (pemanggil membatalkan lewat futurenya).
//!
//! Nama fungsi mengikuti mapping JS: `isClaudeModel -> is_claude_model`,
//! `buildUrl -> build_url`, `buildHeaders -> build_headers`,
//! `sanitizeMessagesForChatCompletions -> sanitize_messages_for_chat_completions`,
//! `requiresMaxCompletionTokens -> requires_max_completion_tokens`,
//! `transformRequest -> transform_request`,
//! `supportsResponsesEndpoint -> supports_responses_endpoint`,
//! `executeWithResponsesEndpoint -> execute_with_responses_endpoint`,
//! `executeWithMessagesEndpoint -> execute_with_messages_endpoint`,
//! `refreshCopilotToken -> refresh_copilot_token`,
//! `refreshGitHubToken -> refresh_github_token`,
//! `refreshCredentials -> refresh_credentials`, `needsRefresh -> needs_refresh`.

#![allow(dead_code)]

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;
use serde_json::{json, Map, Value as JsonValue};

use super::base::{credential_str, BaseExecutor, ExecuteArgs, Headers};
use super::default_executor::registry_value_to_json;
use crate::open_sse_translator::concerns_param_support::strip_unsupported_params;
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::request::openai_responses::openai_to_openai_responses_request;
use crate::open_sse_translator::response::openai_responses::open_ai_responses_to_open_ai_response;
use crate::open_sse_translator::{
    init_state, translate_request, translate_response, TranslateRequestParams,
};

use crate::open_sse_providers_shared::ANTHROPIC_API_VERSION;
use crate::open_sse_utils_stream_helpers::{format_sse, is_done_chunk, parse_sse_line, SSE_DONE};

/// `HTTP_STATUS.BAD_REQUEST` (config/runtimeConfig.js asal); nilai numerik
/// di use-site sesuai spec batch (runtimeConfig.rs masih stub).
const HTTP_STATUS_BAD_REQUEST: u16 = 400;

/// `refreshCopilotToken` asal memakai URL ini literal di JS; nilai yang sama
/// ada di registry `oauth.copilotTokenUrl` — sumber registry dipakai.
fn copilot_token_url() -> Option<&'static str> {
    crate::registry::by_id("github")
        .and_then(|d| d.jget(&["oauth", "copilotTokenUrl"]))
        .and_then(|v| v.as_str())
}

/// `OAUTH_ENDPOINTS.github.token` asal = `PROVIDER_OAUTH.github.tokenUrl`.
fn github_oauth_token_url() -> Option<&'static str> {
    crate::registry::by_id("github").and_then(|d| d.oauth_token_url())
}

/// `GITHUB_COPILOT.*` asal diturunkan dari `PROVIDERS.github.copilot`
/// (appConstants.js:32-40); di Rust dibaca dari registry yang sama.
fn copilot_field(key: &str) -> Option<&'static str> {
    crate::registry::by_id("github")
        .and_then(|d| d.jget(&["transport", "copilot", key]))
        .and_then(|v| v.as_str())
}

/// `config.clientId`/`config.clientSecret`: injeksi oauth ke transport
/// asal (providers/index.js `OAUTH_INJECT_FIELDS`); di Rust dibaca dari
/// blok `oauth` registry langsung.
fn oauth_field(key: &str) -> Option<&'static str> {
    crate::registry::by_id("github")
        .and_then(|d| d.jget(&["oauth", key]))
        .and_then(|v| v.as_str())
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// Truthiness JS untuk nilai JSON.
fn js_truthy(value: Option<&JsonValue>) -> bool {
    match value {
        None | Some(JsonValue::Null) | Some(JsonValue::Bool(false)) => false,
        Some(JsonValue::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Some(JsonValue::String(s)) => !s.is_empty(),
        _ => true,
    }
}

/// `isClaudeModel(model)` — port 1:1 (`/claude/i.test(model || "")`).
pub fn is_claude_model(model: &str) -> bool {
    model.to_ascii_lowercase().contains("claude")
}

/// `supportsResponsesEndpoint(model)` — port 1:1 (fix #1062).
pub fn supports_responses_endpoint(model: &str) -> bool {
    let m = model.to_ascii_lowercase();
    !(m.contains("gemini") || m.contains("claude"))
}

/// `requiresMaxCompletionTokens(model)` (`/gpt-5|o[134]-/i`).
pub fn requires_max_completion_tokens(model: &str) -> bool {
    let m = model.to_ascii_lowercase();
    m.contains("gpt-5") || m.contains("o1-") || m.contains("o3-") || m.contains("o4-")
}

/// `sanitizeMessagesForChatCompletions(body)` — port 1:1.
pub fn sanitize_messages_for_chat_completions(body: &JsonValue) -> JsonValue {
    if !js_truthy(body.get("messages")) {
        return body.clone();
    }

    let mut sanitized = body.clone();
    let messages = match body.get("messages").and_then(|m| m.as_array()) {
        Some(messages) => messages.clone(),
        None => return body.clone(),
    };

    let cleaned_messages: Vec<JsonValue> = messages
        .iter()
        .map(|msg| {
            // assistant messages with only tool_calls have content: null — leave as-is
            if !js_truthy(msg.get("content")) {
                return msg.clone();
            }

            // String content is always fine
            if msg.get("content").map(|c| c.is_string()).unwrap_or(false) {
                return msg.clone();
            }

            // Array content: filter/convert unsupported part types
            if let Some(parts) = msg.get("content").and_then(|c| c.as_array()) {
                let clean_content: Vec<JsonValue> = parts
                    .iter()
                    .map(|part| {
                        let part_type = part.get("type").and_then(|t| t.as_str());
                        if part_type == Some("text") || part_type == Some("image_url") {
                            return part.clone();
                        }
                        // Serialize tool_use, tool_result, thinking, etc. as text
                        let text = part
                            .get("text")
                            .filter(|v| js_truthy(Some(v)))
                            .cloned()
                            .or_else(|| {
                                part.get("content")
                                    .filter(|v| js_truthy(Some(v)))
                                    .cloned()
                            })
                            .unwrap_or_else(|| {
                                JsonValue::String(
                                    serde_json::to_string(part).unwrap_or_default(),
                                )
                            });
                        let text_str = match &text {
                            JsonValue::String(s) => s.clone(),
                            other => serde_json::to_string(other).unwrap_or_default(),
                        };
                        json!({ "type": "text", "text": text_str })
                    })
                    .filter(|part| {
                        part.get("text").and_then(|t| t.as_str()) != Some("")
                    })
                    .collect();

                let mut next = msg.clone();
                if let Some(obj) = next.as_object_mut() {
                    obj.insert(
                        "content".to_string(),
                        if clean_content.is_empty() {
                            JsonValue::Null
                        } else {
                            JsonValue::Array(clean_content)
                        },
                    );
                }
                return next;
            }

            msg.clone()
        })
        .collect();

    if let Some(obj) = sanitized.as_object_mut() {
        obj.insert("messages".to_string(), JsonValue::Array(cleaned_messages));
    }
    sanitized
}

/// Rebuild `reqwest::Response` dari status/header asal (pola claude.rs).
fn rebuild_stream_response(
    status: reqwest::StatusCode,
    headers: &reqwest::header::HeaderMap,
    body: reqwest::Body,
) -> reqwest::Response {
    let mut builder = axum::http::Response::builder().status(status.as_u16());
    for (name, value) in headers.iter() {
        builder = builder.header(name.as_str(), value.as_bytes());
    }
    let http_response = builder.body(body).expect("valid response builder");
    reqwest::Response::from(http_response)
}

/// `GithubExecutor` (github.js) — `BaseExecutor("github", PROVIDERS.github)`.
#[derive(Clone)]
pub struct GithubExecutor {
    pub base: BaseExecutor,
    /// `knownCodexModels` (Set JS per instance).
    known_codex_models: std::sync::Arc<Mutex<HashSet<String>>>,
}

impl GithubExecutor {
    /// `constructor()`: `super("github", PROVIDERS.github)`.
    pub fn new() -> Self {
        let config = crate::registry::by_id("github")
            .and_then(|d| d.transport())
            .map(registry_value_to_json);
        GithubExecutor {
            base: BaseExecutor::new("github", config),
            known_codex_models: std::sync::Arc::new(Mutex::new(HashSet::new())),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `buildUrl(model, stream, urlIndex = 0)` — selalu `config.baseUrl`.
    pub fn build_url(
        &self,
        _model: &str,
        _stream: bool,
        _url_index: usize,
        _credentials: &JsonValue,
    ) -> String {
        self.base.cfg_str("baseUrl").unwrap_or("").to_string()
    }

    fn copilot_cfg(&self, key: &str) -> Option<String> {
        self.base
            .cfg("copilot")
            .and_then(|c| c.get(key))
            .and_then(JsonValue::as_str)
            .map(str::to_string)
            .or_else(|| copilot_field(key).map(str::to_string))
    }

    /// `buildHeaders(credentials, stream = true)` — urutan persis asal.
    pub fn build_headers(&self, credentials: &JsonValue, stream: bool) -> Headers {
        let token = credential_str(credentials, "copilotToken")
            .or_else(|| credential_str(credentials, "accessToken"))
            .unwrap_or("");
        let mut headers = Headers::new();
        headers.set("Authorization", &format!("Bearer {token}"));
        headers.set("Content-Type", "application/json");
        headers.set("copilot-integration-id", "vscode-chat");
        headers.set(
            "editor-version",
            &format!(
                "vscode/{}",
                self.copilot_cfg("vscodeVersion").unwrap_or_default()
            ),
        );
        headers.set(
            "editor-plugin-version",
            &format!(
                "copilot-chat/{}",
                self.copilot_cfg("chatVersion").unwrap_or_default()
            ),
        );
        headers.set(
            "user-agent",
            &self.copilot_cfg("userAgent").unwrap_or_default(),
        );
        headers.set("openai-intent", "conversation-panel");
        headers.set(
            "x-github-api-version",
            &self.copilot_cfg("apiVersion").unwrap_or_default(),
        );
        // crypto.randomUUID?.() || `${Date.now()}-${Math.random()...}`
        headers.set("x-request-id", &uuid::Uuid::new_v4().to_string());
        headers.set("x-vscode-user-agent-library-version", "electron-fetch");
        headers.set("X-Initiator", "user");
        // Harmless no-op on /chat/completions and /responses; required by /v1/messages.
        headers.set("anthropic-version", ANTHROPIC_API_VERSION);
        headers.set(
            "Accept",
            if stream {
                "text/event-stream"
            } else {
                "application/json"
            },
        );
        headers
    }

    /// `transformRequest(model, body, stream, credentials)` — port 1:1.
    pub fn transform_request(
        &self,
        model: &str,
        body: &JsonValue,
        _stream: bool,
        _credentials: &JsonValue,
    ) -> JsonValue {
        let mut transformed = body.clone();
        if requires_max_completion_tokens(model) && js_truthy(transformed.get("max_tokens")) {
            let max_tokens = transformed.get("max_tokens").cloned().unwrap();
            if let Some(obj) = transformed.as_object_mut() {
                obj.insert("max_completion_tokens".to_string(), max_tokens);
                obj.remove("max_tokens");
            }
        }
        // "none" means no thinking — strip it so models that don't support "none" don't 400
        if transformed.get("reasoning_effort").and_then(JsonValue::as_str) == Some("none") {
            if let Some(obj) = transformed.as_object_mut() {
                obj.remove("reasoning_effort");
            }
        }
        // Config-driven strip of params unsupported by this provider/model
        strip_unsupported_params(Some("github"), Some(model), &mut transformed);
        transformed
    }

    /// `executeWithResponsesEndpoint(options)` — port 1:1.
    pub async fn execute_with_responses_endpoint(
        &self,
        model: &str,
        body: &JsonValue,
        stream_flag: bool,
        credentials: &JsonValue,
    ) -> Result<reqwest::Response, String> {
        let url = self
            .base
            .cfg_str("responsesUrl")
            .unwrap_or("")
            .to_string();
        let headers = self.build_headers(credentials, stream_flag);

        let transformed_body =
            openai_to_openai_responses_request(model, body, stream_flag, Some(credentials));

        tracing::debug!(target: "GITHUB", "Sending translated request to /responses");

        let options = crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions::new(
            headers.clone(),
            Some(
                serde_json::to_string(&transformed_body)
                    .map_err(|e| format!("serialize request body: {e}"))?
                    .into_bytes(),
            ),
        );
        let response = crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(
            &url,
            &options,
            None,
        )
        .await?;

        if !response.status().is_success() {
            return Ok(response);
        }

        let mut state = init_state(FORMATS::OPENAI_RESPONSES);
        state.model = Some(model.to_string());

        let status = response.status();
        let resp_headers = response.headers().clone();
        let upstream = response.bytes_stream();

        // Buffer + decoder stream asal: tahan tail UTF-8 tak lengkap.
        let mut pending: Vec<u8> = Vec::new();
        let mut buffer = String::new();
        let stream = futures_util::StreamExt::fuse(futures_util::stream::unfold(
            (upstream, std::mem::take(&mut pending), std::mem::take(&mut buffer), state, stream_flag, false),
            |(mut upstream, mut pending, mut buffer, mut state, stream_flag, flushed)| async move {
                if flushed {
                    return None;
                }
                loop {
                    match upstream.next().await {
                        Some(Ok(bytes)) => {
                            pending.extend_from_slice(&bytes);
                            let text = decode_pending(&mut pending, false);
                            buffer.push_str(&text);
                            let mut out = String::new();
                            loop {
                                let Some(nl) = buffer.find('\n') else { break };
                                let line: String = buffer.drain(..=nl).collect();
                                let line = line.strip_suffix('\n').unwrap_or(&line);
                                let trimmed = line.trim();
                                if trimmed.is_empty() {
                                    continue;
                                }
                                let Some(parsed) = parse_sse_line(trimmed, None) else {
                                    continue;
                                };
                                if is_done_chunk(&parsed) && stream_flag {
                                    out.push_str(SSE_DONE);
                                    continue;
                                }
                                if let Some(converted) =
                                    open_ai_responses_to_open_ai_response(&parsed, &mut state)
                                {
                                    for chunk in converted {
                                        out.push_str(&format_sse(Some(&chunk), FORMATS::OPENAI));
                                    }
                                }
                            }
                            if !out.is_empty() {
                                return Some((
                                    Ok::<_, String>(axum::body::Bytes::from(out.into_bytes())),
                                    (upstream, pending, buffer, state, stream_flag, false),
                                ));
                            }
                            // baris parsial belum lengkap: baca chunk berikut
                        }
                        Some(Err(e)) => {
                            return Some((
                                Err(format!("upstream stream error: {e}")),
                                (upstream, pending, buffer, state, stream_flag, true),
                            ));
                        }
                        None => {
                            // flush(controller) asal: proses sisa buffer.
                            buffer.push_str(&decode_pending(&mut pending, true));
                            let mut out = String::new();
                            let trimmed = buffer.trim();
                            if !trimmed.is_empty() {
                                if let Some(parsed) = parse_sse_line(trimmed, None) {
                                    if !is_done_chunk(&parsed) {
                                        if let Some(converted) =
                                            open_ai_responses_to_open_ai_response(
                                                &parsed,
                                                &mut state,
                                            )
                                        {
                                            for chunk in converted {
                                                out.push_str(&format_sse(
                                                    Some(&chunk),
                                                    FORMATS::OPENAI,
                                                ));
                                            }
                                        }
                                    }
                                }
                            }
                            if out.is_empty() {
                                return None;
                            }
                            return Some((
                                Ok(axum::body::Bytes::from(out.into_bytes())),
                                (upstream, pending, buffer, state, stream_flag, true),
                            ));
                        }
                    }
                }
            },
        ));

        let body = reqwest::Body::wrap_stream(stream);
        Ok(rebuild_stream_response(status, &resp_headers, body))
    }

    /// `executeWithMessagesEndpoint(options)` — port 1:1.
    pub async fn execute_with_messages_endpoint(
        &self,
        model: &str,
        body: &JsonValue,
        stream_flag: bool,
        credentials: &JsonValue,
    ) -> Result<reqwest::Response, String> {
        let url = self.base.cfg_str("messagesUrl").unwrap_or("").to_string();
        let headers = self.build_headers(credentials, stream_flag);

        // Force stream:true upstream regardless of client preference.
        let params = TranslateRequestParams {
            credentials: Some(credentials.clone()),
            provider: Some("github".to_string()),
            ..Default::default()
        };
        let mut transformed_body = translate_request(
            FORMATS::OPENAI,
            FORMATS::CLAUDE,
            model,
            body,
            true,
            &params,
        );
        // _toolNameMap is internal bookkeeping — capture+delete, same as asal.
        let mut tool_name_map: Option<std::collections::HashMap<String, String>> = None;
        if let Some(obj) = transformed_body.as_object_mut() {
            if let Some(map_value) = obj.remove("_toolNameMap") {
                if let Some(map_obj) = map_value.as_object() {
                    let mut parsed = std::collections::HashMap::new();
                    for (k, v) in map_obj {
                        if let Some(s) = v.as_str() {
                            parsed.insert(k.clone(), s.to_string());
                        }
                    }
                    tool_name_map = Some(parsed);
                }
            }
        }

        tracing::debug!(target: "GITHUB", "Sending translated request to /v1/messages");

        let options = crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions::new(
            headers.clone(),
            Some(
                serde_json::to_string(&transformed_body)
                    .map_err(|e| format!("serialize request body: {e}"))?
                    .into_bytes(),
            ),
        );
        let response = crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(
            &url,
            &options,
            None,
        )
        .await?;

        if !response.status().is_success() {
            return Ok(response);
        }

        let mut state = init_state(FORMATS::CLAUDE);
        state.model = Some(model.to_string());
        if let Some(map) = tool_name_map {
            state.tool_name_map = map;
        }

        let status = response.status();
        let resp_headers = response.headers().clone();
        let upstream = response.bytes_stream();

        let mut pending: Vec<u8> = Vec::new();
        let mut buffer = String::new();
        let stream = futures_util::StreamExt::fuse(futures_util::stream::unfold(
            (upstream, std::mem::take(&mut pending), std::mem::take(&mut buffer), state, stream_flag, false),
            |(mut upstream, mut pending, mut buffer, mut state, stream_flag, flushed)| async move {
                if flushed {
                    return None;
                }
                loop {
                    match upstream.next().await {
                        Some(Ok(bytes)) => {
                            pending.extend_from_slice(&bytes);
                            let text = decode_pending(&mut pending, false);
                            buffer.push_str(&text);
                            let mut out = String::new();
                            loop {
                                let Some(nl) = buffer.find('\n') else { break };
                                let line: String = buffer.drain(..=nl).collect();
                                let line = line.strip_suffix('\n').unwrap_or(&line);
                                let trimmed = line.trim();
                                if trimmed.is_empty() {
                                    continue;
                                }
                                let Some(parsed) = parse_sse_line(trimmed, None) else {
                                    continue;
                                };
                                if is_done_chunk(&parsed) && stream_flag {
                                    out.push_str(SSE_DONE);
                                    continue;
                                }
                                for chunk in translate_response(
                                    FORMATS::CLAUDE,
                                    FORMATS::OPENAI,
                                    &parsed,
                                    &mut state,
                                ) {
                                    out.push_str(&format_sse(Some(&chunk), FORMATS::OPENAI));
                                }
                            }
                            if !out.is_empty() {
                                return Some((
                                    Ok::<_, String>(axum::body::Bytes::from(out.into_bytes())),
                                    (upstream, pending, buffer, state, stream_flag, false),
                                ));
                            }
                        }
                        Some(Err(e)) => {
                            return Some((
                                Err(format!("upstream stream error: {e}")),
                                (upstream, pending, buffer, state, stream_flag, true),
                            ));
                        }
                        None => {
                            buffer.push_str(&decode_pending(&mut pending, true));
                            let mut out = String::new();
                            let trimmed = buffer.trim();
                            if !trimmed.is_empty() {
                                if let Some(parsed) = parse_sse_line(trimmed, None) {
                                    if !is_done_chunk(&parsed) {
                                        for chunk in translate_response(
                                            FORMATS::CLAUDE,
                                            FORMATS::OPENAI,
                                            &parsed,
                                            &mut state,
                                        ) {
                                            out.push_str(&format_sse(
                                                Some(&chunk),
                                                FORMATS::OPENAI,
                                            ));
                                        }
                                    }
                                }
                            }
                            if out.is_empty() {
                                return None;
                            }
                            return Some((
                                Ok(axum::body::Bytes::from(out.into_bytes())),
                                (upstream, pending, buffer, state, stream_flag, true),
                            ));
                        }
                    }
                }
            },
        ));

        let body = reqwest::Body::wrap_stream(stream);
        Ok(rebuild_stream_response(status, &resp_headers, body))
    }

    /// `execute(options)` — port 1:1 (routing + eskalasi 400).
    pub async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream_flag: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        // Claude models: Copilot's Anthropic-native /v1/messages shim.
        if is_claude_model(model) {
            tracing::debug!(target: "GITHUB", "Using /v1/messages route for {model}");
            return self
                .execute_with_messages_endpoint(model, body, stream_flag, credentials)
                .await;
        }

        // Only use /responses for models explicitly known to need it.
        let known = self
            .known_codex_models
            .lock()
            .map(|set| set.contains(model))
            .unwrap_or(false);
        if known && supports_responses_endpoint(model) {
            tracing::debug!(target: "GITHUB", "Using cached /responses route for {model}");
            return self
                .execute_with_responses_endpoint(model, body, stream_flag, credentials)
                .await;
        }

        let sanitized_body = sanitize_messages_for_chat_completions(body);
        let me = self.clone();
        let result = self
            .base
            .execute_with(
                ExecuteArgs {
                    model,
                    body: &sanitized_body,
                    stream: stream_flag,
                    credentials,
                    provider_overrides: None,
                    abort,
                },
                {
                    let me = me.clone();
                    move |m, s, idx, c| Ok(me.build_url(m, s, idx, c))
                },
                {
                    let me = me.clone();
                    move |c, s, _url, _m, _b| Ok(me.build_headers(c, s))
                },
                {
                    let me = me.clone();
                    move |m, b, s, c| me.transform_request(m, b, s, c)
                },
            )
            .await?;

        // Only escalate to /responses for models that endpoint can actually serve.
        if result.response.status().as_u16() == HTTP_STATUS_BAD_REQUEST
            && supports_responses_endpoint(model)
        {
            let status = result.response.status();
            let resp_headers = result.response.headers().clone();
            let error_bytes = result.response.bytes().await.unwrap_or_default();
            let error_body = String::from_utf8_lossy(&error_bytes).into_owned();

            if error_body.contains("not accessible via the /chat/completions endpoint")
                || error_body.contains("The requested model is not supported")
            {
                tracing::warn!(target: "GITHUB", "Model {model} requires /responses. Switching...");
                if let Ok(mut set) = self.known_codex_models.lock() {
                    set.insert(model.to_string());
                }
                return self
                    .execute_with_responses_endpoint(model, body, stream_flag, credentials)
                    .await;
            }

            // Body sudah terbaca untuk cek eskalasi; bangun ulang response
            // dengan body yang sama agar pemanggil tetap menerima error asal.
            return Ok(rebuild_stream_response(
                status,
                &resp_headers,
                reqwest::Body::from(error_bytes),
            ));
        }

        Ok(result.response)
    }

    /// `refreshCopilotToken(githubAccessToken, log, proxyOptions = null)` —
    /// port 1:1. Token tidak pernah masuk log.
    pub async fn refresh_copilot_token(
        &self,
        github_access_token: &str,
    ) -> Option<JsonValue> {
        let Some(url) = copilot_token_url() else {
            tracing::error!(target: "TOKEN", "Copilot refresh error: copilotTokenUrl unavailable in registry");
            return None;
        };
        let mut headers = Headers::new();
        headers.set("Authorization", &format!("token {github_access_token}"));
        headers.set(
            "User-Agent",
            &self.copilot_cfg("userAgent").unwrap_or_default(),
        );
        headers.set(
            "Editor-Version",
            &format!(
                "vscode/{}",
                self.copilot_cfg("vscodeVersion").unwrap_or_default()
            ),
        );
        headers.set(
            "Editor-Plugin-Version",
            &format!(
                "copilot-chat/{}",
                self.copilot_cfg("chatVersion").unwrap_or_default()
            ),
        );
        headers.set("Accept", "application/json");
        headers.set(
            "x-github-api-version",
            &self.copilot_cfg("apiVersion").unwrap_or_default(),
        );
        let options = crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions {
            method: Some("GET".to_string()),
            headers,
            body: None,
            ..Default::default()
        };
        match crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(url, &options, None).await {
            Ok(response) => {
                if !response.status().is_success() {
                    let status = response.status().as_u16();
                    let error_text = response.text().await.unwrap_or_default();
                    tracing::error!(target: "TOKEN", "Copilot token refresh failed: {status} {error_text}");
                    return None;
                }
                let data: JsonValue = match response.json().await {
                    Ok(v) => v,
                    Err(e) => {
                        tracing::error!(target: "TOKEN", "Copilot refresh error: {e}");
                        return None;
                    }
                };
                tracing::info!(target: "TOKEN", "Copilot token refreshed");
                Some(json!({
                    "token": data.get("token").cloned().unwrap_or(JsonValue::Null),
                    "expiresAt": data.get("expires_at").cloned().unwrap_or(JsonValue::Null),
                }))
            }
            Err(e) => {
                tracing::error!(target: "TOKEN", "Copilot refresh error: {e}");
                None
            }
        }
    }

    /// `refreshGitHubToken(refreshToken, log, proxyOptions = null)` — port 1:1.
    /// Form body mengikuti `URLSearchParams` asal (urlencoded).
    pub async fn refresh_github_token(&self, refresh_token: &str) -> Option<JsonValue> {
        let Some(url) = github_oauth_token_url() else {
            tracing::error!(target: "TOKEN", "GitHub refresh error: oauth tokenUrl unavailable in registry");
            return None;
        };
        let client_id = oauth_field("clientId").unwrap_or("");
        let mut params: Vec<(String, String)> = vec![
            ("grant_type".to_string(), "refresh_token".to_string()),
            ("refresh_token".to_string(), refresh_token.to_string()),
            ("client_id".to_string(), client_id.to_string()),
        ];
        if let Some(secret) = oauth_field("clientSecret") {
            if !secret.is_empty() {
                params.push(("client_secret".to_string(), secret.to_string()));
            }
        }
        let body = form_urlencode(&params);
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/x-www-form-urlencoded");
        headers.set("Accept", "application/json");
        let options = crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions {
            method: Some("POST".to_string()),
            headers,
            body: Some(body.into_bytes()),
            ..Default::default()
        };
        match crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(url, &options, None).await {
            Ok(response) => {
                if !response.status().is_success() {
                    return None;
                }
                let tokens: JsonValue = match response.json().await {
                    Ok(v) => v,
                    Err(e) => {
                        tracing::error!(target: "TOKEN", "GitHub refresh error: {e}");
                        return None;
                    }
                };
                tracing::info!(target: "TOKEN", "GitHub token refreshed");
                let new_refresh = tokens
                    .get("refresh_token")
                    .filter(|v| js_truthy(Some(v)))
                    .cloned()
                    .unwrap_or_else(|| JsonValue::String(refresh_token.to_string()));
                Some(json!({
                    "accessToken": tokens.get("access_token").cloned().unwrap_or(JsonValue::Null),
                    "refreshToken": new_refresh,
                    "expiresIn": tokens.get("expires_in").cloned().unwrap_or(JsonValue::Null),
                }))
            }
            Err(e) => {
                tracing::error!(target: "TOKEN", "GitHub refresh error: {e}");
                None
            }
        }
    }

    /// `refreshCredentials(credentials, log, proxyOptions = null)` — port 1:1.
    pub async fn refresh_credentials(&self, credentials: &JsonValue) -> Option<JsonValue> {
        let access_token = credential_str(credentials, "accessToken").unwrap_or("");
        let mut copilot_result = self.refresh_copilot_token(access_token).await;

        if copilot_result.is_none() {
            if let Some(refresh_token) = credential_str(credentials, "refreshToken") {
                let refresh_token = refresh_token.to_string();
                if let Some(github_tokens) = self.refresh_github_token(&refresh_token).await {
                    let github_access = github_tokens
                        .get("accessToken")
                        .and_then(JsonValue::as_str)
                        .unwrap_or("")
                        .to_string();
                    if !github_access.is_empty() {
                        copilot_result = self.refresh_copilot_token(&github_access).await;
                        if let Some(copilot) = &copilot_result {
                            let mut merged = github_tokens.clone();
                            if let Some(obj) = merged.as_object_mut() {
                                obj.insert(
                                    "copilotToken".to_string(),
                                    copilot.get("token").cloned().unwrap_or(JsonValue::Null),
                                );
                                obj.insert(
                                    "copilotTokenExpiresAt".to_string(),
                                    copilot
                                        .get("expiresAt")
                                        .cloned()
                                        .unwrap_or(JsonValue::Null),
                                );
                            }
                            return Some(merged);
                        }
                        return Some(github_tokens);
                    }
                }
            }
        }

        if let Some(copilot) = &copilot_result {
            let mut merged = Map::new();
            merged.insert(
                "accessToken".to_string(),
                credentials
                    .get("accessToken")
                    .cloned()
                    .unwrap_or(JsonValue::Null),
            );
            merged.insert(
                "refreshToken".to_string(),
                credentials
                    .get("refreshToken")
                    .cloned()
                    .unwrap_or(JsonValue::Null),
            );
            merged.insert(
                "copilotToken".to_string(),
                copilot.get("token").cloned().unwrap_or(JsonValue::Null),
            );
            merged.insert(
                "copilotTokenExpiresAt".to_string(),
                copilot.get("expiresAt").cloned().unwrap_or(JsonValue::Null),
            );
            return Some(JsonValue::Object(merged));
        }

        None
    }

    /// `needsRefresh(credentials)` — port 1:1.
    pub fn needs_refresh(&self, credentials: &JsonValue) -> bool {
        // Always refresh if no copilotToken
        if credential_str(credentials, "copilotToken").is_none() {
            return true;
        }

        if let Some(expires) = credentials.get("copilotTokenExpiresAt") {
            // Handle both Unix timestamp (seconds) and ISO string
            let mut expires_at_ms: Option<i64> = None;
            if let Some(n) = expires.as_i64() {
                expires_at_ms = Some(if n < 1_000_000_000_000 {
                    n * 1000 // Convert seconds to ms
                } else {
                    n
                });
            } else if let Some(f) = expires.as_f64() {
                let n = f as i64;
                expires_at_ms = Some(if f < 1e12 { n * 1000 } else { n });
            } else if let Some(s) = expires.as_str() {
                expires_at_ms = parse_iso_ms(s);
            }
            if let Some(ms) = expires_at_ms {
                if ms - (now_ms() as i64) < 5 * 60 * 1000 {
                    return true;
                }
            }
        }
        self.base.needs_refresh(credentials)
    }
}

impl Default for GithubExecutor {
    fn default() -> Self {
        GithubExecutor::new()
    }
}

/// `new Date(s).getTime()` asal untuk string ISO; `None` bila tak ter-parse
/// (NaN di JS: perbandingan NaN membuat cabang refresh false, sama target).
fn parse_iso_ms(s: &str) -> Option<i64> {
    // RFC3339/ISO subset yang dipakai Copilot `expires_at` (mis.
    // "2026-01-01T00:00:00Z"); chrono sudah ada di Cargo.toml.
    let dt = chrono::DateTime::parse_from_rfc3339(s).ok()?;
    Some(dt.timestamp_millis())
}

/// `URLSearchParams` asal (application/x-www-form-urlencoded).
fn form_urlencode(params: &[(String, String)]) -> String {
    fn encode_component(s: &str) -> String {
        let mut out = String::new();
        for b in s.bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => {
                    out.push(b as char)
                }
                b' ' => out.push('+'),
                _ => out.push_str(&format!("%{b:02X}")),
            }
        }
        out
    }
    params
        .iter()
        .map(|(k, v)| format!("{}={}", encode_component(k), encode_component(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Decode pending bytes seperti `TextDecoder.decode(chunk, {stream:true})`:
/// tahan tail UTF-8 tak lengkap kecuali `final_` (lossy U+FFFD).
fn decode_pending(pending: &mut Vec<u8>, final_: bool) -> String {
    let mut end = pending.len();
    if !final_ {
        let mut i = pending.len();
        while i > 0 && (pending[i - 1] & 0xC0) == 0x80 {
            i -= 1;
        }
        if i > 0 {
            let lead = pending[i - 1];
            let need = if lead < 0x80 {
                1
            } else if lead >= 0xF0 {
                4
            } else if lead >= 0xE0 {
                3
            } else if lead >= 0xC0 {
                2
            } else {
                1
            };
            let have = pending.len() - (i - 1);
            if have < need && lead >= 0xC0 {
                end = i - 1;
            }
        }
    }
    let text = String::from_utf8_lossy(&pending[..end]).into_owned();
    pending.drain(..end);
    text
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for GithubExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        // `req.stream` dari chatCore sudah true pada jalur streaming; paksa
        // stream=true agar header Accept/body konsisten dengan asal.
        self.execute_common(&req.model, &req.body, true, &req.credentials, Some(req.abort.clone()))
            .await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, false, &req.credentials, Some(req.abort.clone()))
            .await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/github.js"
}
