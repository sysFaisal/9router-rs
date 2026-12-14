//! port dari 9router `open-sse/handlers/ttsProviders/index.js` — 1:1.
//!
//! ponytail:
//! - Dispatch adapter lewat `match provider` menggantikan object
//!   `SPECIAL_ADAPTERS` JS (fungsi per modul sibling crate-root).
//! - `AI_PROVIDERS`/`PROVIDER_MODELS` (`@/shared/constants/providers`,
//!   `open-sse/config/providerModels.js`) dibaca dari registry crate-root
//!   (`crate::registry`): `ttsConfig` & `models` dengan `kind/type == "tts"`.

#![allow(dead_code)]

use serde_json::Value;

use crate::open_sse_handlers_tts_providers_base::{parse_model_voice, AudioResult, SynthesizeArgs, TtsError, TtsOutcome, TtsResult};
use crate::open_sse_handlers_tts_providers_generic_formats::{format_handler, GenericArgs};

use crate::registry::by_id;

/// Provider khusus dengan `synthesize()` sendiri (`SPECIAL_ADAPTERS` asal).
pub const SPECIAL_PROVIDERS: &[&str] = &[
    "google-tts",
    "edge-tts",
    "local-device",
    "elevenlabs",
    "openai",
    "xai",
    "openrouter",
    "gemini",
    "xiaomi-mimo",
    "selfhosted-tts",
    "ollama-local",
];

/// `getTtsAdapter(provider)` asal -> `Some(id)` bila ada adapter khusus.
pub fn has_special_adapter(provider: &str) -> bool {
    SPECIAL_PROVIDERS.contains(&provider)
}

/// Panggil adapter khusus; `None` bila bukan provider khusus (persis
/// `getTtsAdapter` JS mengembalikan null).
pub async fn synthesize_special(
    provider: &str,
    args: &SynthesizeArgs<'_>,
) -> Option<TtsResult<TtsOutcome>> {
    let result = match provider {
        "google-tts" => crate::open_sse_handlers_tts_providers_google_tts::synthesize(args).await,
        "edge-tts" => crate::open_sse_handlers_tts_providers_edge_tts::synthesize(args).await,
        "local-device" => crate::open_sse_handlers_tts_providers_local_device::synthesize(args).await,
        "elevenlabs" => crate::open_sse_handlers_tts_providers_elevenlabs::synthesize(args).await,
        "openai" => crate::open_sse_handlers_tts_providers_openai::synthesize(args).await,
        "xai" => crate::open_sse_handlers_tts_providers_xai::synthesize(args).await,
        "openrouter" => crate::open_sse_handlers_tts_providers_openrouter::synthesize(args).await,
        "gemini" => crate::open_sse_handlers_tts_providers_gemini::synthesize(args).await,
        "xiaomi-mimo" => crate::open_sse_handlers_tts_providers_xiaomi_mimo::synthesize(args).await,
        "selfhosted-tts" => crate::open_sse_handlers_tts_providers_selfhosted_tts::synthesize(args).await,
        "ollama-local" => crate::open_sse_handlers_tts_providers_ollama_local::synthesize(args).await,
        _ => return None,
    };
    Some(result)
}

/// `synthesizeViaConfig(provider, text, model, credentials, options)` asal —
/// generic config-driven dispatcher (uses `ttsConfig.format`).
pub async fn synthesize_via_config(
    provider: &str,
    text: &str,
    model: Option<&str>,
    credentials: Option<&Value>,
    options: Option<&Value>,
) -> TtsResult<Option<AudioResult>> {
    let Some(def) = by_id(provider) else {
        return Ok(None);
    };
    let Some(cfg) = def.jget(&["ttsConfig"]) else {
        return Ok(None);
    };
    let Some(format) = cfg.get("format").and_then(|v| v.as_str()) else {
        // handler lookup gagal -> null (persis JS)
        return Ok(None);
    };
    if !crate::open_sse_handlers_tts_providers_generic_formats::FORMAT_NAMES.contains(&format) {
        return Ok(None);
    }
    let base_url = cfg.get("baseUrl").and_then(|v| v.as_str()).unwrap_or("");
    let auth_type = cfg.get("authType").and_then(|v| v.as_str()).unwrap_or("");
    let api_key = credentials
        .and_then(|c| c.get("apiKey"))
        .and_then(Value::as_str);
    if auth_type != "none" && api_key.map(|k| k.is_empty()).unwrap_or(true) {
        return Err(TtsError::new(format!("{provider} API key required")));
    }

    // `PROVIDER_MODELS[provider]` tts entries
    let mut tts_ids: Vec<&'static str> = def
        .models()
        .map(|arr| {
            arr.iter()
                .filter(|m| {
                    m.get("kind").and_then(|v| v.as_str())
                        .or_else(|| m.get("type").and_then(|v| v.as_str()))
                        == Some("tts")
                })
                .filter_map(|m| m.get("id").and_then(|i| i.as_str()))
                .collect()
        })
        .unwrap_or_default();
    // Some config-driven providers declare their models only in ttsConfig.models
    if tts_ids.is_empty() {
        if let Some(models) = cfg.get("models").and_then(|v| v.as_arr()) {
            tts_ids = models
                .iter()
                .filter_map(|m| m.get("id").and_then(|i| i.as_str()))
                .collect();
        }
    }
    let default_model = tts_ids.first().copied().unwrap_or("");
    let body_voice = options
        .and_then(|o| o.get("voice"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let parsed = parse_model_voice(model, default_model, body_voice, &tts_ids);

    let args = GenericArgs {
        base_url,
        api_key,
        text,
        model_id: parsed.model_id.as_str(),
        voice_id: parsed.voice_id.as_str(),
    };
    match format_handler(format, &args).await {
        Some(result) => Ok(Some(result?)),
        None => Ok(None),
    }
}

/// `VOICE_FETCHERS` asal (nama provider -> fetcher).
pub const VOICE_FETCHER_PROVIDERS: &[&str] = &[
    "edge-tts",
    "local-device",
    "elevenlabs",
    "gemini",
];

pub fn module_name() -> &'static str {
    "open-sse/handlers/ttsProviders/index.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_adapters_list() {
        assert_eq!(SPECIAL_PROVIDERS.len(), 11);
        assert!(has_special_adapter("elevenlabs"));
        assert!(has_special_adapter("ollama-local"));
        assert!(!has_special_adapter("hyperbolic"));
        assert!(!has_special_adapter("tidak-ada"));
    }

    #[tokio::test]
    async fn synthesize_via_config_unknown_provider_is_none() {
        let out = synthesize_via_config("tidak-ada-provider-xyz", "hi", None, None, None)
            .await
            .unwrap();
        assert!(out.is_none());
    }

    #[tokio::test]
    async fn synthesize_via_config_needs_key() {
        // fish-audio: authType apikey, belum ada key -> error persis asal
        let err = synthesize_via_config("fish-audio", "hi", None, None, None)
            .await
            .unwrap_err();
        assert_eq!(err.message, "fish-audio API key required");
    }
}
