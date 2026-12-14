//! port dari 9router `open-sse/handlers/ttsProviders/openrouter.js` — 1:1.
//!
//! ponytail:
//! - `PROVIDER_MEDIA.openrouter.ttsConfig` & `TTS_MODELS_CONFIG.openrouter.voices`
//!   dibaca dari registry crate-root (`crate::registry`) &
//!   `open_sse_config_tts_models` (tanpa entry openrouter -> voices kosong,
//!   fallback ke voice dari model string / options).
//! - `success: true` streaming diteruskan sebagai [`TtsOutcome::Streaming`].

#![allow(dead_code)]

use serde_json::{json, Value};

use crate::open_sse_handlers_tts_providers_base::{
    headers, parse_model_voice, post_json, response_to_base64, SynthesizeArgs, TtsError,
    TtsOutcome, TtsResult,
};

use crate::registry::by_id;

/// `ttsConfig` openrouter dari registry.
pub fn tts_config() -> Option<(&'static str, &'static str, Vec<(String, String)>)> {
    let cfg = by_id("openrouter")?.jget(&["ttsConfig"])?;
    let base_url = cfg.get("baseUrl").and_then(|v| v.as_str())?;
    let default_model = cfg
        .get("defaultModel")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let extra = cfg
        .get("headers")
        .and_then(|v| v.as_obj())
        .map(|o| {
            o.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.to_string(), s.to_string())))
                .collect()
        })
        .unwrap_or_default();
    Some((base_url, default_model, extra))
}

/// Voice pertama dari `TTS_MODELS_CONFIG.openrouter.voices[modelId]` (JS port
/// ttsModels.rs belum punya entry openrouter -> selalu None saat ini).
pub fn first_voice_for_model(model_id: &str) -> Option<String> {
    let cfg = crate::open_sse_config_tts_models::TTS_MODELS_CONFIG
        .entries
        .iter()
        .find(|(id, _)| *id == "openrouter")?;
    let (_, tc) = cfg;
    if tc.voices.iter().any(|v| v.id == model_id) {
        return tc.voices.first().map(|v| v.id.to_string());
    }
    tc.all_voices.first().map(|v| v.id.to_string())
}

/// Adapter `synthesize(...)` asal.
pub async fn synthesize(args: &SynthesizeArgs<'_>) -> TtsResult<TtsOutcome> {
    let Some(api_key) = args.api_key().filter(|k| !k.is_empty()) else {
        return Err(TtsError::new("No OpenRouter API key configured"));
    };
    let (base_url, default_model, extra_headers) = tts_config()
        .ok_or_else(|| TtsError::new("OpenRouter TTS config missing"))?;

    // OpenRouter model IDs already contain a slash: vendor/model[/voice].
    let (vendor, slug) = match args.model {
        Some(m) => {
            let mut parts = m.splitn(2, '/');
            (
                parts.next().unwrap_or("").to_string(),
                parts.next().unwrap_or("").to_string(),
            )
        }
        None => (String::new(), String::new()),
    };
    let namespaced_model = if !vendor.is_empty() && !slug.is_empty() {
        format!("{vendor}/{slug}")
    } else {
        default_model.to_string()
    };
    let known: Vec<&str> = vec![&namespaced_model];
    let parsed = parse_model_voice(args.model, default_model, "", &known);
    let voice = if !parsed.voice_id.is_empty() {
        parsed.voice_id.clone()
    } else if let Some(v) = args.option_str("voice").filter(|s| !s.is_empty()) {
        v.to_string()
    } else {
        first_voice_for_model(&parsed.model_id).unwrap_or_default()
    };
    let format = if args.response_format == "json" {
        "mp3"
    } else {
        args.response_format
    };

    let mut h = headers(&[
        ("Content-Type", "application/json"),
        ("Authorization", &format!("Bearer {api_key}")),
    ]);
    for (k, v) in &extra_headers {
        h.set(k, v);
    }
    let res = post_json(
        base_url,
        h,
        &json!({
            "model": parsed.model_id,
            "input": args.text,
            "voice": voice,
            "response_format": format,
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
            .unwrap_or_else(|| format!("OpenRouter TTS failed: {status}"));
        return Err(TtsError::new(msg));
    }

    if args.response_format == "json" {
        let audio = response_to_base64(res, format).await?;
        return Ok(TtsOutcome::audio(audio.base64, audio.format));
    }

    let ctype = res
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if format == "mp3" {
                "audio/mpeg".to_string()
            } else {
                format!("audio/{format}")
            }
        });
    Ok(TtsOutcome::Streaming {
        content_type: ctype,
        response: res,
    })
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/ttsProviders/openrouter.js"
}

#[cfg(test)]
mod tests {
    #[test]
    fn config_from_registry() {
        let (base, default_model, extra) = super::tts_config().unwrap();
        assert_eq!(base, "https://openrouter.ai/api/v1/audio/speech");
        assert_eq!(default_model, "openai/gpt-4o-mini-tts");
        assert!(extra.iter().any(|(k, _)| k == "HTTP-Referer"));
    }
}
