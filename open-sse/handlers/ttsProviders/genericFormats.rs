//! port dari 9router `open-sse/handlers/ttsProviders/genericFormats.js` — 1:1.
//!
//! ponytail: `new URL(baseUrl)` (deepgram) -> query string manual; handler
//! `minimax-tts` delegasi ke modul `minimax` crate-root (pola wiring
//! koordinator), bukan ke modul sibling.

#![allow(dead_code)]

use serde_json::{json, Value};

use crate::open_sse_handlers_tts_providers_base::{
    form_urlencode, headers, post_json, response_to_base64, throw_upstream_error, AudioResult,
    TtsError, TtsResult,
};
use crate::open_sse_handlers_tts_providers_minimax::{minimax_tts, MinimaxArgs};

/// Argumen handler asal `{ baseUrl, apiKey, text, modelId, voiceId }`.
#[derive(Debug, Clone, Copy)]
pub struct GenericArgs<'a> {
    pub base_url: &'a str,
    pub api_key: Option<&'a str>,
    pub text: &'a str,
    pub model_id: &'a str,
    pub voice_id: &'a str,
}

fn bearer(api_key: Option<&str>) -> String {
    format!("Bearer {}", api_key.unwrap_or(""))
}

async fn json_or_err(res: reqwest::Response) -> TtsResult<reqwest::Response> {
    if !res.status().is_success() {
        return Err(throw_upstream_error(res).await);
    }
    Ok(res)
}

// Hyperbolic: POST { text } → { audio: base64 }
async fn hyperbolic(args: &GenericArgs<'_>) -> TtsResult<AudioResult> {
    let res = post_json(
        args.base_url,
        headers(&[
            ("Content-Type", "application/json"),
            ("Authorization", &bearer(args.api_key)),
        ]),
        &json!({ "text": args.text }),
    )
    .await?;
    let res = json_or_err(res).await?;
    let data: Value = res
        .json()
        .await
        .map_err(|e| TtsError::new(e.to_string()))?;
    let audio = data
        .get("audio")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Ok(AudioResult {
        base64: audio,
        format: "mp3".to_string(),
    })
}

// Deepgram: model via query, Token auth, returns binary
async fn deepgram(args: &GenericArgs<'_>) -> TtsResult<AudioResult> {
    let model = if args.model_id.is_empty() {
        "aura-asteria-en"
    } else {
        args.model_id
    };
    let sep = if args.base_url.contains('?') { '&' } else { '?' };
    let url = format!(
        "{}{}model={}",
        args.base_url,
        sep,
        form_urlencode(model)
    );
    let res = post_json(
        &url,
        headers(&[
            ("Content-Type", "application/json"),
            ("Authorization", &format!("Token {}", args.api_key.unwrap_or(""))),
        ]),
        &json!({ "text": args.text }),
    )
    .await?;
    if !res.status().is_success() {
        return Err(throw_upstream_error(res).await);
    }
    response_to_base64(res, "mp3").await
}

// Nvidia NIM: POST { input: { text }, voice, model } → binary
async fn nvidia(args: &GenericArgs<'_>) -> TtsResult<AudioResult> {
    let voice = if args.voice_id.is_empty() {
        "default"
    } else {
        args.voice_id
    };
    let res = post_json(
        args.base_url,
        headers(&[
            ("Content-Type", "application/json"),
            ("Authorization", &bearer(args.api_key)),
        ]),
        &json!({ "input": { "text": args.text }, "voice": voice, "model": args.model_id }),
    )
    .await?;
    if !res.status().is_success() {
        return Err(throw_upstream_error(res).await);
    }
    response_to_base64(res, "wav").await
}

// HuggingFace: POST {baseUrl}/{modelId} { inputs: text } → binary
async fn huggingface(args: &GenericArgs<'_>) -> TtsResult<AudioResult> {
    if args.model_id.is_empty() || args.model_id.contains("..") {
        return Err(TtsError::new("Invalid HuggingFace model ID"));
    }
    let url = format!("{}/{}", args.base_url, args.model_id);
    let res = post_json(
        &url,
        headers(&[
            ("Content-Type", "application/json"),
            ("Authorization", &bearer(args.api_key)),
        ]),
        &json!({ "inputs": args.text }),
    )
    .await?;
    if !res.status().is_success() {
        return Err(throw_upstream_error(res).await);
    }
    response_to_base64(res, "wav").await
}

// Fish Audio: model travels in an HTTP header, the voice is a reference_id, returns binary
async fn fish_audio(args: &GenericArgs<'_>) -> TtsResult<AudioResult> {
    let model = if args.model_id.is_empty() {
        "s2.1-pro-free"
    } else {
        args.model_id
    };
    let mut body = json!({ "text": args.text, "format": "mp3" });
    if !args.voice_id.is_empty() {
        body["reference_id"] = json!(args.voice_id);
    }
    let res = post_json(
        args.base_url,
        headers(&[
            ("Content-Type", "application/json"),
            ("Authorization", &bearer(args.api_key)),
            ("model", model),
        ]),
        &body,
    )
    .await?;
    if !res.status().is_success() {
        return Err(throw_upstream_error(res).await);
    }
    response_to_base64(res, "mp3").await
}

// Inworld: Basic auth, JSON { audioContent }
async fn inworld(args: &GenericArgs<'_>) -> TtsResult<AudioResult> {
    let voice = if args.voice_id.is_empty() {
        "Alex"
    } else {
        args.voice_id
    };
    let model = if args.model_id.is_empty() {
        "inworld-tts-1.5-mini"
    } else {
        args.model_id
    };
    let res = post_json(
        args.base_url,
        headers(&[
            ("Content-Type", "application/json"),
            ("Authorization", &format!("Basic {}", args.api_key.unwrap_or(""))),
        ]),
        &json!({
            "text": args.text,
            "voiceId": voice,
            "modelId": model,
            "audioConfig": { "audioEncoding": "MP3" },
        }),
    )
    .await?;
    if !res.status().is_success() {
        return Err(throw_upstream_error(res).await);
    }
    let data: Value = res
        .json()
        .await
        .map_err(|e| TtsError::new(e.to_string()))?;
    let audio = data
        .get("audioContent")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let Some(audio) = audio else {
        return Err(TtsError::new("Inworld TTS returned no audio"));
    };
    Ok(AudioResult {
        base64: audio.to_string(),
        format: "mp3".to_string(),
    })
}

// Cartesia: X-API-Key header
async fn cartesia(args: &GenericArgs<'_>) -> TtsResult<AudioResult> {
    let model = if args.model_id.is_empty() {
        "sonic-2"
    } else {
        args.model_id
    };
    let mut body = json!({
        "model_id": model,
        "transcript": args.text,
        "output_format": { "container": "mp3", "bit_rate": 128000, "sample_rate": 44100 },
    });
    if !args.voice_id.is_empty() {
        body["voice"] = json!({ "mode": "id", "id": args.voice_id });
    }
    let res = post_json(
        args.base_url,
        headers(&[
            ("Content-Type", "application/json"),
            ("X-API-Key", args.api_key.unwrap_or("")),
            ("Cartesia-Version", "2024-06-10"),
        ]),
        &body,
    )
    .await?;
    if !res.status().is_success() {
        return Err(throw_upstream_error(res).await);
    }
    response_to_base64(res, "mp3").await
}

// PlayHT: token format "userId:apiKey", voice = s3 URL
async fn playht(args: &GenericArgs<'_>) -> TtsResult<AudioResult> {
    let raw = args.api_key.unwrap_or(":");
    let mut split = raw.splitn(2, ':');
    let user_id = split.next().unwrap_or("");
    let key = split.next().unwrap_or("");
    let auth_key = if key.is_empty() { raw } else { key };
    let voice = if args.voice_id.is_empty() {
        "s3://voice-cloning-zero-shot/d9ff78ba-d016-47f6-b0ef-dd630f59414e/female-cs/manifest.json"
    } else {
        args.voice_id
    };
    let engine = if args.model_id.is_empty() {
        "PlayDialog"
    } else {
        args.model_id
    };
    let res = post_json(
        args.base_url,
        headers(&[
            ("Content-Type", "application/json"),
            ("Accept", "audio/mpeg"),
            ("X-USER-ID", user_id),
            ("Authorization", &format!("Bearer {auth_key}")),
        ]),
        &json!({
            "text": args.text,
            "voice": voice,
            "voice_engine": engine,
            "output_format": "mp3",
            "speed": 1,
        }),
    )
    .await?;
    if !res.status().is_success() {
        return Err(throw_upstream_error(res).await);
    }
    response_to_base64(res, "mp3").await
}

// Coqui (local, noAuth): POST { text, speaker_id } → WAV
async fn coqui(args: &GenericArgs<'_>) -> TtsResult<AudioResult> {
    let mut body = json!({ "text": args.text });
    if !args.voice_id.is_empty() {
        body["speaker_id"] = json!(args.voice_id);
    }
    let res = post_json(
        args.base_url,
        headers(&[("Content-Type", "application/json")]),
        &body,
    )
    .await?;
    if !res.status().is_success() {
        return Err(throw_upstream_error(res).await);
    }
    response_to_base64(res, "wav").await
}

// Tortoise (local, noAuth)
async fn tortoise(args: &GenericArgs<'_>) -> TtsResult<AudioResult> {
    let voice = if args.voice_id.is_empty() {
        "random"
    } else {
        args.voice_id
    };
    let res = post_json(
        args.base_url,
        headers(&[("Content-Type", "application/json")]),
        &json!({ "text": args.text, "voice": voice }),
    )
    .await?;
    if !res.status().is_success() {
        return Err(throw_upstream_error(res).await);
    }
    response_to_base64(res, "wav").await
}

// OpenAI-compatible upstream (qwen3-tts, etc.)
async fn openai_compat(args: &GenericArgs<'_>) -> TtsResult<AudioResult> {
    let voice = if args.voice_id.is_empty() {
        "alloy"
    } else {
        args.voice_id
    };
    let mut h = headers(&[("Content-Type", "application/json")]);
    if let Some(k) = args.api_key.filter(|s| !s.is_empty()) {
        h.set("Authorization", &format!("Bearer {k}"));
    }
    let res = post_json(
        args.base_url,
        h,
        &json!({
            "model": args.model_id,
            "input": args.text,
            "voice": voice,
            "response_format": "mp3",
            "speed": 1.0,
        }),
    )
    .await?;
    if !res.status().is_success() {
        return Err(throw_upstream_error(res).await);
    }
    response_to_base64(res, "mp3").await
}

/// `FORMAT_HANDLERS` asal — dispatch by `ttsConfig.format`.
pub async fn format_handler(format: &str, args: &GenericArgs<'_>) -> Option<TtsResult<AudioResult>> {
    let result = match format {
        "hyperbolic" => hyperbolic(args).await,
        "deepgram" => deepgram(args).await,
        "nvidia-tts" => nvidia(args).await,
        "huggingface-tts" => huggingface(args).await,
        "inworld" => inworld(args).await,
        "cartesia" => cartesia(args).await,
        "playht" => playht(args).await,
        "coqui" => coqui(args).await,
        "tortoise" => tortoise(args).await,
        "openai" => openai_compat(args).await,
        "minimax-tts" => {
            minimax_tts(&MinimaxArgs {
                base_url: args.base_url,
                api_key: args.api_key,
                text: args.text,
                model_id: args.model_id,
                voice_id: args.voice_id,
            })
            .await
        }
        "fish-audio" => fish_audio(args).await,
        _ => return None,
    };
    Some(result)
}

/// Nama format yang dikenal (test/diagnostik; cerminan kunci `FORMAT_HANDLERS`).
pub const FORMAT_NAMES: &[&str] = &[
    "hyperbolic",
    "deepgram",
    "nvidia-tts",
    "huggingface-tts",
    "inworld",
    "cartesia",
    "playht",
    "coqui",
    "tortoise",
    "openai",
    "minimax-tts",
    "fish-audio",
];

pub fn module_name() -> &'static str {
    "open-sse/handlers/ttsProviders/genericFormats.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_names_complete() {
        assert_eq!(FORMAT_NAMES.len(), 12);
    }

    #[tokio::test]
    async fn unknown_format_is_none() {
        let args = GenericArgs {
            base_url: "http://x",
            api_key: None,
            text: "hi",
            model_id: "",
            voice_id: "",
        };
        assert!(format_handler("tidak-ada", &args).await.is_none());
    }

    #[tokio::test]
    async fn huggingface_rejects_traversal() {
        let args = GenericArgs {
            base_url: "http://x",
            api_key: None,
            text: "hi",
            model_id: "../evil",
            voice_id: "",
        };
        let err = format_handler("huggingface-tts", &args).await.unwrap().unwrap_err();
        assert_eq!(err.message, "Invalid HuggingFace model ID");
    }
}
