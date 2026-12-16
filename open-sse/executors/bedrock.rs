//! Port dari 9router `open-sse/executors/bedrock.js` (488 baris).
//!
//! `BedrockExecutor(provider)` untuk `bedrock`/`br` (wire Claude) dan
//! `bedrock-xai`/`brx` (wire OpenAI) — executor yang sama, bentuk body/stream
//! ditentukan `transport.format` registry (Anthropic Messages untuk bedrock
//! biasa, OpenAI Chat Completions untuk bedrock-xai), persis asal.
//!
//! Auth: SigV4 per request dari `shared/awsCredentials.rs` (subset static).
//! Wire: streaming tiba sebagai frame AWS EventStream berisi event
//! Anthropic/OpenAI berbentuk base64, di-unwrap kembali menjadi SSE di sini
//! (alasan yang sama dengan kiro meng-decode framing-nya sendiri).
//!
//! Perbedaan yang dipaksa bahasa / belum diport:
//! - `proxyAwareFetch` -> `crate::open_sse_utils_proxy_fetch::proxy_aware_fetch`
//!   dengan `ProxyAwareFetchOptions` (method/headers/body) dan
//!   `redirect_error: true` (padanan JS `redirect: "error"`: Bedrock tidak
//!   pernah redirect, jadi proxyFetch menolak 3xx+Location tanpa mengikuti
//!   atau mengulang body bertanda) serta `proxyOptions` dari
//!   `ExecutorRequest` (argumen ketiga `proxyAwareFetch` asal).
//! - `AbortSignal.any([signal, connectCtrl])` -> token `req.abort` di-race
//!   dengan connect timeout atas future fetch; cancel klien membatalkan
//!   fetch yang sedang connect.
//! - `log` (`console`/logger JS) -> `tracing` dengan target `"BEDROCK"` dan
//!   pesan yang sama; secret tidak pernah di-log.
//! - `response.clone()`/ReadableStream tee -> body upstream dibaca sebagai
//!   stream `bytes_stream()` dan di-transform oleh [`event_stream_to_sse`].
//!
//! Mapping nama: `buildUrl -> build_url`, `transformRequest ->
//! transform_request`, `buildHeaders -> build_headers`, `execute -> execute`
//! (kontrak trait), `eventStreamToSse -> event_stream_to_sse`,
//! `redactSignedHeaders -> redact_signed_headers`,
//! `probeBedrockCredentials -> probe_bedrock_credentials`.

#![allow(dead_code)]

use std::collections::HashMap;
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use futures_util::StreamExt;
use serde_json::{json, Value as JsonValue};

use crate::open_sse_shared_aws_credentials::{
    resolve_aws_credentials, ResolvedAwsCredentials,
};
use crate::open_sse_utils_aws_event_stream::{crc32, parse_event_frame, EventStreamLimits};
use crate::open_sse_utils_aws_sigv4::{escape_uri, sign_aws_request, AwsCredentials, SignAwsRequestOptions};
use super::base::{BaseExecutor, Headers};
use crate::open_sse_config_aws_constants::{AWS_SIGV4, BEDROCK};
use crate::open_sse_translator::formats::FORMATS;

/// `FETCH_CONNECT_TIMEOUT_MS` (config/runtimeConfig.js):
/// `envMs("FETCH_CONNECT_TIMEOUT_MS", 60 * 1000)` — env dibaca saat modul
/// dimuat di asal; di sini dibaca per panggilan (ponytail: samakan saat
/// runtimeConfig terport penuh dan didaftarkan di crate root).
pub fn fetch_connect_timeout_ms() -> u64 {
    const DEFAULT_MS: u64 = 60 * 1000;
    match std::env::var("FETCH_CONNECT_TIMEOUT_MS") {
        Ok(raw) if !raw.is_empty() => raw
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|n| *n > 0)
            .map(|n| n as u64)
            .unwrap_or(DEFAULT_MS),
        _ => DEFAULT_MS,
    }
}

/// `SSE_DONE` (utils/sseConstants.js asal).
pub const SSE_DONE: &str = "data: [DONE]\n\n";

/// `SSE_HEADERS` (utils/sseConstants.js asal).
pub const SSE_HEADERS: &[(&str, &str)] = &[
    ("Content-Type", "text/event-stream"),
    ("Cache-Control", "no-cache"),
    ("Connection", "keep-alive"),
];

/// `BedrockExecutor` (bedrock.js) — `BaseExecutor(provider, PROVIDERS[provider] || {})`
/// dengan override `build_url`/`transform_request`/`build_headers`/`execute`.
#[derive(Clone)]
pub struct BedrockExecutor {
    pub base: BaseExecutor,
    pub provider: String,
    /// `this.wireFormat = this.config?.format || FORMATS.OPENAI`.
    pub wire_format: String,
    /// `this.isClaudeWire = this.wireFormat === FORMATS.CLAUDE`.
    pub is_claude_wire: bool,
}

impl BedrockExecutor {
    /// `constructor(providerId = "bedrock")`: entri map JS `bedrock`/`br`
    /// memanggil `new BedrockExecutor()` (default `"bedrock"`),
    /// `bedrock-xai`/`brx` memanggil `new BedrockExecutor("bedrock-xai")`.
    pub fn new(provider: &str) -> Self {
        let config = provider_transport_json(provider);
        let wire_format = config
            .as_ref()
            .and_then(|c| c.get("format"))
            .and_then(JsonValue::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| FORMATS::OPENAI.to_string());
        let is_claude_wire = wire_format == FORMATS::CLAUDE;
        BedrockExecutor {
            base: BaseExecutor::new(provider, config),
            provider: provider.to_string(),
            wire_format,
            is_claude_wire,
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.provider
    }

    /// `buildUrl(model, stream, urlIndex = 0, credentials = null)` — port 1:1.
    /// Region divalidasi di `resolve_region` (masuk hostname); keluarga model
    /// yang salah ditolak di depan, bukan mid-stream setelah terbayar.
    pub fn build_url(
        &self,
        model: &str,
        stream: bool,
        _url_index: usize,
        credentials: &JsonValue,
    ) -> Result<String, String> {
        let region = crate::open_sse_shared_aws_credentials::resolve_region(credentials, &env_lookup)
            .map_err(|e| e)?;

        if let Some(pattern) = BEDROCK.model_family_pattern(&self.wire_format) {
            if !model_family_matches(pattern, model) {
                let hint = BEDROCK
                    .model_family_hint(&self.wire_format)
                    .unwrap_or("");
                return Err(format!(
                    "Bedrock model {} is not supported by the {} provider, which expects {}. Model families on Bedrock use different request and response shapes, so each gets its own provider entry rather than failing mid-stream after the call is billed.",
                    js_json_string(model),
                    self.provider,
                    hint
                ));
            }
        }

        let action = if stream {
            BEDROCK.stream_path
        } else {
            BEDROCK.invoke_path
        };
        // Model id di-escape SATU kali di sini; awsSigv4 meng-escape lagi
        // untuk canonical request (yang diharapkan Bedrock untuk suffix ":0").
        Ok(format!(
            "https://bedrock-runtime.{region}.amazonaws.com/model/{}/{action}",
            escape_uri(model)
        ))
    }

    /// `transformRequest(model, body, stream, credentials)` — port 1:1:
    /// kedua wire membuang `model`/`stream`; hanya wire Anthropic menambah
    /// `anthropic_version` SETELAH spread (client boleh membawa versinya
    /// sendiri, dan membiarkannya menang berbuah ValidationException).
    pub fn transform_request(
        &self,
        _model: &str,
        body: &JsonValue,
        _stream: bool,
        _credentials: &JsonValue,
    ) -> JsonValue {
        let mut rest = match body.as_object() {
            Some(obj) => {
                let mut map = serde_json::Map::new();
                for (key, value) in obj {
                    if key != "model" && key != "stream" {
                        map.insert(key.clone(), value.clone());
                    }
                }
                map
            }
            None => serde_json::Map::new(),
        };
        if self.is_claude_wire {
            rest.insert(
                "anthropic_version".to_string(),
                JsonValue::String(BEDROCK.anthropic_version.to_string()),
            );
        }
        JsonValue::Object(rest)
    }

    /// `buildHeaders(credentials, stream = true)` — port 1:1.
    pub fn build_headers(&self, _credentials: &JsonValue, stream: bool) -> Headers {
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/json");
        headers.set(
            "Accept",
            if stream {
                "application/vnd.amazon.eventstream"
            } else {
                "application/json"
            },
        );
        headers
    }

    /// `execute({model, body, stream, credentials, signal, log, proxyOptions})`
    /// — port 1:1 menuju kontrak trait (`reqwest::Response`). Bentuk JS
    /// `{headers: loggedHeaders}` tereduksi (verifikasi di scratch harness);
    /// `transformedBody`/`url` tidak dibawa oleh kontrak trait.
    async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: &tokio_util::sync::CancellationToken,
        proxy_options: Option<&crate::open_sse_utils_proxy_fetch::ProxyOptions>,
    ) -> Result<reqwest::Response, String> {
        let resolved = resolve_aws_credentials(credentials, &env_lookup)?;
        let url = self.build_url(model, stream, 0, credentials)?;
        let transformed_body = self.transform_request(model, body, stream, credentials);
        let payload = serde_json::to_string(&transformed_body)
            .map_err(|e| format!("serialize Bedrock request body: {e}"))?;

        // Content-Length sengaja tidak ditandatangani (alasan asal di JS):
        // fetch menyetelnya sendiri, dan menandatangani nilai yang mungkin
        // dinormalisasi runtime adalah risiko SignatureDoesNotMatch.
        let signed = sign_aws_request(SignAwsRequestOptions {
            method: "POST",
            url: &url,
            headers: self
                .build_headers(credentials, stream)
                .0
                .into_iter()
                .collect(),
            body: &payload,
            region: &resolved.region,
            service: BEDROCK.service,
            credentials: &aws_signing_credentials(&resolved),
            double_encode_path: true,
            date: chrono::Utc::now(),
        })?;
        let _logged_headers = redact_signed_headers(&signed.0);
        let headers = signed_to_headers(&signed);

        let timeout_ms = self
            .base
            .cfg("timeoutMs")
            .and_then(JsonValue::as_u64)
            .filter(|n| *n > 0)
            .unwrap_or_else(fetch_connect_timeout_ms);

        let options = crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions {
            method: Some("POST".to_string()),
            headers,
            body: Some(payload.into_bytes()),
            // JS `redirect: "error"` — Bedrock tidak pernah redirect.
            redirect_error: true,
            ..Default::default()
        };
        let fetch_future = crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(
            &url,
            &options,
            proxy_options,
        );
        // `AbortSignal.any([signal, connectCtrl])` asal: token klien vs
        // connect timeout, mana yang selesai duluan menang.
        let response = tokio::select! {
            biased;
            _ = abort.cancelled() => return Err("Request aborted".to_string()),
            result = tokio::time::timeout(Duration::from_millis(timeout_ms), fetch_future) => match result {
                Ok(Ok(response)) => response,
                Ok(Err(e)) => return Err(e),
                Err(_) => return Err("Bedrock fetch connect timeout".to_string()),
            },
        };

        // Error dan panggilan non-streaming sudah JSON yang dipahami
        // translator penerima (asal mengembalikan response apa adanya).
        if !response.status().is_success() || !stream {
            return Ok(response);
        }

        let status = response.status();
        let resp_headers = response.headers().clone();
        let upstream = response.bytes_stream();
        let body_stream = self.event_stream_to_sse(upstream);

        let mut builder = axum::http::Response::builder().status(status.as_u16());
        for (name, value) in SSE_HEADERS {
            builder = builder.header(*name, *value);
        }
        let _ = resp_headers;
        let http_response = builder
            .body(reqwest::Body::wrap_stream(body_stream))
            .map_err(|e| format!("build Bedrock SSE response: {e}"))?;
        Ok(reqwest::Response::from(http_response))
    }

    /// `eventStreamToSse(upstream, log)` — port 1:1 dari drain loop JS:
    /// prelude CRC dicek dari 12 byte pertama sebelum bounds; frame tidak
    /// lengkap menunggu byte berikut; `exception`/`error` in-band menjadi
    /// event error sesuai wire; event tak dikenal di-skip dengan warn;
    /// chunk tanpa bytes / JSON invalid / tanpa `type` (claude) / tanpa
    /// `choices[]` (openai) adalah fail protocol. Akhir stream tanpa
    /// terminal event adalah truncation error — kecuali bila downstream
    /// sudah hilang (chunk stream berhenti di Rust: tidak ada sinyal
    /// cancel eksplisit, jadi jalur downstream-cancel JS diterjemahkan
    /// menjadi drop stream oleh pemanggil; pemeriksaan truncation tetap
    /// berjalan untuk stream yang benar-benar selesai dibaca).
    pub fn event_stream_to_sse<S>(
        &self,
        upstream: S,
    ) -> impl futures_util::Stream<Item = Result<axum::body::Bytes, String>> + Send
    where
        S: futures_util::Stream<Item = Result<axum::body::Bytes, reqwest::Error>> + Send + 'static,
    {
        let is_claude_wire = self.is_claude_wire;
        let state = EventStreamSseState {
            upstream: Box::pin(upstream),
            buffer: Vec::new(),
            saw_terminal_event: false,
            failed: false,
            finished: false,
        };
        futures_util::StreamExt::fuse(futures_util::stream::unfold(state, move |mut st| async move {
            if st.finished {
                return None;
            }
            let mut out = String::new();
            let mut terminal = false;
            loop {
                // Drain semua frame lengkap yang sudah ter-buffer.
                let frame_outcome = drain_frames(
                    &mut st.buffer,
                    is_claude_wire,
                    &mut st.saw_terminal_event,
                );
                match frame_outcome {
                    DrainOutcome::Emit(text) => {
                        out.push_str(&text);
                    }
                    DrainOutcome::Fail(type_, message) => {
                        if !st.failed {
                            st.failed = true;
                            tracing::error!(target: "BEDROCK", "{type_}: {message}");
                            out.push_str(&format_sse_error(is_claude_wire, &type_, &message));
                        }
                        terminal = true;
                    }
                    DrainOutcome::NeedMore => {}
                }
                if st.failed {
                    terminal = true;
                    break;
                }
                // Ada output dari frame yang ter-drain: yield sekarang;
                // sisa buffer (<1 frame penuh atau kosong) menunggu
                // panggilan unfold berikutnya. Frame yang menghasilkan
                // tidak ada output (event tak dikenal di-skip) jatuh ke
                // pembacaan upstream di bawah.
                if !out.is_empty() {
                    break;
                }
                match st.upstream.next().await {
                    Some(Ok(bytes)) => {
                        if bytes.is_empty() {
                            continue;
                        }
                        st.buffer.extend_from_slice(&bytes);
                    }
                    Some(Err(e)) => {
                        if !st.failed {
                            st.failed = true;
                            let message = format!("Bedrock stream read failed: {e}");
                            tracing::error!(target: "BEDROCK", "api_error: {message}");
                            out.push_str(&format_sse_error(
                                is_claude_wire,
                                "api_error",
                                &message,
                            ));
                        }
                        terminal = true;
                        break;
                    }
                    None => {
                        // Upstream selesai: trailing bytes / tanpa terminal
                        // event = jawaban tidak lengkap (asal). OpenAI
                        // clients mengharapkan sentinel [DONE].
                        if !st.failed && !st.buffer.is_empty() {
                            st.failed = true;
                            let message = "Bedrock stream ended mid-frame";
                            tracing::error!(target: "BEDROCK", "api_error: {message}");
                            out.push_str(&format_sse_error(
                                is_claude_wire,
                                "api_error",
                                message,
                            ));
                        } else if !st.failed && !st.saw_terminal_event {
                            st.failed = true;
                            let message = if is_claude_wire {
                                format!(
                                    "Bedrock stream ended before {}",
                                    BEDROCK.terminal_event_type
                                )
                            } else {
                                "Bedrock stream ended before any choice reported a finish_reason"
                                    .to_string()
                            };
                            tracing::error!(target: "BEDROCK", "api_error: {message}");
                            out.push_str(&format_sse_error(
                                is_claude_wire,
                                "api_error",
                                &message,
                            ));
                        }
                        if !is_claude_wire && !st.failed {
                            out.push_str(SSE_DONE);
                        }
                        terminal = true;
                        break;
                    }
                }
            }
            if terminal || st.failed {
                st.finished = true;
            }
            if out.is_empty() {
                None
            } else {
                Some((
                    Ok::<_, String>(axum::body::Bytes::from(out.into_bytes())),
                    st,
                ))
            }
        }))
    }
}

struct EventStreamSseState<S> {
    upstream: std::pin::Pin<Box<S>>,
    buffer: Vec<u8>,
    saw_terminal_event: bool,
    failed: bool,
    finished: bool,
}

enum DrainOutcome {
    Emit(String),
    Fail(String, String),
    NeedMore,
}

/// Satu iterasi drain JS (`drainFrames`) atas buffer yang ada: proses frame
/// demi frame sampai buffer kurang dari satu frame penuh, fail, atau habis.
fn drain_frames(
    buffer: &mut Vec<u8>,
    is_claude_wire: bool,
    saw_terminal_event: &mut bool,
) -> DrainOutcome {
    let mut out = String::new();
    while buffer.len() >= 12 {
        let total_length = u32_be(buffer, 0);
        let headers_length = u32_be(buffer, 4);
        // Cek CRC prelude load-bearing di asal (DataView dibatasi byteLength).
        if u32_be(buffer, 8) != crc32(&buffer[..8]) {
            return DrainOutcome::Fail(
                "api_error".to_string(),
                "Bedrock EventStream prelude CRC mismatch".to_string(),
            );
        }
        if total_length < 16
            || total_length as usize > crate::open_sse_config_aws_constants::AWS_EVENTSTREAM.max_message_bytes
            || headers_length as usize > crate::open_sse_config_aws_constants::AWS_EVENTSTREAM.max_headers_bytes
            || headers_length as usize > total_length as usize - 16
        {
            return DrainOutcome::Fail(
                "api_error".to_string(),
                "Bedrock EventStream frame bounds are invalid".to_string(),
            );
        }
        if buffer.len() < total_length as usize {
            break;
        }

        let frame: Vec<u8> = buffer.drain(..total_length as usize).collect();
        let event = match parse_event_frame(&frame, EventStreamLimits::default()) {
            Ok(event) => event,
            Err(message) => return DrainOutcome::Fail("api_error".to_string(), message),
        };

        let message_type = event.headers.get_str(":message-type").map(str::to_string);
        if message_type.as_deref() == Some("exception")
            || message_type.as_deref() == Some("error")
        {
            let exception_type = event
                .headers
                .get_str(":exception-type")
                .or_else(|| event.headers.get_str(":error-code"))
                .unwrap_or("api_error")
                .to_string();
            let message = event
                .payload
                .as_ref()
                .and_then(|p| p.get("message"))
                .and_then(JsonValue::as_str)
                .or_else(|| {
                    event
                        .payload
                        .as_ref()
                        .and_then(|p| p.get("Message"))
                        .and_then(JsonValue::as_str)
                })
                .or_else(|| event.headers.get_str(":error-message"))
                .map(str::to_string)
                .unwrap_or_else(|| {
                    format!(
                        "Bedrock returned an EventStream {}",
                        message_type.as_deref().unwrap_or("")
                    )
                });
            return DrainOutcome::Fail(exception_type, message);
        }

        if event.headers.get_str(":event-type") != Some(BEDROCK.chunk_event_name) {
            tracing::warn!(
                target: "BEDROCK",
                "skipped unrecognised EventStream event type {}",
                js_json_string_opt(event.headers.get_str(":event-type"))
            );
            continue;
        }

        let encoded = event
            .payload
            .as_ref()
            .and_then(|p| p.get("bytes"))
            .and_then(JsonValue::as_str)
            .map(str::to_string);
        let Some(encoded) = encoded else {
            return DrainOutcome::Fail(
                "api_error".to_string(),
                "Bedrock chunk frame carried no payload bytes".to_string(),
            );
        };

        let decoded = match BASE64_STANDARD.decode(encoded.as_bytes()) {
            Ok(bytes) => bytes,
            Err(e) => {
                return DrainOutcome::Fail(
                    "api_error".to_string(),
                    format!("Bedrock chunk was not valid JSON ({e})"),
                )
            }
        };
        let inner: JsonValue = match serde_json::from_slice(&decoded) {
            Ok(value) => value,
            Err(e) => {
                return DrainOutcome::Fail(
                    "api_error".to_string(),
                    format!("Bedrock chunk was not valid JSON ({e})"),
                )
            }
        };

        if is_claude_wire {
            let event_type = inner.get("type").and_then(JsonValue::as_str);
            let Some(event_type) = event_type else {
                return DrainOutcome::Fail(
                    "api_error".to_string(),
                    "Bedrock chunk decoded to an event with no type".to_string(),
                );
            };
            out.push_str(&format!(
                "event: {event_type}\ndata: {}\n\n",
                json_string(&inner)
            ));
            if event_type == BEDROCK.terminal_event_type {
                *saw_terminal_event = true;
            }
        } else {
            let choices = inner.get("choices").and_then(JsonValue::as_array);
            let Some(choices) = choices else {
                return DrainOutcome::Fail(
                    "api_error".to_string(),
                    "Bedrock chunk decoded without a `choices` array".to_string(),
                );
            };
            out.push_str(&format!("data: {}\n\n", json_string(&inner)));
            if choices
                .iter()
                .any(|c| c.get("finish_reason").is_some_and(|v| !v.is_null()))
            {
                *saw_terminal_event = true;
            }
        }
    }
    if out.is_empty() {
        DrainOutcome::NeedMore
    } else {
        DrainOutcome::Emit(out)
    }
}

fn format_sse_error(is_claude_wire: bool, error_type: &str, message: &str) -> String {
    if is_claude_wire {
        format!(
            "event: error\ndata: {}\n\n",
            json_string(&json!({
                "type": "error",
                "error": { "type": error_type, "message": message },
            }))
        )
    } else {
        format!(
            "data: {}\n\n",
            json_string(&json!({
                "error": { "type": error_type, "message": message, "code": error_type },
            }))
        )
    }
}

fn u32_be(data: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

fn json_string(value: &JsonValue) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_string())
}

/// `JSON.stringify(str)` untuk pesan error.
pub fn js_json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_string())
}

fn js_json_string_opt(value: Option<&str>) -> String {
    match value {
        Some(s) => js_json_string(s),
        None => "undefined".to_string(),
    }
}

/// `new URL(...).host` dst. tidak dibutuhkan di sini; env lookup untuk
/// `resolve_region` (asal `process.env`).
fn env_lookup(key: &str) -> Option<String> {
    std::env::var(key).ok()
}

/// Padan manual pola keluarga model asal (tanpa crate regex):
/// claude: `/(^|[./])anthropic\./`, openai: `/(^|[./])xai\./`.
/// String pola disimpan di `config/awsConstants.rs` sebagai sumber asal;
/// pencocokan dilakukan pada kandidat segmen yang dipisah `.`/`/`.
pub fn model_family_matches(pattern: &str, model: &str) -> bool {
    // Ekstrak kata kunci dari pola sumber yang disimpan.
    let keyword = if pattern.contains("anthropic") {
        "anthropic."
    } else if pattern.contains("xai") {
        "xai."
    } else {
        return true;
    };
    if model.starts_with(keyword) {
        return true;
    }
    for sep in ['.', '/'] {
        if let Some(pos) = model.find(&format!("{sep}{keyword}")) {
            let _ = pos;
            return true;
        }
    }
    false
}

/// Transport registry sebagai JSON (`PROVIDERS[provider] || {}` asal;
/// `null`/absen -> `{}` via `provider_transport_json`).
fn provider_transport_json(provider: &str) -> Option<JsonValue> {
    let def = crate::registry::by_id(provider)?;
    def.transport().map(registry_value_to_json)
}

/// Konversi `registry::Value` statis menjadi `serde_json::Value`
/// (duplikat kecil `default.rs::registry_value_to_json` agar modul ini
/// berdiri sendiri; koordinator boleh menyatukan saat hoist).
pub fn registry_value_to_json(value: &crate::registry::Value) -> JsonValue {
    use crate::registry::Value as V;
    match value {
        V::Null => JsonValue::Null,
        V::Bool(b) => JsonValue::Bool(*b),
        V::Int(n) => JsonValue::Number((*n).into()),
        V::Float(f) => serde_json::Number::from_f64(*f)
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Null),
        V::Str(s) => JsonValue::String((*s).to_string()),
        V::Arr(items) => {
            JsonValue::Array(items.iter().map(registry_value_to_json).collect())
        }
        V::Obj(pairs) => {
            let mut map = serde_json::Map::new();
            for (k, v) in *pairs {
                map.insert((*k).to_string(), registry_value_to_json(v));
            }
            JsonValue::Object(map)
        }
    }
}

fn aws_signing_credentials(resolved: &ResolvedAwsCredentials) -> AwsCredentials {
    AwsCredentials {
        access_key_id: resolved.access_key_id.clone(),
        secret_access_key: resolved.secret_access_key.clone(),
        session_token: resolved.session_token.clone(),
    }
}

fn signed_to_headers(signed: &crate::open_sse_utils_aws_sigv4::SignedHeadersResult) -> Headers {
    let mut headers = Headers::new();
    for (name, value) in &signed.0 {
        headers.set(name, value);
    }
    headers
}

/// `redactSignedHeaders(headers)` — salinan aman-log: signature dan
/// session token direduksi; key id + signed-header list tetap.
pub fn redact_signed_headers(headers: &[(String, String)]) -> Vec<(String, String)> {
    let mut map: HashMap<String, String> = HashMap::new();
    for (name, value) in headers {
        map.insert(name.clone(), value.clone());
    }
    if let Some(auth) = map.get("Authorization").cloned() {
        map.insert(
            "Authorization".to_string(),
            redact_signature(&auth),
        );
    }
    if map.contains_key(AWS_SIGV4.security_token_header) {
        map.insert(
            AWS_SIGV4.security_token_header.to_string(),
            "<redacted>".to_string(),
        );
    }
    // Urutan object JS dipertahankan lewat vec masukan.
    headers
        .iter()
        .map(|(name, _)| (name.clone(), map.get(name).cloned().unwrap_or_default()))
        .collect()
}

fn redact_signature(authorization: &str) -> String {
    // `/Signature=[0-9a-f]+/` -> `Signature=<redacted>` (asal).
    match authorization.find("Signature=") {
        Some(start) => {
            let value_start = start + "Signature=".len();
            let value_end = authorization[value_start..]
                .char_indices()
                .find(|(_, c)| !matches!(c, '0'..='9' | 'a'..='f'))
                .map(|(i, _)| value_start + i)
                .unwrap_or(authorization.len());
            format!(
                "{}Signature=<redacted>{}",
                &authorization[..start],
                &authorization[value_end..]
            )
        }
        None => authorization.to_string(),
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for BedrockExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(
            &req.model,
            &req.body,
            true,
            &req.credentials,
            &req.abort,
            req.proxy_options.as_ref(),
        )
        .await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(
            &req.model,
            &req.body,
            false,
            &req.credentials,
            &req.abort,
            req.proxy_options.as_ref(),
        )
        .await
    }
}

/// `probeBedrockCredentials(credentials, fetchFn)` (bedrock.js) — verifikasi
/// koneksi dengan ListFoundationModels GET bertanda pada host control-plane
/// `bedrock.<region>`. Fetch adalah milik pemanggil (proxy handling tetap di
/// sana, sama seperti asal). Mengembalikan `{valid, error}`.
pub async fn probe_bedrock_credentials<F, Fut>(
    credentials: &JsonValue,
    fetch_fn: F,
) -> Result<(bool, Option<String>), String>
where
    F: FnOnce(String, Vec<(String, String)>) -> Fut,
    Fut: std::future::Future<Output = Result<ProbeOutcome, String>>,
{
    let resolved = match resolve_aws_credentials(credentials, &env_lookup) {
        Ok(resolved) => resolved,
        Err(error) => return Ok((false, Some(error))),
    };

    let url = format!(
        "https://bedrock.{}.amazonaws.com/{}",
        resolved.region, BEDROCK.probe_path
    );
    let signed = sign_aws_request(SignAwsRequestOptions {
        method: "GET",
        url: &url,
        headers: vec![("Accept".to_string(), "application/json".to_string())],
        body: "",
        region: &resolved.region,
        service: BEDROCK.service,
        credentials: &aws_signing_credentials(&resolved),
        double_encode_path: true,
        date: chrono::Utc::now(),
    })?;

    let outcome = tokio::time::timeout(
        Duration::from_millis(BEDROCK.probe_timeout_ms),
        fetch_fn(url, signed.0),
    )
    .await;
    let outcome = match outcome {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(e)) => return Err(e),
        Err(_) => {
            return Ok((
                false,
                Some("AWS credential probe timed out".to_string()),
            ))
        }
    };

    if outcome.ok {
        return Ok((true, None));
    }

    let error_type = outcome
        .error_type_header
        .split(':')
        .next()
        .unwrap_or("")
        .to_string();
    if error_type == BEDROCK.access_denied_error_type {
        return Ok((true, None));
    }

    let suffix = match &outcome.message {
        Some(message) if !message.is_empty() => format!(": {message}"),
        _ => String::new(),
    };
    let label = if error_type.is_empty() {
        format!("HTTP {}", outcome.status)
    } else {
        error_type
    };
    Ok((
        false,
        Some(format!("AWS rejected the credentials ({label}){suffix}")),
    ))
}

/// Hasil probe yang dinormalisasi dari `fetchFn` pemanggil.
#[derive(Debug, Clone)]
pub struct ProbeOutcome {
    pub ok: bool,
    pub status: u16,
    pub error_type_header: String,
    pub message: Option<String>,
}

pub fn module_name() -> &'static str {
    "open-sse/executors/bedrock.js"
}
