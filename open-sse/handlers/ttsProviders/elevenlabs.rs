//! port dari 9router `open-sse/handlers/ttsProviders/elevenlabs.js` — 1:1.
//!
//! ponytail: cache `Map` JS per API key -> `HashMap` statis; `Date.now()` ->
//! [`crate::open_sse_handlers_tts_providers_base::now_ms`].

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::{json, Value};

use crate::open_sse_handlers_tts_providers_base::{
    base64_encode, fetch_with, headers, now_ms, SynthesizeArgs, TtsError, TtsOutcome,
    TtsResult,
};

const VOICES_TTL: u64 = 24 * 60 * 60 * 1000;
const MODELS_TTL: u64 = 24 * 60 * 60 * 1000;

static VOICES_CACHE: Mutex<Option<HashMap<String, (Value, u64)>>> = Mutex::new(None);
static MODELS_CACHE: Mutex<Option<HashMap<String, (Value, u64)>>> = Mutex::new(None);

fn cache_get(cache: &Mutex<Option<HashMap<String, (Value, u64)>>>, key: &str, ttl: u64) -> Option<Value> {
    let guard = cache.lock().unwrap();
    let map = guard.as_ref()?;
    let (v, at) = map.get(key)?;
    if now_ms() - *at < ttl {
        Some(v.clone())
    } else {
        None
    }
}

fn cache_put(cache: &Mutex<Option<HashMap<String, (Value, u64)>>>, key: &str, v: Value) {
    let mut guard = cache.lock().unwrap();
    guard
        .get_or_insert_with(HashMap::new)
        .insert(key.to_string(), (v, now_ms()));
}

/// `fetchElevenLabsVoices(apiKey)` asal.
pub async fn fetch_elevenlabs_voices(api_key: &str) -> TtsResult<Value> {
    if api_key.is_empty() {
        return Err(TtsError::new("ElevenLabs API key required"));
    }
    if let Some(cached) = cache_get(&VOICES_CACHE, api_key, VOICES_TTL) {
        return Ok(cached);
    }
    let res = fetch_with(
        "https://api.elevenlabs.io/v1/voices",
        "GET",
        headers(&[
            ("xi-api-key", api_key),
            ("Content-Type", "application/json"),
        ]),
        None,
    )
    .await
    .map_err(TtsError::new)?;
    if !res.status().is_success() {
        return Err(TtsError::new(format!(
            "ElevenLabs voices fetch failed: {}",
            res.status()
        )));
    }
    let data: Value = res
        .json()
        .await
        .map_err(|e| TtsError::new(e.to_string()))?;
    // Normalize: derive lang from labels for grouping
    let voices = data
        .get("voices")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|v| {
            let lang = v
                .get("labels")
                .and_then(|l| l.get("language"))
                .and_then(Value::as_str)
                .unwrap_or("en")
                .to_string();
            let mut v = v;
            if let Some(obj) = v.as_object_mut() {
                obj.insert("lang".to_string(), Value::String(lang));
            }
            v
        })
        .collect();
    let voices = Value::Array(voices);
    cache_put(&VOICES_CACHE, api_key, voices.clone());
    Ok(voices)
}

/// `fetchElevenLabsModels(apiKey)` asal.
///
/// Live TTS model list for this account (GET /v1/models needs a key). New
/// ElevenLabs models appear here without a 9Router release; callers fall
/// back to the static list.
pub async fn fetch_elevenlabs_models(api_key: &str) -> TtsResult<Value> {
    if api_key.is_empty() {
        return Err(TtsError::new("ElevenLabs API key required"));
    }
    if let Some(cached) = cache_get(&MODELS_CACHE, api_key, MODELS_TTL) {
        return Ok(cached);
    }
    let res = fetch_with(
        "https://api.elevenlabs.io/v1/models",
        "GET",
        headers(&[("xi-api-key", api_key)]),
        None,
    )
    .await
    .map_err(TtsError::new)?;
    if !res.status().is_success() {
        return Err(TtsError::new(format!(
            "ElevenLabs models fetch failed: {}",
            res.status()
        )));
    }
    let list: Value = res
        .json()
        .await
        .map_err(|e| TtsError::new(e.to_string()))?;
    let models = Value::Array(
        list.as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|m| {
                m.get("can_do_text_to_speech").and_then(Value::as_bool) == Some(true)
                    && m.get("requires_alpha_access").and_then(Value::as_bool) != Some(true)
            })
            .map(|m| {
                let id = m.get("model_id").cloned().unwrap_or(Value::Null);
                let name = m
                    .get("name")
                    .cloned()
                    .filter(|v| v.as_str().map(|s| !s.is_empty()).unwrap_or(false))
                    .unwrap_or_else(|| id.clone());
                json!({ "id": id, "name": name, "type": "tts" })
            })
            .collect(),
    );
    cache_put(&MODELS_CACHE, api_key, models.clone());
    Ok(models)
}

// OpenAI-style response_format → ElevenLabs output_format. PCM/WAV at 24 kHz
// match OpenAI's `pcm` and stay available below the Pro tier (44.1 kHz is
// Pro-only).
fn output_format(response_format: &str) -> (&'static str, &'static str) {
    match response_format {
        "opus" => ("opus_48000_128", "opus"),
        "wav" => ("wav_24000", "wav"),
        "pcm" => ("pcm_24000", "pcm"),
        _ => ("mp3_44100_128", "mp3"),
    }
}

// ElevenLabs-native request fields a client may pass through on
// /v1/audio/speech. Anything omitted keeps the voice's own stored settings.
const PASSTHROUGH_FIELDS: &[&str] = &[
    "voice_settings",
    "seed",
    "apply_text_normalization",
    "previous_text",
    "next_text",
    "pronunciation_dictionary_locators",
];

/// Parse `model` -> (modelId, voiceId) persis asal.
pub fn parse_model_voice_elevenlabs(
    model: Option<&str>,
    options: Option<&Value>,
) -> (String, String) {
    let mut model_id = "eleven_flash_v2_5".to_string();
    let mut voice_id = model.unwrap_or("").to_string();
    if let Some(m) = model {
        if m.contains('/') {
            let mut parts = m.splitn(2, '/');
            model_id = parts.next().unwrap_or("").to_string();
            voice_id = parts.next().unwrap_or("").to_string();
        } else if m.starts_with("eleven_") {
            if let Some(v) = options.and_then(|o| o.get("voice")).and_then(Value::as_str) {
                if !v.is_empty() {
                    // OpenAI-style clients send the voice as its own field:
                    // "elevenlabs/eleven_v4" + voice.
                    model_id = m.to_string();
                    voice_id = v.to_string();
                }
            }
        }
    }
    (model_id, voice_id)
}

/// Adapter `synthesize(...)` asal.
pub async fn synthesize(args: &SynthesizeArgs<'_>) -> TtsResult<TtsOutcome> {
    let Some(api_key) = args.api_key().filter(|k| !k.is_empty()) else {
        return Err(TtsError::new("ElevenLabs API key required"));
    };
    let (model_id, voice_id) =
        parse_model_voice_elevenlabs(args.model, args.options);

    // response_format "json" is the router's base64 envelope, not a codec → mp3.
    let (param, fmt) = output_format(args.response_format);

    let mut body = json!({ "text": args.text, "model_id": model_id });
    if let Some(language) = args.language {
        body["language_code"] = json!(language);
    }
    for key in PASSTHROUGH_FIELDS {
        if let Some(v) = args.option_value(key) {
            body[key] = v.clone();
        }
    }

    let url = format!(
        "https://api.elevenlabs.io/v1/text-to-speech/{}?output_format={}",
        crate::open_sse_handlers_tts_providers_base::encode_uri_component(&voice_id),
        param
    );
    let res = crate::open_sse_handlers_tts_providers_base::post_json(
        &url,
        headers(&[
            ("xi-api-key", api_key),
            ("Content-Type", "application/json"),
        ]),
        &body,
    )
    .await?;
    if !res.status().is_success() {
        let status = res.status().as_u16();
        let err: Value = res.json().await.unwrap_or(Value::Null);
        // 400/404/422 name a bad voice, model or body: the request is at
        // fault, not the key, so report 400 and keep the account out of
        // cooldown. Other statuses pass through.
        let mapped = if [400u16, 404, 422].contains(&status) {
            400
        } else {
            status
        };
        let msg = err
            .get("detail")
            .and_then(|d| d.get("message"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("ElevenLabs TTS failed: {}", status));
        return Err(TtsError::with_status(mapped, msg));
    }
    let buf = res
        .bytes()
        .await
        .map_err(|e| TtsError::new(e.to_string()))?;
    if buf.len() < 1024 {
        return Err(TtsError::new("ElevenLabs TTS returned empty audio"));
    }
    Ok(TtsOutcome::audio(base64_encode(&buf), fmt))
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/ttsProviders/elevenlabs.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn output_format_mapping() {
        assert_eq!(output_format("mp3"), ("mp3_44100_128", "mp3"));
        assert_eq!(output_format("opus"), ("opus_48000_128", "opus"));
        assert_eq!(output_format("wav"), ("wav_24000", "wav"));
        assert_eq!(output_format("pcm"), ("pcm_24000", "pcm"));
        assert_eq!(output_format("json"), ("mp3_44100_128", "mp3"));
    }

    #[test]
    fn parse_model_and_voice() {
        assert_eq!(
            parse_model_voice_elevenlabs(None, None),
            ("eleven_flash_v2_5".into(), "".into())
        );
        assert_eq!(
            parse_model_voice_elevenlabs(Some("eleven_v4/voice1"), None),
            ("eleven_v4".into(), "voice1".into())
        );
        assert_eq!(
            parse_model_voice_elevenlabs(Some("eleven_v4"), Some(&json!({"voice": "v1"}))),
            ("eleven_v4".into(), "v1".into())
        );
        assert_eq!(
            parse_model_voice_elevenlabs(Some("bare-voice"), Some(&json!({"voice": "v1"}))),
            ("eleven_flash_v2_5".into(), "bare-voice".into())
        );
    }
}
