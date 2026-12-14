//! port dari 9router `open-sse/handlers/ttsProviders/googleTts.js` — 1:1.
//!
//! ponytail: `f.req`/`URLSearchParams` -> form encoding manual di `_base`;
//! parse `"FdrFJe":"..."` / `"cfb2h":"..."` tanpa regex.

#![allow(dead_code)]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use serde_json::{json, Value};

use crate::open_sse_handlers_tts_providers_base::{
    fetch_with, form_urlencode, headers, now_ms, SynthesizeArgs, TtsError, TtsOutcome, TtsResult,
    UA,
};

const REFRESH_MS: u64 = 11 * 60 * 1000;

#[derive(Clone)]
struct GoogleToken {
    f_sid: String,
    bl: String,
}

static CACHE_TOKEN: Mutex<Option<(GoogleToken, u64)>> = Mutex::new(None);
static IDX: AtomicU64 = AtomicU64::new(0);

fn str_between(s: &str, marker: &str) -> Option<String> {
    let start = s.find(marker)? + marker.len();
    let rest = &s[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

async fn get_token() -> TtsResult<GoogleToken> {
    let n = now_ms();
    {
        let cache = CACHE_TOKEN.lock().unwrap();
        if let Some((tok, at)) = cache.as_ref() {
            if n - *at < REFRESH_MS {
                return Ok(tok.clone());
            }
        }
    }
    let res = fetch_with(
        "https://translate.google.com/",
        "GET",
        headers(&[("User-Agent", UA)]),
        None,
    )
    .await
    .map_err(TtsError::new)?;
    if !res.status().is_success() {
        return Err(TtsError::new(format!(
            "Google translate fetch failed: {}",
            res.status()
        )));
    }
    let html = res
        .text()
        .await
        .map_err(|e| TtsError::new(e.to_string()))?;
    let f_sid = str_between(&html, "\"FdrFJe\":\"");
    let bl = str_between(&html, "\"cfb2h\":\"");
    let (Some(f_sid), Some(bl)) = (f_sid, bl) else {
        return Err(TtsError::new("Failed to parse Google token"));
    };
    let tok = GoogleToken { f_sid, bl };
    *CACHE_TOKEN.lock().unwrap() = Some((tok.clone(), n));
    Ok(tok)
}

/// Adapter `synthesize(text, model)` asal (`noAuth: true`).
///
/// ponytail: `Math.random()` reqid -> beasiswa counter+rand berbasis waktu
/// (bentuk sama: `(++idx * 100000) + floor(1000 + rand*9000)`).
pub async fn synthesize(args: &SynthesizeArgs<'_>) -> TtsResult<TtsOutcome> {
    let lang = args.model.unwrap_or("en");
    let token = get_token().await?;
    let clean_text = args
        .text
        .chars()
        .map(|c| {
            if "@^*()\\/\\-_+=><\"'\u{201c}\u{201d}\u{3010}\u{3011}".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .replace(", ", ". ");
    let rpc_id = "jQ1olc";
    let seq = IDX.fetch_add(1, Ordering::SeqCst) + 1;
    let rand_part = (now_ms() % 9000) + 1000;
    let req_id = (seq * 100000) + rand_part;

    let query = format!(
        "rpcids={}&f.sid={}&bl={}&hl={}&soc-app=1&soc-platform=1&soc-device=1&_reqid={}&rt=c",
        form_urlencode(rpc_id),
        form_urlencode(&token.f_sid),
        form_urlencode(&token.bl),
        form_urlencode(lang),
        req_id
    );
    let payload = json!([clean_text, lang, Value::Null, "undefined", [0]]);
    let f_req = json!([[[rpc_id, payload.to_string(), Value::Null, "generic"]]]);
    let body = format!("f.req={}", form_urlencode(&f_req.to_string()));
    let url =
        format!("https://translate.google.com/_/TranslateWebserverUi/data/batchexecute?{query}");
    let res = fetch_with(
        &url,
        "POST",
        headers(&[
            ("Content-Type", "application/x-www-form-urlencoded"),
            ("Referer", "https://translate.google.com/"),
        ]),
        Some(body),
    )
    .await
    .map_err(TtsError::new)?;
    if !res.status().is_success() {
        return Err(TtsError::new(format!(
            "Google TTS failed: {}",
            res.status()
        )));
    }
    let data = res
        .text()
        .await
        .map_err(|e| TtsError::new(e.to_string()))?;
    // `JSON.parse(data.split("\n")[3])` lalu `JSON.parse(split[0][2])[0]`
    let line = data
        .lines()
        .nth(3)
        .ok_or_else(|| TtsError::new("Google TTS returned empty audio"))?;
    let split: Value = serde_json::from_str(line)
        .map_err(|_| TtsError::new("Google TTS returned empty audio"))?;
    let inner = split
        .as_array()
        .and_then(|a| a.first())
        .and_then(|v| v.as_array())
        .and_then(|a| a.get(2))
        .and_then(Value::as_str)
        .ok_or_else(|| TtsError::new("Google TTS returned empty audio"))?;
    let parsed: Value = serde_json::from_str(inner)
        .map_err(|_| TtsError::new("Google TTS returned empty audio"))?;
    let base64 = parsed
        .as_array()
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .unwrap_or("");
    if base64.is_empty() || base64.len() < 100 {
        return Err(TtsError::new("Google TTS returned empty audio"));
    }
    Ok(TtsOutcome::audio(base64.to_string(), "mp3"))
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/ttsProviders/googleTts.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_token_markers() {
        let html = r#"{"FdrFJe":"12345","cfb2h":"abc"}"#;
        assert_eq!(str_between(html, "\"FdrFJe\":\"").as_deref(), Some("12345"));
        assert_eq!(str_between(html, "\"cfb2h\":\"").as_deref(), Some("abc"));
        assert_eq!(str_between(html, "\"nope\":\""), None);
    }
}
