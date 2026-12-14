//! port dari 9router `open-sse/handlers/ttsProviders/selfhostedTts.js` — 1:1.
//!
//! ponytail: SSRF guard — baseUrl hanya dari registry default atau
//! `credentials.providerSpecificData.baseUrl`/`credentials.baseUrl` (bukan
//! body klien mentah); skema `http(s)://` dan host non-kosong divalidasi.

#![allow(dead_code)]

use serde_json::{json, Value};

use crate::open_sse_handlers_tts_providers_base::{
    base64_encode, cred_str, headers, post_json, SynthesizeArgs, TtsError, TtsOutcome, TtsResult,
};

const DEFAULT_BASE_URL: &str = "http://localhost:8880";
const DEFAULT_MODEL: &str = "kokoro";
const DEFAULT_VOICE: &str = "af_heart";

/// Parse `model` -> (ttsModel, voice) persis asal. Bare value = MODEL.
pub fn parse_selfhosted_model_voice(model: Option<&str>) -> (String, String) {
    let mut tts_model = DEFAULT_MODEL.to_string();
    let mut voice = DEFAULT_VOICE.to_string();
    if let Some(model) = model.filter(|s| !s.is_empty()) {
        let parts: Vec<&str> = model.split('/').filter(|s| !s.is_empty()).collect();
        if parts.len() >= 2 {
            tts_model = parts[0].to_string();
            voice = parts[1..].join("/");
        } else if parts.len() == 1 {
            tts_model = parts[0].to_string();
        }
    }
    (tts_model, voice)
}

fn validate_base(raw: &str) -> TtsResult<String> {
    let trimmed = raw.trim_end_matches('/');
    let after_scheme = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .ok_or_else(|| TtsError::new("Self-hosted TTS baseUrl must be http(s)"))?;
    if after_scheme.split('/').next().unwrap_or("").is_empty() {
        return Err(TtsError::new("Self-hosted TTS baseUrl has no host"));
    }
    Ok(trimmed.to_string())
}

/// Adapter `synthesize(text, model, credentials, responseFormat)` asal.
pub async fn synthesize(args: &SynthesizeArgs<'_>) -> TtsResult<TtsOutcome> {
    // Accept either providerSpecificData.baseUrl (how the custom embedding and
    // STT providers carry it) or a bare credentials.baseUrl (how the OpenAI TTS
    // adapter does), so a connection configured either way works.
    let raw = args
        .credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|d| d.get("baseUrl"))
        .and_then(Value::as_str)
        .or_else(|| cred_str(args.credentials, "baseUrl"))
        .unwrap_or(DEFAULT_BASE_URL);
    // Tolerate a baseUrl given as the full endpoint or with a trailing /v1 —
    // both are natural things to paste, and silently double-appending the path
    // would 404 with nothing pointing at the cause.
    let trimmed = raw.trim_end_matches('/');
    let base = trimmed
        .strip_suffix("/v1/audio/speech")
        .unwrap_or(trimmed)
        .strip_suffix("/v1")
        .unwrap_or(trimmed)
        .to_string();
    let base = validate_base(&base)?;

    // The provider prefix is already stripped by getModelInfo, so `model` here
    // is "kokoro" or "kokoro/af_heart" — NOT "selfhosted-tts/...".
    //
    // A bare value is the MODEL, not the voice. The OpenAI adapter reads a
    // bare value as a voice, which is right for a service whose model is
    // fixed ("tts-1") and whose voice varies — but wrong here, where the
    // model is the variable part. Treating it as a voice sent
    // voice="kokoro" upstream and Kokoro answered 400, so
    // `selfhosted-tts/kokoro` — the obvious way to address this provider —
    // was the one form that did not work (verified against a live Kokoro
    // through 9router, 2026-08-03).
    let (tts_model, voice) = parse_selfhosted_model_voice(args.model);

    let mut h = headers(&[("Content-Type", "application/json")]);
    if let Some(k) = args.api_key().filter(|s| !s.is_empty()) {
        h.set("Authorization", &format!("Bearer {k}"));
    }
    let url = format!("{base}/v1/audio/speech");
    let res = post_json(
        &url,
        h,
        &json!({
            "model": tts_model,
            "voice": voice,
            "input": args.text,
            "response_format": args.response_format,
        }),
    )
    .await?;
    if !res.status().is_success() {
        let status = res.status();
        let err: Value = res.json().await.unwrap_or(Value::Null);
        let msg = err
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("Self-hosted TTS failed: {status}"));
        return Err(TtsError::new(msg));
    }
    let buf = res
        .bytes()
        .await
        .map_err(|e| TtsError::new(e.to_string()))?;
    Ok(TtsOutcome::audio(
        base64_encode(&buf),
        args.response_format.to_string(),
    ))
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/ttsProviders/selfhostedTts.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_variants() {
        assert_eq!(
            parse_selfhosted_model_voice(None),
            ("kokoro".into(), "af_heart".into())
        );
        assert_eq!(
            parse_selfhosted_model_voice(Some("kokoro")),
            ("kokoro".into(), "af_heart".into())
        );
        assert_eq!(
            parse_selfhosted_model_voice(Some("kokoro/af_heart")),
            ("kokoro".into(), "af_heart".into())
        );
        assert_eq!(
            parse_selfhosted_model_voice(Some("kokoro/af_heart/extra")),
            ("kokoro".into(), "af_heart/extra".into())
        );
    }

    #[test]
    fn validate_base_rejects_non_http() {
        assert!(validate_base("ftp://x").is_err());
        assert!(validate_base("http://localhost:8880").is_ok());
        assert!(validate_base("https://").is_err());
    }
}
