//! Port dari 9router `open-sse/executors/qoder.js` (1064 baris).
//!
//! `QoderExecutor extends BaseExecutor`: FULL custom execute —
//! envelope `{statusCodeValue, body}` di-unwrap ke OpenAI SSE, COSY signing
//! per-attempt di atas body yang sudah di-`qoderEncodeBody`, model-queue
//! polling (10605/isQueued) dengan status endpoint + timed replays.
//!
//! Mapping nama JS->Rust:
//! `normalizeMessages -> normalize_messages`, `normalizeContent ->
//! normalize_content`, `extractText -> extract_text`,
//! `lastUserText -> last_user_text`, `stableHash -> stable_hash`,
//! `stableChatRecordId -> stable_chat_record_id`, `sleep -> sleep`,
//! `truncate -> truncate`, `buildQoderRequestBody -> build_qoder_request_body`,
//! `isBillingBlock -> is_billing_block`, `peekFirstQoderFrame ->
//! peek_first_qoder_frame`, `wrapQoderSSE -> wrap_qoder_sse`,
//! `QoderExecutor.execute -> execute_custom` (di belakang trait `ChatExecutor`).
//!
//! ponytail (perbedaan yang dipaksa bahasa, upgrade path):
//! - `ExecutorRequest` (chatCore.rs) membawa `abort`
//!   (`CancellationToken`) tetapi tidak membawa `log`/`proxyOptions`/
//!   `uploadFn`: proxyOptions dibaca dari credentials JSON bila ada
//!   (`proxyOptions` field), `uploadFn = None` (attachments memakai
//!   `default_upload_image` internal; token abort tidak sampai ke sana —
//!   signature `shared/qoder` tanpa param abort, titik putus).
//!   `req.abort` diteruskan sebagai `Option<CancellationToken>` ke
//!   `execute_wrapped` -> `execute_custom`: di-race di `sleep` jeda queue
//!   dan dipoll di kepala loop queue dan loop peek; `None` = perilaku lama
//!   persis. `tokio::time::timeout` tetap menggantikan AbortController
//!   connect-timeout per attempt (fetch in-flight tidak di-race).
//! - `reqwest::Response` tidak bisa di-tee/dibaca ulang dari reader asal:
//!   peek pertama + sisa stream di-buffer penuh lalu di-replay sebagai
//!   response baru (pola `commandcode.rs`, `axum::http::Response` ->
//!   `reqwest::Response::from`). Efek samping: respons tertunda penuh;
//!   terminal [DONE] tetap mengakhiri stream tanpa menunggu keepalive.
//! - COSY signature mismatch: `ProxyAwareFetchOptions.body` bertipe `String`
//!   sementara body Qoder berupa byte latin1 hasil `qoder_encode_body`
//!   (semua byte < 128, jadi String valid tanpa kehilangan byte).

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};
use sha2::{Digest, Sha256};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::open_sse_executors::base::{fetch_connect_timeout_ms, BaseExecutor, Headers};
use crate::open_sse_services_qoder_models::{
    get_qoder_model_config, is_qoder_pat, resolve_qoder_credentials, resolve_qoder_models,
};
use crate::open_sse_shared_qoder_attachments::rewrite_qoder_message_attachments;
use crate::open_sse_shared_qoder_constants::{
    get_qoder_static_model_config, qoder_inference_base, QODER_CHAT_SIG_PATH, QODER_CONTEXT_TIER_ENV,
};
use crate::open_sse_shared_qoder_context_tier::{
    apply_qoder_context_tier, resolve_qoder_context_tier, QoderTierOptions,
};
use crate::open_sse_shared_qoder_cosy::{build_cosy_headers, derive_machine_id, CosyCredentials};
use crate::open_sse_shared_qoder_encoding::qoder_encode_body;
use crate::open_sse_shared_qoder_queue::{
    compute_qoder_queue_delay_ms, parse_qoder_queue_info_str, parse_qoder_queue_status_str,
    qoder_queue_max_wait_ms, qoder_queue_status_url, QoderQueueInfo, QoderQueueStatusParams,
};
use crate::open_sse_shared_qoder_sse::QoderSseCoalescer;
use crate::open_sse_translator::concerns_image::encode_data_uri;
use crate::open_sse_utils_sse_constants::SSE_HEADERS;
use crate::open_sse_translator::schema::blocks::{CLAUDE_BLOCK, OPENAI_BLOCK};
use crate::open_sse_utils_proxy_fetch::{
    proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions,
};

/// `SSE_DONE` (utils/sseConstants.js): sumber asal masih stub di tree Rust,
/// nilai persis dipakai lokal (pola `commandcode.rs`).
const SSE_DONE: &str = "data: [DONE]\n\n";

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn psd_str<'a>(credentials: &'a JsonValue, key: &str) -> Option<&'a str> {
    credentials
        .get("providerSpecificData")
        .and_then(|d| d.get(key))
        .and_then(JsonValue::as_str)
}

fn cred_str<'a>(credentials: &'a JsonValue, key: &str) -> Option<&'a str> {
    credentials.get(key).and_then(JsonValue::as_str)
}

fn cosy_creds(credentials: &JsonValue) -> CosyCredentials {
    CosyCredentials {
        user_id: psd_str(credentials, "userId").unwrap_or("").to_string(),
        auth_token: cred_str(credentials, "accessToken").unwrap_or("").to_string(),
        name: cred_str(credentials, "displayName").unwrap_or("").to_string(),
        email: cred_str(credentials, "email").unwrap_or("").to_string(),
        machine_id: {
            let m = psd_str(credentials, "machineId").filter(|s| !s.is_empty());
            match m {
                Some(s) => Some(s.to_string()),
                None => Some(derive_machine_id(Some(psd_str(credentials, "userId").unwrap_or("")))),
            }
        },
    }
}

/// proxyOptions asal dibaca dari credentials JSON bila pemanggil menyematkannya
/// (ExecutorRequest tidak membawa seam proxyOptions).
fn proxy_options_from(credentials: &JsonValue) -> Option<ProxyOptions> {
    let raw = credentials.get("proxyOptions");
    match raw {
        Some(v) if v.is_object() => {
            let mut opts = ProxyOptions::from_json(Some(v));
            // sendOnce asal selalu strictProxy:true untuk inference call.
            opts.strict_proxy = true;
            Some(opts)
        }
        _ => Some(ProxyOptions {
            strict_proxy: true,
            ..Default::default()
        }),
    }
}

fn proxy_options_plain(credentials: &JsonValue) -> Option<ProxyOptions> {
    credentials
        .get("proxyOptions")
        .filter(|v| v.is_object())
        .map(|v| ProxyOptions::from_json(Some(v)))
}

/// Bangun `reqwest::Response` JSON error (pola `commandcode.rs`).
fn json_response(status: u16, value: &JsonValue) -> reqwest::Response {
    let body = serde_json::to_string(value).unwrap_or_default();
    let http_response = axum::http::Response::builder()
        .status(status)
        .header("Content-Type", "application/json")
        .body(body)
        .expect("valid response builder");
    reqwest::Response::from(http_response)
}

fn error_response(status: u16, message: &str) -> reqwest::Response {
    json_response(status, &json!({ "error": { "message": message } }))
}

/// `normalizeMessages(messages)` asal.
pub fn normalize_messages(messages: &JsonValue) -> (Vec<JsonValue>, String) {
    let Some(arr) = messages.as_array() else {
        return (Vec::new(), String::new());
    };
    if arr.is_empty() {
        return (Vec::new(), String::new());
    }
    let mut system_parts: Vec<String> = Vec::new();
    let mut out: Vec<JsonValue> = Vec::new();
    for msg in arr {
        if !msg.is_object() {
            continue;
        }
        if msg.get("role").and_then(JsonValue::as_str) == Some("system") {
            let null_json = JsonValue::Null;
            let text = extract_text(msg.get("content").unwrap_or(&null_json));
            if !text.is_empty() {
                system_parts.push(text);
            }
            continue;
        }
        let mut cloned = msg.clone();
        if let Some(obj) = cloned.as_object_mut() {
            let null_json = JsonValue::Null;
            let content = normalize_content(obj.get("content").unwrap_or(&null_json));
            obj.insert("content".to_string(), content);
        }
        out.push(cloned);
    }
    (out, system_parts.join("\n\n"))
}

/// `normalizeContent(content)` asal.
pub fn normalize_content(content: &JsonValue) -> JsonValue {
    if content.is_null() {
        return JsonValue::String(String::new());
    }
    if let Some(s) = content.as_str() {
        return JsonValue::String(s.to_string());
    }
    let Some(items) = content.as_array() else {
        return JsonValue::String(js_string(content));
    };

    let mut blocks: Vec<JsonValue> = Vec::new();
    let mut text_parts: Vec<String> = Vec::new();
    let mut has_image = false;

    fn push_text(blocks: &mut Vec<JsonValue>, text_parts: &mut Vec<String>, has_image: bool, text: String) {
        if text.is_empty() {
            return;
        }
        if has_image || !blocks.is_empty() {
            blocks.push(json!({ "type": OPENAI_BLOCK::TEXT, "text": text }));
        } else {
            text_parts.push(text);
        }
    }

    let image_url_of = |item: &JsonValue| -> Option<String> {
        match item.get("image_url") {
            Some(JsonValue::String(s)) if !s.is_empty() => Some(s.clone()),
            other => other
                .and_then(|v| v.get("url"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        }
    };

    for item in items {
        if !item.is_object() {
            continue;
        }
        let ty = item.get("type").and_then(JsonValue::as_str).unwrap_or("");
        let image_url = if ty == OPENAI_BLOCK::IMAGE_URL {
            image_url_of(item)
        } else {
            None
        };
        if let Some(url) = image_url {
            blocks.push(json!({
                "type": OPENAI_BLOCK::IMAGE_URL,
                "image_url": { "url": url },
            }));
            has_image = true;
        } else if ty == CLAUDE_BLOCK::IMAGE {
            if let Some(src) = item.get("source") {
                let url = if src.get("type").and_then(JsonValue::as_str) == Some("base64")
                    && src.get("data").and_then(JsonValue::as_str).filter(|s| !s.is_empty()).is_some()
                {
                    let mime = src
                        .get("media_type")
                        .and_then(JsonValue::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("image/png");
                    let data = src.get("data").and_then(JsonValue::as_str).unwrap_or("");
                    Some(encode_data_uri(mime, data))
                } else {
                    src.get("url")
                        .and_then(JsonValue::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                };
                if let Some(url) = url {
                    blocks.push(json!({
                        "type": OPENAI_BLOCK::IMAGE_URL,
                        "image_url": { "url": url },
                    }));
                    has_image = true;
                }
            }
        } else if ty == OPENAI_BLOCK::FILE {
            let name = item
                .get("file")
                .and_then(|f| f.get("filename").or_else(|| f.get("name")))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("file");
            push_text(
                &mut blocks,
                &mut text_parts,
                has_image,
                format!("[file omitted: {name} — Qoder reads documents via its file API, not inlined bytes]"),
            );
        } else if ty == CLAUDE_BLOCK::DOCUMENT {
            let name = item
                .get("title")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("document");
            push_text(
                &mut blocks,
                &mut text_parts,
                has_image,
                format!("[file omitted: {name} — Qoder reads documents via its file API, not inlined bytes]"),
            );
        } else if let Some(text) = item.get("text").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
            push_text(&mut blocks, &mut text_parts, has_image, text.to_string());
        }
    }

    if !has_image {
        return JsonValue::String(text_parts.join("\n"));
    }
    if !text_parts.is_empty() {
        blocks.insert(
            0,
            json!({ "type": OPENAI_BLOCK::TEXT, "text": text_parts.join("\n") }),
        );
    }
    JsonValue::Array(blocks)
}

/// `String(content)` / `String(p ?? "")` untuk non-string (satu baris).
fn js_string(v: &JsonValue) -> String {
    match v {
        JsonValue::Null => "null".to_string(),
        JsonValue::Bool(b) => b.to_string(),
        JsonValue::Number(n) => n.to_string(),
        JsonValue::String(s) => s.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

/// Truthiness JS (`!!v`): null, false, 0, NaN, "" falsy.
fn js_truthy(v: &JsonValue) -> bool {
    match v {
        JsonValue::Null => false,
        JsonValue::Bool(b) => *b,
        JsonValue::Number(n) => n.as_f64().map_or(false, |f| f != 0.0 && !f.is_nan()),
        JsonValue::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// `Number(v)` JS untuk field numerik (number / string numerik / bool).
fn js_to_number(v: &JsonValue) -> f64 {
    match v {
        JsonValue::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        JsonValue::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                0.0
            } else {
                t.parse::<f64>().unwrap_or(f64::NAN)
            }
        }
        JsonValue::Bool(b) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        JsonValue::Null => 0.0,
        _ => f64::NAN,
    }
}

/// Angka JSON gaya JS: bulat -> i64 (tanpa ".0"), selain itu f64.
fn json_number(n: f64) -> JsonValue {
    if n.is_finite() && n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 {
        json!(n as i64)
    } else {
        serde_json::Number::from_f64(n)
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Null)
    }
}

/// `extractText(content)` asal.
pub fn extract_text(content: &JsonValue) -> String {
    if content.is_null() {
        return String::new();
    }
    if let Some(s) = content.as_str() {
        return s.to_string();
    }
    if let Some(items) = content.as_array() {
        let mut parts: Vec<String> = Vec::new();
        for item in items {
            if !item.is_object() {
                continue;
            }
            if item.get("type").and_then(JsonValue::as_str) == Some("text") {
                if let Some(t) = item.get("text").and_then(JsonValue::as_str) {
                    parts.push(t.to_string());
                }
            } else if let Some(t) = item.get("text").and_then(JsonValue::as_str) {
                parts.push(t.to_string());
            }
        }
        return parts.join("\n");
    }
    js_string(content)
}

/// `lastUserText(messages)` asal (atas messages yang sudah dinormalisasi).
fn last_user_text(messages: &[JsonValue]) -> String {
    for m in messages.iter().rev() {
        if m.get("role").and_then(JsonValue::as_str) != Some("user") {
            continue;
        }
        if let Some(s) = m.get("content").and_then(JsonValue::as_str) {
            return s.to_string();
        }
        if m.get("content").map(|c| c.is_array()).unwrap_or(false) {
            return extract_text(m.get("content").unwrap());
        }
    }
    String::new()
}

/// `stableHash(prefix, ...parts)` asal: sha256 hex slice 16.
fn stable_hash(prefix: &str, parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(prefix.as_bytes());
    for p in parts {
        hasher.update(b"\0");
        hasher.update(p.as_bytes());
    }
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
        [..16]
        .to_string()
}

/// `stableChatRecordId(model, messages, tools, maxTokens)` asal.
fn stable_chat_record_id(model: &str, messages: &[JsonValue], tools: Option<&JsonValue>, max_tokens: f64) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"qoder-record\0");
    hasher.update(model.as_bytes());
    for m in messages {
        if !m.is_object() {
            continue;
        }
        if let Some(role) = m.get("role").and_then(JsonValue::as_str) {
            if !role.is_empty() {
                hasher.update(b"\0");
                hasher.update(role.as_bytes());
            }
        }
        match m.get("content") {
            Some(JsonValue::String(s)) if !s.is_empty() => {
                hasher.update(b"\0");
                hasher.update(s.as_bytes());
            }
            Some(JsonValue::Array(_)) => {
                hasher.update(b"\0");
                if let Ok(s) = serde_json::to_string(m.get("content").unwrap()) {
                    hasher.update(s.as_bytes());
                }
            }
            _ => {}
        }
    }
    if let Some(tools) = tools {
        if js_truthy(tools) {
            hasher.update(b"\0");
            if let Ok(s) = serde_json::to_string(tools) {
                hasher.update(s.as_bytes());
            }
        }
    }
    hasher.update(format!("\0mt={}", js_number(max_tokens)).as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()[..16]
        .to_string()
}

/// `sleep(ms, signal)` asal — ponytail: token diteruskan pemanggil
/// sebagai `Option<CancellationToken>`; `Some` di-race terhadap token
/// (`Err("Request aborted")` konstan, pola `base.rs::sleep_or_abort`),
/// `None` = sleep polos. Helper privat dengan satu pemanggil (jeda
/// queue), jadi signature berubah di tempat tanpa varian baru.
async fn sleep(
    ms: i64,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<(), String> {
    if ms <= 0 {
        return Ok(());
    }
    match abort {
        Some(token) => tokio::select! {
            biased;
            _ = token.cancelled() => Err("Request aborted".to_string()),
            _ = tokio::time::sleep(Duration::from_millis(ms as u64)) => Ok(()),
        },
        None => {
            tokio::time::sleep(Duration::from_millis(ms as u64)).await;
            Ok(())
        }
    }
}

/// `truncate(s, n)` asal: `s && s.length > n ? s.slice(0, n) + "..." : s || ""`
/// (panjang/slice JS = code unit UTF-16; untuk BMP identik dengan chars).
fn truncate(s: &str, n: usize) -> String {
    if !s.is_empty() && s.encode_utf16().count() > n {
        let mut out = String::new();
        let mut taken = 0usize;
        for ch in s.chars() {
            let w = ch.len_utf16();
            if taken + w > n {
                break;
            }
            out.push(ch);
            taken += w;
        }
        format!("{out}...")
    } else {
        s.to_string()
    }
}

/// `isBillingBlock(inner)` asal.
pub fn is_billing_block(inner: &str) -> bool {
    if inner.to_lowercase().contains("pricingurl") {
        return true;
    }
    if let Ok(parsed) = serde_json::from_str::<JsonValue>(inner) {
        let code = match parsed.get("code") {
            None | Some(JsonValue::Null) => String::new(),
            Some(v) => js_string(v),
        };
        if code == "110" || code == "112" {
            return true;
        }
    }
    // Legacy exact shape: {"code":"112",...} (regex asal mengizinkan \s).
    let collapsed: String = inner.chars().filter(|c| !c.is_whitespace()).collect();
    collapsed.contains("\"code\":\"112\"")
}

struct BuiltRequest {
    qoder_key: String,
    payload: JsonValue,
    model_config: JsonValue,
}

/// `buildQoderRequestBody({model, body, credentials, log, proxyOptions, signal, uploadFn, region})` asal.
/// ponytail: `signal` tidak diteruskan ke sini (abort dipoll di batas
/// `execute_custom`); `log`/`uploadFn` seams tidak ada di
/// `ExecutorRequest`: uploadFn=None, log -> tracing warn/info bertarget QODER.
pub async fn build_qoder_request_body(
    model: &str,
    body: &JsonValue,
    credentials: &JsonValue,
    region: &str,
) -> Result<BuiltRequest, String> {
    let qoder_key = model
        .strip_prefix("qoder/")
        .unwrap_or(model)
        .to_string();

    let proxy_plain = proxy_options_plain(credentials);
    let proxy_json = credentials.get("proxyOptions").filter(|v| v.is_object()).cloned();

    let mut model_config = get_qoder_model_config(
        Some(credentials),
        &qoder_key,
        proxy_json.as_ref(),
        Some(region),
        false,
    )
    .await;
    if model_config.is_none() {
        // Try a forced refresh once before giving up — the cache may simply
        // not be populated yet on first ever call for this credential.
        let refreshed = resolve_qoder_models(Some(credentials), proxy_json.as_ref(), Some(region), true).await;
        let retried = refreshed
            .as_ref()
            .and_then(|r| r.get("rawConfigs"))
            .and_then(|rc| rc.get(&qoder_key))
            .cloned();
        if let Some(mut cfg) = retried {
            if let Some(obj) = cfg.as_object_mut() {
                obj.insert("key".to_string(), json!(qoder_key));
            }
            model_config = Some(cfg);
        } else {
            // Last resort: a static block for models the per-account catalog omits.
            model_config = get_qoder_static_model_config(&qoder_key);
            if model_config.is_none() {
                return Err(format!(
                    "qoder: model_config for \"{qoder_key}\" not yet known (run a model list fetch or check upstream connectivity)"
                ));
            }
            tracing::info!(target: "QODER", "using static model_config for \"{qoder_key}\" (absent from the account catalog)");
        }
    }
    let model_config = model_config.unwrap_or(JsonValue::Null);

    // Salinan messages (asal memetakan `{...m, content: content.map({...b})}`),
    // lalu rewrite attachments (fail-open: warn, lanjut apa adanya).
    let mut incoming: Vec<JsonValue> = match body.get("messages").and_then(JsonValue::as_array) {
        Some(arr) => arr
            .iter()
            .map(|m| {
                if !m.is_object() {
                    return m.clone();
                }
                let mut cloned = m.clone();
                if let Some(obj) = cloned.as_object_mut() {
                    if let Some(content) = obj.get("content").cloned() {
                        if let Some(items) = content.as_array() {
                            let mapped: Vec<JsonValue> = items
                                .iter()
                                .map(|b| if b.is_object() { b.clone() } else { b.clone() })
                                .collect();
                            obj.insert("content".to_string(), JsonValue::Array(mapped));
                        }
                    }
                }
                cloned
            })
            .collect(),
        None => Vec::new(),
    };

    {
        let warn = std::sync::Arc::new(|msg: &str| {
            tracing::warn!(target: "QODER", "{msg}");
        }) as std::sync::Arc<dyn Fn(&str) + Send + Sync>;
        // ponytail: uploadFn seam tidak ada di ExecutorRequest -> None;
        // attachments memakai default_upload_image internal.
        rewrite_qoder_message_attachments(
            &mut incoming,
            credentials.clone(),
            proxy_plain,
            warn,
            None,
        )
        .await;
    }

    let incoming_json = JsonValue::Array(incoming.clone());
    let (messages, system_text) = normalize_messages(&incoming_json);
    let tools = body.get("tools").cloned();
    let is_reasoning = model_config
        .get("is_reasoning")
        .map(js_truthy)
        .unwrap_or(false);
    let max_output_tokens = model_config
        .get("max_output_tokens")
        .map(js_to_number)
        .unwrap_or(f64::NAN);

    let mut max_tokens: f64 = 32_768.0;
    if max_output_tokens > 0.0 {
        max_tokens = max_output_tokens;
    }
    if let Some(n) = body.get("max_tokens").filter(|v| v.is_number()) {
        let n = js_to_number(n);
        if n > 0.0 && n < max_tokens {
            max_tokens = n;
        }
    }
    if let Some(n) = body.get("max_completion_tokens").filter(|v| v.is_number()) {
        let n = js_to_number(n);
        if n > 0.0 && n < max_tokens {
            max_tokens = n;
        }
    }

    let last_user = last_user_text(&messages);
    let user_id = psd_str(credentials, "userId").unwrap_or("");
    let session_id = stable_hash("qoder-session", &[user_id, &qoder_key]);
    let record_id = stable_chat_record_id(&qoder_key, &messages, tools.as_ref(), max_tokens);

    // Context-window tier (200K/400K/1M)
    let prompt = json!({
        "system": system_text,
        "messages": messages,
        "tools": tools.clone().unwrap_or(JsonValue::Null),
    });
    let preference = std::env::var(QODER_CONTEXT_TIER_ENV).ok();
    let tier_choice = resolve_qoder_context_tier(
        Some(&model_config),
        Some(&prompt),
        Some(&QoderTierOptions {
            preference,
            headroom: None,
        }),
    );
    if let Some(choice) = &tier_choice {
        tracing::info!(
            target: "QODER",
            "context tier {} ({} tokens, {}) for ~{} prompt tokens",
            choice.tier.name,
            choice.tier.token_count,
            choice.reason,
            choice.estimated_tokens
        );
    }

    let mut payload = json!({
        "request_id": uuid::Uuid::new_v4().to_string(),
        "request_set_id": record_id,
        "chat_record_id": record_id,
        "session_id": session_id,
        "stream": true,
        "chat_task": "FREE_INPUT",
        "is_reply": true,
        "is_retry": false,
        "source": 1,
        "version": "3",
        "session_type": "qodercli",
        "agent_id": "agent_common",
        "task_id": "common",
        "code_language": "",
        "chat_prompt": "",
        "image_urls": JsonValue::Null,
        "aliyun_user_type": "",
        "system": system_text,
        "messages": messages,
        "tools": match &tools {
            Some(JsonValue::Array(_)) => tools.clone().unwrap(),
            _ => JsonValue::Array(Vec::new()),
        },
        "parameters": { "max_tokens": json_number(max_tokens) },
        "chat_context": {
            "chatPrompt": "",
            "imageUrls": JsonValue::Null,
            "extra": {
                "context": [],
                "modelConfig": { "key": qoder_key, "is_reasoning": is_reasoning },
                "originalContent": last_user,
            },
            "features": [],
            "text": last_user,
        },
        "model_config": model_config.clone(),
        "business": {
            "product": "cli",
            "version": "1.0.0",
            "type": "agent",
            "stage": "start",
            "id": uuid::Uuid::new_v4().to_string(),
            "name": truncate(&last_user, 30),
            "begin_at": now_ms() as u64,
        },
    });
    if let Some(choice) = &tier_choice {
        apply_qoder_context_tier(&mut payload, Some(&choice.tier));
    }

    Ok(BuiltRequest {
        qoder_key,
        payload,
        model_config,
    })
}

struct PeekResult {
    is_error: bool,
    is_billing: bool,
    status_val: f64,
    message: String,
    consumed: String,
    upstream_done: bool,
}

/// `peekFirstQoderFrame` asal atas teks yang sudah di-buffer penuh
/// (asal membaca per chunk dari reader; hasil peek yang sama atas teks sama).
/// Token abort dipoll di kepala loop scan; cancelled ->
/// `Err("Request aborted")` konstan, `None` = perilaku lama persis.
fn peek_first_qoder_frame(
    text: &str,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<PeekResult, String> {
    let mut offset = 0usize;
    loop {
        if abort.as_ref().map_or(false, |t| t.is_cancelled()) {
            return Err("Request aborted".to_string());
        }
        if offset >= text.len() {
            return Ok(PeekResult {
                is_error: false,
                is_billing: false,
                status_val: 200.0,
                message: String::new(),
                consumed: text.to_string(),
                upstream_done: true,
            });
        }
        let nl = text[offset..].find('\n').map(|i| offset + i);
        let (line_end, next_offset) = match nl {
            Some(n) => (n, n + 1),
            None => (text.len(), text.len()),
        };
        let raw_line = &text[offset..line_end];
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line).trim();
        offset = next_offset;
        if !line.starts_with("data:") {
            continue;
        }
        let data = line[5..].trim_start();
        if data == "[DONE]" {
            return Ok(PeekResult {
                is_error: false,
                is_billing: false,
                status_val: 200.0,
                message: String::new(),
                consumed: text.to_string(),
                upstream_done: false,
            });
        }
        let envelope: JsonValue = match serde_json::from_str(data) {
            Ok(v) => v,
            Err(_) => {
                return Ok(PeekResult {
                    is_error: false,
                    is_billing: false,
                    status_val: 200.0,
                    message: String::new(),
                    consumed: text.to_string(),
                    upstream_done: false,
                });
            }
        };
        let status_val = envelope
            .get("statusCodeValue")
            .map(js_to_number)
            .unwrap_or(f64::NAN);
        let status_val = if status_val.is_nan() { 200.0 } else { status_val };
        let inner = match envelope.get("body") {
            Some(JsonValue::String(s)) => s.clone(),
            Some(v) if !v.is_null() => serde_json::to_string(v).unwrap_or_default(),
            _ => String::new(),
        };
        if status_val != 200.0 {
            let message = if inner.is_empty() {
                format!("upstream status {}", js_number(status_val))
            } else {
                inner.clone()
            };
            return Ok(PeekResult {
                is_error: true,
                is_billing: is_billing_block(&inner),
                status_val,
                message,
                consumed: String::new(),
                upstream_done: false,
            });
        }
        return Ok(PeekResult {
            is_error: false,
            is_billing: false,
            status_val,
            message: String::new(),
            consumed: text.to_string(),
            upstream_done: false,
        });
    }
}

/// Format angka JS (`${statusVal}`): bilangan bulat tanpa desimal.
fn js_number(n: f64) -> String {
    if n.fract() == 0.0 && n.is_finite() {
        (n as i64).to_string()
    } else {
        n.to_string()
    }
}

/// Proses satu baris SSE yang sudah diekstrak (tanpa newline) — padanan
/// `processLine` asal; byte output ditambahkan ke `out`.
fn process_line(line: &str, model: &str, coalescer: &mut QoderSseCoalescer, out: &mut Vec<u8>, done_emitted: &mut bool) {
    let trimmed = line.strip_suffix('\r').unwrap_or(line).trim();
    if trimmed.is_empty() {
        return;
    }
    if !trimmed.starts_with("data:") {
        return;
    }
    if *done_emitted {
        return;
    }
    let data = trimmed[5..].trim_start();
    if data == "[DONE]" {
        let flushed = coalescer.flush();
        out.extend_from_slice(&flushed);
        if coalescer.done_emitted() {
            *done_emitted = true;
        }
        return;
    }
    let envelope: JsonValue = match serde_json::from_str(data) {
        Ok(v) => v,
        Err(_) => return,
    };
    let status_val = envelope
        .get("statusCodeValue")
        .map(js_to_number)
        .unwrap_or(f64::NAN);
    let status_val = if status_val != 0.0 && !status_val.is_nan() {
        status_val
    } else {
        200.0
    };
    let inner = match envelope.get("body") {
        Some(JsonValue::String(s)) => s.clone(),
        Some(v) if !v.is_null() => serde_json::to_string(v).unwrap_or_default(),
        _ => String::new(),
    };
    if status_val != 200.0 {
        // Always visible: error envelopes are rare and worth one stderr line.
        eprintln!(
            "[QODER] error envelope status={} statusType={} bodyType={} body={}",
            js_number(status_val),
            js_type_name(envelope.get("statusCodeValue")),
            js_type_name(envelope.get("body")),
            truncate(&inner, 300)
        );
        if is_billing_block(&inner) {
            // Billing/quota envelope at any stream position (peek only covers
            // the first frame): emit a structured error chunk.
            let err_obj = json!({
                "error": {
                    "message": if inner.is_empty() {
                        format!("qoder billing block ({})", js_number(status_val))
                    } else {
                        inner.clone()
                    },
                    "code": "qoder_billing_block",
                    "status": 403,
                    "type": "quota_error",
                },
            });
            out.extend_from_slice(format!("data: {}\n\n", serde_json::to_string(&err_obj).unwrap_or_default()).as_bytes());
            out.extend_from_slice(SSE_DONE.as_bytes());
            *done_emitted = true;
            return;
        }
        let msg = if inner.is_empty() {
            format!("upstream status {}", js_number(status_val))
        } else {
            inner.clone()
        };
        let err_chunk = json!({
            "id": format!("qoder-error-{}", now_ms()),
            "object": "chat.completion.chunk",
            "created": (now_ms() / 1000) as u64,
            "model": model,
            "choices": [{
                "index": 0,
                "delta": { "content": format!("\n[qoder error {status}: {msg_trunc}]", status = js_number(status_val), msg_trunc = truncate(&msg, 200)) },
                "finish_reason": "stop",
            }],
        });
        out.extend_from_slice(format!("data: {}\n\n", serde_json::to_string(&err_chunk).unwrap_or_default()).as_bytes());
        out.extend_from_slice(SSE_DONE.as_bytes());
        *done_emitted = true;
        return;
    }
    if inner.is_empty() {
        return;
    }
    let inner_value = JsonValue::String(inner);
    let (bytes, _terminal) = coalescer.handle_inner(Some(&inner_value));
    out.extend_from_slice(&bytes);
    if coalescer.done_emitted() {
        *done_emitted = true;
    }
}

/// `typeof v` JS (untuk log error envelope asal).
fn js_type_name(v: Option<&JsonValue>) -> &'static str {
    match v {
        None | Some(JsonValue::Null) => "undefined",
        Some(JsonValue::Bool(_)) => "boolean",
        Some(JsonValue::Number(_)) => "number",
        Some(JsonValue::String(_)) => "string",
        Some(JsonValue::Array(_)) => "object",
        Some(JsonValue::Object(_)) => "object",
    }
}

/// `wrapQoderSSE(response, model, log)` asal atas response yang sudah di-buffer.
/// ponytail: upstream sudah dibaca penuh pemanggil (lihat header modul);
/// proses baris-pertama-error / coalescer sama persis atas teks yang sama.
pub fn wrap_qoder_sse(text: &str, status: u16, model: &str) -> reqwest::Response {
    // ponytail: tokenless — jalur execute mem-poll abort pada peek-nya
    // sendiri (execute_custom) dan mempropagasi Err sebelum sampai sini.
    let peek = match peek_first_qoder_frame(text, &None) {
        Ok(p) => p,
        Err(e) => return error_response(499, &e),
    };
    if peek.is_error {
        let status_code = error_status_code(peek.is_billing, peek.status_val);
        return json_response(
            status_code,
            &json!({ "error": { "message": peek.message, "code": json_number(peek.status_val) } }),
        );
    }

    let mut coalescer = QoderSseCoalescer::new(model.to_string(), SSE_DONE.to_string());
    let mut out: Vec<u8> = Vec::new();
    let mut done_emitted = false;

    let mut buffer = peek.consumed.clone();
    while let Some(nl) = buffer.find('\n') {
        let line = buffer[..nl].to_string();
        buffer = buffer[nl + 1..].to_string();
        process_line(&line, model, &mut coalescer, &mut out, &mut done_emitted);
        if done_emitted {
            break;
        }
    }
    if !done_emitted && !buffer.is_empty() {
        process_line(&buffer.clone(), model, &mut coalescer, &mut out, &mut done_emitted);
    }
    if !done_emitted {
        let flushed = coalescer.flush();
        out.extend_from_slice(&flushed);
        done_emitted = true;
    }

    rebuild_sse_response(status, out)
}

fn error_status_code(is_billing: bool, status_val: f64) -> u16 {
    if is_billing {
        return 403;
    }
    if status_val.fract() == 0.0 && (400.0..=599.0).contains(&status_val) {
        status_val as u16
    } else {
        502
    }
}

fn rebuild_sse_response(status: u16, body: Vec<u8>) -> reqwest::Response {
    let mut builder = axum::http::Response::builder()
        .status(status)
        .header("Content-Type", "text/event-stream")
        .header("Cache-Control", "no-cache");
    for (name, value) in SSE_HEADERS {
        builder = builder.header(*name, *value);
    }
    let http_response = builder
        .body(axum::body::Bytes::from(body))
        .expect("valid response builder");
    reqwest::Response::from(http_response)
}

/// `QoderExecutor` (qoder.js) — `BaseExecutor("qoder", PROVIDERS.qoder)`.
#[derive(Clone)]
pub struct QoderExecutor {
    pub base: BaseExecutor,
    pub region: String,
}

impl QoderExecutor {
    /// `constructor(provider = "qoder")`: region `qoder-cn` -> `"cn"`, lain `"intl"`.
    pub fn new(provider: &str) -> Self {
        let config = crate::registry::by_id(provider)
            .and_then(|d| d.transport())
            .map(crate::open_sse_executors::default_executor::registry_value_to_json);
        QoderExecutor {
            base: BaseExecutor::new(provider, config),
            region: if provider == "qoder-cn" { "cn".to_string() } else { "intl".to_string() },
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `buildUrl(credentials)` asal.
    pub fn build_url(&self, credentials: &JsonValue) -> String {
        format!(
            "{}/algo{}?FetchKeys=llm_model_result&AgentId=agent_common&Encode=1",
            qoder_inference_base(Some(credentials), Some(&self.region)),
            QODER_CHAT_SIG_PATH
        )
    }

    /// `refreshCredentials()` asal: device tokens tidak refresh via OAuth.
    pub fn refresh_credentials(&self) -> Option<JsonValue> {
        None
    }

    /// `needsRefresh()` asal.
    pub fn needs_refresh(&self) -> bool {
        false
    }

    /// `execute({model, body, stream, credentials, signal, log, proxyOptions})` asal
    /// (FULL custom). Mengembalikan response untuk trait `ChatExecutor`.
    /// `signal` asal diteruskan pemanggil sebagai `abort` (`req.abort`).
    async fn execute_custom(
        &self,
        model: &str,
        body: &JsonValue,
        credentials_in: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        if abort.as_ref().map_or(false, |t| t.is_cancelled()) {
            return Err("Request aborted".to_string());
        }
        let mut credentials = credentials_in.clone();

        // PAT (pt-...) → exchange for short-lived job token + resolve userId.
        let raw_token: Option<String> = cred_str(&credentials, "apiKey")
            .or_else(|| cred_str(&credentials, "accessToken"))
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if is_qoder_pat(raw_token.as_deref()) {
            let proxy_json = credentials.get("proxyOptions").filter(|v| v.is_object()).cloned();
            match resolve_qoder_credentials(Some(&credentials), proxy_json.as_ref(), Some(&self.region)).await {
                Ok(Some(next)) => credentials = next,
                Ok(None) => {}
                Err(err) => {
                    tracing::error!(target: "QODER", "PAT exchange failed: {err}");
                    return Ok(error_response(401, &format!("qoder PAT exchange failed: {err}")));
                }
            }
        }

        let url = self.build_url(&credentials);
        if psd_str(&credentials, "userId").map(|s| s.is_empty()).unwrap_or(true) {
            return Ok(error_response(
                401,
                "qoder credential is missing userId; reconnect the account",
            ));
        }
        if cred_str(&credentials, "accessToken").map(|s| s.is_empty()).unwrap_or(true) {
            return Ok(error_response(
                401,
                "qoder credential is missing accessToken; reconnect the account",
            ));
        }

        let built = match build_qoder_request_body(model, body, &credentials, &self.region).await {
            Ok(b) => b,
            Err(err) => return Ok(error_response(400, &err)),
        };
        let qoder_key = built.qoder_key.clone();
        let payload = built.payload.clone();

        // Satu signed attempt (asal `sendOnce` closure): COSY ditandatangani
        // ulang per attempt di atas body ter-encode attempt tersebut.
        let send_once = |attempt_payload: &JsonValue| {
            let credentials = credentials.clone();
            let url = url.clone();
            let qoder_key = qoder_key.clone();
            let base = self.base.clone();
            let attempt_payload = attempt_payload.clone();
            async move {
                let attempt_plain = serde_json::to_string(&attempt_payload).unwrap_or_default();
                let attempt_encoded = qoder_encode_body(attempt_plain.as_bytes());
                // ponytail: ProxyAwareFetchOptions.body: String — byte latin1
                // hasil encode semua < 128, jadi round-trip String identik.
                let attempt_headers = match build_cosy_headers(
                    attempt_encoded.as_bytes(),
                    &url,
                    &cosy_creds(&credentials),
                    None,
                ) {
                    Ok(h) => h,
                    Err(err) => {
                        return Ok::<reqwest::Response, String>(error_response(
                            401,
                            &format!("qoder cosy signing failed: {err}"),
                        ))
                    }
                };
                let model_source = attempt_payload
                    .get("model_config")
                    .and_then(|c| c.get("source"))
                    .and_then(JsonValue::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("system");
                let mut headers = Headers::new();
                headers.set("Content-Type", "application/json");
                headers.set("Accept", "text/event-stream");
                headers.set("Cache-Control", "no-cache");
                headers.set("X-Model-Key", &qoder_key);
                headers.set("X-Model-Source", model_source);
                headers.set("Accept-Encoding", "identity");
                headers.assign(&attempt_headers);

                // ponytail: AbortController connect-timeout asal ->
                // tokio::time::timeout; urutan timeout tidak berubah —
                // token abort hanya dipoll sebelum attempt (kepala loop
                // queue) dan saat sleep, tidak di-merge ke fetch ini.
                let timeout_ms = base
                    .cfg("timeoutMs")
                    .and_then(JsonValue::as_u64)
                    .filter(|n| *n > 0)
                    .unwrap_or_else(fetch_connect_timeout_ms);
                let proxy_opts = proxy_options_from(&credentials);
                let opts = ProxyAwareFetchOptions {
                    method: Some("POST".to_string()),
                    headers,
                    body: Some(attempt_encoded.into_bytes()),
                    ..Default::default()
                };
                let send = proxy_aware_fetch(&url, &opts, proxy_opts.as_ref());
                match tokio::time::timeout(Duration::from_millis(timeout_ms), send).await {
                    Ok(Ok(response)) => Ok(response),
                    Ok(Err(err)) => Err(err),
                    Err(_) => Err("fetch connect timeout".to_string()),
                }
            }
        };

        // Queue polling (asal fetchQueueStatus closure): kosongkan body GET.
        let fetch_queue_status = |model_key: &str,
                                  queue_type: Option<&str>,
                                  request_set_id: &str,
                                  request_id: &str,
                                  session_id: &str| {
            let credentials = credentials.clone();
            let region = self.region.clone();
            let model_key = model_key.to_string();
            let queue_type = queue_type.map(str::to_string);
            let request_set_id = request_set_id.to_string();
            let request_id = request_id.to_string();
            let session_id = session_id.to_string();
            async move {
                let status_url = qoder_queue_status_url(
                    qoder_inference_base(Some(&credentials), Some(&region)),
                    &QoderQueueStatusParams {
                        request_set_id: Some(request_set_id),
                        model_key: Some(model_key),
                        queue_type,
                    },
                );
                let cosy = match build_cosy_headers(b"", &status_url, &cosy_creds(&credentials), None) {
                    Ok(h) => h,
                    Err(_) => return (false, None),
                };
                let mut headers = Headers::new();
                headers.set("Accept", "application/json");
                headers.set("Accept-Encoding", "identity");
                headers.set("X-Request-ID", &request_id);
                headers.set("X-Session-ID", &session_id);
                headers.assign(&cosy);
                let opts = ProxyAwareFetchOptions {
                    method: Some("GET".to_string()),
                    headers,
                    body: None,
                    ..Default::default()
                };
                let plain_proxy = proxy_options_plain(&credentials);
                let resp = match proxy_aware_fetch(&status_url, &opts, plain_proxy.as_ref()).await {
                    Ok(r) => r,
                    Err(_) => return (false, None),
                };
                if !resp.status().is_success() {
                    return (false, None);
                }
                let text = resp.text().await.unwrap_or_default();
                match parse_qoder_queue_status_str(&text) {
                    Some(info) => (true, Some(info)),
                    None => (false, None),
                }
            }
        };

        let max_queue_wait_ms = qoder_queue_max_wait_ms();
        let wait_started_at = now_ms();
        let mut last_queue_info: Option<QoderQueueInfo> = None;
        let mut status_polls_enabled = true;
        // Guards the "status says ready" fast path: one free replay, then stop
        // believing an endpoint that has already been contradicted.
        let mut ready_replay_used = false;
        // The queue is keyed by request_set_id, and qodercli keeps ONE request_id
        // for the whole recovery. A fresh id per replay makes the status poll look
        // at a queue entry nobody is waiting on, so it reports queued forever.
        let mut attempt_payload = payload;

        loop {
            if abort.as_ref().map_or(false, |t| t.is_cancelled()) {
                return Err("Request aborted".to_string());
            }
            let sent = send_once(&attempt_payload).await?;
            if !sent.status().is_success() {
                // Pass error response through unchanged so chatCore can capture it.
                return Ok(sent);
            }

            // Peek the first frame without consuming the stream: a queued model
            // announces itself there.
            // ponytail: reqwest::Response tidak bisa dibaca ulang — body
            // dibaca penuh sekali (buffered), peek atas teks yang sama.
            let status = sent.status().as_u16();
            let text = sent.text().await.unwrap_or_default();
            let peek = peek_first_qoder_frame(&text, &abort)?;

            let queue_info = if peek.is_error {
                parse_qoder_queue_info_str(&peek.message)
            } else {
                None
            };

            let Some(queue_info) = queue_info else {
                if peek.is_error {
                    // A first-frame error is a genuine failure (billing block,
                    // upstream error) — surface it so chatCore can fall back.
                    let status_code = error_status_code(peek.is_billing, peek.status_val);
                    let message = if peek.message.is_empty() {
                        "qoder upstream error".to_string()
                    } else {
                        peek.message.clone()
                    };
                    return Ok(json_response(
                        status_code,
                        &json!({ "error": { "message": message, "code": json_number(peek.status_val) } }),
                    ));
                }
                // Clean stream: replay consumed bytes + wrap envelope -> plain SSE.
                let label = format!("{}/{qoder_key}", self.base.provider);
                return Ok(wrap_qoder_sse(&text, status, &label));
            };

            last_queue_info = Some(queue_info.clone());
            let waited_ms = now_ms().saturating_sub(wait_started_at) as f64;
            if waited_ms >= max_queue_wait_ms {
                let waited_s = (waited_ms / 1000.0).round() as i64;
                tracing::warn!(
                    target: "QODER",
                    "model queue wait timed out after {waited_s}s for {}/{qoder_key} (queueType={}, waitTime={}s)",
                    self.base.provider,
                    last_queue_info.as_ref().and_then(|i| i.queue_type.as_deref()).unwrap_or("?"),
                    last_queue_info
                        .as_ref()
                        .and_then(|i| i.wait_time)
                        .map(js_number)
                        .unwrap_or_else(|| "?".to_string())
                );
                let budget_resp = json_response(
                    503,
                    &json!({
                        "error": {
                            "message": format!(
                                "qoder model \"{qoder_key}\" is still queued after {waited_s}s (queueType={}); retry shortly",
                                last_queue_info.as_ref().and_then(|i| i.queue_type.as_deref()).unwrap_or("?")
                            ),
                            "code": "qoder_model_queued",
                            "type": "rate_limit_error",
                        },
                    }),
                );
                return Ok(budget_resp);
            }

            let mut delay_ms = compute_qoder_queue_delay_ms(Some(&queue_info), false);

            if status_polls_enabled {
                let request_set_id = attempt_payload
                    .get("request_set_id")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .to_string();
                let request_id = attempt_payload
                    .get("request_id")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .to_string();
                let session_id = attempt_payload
                    .get("session_id")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .to_string();
                let (endpoint_ok, polled_info) = fetch_queue_status(
                    queue_info.model_key.as_deref().unwrap_or(&qoder_key),
                    queue_info.queue_type.as_deref(),
                    &request_set_id,
                    &request_id,
                    &session_id,
                )
                .await;
                if !endpoint_ok {
                    // No usable status endpoint — keep the old timed-replay behaviour.
                    status_polls_enabled = false;
                } else if let Some(info) = polled_info {
                    if !info.is_queued {
                        // The status endpoint says ready... Replay once, and if
                        // refused too, stop trusting the endpoint.
                        if ready_replay_used {
                            status_polls_enabled = false;
                            tracing::info!(
                                target: "QODER",
                                "queue status claims ready but \"{qoder_key}\" is still refused; falling back to timed replays"
                            );
                        } else {
                            ready_replay_used = true;
                            tracing::info!(
                                target: "QODER",
                                "model \"{qoder_key}\" reported ready (queueType={}); replaying",
                                info.queue_type.as_deref().unwrap_or("?")
                            );
                            delay_ms = 0;
                        }
                    } else {
                        delay_ms = compute_qoder_queue_delay_ms(Some(&queue_info_from_status(&info)), true);
                        tracing::info!(
                            target: "QODER",
                            "model \"{qoder_key}\" still queued (queueType={}, queueCount={}); rechecking in {}s",
                            info.queue_type.as_deref().unwrap_or("?"),
                            info.queue_count.map(js_number).unwrap_or_else(|| "?".to_string()),
                            (delay_ms as f64 / 1000.0).round() as i64
                        );
                    }
                }
            }

            if delay_ms > 0 {
                sleep(delay_ms, &abort).await?;
            }
        }
    }

    /// `execute` + `wrapQoderSSE` (label = `${provider}/${qoderKey}` asal di
    /// pemanggil peek; coalescer memakai model label yang sama).
    pub async fn execute_wrapped(
        &self,
        model: &str,
        body: &JsonValue,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        self.execute_custom(model, body, credentials, abort).await
    }
}

/// Petakan `QoderQueueStatus` -> info untuk `compute_qoder_queue_delay_ms`
/// (asal meneruskan object status yang sama ke fungsi itu).
fn queue_info_from_status(s: &crate::open_sse_shared_qoder_queue::QoderQueueStatus) -> QoderQueueInfo {
    QoderQueueInfo {
        code: None,
        sub_code: None,
        is_queued: Some(s.is_queued),
        model_key: s.model_key.clone(),
        queue_type: s.queue_type.clone(),
        queue_count: s.queue_count,
        service_available: s.service_available,
        retry_after_seconds: s.retry_after_seconds,
        wait_time: s.wait_time,
    }
}

impl Default for QoderExecutor {
    fn default() -> Self {
        QoderExecutor::new("qoder")
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for QoderExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_custom(&req.model, &req.body, &req.credentials, Some(req.abort.clone())).await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_custom(&req.model, &req.body, &req.credentials, Some(req.abort.clone())).await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/qoder.js"
}
