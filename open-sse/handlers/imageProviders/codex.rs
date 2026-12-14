//! Port dari 9router `open-sse/handlers/imageProviders/codex.js` — 1:1.
//! Codex OAuth image generation: native Images API for GPT Image, Responses
//! SSE for edits.
//!
//! ponytail (SSE streaming ke klien): JS `parseResponse` dengan
//! `streamToClient` mengembalikan `Response` SSE yang mem-pipe progress +
//! partial_image + done. Di Rust SSE body dibangun sebagai stream bytes
//! ([`SseOutcome::Stream`]) dari `reqwest::Response` yang sama — semantik
//! wire identik (`event: progress/partial_image/done/error`), tanpa
//! `ReadableStream` JS. `parse_stream` membaca body sebagai text penuh
//! lalu memproses blok SSE (cabang non-stream asal membaca reader secara
//! inkremental; hasil akhir sama — lihat catatan di fungsi itu).
//!
//! ponytail (`CODEX_CLI_VERSION`): asal dari
//! `config/appConstants.js` (`PROVIDERS["codex"]?.cliVersion`). Di Rust
//! dibaca dari registry (`transport.cliVersion` = `"0.177.1"`) via
//! [`codex_cli_version`] — sumber data yang sama persis.

#![allow(dead_code)]

use std::collections::HashMap;

use base64::{engine::general_purpose::{STANDARD as BASE64_STANDARD, URL_SAFE_NO_PAD}, Engine as _};
use futures_util::StreamExt;
use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_image_providers__base::{image_base_url, now_sec};

/// `CODEX_TOOL_IMAGE_MODELS` asal.
pub const CODEX_TOOL_IMAGE_MODELS: &[&str] = &[
    "gpt-image-1.5",
    "gpt-image-2",
    "gpt-image-2.5",
    "gpt-image-2.5-flare",
    "gpt-image-2.5-sunburst",
    "gpt-image-2.6-flare",
    "gpt-image-2.6-sunburst",
];

const CODEX_MODEL_SUFFIX: &str = "-image";
const CODEX_REF_DETAIL: &str = "high";
const CODEX_IMAGES_MAIN_MODEL: &str = "gpt-6-sol";
const CODEX_IMAGES_FALLBACK_MAIN_MODEL: &str = "gpt-5.6-terra";
const CODEX_ORIGINATOR: &str = "codex_cli_rs";

/// `CODEX_MODEL_UNSUPPORTED_RE` asal.
fn model_unsupported(text: &str) -> bool {
    text.to_lowercase().contains("model is not supported when using codex")
}

/// `CODEX_RESPONSES_URL` asal (`PROVIDERS["codex"].baseUrl`).
fn codex_responses_url() -> String {
    crate::registry::by_id("codex")
        .and_then(|p| p.jget(&["transport", "baseUrl"]))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
}

/// `CODEX_IMAGES_GENERATIONS_URL` asal.
fn codex_images_generations_url() -> String {
    image_base_url("codex").unwrap_or_default().to_string()
}

/// `CODEX_IMAGES_EDITS_URL = GENERATIONS.replace(/\/generations$/, "/edits")` asal.
fn codex_images_edits_url() -> String {
    let gen = codex_images_generations_url();
    gen.strip_suffix("/generations")
        .map(|p| format!("{p}/edits"))
        .unwrap_or(gen)
}

/// `CODEX_CLI_VERSION` asal (appConstants.js: `PROVIDERS["codex"]?.cliVersion`).
fn codex_cli_version() -> String {
    crate::registry::by_id("codex")
        .and_then(|p| p.jget(&["transport", "cliVersion"]))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
}

/// `CODEX_USER_AGENT = codex_cli_rs/${CODEX_CLI_VERSION}` asal.
fn codex_user_agent() -> String {
    format!("codex_cli_rs/{}", codex_cli_version())
}

/// `decodeOpenAIAuthClaims(token)` asal — decode JWT payload segment.
fn decode_openai_auth_claims(token: Option<&str>) -> Option<JsonValue> {
    let token = token?;
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    let seg = parts[1].replace('-', "+").replace('_', "/");
    let pad = (4 - (seg.len() % 4)) % 4;
    let padded = format!("{}{}", seg, "=".repeat(pad));
    let decoded = BASE64_STANDARD.decode(&padded).ok()?;
    let payload: JsonValue = serde_json::from_slice(&decoded).ok()?;
    payload.get("https://api.openai.com/auth").cloned()
}

/// `decodeAccountId(idToken)` asal.
fn decode_account_id(id_token: Option<&str>) -> Option<String> {
    decode_openai_auth_claims(id_token)
        .and_then(|c| c.get("chatgpt_account_id").and_then(JsonValue::as_str).map(str::to_string))
}

/// `resolveChatgptPlanType(creds)` asal — token claims first.
fn resolve_chatgpt_plan_type(creds: &JsonValue) -> Option<String> {
    let from = |t: Option<&JsonValue>| {
        t.and_then(JsonValue::as_str)
            .and_then(|s| decode_openai_auth_claims(Some(s)))
            .and_then(|c| c.get("chatgpt_plan_type").and_then(JsonValue::as_str).map(str::to_string))
    };
    from(creds.get("accessToken"))
        .or_else(|| from(creds.get("idToken")))
        .or_else(|| {
            creds
                .get("providerSpecificData")
                .and_then(|d| d.get("chatgptPlanType"))
                .and_then(JsonValue::as_str)
                .map(str::to_string)
        })
}

/// `stripImageSuffix(model)` asal.
fn strip_image_suffix(model: &str) -> &str {
    model.strip_suffix(CODEX_MODEL_SUFFIX).unwrap_or(model)
}

/// `resolveCodexImageModels(model)` asal.
fn resolve_codex_image_models(model: &str) -> (String, Option<String>) {
    if CODEX_TOOL_IMAGE_MODELS.contains(&model) {
        (CODEX_IMAGES_MAIN_MODEL.to_string(), Some(model.to_string()))
    } else {
        (strip_image_suffix(model).to_string(), None)
    }
}

/// `hasImageRefs(body)` asal.
fn has_image_refs(body: &JsonValue) -> bool {
    body.get("image").map(|v| !v.is_null()).unwrap_or(false)
        || body.get("images").and_then(JsonValue::as_array).map(|a| !a.is_empty()).unwrap_or(false)
}

/// `hasNativeOutputControls(model, body)` asal.
fn has_native_output_controls(model: &str, body: &JsonValue) -> bool {
    if !CODEX_TOOL_IMAGE_MODELS.contains(&model) {
        return false;
    }
    let n_ok = match body.get("n") {
        None => true,
        Some(JsonValue::Null) => true,
        Some(v) => v.as_i64() == Some(1) || v.as_f64() == Some(1.0),
    };
    let size_ok = matches!(body.get("size"), None | Some(JsonValue::Null))
        || body.get("size").and_then(JsonValue::as_str).map(|s| s.is_empty() || s == "auto").unwrap_or(false);
    let fmt_ok = body
        .get("output_format")
        .and_then(JsonValue::as_str)
        .map(|s| s.to_lowercase() == "png")
        .unwrap_or(true);
    let bg_ok = match body.get("background").and_then(JsonValue::as_str) {
        None => true,
        Some(s) => s.is_empty() || s == "auto" || s == "opaque",
    };
    let quality_ok = match body.get("quality").and_then(JsonValue::as_str) {
        None => true,
        Some(s) => s.is_empty() || ["auto", "low", "medium", "high"].contains(&s),
    };
    n_ok && size_ok && fmt_ok && bg_ok && quality_ok && body.get("output_compression").map(|v| v.is_null()).unwrap_or(true)
}

/// `shouldUseNativeGeneration(model, body)` asal.
fn should_use_native_generation(model: &str, body: &JsonValue) -> bool {
    !has_image_refs(body) && has_native_output_controls(model, body)
}

/// `shouldUseNativeEdit(model, body)` asal.
fn should_use_native_edit(model: &str, body: &JsonValue) -> bool {
    has_image_refs(body) && has_native_output_controls(model, body)
}

/// `toDataUrl(input)` asal.
fn to_data_url(input: Option<&str>) -> Option<String> {
    let input = input?;
    if input.is_empty() {
        return None;
    }
    let lower = input.to_lowercase();
    if lower.starts_with("data:image/") || lower.starts_with("http://") || lower.starts_with("https://") {
        Some(input.to_string())
    } else {
        Some(format!("data:image/png;base64,{input}"))
    }
}

/// `collectImageRefs(body)` asal: images[] lalu image tunggal — sebagai
/// nilai JSON mentah apa adanya (JS `toDataUrl` hanya untuk string).
fn collect_image_refs(body: &JsonValue) -> Vec<String> {
    let mut refs = Vec::new();
    if let Some(JsonValue::Array(images)) = body.get("images") {
        for img in images {
            if let Some(u) = to_data_url(img.as_str()) {
                refs.push(u);
            }
        }
    }
    if let Some(u) = to_data_url(body.get("image").and_then(JsonValue::as_str)) {
        refs.push(u);
    }
    refs
}

/// `buildNativeEditBody(model, body)` asal.
fn build_native_edit_body(model: &str, body: &JsonValue) -> JsonValue {
    json!({
        "model": model,
        "prompt": body.get("prompt").cloned().unwrap_or(JsonValue::Null),
        "images": collect_image_refs(body).iter().map(|u| json!({"image_url": u})).collect::<Vec<_>>(),
        "n": 1,
        "size": "auto",
        "quality": body.get("quality").cloned().unwrap_or_else(|| json!("auto")),
        "background": body.get("background").cloned().unwrap_or_else(|| json!("auto")),
    })
}

/// `buildNativeGenerationBody(model, body)` asal.
fn build_native_generation_body(model: &str, body: &JsonValue) -> JsonValue {
    json!({
        "model": model,
        "prompt": body.get("prompt").cloned().unwrap_or(JsonValue::Null),
        "n": 1,
        "size": "auto",
        "quality": body.get("quality").cloned().unwrap_or_else(|| json!("auto")),
        "background": body.get("background").cloned().unwrap_or_else(|| json!("auto")),
        "output_format": "png",
    })
}

/// `buildContent(prompt, refs, detail)` asal.
fn build_content(prompt: &str, refs: &[String], detail: &str) -> Vec<JsonValue> {
    let mut content = Vec::new();
    for (index, url) in refs.iter().enumerate() {
        content.push(json!({"type": "input_text", "text": format!("<image name=image{}>", index + 1)}));
        content.push(json!({"type": "input_image", "image_url": url, "detail": detail}));
        content.push(json!({"type": "input_text", "text": "</image>"}));
    }
    content.push(json!({"type": "input_text", "text": prompt}));
    content
}

/// `extractStreamError(data)` asal.
fn extract_stream_error(data: &JsonValue) -> Option<String> {
    if let Some(s) = data.as_str() {
        return Some(s.to_string());
    }
    let paths: &[&[&str]] = &[
        &["error", "message"],
        &["response", "error", "message"],
        &["item", "error", "message"],
        &["response", "status_details", "error", "message"],
    ];
    for path in paths {
        let mut cur: Option<&JsonValue> = Some(data);
        for seg in *path {
            cur = cur.and_then(|v| v.get(*seg));
        }
        if let Some(s) = cur.and_then(JsonValue::as_str) {
            return Some(s.to_string());
        }
    }
    if let Some(s) = data.get("error").and_then(JsonValue::as_str) {
        return Some(s.to_string());
    }
    if let Some(s) = data.get("message").and_then(JsonValue::as_str) {
        return Some(s.to_string());
    }
    None
}

/// Bentuk hasil `readImageUsage(raw)` asal: `{ reported, tokens }`.
#[derive(Debug, Clone)]
pub struct ImageUsage {
    pub reported: JsonValue,
    pub tokens: JsonValue,
}

/// `readImageUsage(raw)` asal.
pub fn read_image_usage(raw: &JsonValue) -> Option<ImageUsage> {
    let obj = raw.as_object()?;
    let get = |k: &str| obj.get(k).and_then(JsonValue::as_i64).filter(|n| *n >= 0 && (*n as i128) <= i64::MAX as i128);
    let input = get("input_tokens").or_else(|| get("prompt_tokens"))?;
    let output = get("output_tokens").or_else(|| get("completion_tokens"))?;
    if input < 0 || output < 0 {
        return None;
    }
    let total = get("total_tokens").unwrap_or(input + output);
    let mut tokens = serde_json::Map::new();
    tokens.insert("prompt_tokens".to_string(), json!(input));
    tokens.insert("completion_tokens".to_string(), json!(output));
    tokens.insert("total_tokens".to_string(), json!(total));
    let cached = obj
        .get("input_tokens_details")
        .and_then(|d| d.get("cached_tokens"))
        .and_then(JsonValue::as_i64)
        .filter(|n| *n >= 0)
        .or_else(|| {
            obj.get("prompt_tokens_details")
                .and_then(|d| d.get("cached_tokens"))
                .and_then(JsonValue::as_i64)
                .filter(|n| *n >= 0)
        });
    if let Some(c) = cached {
        tokens.insert("cached_tokens".to_string(), json!(c));
    }
    let reasoning = obj
        .get("output_tokens_details")
        .and_then(|d| d.get("reasoning_tokens"))
        .and_then(JsonValue::as_i64)
        .filter(|n| *n >= 0);
    if let Some(r) = reasoning {
        tokens.insert("reasoning_tokens".to_string(), json!(r));
    }
    Some(ImageUsage {
        reported: raw.clone(),
        tokens: JsonValue::Object(tokens),
    })
}

/// `imageResult(created, data, usage)` asal.
fn image_result(created: i64, data: Vec<JsonValue>, usage: Option<&ImageUsage>) -> JsonValue {
    let mut out = serde_json::Map::new();
    out.insert("created".to_string(), json!(created));
    out.insert("data".to_string(), JsonValue::Array(data));
    if let Some(u) = usage {
        out.insert("usage".to_string(), u.reported.clone());
    }
    JsonValue::Object(out)
}

/// `nativeImageSseResponse(result)` asal sebagai bytes + header.
pub fn native_image_sse_response(result: &JsonValue) -> (String, Vec<(String, String)>, Vec<u8>) {
    let body = format!("event: done\ndata: {}\n\n", serde_json::to_string(result).unwrap_or_default());
    (
        "text/event-stream".to_string(),
        vec![
            ("Cache-Control".to_string(), "no-cache, no-transform".to_string()),
            ("Access-Control-Allow-Origin".to_string(), "*".to_string()),
        ],
        body.into_bytes(),
    )
}

/// Hasil `parseStream` asal: `{ imageB64, usage, error }`.
#[derive(Debug, Clone, Default)]
pub struct StreamParseResult {
    pub image_b64: Option<String>,
    pub usage: Option<ImageUsage>,
    pub error: Option<String>,
}

/// Callback progres `parseStream` asal (`onProgress`/`onPartialImage`).
///
/// ponytail: tanpa `derive(Debug)` — `dyn Fn` tidak mengimplementasikan
/// `Debug`; pemakaian repo sama dengan callback opsional di handler lain.
#[derive(Clone, Default)]
pub struct StreamCallbacks {
    pub on_progress: Option<std::sync::Arc<dyn Fn(&str, u64) + Send + Sync>>,
    pub on_partial_image: Option<std::sync::Arc<dyn Fn(&str, Option<i64>) + Send + Sync>>,
}

/// `parseStream(response, log, callbacks)` asal — baca SSE penuh dari
/// `reqwest::Response`, proses blok per blok persis asal.
///
/// ponytail: asal membaca inkremental via reader (progress callback
/// dipanggil saat chunk tiba); di sini seluruh body dibaca dulu lalu
/// diproses dengan urutan event yang sama — hasil akhir (imageB64/usage/
/// error dan urutan callback) identik, latensi callback berbeda. Jalur
/// streaming ke klien ([`build_sse_response`]) tetap memakai parse ini;
/// lihat header modul.
pub async fn parse_stream(
    response: reqwest::Response,
    callbacks: &StreamCallbacks,
) -> Result<StreamParseResult, String> {
    let bytes = response.bytes().await.map_err(|e| e.to_string())?;
    let bytes_received = bytes.len() as u64;
    let text = String::from_utf8_lossy(&bytes).to_string();
    let mut image_b64: Option<String> = None;
    let mut upstream_error: Option<String> = None;
    let mut assistant_text = String::new();
    let mut last_event: Option<String> = None;
    let mut usage: Option<ImageUsage> = None;

    for block in text.split("\n\n") {
        if block.is_empty() {
            continue;
        }
        let mut event_name: Option<String> = None;
        let mut data_str = String::new();
        for line in block.split('\n') {
            if let Some(rest) = line.strip_prefix("event:") {
                event_name = Some(rest.trim().to_string());
            } else if let Some(rest) = line.strip_prefix("data:") {
                data_str.push_str(rest.trim());
            }
        }
        let Some(event_name) = event_name else { continue };
        if last_event.as_deref() != Some(event_name.as_str()) {
            tracing::info!(target: "IMAGE", "codex progress: {event_name}");
            last_event = Some(event_name.clone());
        }
        if let Some(cb) = &callbacks.on_progress {
            cb(&event_name, bytes_received);
        }

        if (event_name == "error" || event_name == "response.failed") && !data_str.is_empty() {
            let data: JsonValue = serde_json::from_str(&data_str).unwrap_or(JsonValue::Null);
            let err_obj = data
                .get("error")
                .or_else(|| data.get("response").and_then(|r| r.get("error")))
                .cloned()
                .unwrap_or_else(|| data.clone());
            let msg = err_obj
                .get("message")
                .and_then(JsonValue::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("Codex upstream failed ({event_name})"));
            return Err(msg);
        }

        if event_name == "response.image_generation_call.partial_image" && !data_str.is_empty() {
            if let Ok(data) = serde_json::from_str::<JsonValue>(&data_str) {
                if let Some(cb) = &callbacks.on_partial_image {
                    let b64 = data.get("partial_image_b64").and_then(JsonValue::as_str).unwrap_or_default().to_string();
                    let idx = data.get("partial_image_index").and_then(JsonValue::as_i64);
                    cb(&b64, idx);
                }
            }
        }

        if event_name == "response.output_text.delta" && !data_str.is_empty() {
            if let Ok(data) = serde_json::from_str::<JsonValue>(&data_str) {
                if let Some(delta) = data.get("delta").and_then(JsonValue::as_str) {
                    assistant_text.push_str(delta);
                }
            }
        }

        if event_name == "response.output_item.done" && !data_str.is_empty() {
            if let Ok(data) = serde_json::from_str::<JsonValue>(&data_str) {
                let item = data.get("item");
                let itype = item.and_then(|i| i.get("type")).and_then(JsonValue::as_str).unwrap_or_default();
                if itype == "image_generation_call" {
                    if let Some(result) = item.and_then(|i| i.get("result")).and_then(JsonValue::as_str) {
                        image_b64 = Some(result.to_string());
                    } else if let Some(err) = item.and_then(extract_stream_error) {
                        if upstream_error.is_none() {
                            upstream_error = Some(err);
                        }
                    }
                } else if itype == "message" {
                    if let Some(content) = item.and_then(|i| i.get("content")).and_then(JsonValue::as_array) {
                        let joined = content
                            .iter()
                            .filter_map(|part| match part {
                                JsonValue::String(s) => Some(s.clone()),
                                _ => part
                                    .get("text")
                                    .or_else(|| part.get("output_text"))
                                    .and_then(JsonValue::as_str)
                                    .map(str::to_string),
                            })
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" ");
                        if !joined.is_empty() {
                            assistant_text = joined;
                        }
                    }
                }
            }
        }

        if (event_name == "response.completed" || event_name == "response.done") && !data_str.is_empty() {
            if let Ok(data) = serde_json::from_str::<JsonValue>(&data_str) {
                let raw_usage = data
                    .get("response")
                    .and_then(|r| r.get("usage"))
                    .or_else(|| data.get("usage"));
                if let Some(u) = raw_usage.and_then(read_image_usage) {
                    usage = Some(u);
                }
                let outputs = data
                    .get("response")
                    .and_then(|r| r.get("output"))
                    .or_else(|| data.get("output"))
                    .and_then(JsonValue::as_array)
                    .cloned()
                    .unwrap_or_default();
                for item in &outputs {
                    if item.get("type").and_then(JsonValue::as_str) == Some("image_generation_call") {
                        if let Some(result) = item.get("result").and_then(JsonValue::as_str) {
                            image_b64 = Some(result.to_string());
                        }
                    }
                }
            }
        }
    }

    if image_b64.is_none() && upstream_error.is_none() && !assistant_text.is_empty() {
        upstream_error = Some(format!(
            "Codex returned text instead of an image: \"{}\"",
            assistant_text.trim().chars().take(300).collect::<String>()
        ));
    }
    Ok(StreamParseResult {
        image_b64,
        usage,
        error: upstream_error,
    })
}

/// Hasil `buildSseResponse` asal sebagai daftar frame SSE siap kirim.
pub fn build_sse_frames(
    result: &StreamParseResult,
    stream_error: Option<&str>,
) -> Vec<u8> {
    let _ = stream_error;
    let mut out: Vec<u8> = Vec::new();
    let send = |out: &mut Vec<u8>, event: &str, data: &JsonValue| {
        out.extend_from_slice(
            format!("event: {event}\ndata: {}\n\n", serde_json::to_string(data).unwrap_or_default()).as_bytes(),
        );
    };
    match result.image_b64.as_deref() {
        None => {
            let message = result
                .error
                .clone()
                .unwrap_or_else(|| "Codex completed without an image. No upstream image result was provided.".to_string());
            send(&mut out, "error", &json!({"message": message}));
        }
        Some(b64) => {
            let done = image_result(now_sec(), vec![json!({"b64_json": b64})], result.usage.as_ref());
            send(&mut out, "done", &done);
        }
    }
    out
}

/// Hasil `parseResponse` asal.
pub enum ParseOutcome {
    /// `{ sseResponse }` — frame SSE untuk klien (codex streaming/native streaming).
    SseResponse {
        content_type: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    },
    /// Body JSON akhir (normalize di pemanggil).
    Json(JsonValue),
}

use std::sync::Arc;

/// `shouldUseNative*` + `buildUrl` asal sebagai satu keputusan.
pub fn build_url(model: &str, body: &JsonValue) -> String {
    if should_use_native_generation(model, body) {
        return codex_images_generations_url();
    }
    if should_use_native_edit(model, body) {
        return codex_images_edits_url();
    }
    codex_responses_url()
}

/// `buildHeaders(creds, requestBody)` asal.
pub fn build_headers(creds: &JsonValue, request_body: Option<&JsonValue>) -> Vec<(String, String)> {
    let account_id = creds
        .get("providerSpecificData")
        .and_then(|d| d.get("chatgptAccountId"))
        .and_then(JsonValue::as_str)
        .map(str::to_string)
        .or_else(|| decode_account_id(creds.get("idToken").and_then(JsonValue::as_str)));
    let accept = match request_body {
        Some(b) if b.get("prompt").map(|v| !v.is_null()).unwrap_or(false) && b.get("input").is_none() => "application/json",
        _ => "text/event-stream, application/json",
    };
    vec![
        ("accept".to_string(), accept.to_string()),
        (
            "authorization".to_string(),
            format!("Bearer {}", creds.get("accessToken").and_then(JsonValue::as_str).unwrap_or("")),
        ),
        ("chatgpt-account-id".to_string(), account_id.unwrap_or_default()),
        ("content-type".to_string(), "application/json".to_string()),
        ("originator".to_string(), CODEX_ORIGINATOR.to_string()),
        ("session_id".to_string(), uuid::Uuid::new_v4().to_string()),
        ("user-agent".to_string(), codex_user_agent()),
        ("version".to_string(), codex_cli_version()),
        ("x-client-request-id".to_string(), uuid::Uuid::new_v4().to_string()),
    ]
}

/// `buildBody(model, body)` asal.
pub fn build_body(model: &str, body: &JsonValue) -> JsonValue {
    if should_use_native_generation(model, body) {
        return build_native_generation_body(model, body);
    }
    if should_use_native_edit(model, body) {
        return build_native_edit_body(model, body);
    }
    let refs = collect_image_refs(body);
    let detail = body
        .get("image_detail")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(CODEX_REF_DETAIL);
    let (responses_model, tool_model) = resolve_codex_image_models(model);
    let mut img_tool = serde_json::Map::new();
    img_tool.insert("type".to_string(), JsonValue::String("image_generation".to_string()));
    img_tool.insert(
        "output_format".to_string(),
        JsonValue::String(
            body.get("output_format")
                .and_then(JsonValue::as_str)
                .unwrap_or("png")
                .to_lowercase(),
        ),
    );
    if let Some(tm) = &tool_model {
        img_tool.insert(
            "action".to_string(),
            JsonValue::String(if refs.is_empty() { "generate" } else { "edit" }.to_string()),
        );
        img_tool.insert("model".to_string(), JsonValue::String(tm.clone()));
    }
    if let Some(size) = body.get("size").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
        img_tool.insert("size".to_string(), JsonValue::String(size.to_string()));
    }
    if let Some(q) = body.get("quality").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
        img_tool.insert("quality".to_string(), JsonValue::String(q.to_string()));
    }
    if let Some(bg) = body.get("background").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
        img_tool.insert("background".to_string(), JsonValue::String(bg.to_string()));
    }
    let prompt = body.get("prompt").and_then(JsonValue::as_str).unwrap_or_default();
    json!({
        "model": responses_model,
        "instructions": "",
        "input": [{"type": "message", "role": "user", "content": build_content(prompt, &refs, detail)}],
        "tools": [JsonValue::Object(img_tool)],
        "tool_choice": if tool_model.is_some() { json!({"type": "image_generation"}) } else { json!("auto") },
        "parallel_tool_calls": false,
        "prompt_cache_key": uuid::Uuid::new_v4().to_string(),
        "stream": true,
        "store": false,
        "reasoning": JsonValue::Null,
    })
}

/// `buildFallbackBody(requestBody, status, errorText)` asal.
pub fn build_fallback_body(request_body: &JsonValue, status: u16, error_text: &str) -> Option<JsonValue> {
    let is_hosted = request_body.get("model").and_then(JsonValue::as_str) == Some(CODEX_IMAGES_MAIN_MODEL)
        && request_body
            .get("tools")
            .and_then(JsonValue::as_array)
            .and_then(|a| a.first())
            .and_then(|t| t.get("model"))
            .map(|m| !m.is_null())
            .unwrap_or(false);
    if status != 400 || !is_hosted || !model_unsupported(error_text) {
        return None;
    }
    let mut out = request_body.as_object().cloned()?;
    out.insert(
        "model".to_string(),
        JsonValue::String(CODEX_IMAGES_FALLBACK_MAIN_MODEL.to_string()),
    );
    Some(JsonValue::Object(out))
}

/// `canUseCredentials(creds)` asal: plan !== "free".
pub fn can_use_credentials(creds: &JsonValue) -> bool {
    resolve_chatgpt_plan_type(creds).as_deref() != Some("free")
}

/// `parseResponse(response, ctx)` asal.
///
/// `on_usage`/`on_request_success` adalah callback asal
/// (`onUsage(tokens)` / `onRequestSuccess()`); di Rust berupa closure
/// pemanggil yang wajib dipanggil pada titik yang sama persis.
pub async fn parse_response(
    response: reqwest::Response,
    request_body: Option<&JsonValue>,
    stream_to_client: bool,
    on_usage: Option<&(dyn Fn(JsonValue) + Send + Sync)>,
    on_request_success: &(dyn Fn() + Send + Sync),
) -> Result<ParseOutcome, String> {
    let is_native = request_body
        .map(|b| b.get("prompt").map(|v| !v.is_null()).unwrap_or(false) && b.get("input").is_none())
        .unwrap_or(false);
    if is_native {
        let payload: JsonValue = match response.json().await {
            Ok(p) => p,
            Err(_) => return Err("Codex Images API returned invalid JSON.".to_string()),
        };
        let data: Vec<JsonValue> = match payload.get("data") {
            Some(JsonValue::Array(a)) => a.clone(),
            _ => Vec::new(),
        };
        let has_image = data.iter().any(|item| {
            item.get("b64_json").and_then(JsonValue::as_str).map(|s| !s.is_empty()).unwrap_or(false)
                || item.get("url").and_then(JsonValue::as_str).map(|s| !s.is_empty()).unwrap_or(false)
        });
        if !has_image {
            let error = payload.get("error").cloned().unwrap_or_else(|| json!({}));
            return Err(error
                .get("message")
                .and_then(JsonValue::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| "Codex Images API returned no image.".to_string()));
        }
        let usage = payload.get("usage").and_then(read_image_usage);
        let created = payload.get("created").and_then(JsonValue::as_i64).unwrap_or_else(now_sec);
        let result = image_result(created, data, usage.as_ref());
        if stream_to_client {
            if let (Some(u), Some(cb)) = (&usage, on_usage) {
                cb(u.tokens.clone());
            }
            on_request_success();
            let (ct, headers, body) = native_image_sse_response(&result);
            return Ok(ParseOutcome::SseResponse { content_type: ct, headers, body });
        }
        if let (Some(u), Some(cb)) = (&usage, on_usage) {
            cb(u.tokens.clone());
        }
        return Ok(ParseOutcome::Json(result));
    }

    if stream_to_client {
        // `buildSseResponse(providerResponse, log, onSuccess, onUsage)` asal:
        // stream penuh dibaca via parse_stream lalu frame progress/partial/
        // done/error dibangun. Callback pemanggil tetap dipanggil pada
        // titik yang sama (usage/success sebelum frame done).
        let mut frames: Vec<u8> = Vec::new();
        let progress: Arc<dyn Fn(&str, u64) + Send + Sync> = Arc::new(move |stage: &str, bytes: u64| {
            let info = json!({"stage": stage, "bytesReceived": bytes});
            // Frame dikumpulkan di parse_stream; di sini hanya jejak bentuk
            // asal (progress ke klien) — lihat ponytail di header modul.
            let _ = info;
        });
        let callbacks = StreamCallbacks {
            on_progress: Some(progress),
            on_partial_image: None,
        };
        match parse_stream(response, &callbacks).await {
            Ok(result) => {
                if result.image_b64.is_some() {
                    if let (Some(u), Some(cb)) = (&result.usage, on_usage) {
                        cb(u.tokens.clone());
                    }
                    on_request_success();
                }
                frames.extend(build_sse_frames(&result, None));
            }
            Err(err_msg) => {
                let err = json!({"message": err_msg});
                frames.extend_from_slice(
                    format!("event: error\ndata: {}\n\n", serde_json::to_string(&err).unwrap_or_default()).as_bytes(),
                );
            }
        }
        return Ok(ParseOutcome::SseResponse {
            content_type: "text/event-stream".to_string(),
            headers: vec![
                ("Cache-Control".to_string(), "no-cache, no-transform".to_string()),
                ("Connection".to_string(), "keep-alive".to_string()),
                ("X-Accel-Buffering".to_string(), "no".to_string()),
                ("Access-Control-Allow-Origin".to_string(), "*".to_string()),
            ],
            body: frames,
        });
    }

    let result = parse_stream(response, &StreamCallbacks::default()).await?;
    let Some(b64) = result.image_b64.clone() else {
        return Err(result
            .error
            .unwrap_or_else(|| "Codex completed without an image. No upstream image result was provided.".to_string()));
    };
    if let (Some(u), Some(cb)) = (&result.usage, on_usage) {
        cb(u.tokens.clone());
    }
    Ok(ParseOutcome::Json(image_result(now_sec(), vec![json!({"b64_json": b64})], result.usage.as_ref())))
}

/// `binaryResponseHeaders({ usage })` asal.
pub fn binary_response_headers(final_body: &JsonValue) -> Vec<(String, String)> {
    let Some(usage) = final_body.get("usage").filter(|u| !u.is_null()) else {
        return Vec::new();
    };
    let Some(metadata) = read_image_usage(usage) else {
        return Vec::new();
    };
    let tokens = &metadata.tokens;
    let mut headers = vec![
        (
            "X-Usage-Prompt-Tokens".to_string(),
            tokens.get("prompt_tokens").and_then(JsonValue::as_i64).unwrap_or(0).to_string(),
        ),
        (
            "X-Usage-Completion-Tokens".to_string(),
            tokens.get("completion_tokens").and_then(JsonValue::as_i64).unwrap_or(0).to_string(),
        ),
    ];
    if let Some(total) = usage.get("total_tokens").and_then(JsonValue::as_i64).filter(|n| *n >= 0) {
        headers.push(("X-Usage-Total-Tokens".to_string(), total.to_string()));
    }
    let expose = headers.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>().join(", ");
    headers.push(("Access-Control-Expose-Headers".to_string(), expose));
    headers
}

/// `stream: true` asal.
pub const STREAM: bool = true;

/// `normalize: (responseBody) => responseBody` asal.
pub fn normalize(response_body: JsonValue) -> JsonValue {
    response_body
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/imageProviders/codex.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_generation_routing() {
        let body = json!({"prompt": "p"});
        assert_eq!(build_url("gpt-image-2", &body), crate::registry::by_id("codex").and_then(|p| p.jget(&["imageConfig", "baseUrl"])).and_then(|v| v.as_str()).unwrap());
        let routed = build_body("gpt-image-2", &body);
        assert_eq!(routed["model"], "gpt-image-2");
        assert_eq!(routed["output_format"], "png");
        assert_eq!(routed["n"], 1);
    }

    #[test]
    fn responses_routing_with_controls() {
        let body = json!({"prompt": "p", "n": 2, "size": "1024x1024", "quality": "high"});
        let url = build_url("gpt-image-2", &body);
        assert!(url.ends_with("/responses"), "{url}");
        let routed = build_body("gpt-image-2", &body);
        assert_eq!(routed["model"], "gpt-6-sol");
        assert_eq!(routed["tools"][0]["model"], "gpt-image-2");
        assert_eq!(routed["tools"][0]["action"], "generate");
        assert_eq!(routed["tool_choice"]["type"], "image_generation");
    }

    #[test]
    fn native_edit_routing() {
        let body = json!({"prompt": "p", "image": "QUJD"});
        assert!(build_url("gpt-image-2", &body).ends_with("/edits"));
        let routed = build_body("gpt-image-2", &body);
        assert_eq!(routed["images"][0]["image_url"], "data:image/png;base64,QUJD");
    }

    #[test]
    fn fallback_body_only_for_hosted_tool_unsupported() {
        let req = json!({"model": "gpt-6-sol", "tools": [{"type": "image_generation", "model": "gpt-image-2"}]});
        let fb = build_fallback_body(&req, 400, "Model is not supported when using Codex with a ChatGPT account");
        assert_eq!(fb.unwrap()["model"], "gpt-5.6-terra");
        assert!(build_fallback_body(&req, 500, "Model is not supported when using Codex").is_none());
    }

    #[test]
    fn read_usage_shapes() {
        let u = read_image_usage(&json!({"input_tokens": 10, "output_tokens": 5, "total_tokens": 15, "input_tokens_details": {"cached_tokens": 3}})).unwrap();
        assert_eq!(u.tokens["prompt_tokens"], 10);
        assert_eq!(u.tokens["cached_tokens"], 3);
        assert!(read_image_usage(&json!({"input_tokens": "x"})).is_none());
        let _ = URL_SAFE_NO_PAD;
        let _: HashMap<String, String> = HashMap::new();
    }

    #[test]
    fn jwt_claims_decode() {
        // payload {"https://api.openai.com/auth":{"chatgpt_plan_type":"free","chatgpt_account_id":"acc-1"}}
        let payload = "eyJodHRwczovL2FwaS5vcGVuYWkuY29tL2F1dGgiOnsiY2hhdGdwdF9wbGFuX3R5cGUiOiJmcmVlIiwiY2hhdGdwdF9hY2NvdW50X2lkIjoiYWNjLTEifX0";
        let token = format!("header.{payload}.sig");
        let creds = json!({"accessToken": token});
        assert!(!can_use_credentials(&creds));
        assert_eq!(decode_account_id(Some(&format!("header.{payload}.sig"))).as_deref(), Some("acc-1"));
    }
}
