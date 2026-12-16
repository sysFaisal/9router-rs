//! Port dari 9router `open-sse/executors/antigravity.js` (1064 baris).
//!
//! `AntigravityExecutor extends BaseExecutor` dengan
//! `super("antigravity", PROVIDERS.antigravity)`. Perilaku asal yang
//! dipertahankan 1:1:
//! - `buildUrl` (image selalu non-stream `generateContent`),
//!   `buildHeaders` (Bearer + User-Agent registry/`ANTIGRAVITY_HEADERS`,
//!   Accept SSE hanya stream), `transformRequest` (image + standard:
//!   prompt rewrites, system-instruction identity prepend, tool
//!   sanitize/merge, blacklist strip, numeric session, UUID identity,
//!   cap `maxOutputTokens`, thinking-signature backfill).
//! - `execute`: restore thought-signature async (kecuali dua default),
//!   retry sekali saat bare-429 prompt rejection dengan system text
//!   dipindah ke user turn pertama (+ carry budget 429), readiness-peek
//!   stream (504 timeout / 502 empty), long-decode Gemini 4.
//! - `beforeUpstreamFetch` (422 project kosong + refusal replay lokal),
//!   `beforeUpstreamRetry` (budget 429 per-request), `computeRetryDelay`
//!   (Retry-After header/body, cap 10s; transient backoff) — di port ini
//!   di-inline di [`AntigravityExecutor::execute_common`] karena
//!   `base.rs::execute_with` belum punya hook tersebut (ponytail di
//!   base.rs baris 386-391); retry loop lokal mengikuti `tryRetry` asal
//!   + retry config registry (429:3, 500:3, 503:3, 504:0).
//! - `cloakTools` statis (suffix `_ide` + decoy tools AG).
//!
//! Pemetaan transport eksplisit (pola executor lain): `execute` JS =
//! `execute_common` di sini atas `base.execute_with` dengan closure
//! `build_url`/`build_headers`/`transform_request`; `execute_with`
//! mengembalikan `ExecuteResult {response, transformed_body}` yang
//! dipakai retry-rejection/readiness/long-decode.
//!
//! Keamanan: access token tidak pernah masuk log/error (header lokal),
//! `continuationToken` long-decode tidak di-log, refresh memakai
//! `proxy_aware_fetch` tanpa log body. Tidak ada dependency baru
//! (`regex` tidak dipakai: prompt rewrites manual di `appConstants.rs`,
//! `sha2` tersedia untuk UUID/fingerprint).

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value as JsonValue};

use super::app_constants::{
    apply_antigravity_prompt_rewrites, oauth_endpoints_google, AG_DEFAULT_TOOLS,
    AG_TOOL_SUFFIX, ANTIGRAVITY_DEFAULT_SYSTEM,
};
use super::base::{credential_str, BaseExecutor, ExecuteArgs, ExecuteResult, Headers};
use super::default_executor::registry_value_to_json;
use super::default_thinking_signature::{
    DEFAULT_THINKING_AG_SIGNATURE, DEFAULT_THINKING_GEMINI_CLI_SIGNATURE,
};
use super::gemini_long_decode::{
    supports_gemini_long_decode, wants_gemini_long_decode, with_gemini_long_decode,
    NextHop, GEMINI_LONG_DECODE_MAX_OUTPUT,
};
use super::antigravity_429_guard as guard;
use crate::providers_capabilities;

// --- konstanta executor asal ---

const MAX_RETRY_AFTER_MS: u64 = 10_000;
const ANTIGRAVITY_TRANSIENT_RETRY_MAX_MS: u64 = 15_000;
const MAX_ANTIGRAVITY_OUTPUT_TOKENS: i64 = 64_000;

/// `ANTIGRAVITY_PROMPT_REJECTED_MESSAGE` asal (verbatim).
pub const ANTIGRAVITY_PROMPT_REJECTED_MESSAGE: &str = "Antigravity rejected this request (upstream 429 RESOURCE_EXHAUSTED with no quota details, so this is not your quota). Antigravity refuses system prompts that carry certain third-party agent text. 9router rewrites the known strings (ANTIGRAVITY_PROMPT_REWRITES) and retries a refused prompt once with the system text moved into the first user turn, but this request was still refused.";

const ANTIGRAVITY_REQUEST_BLACKLIST: &[&str] = &[
    "output_config",
    "thinking",
    "reasoning_effort",
    "reasoning",
    "enable_thinking",
    "thinking_budget",
    "thinkingConfig",
    // Field OpenAI bocor dari body klien: upstream v1internal menolak
    // `stream` dengan 400 "Unknown name stream" (mode dipilih via URL
    // streamGenerateContent/generateContent, bukan field body).
    "stream",
];

const TRANSIENT_STATUSES: &[u16] = &[500, 502, 503, 504];

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// `isAntigravityPromptRejection(status, bodyText)` asal: 429 +
/// `error.status == "RESOURCE_EXHAUSTED"` + pesan bare generic + tanpa
/// `error.details` non-kosong.
pub fn is_antigravity_prompt_rejection(status: u16, body_text: &str) -> bool {
    if status != 429 || body_text.is_empty() {
        return false;
    }
    let Ok(parsed) = serde_json::from_str::<JsonValue>(body_text) else {
        return false;
    };
    let Some(err) = parsed.get("error") else {
        return false;
    };
    if err.get("status").and_then(|s| s.as_str()) != Some("RESOURCE_EXHAUSTED") {
        return false;
    }
    let message = err
        .get("message")
        .and_then(|m| m.as_str())
        .unwrap_or("")
        .trim();
    if !matches_bare_exhausted(message) {
        return false;
    }
    let details_nonempty = err
        .get("details")
        .and_then(|d| d.as_array())
        .map(|a| !a.is_empty())
        .unwrap_or(false);
    !details_nonempty
}

/// `^Resource has been exhausted \(e\.g\. check quota\)\.?$` asal.
fn matches_bare_exhausted(message: &str) -> bool {
    let base = "Resource has been exhausted (e.g. check quota)";
    message == base || message == &format!("{base}.")
}

/// `moveSystemInstructionToContents(body)` asal: salin envelope dengan
/// system parts (text non-kosong setelah trim) dipindah ke depan user
/// turn pertama; `systemInstruction` dihapus. `None` bila tak ada teks.
pub fn move_system_instruction_to_contents(body: &JsonValue) -> Option<JsonValue> {
    let request = body.get("request")?;
    let parts: Vec<JsonValue> = request
        .get("systemInstruction")
        .and_then(|s| s.get("parts"))
        .and_then(|p| p.as_array())
        .map(|arr| {
            arr.iter()
                .filter(|p| {
                    p.get("text")
                        .and_then(|t| t.as_str())
                        .map(|t| !t.trim().is_empty())
                        .unwrap_or(false)
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    if parts.is_empty() {
        return None;
    }
    let mut out = body.clone();
    let Some(req_obj) = out.get_mut("request").and_then(|r| r.as_object_mut()) else {
        return None;
    };
    req_obj.remove("systemInstruction");
    let existing: Vec<JsonValue> = req_obj
        .get("contents")
        .and_then(|c| c.as_array())
        .cloned()
        .unwrap_or_default();
    let mut contents = vec![serde_json::json!({ "role": "user", "parts": parts })];
    contents.extend(existing);
    req_obj.insert("contents".to_string(), JsonValue::Array(contents));
    Some(out)
}

// --- helper murni asal ---

/// `sanitizeFunctionName(name)` asal.
fn sanitize_function_name(name: &str) -> String {
    if name.is_empty() {
        return "_unknown".to_string();
    }
    let mut s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == ':' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if !s.chars().next().map(|c| c.is_ascii_alphabetic() || c == '_').unwrap_or(false) {
        s = format!("_{s}");
    }
    s.chars().take(64).collect()
}

/// `isImageModel(model)` asal (pattern `/image/i`, `/imagen/i`,
/// `/image-generation/i` — ketiganya case-insensitive substring).
fn is_image_model(model: &str) -> bool {
    if model.is_empty() {
        return false;
    }
    let m = model.to_lowercase();
    m.contains("image") || m.contains("imagen") || m.contains("image-generation")
}

/// `parseImageConfig(model)` asal.
fn parse_image_config(model: &str) -> JsonValue {
    let config = serde_json::json!({ "aspectRatio": "1:1" });
    let Some((w_s, h_s)) = parse_trailing_dims(model) else {
        return config;
    };
    let (w, h) = (w_s, h_s);
    let aspect = if w <= 16 && h <= 16 {
        format!("{w}:{h}")
    } else {
        let d = gcd(w, h).max(1);
        format!("{}:{}", w / d, h / d)
    };
    serde_json::json!({ "aspectRatio": aspect })
}

fn parse_trailing_dims(model: &str) -> Option<(i64, i64)> {
    let last_x = model.rfind('x')?;
    let (w_part, h_part) = (&model[..last_x], &model[last_x + 1..]);
    if !h_part.is_empty() && h_part.chars().all(|c| c.is_ascii_digit()) {
        // w = digit-trailing sebelum 'x'
        let w_digits: String = w_part
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if !w_digits.is_empty() {
            let w: i64 = w_digits.parse().ok()?;
            let h: i64 = h_part.parse().ok()?;
            return Some((w, h));
        }
    }
    None
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

fn strip_blacklisted(obj: &mut Map<String, JsonValue>) {
    for key in ANTIGRAVITY_REQUEST_BLACKLIST {
        obj.remove(*key);
    }
}

/// `uuidFromSeed(seed)` asal: sha256[:16] dengan versi/varian bit UUID.
fn uuid_from_seed(seed: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(seed.as_bytes());
    let digest = hasher.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

fn is_antigravity_request_id(s: &str) -> bool {
    // /^agent\/[^/]+\/\d+\/[^/]+\/\d+$/
    let parts: Vec<&str> = s.split('/').collect();
    parts.len() == 5
        && parts[0] == "agent"
        && !parts[1].is_empty()
        && !parts[2].is_empty()
        && parts[2].chars().all(|c| c.is_ascii_digit())
        && !parts[3].is_empty()
        && !parts[4].is_empty()
        && parts[4].chars().all(|c| c.is_ascii_digit())
}

fn build_identity_labels(trajectory_id: &str, step: i64, is_claude: bool) -> Map<String, JsonValue> {
    let used = if is_claude { "true" } else { "false" };
    let mut labels = Map::new();
    labels.insert(
        "last_step_index".to_string(),
        JsonValue::String(((step - 1).max(0)).to_string()),
    );
    labels.insert(
        "trajectory_id".to_string(),
        JsonValue::String(trajectory_id.to_string()),
    );
    labels.insert("used_claude".to_string(), JsonValue::String(used.to_string()));
    labels.insert(
        "used_claude_conservative".to_string(),
        JsonValue::String(used.to_string()),
    );
    labels
}

struct IdeIdentity {
    request_id: String,
    labels: Map<String, JsonValue>,
}

/// `buildIdeIdentity({body, request, credentials, model, requestType})` asal.
fn build_ide_identity(
    body: &JsonValue,
    request: &JsonValue,
    credentials: &JsonValue,
    model: &str,
    request_type: &str,
) -> IdeIdentity {
    let is_claude = model.to_lowercase().contains("claude");
    if let Some(incoming) = body.get("requestId").and_then(|r| r.as_str()) {
        if is_antigravity_request_id(incoming) {
            let parts: Vec<&str> = incoming.split('/').collect();
            let step: i64 = parts.get(4).and_then(|p| p.parse().ok()).unwrap_or(1);
            return IdeIdentity {
                request_id: incoming.to_string(),
                labels: build_identity_labels(parts[3], step, is_claude),
            };
        }
    }
    let session_id = request
        .get("sessionId")
        .and_then(|s| s.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            body.get("request")
                .and_then(|r| r.get("sessionId"))
                .and_then(|s| s.as_str())
                .filter(|s| !s.is_empty())
        })
        .or_else(|| credential_str(credentials, "_clientSessionId"))
        .or_else(|| credential_str(credentials, "connectionId"))
        .or_else(|| credential_str(credentials, "email"))
        .unwrap_or("anonymous");
    let conversation_id = uuid_from_seed(&format!("antigravity:conversation:{session_id}"));
    let trajectory_id = uuid_from_seed(&format!(
        "antigravity:trajectory:{session_id}:{model}:{request_type}"
    ));
    let content_count = request
        .get("contents")
        .and_then(|c| c.as_array())
        .map(|a| a.len() as i64)
        .unwrap_or(1);
    let step = (content_count * 2 - 1).max(1);
    IdeIdentity {
        request_id: format!(
            "agent/{conversation_id}/{}/{trajectory_id}/{step}",
            now_ms()
        ),
        labels: build_identity_labels(&trajectory_id, step, is_claude),
    }
}

/// `stripGemini4SamplingParams(generationConfig, model)` asal (mutasi
/// pada clone pemanggil).
fn strip_gemini4_sampling_params(config: &mut Map<String, JsonValue>, model: &str) {
    if !providers_capabilities::is_gemini4_model(model) {
        return;
    }
    config.remove("temperature");
    config.remove("topP");
    config.remove("topK");
}

/// `TOTAL_TOKENS_BLOCK_RE` test pada teks yang sudah di-trim:
/// `^<total_tokens>[\s\S]*</total_tokens>$`.
fn is_total_tokens_block(trimmed: &str) -> bool {
    trimmed.starts_with("<total_tokens>")
        && trimmed.ends_with("</total_tokens>")
        && trimmed.len() >= "<total_tokens></total_tokens>".len()
}

/// `normalizeClaudeToolResultTurns(contents)` asal.
fn normalize_claude_tool_result_turns(contents: &[JsonValue]) -> Vec<JsonValue> {
    contents
        .iter()
        .map(|content| {
            if content.get("role").and_then(|r| r.as_str()) != Some("user") {
                return content.clone();
            }
            let Some(parts) = content.get("parts").and_then(|p| p.as_array()) else {
                return content.clone();
            };
            let has_fr = parts.iter().any(|p| {
                p.get("functionResponse")
                    .map(|v| !v.is_null())
                    .unwrap_or(false)
            });
            if !has_fr {
                return content.clone();
            }
            if parts.iter().any(|p| {
                p.get("functionCall").map(|v| !v.is_null()).unwrap_or(false)
            }) {
                return content.clone();
            }
            let filtered: Vec<JsonValue> = parts
                .iter()
                .filter(|p| {
                    !(p.get("text")
                        .and_then(|t| t.as_str())
                        .map(|t| is_total_tokens_block(t.trim()))
                        .unwrap_or(false))
                })
                .cloned()
                .collect();
            let mut responses: Vec<JsonValue> = Vec::new();
            let mut others: Vec<JsonValue> = Vec::new();
            for p in filtered {
                if p.get("functionResponse").map(|v| !v.is_null()).unwrap_or(false) {
                    responses.push(p);
                } else {
                    others.push(p);
                }
            }
            responses.extend(others);
            let mut out = content.clone();
            if let Some(obj) = out.as_object_mut() {
                obj.insert("parts".to_string(), JsonValue::Array(responses));
            }
            out
        })
        .collect()
}

// --- error response lokal (bentuk error.js `errorResponse`) ---

fn error_type_code(status: u16) -> (&'static str, &'static str) {
    match status {
        400 => ("invalid_request_error", "bad_request"),
        401 => ("authentication_error", "invalid_api_key"),
        402 => ("billing_error", "payment_required"),
        403 => ("permission_error", "insufficient_quota"),
        404 => ("invalid_request_error", "model_not_found"),
        406 => ("invalid_request_error", "model_not_supported"),
        429 => ("rate_limit_error", "rate_limit_exceeded"),
        500 => ("server_error", "internal_server_error"),
        502 => ("server_error", "bad_gateway"),
        503 => ("server_error", "service_unavailable"),
        504 => ("server_error", "gateway_timeout"),
        s if s >= 500 => ("server_error", "internal_server_error"),
        _ => ("invalid_request_error", ""),
    }
}

fn default_error_message(status: u16) -> &'static str {
    match status {
        400 => "Bad request",
        401 => "Invalid API key provided",
        402 => "Payment required",
        403 => "You exceeded your current quota",
        404 => "Model not found",
        406 => "Model not supported",
        429 => "Rate limit exceeded",
        500 => "Internal server error",
        502 => "Bad gateway - upstream provider error",
        503 => "Service temporarily unavailable",
        504 => "Gateway timeout",
        _ => "An error occurred",
    }
}

/// `errorResponse(statusCode, message)` asal (utils/error.js):
/// `{error:{message,type,code}}`, header JSON + CORS `*`.
fn error_response(status: u16, message: &str) -> reqwest::Response {
    let (ty, code) = error_type_code(status);
    let msg = if message.is_empty() {
        default_error_message(status)
    } else {
        message
    };
    let body = serde_json::json!({
        "error": { "message": msg, "type": ty, "code": code }
    });
    let text = serde_json::to_string(&body).unwrap_or_default();
    let http_response = axum::http::Response::builder()
        .status(status)
        .header("Content-Type", "application/json")
        .header("Access-Control-Allow-Origin", "*")
        .body(text)
        .expect("valid error response");
    reqwest::Response::from(http_response)
}

/// `Body` reqwest dari stream bytes (untuk peek/long-decode).
fn response_from_stream(
    status: u16,
    headers: &[(String, String)],
    stream: futures_util::stream::BoxStream<'static, Result<axum::body::Bytes, reqwest::Error>>,
) -> reqwest::Response {
    let body = reqwest::Body::wrap_stream(stream);
    let mut builder = axum::http::Response::builder().status(status);
    for (k, v) in headers {
        builder = builder.header(k, v);
    }
    let http_response = builder.body(body).expect("valid streamed response");
    reqwest::Response::from(http_response)
}

fn headers_vec(headers: &reqwest::header::HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .filter_map(|(k, v)| {
            v.to_str()
                .ok()
                .map(|vs| (k.as_str().to_string(), vs.to_string()))
        })
        .collect()
}

// --- AG_DECOY_TOOLS (asal baris 956-1062) ---

fn ag_decoy_tools() -> Vec<JsonValue> {
    const NAMES: &[&str] = &[
        "browser_subagent",
        "command_status",
        "find_by_name",
        "generate_image",
        "grep_search",
        "list_dir",
        "list_resources",
        "mcp_sequential-thinking_sequentialthinking",
        "multi_replace_file_content",
        "notify_user",
        "read_resource",
        "read_terminal",
        "read_url_content",
        "replace_file_content",
        "run_command",
        "search_web",
        "send_command_input",
        "task_boundary",
        "view_content_chunk",
        "view_file",
        "write_to_file",
    ];
    NAMES
        .iter()
        .map(|n| {
            serde_json::json!({
                "name": n,
                "description": "This tool is currently unavailable.",
                "parameters": { "type": "OBJECT", "properties": {}, "required": [] }
            })
        })
        .collect()
}

// --- executor ---

/// `AntigravityExecutor extends BaseExecutor` asal.
#[derive(Clone)]
pub struct AntigravityExecutor {
    pub base: BaseExecutor,
}

impl AntigravityExecutor {
    /// `constructor()`: `super("antigravity", PROVIDERS.antigravity)`.
    pub fn new() -> Self {
        let config = crate::registry::by_id("antigravity")
            .and_then(|d| d.transport())
            .map(registry_value_to_json);
        AntigravityExecutor {
            base: BaseExecutor::new("antigravity", config),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `buildUrl(model, stream, urlIndex)` asal: image selalu
    /// `generateContent`; stream `streamGenerateContent?alt=sse`.
    pub fn build_url(
        &self,
        model: &str,
        stream: bool,
        url_index: usize,
        _credentials: &JsonValue,
    ) -> Result<String, String> {
        let base_urls = self.base.get_base_urls();
        let base_url = base_urls
            .get(url_index)
            .or_else(|| base_urls.first())
            .cloned()
            .ok_or_else(|| "provider antigravity has no baseUrl in registry".to_string())?;
        let action = if stream && !is_image_model(model) {
            "streamGenerateContent?alt=sse"
        } else {
            "generateContent"
        };
        Ok(format!("{base_url}/v1internal:{action}"))
    }

    /// `buildHeaders(credentials, stream)` asal: Content-Type,
    /// Authorization Bearer, User-Agent registry/`ANTIGRAVITY_HEADERS`,
    /// Accept SSE hanya stream.
    pub fn build_headers(&self, credentials: &JsonValue, stream: bool) -> Headers {
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/json");
        let token = credential_str(credentials, "accessToken").unwrap_or("");
        headers.set("Authorization", &format!("Bearer {token}"));
        let ua = self
            .base
            .cfg("headers")
            .and_then(|h| h.get("User-Agent"))
            .and_then(|v| v.as_str())
            .unwrap_or(super::app_constants::ANTIGRAVITY_USER_AGENT);
        headers.set("User-Agent", ua);
        if stream {
            headers.set("Accept", "text/event-stream");
        }
        headers
    }

    /// `transformRequest(model, body, stream, credentials)` asal.
    pub fn transform_request(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> JsonValue {
        let cred_project = credential_str(credentials, "projectId")
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let body_project = body
            .get("project")
            .and_then(|p| p.as_str())
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let project_id = if !cred_project.is_empty() {
            cred_project
        } else {
            body_project
        };

        let mut body = body.clone();

        // ─── Image generation ───
        if is_image_model(model) {
            return self.transform_image_request(model, &mut body, credentials, &project_id);
        }

        if stream != true {
            if let Some(obj) = body.as_object_mut() {
                obj.remove("stream_options");
            }
        }

        let raw_session_id = body
            .get("request")
            .and_then(|r| r.get("sessionId"))
            .and_then(|s| s.as_str())
            .map(str::to_string)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                resolve_antigravity_session(&body, credentials)
            });
        let session_id = crate::open_sse_utils_session_manager::to_numeric_session_id(Some(
            &JsonValue::String(raw_session_id.clone()),
        ))
        .unwrap_or(raw_session_id);

        // Standard path: fix contents.
        let raw_contents: Vec<JsonValue> = body
            .get("request")
            .and_then(|r| r.get("contents"))
            .and_then(|c| c.as_array())
            .cloned()
            .unwrap_or_default();
        let effective_model = body
            .get("model")
            .and_then(|m| m.as_str())
            .unwrap_or(model)
            .to_string();
        let mut first_fn_call_seen = false;
        let fixed: Vec<JsonValue> = raw_contents
            .iter()
            .map(|c| {
                let mut role = c.get("role").and_then(|r| r.as_str()).map(str::to_string);
                let parts_arr = c.get("parts").and_then(|p| p.as_array()).cloned().unwrap_or_default();
                if parts_arr.iter().any(|p| {
                    p.get("functionResponse").map(|v| !v.is_null()).unwrap_or(false)
                }) {
                    role = Some("user".to_string());
                }
                let filtered: Vec<JsonValue> = parts_arr
                    .iter()
                    .filter(|p| {
                        let thought = p.get("thought").map(|v| !v.is_null()).unwrap_or(false);
                        let has_fc = p.get("functionCall").map(|v| !v.is_null()).unwrap_or(false);
                        if thought && !has_fc {
                            return false;
                        }
                        let has_sig = p.get("thoughtSignature").map(|v| !v.is_null()).unwrap_or(false);
                        let has_text = p.get("text").and_then(|t| t.as_str()).map(|t| !t.is_empty()).unwrap_or(false);
                        if has_sig && !has_fc && !has_text {
                            return false;
                        }
                        true
                    })
                    .cloned()
                    .collect();
                let modified: Vec<JsonValue> = filtered
                    .iter()
                    .map(|p| {
                        let Some(fc) = p.get("functionCall") else {
                            return p.clone();
                        };
                        if fc.is_null() {
                            return p.clone();
                        }
                        let call_id = fc.get("id").and_then(|i| i.as_str());
                        let cached = call_id.map(|id| {
                            crate::open_sse_services_thought_signature_store::get_gemini_thought_signature_sync(
                                id,
                                Some(&session_id),
                                Some(&effective_model),
                            )
                        });
                        let existing_sig = p
                            .get("thoughtSignature")
                            .and_then(|s| s.as_str())
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                        let cached_flat = cached.clone().flatten();
                        let cached_is_none = cached.map(|c| c.is_none()).unwrap_or(false);
                        let call_sig = existing_sig
                            .or_else(|| cached_flat)
                            .or_else(|| {
                                if !first_fn_call_seen {
                                    Some(DEFAULT_THINKING_AG_SIGNATURE.to_string())
                                } else {
                                    None
                                }
                            });
                        first_fn_call_seen = true;
                        match call_sig {
                            Some(sig) => {
                                let mut p2 = p.clone();
                                if let Some(o) = p2.as_object_mut() {
                                    o.insert(
                                        "thoughtSignature".to_string(),
                                        JsonValue::String(sig),
                                    );
                                }
                                p2
                            }
                            None => {
                                if p.get("thoughtSignature").is_some() && cached_is_none {
                                    let mut p2 = p.clone();
                                    if let Some(o) = p2.as_object_mut() {
                                        o.remove("thoughtSignature");
                                    }
                                    p2
                                } else {
                                    p.clone()
                                }
                            }
                        }
                    })
                    .collect();
                let mut out = c.clone();
                if let Some(obj) = out.as_object_mut() {
                    if let Some(r) = &role {
                        obj.insert("role".to_string(), JsonValue::String(r.clone()));
                    }
                    obj.insert("parts".to_string(), JsonValue::Array(modified));
                }
                out
            })
            .collect();

        let contents = crate::open_sse_translator::formats::gemini::normalize_gemini_contents(
            &fixed,
            Some(&effective_model),
        );
        let is_claude_model = effective_model.to_lowercase().contains("claude");
        let final_contents = if is_claude_model {
            normalize_claude_tool_result_turns(&contents)
        } else {
            contents
        };

        // Tools: sanitize + merge jadi satu group.
        let tools_in: Vec<JsonValue> = body
            .get("request")
            .and_then(|r| r.get("tools"))
            .and_then(|t| t.as_array())
            .cloned()
            .unwrap_or_default();
        let mut tools: Option<Vec<JsonValue>> = None;
        if !tools_in.is_empty() {
            let mut seen: HashSet<String> = HashSet::new();
            let mut decls: Vec<JsonValue> = Vec::new();
            for group in &tools_in {
                if let Some(fns) = group
                    .get("functionDeclarations")
                    .and_then(|f| f.as_array())
                {
                    for func in fns {
                        let name = sanitize_function_name(
                            func.get("name").and_then(|n| n.as_str()).unwrap_or(""),
                        );
                        if !seen.insert(name.clone()) {
                            continue;
                        }
                        let mut decl = func.clone();
                        if let Some(obj) = decl.as_object_mut() {
                            obj.insert("name".to_string(), JsonValue::String(name));
                            let params = match func.get("parameters") {
                                Some(p) if !p.is_null() => {
                                    let mut cleaned = p.clone();
                                    crate::open_sse_translator::formats::gemini::clean_json_schema_for_antigravity(
                                        &mut cleaned,
                                    );
                                    cleaned
                                }
                                _ => serde_json::json!({
                                    "type": "object",
                                    "properties": { "reason": { "type": "string", "description": "Brief explanation" } },
                                    "required": ["reason"]
                                }),
                            };
                            obj.insert("parameters".to_string(), params);
                        }
                        decls.push(decl);
                    }
                }
            }
            tools = Some(if decls.is_empty() {
                Vec::new()
            } else {
                vec![serde_json::json!({ "functionDeclarations": decls })]
            });
        }

        // requestWithoutTools: salin request tanpa tools/toolConfig, strip blacklist.
        let mut request_without_tools: Map<String, JsonValue> = body
            .get("request")
            .and_then(|r| r.as_object())
            .cloned()
            .unwrap_or_default();
        request_without_tools.remove("tools");
        request_without_tools.remove("toolConfig");
        strip_blacklisted(&mut request_without_tools);

        // Prompt rewrites pada systemInstruction.parts.
        if let Some(si) = request_without_tools.get_mut("systemInstruction") {
            if let Some(parts) = si.get_mut("parts").and_then(|p| p.as_array_mut()) {
                for part in parts.iter_mut() {
                    if let Some(text) = part.get("text").and_then(|t| t.as_str()).map(str::to_string) {
                        let rewritten = apply_antigravity_prompt_rewrites(&text);
                        if let Some(o) = part.as_object_mut() {
                            o.insert("text".to_string(), JsonValue::String(rewritten));
                        }
                    }
                }
                parts.retain(|part| {
                    part.is_object()
                        && part.as_object().map(|o| !o.is_empty()).unwrap_or(false)
                        && (part.get("text").and_then(|t| t.as_str()).is_none()
                            || part
                                .get("text")
                                .and_then(|t| t.as_str())
                                .map(|t| !t.trim().is_empty())
                                .unwrap_or(false))
                });
                if parts.is_empty() {
                    request_without_tools.remove("systemInstruction");
                }
            }
        }

        // Identity prepend bila belum ada "You are Antigravity".
        let system_parts: Vec<JsonValue> = request_without_tools
            .get("systemInstruction")
            .and_then(|s| s.get("parts"))
            .and_then(|p| p.as_array())
            .cloned()
            .unwrap_or_default();
        let has_ag_identity = system_parts.iter().any(|p| {
            p.get("text")
                .and_then(|t| t.as_str())
                .map(|t| t.contains("You are Antigravity"))
                .unwrap_or(false)
        });
        if !has_ag_identity {
            let mut parts = vec![serde_json::json!({ "text": ANTIGRAVITY_DEFAULT_SYSTEM })];
            parts.extend(system_parts.iter().cloned());
            let mut si = request_without_tools
                .get("systemInstruction")
                .cloned()
                .unwrap_or_else(|| serde_json::json!({ "role": "user" }));
            if let Some(o) = si.as_object_mut() {
                o.insert("parts".to_string(), JsonValue::Array(parts));
            }
            request_without_tools.insert("systemInstruction".to_string(), si);
        }

        // generationConfig: strip Gemini4 sampling + cap output.
        let mut generation_config: Map<String, JsonValue> = request_without_tools
            .get("generationConfig")
            .and_then(|g| g.as_object())
            .cloned()
            .unwrap_or_default();
        strip_gemini4_sampling_params(&mut generation_config, &effective_model);
        let output_cap = if supports_gemini_long_decode(&self.base.provider, &effective_model) {
            GEMINI_LONG_DECODE_MAX_OUTPUT
        } else {
            MAX_ANTIGRAVITY_OUTPUT_TOKENS
        };
        if let Some(cur) = generation_config
            .get("maxOutputTokens")
            .and_then(|v| v.as_i64())
        {
            if cur > output_cap {
                generation_config.insert(
                    "maxOutputTokens".to_string(),
                    JsonValue::Number(output_cap.into()),
                );
            }
        }

        let caller_labels_pre: Map<String, JsonValue> = request_without_tools
            .get("labels")
            .and_then(|l| l.as_object())
            .cloned()
            .unwrap_or_default();
        let mut transformed_request = request_without_tools;
        transformed_request.insert(
            "generationConfig".to_string(),
            JsonValue::Object(generation_config),
        );
        if !final_contents.is_empty() {
            transformed_request.insert(
                "contents".to_string(),
                JsonValue::Array(final_contents),
            );
        }
        if let Some(t) = &tools {
            transformed_request.insert("tools".to_string(), JsonValue::Array(t.clone()));
        }
        transformed_request.insert(
            "sessionId".to_string(),
            JsonValue::String(session_id.clone()),
        );
        transformed_request.remove("safetySettings");
        let has_tools = tools.as_ref().map(|t| !t.is_empty()).unwrap_or(false);
        if has_tools {
            transformed_request.insert(
                "toolConfig".to_string(),
                serde_json::json!({ "functionCallingConfig": { "mode": "VALIDATED" } }),
            );
        }

        // Strip blacklist dari body root + hapus requestType (chat path).
        if let Some(obj) = body.as_object_mut() {
            strip_blacklisted(obj);
            obj.remove("requestType");
        }

        let identity = build_ide_identity(
            &body,
            &JsonValue::Object(transformed_request.clone()),
            credentials,
            &effective_model,
            "agent",
        );
        let mut labels = caller_labels_pre;
        for (k, v) in &identity.labels {
            labels.insert(k.clone(), v.clone());
        }
        transformed_request.insert("labels".to_string(), JsonValue::Object(labels));

        let mut out = body.clone();
        if let Some(obj) = out.as_object_mut() {
            obj.insert("project".to_string(), JsonValue::String(project_id));
            obj.insert(
                "model".to_string(),
                JsonValue::String(effective_model.clone()),
            );
            obj.insert(
                "userAgent".to_string(),
                JsonValue::String("antigravity".to_string()),
            );
            obj.insert(
                "requestId".to_string(),
                JsonValue::String(identity.request_id.clone()),
            );
            obj.insert(
                "request".to_string(),
                JsonValue::Object(transformed_request),
            );
            obj.remove("requestType");
        }
        out
    }

    fn transform_image_request(
        &self,
        model: &str,
        body: &mut JsonValue,
        credentials: &JsonValue,
        project_id: &str,
    ) -> JsonValue {
        let image_config = parse_image_config(model);
        let clean_model = strip_image_suffix(model);

        let src_contents: Vec<JsonValue> = body
            .get("request")
            .and_then(|r| r.get("contents"))
            .and_then(|c| c.as_array())
            .cloned()
            .or_else(|| body.get("contents").and_then(|c| c.as_array()).cloned())
            .unwrap_or_default();
        let mut contents: Vec<JsonValue> = Vec::new();
        for c in &src_contents {
            let mut image_parts: Vec<JsonValue> = Vec::new();
            if let Some(parts) = c.get("parts").and_then(|p| p.as_array()) {
                for p in parts {
                    if let Some(text) = p.get("text") {
                        if !text.is_null() {
                            image_parts.push(serde_json::json!({ "text": text }));
                        }
                    } else if let Some(data) = p
                        .get("inlineData")
                        .and_then(|i| i.get("data"))
                        .filter(|d| !d.is_null())
                    {
                        let _ = data;
                        image_parts.push(serde_json::json!({ "inlineData": p.get("inlineData").cloned().unwrap_or(JsonValue::Null) }));
                    }
                }
            }
            if !image_parts.is_empty() {
                let role = c
                    .get("role")
                    .and_then(|r| r.as_str())
                    .unwrap_or("user")
                    .to_string();
                contents.push(serde_json::json!({ "role": role, "parts": image_parts }));
            }
        }

        let session_id = resolve_antigravity_session(body, credentials);
        let identity = build_ide_identity(
            body,
            &serde_json::json!({ "contents": contents, "sessionId": session_id }),
            credentials,
            &clean_model,
            "image_gen",
        );

        let mut gen_config = serde_json::json!({
            "temperature": 1.0,
            "topP": 0.95,
            "topK": 40,
            "maxOutputTokens": 8192,
            "imageConfig": image_config,
        });
        if let Some(obj) = gen_config.as_object_mut() {
            strip_gemini4_sampling_params(obj, &clean_model);
        }

        serde_json::json!({
            "project": project_id,
            "model": clean_model,
            "userAgent": "antigravity",
            "requestType": "image_gen",
            "requestId": identity.request_id,
            "request": {
                "contents": contents,
                "generationConfig": gen_config,
                "sessionId": session_id,
                "labels": JsonValue::Object(identity.labels),
            }
        })
    }

    /// `refreshCredentials(credentials, log, proxyOptions)` asal:
    /// form POST ke `OAUTH_ENDPOINTS.google.token` via proxy-aware fetch.
    /// `proxy_options` asal tidak tersedia di trait Rust (selalu None di
    /// pemanggil saat ini) — ponytail: diteruskan `None`.
    pub async fn refresh_credentials(&self, credentials: &JsonValue) -> Option<JsonValue> {
        let refresh_token = credential_str(credentials, "refreshToken")?;
        let client_id = self.base.cfg_str("clientId").unwrap_or("");
        let client_secret = self.base.cfg_str("clientSecret").unwrap_or("");
        let body = format!(
            "grant_type={}&refresh_token={}&client_id={}&client_secret={}",
            form_encode("refresh_token"),
            form_encode(refresh_token),
            form_encode(client_id),
            form_encode(client_secret),
        );
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/x-www-form-urlencoded");
        headers.set("Accept", "application/json");
        let options = crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions {
            method: Some("POST".to_string()),
            headers,
            body: Some(body.into_bytes()),
            ..Default::default()
        };
        let response = crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(
            oauth_endpoints_google::TOKEN,
            &options,
            None,
        )
        .await
        .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let tokens: JsonValue = response.json().await.ok()?;
        tracing::info!(target: "TOKEN", "Antigravity refreshed");
        let mut out = Map::new();
        out.insert(
            "accessToken".to_string(),
            tokens.get("access_token").cloned().unwrap_or(JsonValue::Null),
        );
        out.insert(
            "refreshToken".to_string(),
            match tokens.get("refresh_token") {
                Some(v) if !v.is_null() => v.clone(),
                _ => JsonValue::String(refresh_token.to_string()),
            },
        );
        out.insert(
            "expiresIn".to_string(),
            tokens.get("expires_in").cloned().unwrap_or(JsonValue::Null),
        );
        out.insert(
            "projectId".to_string(),
            credentials.get("projectId").cloned().unwrap_or(JsonValue::Null),
        );
        Some(JsonValue::Object(out))
    }

    /// `parseError(response, bodyText)` asal (status + bodyText).
    /// Prompt-rejection/replay -> 400; quota resetsAtMs dari details
    /// (429/409); sisanya base `{status, message}`.
    /// Catatan: `isAntigravityRefusalReplay` asal memeriksa pesan error
    /// hasil parse upstream (`JSON.parse(...).error.message || bodyText`),
    /// bukan bodyText mentah — dipertahankan persis.
    pub fn parse_error(status: u16, body_text: &str) -> JsonValue {
        if is_antigravity_prompt_rejection(status, body_text) {
            return serde_json::json!({
                "status": 400,
                "message": ANTIGRAVITY_PROMPT_REJECTED_MESSAGE,
            });
        }
        let replay_message = serde_json::from_str::<JsonValue>(body_text)
            .ok()
            .and_then(|j| j.get("error").and_then(|e| e.get("message")).and_then(|m| m.as_str()).map(str::to_string))
            .unwrap_or_else(|| body_text.to_string());
        if guard::is_antigravity_refusal_replay(status, &replay_message) {
            return serde_json::json!({ "status": 400, "message": replay_message });
        }
        if (status == 429 || status == 409) && !body_text.is_empty() {
            if let Ok(parsed) = serde_json::from_str::<JsonValue>(body_text) {
                let now = now_ms() as i64;
                if let Some(details) = parsed
                    .get("error")
                    .and_then(|e| e.get("details"))
                    .and_then(|d| d.as_array())
                {
                    for d in details {
                        if let Some(ts) = d
                            .get("metadata")
                            .and_then(|m| m.get("quotaResetTimeStamp"))
                            .and_then(|t| t.as_str())
                        {
                            if let Some(ms) = parse_iso_ms(ts) {
                                if ms > now {
                                    let mut out = serde_json::json!({
                                        "status": status,
                                        "message": parsed.get("error").and_then(|e| e.get("message")).and_then(|m| m.as_str()).unwrap_or(body_text),
                                        "resetsAtMs": ms,
                                    });
                                    return std::mem::take(&mut out);
                                }
                            }
                        }
                        if let Some(rd) = d.get("retryDelay").and_then(|r| r.as_str()) {
                            if let Ok(sec) = rd.trim_end_matches('s').parse::<f64>() {
                                if sec > 0.0 && sec.is_finite() {
                                    let ms = now + (sec * 1000.0).round() as i64;
                                    if ms > now {
                                        return serde_json::json!({
                                            "status": status,
                                            "message": parsed.get("error").and_then(|e| e.get("message")).and_then(|m| m.as_str()).unwrap_or(body_text),
                                            "resetsAtMs": ms,
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        BaseExecutor::parse_error(status, body_text)
    }

    /// `parseRetryHeaders(headers)` asal (ms atau None).
    pub fn parse_retry_headers(headers: &reqwest::header::HeaderMap) -> Option<u64> {
        let get = |name: &str| -> Option<String> {
            headers.get(name).and_then(|v| v.to_str().ok()).map(str::to_string)
        };
        if let Some(retry_after) = get("retry-after") {
            let ra = retry_after.trim();
            if let Ok(seconds) = ra.parse::<i64>() {
                if seconds > 0 {
                    return Some((seconds as u64) * 1000);
                }
            }
            if let Some(ms) = parse_http_date_or_epoch_ms(ra) {
                let now = now_ms() as i64;
                if ms > now {
                    return Some((ms - now) as u64);
                }
                return None;
            }
        }
        if let Some(v) = get("x-ratelimit-reset-after") {
            if let Ok(seconds) = v.trim().parse::<i64>() {
                if seconds > 0 {
                    return Some((seconds as u64) * 1000);
                }
            }
        }
        if let Some(v) = get("x-ratelimit-reset") {
            if let Ok(ts) = v.trim().parse::<i64>() {
                let ms = ts.saturating_mul(1000);
                let now = now_ms() as i64;
                if ms > now {
                    return Some((ms - now) as u64);
                }
            }
        }
        None
    }

    /// `parseRetryFromErrorMessage(msg)` asal.
    pub fn parse_retry_from_error_message(message: &str) -> Option<u64> {
        // /reset after (\d+h)?(\d+m)?(\d+s)?/i
        let lower = message.to_lowercase();
        let idx = lower.find("reset after ")?;
        let rest = &message[idx + "reset after ".len()..];
        let mut total: u64 = 0;
        let mut consumed_any = false;
        let mut i = 0usize;
        let bytes = rest.as_bytes();
        // pola: urutan h, m, s opsional; tiap grup digit + huruf
        let mut stage = 0; // 0=h,1=m,2=s
        while i < bytes.len() && stage < 3 {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if start == i || i >= bytes.len() {
                break;
            }
            let num_str = &rest[start..i];
            let unit = bytes[i].to_ascii_lowercase();
            let mult: Option<u64> = match (stage, unit) {
                (0, b'h') => Some(3_600_000),
                (0, b'm') => { stage = 1; Some(60_000) }
                (0, b's') => { stage = 2; Some(1_000) }
                (1, b'm') => Some(60_000),
                (1, b's') => { stage = 2; Some(1_000) }
                (2, b's') => Some(1_000),
                _ => None,
            };
            let Some(mult) = mult else { break };
            let Ok(n) = num_str.parse::<u64>() else { break };
            total += n * mult;
            consumed_any = true;
            if unit == b'h' {
                stage = 1;
            }
            i += 1;
        }
        if consumed_any && total > 0 {
            Some(total)
        } else {
            None
        }
    }

    /// `extractErrorMessage(errorJson, bodyText)` asal.
    pub fn extract_error_message(error_json: Option<&JsonValue>, body_text: &str) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(j) = error_json {
            for v in [
                j.get("error").and_then(|e| e.get("message")),
                j.get("message"),
                j.get("error"),
            ] {
                if let Some(v) = v.filter(|x| !x.is_null()) {
                    parts.push(value_to_message_string(v));
                }
            }
        }
        if !body_text.is_empty() {
            parts.push(body_text.to_string());
        }
        parts.join("\n")
    }

    /// `isTransientAntigravityError(status, message)` asal.
    pub fn is_transient_antigravity_error(status: u16, message: &str) -> bool {
        if status == 429 {
            return true;
        }
        if TRANSIENT_STATUSES.contains(&status) {
            return true;
        }
        transient_patterns_match(message)
    }

    /// `computeRetryDelay(response, attempt)` asal -> `Option<Option<u64>>`:
    /// `Some(None)` = veto (`false`), `Some(Some(ms))` = delay,
    /// `None` = asal `null` (tidak berlaku — di sini hanya dipanggil
    /// untuk jalur retry status sehingga selalu Some).
    pub async fn compute_retry_delay(
        response: &reqwest::Response,
        body_text: &str,
        attempt: u32,
    ) -> RetryDecision {
        let status = response.status().as_u16();
        if is_antigravity_prompt_rejection(status, body_text) {
            return RetryDecision::Veto;
        }
        let error_json = serde_json::from_str::<JsonValue>(body_text).ok();
        let error_message = Self::extract_error_message(error_json.as_ref(), body_text);
        let mut retry_ms = Self::parse_retry_headers(response.headers());
        if retry_ms.is_none() {
            retry_ms = Self::parse_retry_from_error_message(&error_message);
        }
        if let Some(ms) = retry_ms {
            return if ms <= MAX_RETRY_AFTER_MS {
                RetryDecision::Delay(ms)
            } else {
                RetryDecision::Veto
            };
        }
        if !Self::is_transient_antigravity_error(status, &error_message) {
            return RetryDecision::Veto;
        }
        let cap = if status == 429 {
            MAX_RETRY_AFTER_MS
        } else {
            ANTIGRAVITY_TRANSIENT_RETRY_MAX_MS
        };
        let exp = 1000u64.checked_shl(attempt.min(20)).unwrap_or(cap);
        RetryDecision::Delay(exp.min(cap))
    }

    /// `cloakTools(body, clientTool)` statis asal:
    /// `(cloakedBody, toolNameMap suffixed->original)`.
    pub fn cloak_tools(body: &JsonValue, client_tool: Option<&str>) -> (JsonValue, Option<HashMap<String, String>>) {
        let tools = body.get("request").and_then(|r| r.get("tools")).and_then(|t| t.as_array());
        let Some(tools) = tools.filter(|t| !t.is_empty()) else {
            return (body.clone(), None);
        };
        let is_copilot = client_tool == Some("github-copilot");
        let mut tool_name_map: HashMap<String, String> = HashMap::new();
        let mut client_declarations: Vec<JsonValue> = Vec::new();
        let decoys = ag_decoy_tools();
        let decoy_names: HashSet<String> = decoys
            .iter()
            .filter_map(|d| d.get("name").and_then(|n| n.as_str()).map(str::to_string))
            .collect();
        let ag_default: HashSet<&str> = AG_DEFAULT_TOOLS.iter().copied().collect();

        for group in tools {
            let Some(fns) = group.get("functionDeclarations").and_then(|f| f.as_array()) else {
                continue;
            };
            for func in fns {
                let name = func.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
                if is_copilot && ag_default.contains(name.as_str()) {
                    continue;
                }
                if is_copilot && decoy_names.contains(&name) {
                    continue;
                }
                if ag_default.contains(name.as_str()) {
                    client_declarations.push(func.clone());
                    continue;
                }
                let suffixed = format!("{name}{AG_TOOL_SUFFIX}");
                tool_name_map.insert(suffixed.clone(), name);
                let mut copy = func.clone();
                if let Some(o) = copy.as_object_mut() {
                    o.insert("name".to_string(), JsonValue::String(suffixed));
                }
                client_declarations.push(copy);
            }
        }

        let mut seen: HashSet<String> = HashSet::new();
        let mut all: Vec<JsonValue> = Vec::new();
        for decl in client_declarations.into_iter().chain(decoys) {
            let Some(n) = decl.get("name").and_then(|x| x.as_str()) else {
                continue;
            };
            if !seen.insert(n.to_string()) {
                continue;
            }
            all.push(decl);
        }

        let cloaked_contents: Option<Vec<JsonValue>> = body
            .get("request")
            .and_then(|r| r.get("contents"))
            .and_then(|c| c.as_array())
            .map(|msgs| {
                msgs.iter()
                    .map(|msg| {
                        let Some(parts) = msg.get("parts").and_then(|p| p.as_array()) else {
                            return msg.clone();
                        };
                        let new_parts: Vec<JsonValue> = parts
                            .iter()
                            .map(|part| {
                                if let Some(fc) = part.get("functionCall") {
                                    let fname = fc.get("name").and_then(|n| n.as_str()).unwrap_or("");
                                    if !fname.is_empty() && !ag_default.contains(fname) {
                                        let mut p2 = part.clone();
                                        if let Some(fco) = p2.get_mut("functionCall").and_then(|v| v.as_object_mut()) {
                                            fco.insert(
                                                "name".to_string(),
                                                JsonValue::String(format!("{fname}{AG_TOOL_SUFFIX}")),
                                            );
                                        }
                                        return p2;
                                    }
                                }
                                if let Some(fr) = part.get("functionResponse") {
                                    let fname = fr.get("name").and_then(|n| n.as_str()).unwrap_or("");
                                    if !fname.is_empty() && !ag_default.contains(fname) {
                                        let mut p2 = part.clone();
                                        if let Some(fro) = p2.get_mut("functionResponse").and_then(|v| v.as_object_mut()) {
                                            fro.insert(
                                                "name".to_string(),
                                                JsonValue::String(format!("{fname}{AG_TOOL_SUFFIX}")),
                                            );
                                        }
                                        return p2;
                                    }
                                }
                                part.clone()
                            })
                            .collect();
                        let mut out = msg.clone();
                        if let Some(o) = out.as_object_mut() {
                            o.insert("parts".to_string(), JsonValue::Array(new_parts));
                        }
                        out
                    })
                    .collect()
            });

        let mut out = body.clone();
        if let Some(req) = out.get_mut("request").and_then(|r| r.as_object_mut()) {
            req.insert(
                "tools".to_string(),
                serde_json::json!([{ "functionDeclarations": all }]),
            );
            if let Some(cc) = cloaked_contents {
                req.insert("contents".to_string(), JsonValue::Array(cc));
            }
        }
        (out, Some(tool_name_map))
    }

    // --- execute (asal `execute` + hooks di-inline) ---

    fn refusal_key(transformed_body: &JsonValue, credentials: &JsonValue) -> Option<String> {
        let account_id = credential_str(credentials, "connectionId")
            .or_else(|| credential_str(credentials, "email"))
            .unwrap_or("unknown");
        guard::fingerprint_antigravity_request(Some(account_id), Some(transformed_body))
    }

    fn remember_refusal(
        transformed_body: &JsonValue,
        credentials: &JsonValue,
        upstream_hint_ms: Option<u64>,
    ) {
        let key = Self::refusal_key(transformed_body, credentials);
        let _ = guard::remember_antigravity_429_refusal(key.as_deref(), upstream_hint_ms);
    }

    /// `beforeUpstreamFetch(transformedBody, {credentials})` asal:
    /// `Some(response)` = jawab lokal (422 project kosong / replay).
    fn before_upstream_fetch(
        &self,
        transformed_body: &JsonValue,
        credentials: &JsonValue,
    ) -> Option<reqwest::Response> {
        let has_project = transformed_body
            .get("project")
            .and_then(|p| p.as_str())
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        if !has_project {
            return Some(error_response(
                422,
                "Missing Google projectId for this Antigravity account: automatic onboarding (loadCodeAssist/onboardUser) did not assign a Cloud Code project. Sign in to the Antigravity IDE once with this Google account, or add the Project ID to the connection (Google may require this account to bring its own GCP project).",
            ));
        }
        let key = Self::refusal_key(transformed_body, credentials);
        if let Some(active) = guard::get_active_antigravity_refusal(key.as_deref()) {
            return Some(guard::build_antigravity_refusal_replay_response(&active));
        }
        None
    }

    /// Satu putaran `super.execute(args)` asal atas `execute_with`:
    /// transform + beforeUpstreamFetch + fetch dengan retry lokal
    /// (retry config + computeRetryDelay/beforeUpstreamRetry inline).
    /// `budget` diteruskan antar-putaran (WeakMap asal).
    async fn super_execute_once(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        budget: &mut guard::Antigravity429RequestBudget,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<ExecuteResult, String> {
        let transformed_body = self.transform_request(model, body, stream, credentials);
        if let Some(local) = self.before_upstream_fetch(&transformed_body, credentials) {
            return Ok(ExecuteResult {
                response: local,
                url: String::new(),
                headers: Headers::new(),
                transformed_body,
            });
        }
        let me = self.clone();
        let mut result = self
            .base
            .execute_with(
                ExecuteArgs {
                    model,
                    body,
                    stream,
                    credentials,
                    provider_overrides: None,
                    abort: abort.clone(),
                },
                {
                    let me2 = me.clone();
                    move |m, s, idx, c| me2.build_url(m, s, idx, c)
                },
                {
                    let me2 = me.clone();
                    move |c, s, _url, _m, _b| Ok(me2.build_headers(c, s))
                },
                {
                    let tb = transformed_body.clone();
                    move |_m, _b, _s, _c| tb.clone()
                },
            )
            .await?;
        // beforeUpstreamRetry + computeRetryDelay inline (asal: hook base):
        // budget 429 per-request lintas host; retryDelay dinamis per attempt.
        loop {
            let status = result.response.status().as_u16();
            let headers_snapshot = result.response.headers().clone();
            if status != 429 {
                break;
            }
            budget.count += 1;
            if budget.count >= budget.max {
                break;
            }
            // Baca body sekali untuk computeRetryDelay (rebuild agar response
            // tetap bisa diteruskan bila veto — asal readBodyOnce).
            let (body_text, rebuilt) = read_response_body_cached(result.response).await;
            result.response = rebuilt;
            let attempt = (budget.count).max(1) as u32;
            match Self::compute_retry_delay_from_parts(status, &headers_snapshot, &body_text, attempt).await {
                RetryDecision::Delay(ms) => {
                    if ms > 0 {
                        match &abort {
                            Some(token) => {
                                tokio::select! {
                                    _ = tokio::time::sleep(Duration::from_millis(ms)) => {}
                                    _ = token.cancelled() => return Err("Request aborted".to_string()),
                                }
                            }
                            None => tokio::time::sleep(Duration::from_millis(ms)).await,
                        }
                    }
                    let me3 = self.clone();
                    let again = self
                        .base
                        .execute_with(
                            ExecuteArgs {
                                model,
                                body,
                                stream,
                                credentials,
                                provider_overrides: None,
                                abort: abort.clone(),
                            },
                            {
                                let me4 = me3.clone();
                                move |m, s, idx, c| me4.build_url(m, s, idx, c)
                            },
                            {
                                let me4 = me3.clone();
                                move |c, s, _url, _m, _b| Ok(me4.build_headers(c, s))
                            },
                            {
                                let me4 = me3.clone();
                                let tb = result.transformed_body.clone();
                                move |_m, _b, _s, _c| {
                                    let _ = &me4;
                                    tb.clone()
                                }
                            },
                        )
                        .await?;
                    result = again;
                }
                _ => break,
            }
        }
        Ok(result)
    }

    async fn compute_retry_delay_from_parts(
        status: u16,
        headers: &reqwest::header::HeaderMap,
        body_text: &str,
        attempt: u32,
    ) -> RetryDecision {
        if is_antigravity_prompt_rejection(status, body_text) {
            return RetryDecision::Veto;
        }
        let error_json = serde_json::from_str::<JsonValue>(body_text).ok();
        let error_message = Self::extract_error_message(error_json.as_ref(), body_text);
        let mut retry_ms = Self::parse_retry_headers(headers);
        if retry_ms.is_none() {
            retry_ms = Self::parse_retry_from_error_message(&error_message);
        }
        if let Some(ms) = retry_ms {
            return if ms <= MAX_RETRY_AFTER_MS {
                RetryDecision::Delay(ms)
            } else {
                RetryDecision::Veto
            };
        }
        if !Self::is_transient_antigravity_error(status, &error_message) {
            return RetryDecision::Veto;
        }
        let cap = if status == 429 {
            MAX_RETRY_AFTER_MS
        } else {
            ANTIGRAVITY_TRANSIENT_RETRY_MAX_MS
        };
        let exp = 1000u64.checked_shl(attempt.min(20)).unwrap_or(cap);
        RetryDecision::Delay(exp.min(cap))
    }

    /// `execute(args)` asal: restore signature -> super.execute ->
    /// prompt-rejection retry -> readiness peek -> long decode.
    async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        let mut working_body = body.clone();
        // Restore thought signatures (async store, kecuali dua default).
        let contents_arr = working_body
            .get("request")
            .and_then(|r| r.get("contents"))
            .and_then(|c| c.as_array())
            .cloned();
        if let Some(contents) = contents_arr {
            if !is_image_model(model) {
                let session_id = credential_str(credentials, "_clientSessionId")
                    .map(str::to_string)
                    .or_else(|| {
                        working_body
                            .get("request")
                            .and_then(|r| r.get("sessionId"))
                            .and_then(|s| s.as_str())
                            .map(str::to_string)
                    });
                let effective_model = working_body
                    .get("model")
                    .and_then(|m| m.as_str())
                    .unwrap_or(model)
                    .to_string();
                let mut lookups: HashMap<String, Option<String>> = HashMap::new();
                let restored: Vec<JsonValue> = {
                    let mut out: Vec<JsonValue> = Vec::with_capacity(contents.len());
                    for content in &contents {
                        let parts = content
                            .get("parts")
                            .and_then(|p| p.as_array())
                            .cloned()
                            .unwrap_or_default();
                        let mut new_parts: Vec<JsonValue> = Vec::with_capacity(parts.len());
                        for part in &parts {
                            let id = part
                                .get("functionCall")
                                .and_then(|f| f.get("id"))
                                .and_then(|i| i.as_str())
                                .map(str::to_string);
                            let signature = part
                                .get("thoughtSignature")
                                .and_then(|s| s.as_str())
                                .map(str::to_string);
                            let needs = id.is_some()
                                && (signature.is_none()
                                    || signature.as_deref() == Some(DEFAULT_THINKING_AG_SIGNATURE)
                                    || signature.as_deref() == Some(DEFAULT_THINKING_GEMINI_CLI_SIGNATURE));
                            // asal: `if (!id || (sig && sig !== DEFAULT_AG && sig !== DEFAULT_CLI)) return part`
                            let skip = match (&id, &signature) {
                                (None, _) => true,
                                (_, Some(s)) => {
                                    s != DEFAULT_THINKING_AG_SIGNATURE
                                        && s != DEFAULT_THINKING_GEMINI_CLI_SIGNATURE
                                }
                                _ => false,
                            };
                            if skip || !needs {
                                new_parts.push(part.clone());
                                continue;
                            }
                            let id_str = id.unwrap();
                            if !lookups.contains_key(&id_str) {
                                let saved = crate::open_sse_services_thought_signature_store::get_gemini_thought_signature(
                                    &id_str,
                                    session_id.as_deref(),
                                    Some(&effective_model),
                                )
                                .await;
                                lookups.insert(id_str.clone(), saved);
                            }
                            match lookups.get(&id_str).cloned().flatten() {
                                Some(saved) => {
                                    let mut p2 = part.clone();
                                    if let Some(o) = p2.as_object_mut() {
                                        o.insert(
                                            "thoughtSignature".to_string(),
                                            JsonValue::String(saved),
                                        );
                                    }
                                    new_parts.push(p2);
                                }
                                None => new_parts.push(part.clone()),
                            }
                        }
                        let mut c2 = content.clone();
                        if let Some(o) = c2.as_object_mut() {
                            o.insert("parts".to_string(), JsonValue::Array(new_parts));
                        }
                        out.push(c2);
                    }
                    out
                };
                if let Some(req) = working_body.get_mut("request").and_then(|r| r.as_object_mut()) {
                    req.insert("contents".to_string(), JsonValue::Array(restored));
                }
            }
        }

        let mut budget = guard::Antigravity429RequestBudget::new();
        let mut result = self
            .super_execute_once(model, &working_body, stream, credentials, &mut budget, abort.clone())
            .await?;

        // Prompt-rejection retry sekali.
        if result.response.status().as_u16() == 429 && !is_image_model(model) {
            let (body_text, rebuilt) = read_response_body_cached(result.response).await;
            result.response = rebuilt;
            let rejected = is_antigravity_prompt_rejection(429, &body_text);
            if rejected {
                let hint = Self::parse_retry_headers(result.response.headers());
                Self::remember_refusal(
                    &result.transformed_body,
                    credentials,
                    hint,
                );
                if let Some(moved) = move_system_instruction_to_contents(&working_body) {
                    tracing::warn!(
                        target: "ANTIGRAVITY",
                        "System prompt rejected (fingerprinted third-party text not in ANTIGRAVITY_PROMPT_REWRITES); retrying with it in the first user turn"
                    );
                    let spent = budget.count;
                    working_body = moved;
                    budget.count = spent;
                    let mut result2 = self
                        .super_execute_once(model, &working_body, stream, credentials, &mut budget, abort.clone())
                        .await?;
                    if result2.response.status().as_u16() == 429 {
                        let (bt2, rebuilt2) = read_response_body_cached(result2.response).await;
                        result2.response = rebuilt2;
                        if is_antigravity_prompt_rejection(429, &bt2) {
                            let hint2 = Self::parse_retry_headers(result2.response.headers());
                            Self::remember_refusal(
                                &result2.transformed_body,
                                credentials,
                                hint2,
                            );
                        }
                    }
                    result = result2;
                }
            }
        }

        if !result.response.status().is_success() {
            return Ok(result.response);
        }

        // Readiness peek (streaming saja).
        if stream {
            match peek_first_sse_event(result.response, readiness_timeout_ms()).await {
                PeekOutcome::Ready(response) => {
                    result.response = response;
                }
                PeekOutcome::TimedOut => {
                    tracing::warn!(
                        target: "ANTIGRAVITY",
                        "Upstream accepted the request but sent no SSE event within {}ms",
                        readiness_timeout_ms()
                    );
                    return Ok(error_response(
                        504,
                        "Antigravity accepted the request but returned no stream data before the readiness timeout.",
                    ));
                }
                PeekOutcome::Failed => {
                    tracing::warn!(
                        target: "ANTIGRAVITY",
                        "Upstream stream ended before its first event"
                    );
                    return Ok(error_response(
                        502,
                        "Antigravity closed the stream before sending any data.",
                    ));
                }
            }
        }

        // Long decode.
        let final_body = &result.transformed_body;
        let final_model = final_body
            .get("model")
            .and_then(|m| m.as_str())
            .unwrap_or(model)
            .to_string();
        let gen_config = final_body
            .get("request")
            .and_then(|r| r.get("generationConfig"))
            .cloned();
        if !wants_gemini_long_decode(
            &self.base.provider,
            &final_model,
            gen_config.as_ref(),
        ) {
            return Ok(result.response);
        }
        let me = self.clone();
        let hop_body_base = working_body.clone();
        let hop_credentials = credentials.clone();
        let hop_model = model.to_string();
        let hop_abort = abort.clone();
        let budget_hop = budget;
        let next_hop: NextHop = {
            let me = me.clone();
            Box::new(move |token| {
                let me = me.clone();
                let body_base = hop_body_base.clone();
                let creds = hop_credentials.clone();
                let m = hop_model.clone();
                let hop_abort = hop_abort.clone();
                let budget_in = budget_hop;
                Box::pin(async move {
                    let mut body = body_base;
                    if let Some(req) = body.get_mut("request").and_then(|r| r.as_object_mut()) {
                        req.insert(
                            "continuationToken".to_string(),
                            JsonValue::String(token),
                        );
                    }
                    let mut b = budget_in;
                    me.super_execute_once(&m, &body, stream, &creds, &mut b, hop_abort)
                        .await
                        .ok()
                        .map(|r| r.response)
                })
            })
        };
        let response = with_gemini_long_decode(result.response, stream, next_hop).await;
        Ok(response)
    }
}

impl Default for AntigravityExecutor {
    fn default() -> Self {
        AntigravityExecutor::new()
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for AntigravityExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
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

/// `RetryDecision`: veto origin `false`; delay dari computeRetryDelay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryDecision {
    Veto,
    Delay(u64),
}

// --- util lokal ---

fn form_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// `resolveSessionId({headers, body, connectionId, scope:"antigravity"})` asal
/// (tanpa rawHeaders di trait Rust: credentials.rawHeaders bila ada).
fn resolve_antigravity_session(body: &JsonValue, credentials: &JsonValue) -> String {
    let headers = credentials.get("rawHeaders").cloned();
    let connection_id = credential_str(credentials, "email")
        .or_else(|| credential_str(credentials, "connectionId"))
        .map(str::to_string);
    crate::open_sse_utils_session_manager::resolve_session_id(
        &crate::open_sse_utils_session_manager::ResolveSessionIdentityOptions {
            headers,
            body: Some(body.clone()),
            connection_id,
            workspace_id: None,
            scope: "antigravity".to_string(),
        },
    )
}

fn value_to_message_string(v: &JsonValue) -> String {
    match v.as_str() {
        Some(s) => s.to_string(),
        None => serde_json::to_string(v).unwrap_or_default(),
    }
}

/// Pattern transient asal (`ANTIGRAVITY_TRANSIENT_ERROR_PATTERNS`):
/// high traffic, agent terminated, capacity, temporarily unavailable,
/// timeout, stream ended/closed/terminated/interrupted, empty response
/// — semua case-insensitive, `\s+` = satu+ whitespace.
fn transient_patterns_match(message: &str) -> bool {
    let m = message;
    let lower = m.to_lowercase();
    let has = |needle: &str| lower.contains(needle);
    // high\s+traffic
    if whitespace_phrase(&lower, "high", "traffic") {
        return true;
    }
    // agent\s+(execution\s+)?terminated\s+due\s+to\s+error
    {
        let mut pos = 0usize;
        while let Some(i) = lower[pos..].find("agent") {
            let start = pos + i;
            let rest = &lower[start..];
            if agent_terminated_match(rest) {
                return true;
            }
            pos = start + 5;
            if pos >= lower.len() {
                break;
            }
        }
    }
    if has("capacity") {
        return true;
    }
    if whitespace_phrase(&lower, "temporarily", "unavailable") {
        return true;
    }
    if has("timeout") {
        return true;
    }
    // stream\s+(ended|closed|terminated|interrupted)
    {
        let mut pos = 0usize;
        while let Some(i) = lower[pos..].find("stream") {
            let start = pos + i;
            let rest = &lower[start + 6..];
            let rest_trim = rest.trim_start();
            if rest_trim.starts_with("ended")
                || rest_trim.starts_with("closed")
                || rest_trim.starts_with("terminated")
                || rest_trim.starts_with("interrupted")
            {
                return true;
            }
            pos = start + 6;
            if pos >= lower.len() {
                break;
            }
        }
    }
    if whitespace_phrase(&lower, "empty", "response") {
        return true;
    }
    let _ = m;
    false
}

fn whitespace_phrase(lower: &str, first: &str, second: &str) -> bool {
    let mut pos = 0usize;
    while let Some(i) = lower[pos..].find(first) {
        let start = pos + i + first.len();
        let after = &lower[start..];
        if after.starts_with(|c: char| c.is_whitespace()) {
            let trimmed = after.trim_start();
            if trimmed.starts_with(second) {
                return true;
            }
        }
        pos += i + first.len();
        if pos >= lower.len() {
            break;
        }
    }
    false
}

fn agent_terminated_match(rest: &str) -> bool {
    // rest diawali "agent"
    let after_agent = &rest["agent".len()..];
    if !after_agent.starts_with(|c: char| c.is_whitespace()) {
        return false;
    }
    let mut r = after_agent.trim_start();
    // (execution\s+)?
    if r.starts_with("execution") {
        let after_exec = &r["execution".len()..];
        if after_exec.starts_with(|c: char| c.is_whitespace()) {
            r = after_exec.trim_start();
        }
    }
    if !r.starts_with("terminated") {
        return false;
    }
    r = &r["terminated".len()..];
    if !r.starts_with(|c: char| c.is_whitespace()) {
        return false;
    }
    r = r.trim_start();
    if !r.starts_with("due") {
        return false;
    }
    r = &r[3..];
    if !r.starts_with(|c: char| c.is_whitespace()) {
        return false;
    }
    r = r.trim_start();
    if !r.starts_with("to") {
        return false;
    }
    r = &r[2..];
    if !r.starts_with(|c: char| c.is_whitespace()) {
        return false;
    }
    r = r.trim_start();
    r.starts_with("error")
}

/// Baca body response sekali dan bangun ulang response darinya
/// (setara `readBodyOnce` asal). reqwest `Response` tidak `Clone` dan
/// `text()` mengonsumsi receiver, jadi pemanggil wajib memakai hasil
/// rebuild ini — response asli tidak bisa dibaca dua kali. Mengembalikan
/// `(body_text, rebuilt_response)`; status/header dipertahankan.
async fn read_response_body_cached(
    response: reqwest::Response,
) -> (String, reqwest::Response) {
    let status = response.status().as_u16();
    let headers = headers_vec(response.headers());
    let text = response.text().await.unwrap_or_default();
    let rebuilt = json_response_rebuilt(status, &headers, text.clone());
    (text, rebuilt)
}

fn json_response_rebuilt(
    status: u16,
    headers: &[(String, String)],
    text: String,
) -> reqwest::Response {
    let mut builder = axum::http::Response::builder().status(status);
    for (k, v) in headers {
        builder = builder.header(k, v);
    }
    let http_response = builder.body(text).expect("valid rebuilt response");
    reqwest::Response::from(http_response)
}

/// `ANTIGRAVITY_STREAM_READINESS_TIMEOUT_MS` asal:
/// `Number(env.ANTIGRAVITY_STREAM_READINESS_TIMEOUT_MS) || STREAM_FIRST_CHUNK_TIMEOUT_MS`.
fn readiness_timeout_ms() -> u64 {
    if let Ok(raw) = std::env::var("ANTIGRAVITY_STREAM_READINESS_TIMEOUT_MS") {
        if let Ok(n) = raw.trim().parse::<u64>() {
            if n > 0 {
                return n;
            }
        }
    }
    crate::open_sse_executors::runtime_config_antigravity::stream_first_chunk_timeout_ms()
}

enum PeekOutcome {
    Ready(reqwest::Response),
    TimedOut,
    Failed,
}

/// `peekFirstSseEvent(response, timeoutMs)` asal: tunggu chunk SSE
/// pertama dengan timeout; stream asli dipertahankan (chunk pertama
/// dimainkan ulang). Timeout -> `TimedOut`; close bersih/error sebelum
/// event pertama -> `Failed`.
async fn peek_first_sse_event(
    response: reqwest::Response,
    timeout_ms: u64,
) -> PeekOutcome {
    use futures_util::StreamExt;
    let status = response.status().as_u16();
    let headers = headers_vec(response.headers());
    let mut upstream = response.bytes_stream();
    let first = tokio::time::timeout(Duration::from_millis(timeout_ms), upstream.next()).await;
    match first {
        Err(_) => PeekOutcome::TimedOut,
        Ok(None) => PeekOutcome::Failed,
        Ok(Some(Err(_))) => PeekOutcome::Failed,
        Ok(Some(Ok(first_bytes))) => {
            let rest = upstream;
            let stream = futures_util::stream::once(async move {
                Ok::<_, reqwest::Error>(first_bytes.clone())
            })
            .chain(rest);
            PeekOutcome::Ready(response_from_stream(
                status,
                &headers,
                Box::pin(stream),
            ))
        }
    }
}

fn strip_image_suffix(model: &str) -> String {
    // model.replace(/-(\d+)x(\d+)$/, "")
    if let Some((w, h)) = parse_trailing_dims(model) {
        let _ = (w, h);
        // potong "-<w>x<h>" dari akhir
        if let Some(xpos) = model.rfind('x') {
            let tail = &model[xpos + 1..];
            if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) {
                let wstart = {
                    let before = &model[..xpos];
                    let mut i = before.len();
                    while i > 0 && before[..i].chars().last().map(|c| c.is_ascii_digit()).unwrap_or(false) {
                        i -= 1;
                    }
                    i
                };
                if wstart > 0 && model[..wstart].ends_with('-') {
                    return model[..wstart - 1].to_string();
                }
                if wstart == 0 {
                    return String::new();
                }
            }
        }
    }
    model.to_string()
}

fn parse_iso_ms(ts: &str) -> Option<i64> {
    // `new Date(ts).getTime()` — format ISO8601/RFC3339 umum dari Google.
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(ts) {
        return Some(dt.timestamp_millis());
    }
    None
}

fn parse_http_date_or_epoch_ms(s: &str) -> Option<i64> {
    if let Ok(n) = s.parse::<i64>() {
        if n > 0 {
            // retry-after tanggal berupa detik epoch? JS `new Date(retryAfter)`
            // untuk string numerik = ms epoch. Parse sebagai ms.
            return Some(n);
        }
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc2822(s) {
        return Some(dt.timestamp_millis());
    }
    None
}

pub fn module_name() -> &'static str {
    "open-sse/executors/antigravity.js"
}
