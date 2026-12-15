//! port dari 9router `open-sse/handlers/ttsProviders/xai.js` — 1:1.
//!
//! ponytail:
//! - `PROVIDER_MEDIA.xai.ttsConfig` dari registry crate-root
//!   (`crate::registry::by_id("xai")`).
//! - `createErrorResult(...)` -> [`crate::open_sse_handlers_tts_providers_base::TtsError`] dengan status
//!   (inti `ttsCore` mengubahnya kembali ke bentuk error asal; di level
//!   adapter status dipertahankan persis).
//! - `proxyAwareFetch(..., { ...proxyOptions, proxyPoolId })` ->
//!   `ProxyOptions::from_json` + `proxy_pool_id` = `connectionProxyPoolId`.

#![allow(dead_code)]

use serde_json::{json, Value};

use crate::open_sse_handlers_tts_providers_base::{
    base64_encode, headers, is_truthy, parse_model_voice, SynthesizeArgs, TtsError, TtsOutcome,
    TtsResult, HTTP_STATUS_BAD_REQUEST, HTTP_STATUS_UNAUTHORIZED,
};

use crate::open_sse_utils_proxy_fetch::{
    proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions,
};
use crate::registry::by_id;

fn audio_type(codec: &str) -> Option<&'static str> {
    match codec {
        "mp3" => Some("audio/mpeg"),
        "wav" => Some("audio/wav"),
        "pcm" => Some("audio/pcm"),
        "mulaw" | "ulaw" => Some("audio/basic"),
        "alaw" => Some("audio/alaw"),
        _ => None,
    }
}

/// Adapter `synthesize(text, model, credentials, responseFormat, {language, options})` asal.
pub async fn synthesize(args: &SynthesizeArgs<'_>) -> TtsResult<TtsOutcome> {
    let Some(api_key) = args.api_key().filter(|k| !k.is_empty()) else {
        return Err(TtsError::with_status(
            HTTP_STATUS_UNAUTHORIZED,
            "A Grok API key is required for speech synthesis",
        ));
    };

    let cfg = by_id("xai").and_then(|p| p.jget(&["ttsConfig"]));
    let base_url = cfg
        .and_then(|c| c.get("baseUrl"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let default_model = cfg
        .and_then(|c| c.get("defaultModel"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let default_voice = cfg
        .and_then(|c| c.get("defaultVoice"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let models: Vec<&'static str> = cfg
        .and_then(|c| c.get("models"))
        .and_then(|v| v.as_arr())
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m.get("id").and_then(|i| i.as_str()))
                .collect()
        })
        .unwrap_or_default();

    let model = args.model.unwrap_or("");
    if model != default_model && !model.starts_with(&format!("{default_model}/")) {
        return Err(TtsError::with_status(
            HTTP_STATUS_BAD_REQUEST,
            "Unsupported Grok speech model",
        ));
    }
    let parsed = parse_model_voice(args.model, default_model, default_voice, &models);

    let options = args.options.cloned().unwrap_or(Value::Null);
    let voice_opt = options.get("voice").cloned();
    let voice_id_opt = options.get("voice_id").cloned();
    let output_format = options.get("output_format").cloned();
    let speed = options.get("speed").cloned();
    let optimize_key = options.get("optimize_streaming_latency").cloned();
    let text_norm = options.get("text_normalization").cloned();
    let with_timestamps = options.get("with_timestamps").cloned();
    let replace = options.get("replace").cloned();

    let codec: String = output_format
        .as_ref()
        .and_then(|o| o.get("codec"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            if args.response_format == "json" {
                "mp3".to_string()
            } else {
                args.response_format.to_string()
            }
        });
    let Some(audio_type) = audio_type(&codec) else {
        return Err(TtsError::with_status(
            HTTP_STATUS_BAD_REQUEST,
            "Unsupported Grok speech output format",
        ));
    };

    let proxy_options_json = args
        .credentials
        .and_then(|c| c.get("providerSpecificData"))
        .cloned();
    let mut proxy_options = ProxyOptions::from_json(proxy_options_json.as_ref());
    if let Some(pool) = proxy_options_json
        .as_ref()
        .and_then(|d| d.get("connectionProxyPoolId"))
        .and_then(Value::as_str)
    {
        proxy_options.proxy_pool_id = Some(pool.to_string());
    }

    let voice_id_value = voice_id_opt
        .filter(|v| !v.is_null())
        .or_else(|| voice_opt.filter(|v| !v.is_null()))
        .unwrap_or_else(|| json!(parsed.voice_id));
    let mut out_format = output_format
        .as_ref()
        .and_then(Value::as_object)
        .map(|o| o.clone())
        .unwrap_or_else(serde_json::Map::new);
    out_format.insert("codec".to_string(), json!(codec));
    let body = json!({
        "text": args.text,
        "voice_id": voice_id_value,
        "language": args.language.unwrap_or("auto"),
        "output_format": Value::Object(out_format),
        "speed": speed.unwrap_or(Value::Null),
        "optimize_streaming_latency": optimize_key.unwrap_or(Value::Null),
        "text_normalization": text_norm.unwrap_or(Value::Null),
        "with_timestamps": with_timestamps.clone().unwrap_or(Value::Null),
        "replace": replace.unwrap_or(Value::Null),
    });

    let fetch_opts = ProxyAwareFetchOptions {
        method: Some("POST".to_string()),
        headers: headers(&[
            ("Content-Type", "application/json"),
            ("Authorization", &format!("Bearer {api_key}")),
        ]),
        body: Some(body.to_string().into_bytes()),
        ..Default::default()
    };
    let upstream = proxy_aware_fetch(base_url, &fetch_opts, Some(&proxy_options))
        .await
        .map_err(TtsError::new)?;

    if !upstream.status().is_success() {
        let status = upstream.status().as_u16();
        let err: Value = upstream.json().await.unwrap_or(Value::Null);
        let message = err
            .get("error")
            .and_then(|e| e.get("message"))
            .or_else(|| err.get("message"))
            .and_then(Value::as_str)
            .map(str::to_string);
        return Err(TtsError::with_status(
            status,
            message.unwrap_or_else(|| "Grok speech synthesis failed".to_string()),
        ));
    }

    let with_ts = with_timestamps
        .as_ref()
        .map(is_truthy)
        .unwrap_or(false);
    if args.response_format == "json" && !with_ts {
        let buf = upstream
            .bytes()
            .await
            .map_err(|e| TtsError::new(e.to_string()))?;
        return Ok(TtsOutcome::audio(base64_encode(&buf), codec));
    }

    Ok(TtsOutcome::Streaming {
        content_type: if with_ts {
            "application/json".to_string()
        } else {
            audio_type.to_string()
        },
        response: upstream,
    })
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/ttsProviders/xai.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_types_mapping() {
        assert_eq!(audio_type("mp3"), Some("audio/mpeg"));
        assert_eq!(audio_type("wav"), Some("audio/wav"));
        assert_eq!(audio_type("pcm"), Some("audio/pcm"));
        assert_eq!(audio_type("mulaw"), Some("audio/basic"));
        assert_eq!(audio_type("ulaw"), Some("audio/basic"));
        assert_eq!(audio_type("alaw"), Some("audio/alaw"));
        assert_eq!(audio_type("flac"), None);
    }
}
