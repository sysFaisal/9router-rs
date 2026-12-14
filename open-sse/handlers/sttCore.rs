//! Port dari 9router `open-sse/handlers/sttCore.js` — 1:1.
//!
//! Dispatch STT per marker transport model / `sttConfig.format`:
//! `gemini-live`, `deepgram`, `assemblyai`, `nvidia-asr`,
//! `huggingface-asr`, `gemini-stt`, `elevenlabs-stt`, `xai-stt`,
//! `codex-transcribe`, default OpenAI-compatible multipart.
//!
//! Mapping JS: `handleSttCore -> handle_stt_core`,
//! `buildAuthHeaders -> build_auth_headers`,
//! `resolveAudioContentType -> resolve_audio_content_type`,
//! `upstreamError -> upstream_error`, `textResponse -> text_response`,
//! `jsonResponse -> json_response`,
//! `resolveModelTransport -> resolve_model_transport`,
//! `transcribeXai/Deepgram/AssemblyAI/Nvidia/Gemini/ElevenLabs/
//!  HuggingFace/OpenAICompatible -> transcribe_*`.
//!
//! Perbedaan yang dipaksa bahasa/deps (semua fail-open/fail-closed
//! eksplisit, tidak pernah sukses palsu diam-diam):
//! - `FormData`/`File` browser diganti [`FormData`]/[`SttFile`] lokal
//!   (field teks + satu berkas audio); `signal` JS diganti flag
//!   `Arc<AtomicBool>` pada [`HandleSttParams::cancelled`].
//! - Undici `FormData` multipart diganti encoder manual
//!   [`build_multipart`] (crate `multipart` tidak terdaftar di
//!   `Cargo.toml`; encoding `multipart/form-data` standar RFC 7578,
//!   boundary acak per panggilan). Bentuk field/alias per transport
//!   dipertahankan persis asal.
//! - `proxyAwareFetch` untuk xAI memakai
//!   [`crate::open_sse_utils_proxy_fetch::proxy_aware_fetch`] dengan body
//!   multipart yang di-string-kan per byte (ponytail sama seperti
//!   `codexStt.rs`: perbaiki dengan memperluas `body` menjadi `Vec<u8>`
//!   di `proxyFetch.rs` saat koordinator mengizinkan). Transport lain
//!   memakai `fetch` global asal -> `reqwest::Client::new()` di sini.
//! - `redirect: "error"` xAI asal dipertahankan dengan
//!   `reqwest::redirect::Policy::none()` pada klien yang dipakai jalur itu.
//! - AssemblyAI poll memakai `tokio::time::sleep(2s)`; abort di tengah
//!   poll oleh flag `cancelled` -> error 504 (asal: tidak ada abort khusus
//!   di cabang ini selain signal fetch yang lempar — semantik hasil akhir
//!   sama: kegagalan diterjemahkan `handle_stt_core` catch menjadi
//!   502/"STT request failed").
//!
//! Envelope hasil: sukses [`SttResult`] (`success=true`, `response`
//! berisi status/headers/body persis `new Response(...)` asal);
//! kegagalan [`CreateErrorResult`] dari
//! `crate::open_sse_utils_error::create_error_result` — padanan
//! `createErrorResult(status, message)` asal (field `status`/`error`/
//! `response` sama seperti JS).

#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_codex_stt_audio::SttFile;
use crate::open_sse_utils_error::{create_error_result, CreateErrorResult};
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};

/// `HTTP_STATUS` (`config/runtimeConfig.js`) — nilai yang dipakai file ini.
pub mod http_status {
    pub const BAD_REQUEST: u16 = 400;
    pub const UNAUTHORIZED: u16 = 401;
    pub const BAD_GATEWAY: u16 = 502;
    pub const GATEWAY_TIMEOUT: u16 = 504;
}

/// Padanan `new Response(body, { status, headers })` asal.
#[derive(Debug, Clone)]
pub struct SttResponseData {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// Hasil sukses (`{ success: true, response }` asal).
#[derive(Debug, Clone)]
pub struct SttResult {
    pub success: bool,
    pub response: SttResponseData,
}

/// Padanan `FormData` browser yang dipakai file ini: field teks
/// (multi-nilai dipertahankan urut) + satu berkas audio.
#[derive(Debug, Clone, Default)]
pub struct FormData {
    /// Pasangan `(nama, nilai teks)` urut seperti `for..of formData` asal.
    pub fields: Vec<(String, String)>,
    /// Berkas audio dari field `"file"` (padanan `formData.get("file")`).
    pub file: Option<SttFile>,
}

impl FormData {
    /// `formData.get(key)`: nilai pertama, `None` padanan `null` JS.
    pub fn get(&self, key: &str) -> Option<String> {
        if key == "file" {
            return self.file.as_ref().map(|f| f.name.clone());
        }
        self.fields
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    }

    /// `formData.getAll(key)`.
    pub fn get_all(&self, key: &str) -> Vec<String> {
        self.fields
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .collect()
    }

    /// `formData.has(key)`.
    pub fn has(&self, key: &str) -> bool {
        key == "file" && self.file.is_some()
            || self.fields.iter().any(|(k, _)| k == key)
    }

    /// Berkas audio (`formData.get("file")` asal bertipe File).
    pub fn file(&self) -> Option<&SttFile> {
        self.file.as_ref()
    }

    /// Pembangun untuk test/pemanggil (file ditambahkan terpisah).
    pub fn from_test_fields(fields: Vec<(String, SttFileOrText)>) -> Self {
        // ponytail: nama dipertahankan dari rancangan awal; menerima
        // SttFileOrText agar test codexStt/sttCore bisa lewat satu jalur.
        let mut form = FormData::default();
        for (key, value) in fields {
            match value {
                SttFileOrText::Text(t) => form.fields.push((key, t)),
                SttFileOrText::File(f) => form.file = Some(f),
            }
        }
        form
    }

    /// Tambah satu field teks (seperti `fd.append`).
    pub fn append_text(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.fields.push((key.into(), value.into()));
    }
}

/// Nilai field untuk [`FormData::from_test_fields`].
#[derive(Debug, Clone)]
pub enum SttFileOrText {
    Text(String),
    File(SttFile),
}

impl From<SttFile> for SttFileOrText {
    fn from(value: SttFile) -> Self {
        SttFileOrText::File(value)
    }
}

/// Helper test-only yang dipakai modul saudara di folder ini
/// (`codexStt.rs` menguji lewat konstruktor di atas).
pub trait SttTestHelpers {}
impl SttTestHelpers for FormData {}

/// `PROVIDER_MODELS` + `PROVIDER_ID_TO_ALIAS` asal dibaca dari registry
/// statis (sumber yang sama persis: `providers/index.js` membangunnya dari
/// registry file; lihat `config/providerModels.rs`).
fn provider_alias(provider: &str) -> String {
    crate::registry::by_id(provider)
        .and_then(|d| d.alias())
        .unwrap_or(provider)
        .to_string()
}

fn provider_models(alias_or_id: &str) -> Option<&'static [crate::registry::Value]> {
    crate::registry::all()
        .iter()
        .find(|p| p.alias().unwrap_or(p.id) == alias_or_id || p.id == alias_or_id)
        .and_then(|p| p.models())
}

/// `resolveModelTransport(provider, model)` asal.
pub fn resolve_model_transport(provider: &str, model: &str) -> Option<String> {
    let key = provider_alias(provider);
    let models = provider_models(&key).or_else(|| provider_models(provider))?;
    let entry = models.iter().find(|m| {
        m.get("id").and_then(|v| v.as_str()) == Some(model)
            && m.get("kind").and_then(|v| v.as_str()).unwrap_or("llm") == "stt"
    })?;
    let marker = entry
        .get("transport")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if marker.is_empty() {
        None
    } else {
        Some(marker.to_string())
    }
}

/// `buildAuthHeaders(cfg, token)` asal.
pub fn build_auth_headers(cfg: &JsonValue, token: Option<&str>) -> Vec<(String, String)> {
    let Some(token) = token.filter(|t| !t.is_empty()) else {
        return Vec::new();
    };
    let auth_header = cfg.get("authHeader").and_then(JsonValue::as_str).unwrap_or("");
    match auth_header {
        "bearer" => vec![("Authorization".into(), format!("Bearer {token}"))],
        "token" => vec![("Authorization".into(), format!("Token {token}"))],
        "x-api-key" => vec![("x-api-key".into(), token.to_string())],
        "xi-api-key" => vec![("xi-api-key".into(), token.to_string())],
        "key" => vec![("Authorization".into(), format!("Key {token}"))],
        _ => vec![("Authorization".into(), format!("Bearer {token}"))],
    }
}

/// `resolveAudioContentType(file)` asal.
pub fn resolve_audio_content_type(file: &SttFile) -> String {
    let t = file.mime_type.to_lowercase();
    if t.starts_with("audio/") {
        return t;
    }
    let ext = match file.name.rfind('.') {
        Some(idx) => file.name[idx + 1..].to_lowercase(),
        None => String::new(),
    };
    match ext.as_str() {
        "mp3" => "audio/mpeg",
        "mp4" => "audio/mp4",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        "webm" => "audio/webm",
        "aac" => "audio/aac",
        "opus" => "audio/opus",
        _ => "application/octet-stream",
    }
    .to_string()
}

/// `textResponse(body)` asal.
pub fn text_response(body: &str) -> SttResult {
    SttResult {
        success: true,
        response: SttResponseData {
            status: 200,
            headers: vec![
                ("Content-Type".into(), "text/plain; charset=utf-8".into()),
                ("Access-Control-Allow-Origin".into(), "*".into()),
            ],
            body: body.to_string(),
        },
    }
}

/// `jsonResponse(obj)` asal.
pub fn json_response(obj: &JsonValue) -> SttResult {
    SttResult {
        success: true,
        response: SttResponseData {
            status: 200,
            headers: vec![
                ("Content-Type".into(), "application/json".into()),
                ("Access-Control-Allow-Origin".into(), "*".into()),
            ],
            body: serde_json::to_string(obj).unwrap_or_default(),
        },
    }
}

/// `upstreamError(res)` asal: baca body teks, coba parse JSON
/// (`error.message || error || message`), selain itu teks mentah.
async fn upstream_error(status: u16, body_text: String) -> CreateErrorResult {
    let mut msg = if body_text.is_empty() {
        format!("Upstream error ({status})")
    } else {
        body_text.clone()
    };
    if let Ok(parsed) = serde_json::from_str::<JsonValue>(&body_text) {
        let candidate = parsed
            .get("error")
            .and_then(|e| e.get("message"))
            .or_else(|| parsed.get("error"))
            .or_else(|| parsed.get("message"));
        if let Some(c) = candidate {
            msg = match c {
                JsonValue::String(s) => s.clone(),
                other => serde_json::to_string(other).unwrap_or_default(),
            };
        }
    }
    create_error_result(status, &msg, None, None)
}

/// Encoder multipart manual: bagian teks/file sesuai bentuk
/// `new FormData()` asal. Mengembalikan `(boundary, bytes)`.
fn build_multipart(parts: &[MultipartPart]) -> (String, Vec<u8>) {
    let boundary = format!("----9router-stt-{}", uuid::Uuid::new_v4());
    let mut body: Vec<u8> = Vec::new();
    for part in parts {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        match part {
            MultipartPart::Text { name, value } => {
                body.extend_from_slice(
                    format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                        .as_bytes(),
                );
            }
            MultipartPart::File { name, file } => {
                let filename = if file.name.is_empty() {
                    "audio.wav".to_string()
                } else {
                    file.name.clone()
                };
                let content_type = if file.mime_type.is_empty() {
                    "application/octet-stream".to_string()
                } else {
                    file.mime_type.clone()
                };
                body.extend_from_slice(
                    format!(
                        "Content-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
                    )
                    .as_bytes(),
                );
                body.extend_from_slice(&file.bytes);
                body.extend_from_slice(b"\r\n");
            }
        }
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    (boundary, body)
}

/// Satu bagian multipart (padanan `fd.append` asal).
#[derive(Debug, Clone)]
pub enum MultipartPart {
    Text { name: String, value: String },
    File { name: String, file: SttFile },
}

fn headers_map(pairs: &[(String, String)]) -> axum::http::HeaderMap {
    let mut map = axum::http::HeaderMap::new();
    for (k, v) in pairs {
        if let (Ok(name), Ok(val)) = (
            axum::http::HeaderName::from_bytes(k.as_bytes()),
            axum::http::HeaderValue::from_str(v),
        ) {
            map.insert(name, val);
        }
    }
    map
}

/// POST multipart ke `cfg.baseUrl` (pola `transcribe*` asal yang memakai
/// `FormData` + headers auth). Mengembalikan `(status, body_text,
/// content_type)` agar pemanggil bisa `upstream_error` dengan status asal.
async fn post_multipart(
    cfg: &JsonValue,
    token: Option<&str>,
    parts: &[MultipartPart],
) -> Result<(u16, String, String), String> {
    let base_url = cfg
        .get("baseUrl")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string();
    let (boundary, body) = build_multipart(parts);
    let mut header_pairs = vec![(
        "Content-Type".to_string(),
        format!("multipart/form-data; boundary={boundary}"),
    )];
    header_pairs.extend(build_auth_headers(cfg, token));
    let response = reqwest::Client::new()
        .post(&base_url)
        .headers(headers_map(&header_pairs))
        .body(body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/json")
        .to_string();
    let text = response.text().await.unwrap_or_default();
    Ok((status, text, content_type))
}

/// `cfg.baseUrl` asal untuk transport JSON/raw.
fn cfg_base_url(cfg: &JsonValue) -> String {
    cfg.get("baseUrl")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string()
}

/// Batas poll AssemblyAI asal (`120_000`ms, tidur 2000ms).
const ASSEMBLYAI_POLL_MS: u64 = 120_000;
const ASSEMBLYAI_POLL_INTERVAL: Duration = Duration::from_millis(2_000);

type SttOutcome = Result<SttResult, CreateErrorResult>;

/// Parameter `handleSttCore({...})` asal (bentuk Rust folder ini).
#[derive(Debug, Clone)]
pub struct HandleSttParams {
    pub provider: String,
    pub model: String,
    pub form_data: FormData,
    pub credentials: Option<JsonValue>,
    /// `sttConfig` registry (`PROVIDER_MEDIA[provider].sttConfig` asal);
    /// `None` padanan `undefined`.
    pub stt_config: Option<JsonValue>,
    /// `transport` caller-supplied marker override.
    pub transport: Option<String>,
    pub cancelled: Arc<AtomicBool>,
    pub proxy_options: Option<ProxyOptions>,
}

impl HandleSttParams {
    /// `signal.aborted` asal.
    fn aborted(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

/// `handleSttCore({...})` asal — port 1:1 (dispatch + catch akhir sama).
pub async fn handle_stt_core(
    params: HandleSttParams,
) -> Result<SttResult, CreateErrorResult> {
    let form_data = &params.form_data;
    let Some(file) = form_data.file().cloned() else {
        return Err(create_error_result(
            http_status::BAD_REQUEST,
            "Missing required field: file",
            None,
            None,
        ));
    };

    let Some(mut cfg) = params.stt_config.clone() else {
        return Err(create_error_result(
            http_status::BAD_REQUEST,
            &format!("Provider '{}' does not support STT", params.provider),
            None,
            None,
        ));
    };

    // OAuth transcription uses a fixed ChatGPT endpoint; never honor URL overrides.
    if params.provider == "codex"
        && cfg.get("format").and_then(JsonValue::as_str) == Some("codex-transcribe")
    {
        let codex_params = crate::open_sse_handlers_codex_stt::TranscribeCodexParams {
            form_data: form_data.clone(),
            credentials: params.credentials.clone().unwrap_or(JsonValue::Null),
            cancelled: params.cancelled.clone(),
            // `proxyOptions?.source === "error"` asal; bentuk typed
            // ProxyOptions di repo ini tidak punya field `source`.
            // ponytail: default false (= perilaku asal normal) sampai
            // ProxyOptions membawa field itu — lihat header modul.
            proxy_source_is_error: false,
        };
        return crate::open_sse_handlers_codex_stt::transcribe_codex(codex_params).await;
    }
    if params.provider == "xai"
        && cfg.get("format").and_then(JsonValue::as_str) == Some("xai-stt")
    {
        let api_key = params
            .credentials
            .as_ref()
            .and_then(|c| c.get("apiKey"))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let Some(api_key) = api_key else {
            return Err(create_error_result(
                http_status::UNAUTHORIZED,
                "No API key for xAI transcription",
                None,
                None,
            ));
        };
        return transcribe_xai(
            &cfg,
            &file,
            &params.model,
            &api_key,
            form_data,
            params.proxy_options.as_ref(),
        )
        .await;
    }

    // Per-connection endpoint override (opt-in, dari credentials).
    let override_url = params
        .credentials
        .as_ref()
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|d| d.get("baseUrl"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_end_matches('/').to_string());
    if let Some(override_url) = override_url {
        if let Some(obj) = cfg.as_object_mut() {
            obj.insert("baseUrl".to_string(), JsonValue::String(override_url));
        }
    }

    let auth_type = cfg.get("authType").and_then(JsonValue::as_str).unwrap_or("");
    let token: Option<String> = if auth_type == "none" {
        None
    } else {
        params
            .credentials
            .as_ref()
            .and_then(|c| {
                c.get("apiKey")
                    .and_then(JsonValue::as_str)
                    .filter(|s| !s.is_empty())
                    .or_else(|| c.get("accessToken").and_then(JsonValue::as_str).filter(|s| !s.is_empty()))
                    .map(str::to_string)
            })
    };
    if auth_type != "none" && token.is_none() {
        return Err(create_error_result(
            http_status::UNAUTHORIZED,
            &format!("No credentials for STT provider: {}", params.provider),
            None,
            None,
        ));
    }

    let marker = params
        .transport
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| resolve_model_transport(&params.provider, &params.model));
    let format = marker
        .clone()
        .unwrap_or_else(|| cfg.get("format").and_then(JsonValue::as_str).unwrap_or("").to_string());

    let dispatch = async {
        match format.as_str() {
            "gemini-live" => {
                let mime_type = resolve_audio_content_type(&file);
                let live_params = crate::open_sse_handlers_gemini_live_stt::GeminiLiveParams {
                    base_url: cfg_base_url(&cfg),
                    model: params.model.clone(),
                    token: token.clone().unwrap_or_default(),
                    fields: form_data.fields.clone(),
                    cancelled: params.cancelled.clone(),
                };
                let live =
                    crate::open_sse_handlers_gemini_live_stt::transcribe_gemini_live(
                        &live_params,
                        &file,
                        &mime_type,
                    )
                    .await
                    .map_err(|e| create_error_result(e.status, &e.message, None, None))?;
                let fmt = form_data
                    .get("response_format")
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase();
                if fmt == "verbose_json" {
                    let segments: Vec<JsonValue> = live
                        .chunks
                        .iter()
                        .enumerate()
                        .map(|(id, text)| json!({ "id": id, "text": text }))
                        .collect();
                    Ok(json_response(&json!({ "text": live.text, "segments": segments })))
                } else {
                    Ok(json_response(&json!({ "text": live.text })))
                }
            }
            "deepgram" => transcribe_deepgram(&cfg, &file, &params.model, token.as_deref(), form_data).await,
            "assemblyai" => transcribe_assemblyai(&cfg, &file, &params.model, token.as_deref(), &params).await,
            "nvidia-asr" => transcribe_nvidia(&cfg, &file, &params.model, token.as_deref()).await,
            "huggingface-asr" => transcribe_huggingface(&cfg, &file, &params.model, token.as_deref()).await,
            "gemini-stt" => transcribe_gemini(&cfg, &file, &params.model, token.as_deref().unwrap_or(""), form_data).await,
            "elevenlabs-stt" => transcribe_elevenlabs(&cfg, &file, &params.model, token.as_deref(), form_data).await,
            _ => transcribe_openai_compatible(&cfg, &file, &params.model, token.as_deref(), form_data).await,
        }
    };

    match dispatch.await {
        Ok(result) => Ok(result),
        Err(err) => {
            // `catch (err) { return createErrorResult(err.status || 502, ...) }` asal.
            let status = if err.status == 0 { http_status::BAD_GATEWAY } else { err.status };
            let message = if err.error.is_empty() {
                "STT request failed".to_string()
            } else {
                err.error.clone()
            };
            Err(create_error_result(status, &message, None, None))
        }
    }
}

// ---------------------------------------------------------------------------
// xAI
// ---------------------------------------------------------------------------

/// `transcribeXai(cfg, file, model, token, formData, signal, proxyOptions)` asal.
async fn transcribe_xai(
    cfg: &JsonValue,
    file: &SttFile,
    model: &str,
    token: &str,
    form_data: &FormData,
    proxy_options: Option<&ProxyOptions>,
) -> SttOutcome {
    if file.bytes.is_empty() {
        return Err(create_error_result(
            http_status::BAD_REQUEST,
            "Expected a non-empty audio file",
            None,
            None,
        ));
    }
    let response_format = form_data
        .get("response_format")
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    let response_format = if response_format.is_empty() {
        "json".to_string()
    } else {
        response_format
    };
    if !matches!(response_format.as_str(), "json" | "text" | "verbose_json")
        || form_data.get("stream").as_deref() == Some("true")
    {
        return Err(create_error_result(
            http_status::BAD_REQUEST,
            "xAI file transcription supports json, text, and verbose_json without streaming",
            None,
            None,
        ));
    }
    let mut timestamps: Vec<String> = form_data.get_all("timestamp_granularities");
    timestamps.extend(form_data.get_all("timestamp_granularities[]"));
    if timestamps.iter().any(|v| v != "word") {
        return Err(create_error_result(
            http_status::BAD_REQUEST,
            "xAI file transcription supports word timestamps",
            None,
            None,
        ));
    }

    let mut parts: Vec<MultipartPart> = vec![MultipartPart::Text {
        name: "model".into(),
        value: model.to_string(),
    }];
    for key in [
        "language",
        "format",
        "multichannel",
        "channels",
        "diarize",
        "filler_words",
        "vad_threshold",
        "show_redacted_text",
        "keyterm",
        "redact",
    ] {
        let values = form_data.get_all(key);
        let repeatable = key == "keyterm" || key == "redact";
        if (!repeatable && values.len() > 1)
            || values.iter().any(|v| v.trim().is_empty())
        {
            return Err(create_error_result(
                http_status::BAD_REQUEST,
                &format!("Invalid xAI transcription parameter: {key}"),
                None,
                None,
            ));
        }
        for value in values {
            parts.push(MultipartPart::Text {
                name: key.to_string(),
                value,
            });
        }
    }
    parts.push(MultipartPart::File {
        name: "file".into(),
        file: file.clone(),
    });

    let (boundary, body) = build_multipart(&parts);
    // ponytail: lihat header modul — body biner di-string-kan per byte
    // sampai ProxyAwareFetchOptions.body menjadi Vec<u8>.
    let body_string: String = body.iter().map(|&b| b as char).collect();
    let mut header_pairs = build_auth_headers(cfg, Some(token));
    header_pairs.push((
        "Content-Type".into(),
        format!("multipart/form-data; boundary={boundary}"),
    ));
    let headers: crate::open_sse_executors::base::Headers = header_pairs
        .iter()
        .fold(crate::open_sse_executors::base::Headers::default(), |mut acc, (k, v)| {
            acc.set(k, v);
            acc
        });
    let options = ProxyAwareFetchOptions {
        method: Some("POST".into()),
        headers,
        body: Some(body_string),
        force_fresh_socket: false,
        strict_tls: false,
    };
    let response = match proxy_aware_fetch(&cfg_base_url(cfg), &options, proxy_options).await {
        Ok(r) => r,
        Err(_) => {
            return Err(create_error_result(
                http_status::BAD_GATEWAY,
                "xAI transcription endpoint unavailable",
                None,
                None,
            ));
        }
    };
    let status = response.status().as_u16();
    if !response.status().is_success() {
        let code = if status >= 400 { status } else { http_status::BAD_GATEWAY };
        return Err(create_error_result(
            code,
            "xAI transcription request failed",
            None,
            None,
        ));
    }
    let data: Option<JsonValue> = response.json().await.ok();
    let data = match data {
        Some(d) => d,
        None => {
            return Err(create_error_result(
                http_status::BAD_GATEWAY,
                "xAI did not return a transcript",
                None,
                None,
            ));
        }
    };
    let text = match data.get("text").and_then(JsonValue::as_str) {
        Some(t) => t.to_string(),
        None => {
            return Err(create_error_result(
                http_status::BAD_GATEWAY,
                "xAI did not return a transcript",
                None,
                None,
            ));
        }
    };
    if response_format == "text" {
        return Ok(text_response(&text));
    }
    if response_format == "verbose_json" {
        if let Some(words) = data.get("words").and_then(JsonValue::as_array) {
            let mapped: Vec<JsonValue> = words
                .iter()
                .map(|word| {
                    let mut obj = word.clone();
                    if let Some(t) = word.get("text").and_then(JsonValue::as_str) {
                        if let Some(map) = obj.as_object_mut() {
                            map.insert("word".into(), JsonValue::String(t.to_string()));
                        }
                    }
                    obj
                })
                .collect();
            let mut out = data.clone();
            if let Some(map) = out.as_object_mut() {
                map.insert("words".into(), JsonValue::Array(mapped));
            }
            return Ok(json_response(&out));
        }
    }
    Ok(json_response(&data))
}

// ---------------------------------------------------------------------------
// Deepgram / AssemblyAI / Nvidia / Gemini / ElevenLabs / HuggingFace / default
// ---------------------------------------------------------------------------

/// `transcribeDeepgram` asal.
async fn transcribe_deepgram(
    cfg: &JsonValue,
    file: &SttFile,
    model: &str,
    token: Option<&str>,
    form_data: &FormData,
) -> SttOutcome {
    let mut url = format!(
        "{}?model={}&smart_format=true&punctuate=true",
        cfg_base_url(cfg),
        model
    );
    let lang = form_data.get("language").unwrap_or_default();
    if !lang.trim().is_empty() {
        url.push_str(&format!("&language={}", lang.trim()));
    } else {
        url.push_str("&detect_language=true");
    }
    let mut header_pairs = build_auth_headers(cfg, token);
    header_pairs.push(("Content-Type".into(), resolve_audio_content_type(file)));
    let response = reqwest::Client::new()
        .post(&url)
        .headers(headers_map(&header_pairs))
        .body(file.bytes.clone())
        .send()
        .await
        .map_err(|e| create_error_result(http_status::BAD_GATEWAY, &e.to_string(), None, None))?;
    let status = response.status().as_u16();
    let body_text = response.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(upstream_error(status, body_text).await);
    }
    let data: JsonValue = serde_json::from_str(&body_text).unwrap_or(JsonValue::Null);
    let text = data
        .get("results")
        .and_then(|r| r.get("channels"))
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .and_then(|c| c.get("alternatives"))
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .and_then(|a| a.get("transcript"))
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string();
    Ok(json_response(&json!({ "text": text })))
}

/// `transcribeAssemblyAI` asal.
async fn transcribe_assemblyai(
    cfg: &JsonValue,
    file: &SttFile,
    model: &str,
    token: Option<&str>,
    params: &HandleSttParams,
) -> SttOutcome {
    let auth = build_auth_headers(cfg, token);
    let mut upload_headers = auth.clone();
    upload_headers.push(("Content-Type".into(), "application/octet-stream".into()));
    let upload = reqwest::Client::new()
        .post("https://api.assemblyai.com/v2/upload")
        .headers(headers_map(&upload_headers))
        .body(file.bytes.clone())
        .send()
        .await
        .map_err(|e| create_error_result(http_status::BAD_GATEWAY, &e.to_string(), None, None))?;
    let upload_status = upload.status().as_u16();
    let upload_text = upload.text().await.unwrap_or_default();
    if !(200..300).contains(&upload_status) {
        return Err(upstream_error(upload_status, upload_text).await);
    }
    let upload_json: JsonValue = serde_json::from_str(&upload_text).unwrap_or(JsonValue::Null);
    let upload_url = upload_json
        .get("upload_url")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string();

    let mut submit_headers = auth.clone();
    submit_headers.push(("Content-Type".into(), "application/json".into()));
    let submitted = reqwest::Client::new()
        .post(cfg_base_url(cfg))
        .headers(headers_map(&submit_headers))
        .json(&json!({
            "audio_url": upload_url,
            "speech_models": [model],
            "language_detection": true,
        }))
        .send()
        .await
        .map_err(|e| create_error_result(http_status::BAD_GATEWAY, &e.to_string(), None, None))?;
    let submit_status = submitted.status().as_u16();
    let submit_text = submitted.text().await.unwrap_or_default();
    if !(200..300).contains(&submit_status) {
        return Err(upstream_error(submit_status, submit_text).await);
    }
    let submit_json: JsonValue = serde_json::from_str(&submit_text).unwrap_or(JsonValue::Null);
    let id = submit_json
        .get("id")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string();

    let start = std::time::Instant::now();
    while start.elapsed().as_millis() < ASSEMBLYAI_POLL_MS as u128 {
        tokio::time::sleep(ASSEMBLYAI_POLL_INTERVAL).await;
        if params.aborted() {
            break;
        }
        let poll_url = format!("{}/{}", cfg_base_url(cfg), id);
        let poll = match reqwest::Client::new()
            .get(&poll_url)
            .headers(headers_map(&auth))
            .send()
            .await
        {
            Ok(r) => r,
            Err(_) => continue,
        };
        if !poll.status().is_success() {
            continue;
        }
        let poll_text = poll.text().await.unwrap_or_default();
        let result: JsonValue = serde_json::from_str(&poll_text).unwrap_or(JsonValue::Null);
        match result.get("status").and_then(JsonValue::as_str) {
            Some("completed") => {
                let text = result
                    .get("text")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .to_string();
                return Ok(json_response(&json!({ "text": text })));
            }
            Some("error") => {
                let message = result
                    .get("error")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("AssemblyAI failed")
                    .to_string();
                return Err(create_error_result(500, &message, None, None));
            }
            _ => {}
        }
    }
    Err(create_error_result(504, "AssemblyAI timeout after 120s", None, None))
}

/// `transcribeNvidia` asal.
async fn transcribe_nvidia(
    cfg: &JsonValue,
    file: &SttFile,
    model: &str,
    token: Option<&str>,
) -> SttOutcome {
    let parts = vec![
        MultipartPart::File {
            name: "file".into(),
            file: file.clone(),
        },
        MultipartPart::Text {
            name: "model".into(),
            value: model.to_string(),
        },
    ];
    let (status, text, _) = post_multipart(cfg, token, &parts)
        .await
        .map_err(|e| create_error_result(http_status::BAD_GATEWAY, &e, None, None))?;
    if !(200..300).contains(&status) {
        return Err(upstream_error(status, text).await);
    }
    let data: JsonValue = serde_json::from_str(&text).unwrap_or(JsonValue::Null);
    let transcript = data
        .get("text")
        .and_then(JsonValue::as_str)
        .or_else(|| data.get("transcript").and_then(JsonValue::as_str))
        .unwrap_or("")
        .to_string();
    Ok(json_response(&json!({ "text": transcript })))
}

/// `transcribeGemini` asal.
async fn transcribe_gemini(
    cfg: &JsonValue,
    file: &SttFile,
    model: &str,
    token: &str,
    form_data: &FormData,
) -> SttOutcome {
    let b64 = BASE64.encode(&file.bytes);
    let mime = resolve_audio_content_type(file);
    let lang = form_data.get("language").unwrap_or_default();
    let user_prompt = form_data.get("prompt").unwrap_or_default();
    let mut prompt_text = if !user_prompt.trim().is_empty() {
        user_prompt.trim().to_string()
    } else {
        "Generate a transcript of the speech. Return only the transcribed text, no commentary."
            .to_string()
    };
    if !lang.trim().is_empty() {
        prompt_text.push_str(&format!(" Language: {}.", lang.trim()));
    }
    let url = format!("{}/{}:generateContent?key={token}", cfg_base_url(cfg), model);
    let response = reqwest::Client::new()
        .post(&url)
        .header("Content-Type", "application/json")
        .json(&json!({
            "contents": [{
                "parts": [
                    { "text": prompt_text },
                    { "inline_data": { "mime_type": mime, "data": b64 } },
                ],
            }],
        }))
        .send()
        .await
        .map_err(|e| create_error_result(http_status::BAD_GATEWAY, &e.to_string(), None, None))?;
    let status = response.status().as_u16();
    let body_text = response.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(upstream_error(status, body_text).await);
    }
    let data: JsonValue = serde_json::from_str(&body_text).unwrap_or(JsonValue::Null);
    let text = data
        .get("candidates")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.as_array())
        .map(|parts| {
            parts
                .iter()
                .filter_map(|p| p.get("text").and_then(JsonValue::as_str))
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default();
    Ok(json_response(&json!({ "text": text })))
}

/// `extractAdditionalFormat(data, format)` asal.
pub fn extract_additional_format(data: &JsonValue, format: Option<&str>) -> Option<JsonValue> {
    let format = format?;
    let formats = data.get("additional_formats")?.as_array()?;
    let content = formats
        .iter()
        .find(|f| f.get("format").and_then(JsonValue::as_str) == Some(format))?
        .get("content")?
        .as_str()?
        .to_string();
    if format != "seg_json" {
        return Some(JsonValue::String(content));
    }
    serde_json::from_str(&content).ok()
}

/// `transcribeElevenLabs` asal.
async fn transcribe_elevenlabs(
    cfg: &JsonValue,
    file: &SttFile,
    model: &str,
    token: Option<&str>,
    form_data: &FormData,
) -> SttOutcome {
    let mut parts: Vec<MultipartPart> = vec![
        MultipartPart::File {
            name: "file".into(),
            file: file.clone(),
        },
        MultipartPart::Text {
            name: "model_id".into(),
            value: model.to_string(),
        },
    ];
    let get = |key: &str| -> String {
        form_data
            .get(key)
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let language = get("language");
    if !language.is_empty() {
        parts.push(MultipartPart::Text {
            name: "language_code".into(),
            value: language,
        });
    }
    let granularity = get("timestamps_granularity");
    if matches!(granularity.as_str(), "word" | "character" | "none") {
        parts.push(MultipartPart::Text {
            name: "timestamps_granularity".into(),
            value: granularity,
        });
    }
    if get("tag_audio_events") == "true" {
        parts.push(MultipartPart::Text {
            name: "tag_audio_events".into(),
            value: "true".into(),
        });
    }
    let num_speakers_raw = get("num_speakers");
    let num: Option<i64> = num_speakers_raw.parse::<i64>().ok();
    if get("diarize") == "true" {
        parts.push(MultipartPart::Text {
            name: "diarize".into(),
            value: "true".into(),
        });
    } else if let Some(n) = num {
        if (1..=32).contains(&n) {
            parts.push(MultipartPart::Text {
                name: "num_speakers".into(),
                value: n.to_string(),
            });
        }
    }

    let fmt = get("response_format").to_lowercase();
    let fmt = if fmt.is_empty() { "json".to_string() } else { fmt };
    let formats = cfg.get("responseFormats").cloned().unwrap_or(JsonValue::Null);
    let raw_format: Option<String> = match fmt.as_str() {
        "srt" => formats.get("subtitles").and_then(JsonValue::as_str).map(str::to_string),
        "vtt" => formats.get("captions").and_then(JsonValue::as_str).map(str::to_string),
        _ => None,
    };
    let extra_format: Option<String> = raw_format
        .clone()
        .or_else(|| {
            if fmt == "verbose_json" {
                formats.get("segments").and_then(JsonValue::as_str).map(str::to_string)
            } else {
                None
            }
        });
    if let Some(extra) = &extra_format {
        parts.push(MultipartPart::Text {
            name: "additional_formats".into(),
            value: serde_json::to_string(&json!([{ "format": extra }])).unwrap_or_default(),
        });
    }

    let (status, body_text, _) = post_multipart(cfg, token, &parts)
        .await
        .map_err(|e| create_error_result(http_status::BAD_GATEWAY, &e, None, None))?;
    if !(200..300).contains(&status) {
        return Err(upstream_error(status, body_text).await);
    }
    let data: JsonValue = serde_json::from_str(&body_text).unwrap_or(JsonValue::Null);
    let text = data
        .get("text")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string();
    let segments = extract_additional_format(&data, extra_format.as_deref());

    if raw_format.is_some() {
        let rendered = match &segments {
            Some(JsonValue::String(s)) => s.clone(),
            Some(other) => serde_json::to_string(other).unwrap_or_default(),
            None => text.clone(),
        };
        return Ok(text_response(&rendered));
    }
    if fmt == "verbose_json" {
        let mut out = serde_json::Map::new();
        out.insert("text".into(), JsonValue::String(text));
        out.insert(
            "language".into(),
            data.get("language_code").cloned().unwrap_or(JsonValue::Null),
        );
        if let Some(v) = data.get("language_probability") {
            if !v.is_null() {
                out.insert("language_probability".into(), v.clone());
            }
        }
        if let Some(words) = data.get("words").filter(|w| w.is_array()) {
            out.insert("words".into(), words.clone());
        }
        if let Some(v) = data.get("num_speakers") {
            if !v.is_null() {
                out.insert("num_speakers".into(), v.clone());
            }
        }
        if let Some(seg) = segments {
            out.insert("segments".into(), seg);
        }
        return Ok(json_response(&JsonValue::Object(out)));
    }
    if fmt == "text" {
        return Ok(text_response(&text));
    }
    Ok(json_response(&json!({ "text": text })))
}

/// `transcribeHuggingFace` asal.
async fn transcribe_huggingface(
    cfg: &JsonValue,
    file: &SttFile,
    model: &str,
    token: Option<&str>,
) -> SttOutcome {
    if model.contains("..") || model.contains("//") {
        return Err(create_error_result(400, "Invalid model ID", None, None));
    }
    let url = format!("{}/{}", cfg_base_url(cfg).trim_end_matches('/'), model);
    let mut header_pairs = build_auth_headers(cfg, token);
    header_pairs.push(("Content-Type".into(), resolve_audio_content_type(file)));
    let response = reqwest::Client::new()
        .post(&url)
        .headers(headers_map(&header_pairs))
        .body(file.bytes.clone())
        .send()
        .await
        .map_err(|e| create_error_result(http_status::BAD_GATEWAY, &e.to_string(), None, None))?;
    let status = response.status().as_u16();
    let body_text = response.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(upstream_error(status, body_text).await);
    }
    let data: JsonValue = serde_json::from_str(&body_text).unwrap_or(JsonValue::Null);
    let text = data
        .get("text")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string();
    Ok(json_response(&json!({ "text": text })))
}

/// `transcribeOpenAICompatible` asal.
async fn transcribe_openai_compatible(
    cfg: &JsonValue,
    file: &SttFile,
    model: &str,
    token: Option<&str>,
    form_data: &FormData,
) -> SttOutcome {
    let mut parts: Vec<MultipartPart> = vec![
        MultipartPart::File {
            name: "file".into(),
            file: file.clone(),
        },
        MultipartPart::Text {
            name: "model".into(),
            value: model.to_string(),
        },
    ];
    for key in ["language", "prompt", "response_format", "temperature"] {
        if let Some(v) = form_data.get(key) {
            if !v.is_empty() {
                parts.push(MultipartPart::Text {
                    name: key.to_string(),
                    value: v,
                });
            }
        }
    }
    let (status, text, content_type) = post_multipart(cfg, token, &parts)
        .await
        .map_err(|e| create_error_result(http_status::BAD_GATEWAY, &e, None, None))?;
    if !(200..300).contains(&status) {
        return Err(upstream_error(status, text).await);
    }
    Ok(SttResult {
        success: true,
        response: SttResponseData {
            status: 200,
            headers: vec![
                ("Content-Type".into(), content_type),
                ("Access-Control-Allow-Origin".into(), "*".into()),
            ],
            body: text,
        },
    })
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/sttCore.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_sse_handlers_stt_core_helpers() {
        let cfg = json!({ "authHeader": "xi-api-key" });
        assert_eq!(
            build_auth_headers(&cfg, Some("tok")),
            vec![("xi-api-key".to_string(), "tok".to_string())]
        );
        assert!(build_auth_headers(&cfg, None).is_empty());

        let f = SttFile::new(vec![1], "a.MP3", "");
        assert_eq!(resolve_audio_content_type(&f), "audio/mpeg");
        let f2 = SttFile::new(vec![1], "a.bin", "audio/ogg");
        assert_eq!(resolve_audio_content_type(&f2), "audio/ogg");

        let data = json!({
            "additional_formats": [{ "format": "seg_json", "content": "[{\"a\":1}]" }]
        });
        assert_eq!(
            extract_additional_format(&data, Some("seg_json")),
            Some(json!([{"a": 1}]))
        );
        assert_eq!(
            extract_additional_format(&data, Some("srt")),
            None
        );

        assert_eq!(resolve_model_transport("gemini", "gemini-3.5-transcribe-live").as_deref(), Some("gemini-live"));
    }

    #[tokio::test]
    async fn open_sse_handlers_stt_core_missing_file_and_config() {
        let params = HandleSttParams {
            provider: "openai".into(),
            model: "whisper-1".into(),
            form_data: FormData::default(),
            credentials: None,
            stt_config: Some(json!({ "baseUrl": "https://api.openai.com/v1/audio/transcriptions" })),
            transport: None,
            cancelled: Arc::new(AtomicBool::new(false)),
            proxy_options: None,
        };
        let err = handle_stt_core(params).await.unwrap_err();
        assert_eq!(err.status, 400);
        assert_eq!(err.error, "Missing required field: file");

        let with_file = HandleSttParams {
            provider: "openai".into(),
            model: "whisper-1".into(),
            form_data: FormData::from_test_fields(vec![(
                "file".into(),
                SttFile::new(vec![1, 2], "a.wav", "audio/wav").into(),
            )]),
            credentials: None,
            stt_config: None,
            transport: None,
            cancelled: Arc::new(AtomicBool::new(false)),
            proxy_options: None,
        };
        let err = handle_stt_core(with_file).await.unwrap_err();
        assert_eq!(err.status, 400);
        assert!(err.error.contains("does not support STT"));
    }
}
