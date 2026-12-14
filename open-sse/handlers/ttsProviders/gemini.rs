//! port dari 9router `open-sse/handlers/ttsProviders/gemini.js` — 1:1.
//!
//! ponytail:
//! - `PROVIDER_MEDIA["gemini"].ttsConfig` & `PROVIDER_MODELS` dibaca dari
//!   registry crate-root `crate::registry` (sama seperti akses
//!   `ttsConfig` lain di repo ini); `gemini-tts-models` tidak ada di
//!   registry -> slice kosong (perilaku sama dengan `|| []` di JS).
//! - `Buffer` PCM -> WAV ditulis manual persis asal; base64 via `_base`.

#![allow(dead_code)]

use serde_json::{json, Value};

use crate::open_sse_handlers_tts_providers_base::{
    base64_decode, base64_encode, headers, SynthesizeArgs, TtsError, TtsOutcome, TtsResult,
};

use crate::registry::by_id;

const FALLBACK_MODEL: &str = "gemini-3.1-flash-tts-preview";
const DEFAULT_VOICE: &str = "Kore";

// Gemini returns PCM 16-bit signed mono @ 24kHz
const SAMPLE_RATE: u32 = 24000;
const CHANNELS: u16 = 1;
const BITS_PER_SAMPLE: u16 = 16;

fn tts_base() -> Option<&'static str> {
    by_id("gemini")
        .and_then(|p| p.jget(&["ttsConfig", "baseUrl"]))
        .and_then(|v| v.as_str())
}

fn tts_config_models() -> Vec<&'static str> {
    by_id("gemini")
        .and_then(|p| p.jget(&["ttsConfig", "models"]))
        .and_then(|v| v.as_arr())
        .map(|arr| arr.iter().filter_map(|m| m.get("id").and_then(|i| i.as_str())).collect())
        .unwrap_or_default()
}

fn provider_tts_model_ids() -> Vec<&'static str> {
    by_id("gemini")
        .and_then(|p| p.models())
        .map(|arr| {
            arr.iter()
                .filter(|m| {
                    m.get("kind").and_then(|v| v.as_str()) == Some("tts")
                        || m.get("type").and_then(|v| v.as_str()) == Some("tts")
                })
                .filter_map(|m| m.get("id").and_then(|i| i.as_str()))
                .collect()
        })
        .unwrap_or_default()
}

/// KNOWN_MODELS asal (dedup, urutan pertama menang).
pub fn known_models() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for id in tts_config_models()
        .into_iter()
        .chain(provider_tts_model_ids())
    {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

pub fn default_model() -> String {
    known_models()
        .first()
        .map(|s| s.to_string())
        .unwrap_or_else(|| FALLBACK_MODEL.to_string())
}

// Parse "model/voice" — if input doesn't match a known TTS model, treat it
// as voice with default model
pub fn parse_gemini_model_voice(input: Option<&str>) -> (String, String) {
    let default_model = default_model();
    let Some(input) = input.filter(|s| !s.is_empty()) else {
        return (default_model, DEFAULT_VOICE.to_string());
    };
    for id in known_models() {
        if input == id {
            return (id.to_string(), DEFAULT_VOICE.to_string());
        }
        if let Some(rest) = input.strip_prefix(&format!("{id}/")) {
            return (id.to_string(), rest.to_string());
        }
    }
    (default_model, input.to_string())
}

// Build WAV header for raw PCM payload
pub fn pcm_to_wav(pcm: &[u8]) -> Vec<u8> {
    let data_size = pcm.len() as u32;
    let byte_rate = SAMPLE_RATE * CHANNELS as u32 * BITS_PER_SAMPLE as u32 / 8;
    let block_align = CHANNELS * BITS_PER_SAMPLE / 8;
    let mut header = vec![0u8; 44];
    header[0..4].copy_from_slice(b"RIFF");
    header[4..8].copy_from_slice(&(36 + data_size).to_le_bytes());
    header[8..12].copy_from_slice(b"WAVE");
    header[12..16].copy_from_slice(b"fmt ");
    header[16..20].copy_from_slice(&16u32.to_le_bytes());
    header[20..22].copy_from_slice(&1u16.to_le_bytes());
    header[22..24].copy_from_slice(&CHANNELS.to_le_bytes());
    header[24..28].copy_from_slice(&SAMPLE_RATE.to_le_bytes());
    header[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    header[32..34].copy_from_slice(&block_align.to_le_bytes());
    header[34..36].copy_from_slice(&BITS_PER_SAMPLE.to_le_bytes());
    header[36..40].copy_from_slice(b"data");
    header[40..44].copy_from_slice(&data_size.to_le_bytes());
    let mut out = header;
    out.extend_from_slice(pcm);
    out
}

// Build TTS prompt: add "Say [in {language}]:" prefix to force TTS mode
pub fn build_prompt(text: &str, language: Option<&str>) -> String {
    if text.contains(": ") {
        return text.to_string(); // user already provided style instruction
    }
    match language {
        Some(lang) => format!("Say in {lang}: {text}"),
        None => format!("Say: {text}"),
    }
}

/// Adapter `synthesize(text, model, credentials, _responseFormat, opts)` asal.
pub async fn synthesize(args: &SynthesizeArgs<'_>) -> TtsResult<TtsOutcome> {
    let Some(api_key) = args.api_key().filter(|k| !k.is_empty()) else {
        return Err(TtsError::new("No Gemini API key configured"));
    };
    let (model_id, voice_id) = parse_gemini_model_voice(args.model);
    let base = tts_base().unwrap_or_default();
    let url = format!("{base}/{model_id}:generateContent?key={api_key}");
    let body = json!({
        "contents": [{ "parts": [{ "text": build_prompt(args.text, args.language) }] }],
        "generationConfig": {
            "responseModalities": ["AUDIO"],
            "speechConfig": { "voiceConfig": { "prebuiltVoiceConfig": { "voiceName": voice_id } } },
        },
    });
    let res = crate::open_sse_handlers_tts_providers_base::post_json(
        &url,
        headers(&[("Content-Type", "application/json")]),
        &body,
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
            .unwrap_or_else(|| format!("Gemini TTS failed: {status}"));
        return Err(TtsError::new(msg));
    }
    let data: Value = res
        .json()
        .await
        .map_err(|e| TtsError::new(e.to_string()))?;
    let b64 = data
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(Value::as_array)
        .and_then(|parts| {
            parts
                .iter()
                .find_map(|p| p.get("inlineData").and_then(|d| d.get("data")).and_then(Value::as_str))
        });
    let Some(b64) = b64 else {
        let reason = data
            .get("candidates")
            .and_then(Value::as_array)
            .and_then(|c| c.first())
            .and_then(|c| c.get("finishReason"))
            .and_then(Value::as_str)
            .or_else(|| {
                data.get("promptFeedback")
                    .and_then(|f| f.get("blockReason"))
                    .and_then(Value::as_str)
            })
            .unwrap_or("unknown");
        return Err(TtsError::new(format!(
            "Gemini TTS returned no audio (finishReason: {reason}, voice: {voice_id}, model: {model_id})"
        )));
    };
    let wav = pcm_to_wav(&base64_decode(b64));
    Ok(TtsOutcome::audio(base64_encode(&wav), "wav"))
}

// Voice fetcher — return prebuilt voices (Gemini has no list API)
#[derive(Debug, Clone, Copy)]
pub struct PrebuiltVoice {
    pub id: &'static str,
    pub lang: &'static str,
    pub gender: &'static str,
}

pub const PREBUILT_VOICES: &[PrebuiltVoice] = &[
    PrebuiltVoice { id: "Zephyr", lang: "en", gender: "Female" },
    PrebuiltVoice { id: "Puck", lang: "en", gender: "Male" },
    PrebuiltVoice { id: "Charon", lang: "en", gender: "Male" },
    PrebuiltVoice { id: "Kore", lang: "en", gender: "Female" },
    PrebuiltVoice { id: "Fenrir", lang: "en", gender: "Male" },
    PrebuiltVoice { id: "Leda", lang: "en", gender: "Female" },
    PrebuiltVoice { id: "Orus", lang: "en", gender: "Male" },
    PrebuiltVoice { id: "Aoede", lang: "en", gender: "Female" },
    PrebuiltVoice { id: "Callirrhoe", lang: "en", gender: "Female" },
    PrebuiltVoice { id: "Autonoe", lang: "en", gender: "Female" },
    PrebuiltVoice { id: "Enceladus", lang: "en", gender: "Male" },
    PrebuiltVoice { id: "Iapetus", lang: "en", gender: "Male" },
    PrebuiltVoice { id: "Umbriel", lang: "en", gender: "Male" },
    PrebuiltVoice { id: "Algieba", lang: "en", gender: "Male" },
    PrebuiltVoice { id: "Despina", lang: "en", gender: "Female" },
    PrebuiltVoice { id: "Erinome", lang: "en", gender: "Female" },
    PrebuiltVoice { id: "Algenib", lang: "en", gender: "Male" },
    PrebuiltVoice { id: "Rasalgethi", lang: "en", gender: "Male" },
    PrebuiltVoice { id: "Laomedeia", lang: "en", gender: "Female" },
    PrebuiltVoice { id: "Achernar", lang: "en", gender: "Female" },
    PrebuiltVoice { id: "Alnilam", lang: "en", gender: "Male" },
    PrebuiltVoice { id: "Schedar", lang: "en", gender: "Male" },
    PrebuiltVoice { id: "Gacrux", lang: "en", gender: "Female" },
    PrebuiltVoice { id: "Pulcherrima", lang: "en", gender: "Female" },
    PrebuiltVoice { id: "Achird", lang: "en", gender: "Male" },
    PrebuiltVoice { id: "Zubenelgenubi", lang: "en", gender: "Male" },
    PrebuiltVoice { id: "Vindemiatrix", lang: "en", gender: "Female" },
    PrebuiltVoice { id: "Sadachbia", lang: "en", gender: "Male" },
    PrebuiltVoice { id: "Sadaltager", lang: "en", gender: "Male" },
    PrebuiltVoice { id: "Sulafat", lang: "en", gender: "Female" },
];

/// `fetchGeminiVoices()` asal.
pub async fn fetch_gemini_voices() -> Vec<Value> {
    PREBUILT_VOICES
        .iter()
        .map(|v| {
            json!({
                "voice_id": v.id,
                "name": v.id,
                "labels": { "language": v.lang, "gender": v.gender },
            })
        })
        .collect()
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/ttsProviders/gemini.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn voices_30_prebuilt() {
        let v = fetch_gemini_voices().await;
        assert_eq!(v.len(), 30);
        assert_eq!(v[0]["voice_id"], "Zephyr");
        assert_eq!(v[3]["labels"]["gender"], "Female");
    }

    #[test]
    fn pcm_to_wav_header() {
        let wav = pcm_to_wav(&[0u8; 4]);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(wav[4..8].try_into().unwrap()), 40);
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()), 4);
        assert_eq!(wav.len(), 48);
        assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 24000);
    }

    #[test]
    fn build_prompt_variants() {
        assert_eq!(build_prompt("hello: world", None), "hello: world");
        assert_eq!(build_prompt("hello", Some("Vietnamese")), "Say in Vietnamese: hello");
        assert_eq!(build_prompt("hello", None), "Say: hello");
    }

    #[test]
    fn parse_voice_only_uses_default_model() {
        let (model_id, voice_id) = parse_gemini_model_voice(Some("Zephyr"));
        assert_eq!(voice_id, "Zephyr");
        assert!(!model_id.is_empty());
        let (model_id, voice_id) = parse_gemini_model_voice(None);
        assert_eq!(voice_id, "Kore");
        assert!(!model_id.is_empty());
    }
}
