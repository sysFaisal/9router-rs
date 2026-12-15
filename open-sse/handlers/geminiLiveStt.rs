//! Port dari 9router `open-sse/handlers/geminiLiveStt.js` — 1:1.
//!
//! Gemini Live API realtime STT transport (`:bidiGenerateContent`
//! WebSocket). Kontrak marker/service sama persis asal; socket lifecycle
//! di sini, envelope/response shaping tetap di `sttCore`.
//!
//! Perbedaan yang dipaksa bahasa/deps:
//! - WebSocket global Node diganti `tokio-tungstenite` (feature
//!   `rustls-tls-native-roots`; cache lokal menyediakan crate-nya).
//!   Promise/timer JS menjadi `tokio::time::timeout` + polling flag
//!   `cancelled` (padanan `signal?.aborted`); pesan error dan status
//!   persis asal. Jalur tanpa-WebSocket asal (`!WS` Node < 22) tidak
//!   punya padanan di Rust karena crate selalu hadir — kegagalan dial
//!   memetakan ke `GeminiLiveError(502, "...websocket connection failed")`
//!   persis cabang `onError`/`catch` asal.
//! - Proxy untuk websocket: JS undici memakai proxy global process;
//!   di Rust dial langsung (proxy HTTP CONNECT untuk wss belum ada di
//!   jalur ini) — dicatat sebagai ponytail di `run_live_session`.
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

/// Seam transportasi WebSocket Live (marker ketersediaan untuk
/// pemanggil/tests; transport nyata di `run_live_session` via
/// `tokio-tungstenite`).
pub trait GeminiLiveTransport: Send + Sync {
    fn available(&self) -> bool;
}

/// Transpor default jalur-tanpa-crate (dipertahankan untuk pemanggil
/// lama; `run_live_session` memakai tungstenite langsung).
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
/// Urutan persis asal: dial → kirim setup → tunggu `setupComplete`
/// (deadline `setup_timeout`) → stream PCM per [`CHUNK_BYTES`] →
/// `audioStreamEnd` → kumpulkan `inputTranscription` sampai
/// `turnComplete` (deadline `turn_timeout` sejak setupComplete).
/// Pembatalan (`cancelled`) dipoll tiap frame masuk dan tiap 100ms
/// polling tunggu, memetakan ke error 504 asal.
///
/// ponytail: dial langsung tanpa proxy — jalur proxyFetch HTTP tidak
/// punya permukaan websocket; bila koneksi wajib lewat proxy
/// outbound, tambahkan HTTP CONNECT di sini. Token hanya masuk URL
/// `?key=` persis asal dan tidak pernah di-log.
pub async fn run_live_session(
    params: &GeminiLiveParams,
    buf: &[u8],
    system_text: &str,
    transcription_only: bool,
    setup_timeout: Duration,
    turn_timeout: Duration,
) -> Result<GeminiLiveResult, GeminiLiveError> {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    // rustls proses butuh CryptoProvider eksplisit bila fitur crate
    // hanya menyediakan ring (pola sama dengan jalur TLS lain di repo).
    // install_default idempoten: panggilan kedua gagal senyap.
    let _ = rustls::crypto::ring::default_provider().install_default();

    type LiveErr = GeminiLiveError;
    let cancelled = || params.cancelled.load(Ordering::SeqCst);

    if cancelled() {
        return Err(LiveErr::new("Transcription cancelled", 504));
    }

    let url = to_live_ws_url(&params.base_url, &params.token);
    // Dial (asal: `new WS(url)` + catch → 502 "websocket connection failed").
    let (mut ws, _resp) = match tokio_tungstenite::connect_async(url.as_str()).await {
        Ok(v) => v,
        Err(_) => {
            return Err(LiveErr::new(
                "Gemini Live websocket connection failed",
                502,
            ))
        }
    };

    // onOpen: kirim setup (asal gagal kirim → 502 "setup could not be sent").
    let setup = setup_frame(&params.model, transcription_only, system_text);
    if ws
        .send(Message::Text(setup.to_string().into()))
        .await
        .is_err()
    {
        let _ = ws.close(None).await;
        return Err(LiveErr::new(
            "Gemini Live setup could not be sent",
            502,
        ));
    }

    let mut text = String::new();
    let mut chunks: Vec<String> = Vec::new();
    let mut setup_complete = false;
    // Deadline aktif: setup dulu, lalu turn sesudah setupComplete (arm() asal).
    let mut deadline = tokio::time::Instant::now() + setup_timeout;
    let mut deadline_msg = "Gemini Live timed out waiting for setupComplete";

    loop {
        if cancelled() {
            let _ = ws.close(None).await;
            return Err(LiveErr::new("Transcription cancelled", 504));
        }
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let frame_fut = ws.next();
        let msg = tokio::time::timeout(remaining.min(Duration::from_millis(100)), frame_fut).await;
        let msg = match msg {
            Err(_) => {
                if tokio::time::Instant::now() >= deadline {
                    let _ = ws.close(None).await;
                    return Err(LiveErr::new(deadline_msg, 504));
                }
                continue;
            }
            Ok(None) => {
                // Socket tertutup tanpa close frame (padanan cabang onClose
                // code !== 1000; code 1000 hanya dari frame Close eksplisit).
                let partial_ok = !text.trim().is_empty();
                if partial_ok {
                    return Ok(GeminiLiveResult { text, chunks });
                }
                return Err(LiveErr::new(
                    "Gemini Live socket closed before completion",
                    502,
                ));
            }
            Ok(Some(Err(_))) => {
                return Err(LiveErr::new(
                    "Gemini Live websocket connection failed",
                    502,
                ));
            }
            Ok(Some(Ok(m))) => m,
        };

        match msg {
            Message::Text(t) => {
                let Some(frame) = parse_frame(t.as_str()) else { continue };
                if let Some(err) = frame.get("error") {
                    let _ = ws.close(None).await;
                    let status = err.get("status").and_then(|v| v.as_str()).unwrap_or("");
                    let message = err
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or("unknown");
                    let shown = if status.is_empty() {
                        format!("Gemini Live error: {message}")
                    } else {
                        format!("Gemini Live error ({status}): {message}")
                    };
                    return Err(LiveErr::new(shown, 502));
                }
                if frame.get("setupComplete").is_some() && !setup_complete {
                    setup_complete = true;
                    deadline = tokio::time::Instant::now() + turn_timeout;
                    deadline_msg = "Gemini Live transcription timed out";
                    // streamAudio() asal.
                    let mut send_failed: Option<&'static str> = None;
                    for chunk in buf.chunks(CHUNK_BYTES) {
                        let b64 = crate::open_sse_handlers_tts_providers_base::base64_encode(chunk);
                        let frame = audio_frame(&b64);
                        if ws
                            .send(Message::Text(frame.to_string().into()))
                            .await
                            .is_err()
                        {
                            send_failed =
                                Some("Gemini Live socket closed while streaming audio");
                            break;
                        }
                        if cancelled() {
                            let _ = ws.close(None).await;
                            return Err(LiveErr::new("Transcription cancelled", 504));
                        }
                    }
                    if send_failed.is_none() {
                        let end = audio_stream_end_frame();
                        if ws
                            .send(Message::Text(end.to_string().into()))
                            .await
                            .is_err()
                        {
                            send_failed =
                                Some("Gemini Live socket closed before audio ended");
                        }
                    }
                    if let Some(m) = send_failed {
                        let _ = ws.close(None).await;
                        return Err(LiveErr::new(m, 502));
                    }
                    continue;
                }
                let Some(sc) = frame.get("serverContent") else { continue };
                if !setup_complete {
                    continue;
                }
                let delta = sc
                    .get("inputTranscription")
                    .and_then(|v| v.get("text"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if !delta.trim().is_empty() {
                    text.push_str(delta);
                    chunks.push(delta.to_string());
                }
                if sc.get("turnComplete").and_then(|v| v.as_bool()) == Some(true) {
                    let _ = ws.close(None).await;
                    return Ok(GeminiLiveResult { text, chunks });
                }
            }
            Message::Binary(b) => {
                // parseFrame asal: String(data) lalu JSON.parse — binary
                // tak ter-parse menghasilkan null (diabaikan). Text frame
                // adalah jalur Live API; binary diteruskan ke parser sama.
                let lossy = String::from_utf8_lossy(&b);
                let Some(frame) = parse_frame(&lossy) else { continue };
                if frame.get("setupComplete").is_some() && !setup_complete {
                    // Frame biner setupComplete langka; perlakukan sama
                    // dengan jalur teks pada iterasi berikut lewat flag —
                    // kirim audio di sini juga agar sesi tidak menggantung.
                    setup_complete = true;
                    deadline = tokio::time::Instant::now() + turn_timeout;
                    deadline_msg = "Gemini Live transcription timed out";
                    for chunk in buf.chunks(CHUNK_BYTES) {
                        let b64 = crate::open_sse_handlers_tts_providers_base::base64_encode(chunk);
                        let f = audio_frame(&b64);
                        if ws.send(Message::Text(f.to_string().into())).await.is_err() {
                            let _ = ws.close(None).await;
                            return Err(LiveErr::new(
                                "Gemini Live socket closed while streaming audio",
                                502,
                            ));
                        }
                    }
                    let end = audio_stream_end_frame();
                    if ws.send(Message::Text(end.to_string().into())).await.is_err() {
                        let _ = ws.close(None).await;
                        return Err(LiveErr::new(
                            "Gemini Live socket closed before audio ended",
                            502,
                        ));
                    }
                }
            }
            Message::Close(_) => {
                // onClose asal: code 1000 + teks → sukses parsial; lain → 502.
                // tungstenite mengakhiri stream sesudah Close; teks yang
                // sudah terkumpul dipertahankan persis cabang asal.
                if !text.trim().is_empty() {
                    return Ok(GeminiLiveResult { text, chunks });
                }
                return Err(LiveErr::new(
                    "Gemini Live socket closed before completion",
                    502,
                ));
            }
            Message::Ping(p) => {
                let _ = ws.send(Message::Pong(p)).await;
            }
            _ => {}
        }
    }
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
        // Kontrak kini: transport tersedia (tokio-tungstenite). Pembatalan
        // sebelum dial tetap 504 terkendali tanpa panel jaringan.
        let params = GeminiLiveParams {
            base_url: "https://generativelanguage.googleapis.com/v1beta/models".into(),
            model: "gemini-2.5-flash-native-audio-preview-09-17".into(),
            token: "k".into(),
            fields: Vec::new(),
            cancelled: Arc::new(AtomicBool::new(true)),
        };
        let file = SttFile::new(vec![0u8; 1600], "audio.pcm", PCM_MIME);
        let err = transcribe_gemini_live(&params, &file, PCM_MIME)
            .await
            .unwrap_err();
        assert_eq!(err.status, 504);
        assert_eq!(err.message, "Transcription cancelled");
    }

    #[tokio::test]
    async fn open_sse_handlers_gemini_live_stt_dial_unreachable_fails_502() {
        // Dial ke host tak-terjangkau memetakan ke 502 terkendali
        // (cabang catch/onError asal), bukan panic.
        let params = GeminiLiveParams {
            base_url: "https://127.0.0.1:1/v1beta/models".into(),
            model: "gemini-2.5-flash-native-audio-preview-09-17".into(),
            token: "k".into(),
            fields: Vec::new(),
            cancelled: Arc::new(AtomicBool::new(false)),
        };
        let file = SttFile::new(vec![0u8; 1600], "audio.pcm", PCM_MIME);
        let err = transcribe_gemini_live(&params, &file, PCM_MIME)
            .await
            .unwrap_err();
        assert_eq!(err.status, 502);
        assert!(err.message.contains("websocket connection failed"));
    }
}
