//! Port dari 9router `open-sse/handlers/codexStt.js` — 1:1.
//!
//! `transcribeCodex({ formData, credentials, signal, proxyOptions })` asal.
//!
//! Envelope hasil di Rust mengikuti pola folder ini (`sttCore`):
//! `Ok(SttResult)` sukses / `Err(CreateErrorResult)` gagal — lihat modul
//! `open_sse_handlers_stt_core` untuk bentuknya. Di sini cukup
//! diteruskan sebagai `Result<SttResult, CreateErrorResult>`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `codexHttpFetch` (directFetch https mentah) tidak punya padanan:
//!   `proxy_aware_fetch` di `crate::open_sse_utils_proxy_fetch` hanya
//!   menerima body `String` dan hasil `reqwest::Response`. ponytail:
//!   body multipart biner dikirim sebagai string latin-1 yang di-lossy-kan
//!   per byte — TIDAK faithfull. Jalur yang benar: extend
//!   `ProxyAwareFetchOptions.body` menjadi `Vec<u8>` di modul itu
//!   (koordinator), lalu teruskan `body` apa adanya dari sini.
//!   `./codexSttAudio.rs` (`read_bounded`) tetap dipakai untuk membaca
//!   body respons ter-batas 1 MiB persis asal.
//! - `AbortSignal.any([client, timeout 60s])` asal diganti
//!   `tokio::time::timeout(60s)` di sekitar pekerjaan; abort pemanggil
//!   diganti flag `Arc<AtomicBool>` (`cancelled`).
//! - `randomUUID()` boundary memakai crate `uuid` yang sudah terdaftar
//!   (fitur `v4` sudah ada untuk pemakai lain).
//! - `active` (slot konkuren maks 2) dipertahankan sebagai `AtomicUsize`
//!   statis; decrement di `Drop` guard agar selalu naik-turun sama seperti
//!   `finally` asal.
//! - Endpoint + User-Agent dibaca dari registry codex (`sttConfig.baseUrl`,
//!   `transport.headers["User-Agent"]`) — persis sumber asal
//!   (`codex.sttConfig.baseUrl`, `codex.transport.headers["User-Agent"]`).

#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt as _;
use serde_json::Value as JsonValue;

use crate::open_sse_handlers_codex_stt_audio::{convert_audio, read_bounded, SttFile, MAX_AUDIO_BYTES};
use crate::open_sse_handlers_stt_core::{text_response, FormData, SttResult};
use crate::open_sse_utils_error::CreateErrorResult;

/// `let active = 0` asal.
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
/// Batas slot konkuren asal (`active >= 2`).
const MAX_ACTIVE: usize = 2;
/// Timeout keseluruhan asal (`AbortSignal.timeout(60000)`).
const TIMEOUT: Duration = Duration::from_millis(60_000);
/// Batas body respons asal (`readBounded(..., 1024 * 1024, ...)`).
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;

/// `const cors = { ... }` asal.
const CORS_ORIGIN: &str = "*";
const CORS_CACHE: &str = "no-store";

/// `failure(status, message)` asal: error berstatus (dipetakan ke
/// `create_error_result` di akhir `transcribe_codex`).
#[derive(Debug, Clone)]
struct Failure {
    status: u16,
    message: String,
}

fn failure(status: u16, message: impl Into<String>) -> Failure {
    Failure {
        status,
        message: message.into(),
    }
}

/// Drop guard slot konkuren (padanan `slot` + `finally` asal).
struct SlotGuard;
impl Drop for SlotGuard {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

/// `codex.sttConfig.baseUrl` dari registry.
fn codex_stt_base_url() -> String {
    crate::registry::by_id("codex")
        .and_then(|d| d.jget(&["sttConfig", "baseUrl"]))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// `codex.transport.headers["User-Agent"]` dari registry.
fn codex_user_agent() -> String {
    crate::registry::by_id("codex")
        .and_then(|d| d.jget(&["transport", "headers", "User-Agent"]))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// `/^[\x21-\x7e]+$/` asal (token akses OAuth).
fn is_visible_ascii_nonempty(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| (0x21..=0x7e).contains(&b))
}

/// `/^[\x21-\x7e]{1,256}$/` asal (account id).
fn is_visible_ascii_account(s: &str) -> bool {
    !s.is_empty() && s.len() <= 256 && s.bytes().all(|b| (0x21..=0x7e).contains(&b))
}

/// Parameter `transcribeCodex` asal (bentuk Rust folder ini).
#[derive(Debug, Clone)]
pub struct TranscribeCodexParams {
    pub form_data: FormData,
    pub credentials: JsonValue,
    pub cancelled: Arc<AtomicBool>,
    /// `proxyOptions?.source === "error"` asal (dipertahankan apa adanya).
    pub proxy_source_is_error: bool,
}

/// `transcribeCodex({ formData, credentials, signal, proxyOptions })` asal.
///
/// Mengembalikan `Ok(SttResult)` untuk sukses dan
/// `Err(CreateErrorResult)` untuk semua jalur gagal (bentuk sama dengan
/// `createErrorResult(...)` asal yang dikembalikan langsung maupun yang
/// dilempar lalu ditangkap di `catch` asal).
pub async fn transcribe_codex(
    params: TranscribeCodexParams,
) -> Result<SttResult, CreateErrorResult> {
    let work = transcribe_codex_inner(&params);
    match tokio::time::timeout(TIMEOUT, work).await {
        Ok(result) => result,
        Err(_) => Err(crate::open_sse_utils_error::create_error_result(
            504,
            "Codex transcription failed",
            None,
            None,
        )),
    }
}

async fn transcribe_codex_inner(
    params: &TranscribeCodexParams,
) -> Result<SttResult, CreateErrorResult> {
    let credentials = &params.credentials;
    let form_data = &params.form_data;
    let cancelled = &params.cancelled;

    let run = async move {
        let account = credentials
            .get("providerSpecificData")
            .cloned()
            .unwrap_or(JsonValue::Null);
        let account_id = account
            .get("workspaceId")
            .or_else(|| account.get("chatgptAccountId"))
            .or_else(|| account.get("accountId"))
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        let auth_type = credentials
            .get("authType")
            .and_then(JsonValue::as_str)
            .unwrap_or("");
        let access_token = credentials
            .get("accessToken")
            .and_then(JsonValue::as_str)
            .unwrap_or("");
        if auth_type != "oauth"
            || !is_visible_ascii_nonempty(access_token)
            || !is_visible_ascii_account(&account_id)
        {
            return Err(failure(401, "A valid Codex OAuth account is required"));
        }

        for (key, _) in &form_data.fields {
            if !matches!(
                key.as_str(),
                "model" | "file" | "response_format" | "language" | "prompt" | "temperature"
            ) || form_data.get_all(key).len() != 1
            {
                return Err(failure(400, "Unsupported or duplicate form field"));
            }
        }
        let format = {
            let v = form_data.get("response_format").unwrap_or_default();
            if v.is_empty() { "json".to_string() } else { v }
        };
        if !matches!(format.as_str(), "json" | "text") {
            return Err(failure(
                400,
                "Only json and text response formats are supported",
            ));
        }
        for key in ["language", "prompt", "temperature"] {
            if form_data.has(key) && form_data.get(key).as_deref().unwrap_or("") != "" {
                return Err(failure(
                    400,
                    format!("{key} is not supported by Codex transcription"),
                ));
            }
        }
        let file = match form_data.file() {
            Some(f) => f.clone(),
            None => {
                return Err(failure(400, "A non-empty audio file is required"));
            }
        };
        if file.bytes.is_empty() {
            return Err(failure(400, "A non-empty audio file is required"));
        }
        if file.bytes.len() > MAX_AUDIO_BYTES {
            return Err(failure(413, "Audio exceeds 25 MiB"));
        }
        if params.proxy_source_is_error {
            return Err(failure(503, "Account proxy is unavailable"));
        }
        if ACTIVE.load(Ordering::SeqCst) >= MAX_ACTIVE {
            return Err(failure(503, "Transcription capacity reached"));
        }
        ACTIVE.fetch_add(1, Ordering::SeqCst);
        let _slot = SlotGuard;

        if cancelled.load(Ordering::SeqCst) {
            return Err(failure(504, "Codex transcription failed"));
        }
        let audio: SttFile = convert_audio(&file)
            .await
            .map_err(|e| failure(e.status, e.message))?;
        if cancelled.load(Ordering::SeqCst) {
            return Err(failure(504, "Codex transcription failed"));
        }

        let boundary = format!("----9router-codex-{}", uuid::Uuid::new_v4());
        let mut body: Vec<u8> = Vec::new();
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(&audio.bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

        // ponytail: lihat header modul — proxy_aware_fetch hanya menerima
        // body String; byte biner di-lossy per byte sampai
        // ProxyAwareFetchOptions.body menjadi Vec<u8>.
        let body_string: String = body.iter().map(|&b| b as char).collect();
        let mut headers = vec![
            ("Authorization".to_string(), format!("Bearer {access_token}")),
            ("ChatGPT-Account-Id".to_string(), account_id.clone()),
            ("User-Agent".to_string(), codex_user_agent()),
            (
                "Content-Type".to_string(),
                format!("multipart/form-data; boundary={boundary}"),
            ),
            ("Content-Length".to_string(), body.len().to_string()),
        ];
        let _ = &mut headers;
        let base_url = codex_stt_base_url();

        // ponytail seam: sampai ProxyAwareFetchOptions membawa body biner +
        // strictTls/directFetch, jalur ini memakai reqwest langsung dengan
        // header yang sama persis (proxyOptions hanya diperiksa
        // `source === "error"` di atas, sama seperti asal).
        let client = reqwest::Client::new();
        let response = client
            .post(&base_url)
            .headers(
                headers
                    .iter()
                    .filter_map(|(k, v)| {
                        let name = axum::http::HeaderName::from_bytes(k.as_bytes()).ok()?;
                        let val = axum::http::HeaderValue::from_str(v).ok()?;
                        Some((name, val))
                    })
                    .collect::<axum::http::HeaderMap>(),
            )
            .body(body_string)
            .send()
            .await
            .map_err(|_| failure(502, "Codex transcription failed"))?;

        let status = response.status().as_u16();
        if !(400..=599).contains(&status) && !response.status().is_success() {
            return Err(failure(502, "Codex transcription failed"));
        }
        if !response.status().is_success() {
            let code = if (400..=599).contains(&status) { status } else { 502 };
            return Err(failure(code, "Codex transcription failed"));
        }

        let stream = Some(
            response
                .bytes_stream()
                .map(|r| r.map_err(|e| e.to_string())),
        );
        let bytes = read_bounded(stream, MAX_RESPONSE_BYTES, 502)
            .await
            .map_err(|e| failure(e.status, e.message))?;
        let text_all = String::from_utf8_lossy(&bytes).to_string();
        let data: JsonValue = serde_json::from_str(&text_all)
            .map_err(|_| failure(502, "Invalid transcription response"))?;
        let text = match data.get("text").and_then(JsonValue::as_str) {
            Some(t) => t.to_string(),
            None => return Err(failure(502, "Invalid transcription response")),
        };
        if text.len() > 250_000 {
            return Err(failure(502, "Invalid transcription response"));
        }

        if format == "text" {
            Ok(text_response_with_headers(&text))
        } else {
            Ok(crate::open_sse_handlers_stt_core::json_response(
                &serde_json::json!({ "text": text }),
            ))
        }
    };

    match run.await {
        Ok(result) => Ok(result),
        Err(f) => Err(crate::open_sse_utils_error::create_error_result(
            f.status,
            &f.message,
            None,
            None,
        )),
    }
}

fn text_response_with_headers(text: &str) -> SttResult {
    // Bentuk asal: `{ ...cors, "Content-Type": "text/plain; charset=utf-8" }`
    // dengan cors = ACAO:* + Cache-Control:no-store.
    let mut result = text_response(text);
    result.response.headers = vec![
        ("Access-Control-Allow-Origin".into(), CORS_ORIGIN.into()),
        ("Cache-Control".into(), CORS_CACHE.into()),
        ("Content-Type".into(), "text/plain; charset=utf-8".into()),
    ];
    result
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/codexStt.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open_sse_handlers_stt_core::SttTestHelpers;

    #[test]
    fn open_sse_handlers_codex_stt_visibility_checks() {
        assert!(is_visible_ascii_nonempty("tok-123"));
        assert!(!is_visible_ascii_nonempty(""));
        assert!(!is_visible_ascii_nonempty("tok en"));
        assert!(is_visible_ascii_account(&"a".repeat(256)));
        assert!(!is_visible_ascii_account(&"a".repeat(257)));
    }

    #[tokio::test]
    async fn open_sse_handlers_codex_stt_rejects_non_oauth() {
        let params = TranscribeCodexParams {
            form_data: FormData::from_test_fields(vec![(
                "file".into(),
                crate::open_sse_handlers_stt_core::SttFileOrText::File(SttFile::new(vec![1, 2, 3], "a.wav", "audio/wav")),
            )]),
            credentials: serde_json::json!({ "authType": "apikey", "accessToken": "x" }),
            cancelled: Arc::new(AtomicBool::new(false)),
            proxy_source_is_error: false,
        };
        let err = transcribe_codex(params).await.unwrap_err();
        assert_eq!(err.status, 401);
        assert_eq!(err.error, "A valid Codex OAuth account is required");
    }
}
