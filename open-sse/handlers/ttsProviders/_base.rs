//! port dari 9router `open-sse/handlers/ttsProviders/_base.js` — 1:1.
//!
//! ponytail:
//! - `Response` JS -> `reqwest::Response` via `patched_fetch` crate-root
//!   (`crate::open_sse_utils_proxy_fetch`, terdaftar di `src/main.rs`).
//! - `Buffer` base64 -> encoder/decoder lokal kecil di bawah (tanpa crate
//!   baru); decoder toleran seperti `Buffer.from(s, "base64")` Node.
//! - `HTTP_STATUS` (`config/runtimeConfig.js`): port Rust
//!   `config/runtimeConfig.rs` parsial & belum terdaftar di root (tanpa
//!   `UNAUTHORIZED`) -> konstanta lokal; hoist ke modul itu saat penuh.
//! - Error JS (`throw new Error` / `Object.assign(err, {status})`) ->
//!   [`TtsError`] dengan `status` opsional (None = tanpa status).

#![allow(dead_code)]

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::open_sse_executors::base::Headers;
use crate::open_sse_utils_proxy_fetch::{patched_fetch, ProxyAwareFetchOptions};

/// `UA` asal.
pub const UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/146.0.0.0 Safari/537.36";

/// `HTTP_STATUS` (runtimeConfig.js) — nilai yang dipakai modul TTS.
pub const HTTP_STATUS_BAD_REQUEST: u16 = 400;
pub const HTTP_STATUS_UNAUTHORIZED: u16 = 401;
pub const HTTP_STATUS_BAD_GATEWAY: u16 = 502;

/// Error TTS: padanan `throw new Error(msg)` / error ber-`status`.
#[derive(Debug, Clone)]
pub struct TtsError {
    pub status: Option<u16>,
    pub message: String,
}

impl TtsError {
    pub fn new(message: impl Into<String>) -> Self {
        TtsError {
            status: None,
            message: message.into(),
        }
    }
    pub fn with_status(status: u16, message: impl Into<String>) -> Self {
        TtsError {
            status: Some(status),
            message: message.into(),
        }
    }
}

impl fmt::Display for TtsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for TtsError {}

impl From<String> for TtsError {
    fn from(message: String) -> Self {
        TtsError::new(message)
    }
}

pub type TtsResult<T> = Result<T, TtsError>;

/// Hasil `{ base64, format }` asal.
#[derive(Debug, Clone)]
pub struct AudioResult {
    pub base64: String,
    pub format: String,
}

/// Hasil adapter: `{base64, format}` atau `{success, response}` legacy
/// (streaming passthrough openrouter/xai).
#[derive(Debug)]
pub enum TtsOutcome {
    Audio(AudioResult),
    Streaming {
        content_type: String,
        response: reqwest::Response,
    },
}

impl TtsOutcome {
    pub fn audio(base64: String, format: impl Into<String>) -> Self {
        TtsOutcome::Audio(AudioResult {
            base64,
            format: format.into(),
        })
    }
}

/// Argumen `synthesize(text, model, credentials, responseFormat, {language, style, options})` asal.
#[derive(Debug, Clone, Copy)]
pub struct SynthesizeArgs<'a> {
    pub text: &'a str,
    pub model: Option<&'a str>,
    pub credentials: Option<&'a Value>,
    pub response_format: &'a str,
    pub language: Option<&'a str>,
    pub style: Option<&'a str>,
    pub options: Option<&'a Value>,
}

impl<'a> SynthesizeArgs<'a> {
    pub fn api_key(&self) -> Option<&'a str> {
        cred_str(self.credentials, "apiKey")
    }
    pub fn option_str(&self, key: &str) -> Option<&'a str> {
        opt_str(self.options, key)
    }
    pub fn option_value(&self, key: &str) -> Option<&'a Value> {
        self.options.and_then(|o| o.get(key))
    }
}

/// `credentials?.[key]` sebagai string.
pub fn cred_str<'a>(credentials: Option<&'a Value>, key: &str) -> Option<&'a str> {
    credentials.and_then(|c| c.get(key)).and_then(Value::as_str)
}

/// `options?.[key]` sebagai string.
pub fn opt_str<'a>(options: Option<&'a Value>, key: &str) -> Option<&'a str> {
    options.and_then(|o| o.get(key)).and_then(Value::as_str)
}

/// Truthiness JS untuk nilai JSON (`null`/`false`/`0`/`""` falsy).
pub fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// Baca string non-kosong di jalur `a?.b?.c` (padanan rantai `||` pesan error).
pub fn json_str_at<'a>(root: &'a Value, path: &[&str]) -> Option<&'a str> {
    let mut cur = root;
    for seg in path {
        cur = cur.get(seg)?;
    }
    cur.as_str().filter(|s| !s.is_empty())
}

/// `Date.now()` asal (ms epoch).
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// `headers` object JS sebagai [`Headers`] terurut.
pub fn headers(pairs: &[(&str, &str)]) -> Headers {
    let mut h = Headers::new();
    for (k, v) in pairs {
        h.set(k, v);
    }
    h
}

/// `fetch(url, {method, headers, body})` JS lewat `patchedFetch`.
pub async fn fetch_with(
    url: &str,
    method: &str,
    headers: Headers,
    body: Option<String>,
) -> Result<reqwest::Response, String> {
    let opts = ProxyAwareFetchOptions {
        method: Some(method.to_string()),
        headers,
        body: body.map(|b| b.into_bytes()),
        ..Default::default()
    };
    patched_fetch(url, &opts).await
}

/// POST body JSON, error jaringan -> [`TtsError`] tanpa status (angka `err.status || 502` di inti).
pub async fn post_json(
    url: &str,
    headers: Headers,
    body: &Value,
) -> TtsResult<reqwest::Response> {
    fetch_with(url, "POST", headers, Some(body.to_string()))
        .await
        .map_err(TtsError::new)
}

/// "Convert upstream Response (binary audio) to { base64, format }" asal.
pub async fn response_to_base64(
    res: reqwest::Response,
    default_format: &str,
) -> TtsResult<AudioResult> {
    let ctype = res
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let buf = res
        .bytes()
        .await
        .map_err(|e| TtsError::new(e.to_string()))?;
    if buf.len() < 100 {
        return Err(TtsError::new("Upstream returned empty audio"));
    }
    let mut format = default_format.to_string();
    if ctype.contains("wav") {
        format = "wav".to_string();
    } else if ctype.contains("mpeg") || ctype.contains("mp3") {
        format = "mp3".to_string();
    } else if ctype.contains("ogg") {
        format = "ogg".to_string();
    } else if ctype.contains("pcm") {
        format = "pcm".to_string();
    }
    Ok(AudioResult {
        base64: base64_encode(&buf),
        format,
    })
}

/// `throwUpstreamError(res)` asal sebagai nilai error (pemanggil `return Err(...)`).
pub async fn throw_upstream_error(res: reqwest::Response) -> TtsError {
    let status = res.status().as_u16();
    let text = res.text().await.unwrap_or_default();
    throw_upstream_error_text(status, &text)
}

/// Inti `throwUpstreamError` dari `(status, body_text)` — dipakai juga saat
/// body sudah terbaca (ollama-local memakai `res.clone().text()` di JS).
pub fn throw_upstream_error_text(status: u16, text: &str) -> TtsError {
    let mut msg = format!("Upstream error ({})", status);
    match serde_json::from_str::<Value>(text) {
        Ok(parsed) => {
            msg = json_str_at(&parsed, &["error", "message"])
                .or_else(|| json_str_at(&parsed, &["message"]))
                .or_else(|| json_str_at(&parsed, &["detail", "message"]))
                .or_else(|| parsed.get("detail").and_then(Value::as_str))
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    if text.is_empty() {
                        format!("Upstream error ({})", status)
                    } else {
                        text.to_string()
                    }
                });
        }
        Err(_) => {
            if !text.is_empty() {
                msg = text.to_string();
            }
        }
    }
    TtsError::new(msg)
}

/// Hasil `parseModelVoice` asal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelVoice {
    pub model_id: String,
    pub voice_id: String,
}

/// `parseModelVoice(model, defaultModel, defaultVoice, knownModels)` asal —
/// "modelId/voiceId", longest known prefix menang.
pub fn parse_model_voice(
    model: Option<&str>,
    default_model: &str,
    default_voice: &str,
    known_models: &[&str],
) -> ModelVoice {
    let Some(model) = model.filter(|m| !m.is_empty()) else {
        return ModelVoice {
            model_id: default_model.to_string(),
            voice_id: default_voice.to_string(),
        };
    };
    let mut known: Vec<&str> = known_models.iter().copied().filter(|s| !s.is_empty()).collect();
    known.sort_by(|a, b| b.len().cmp(&a.len())); // stabil seperti sort JS
    for id in known {
        if model == id {
            return ModelVoice {
                model_id: id.to_string(),
                voice_id: default_voice.to_string(),
            };
        }
        if let Some(rest) = model.strip_prefix(&format!("{}/", id)) {
            return ModelVoice {
                model_id: id.to_string(),
                voice_id: rest.to_string(),
            };
        }
    }
    if let Some(idx) = model.rfind('/') {
        if idx > 0 {
            return ModelVoice {
                model_id: model[..idx].to_string(),
                voice_id: model[idx + 1..].to_string(),
            };
        }
    }
    ModelVoice {
        model_id: if default_model.is_empty() {
            model.to_string()
        } else {
            default_model.to_string()
        },
        voice_id: if default_voice.is_empty() {
            model.to_string()
        } else {
            default_voice.to_string()
        },
    }
}

// --- base64 (padanan Buffer base64, tanpa crate baru) ---

const B64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `Buffer.from(buf).toString("base64")`.
pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(B64_ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(B64_ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            B64_ALPHABET[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64_ALPHABET[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn b64_sextet(c: u8) -> Option<u32> {
    match c {
        b'A'..=b'Z' => Some((c - b'A') as u32),
        b'a'..=b'z' => Some((c - b'a' + 26) as u32),
        b'0'..=b'9' => Some((c - b'0' + 52) as u32),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// `Buffer.from(base64, "base64")` — toleran: abaikan karakter non-alfabet,
/// padding pendek ditoleransi seperti Node.
pub fn base64_decode(input: &str) -> Vec<u8> {
    let sextets: Vec<u32> = input
        .bytes()
        .filter_map(|c| {
            if c == b'=' {
                None
            } else {
                b64_sextet(c)
            }
        })
        .collect();
    let mut out = Vec::with_capacity(sextets.len() * 3 / 4);
    for chunk in sextets.chunks(4) {
        match chunk.len() {
            4 => {
                let n = (chunk[0] << 18) | (chunk[1] << 12) | (chunk[2] << 6) | chunk[3];
                out.push((n >> 16) as u8);
                out.push((n >> 8) as u8);
                out.push(n as u8);
            }
            3 => {
                let n = (chunk[0] << 18) | (chunk[1] << 12) | (chunk[2] << 6);
                out.push((n >> 16) as u8);
                out.push((n >> 8) as u8);
            }
            2 => {
                let n = (chunk[0] << 18) | (chunk[1] << 12);
                out.push((n >> 16) as u8);
            }
            _ => {}
        }
    }
    out
}

// --- URL encoding (padanan URLSearchParams / encodeURIComponent) ---

fn percent_encode(s: &str, form: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        let unreserved = b.is_ascii_alphanumeric()
            || matches!(b, b'-' | b'.' | b'_')
            || (!form && matches!(b, b'!' | b'~' | b'*' | b'\'' | b'(' | b')'))
            || (form && b == b'*');
        if unreserved {
            out.push(b as char);
        } else if form && b == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

/// `new URLSearchParams(...).toString()` / `body.toString()` asal.
pub fn form_urlencode(s: &str) -> String {
    percent_encode(s, true)
}

/// `encodeURIComponent(s)` asal.
pub fn encode_uri_component(s: &str) -> String {
    percent_encode(s, false)
}

/// `s.replace(/\/+$/, "")` asal.
pub fn trim_trailing_slashes(s: &str) -> &str {
    s.trim_end_matches('/')
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/ttsProviders/_base.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_model_voice_known_longest_prefix() {
        let mv = parse_model_voice(
            Some("gemini-2.5-pro-preview-tts/Kore"),
            "gemini-3.1-flash-tts-preview",
            "Kore",
            &["gemini-2.5-flash-preview-tts", "gemini-2.5-pro-preview-tts"],
        );
        assert_eq!(mv.model_id, "gemini-2.5-pro-preview-tts");
        assert_eq!(mv.voice_id, "Kore");
        // exact known id -> default voice
        let mv = parse_model_voice(Some("gemini-2.5-flash-preview-tts"), "d", "Kore", &["gemini-2.5-flash-preview-tts"]);
        assert_eq!((mv.model_id.as_str(), mv.voice_id.as_str()), ("gemini-2.5-flash-preview-tts", "Kore"));
    }

    #[test]
    fn parse_model_voice_fallbacks() {
        let mv = parse_model_voice(None, "def-model", "def-voice", &[]);
        assert_eq!((mv.model_id.as_str(), mv.voice_id.as_str()), ("def-model", "def-voice"));
        let mv = parse_model_voice(Some("a/b"), "def-model", "def-voice", &[]);
        assert_eq!((mv.model_id.as_str(), mv.voice_id.as_str()), ("a", "b"));
        let mv = parse_model_voice(Some("bare"), "def-model", "def-voice", &[]);
        assert_eq!((mv.model_id.as_str(), mv.voice_id.as_str()), ("def-model", "def-voice"));
        let mv = parse_model_voice(Some("bare"), "", "", &[]);
        assert_eq!((mv.model_id.as_str(), mv.voice_id.as_str()), ("bare", "bare"));
        let mv = parse_model_voice(Some("/voice"), "def-model", "def-voice", &[]);
        assert_eq!((mv.model_id.as_str(), mv.voice_id.as_str()), ("def-model", "def-voice"));
    }

    #[test]
    fn base64_roundtrip() {
        for s in ["", "f", "fo", "foo", "foob", "fooba", "foobar"] {
            assert_eq!(base64_decode(&base64_encode(s.as_bytes())), s.as_bytes());
        }
        assert_eq!(base64_encode(b"Hello"), "SGVsbG8=");
        assert_eq!(base64_decode("SGVsbG8="), b"Hello");
        assert_eq!(base64_decode("SGVs bG8=\n"), b"Hello");
    }

    #[test]
    fn throw_upstream_error_text_messages() {
        assert_eq!(
            throw_upstream_error_text(500, r#"{"error":{"message":"boom"}}"#).message,
            "boom"
        );
        assert_eq!(
            throw_upstream_error_text(400, r#"{"detail":{"message":"bad"}}"#).message,
            "bad"
        );
        assert_eq!(
            throw_upstream_error_text(400, r#"{"detail":"plain"}"#).message,
            "plain"
        );
        assert_eq!(throw_upstream_error_text(502, "raw text").message, "raw text");
        assert_eq!(throw_upstream_error_text(502, "").message, "Upstream error (502)");
    }

    #[test]
    fn url_encoding_matches_js() {
        assert_eq!(form_urlencode("a b+c=d"), "a+b%2Bc%3Dd");
        assert_eq!(encode_uri_component("a b/c"), "a%20b%2Fc");
        assert_eq!(encode_uri_component("!'()*~"), "!'()*~");
    }
}
