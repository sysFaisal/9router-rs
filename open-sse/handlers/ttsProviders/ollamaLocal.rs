//! port dari 9router `open-sse/handlers/ttsProviders/ollamaLocal.js` — 1:1.
//!
//! ponytail: `resolveOllamaLocalHost(credentials)` dari modul
//! `open_sse_config_providers` crate-root (sudah terport); `res.clone().text()`
//! JS -> body dibaca sekali lalu dipakai ulang untuk retry & error (urutan
//! retry sama).

#![allow(dead_code)]

use serde_json::{json, Value};

use crate::open_sse_handlers_tts_providers_base::{
    headers, post_json, response_to_base64, throw_upstream_error_text, SynthesizeArgs,
    TtsError, TtsOutcome, TtsResult,
};

use crate::open_sse_config_providers::resolve_ollama_local_host;

const DEFAULT_MODEL: &str = "phonon:multilingual";
const DEFAULT_VOICE: &str = "default";
const KNOWN_PHONON_VOICES: &[&str] = &["default", "zoey", "easton", "freya"];

/// Parse `model` -> (ttsModel, voice) persis asal.
pub fn parse_ollama_model_voice(model: Option<&str>) -> (String, String) {
    let mut tts_model = DEFAULT_MODEL.to_string();
    let mut voice = DEFAULT_VOICE.to_string();
    if let Some(model) = model.filter(|s| !s.is_empty()) {
        let parts: Vec<&str> = model.split('/').filter(|s| !s.is_empty()).collect();
        if parts.len() >= 2 {
            tts_model = parts[0].to_string();
            voice = parts[1..].join("/");
        } else if parts.len() == 1 {
            let val = parts[0];
            if val.starts_with("phonon") {
                tts_model = val.to_string();
                voice = DEFAULT_VOICE.to_string();
            } else {
                tts_model = DEFAULT_MODEL.to_string();
                voice = val.to_string();
            }
        }
    }
    (tts_model, voice)
}

fn is_known_voice(voice: &str) -> bool {
    KNOWN_PHONON_VOICES.contains(&voice)
}

/// Adapter `synthesize(text, model, credentials, responseFormat)` asal.
pub async fn synthesize(args: &SynthesizeArgs<'_>) -> TtsResult<TtsOutcome> {
    let raw_host = resolve_ollama_local_host(args.credentials);
    // `.replace(/\/+$/, "").replace(/\/v1\/audio\/speech$/, "").replace(/\/v1$/, "")`
    let trimmed = raw_host.trim_end_matches('/');
    let host = trimmed
        .strip_suffix("/v1/audio/speech")
        .unwrap_or(trimmed)
        .strip_suffix("/v1")
        .unwrap_or(trimmed)
        .to_string();

    let (mut tts_model, voice) = parse_ollama_model_voice(args.model);
    let _ = is_known_voice(&voice); // KNOWN_PHONON_VOICES asal (referensi)

    // Ollama /v1/audio/speech natively supports "wav" or "pcm".
    // If client requested "mp3" or "json" (or unspecified), request "wav" from Ollama.
    let upstream_format = if args.response_format == "pcm" {
        "pcm"
    } else {
        "wav"
    };

    let payload = json!({
        "model": tts_model,
        "input": args.text,
        "voice": voice,
        "response_format": upstream_format,
    });

    let mut h = headers(&[("Content-Type", "application/json")]);
    if let Some(k) = args.api_key().filter(|s| !s.is_empty()) {
        h.set("Authorization", &format!("Bearer {k}"));
    }

    let endpoint = format!("{host}/v1/audio/speech");
    let first = post_json(&endpoint, h.clone(), &payload).await;
    let mut res = match first {
        Ok(r) => r,
        Err(e) => {
            let m = e.message.clone();
            if m.contains("ECONNREFUSED") || m.contains("fetch failed") {
                return Err(TtsError::new(format!(
                    "Cannot connect to Ollama at {host}. Please ensure Ollama is running (e.g. 'ollama serve')."
                )));
            }
            return Err(e);
        }
    };

    // If requested phonon model 404s, discover installed phonon tags or fallback
    if !res.status().is_success() && res.status().as_u16() == 404 && tts_model.starts_with("phonon") {
        let mut alt_model: Option<String> = None;
        let tags = crate::open_sse_handlers_tts_providers_base::fetch_with(&format!("{host}/api/tags"), "GET", h.clone(), None).await;
        if let Ok(tags_res) = tags {
            if tags_res.status().is_success() {
                let data: Value = tags_res.json().await.unwrap_or(Value::Null);
                let installed: Vec<String> = data
                    .get("models")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|m| {
                                m.get("name")
                                    .or_else(|| m.get("model"))
                                    .and_then(Value::as_str)
                                    .map(str::to_string)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                alt_model = installed
                    .iter()
                    .find(|m| m.starts_with("phonon") && **m != tts_model)
                    .cloned();
            }
        }
        if alt_model.is_none() {
            alt_model = match tts_model.as_str() {
                "phonon" => Some("phonon:multilingual".to_string()),
                "phonon:multilingual" => Some("phonon:latest".to_string()),
                _ => None,
            };
        }
        if let Some(alt) = alt_model {
            let mut retry_body = payload.clone();
            retry_body["model"] = json!(alt);
            match post_json(&endpoint, h.clone(), &retry_body).await {
                Ok(retry_res) if retry_res.status().is_success() => {
                    let audio = response_to_base64(retry_res, "wav").await?;
                    return Ok(TtsOutcome::audio(audio.base64, audio.format));
                }
                Ok(retry_res) => {
                    res = retry_res;
                    tts_model = alt;
                }
                Err(e) => return Err(e),
            }
        }
    }

    // If requested voice is not supported by this checkpoint, fallback to "default" voice
    if !res.status().is_success() && res.status().as_u16() == 400 && voice != DEFAULT_VOICE {
        let status = res.status();
        let err_text = res.text().await.unwrap_or_default();
        if err_text.contains("voice") && err_text.contains("not found") {
            let mut retry_body = payload.clone();
            retry_body["model"] = json!(tts_model);
            retry_body["voice"] = json!(DEFAULT_VOICE);
            match post_json(&endpoint, h.clone(), &retry_body).await {
                Ok(retry_res) if retry_res.status().is_success() => {
                    let audio = response_to_base64(retry_res, "wav").await?;
                    return Ok(TtsOutcome::audio(audio.base64, audio.format));
                }
                Ok(retry_res) => {
                    let st = retry_res.status();
                    let text = retry_res.text().await.unwrap_or_default();
                    return Err(throw_upstream_error_text(st.as_u16(), &text));
                }
                Err(e) => return Err(e),
            }
        }
        return Err(throw_upstream_error_text(status.as_u16(), &err_text));
    }

    if !res.status().is_success() {
        let status = res.status().as_u16();
        let text = res.text().await.unwrap_or_default();
        return Err(throw_upstream_error_text(status, &text));
    }

    let audio = response_to_base64(res, "wav").await?;
    Ok(TtsOutcome::audio(audio.base64, audio.format))
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/ttsProviders/ollamaLocal.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_variants() {
        assert_eq!(
            parse_ollama_model_voice(None),
            ("phonon:multilingual".into(), "default".into())
        );
        assert_eq!(
            parse_ollama_model_voice(Some("phonon:multilingual/zoey")),
            ("phonon:multilingual".into(), "zoey".into())
        );
        assert_eq!(
            parse_ollama_model_voice(Some("phonon")),
            ("phonon".into(), "default".into())
        );
        assert_eq!(
            parse_ollama_model_voice(Some("zoey")),
            ("phonon:multilingual".into(), "zoey".into())
        );
    }
}
