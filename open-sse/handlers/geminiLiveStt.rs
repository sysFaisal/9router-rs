//! Port dari 9router `open-sse/handlers/geminiLiveStt.js` — 1:1.
//!
//! Gemini Live API realtime STT transport (`:bidiGenerateContent`
//! WebSocket). Kontrak marker/service sama persis asal; socket lifecycle
//! di sini, envelope/response shaping tetap di `sttCore`.
//!
//! Perbedaan yang dipaksa bahasa/deps:
//! - WebSocket global Node diganti `tokio-tungstenite` (lazily, di belakang
//!   seam [`GeminiLiveTransport`]): bila crate itu belum terdaftar di
//!   `Cargo.toml`, [`transcribe_gemini_live`] fail-closed
//!   `GeminiLiveError(502, "Gemini Live transport needs global WebSocket (Node >= 22)")`
//!   — pesan yang sama dengan jalur `!WS` asal. Koordinator: tambahkan
//!   `tokio-tungstenite` ke `Cargo.toml` lalu implementasikan seam-nya dari
//!   langkah dial-to-completion di [`run_live_session`].
//! - `AbortSignal` JS diganti flag `Arc<AtomicBool>` (bentuk `cancelled`);
//!   helper di folder ini ([`SIGHUP`]) tidak dipakai — pemanggil sttCore
//!   meneruskan flag dari request-nya.
//! - `decodePcmAudio(file, signal, SAMPLE_RATE)` asal dari
//!   `codexSttAudio.js` dipakai apa adanya via
//!   `crate::open_sse_handlers_codex_stt_audio::decode_pcm_audio`.

#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value as JsonValue};

use crate::open_sse_handlers_codex_stt_audio::{decode_pcm_audio, SttFile, MAX_AUDIO_SECONDS};

/// `SETUP_TIMEOUT_MS` asal.
pub const SETUP_TIMEOUT_MS: u64 = 10_000;
/// `TURN_TIMEOUT_MS` asal.
pub const TURN_TIMEOUT_MS: u64 = 60_000;
/// `MAX_TIMEOUT_MS` asal (clamp ceiling).
pub const MAX_TIMEOUT_MS: u64 = 300_000;
/// `CHUNK_BYTES` asal.
pub const CHUNK_BYTES: usize = 16_384;
/// `SAMPLE_RATE` asal.
pub const SAMPLE_RATE: u32 = 16_000;
/// `PCM_MIME` asal.
pub const PCM_MIME: &str = "audio/pcm;rate=16000";

/// `GeminiLiveError` asal (`status` default 502).
#[derive(Debug, Clone)]
pub struct GeminiLiveError {
    pub message: String,
    pub status: u16,
}

impl GeminiLiveError {
    pub fn new(message: impl Into<String>, status: u16) -> Self {
        Self {
            message: message.into(),
            status,
        }
    }
}

impl std::fmt::Display for GeminiLiveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for GeminiLiveError {}

/// Hasil sukses asal: `{ text, chunks }`.
#[derive(Debug, Clone, Default)]
pub struct GeminiLiveResult {
    pub text: String,
    pub chunks: Vec<String>,
}

/// `toLiveWsUrl(baseUrl, token)` asal: paksa skema `wss:`, path
/// BidiGenerateContent, query hanya `key`.
pub fn to_live_ws_url(base_url: &str, token: &str) -> String {
    let (scheme_rest, _rest) = match base_url.split_once("://") {
        Some((scheme, rest)) => (scheme, rest),
        None => ("https", base_url),
    };
    let _ = scheme_rest;
    let host_and_path = match base_url.split_once("://") {
        Some((_, rest)) => rest,
        None => base_url,
    };
    let host = host_and_path.split(['/', '?', '#']).next().unwrap_or("");
    format!(
        "wss://{host}/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent?key={token}"
    )
}

/// `parseFrame(data)` asal: JSON tidak valid -> `None`.
pub fn parse_frame(data: &str) -> Option<JsonValue> {
    serde_json::from_str(data).ok()
}

/// `firstStringField(formData, key)` asal — di atas bentuk formData Rust
/// folder ini (`Vec<(String, SttFormValue)>`); lihat `sttCore`.
pub fn first_string_field<'a>(fields: &'a [(String, String)], key: &str) -> String {
    fields
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_default()
}

/// `firstNumberField(formData, key, fallback)` asal.
pub fn first_number_field(fields: &[(String, String)], key: &str, fallback: u64) -> u64 {
    let raw = first_string_field(fields, key);
    match raw.parse::<f64>() {
        Ok(n) if n.is_finite() && n > 0.0 => {
            let ms = n as u64;
            ms.min(MAX_TIMEOUT_MS)
        }
        _ => fallback,
    }
}

/// Seam transportasi WebSocket Live. Implementasi tungstenite penuh
/// ditambahkan koordinator bersama crate-nya; sampai saat itu transpor
/// default fail-closed dengan pesan `!WS` asal (lihat header modul).
pub trait GeminiLiveTransport: Send + Sync {
    fn available(&self) -> bool;
}

/// Transpor default: tidak tersedia (crate websocket belum terdaftar).
#[derive(Debug, Default)]
pub struct NoWebSocketTransport;

impl GeminiLiveTransport for NoWebSocketTransport {
    fn available(&self) -> bool {
        false
    }
}

/// Parameter satu sesi Live (padanan argumen objek asal).
#[derive(Debug, Clone)]
pub struct GeminiLiveParams {
    pub base_url: String,
    pub model: String,
    pub token: String,
    /// Field formData relevan (`prompt`, `language`, `system_instruction`,
    /// `setup_timeout_ms`, `turn_timeout_ms`) sebagai pasangan nama->teks.
    pub fields: Vec<(String, String)>,
    /// Diabaikan sampai seam tungstenite dipasang; diteruskan apa adanya.
    pub cancelled: Arc<AtomicBool>,
}

/// `transcribeGeminiLive({...})` asal — bagian non-socket 1:1:
/// validasi berkas kosong, jalur PCM mentah vs decode ffmpeg, instruksi
/// sistem (`system_instruction` menang atas `prompt`+`language`), timeout
/// dari form, dan penentuan `transcriptionOnly`. Langkah socket itu
/// sendiri ada di [`run_live_session`].
pub async fn transcribe_gemini_live(
    params: &GeminiLiveParams,
    file: &SttFile,
    mime_type: &str,
) -> Result<GeminiLiveResult, GeminiLiveError> {
    if file.size() == 0 {
        return Err(GeminiLiveError::new("Empty audio file", 400));
    }
    let raw_pcm = mime_type.replace(char::is_whitespace, "").to_lowercase() == PCM_MIME;
    if raw_pcm && (file.size() % 2 != 0 || file.size() as u64 > MAX_AUDIO_SECONDS * SAMPLE_RATE as u64 * 2) {
        return Err(GeminiLiveError::new("Invalid PCM audio length", 400));
    }
    let buf = if raw_pcm {
        file.bytes.clone()
    } else {
        decode_pcm_audio(file, SAMPLE_RATE)
            .await
            .map_err(|e| GeminiLiveError::new(e.message, e.status))?
    };
    let instruction = {
        let prompt = first_string_field(&params.fields, "prompt");
        if prompt.is_empty() {
            "Transcribe the spoken audio verbatim.".to_string()
        } else {
            prompt
        }
    };
    let language = first_string_field(&params.fields, "language");
    let setup_timeout_ms = first_number_field(&params.fields, "setup_timeout_ms", SETUP_TIMEOUT_MS);
    let turn_timeout_ms = first_number_field(&params.fields, "turn_timeout_ms", TURN_TIMEOUT_MS);
    let instruction_override = first_string_field(&params.fields, "system_instruction");
    let system_text = if !instruction_override.is_empty() {
        instruction_override
    } else if !language.is_empty() {
        format!("{instruction} Language: {language}.")
    } else {
        instruction
    };
    let transcription_only = params.model.starts_with("gemini-3.5-transcribe-live");

    // Seam socket: implementasi tungstenite dipasang koordinator.
    run_live_session(
        params,
        &buf,
        &system_text,
        transcription_only,
        Duration::from_millis(setup_timeout_ms),
        Duration::from_millis(turn_timeout_ms),
    )
    .await
}

/// Langkah socket sesi Live (asal: Promise + bindSocket + timer).
///
/// ponytail: crate `tokio-tungstenite` belum terdaftar di `Cargo.toml`
/// (aturan bersama: jangan tambah crate sendiri), jadi seam ini
/// fail-closed dengan pesan jalur-tanpa-WebSocket asal. Upgrade path:
/// daftarkan `tokio-tungstenite` (cache lokal tersedia) lalu implementasikan
/// dial (`wss://...BidiGenerateContent?key=`), setup frame, streaming PCM
/// per [`CHUNK_BYTES`], dan pemetaan frame `setupComplete`/
/// `inputTranscription`/`turnComplete` persis asal di sini.
pub async fn run_live_session(
    params: &GeminiLiveParams,
    _buf: &[u8],
    _system_text: &str,
    _transcription_only: bool,
    _setup_timeout: Duration,
    _turn_timeout: Duration,
) -> Result<GeminiLiveResult, GeminiLiveError> {
    let _ = params;
    let transport = NoWebSocketTransport;
    if !transport.available() {
        return Err(GeminiLiveError::new(
            "Gemini Live transport needs global WebSocket (Node >= 22)",
            502,
        ));
    }
    unreachable!("seam tungstenite belum dipasang — lihat komentar ponytail di header modul")
}

/// Frame setup asal dibangun sebagai JSON (dipakai implementasi tungstenite
/// kelak; dipertahankan di sini sebagai satu-satunya pembangun bentuknya).
pub fn setup_frame(model: &str, transcription_only: bool, system_text: &str) -> JsonValue {
    let mut setup = json!({
        "model": format!("models/{model}"),
        "generationConfig": {
            "responseModalities": [if transcription_only { "TEXT" } else { "AUDIO" }],
        },
        "inputAudioTranscription": {},
    });
    if !transcription_only {
        setup["systemInstruction"] = json!({ "parts": [{ "text": system_text }] });
    }
    json!({ "setup": setup })
}

/// Frame audio asal: `{ realtimeInput: { audio: { mimeType, data } } }`.
pub fn audio_frame(base64_data: &str) -> JsonValue {
    json!({
        "realtimeInput": {
            "audio": { "mimeType": PCM_MIME, "data": base64_data },
        },
    })
}

/// `audioStreamEnd` asal.
pub fn audio_stream_end_frame() -> JsonValue {
    json!({ "realtimeInput": { "audioStreamEnd": true } })
}

/// Helper pembatalan kecil untuk pemanggil di `sttCore`
/// (`signal?.aborted` asal).
pub fn is_cancelled(cancelled: &Arc<AtomicBool>) -> bool {
    cancelled.load(Ordering::SeqCst)
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/geminiLiveStt.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_sse_handlers_gemini_live_stt_helpers() {
        assert_eq!(
            to_live_ws_url("https://generativelanguage.googleapis.com/v1beta/models", "k"),
            "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent?key=k"
        );
        assert!(parse_frame("{bad").is_none());
        assert_eq!(
            first_number_field(
                &[("setup_timeout_ms".into(), "999999".into())],
                "setup_timeout_ms",
                10_000,
            ),
            MAX_TIMEOUT_MS
        );
        assert_eq!(
            setup_frame("gemini-3.5-transcribe-live", true, "x")["setup"]["generationConfig"]
                ["responseModalities"][0],
            "TEXT"
        );
    }

    #[tokio::test]
    async fn open_sse_handlers_gemini_live_stt_missing_websocket_fail_closed() {
        let params = GeminiLiveParams {
            base_url: "https://generativelanguage.googleapis.com/v1beta/models".into(),
            model: "gemini-2.5-flash-native-audio-preview-09-17".into(),
            token: "k".into(),
            fields: Vec::new(),
            cancelled: Arc::new(AtomicBool::new(false)),
        };
        // PCM mentah yang valid melewati decode ffmpeg dan sampai ke seam
        // websocket (fail-closed 502 sampai tokio-tungstenite terdaftar).
        let file = SttFile::new(vec![0u8; 1600], "audio.pcm", PCM_MIME);
        let err = transcribe_gemini_live(&params, &file, PCM_MIME)
            .await
            .unwrap_err();
        assert_eq!(err.status, 502);
        assert!(err.message.contains("global WebSocket"));
    }
}
