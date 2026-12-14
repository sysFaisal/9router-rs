//! port dari 9router `open-sse/handlers/ttsProviders/edgeTts.js` — 1:1.
//!
//! ponytail: `headers.getSetCookie?.()` (undici) -> reqwest `set-cookie`
//! headers digabung; parse token memakai regex manual (tanpa crate regex).
//! Cache token/voices statis dengan `Mutex` (semantik sama seperti object
//! modul JS).

#![allow(dead_code)]

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::open_sse_handlers_tts_providers_base::{
    base64_encode, fetch_with, form_urlencode, headers, now_ms, SynthesizeArgs, TtsOutcome,
    TtsResult, UA,
};

const REFRESH_MS: u64 = 5 * 60 * 1000; // token TTL ~1h, refresh early
const VOICES_TTL: u64 = 24 * 60 * 60 * 1000;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(now_ms())
}

#[derive(Clone)]
struct BingToken {
    key: String,
    token: String,
    cookie: String,
}

struct TokenCache {
    token: Option<BingToken>,
    token_time: u64,
}

static CACHE: Mutex<TokenCache> = Mutex::new(TokenCache {
    token: None,
    token_time: 0,
});
static VOICES_CACHE: Mutex<Option<(Value, u64)>> = Mutex::new(None);

/// `fetchEdgeTtsVoices()` asal.
pub async fn fetch_edge_tts_voices() -> TtsResult<Value> {
    let n = now();
    if let Some((voices, at)) = VOICES_CACHE.lock().unwrap().as_ref() {
        if n - *at < VOICES_TTL {
            return Ok(voices.clone());
        }
    }
    let res = fetch_with(
        "https://speech.platform.bing.com/consumer/speech/synthesize/readaloud/voices/list?trustedclienttoken=6A5AA1D4EAFF4E9FB37E23D68491D6F4",
        "GET",
        headers(&[("User-Agent", UA)]),
        None,
    )
    .await
    .map_err(crate::open_sse_handlers_tts_providers_base::TtsError::new)?;
    if !res.status().is_success() {
        return Err(crate::open_sse_handlers_tts_providers_base::TtsError::new(format!(
            "Edge TTS voices fetch failed: {}",
            res.status()
        )));
    }
    let voices: Value = res
        .json()
        .await
        .map_err(|e| crate::open_sse_handlers_tts_providers_base::TtsError::new(e.to_string()))?;
    *VOICES_CACHE.lock().unwrap() = Some((voices.clone(), n));
    Ok(voices)
}

async fn get_token() -> TtsResult<BingToken> {
    let n = now();
    {
        let cache = CACHE.lock().unwrap();
        if let Some(tok) = &cache.token {
            if n - cache.token_time < REFRESH_MS {
                return Ok(tok.clone());
            }
        }
    }
    let res = fetch_with(
        "https://www.bing.com/translator",
        "GET",
        headers(&[
            ("User-Agent", UA),
            ("Accept-Language", "vi,en-US;q=0.9,en;q=0.8"),
        ]),
        None,
    )
    .await
    .map_err(crate::open_sse_handlers_tts_providers_base::TtsError::new)?;
    if !res.status().is_success() {
        return Err(crate::open_sse_handlers_tts_providers_base::TtsError::new(format!(
            "Bing translator fetch failed: {}",
            res.status()
        )));
    }
    // `res.headers.getSetCookie?.()` -> semua header set-cookie
    let cookie = res
        .headers()
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .map(|c| c.split(';').next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("; ");
    let html = res
        .text()
        .await
        .map_err(|e| crate::open_sse_handlers_tts_providers_base::TtsError::new(e.to_string()))?;
    // /params_AbusePreventionHelper\s*=\s*\[([^,]+),([^,]+),/
    let (key, token_raw) = parse_abuse_prevention(&html)
        .ok_or_else(|| crate::open_sse_handlers_tts_providers_base::TtsError::new("Failed to parse Bing token"))?;
    let tok = BingToken {
        key,
        token: token_raw.replace('"', ""),
        cookie,
    };
    let mut cache = CACHE.lock().unwrap();
    cache.token = Some(tok.clone());
    cache.token_time = n;
    Ok(tok)
}

fn parse_abuse_prevention(html: &str) -> Option<(String, String)> {
    let start = html.find("params_AbusePreventionHelper")?;
    let rest = &html[start + "params_AbusePreventionHelper".len()..];
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('=')?.trim_start();
    let rest = rest.strip_prefix('[')?;
    let mut parts = rest.splitn(3, ',');
    let key = parts.next()?.trim().to_string();
    let token = parts.next()?.trim_start().to_string();
    Some((key, token))
}

async fn tts_request(
    text: &str,
    voice_id: &str,
    token: &BingToken,
) -> Result<reqwest::Response, String> {
    let parts: Vec<&str> = voice_id.split('-').collect();
    let xml_lang = parts.iter().take(2).cloned().collect::<Vec<_>>().join("-");
    let gender = if voice_id.to_lowercase().contains("male") {
        "Male"
    } else {
        "Female"
    };
    let ssml = format!(
        "<speak version='1.0' xml:lang='{xml_lang}'><voice xml:lang='{xml_lang}' xml:gender='{gender}' name='{voice_id}'><prosody rate='0.00%'>{text}</prosody></voice></speak>"
    );
    let body = format!(
        "ssml={}&token={}&key={}",
        form_urlencode(&ssml),
        form_urlencode(&token.token),
        form_urlencode(&token.key)
    );
    let mut h = headers(&[
        ("Content-Type", "application/x-www-form-urlencoded"),
        ("Accept", "*/*"),
        ("Origin", "https://www.bing.com"),
        ("Referer", "https://www.bing.com/translator"),
        ("User-Agent", UA),
    ]);
    if !token.cookie.is_empty() {
        h.set("Cookie", &token.cookie);
    }
    fetch_with(
        "https://www.bing.com/tfettts?isVertical=1&&IG=1&IID=translator.5023&SFX=1",
        "POST",
        h,
        Some(body),
    )
    .await
}

/// Adapter `synthesize(text, model)` asal (`noAuth: true`).
pub async fn synthesize(args: &SynthesizeArgs<'_>) -> TtsResult<TtsOutcome> {
    let text = args.text;
    let voice_id = args.model.unwrap_or("vi-VN-HoaiMyNeural");
    let mut token = get_token().await?;
    let mut res = tts_request(text, voice_id, &token)
        .await
        .map_err(crate::open_sse_handlers_tts_providers_base::TtsError::new)?;

    // 429/403: invalidate cache and retry once
    if res.status().as_u16() == 429 || res.status().as_u16() == 403 {
        {
            let mut cache = CACHE.lock().unwrap();
            cache.token = None;
            cache.token_time = 0;
        }
        token = get_token().await?;
        res = tts_request(text, voice_id, &token)
            .await
            .map_err(crate::open_sse_handlers_tts_providers_base::TtsError::new)?;
    }

    if !res.status().is_success() {
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        let suffix = if body.is_empty() {
            String::new()
        } else {
            format!(" - {}", body)
        };
        return Err(crate::open_sse_handlers_tts_providers_base::TtsError::new(format!(
            "Bing TTS failed: {status}{suffix}"
        )));
    }
    let buf = res
        .bytes()
        .await
        .map_err(|e| crate::open_sse_handlers_tts_providers_base::TtsError::new(e.to_string()))?;
    if buf.len() < 1024 {
        return Err(crate::open_sse_handlers_tts_providers_base::TtsError::new("Bing TTS returned empty audio"));
    }
    Ok(TtsOutcome::audio(base64_encode(&buf), "mp3"))
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/ttsProviders/edgeTts.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_token_from_html() {
        let html = r#"x params_AbusePreventionHelper = [12345,"abc-token",999] y"#;
        let (key, tok) = parse_abuse_prevention(html).unwrap();
        assert_eq!(key, "12345");
        assert_eq!(tok.replace('"', ""), "abc-token");
        assert!(parse_abuse_prevention("nothing here").is_none());
    }
}
