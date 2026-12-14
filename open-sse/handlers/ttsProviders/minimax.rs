//! port dari 9router `open-sse/handlers/ttsProviders/minimax.js` — 1:1.

#![allow(dead_code)]

use serde_json::{json, Value};

use crate::open_sse_handlers_tts_providers_base::{
    base64_decode, base64_encode, headers, post_json, AudioResult, TtsError, TtsResult,
};

/// Argumen handler `minimaxTts({baseUrl, apiKey, text, modelId, voiceId})` asal.
#[derive(Debug, Clone, Copy)]
pub struct MinimaxArgs<'a> {
    pub base_url: &'a str,
    pub api_key: Option<&'a str>,
    pub text: &'a str,
    pub model_id: &'a str,
    pub voice_id: &'a str,
}

fn hex_to_base64(audio_hex: Option<&Value>) -> TtsResult<String> {
    let clean = audio_hex
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if clean.is_empty() {
        return Err(TtsError::new("MiniMax TTS returned no audio"));
    }
    if clean.len() % 2 != 0 || !clean.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(TtsError::new("MiniMax TTS returned invalid audio"));
    }
    let bytes: Vec<u8> = (0..clean.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&clean[i..i + 2], 16).unwrap_or(0))
        .collect();
    Ok(base64_encode(&bytes))
}

/// Default export `minimaxTts` asal (format `minimax-tts` di genericFormats).
pub async fn minimax_tts(args: &MinimaxArgs<'_>) -> TtsResult<AudioResult> {
    let model = if args.model_id.is_empty() {
        "speech-2.8-hd"
    } else {
        args.model_id
    };
    let voice = if args.voice_id.is_empty() {
        "English_expressive_narrator"
    } else {
        args.voice_id
    };
    let body = json!({
        "model": model,
        "text": args.text,
        "stream": false,
        "language_boost": "auto",
        "output_format": "hex",
        "voice_setting": {
            "voice_id": voice,
            "speed": 1,
            "vol": 1,
            "pitch": 0,
        },
        "audio_setting": {
            "sample_rate": 32000,
            "bitrate": 128000,
            "format": "mp3",
            "channel": 1,
        },
    });
    let res = post_json(
        args.base_url,
        headers(&[
            ("Content-Type", "application/json"),
            ("Authorization", &format!("Bearer {}", args.api_key.unwrap_or(""))),
        ]),
        &body,
    )
    .await?;

    let status = res.status();
    let raw_text = res.text().await.unwrap_or_default();
    let mut data = Value::Object(serde_json::Map::new());
    if !raw_text.is_empty() {
        if let Ok(parsed) = serde_json::from_str::<Value>(&raw_text) {
            data = parsed;
        }
    }

    let base_resp = data
        .get("base_resp")
        .or_else(|| data.get("baseResp"))
        .cloned()
        .unwrap_or(Value::Null);
    let status_code = base_resp
        .get("status_code")
        .or_else(|| base_resp.get("statusCode"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let status_message = base_resp
        .get("status_msg")
        .or_else(|| base_resp.get("statusMsg"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| data.get("message").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();

    if !status.is_success() {
        let msg = if !status_message.is_empty() {
            status_message
        } else if !raw_text.is_empty() {
            raw_text
        } else {
            format!("MiniMax TTS error ({})", status)
        };
        return Err(TtsError::new(msg));
    }
    if status_code != 0 {
        let msg = if status_message.is_empty() {
            "MiniMax TTS upstream error".to_string()
        } else {
            status_message
        };
        return Err(TtsError::new(msg));
    }

    let audio = data
        .get("data")
        .and_then(|d| d.get("audio"));
    let base64 = hex_to_base64(audio)?;
    let format = data
        .get("extra_info")
        .and_then(|e| e.get("audio_format"))
        .or_else(|| {
            data.get("extraInfo")
                .and_then(|e| e.get("audioFormat"))
        })
        .and_then(Value::as_str)
        .unwrap_or("mp3")
        .to_string();
    Ok(AudioResult { base64, format })
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/ttsProviders/minimax.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_validation() {
        assert_eq!(
            hex_to_base64(Some(&json!("00ff10"))).unwrap(),
            base64_encode(&[0x00, 0xff, 0x10])
        );
        assert_eq!(
            hex_to_base64(Some(&json!("zz"))).unwrap_err().message,
            "MiniMax TTS returned invalid audio"
        );
        assert_eq!(
            hex_to_base64(Some(&json!("abc"))).unwrap_err().message,
            "MiniMax TTS returned invalid audio"
        );
        assert_eq!(
            hex_to_base64(None).unwrap_err().message,
            "MiniMax TTS returned no audio"
        );
        assert_eq!(base64_decode("AA=="), vec![0u8]);
    }
}
