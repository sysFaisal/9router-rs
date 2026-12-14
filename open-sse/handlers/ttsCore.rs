//! port dari 9router `open-sse/handlers/ttsCore.js` — 1:1.
//!
//! ponytail:
//! - `createErrorResult` dari `crate::open_sse_utils_error` (sudah terport
//!   & terdaftar di `src/main.rs`); `HTTP_STATUS` runtimeConfig parsial ->
//!   konstanta lokal di `_base` (nilai sama persis asal).
//! - `Response` JS -> [`HttpResponseData`] (status/header/body terurut),
//!   pola sama seperti `open_sse_utils_error`/`chatCore` existing.
//! - `err.status || 502`: [`TtsError`] membawa `status` opsional; pesan
//!   kosong -> `"TTS synthesis failed"` persis asal.
//! - Re-export voice fetchers diteruskan ke modul provider sibling.

#![allow(dead_code)]

use serde_json::{json, Value};

use crate::open_sse_handlers_tts_providers_base::{
    base64_decode, SynthesizeArgs, TtsError, TtsOutcome,
    HTTP_STATUS_BAD_GATEWAY, HTTP_STATUS_BAD_REQUEST,
};
use crate::open_sse_utils_error::create_error_result;

// Re-export voice fetchers + voices APIs for backward compat with existing routes
pub use crate::open_sse_handlers_tts_providers_elevenlabs::{
    fetch_elevenlabs_models, fetch_elevenlabs_voices,
};
pub use crate::open_sse_handlers_tts_providers_edge_tts::fetch_edge_tts_voices;
pub use crate::open_sse_handlers_tts_providers_local_device::fetch_local_device_voices;

/// Padanan `{ success, response }` / `{ success: false, status, error }` asal.
#[derive(Debug)]
pub struct TtsHttpResponse {
    pub success: bool,
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub error: Option<String>,
}

impl TtsHttpResponse {
    fn error(status: u16, message: &str) -> Self {
        let result = create_error_result(status, message, None, None);
        TtsHttpResponse {
            success: false,
            status,
            headers: vec![
                ("Content-Type".to_string(), "application/json".to_string()),
                ("Access-Control-Allow-Origin".to_string(), "*".to_string()),
            ],
            body: serde_json::to_vec(&result.response.body).unwrap_or_default(),
            error: Some(message.to_string()),
        }
    }
}

/// `createTtsResponse(base64Audio, format, responseFormat)` asal.
pub fn create_tts_response(
    base64_audio: &str,
    format: &str,
    response_format: &str,
) -> TtsHttpResponse {
    // JSON format: return base64 encoded audio
    if response_format == "json" {
        let body = json!({ "audio": base64_audio, "format": format }).to_string();
        return TtsHttpResponse {
            success: true,
            status: 200,
            headers: vec![
                ("Content-Type".to_string(), "application/json".to_string()),
                ("Access-Control-Allow-Origin".to_string(), "*".to_string()),
            ],
            body: body.into_bytes(),
            error: None,
        };
    }

    // Binary format (default): return raw audio
    let audio_buffer = base64_decode(base64_audio);
    TtsHttpResponse {
        success: true,
        status: 200,
        headers: vec![
            (
                "Content-Type".to_string(),
                format!("audio/{format}"),
            ),
            (
                "Content-Length".to_string(),
                audio_buffer.len().to_string(),
            ),
            ("Access-Control-Allow-Origin".to_string(), "*".to_string()),
        ],
        body: audio_buffer,
        error: None,
    }
}

fn streaming_response(content_type: String, body: Vec<u8>) -> TtsHttpResponse {
    TtsHttpResponse {
        success: true,
        status: 200,
        headers: vec![
            ("Content-Type".to_string(), content_type),
            ("Access-Control-Allow-Origin".to_string(), "*".to_string()),
        ],
        body,
        error: None,
    }
}

/// Argumen `handleTtsCore({ provider, model, input, credentials, ... })` asal.
#[derive(Debug, Clone, Copy)]
pub struct HandleTtsArgs<'a> {
    pub provider: &'a str,
    pub model: Option<&'a str>,
    pub input: Option<&'a str>,
    pub credentials: Option<&'a Value>,
    pub response_format: Option<&'a str>,
    pub language: Option<&'a str>,
    pub style: Option<&'a str>,
    pub options: Option<&'a Value>,
}

/// `handleTtsCore` asal.
pub async fn handle_tts_core(args: &HandleTtsArgs<'_>) -> TtsHttpResponse {
    let input = args.input.unwrap_or("");
    if input.trim().is_empty() {
        return TtsHttpResponse::error(
            HTTP_STATUS_BAD_REQUEST,
            "Missing required field: input",
        );
    }

    let response_format = args.response_format.unwrap_or("mp3");
    let trimmed = input.trim();
    let synth_args = SynthesizeArgs {
        text: trimmed,
        model: args.model,
        credentials: args.credentials,
        response_format,
        language: args.language,
        style: args.style,
        options: args.options,
    };

    // Special-case adapters (google-tts, edge-tts, local-device, elevenlabs,
    // openai, openrouter, gemini, xiaomi-mimo, ...)
    if crate::open_sse_handlers_tts_providers_index::has_special_adapter(args.provider) {
        match crate::open_sse_handlers_tts_providers_index::synthesize_special(
            args.provider,
            &synth_args,
        )
        .await
        {
            Some(Ok(outcome)) => {
                return match outcome {
                    // Adapter may return a full {success, response} (legacy)
                    TtsOutcome::Streaming {
                        content_type,
                        response,
                    } => {
                        let body = response.bytes().await.map(|b| b.to_vec()).unwrap_or_default();
                        streaming_response(content_type, body)
                    }
                    TtsOutcome::Audio(audio) => {
                        create_tts_response(&audio.base64, &audio.format, response_format)
                    }
                };
            }
            Some(Err(err)) => return error_from(&err),
            None => {}
        }
    }

    // Generic config-driven (hyperbolic, deepgram, nvidia, huggingface,
    // inworld, cartesia, playht, coqui, tortoise, qwen, ...)
    match crate::open_sse_handlers_tts_providers_index::synthesize_via_config(
        args.provider,
        trimmed,
        args.model,
        args.credentials,
        args.options,
    )
    .await
    {
        Ok(Some(audio)) => {
            return create_tts_response(&audio.base64, &audio.format, response_format);
        }
        Ok(None) => {
            return TtsHttpResponse::error(
                HTTP_STATUS_BAD_REQUEST,
                &format!(
                    "Provider '{}' does not support TTS via this route.",
                    args.provider
                ),
            );
        }
        Err(err) => return error_from(&err),
    }
}

fn error_from(err: &TtsError) -> TtsHttpResponse {
    let status = err.status.unwrap_or(HTTP_STATUS_BAD_GATEWAY);
    let message = if err.message.is_empty() {
        "TTS synthesis failed"
    } else {
        err.message.as_str()
    };
    TtsHttpResponse::error(status, message)
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/ttsCore.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_response_json_envelope() {
        let r = create_tts_response("aGVsbG8=", "mp3", "json");
        assert!(r.success);
        assert_eq!(r.headers[0].1, "application/json");
        let v: Value = serde_json::from_slice(&r.body).unwrap();
        assert_eq!(v["audio"], "aGVsbG8=");
        assert_eq!(v["format"], "mp3");
    }

    #[test]
    fn create_response_binary() {
        let r = create_tts_response("aGVsbG8=", "wav", "mp3");
        assert_eq!(r.headers[0].1, "audio/wav");
        assert_eq!(r.headers[1].1, "5");
        assert_eq!(r.body, b"hello");
    }

    #[tokio::test]
    async fn missing_input_is_400() {
        let r = handle_tts_core(&HandleTtsArgs {
            provider: "openai",
            model: None,
            input: Some("  "),
            credentials: None,
            response_format: None,
            language: None,
            style: None,
            options: None,
        })
        .await;
        assert_eq!(r.status, 400);
        assert_eq!(r.error.as_deref(), Some("Missing required field: input"));
    }

    #[tokio::test]
    async fn unknown_provider_is_400() {
        let r = handle_tts_core(&HandleTtsArgs {
            provider: "tidak-ada-provider",
            model: None,
            input: Some("hello"),
            credentials: None,
            response_format: None,
            language: None,
            style: None,
            options: None,
        })
        .await;
        assert_eq!(r.status, 400);
        assert_eq!(
            r.error.as_deref(),
            Some("Provider 'tidak-ada-provider' does not support TTS via this route.")
        );
    }
}
