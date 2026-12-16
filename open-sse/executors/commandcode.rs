//! Port dari 9router `open-sse/executors/commandcode.js` (320 baris).
//!
//! `CommandCodeExecutor extends BaseExecutor("commandcode")`:
//! - `transformRequest`: paksa `stream=true` (`body.params.stream` bila
//!   `params` ada, selain itu `body.stream`).
//! - `buildHeaders`: `buildCommandCodeHeaders` (shared/commandCodeHeaders.rs).
//! - `execute`: `super.execute` lalu `inspectAndWrapCommandCodeResponse` —
//!   baca awal stream NDJSON untuk deteksi error event, replay chunk yang
//!   sudah dibaca, lalu wrap NDJSON -> SSE OpenAI. Retry 2x pada status
//!   502/503/504 hasil wrap dengan backoff 1s*(attempt+1).
//! - `parseError`: port 1:1.
//!
//! ponytail (perbedaan yang dipaksa bahasa, upgrade path):
//! - `reqwest::Response` tidak bisa di-tee/dibaca ulang dari reader asal.
//!   `inspect_and_wrap` membaca SELURUH body upstream ke memori (setara
//!   pola `capture_signed_thinking` di claude.rs), mendeteksi error dengan
//!   logika persis asal atas teks yang sama, lalu me-replay SSE hasil wrap
//!   sebagai response baru. Efek samping: streaming tertunda sampai upstream
//!   selesai; chatCore hilir sudah mem-buffer. Bila body bisa di-clone
//!   streaming, ganti dengan replay chunk bertahap.
//! - Event `error` di tengah stream (setelah event konten pertama) tetap
//!   diwrap menjadi error response oleh deteksi awal asal hanya bila muncul
//!   sebelum konten; event error sesudahnya diteruskan ke translator
//!   commandcode-to-openai yang panic dengan pesan asal — di sini diteruskan
//!   sebagai chunk apa adanya (wrap hanya memetakan line via translator;
//!   translator error event melempar). Lihat header translator tersebut.
//! - Deklarasi crate-root: `open_sse_shared_command_code_headers` BELUM
//!   terdaftar di `src/main.rs`; dideklarasikan SATU tempat di tree-root
//!   `executors/index.rs` sebagai `crate::open_sse_shared_command_code_headers`
//!   (koordinator hoist ke main.rs).

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use super::base::{credential_str, BaseExecutor, ExecuteArgs, Headers};
use super::default_executor::registry_value_to_json;

// ponytail: deklarasi lokal SATU tempat ada di executors/index.rs (tree-root):
// `crate::open_sse_shared_command_code_headers`. Koordinator hoist ke
// src/main.rs sebagai `crate::open_sse_shared_command_code_headers`.

/// `SSE_DONE` (utils/sseConstants.js): sumber asal masih stub di tree Rust,
/// nilai persis asal dipakai lokal.
const SSE_DONE: &str = "data: [DONE]\n\n";

/// `CommandCodeExecutor` (commandcode.js) — `BaseExecutor("commandcode")`.
#[derive(Clone)]
pub struct CommandCodeExecutor {
    pub base: BaseExecutor,
}

impl CommandCodeExecutor {
    /// `constructor()`: `super("commandcode", PROVIDERS.commandcode)`.
    pub fn new() -> Self {
        let config = crate::registry::by_id("commandcode")
            .and_then(|d| d.transport())
            .map(registry_value_to_json);
        CommandCodeExecutor {
            base: BaseExecutor::new("commandcode", config),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `transformRequest(model, body, stream, credentials)` — port 1:1:
    /// `body?.params` truthy -> `params.stream = true`, selain itu
    /// `body.stream = true`; body non-object -> `body || {}`.
    pub fn transform_request(
        &self,
        _model: &str,
        body: &JsonValue,
        _stream: bool,
        _credentials: &JsonValue,
    ) -> JsonValue {
        if !body.is_object() {
            return if matches!(body, JsonValue::Null) {
                json!({})
            } else {
                body.clone()
            };
        }
        let mut next = body.clone();
        if let Some(obj) = next.as_object_mut() {
            if obj.get("params").is_some_and(|p| !p.is_null()) {
                if let Some(params) = obj.get_mut("params").and_then(JsonValue::as_object_mut) {
                    params.insert("stream".to_string(), JsonValue::Bool(true));
                }
            } else {
                obj.insert("stream".to_string(), JsonValue::Bool(true));
            }
        }
        next
    }

    /// `buildHeaders(credentials, stream = true, url, model, transformedBody)`
    /// — port 1:1 ke `buildCommandCodeHeaders` shared.
    pub fn build_headers(
        &self,
        credentials: &JsonValue,
        stream: bool,
        _url: &str,
        _model: &str,
        transformed_body: &JsonValue,
    ) -> Headers {
        let api_key = credential_str(credentials, "apiKey")
            .or_else(|| credential_str(credentials, "accessToken"));
        let session_id = transformed_body
            .get("threadId")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty());
        crate::open_sse_shared_command_code_headers::build_command_code_headers(
            api_key,
            session_id,
            if stream { Some("text/event-stream") } else { None },
        )
    }

    /// `parseError(response, bodyText)` — port 1:1 atas (status, bodyText).
    /// `response.statusText` asal tidak tersedia di signature ini; bila body
    /// kosong dan pesan parse kosong, fallback tetap `CommandCode upstream error: {status}`.
    pub fn parse_error(status: u16, body_text: &str) -> JsonValue {
        let parsed: JsonValue = serde_json::from_str(body_text).unwrap_or(json!({}));
        let err_obj = parsed.get("error").filter(|e| !e.is_null()).unwrap_or(&parsed);
        let msg = err_obj
            .get("message")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| parsed.get("message").and_then(JsonValue::as_str).filter(|s| !s.is_empty()))
            .map(str::to_string)
            .unwrap_or_else(|| body_text.to_string());
        let status_from_body = err_obj
            .get("code")
            .and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f as u64)))
            .or_else(|| {
                err_obj
                    .get("statusCode")
                    .and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f as u64)))
            });
        let status = status_from_body
            .filter(|n| *n > 0)
            .map(|n| n as u16)
            .unwrap_or(status);
        json!({
            "status": status,
            "message": if msg.is_empty() {
                format!("CommandCode upstream error: {status}")
            } else {
                msg
            },
        })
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
                ExecuteArgs {
                    model,
                    body,
                    stream,
                    credentials,
                    provider_overrides: None,
                    abort,
                },
                {
                    let me = me.clone();
                    move |_m, _s, idx, _c| {
                        me.base
                            .build_url(_m, _s, idx, _c)
                            .or_else(|_| Ok("https://api.commandcode.ai/alpha/generate".to_string()))
                    }
                },
                {
                    let me = me.clone();
                    move |c, s, url, m, b| Ok(me.build_headers(c, s, url, m, b))
                },
                {
                    let me = me.clone();
                    move |m, b, s, c| me.transform_request(m, b, s, c)
                },
            )
            .await?;
        Ok(result.response)
    }

    /// `execute(opts)` asal: `super.execute` + `inspectAndWrap`, retry 2x
    /// pada status wrap 502/503/504 dengan jeda 1s*(attempt+1).
    async fn execute_wrapped(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        let max_retries = 2u32;
        let mut attempt = 0u32;
        loop {
            let response = self.execute_once(model, body, stream, credentials, abort.clone()).await?;
            let ok = response.status().is_success();
            if !ok {
                return Ok(response);
            }
            let wrapped = inspect_and_wrap_command_code_response(response, model).await;
            let status = wrapped.status().as_u16();
            if attempt < max_retries && matches!(status, 502 | 503 | 504) {
                tracing::debug!(target: "RETRY", "CommandCode upstream returned status {status}, retrying {}/{}...", attempt + 1, max_retries);
                match &abort {
                    Some(token) => tokio::select! {
                        biased;
                        _ = token.cancelled() => return Err("Request aborted".to_string()),
                        _ = tokio::time::sleep(std::time::Duration::from_millis(1000 * (attempt as u64 + 1))) => {},
                    },
                    None => tokio::time::sleep(std::time::Duration::from_millis(1000 * (attempt as u64 + 1))).await,
                }
                attempt += 1;
                continue;
            }
            return Ok(wrapped);
        }
    }
}

/// `parseCommandCodeError(event)` — port 1:1.
pub fn parse_command_code_error(event: Option<&JsonValue>) -> (u16, String, String) {
    let Some(event) = event.filter(|e| e.is_object()) else {
        return (
            503,
            "CommandCode upstream error".to_string(),
            "server_error".to_string(),
        );
    };
    let err_val_owned: JsonValue = event
        .get("error")
        .filter(|v| !v.is_null())
        .cloned()
        .or_else(|| event.get("message").cloned())
        .unwrap_or(JsonValue::String("unknown".to_string()));
    let err_val = &err_val_owned;

    let mut message = String::new();
    let mut status_code: Option<i64> = None;
    let mut err_type = "server_error".to_string();

    let as_int = |v: &JsonValue| -> Option<i64> {
        match v {
            JsonValue::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
            JsonValue::String(s) => {
                let t = s.trim();
                if !t.is_empty() && t.parse::<f64>().map(|f| f.fract() == 0.0).unwrap_or(false) {
                    t.parse::<i64>().ok()
                } else {
                    None
                }
            }
            _ => None,
        }
    };

    if err_val.is_object() {
        message = err_val
            .get("message")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| err_val.get("error").and_then(JsonValue::as_str).filter(|s| !s.is_empty()))
            .map(str::to_string)
            .unwrap_or_else(|| serde_json::to_string(err_val).unwrap_or_default());
        if let Some(v) = err_val.get("statusCode").and_then(as_int) {
            status_code = Some(v);
        } else if let Some(v) = err_val.get("status").and_then(as_int) {
            status_code = Some(v);
        }
        if let Some(t) = err_val.get("type").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
            err_type = t.to_string();
        }
    } else if let Some(s) = err_val.as_str() {
        message = s.to_string();
    } else {
        message = serde_json::to_string(err_val).unwrap_or_default();
    }

    if let Some(v) = event.get("statusCode").and_then(as_int) {
        status_code = Some(v);
    }

    let valid = status_code.map(|c| (400..=599).contains(&c)).unwrap_or(false);
    if !valid {
        let lower = message.to_lowercase();
        let (code, ty) = if lower.contains("rate limit") || lower.contains("too many requests") {
            (429, "rate_limit_error")
        } else if lower.contains("unauthorized")
            || lower.contains("invalid api key")
            || lower.contains("authentication")
        {
            (401, "authentication_error")
        } else if lower.contains("payment required") || lower.contains("billing") {
            (402, "billing_error")
        } else if lower.contains("quota") || lower.contains("forbidden") || lower.contains("permission") {
            (403, "permission_error")
        } else if lower.contains("not found") {
            (404, "invalid_request_error")
        } else if lower.contains("unavailable")
            || lower.contains("overloaded")
            || lower.contains("server error")
        {
            (503, "server_error")
        } else {
            (503, "server_error")
        };
        status_code = Some(code as i64);
        err_type = ty.to_string();
    }

    (status_code.unwrap_or(503) as u16, message, err_type)
}

/// Deteksi error awal persis asal atas teks penuh (buffer asal berhenti di
/// event error / event konten pertama / `[DONE]` / stream selesai).
fn detect_early_error(text: &str) -> Option<JsonValue> {
    let mut buffer = String::new();
    for chunk_line in text.split_inclusive('\n') {
        buffer.push_str(chunk_line);
        let lines: Vec<String> = buffer.split('\n').map(str::to_string).collect();
        let last = lines.last().cloned().unwrap_or_default();
        buffer = last;
        for line in &lines[..lines.len().saturating_sub(1)] {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let json_str = trimmed.strip_prefix("data:").map(str::trim).unwrap_or(trimmed);
            if json_str.is_empty() || json_str == "[DONE]" {
                return None;
            }
            let Ok(event) = serde_json::from_str::<JsonValue>(json_str) else {
                continue;
            };
            let ty = event.get("type").and_then(JsonValue::as_str).unwrap_or("");
            if ty == "error" {
                return Some(event);
            }
            if matches!(
                ty,
                "text-delta"
                    | "reasoning-delta"
                    | "tool-input-start"
                    | "tool-call"
                    | "finish"
                    | "finish-step"
            ) {
                return None;
            }
        }
    }
    // Flush sisa buffer (asal: cabang done).
    let trimmed = buffer.trim();
    if !trimmed.is_empty() {
        let json_str = trimmed.strip_prefix("data:").map(str::trim).unwrap_or(trimmed);
        if let Ok(parsed) = serde_json::from_str::<JsonValue>(json_str) {
            if parsed.get("type").and_then(JsonValue::as_str) == Some("error") {
                return Some(parsed);
            }
        }
    }
    None
}

/// `inspectAndWrapCommandCodeResponse(originalResponse, model)` asal.
/// ponytail: body dibaca penuh lalu di-replay (lihat header modul) —
/// semantik deteksi/replay/wrap dipertahankan atas teks yang sama.
pub async fn inspect_and_wrap_command_code_response(
    original_response: reqwest::Response,
    model: &str,
) -> reqwest::Response {
    let status = original_response.status();
    let orig_headers = original_response.headers().clone();
    let text = match original_response.text().await {
        Ok(t) => t,
        Err(_) => {
            return rebuild_response(status, &orig_headers, String::new());
        }
    };

    if let Some(detected) = detect_early_error(&text) {
        let (status_code, message, ty) = parse_command_code_error(Some(&detected));
        let body = serde_json::to_string(&json!({
            "error": {
                "message": format!("[CommandCode error: {message}]"),
                "type": ty,
                "code": status_code,
            },
        }))
        .unwrap_or_default();
        let status_text = match status_code {
            503 => "Service Unavailable",
            429 => "Too Many Requests",
            _ => "Bad Gateway",
        };
        let builder = axum::http::Response::builder()
            .status(status_code)
            .header("Content-Type", "application/json")
            .header("Access-Control-Allow-Origin", "*");
        let _ = status_text;
        let http_response = builder.body(body).expect("valid response builder");
        return reqwest::Response::from(http_response);
    }

    let sse = wrap_ndjson_as_open_ai_sse(&text, model);
    let mut builder = axum::http::Response::builder().status(status.as_u16());
    builder = builder.header("Content-Type", "text/event-stream");
    builder = builder.header("Cache-Control", "no-cache");
    builder = builder.header("Connection", "keep-alive");
    for (name, value) in orig_headers.iter() {
        if name.as_str().eq_ignore_ascii_case("content-type")
            || name.as_str().eq_ignore_ascii_case("content-length")
        {
            continue;
        }
        builder = builder.header(name.as_str(), value.as_bytes());
    }
    builder = builder.header("content-type", "text/event-stream");
    let http_response = builder.body(sse).expect("valid response builder");
    reqwest::Response::from(http_response)
}

/// Wrap NDJSON -> SSE OpenAI (fungsi murni `wrapNdjsonAsOpenAISse` asal):
/// per baris NDJSON dipetakan lewat translator commandcode terport, lalu
/// di-emit sebagai `data: {chunk}\n\n`, diakhiri `SSE_DONE`.
pub fn wrap_ndjson_as_open_ai_sse(text: &str, model: &str) -> String {
    let mut state = crate::open_sse_translator::init_state(
        crate::open_sse_translator::formats::FORMATS::COMMANDCODE,
    );
    let _ = model;
    let mut out = String::new();
    let mut lines: Vec<&str> = text.split('\n').collect();
    let tail = lines.pop().unwrap_or("");
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        emit_translated(trimmed, &mut state, &mut out);
    }
    let trimmed = tail.trim();
    if !trimmed.is_empty() {
        emit_translated(trimmed, &mut state, &mut out);
    }
    out.push_str(SSE_DONE);
    out
}

fn emit_translated(line: &str, state: &mut crate::open_sse_translator::TranslatorState, out: &mut String) {
    // Translator menerima (Value, state); untuk string NDJSON asal memakai
    // jalur string-parsing translator itu sendiri, jadi kita teruskan Value
    // string mentah persis seperti `commandCodeToOpenAIResponse(trimmed, state)`.
    let value = JsonValue::String(line.to_string());
    let chunks = crate::open_sse_translator::response::commandcode_to_openai::commandcode_to_open_ai_response(
        &value,
        state,
    );
    if let Some(chunks) = chunks {
        for chunk in chunks {
            if chunk.is_null() {
                continue;
            }
            out.push_str("data: ");
            out.push_str(&serde_json::to_string(&chunk).unwrap_or_default());
            out.push_str("\n\n");
        }
    }
}

/// ponytail: rebuild `reqwest::Response` dari status/header/text via
/// `http::Response` (re-export axum) — pola sama dengan claude.rs.
fn rebuild_response(
    status: reqwest::StatusCode,
    headers: &reqwest::header::HeaderMap,
    text: String,
) -> reqwest::Response {
    let mut builder = axum::http::Response::builder().status(status.as_u16());
    for (name, value) in headers.iter() {
        builder = builder.header(name.as_str(), value.as_bytes());
    }
    let http_response = builder.body(text).expect("valid response builder");
    reqwest::Response::from(http_response)
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for CommandCodeExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_wrapped(&req.model, &req.body, true, &req.credentials, Some(req.abort.clone()))
            .await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_wrapped(&req.model, &req.body, false, &req.credentials, Some(req.abort.clone()))
            .await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/commandcode.js"
}
