//! port dari 9router `open-sse/handlers/ttsProviders/xiaomi-mimo.js` — 1:1.

#![allow(dead_code)]

use serde_json::{json, Value};

use crate::open_sse_handlers_tts_providers_base::{
    headers, parse_model_voice, post_json, SynthesizeArgs, TtsError, TtsOutcome, TtsResult,
};

const DEFAULT_MODEL: &str = "mimo-v2.5-tts";
const DEFAULT_VOICE: &str = "mimo_default";

/// Adapter `synthesize(text, model, credentials, responseFormat, {style, language})` asal.
pub async fn synthesize(args: &SynthesizeArgs<'_>) -> TtsResult<TtsOutcome> {
    let Some(api_key) = args.api_key().filter(|k| !k.is_empty()) else {
        return Err(TtsError::new("xiaomi-mimo API key required"));
    };
    synthesize_mimo(args.text, args.model, api_key, args.style, args.language).await
}

/// `synthesizeMiMo(text, model, apiKey, style, language)` asal.
pub async fn synthesize_mimo(
    text: &str,
    model: Option<&str>,
    api_key: &str,
    style: Option<&str>,
    language: Option<&str>,
) -> TtsResult<TtsOutcome> {
    let parsed = parse_model_voice(model, DEFAULT_MODEL, DEFAULT_VOICE, &[DEFAULT_MODEL]);

    // Language and style are soft instructions → prepend as a role:user message.
    // MiMo auto-detects the spoken language of the text; the hint only nudges it
    // (e.g. "Speak in English.") and is independent of the chosen voice.
    let mut instructions: Vec<String> = Vec::new();
    if let Some(lang) = language.filter(|s| !s.is_empty()) {
        instructions.push(format!("Speak in {lang}."));
    }
    if let Some(s) = style.filter(|s| !s.is_empty()) {
        instructions.push(s.to_string());
    }

    let mut messages = vec![json!({ "role": "assistant", "content": text })];
    if !instructions.is_empty() {
        messages.insert(
            0,
            json!({ "role": "user", "content": instructions.join(" ") }),
        );
    }

    let voice = if parsed.voice_id.is_empty() {
        DEFAULT_VOICE
    } else {
        parsed.voice_id.as_str()
    };
    let res = post_json(
        "https://api.xiaomimimo.com/v1/chat/completions",
        headers(&[
            ("Content-Type", "application/json"),
            ("Authorization", &format!("Bearer {api_key}")),
        ]),
        &json!({
            "model": parsed.model_id,
            "stream": false,
            "messages": messages,
            "audio": { "format": "wav", "voice": voice },
        }),
    )
    .await?;

    let status = res.status();
    let raw_text = res.text().await.unwrap_or_default();
    let mut data = Value::Object(serde_json::Map::new());
    if !raw_text.is_empty() {
        if let Ok(parsed_json) = serde_json::from_str::<Value>(&raw_text) {
            data = parsed_json;
        }
    }

    if !status.is_success() {
        let msg = data
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                if raw_text.is_empty() {
                    format!("MiMo TTS error ({status})")
                } else {
                    raw_text.clone()
                }
            });
        return Err(TtsError::new(msg));
    }

    let audio_value = data
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("audio"))
        .cloned();
    let audio = audio_value
        .as_ref()
        .and_then(|a| a.get("data"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let Some(audio) = audio else {
        let msg = data
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| "MiMo TTS returned no audio".to_string());
        return Err(TtsError::new(msg));
    };
    let format = audio_value
        .as_ref()
        .and_then(|a| a.get("format"))
        .and_then(Value::as_str)
        .unwrap_or("wav")
        .to_string();
    Ok(TtsOutcome::audio(audio.to_string(), format))
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/ttsProviders/xiaomi-mimo.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_voice_from_model() {
        let p = parse_model_voice(Some("mimo-v2.5-tts/Mia"), DEFAULT_MODEL, DEFAULT_VOICE, &[DEFAULT_MODEL]);
        assert_eq!(p.model_id, "mimo-v2.5-tts");
        assert_eq!(p.voice_id, "Mia");
    }
}
