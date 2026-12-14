//! port dari 9router `open-sse/handlers/ttsProviders/openai.js` — 1:1.
//!
//! ponytail: `PROVIDER_MEDIA["openai"].ttsConfig.defaultModel` dibaca dari
//! registry crate-root (`crate::registry::by_id("openai")` ->
//! `ttsConfig.defaultModel`); kosong -> `None` seperti JS `undefined`.

#![allow(dead_code)]

use serde_json::{json, Value};

use crate::open_sse_handlers_tts_providers_base::{
    base64_encode, headers, post_json, SynthesizeArgs, TtsError, TtsOutcome, TtsResult,
};

use crate::registry::by_id;

/// `PROVIDER_MEDIA["openai"]?.ttsConfig?.defaultModel` asal.
pub fn default_tts_model() -> Option<&'static str> {
    by_id("openai")
        .and_then(|p| p.jget(&["ttsConfig", "defaultModel"]))
        .and_then(|v| v.as_str())
}

/// Adapter `synthesize(text, model, credentials)` asal.
pub async fn synthesize(args: &SynthesizeArgs<'_>) -> TtsResult<TtsOutcome> {
    let Some(api_key) = args.api_key().filter(|k| !k.is_empty()) else {
        return Err(TtsError::new("No OpenAI API key configured"));
    };

    let mut tts_model: Option<String> = default_tts_model().map(str::to_string);
    let mut voice = "alloy".to_string();
    if let Some(model) = args.model {
        if model.contains('/') {
            let parts: Vec<&str> = model.split('/').collect();
            if parts.len() == 2 {
                tts_model = Some(parts[0].to_string());
                voice = parts[1].to_string();
            }
        } else if !model.is_empty() {
            voice = model.to_string();
        }
    }

    let cred_base = crate::open_sse_handlers_tts_providers_base::cred_str(args.credentials, "baseUrl")
        .map(|s| s.trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "https://api.openai.com".to_string());
    let url = format!("{cred_base}/v1/audio/speech");
    let res = post_json(
        &url,
        headers(&[
            ("Content-Type", "application/json"),
            ("Authorization", &format!("Bearer {api_key}")),
        ]),
        &json!({ "model": tts_model, "voice": voice, "input": args.text }),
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
            .unwrap_or_else(|| format!("OpenAI TTS failed: {status}"));
        return Err(TtsError::new(msg));
    }
    let buf = res
        .bytes()
        .await
        .map_err(|e| TtsError::new(e.to_string()))?;
    Ok(TtsOutcome::audio(base64_encode(&buf), "mp3"))
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/ttsProviders/openai.js"
}

#[cfg(test)]
mod tests {
    #[test]
    fn default_model_from_registry() {
        assert_eq!(super::default_tts_model(), Some("gpt-4o-mini-tts"));
    }
}
