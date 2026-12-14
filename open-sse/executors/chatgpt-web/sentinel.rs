//! Port dari 9router `open-sse/executors/chatgpt-web/sentinel.js` (170 baris).
//!
//! Sentinel client Node murni untuk chatgpt.com: fingerprint 24 slot,
//! FNV-1a hash, prepare token, PoW, dan alur prepare -> requirements.
//! Lapisan Turnstile sengaja TIDAK diselesaikan di sini — pemanggil jatuh
//! ke jalur browser (konvensi asal diperahankan).

#![allow(dead_code)]

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value as JsonValue};

/// `PREPARE_PREFIX` asal.
pub const PREPARE_PREFIX: &str = "gAAAAAC";
/// `PROOF_PREFIX` asal.
pub const PROOF_PREFIX: &str = "gAAAAAB";
/// `PROOF_SUFFIX` asal.
pub const PROOF_SUFFIX: &str = "~S";
/// `MAX_POW_ITERATIONS` asal.
pub const MAX_POW_ITERATIONS: u32 = 500_000;

/// `SENTINEL_HEADERS` asal: prepare, requirements, proof, turnstile.
pub const SENTINEL_HEADERS: &[(&str, &str)] = &[
    ("prepare", "OpenAI-Sentinel-Chat-Requirements-Prepare-Token"),
    ("requirements", "OpenAI-Sentinel-Chat-Requirements-Token"),
    ("proof", "OpenAI-Sentinel-Proof-Token"),
    ("turnstile", "OpenAI-Sentinel-Turnstile-Token"),
];

pub fn sentinel_header(name: &str) -> Option<&'static str> {
    SENTINEL_HEADERS.iter().find(|(k, _)| *k == name).map(|(_, v)| *v)
}

/// `sentinelHash(input)` asal — FNV-1a + tiga ronde avalanche, 8 hex char.
/// JS `charCodeAt` adalah unit UTF-16; untuk input ASCII (seed+base64) identik.
pub fn sentinel_hash(input: &str) -> String {
    let mut h: u32 = 0x811c9dc5;
    for unit in input.encode_utf16() {
        // JS: h ^= charCode; h = Math.imul(h, 0x1000193) >>> 0 (unit >255 tetap XOR penuh).
        h ^= unit as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h ^= h >> 16;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    format!("{h:08x}")
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `SCRIPT_CANDIDATES` asal.
const SCRIPT_CANDIDATES: &[&str] = &[
    "https://chatgpt.com/cdn/assets/685809.dec86dcdc1.js",
    "https://chatgpt.com/cdn/assets/399565.a1117ca8b4.js",
];
/// `DOCUMENT_KEYS` asal.
const DOCUMENT_KEYS: &[&str] = &["cookie", "domain", "readyState", "title", "URL", "charset", "location"];
/// `WINDOW_KEYS` asal.
const WINDOW_KEYS: &[&str] = &["caches", "crypto", "fetch", "indexedDB", "localStorage", "origin"];
/// `NAV_PROTOTYPE` asal.
const NAV_PROTOTYPE: &[&str] = &["userAgent", "language", "hardwareConcurrency"];

fn pick(list: &'static [&'static str]) -> &'static str {
    let seed = now_ms() as usize ^ (std::process::id() as usize).wrapping_mul(2654435761);
    list[seed.wrapping_add(list.len()).wrapping_rem(list.len().max(1))]
}

fn js_date_string() -> String {
    // JS `new Date().toString()` — server hanya memeriksa bentuk; format
    // mirip `Wed Jan 01 2025 00:00:00 GMT+0000 (Coordinated Universal Time)`.
    use std::time::SystemTime;
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    // Algoritma civil-from-days (Howard Hinnant).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    let weekdays = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    let wd = weekdays[(days.rem_euclid(7)) as usize];
    let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let hh = tod / 3600;
    let mm = (tod % 3600) / 60;
    let ss = tod % 60;
    format!(
        "{wd} {mon} {d:02} {year:04} {hh:02}:{mm:02}:{ss:02} GMT+0000 (Coordinated Universal Time)",
        mon = months[(m - 1) as usize]
    )
}

/// `encodeFingerprint(slots)` asal: base64 JSON.
fn encode_fingerprint(slots: &[JsonValue]) -> String {
    use base64::Engine;
    let text = serde_json::to_string(&JsonValue::Array(slots.to_vec())).unwrap_or_default();
    base64::engine::general_purpose::STANDARD.encode(text.as_bytes())
}

/// `buildFingerprint(userAgent)` asal — 24 slot persis asal.
fn build_fingerprint(user_agent: &str) -> Vec<JsonValue> {
    let nav_key = pick(NAV_PROTOTYPE);
    let script = pick(SCRIPT_CANDIDATES);
    let doc_key = pick(DOCUMENT_KEYS);
    let win_key = pick(WINDOW_KEYS);
    vec![
        json!(2080), // 1280 + 800
        json!(js_date_string()),
        JsonValue::Null,
        json!(0), // overwritten by the PoW counter
        json!(user_agent),
        json!(script),
        JsonValue::Null,
        json!("en-US"),
        json!("en-US,en"),
        json!(0), // overwritten by elapsed ms
        // U+2212 MINUS SIGN, as in the bundle.
        json!(format!("{nav_key}\u{2212}{user_agent}")),
        json!(doc_key),
        json!(win_key),
        json!(0),
        json!(uuid::Uuid::new_v4().to_string()),
        json!(""),
        json!(8),
        json!(0),
        json!(0),
        json!(0),
        json!(0),
        json!(0),
        json!(0),
        json!(0),
    ]
}

/// `buildPrepareToken(userAgent)` asal.
pub fn build_prepare_token(user_agent: &str) -> String {
    let mut slots = build_fingerprint(user_agent);
    slots[3] = json!(1);
    slots[9] = json!(0);
    format!("{}{}", PREPARE_PREFIX, encode_fingerprint(&slots))
}

/// Argumen `solveProofOfWork({seed, difficulty, userAgent})` asal.
#[derive(Debug, Clone)]
pub struct ProofOfWorkInput {
    pub seed: String,
    pub difficulty: String,
    pub user_agent: String,
}

/// `solveProofOfWork` asal.
pub fn solve_proof_of_work(input: &ProofOfWorkInput) -> Result<String, String> {
    if input.seed.is_empty() || input.difficulty.is_empty() {
        return Err(
            "ChatGPT sentinel asked for proof of work without seed/difficulty".to_string(),
        );
    }
    let started = now_ms();
    let mut slots = build_fingerprint(&input.user_agent);
    for counter in 0..MAX_POW_ITERATIONS {
        slots[3] = json!(counter);
        slots[9] = json!((now_ms().saturating_sub(started)) as u64);
        let encoded = encode_fingerprint(&slots);
        let hash = sentinel_hash(&format!("{}{}", input.seed, encoded));
        if hash.as_str() <= input.difficulty.as_str() {
            return Ok(format!("{}{}{}", PROOF_PREFIX, encoded, PROOF_SUFFIX));
        }
    }
    Err("ChatGPT sentinel proof of work exhausted its iteration budget".to_string())
}

/// `TurnstileRequiredError` asal (code `TURNSTILE_REQUIRED`).
#[derive(Debug, Clone, PartialEq)]
pub struct TurnstileRequiredError {
    pub message: String,
    pub code: &'static str,
}

impl TurnstileRequiredError {
    pub fn new() -> Self {
        TurnstileRequiredError {
            message: "ChatGPT requires the Turnstile challenge — falling back to the browser path"
                .to_string(),
            code: "TURNSTILE_REQUIRED",
        }
    }
}

impl std::fmt::Display for TurnstileRequiredError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for TurnstileRequiredError {}

impl Default for TurnstileRequiredError {
    fn default() -> Self {
        Self::new()
    }
}

/// Pesan error berstatus (`Object.assign(new Error(...), {status})` asal).
/// Status di bawah 400 dipetakan pemanggil ke 502 (pola `|| 502` asal).
#[derive(Debug, Clone)]
pub struct SentinelError {
    pub message: String,
    pub status: Option<u16>,
}

impl SentinelError {
    fn new(message: impl Into<String>, status: u16) -> Self {
        SentinelError {
            message: message.into(),
            status: Some(status),
        }
    }
}

/// `postJson(url, {headers, body, signal})` asal.
async fn post_json(
    url: &str,
    headers: &[(String, String)],
    body: &JsonValue,
) -> Result<JsonValue, SentinelError> {
    let client = reqwest::Client::new();
    let mut request = client.post(url);
    for (k, v) in headers {
        request = request.header(k.as_str(), v.as_str());
    }
    request = request.header("Content-Type", "application/json").header("Accept", "application/json");
    let response = request
        .body(body.to_string())
        .send()
        .await
        .map_err(|e| SentinelError::new(e.to_string(), 502))?;
    let status = response.status().as_u16();
    let text = response.text().await.unwrap_or_default();
    let pathname = url_pathname(url);
    if !(200..300).contains(&status) {
        return Err(SentinelError::new(
            format!(
                "ChatGPT {} failed (HTTP {}) {}",
                pathname,
                status,
                &text.chars().take(200).collect::<String>()
            ),
            status,
        ));
    }
    serde_json::from_str(&text).map_err(|_| {
        SentinelError::new(
            format!("ChatGPT {} returned invalid JSON", pathname),
            502,
        )
    })
}

fn url_pathname(url: &str) -> String {
    // `new URL(url).pathname` — tanpa crate url tambahan; pangkas origin.
    let after_scheme = url.splitn(2, "://").nth(1).unwrap_or(url);
    match after_scheme.find('/') {
        Some(i) => after_scheme[i..]
            .split(|c| c == '?' || c == '#')
            .next()
            .unwrap_or("")
            .to_string(),
        None => "/".to_string(),
    }
}

/// `fetchSentinelHeaders({baseUrl, accessToken, userAgent, signal})` asal.
pub async fn fetch_sentinel_headers(
    base_url: &str,
    access_token: &str,
    user_agent: &str,
) -> Result<Vec<(String, String)>, String> {
    let prepare_header = sentinel_header("prepare").unwrap();
    let requirements_header = sentinel_header("requirements").unwrap();
    let proof_header = sentinel_header("proof").unwrap();
    let base_headers = vec![
        ("Authorization".to_string(), format!("Bearer {access_token}")),
        ("User-Agent".to_string(), user_agent.to_string()),
    ];
    let prepare_url = format!("{}/backend-api/sentinel/chat-requirements/prepare", base_url.trim_end_matches('/'));
    let mut prepare_headers = base_headers.clone();
    prepare_headers.push((prepare_header.to_string(), build_prepare_token(user_agent)));
    let prepared = post_json(&prepare_url, &prepare_headers, &json!({}))
        .await
        .map_err(|e| e.message)?;
    let prepare_token = prepared.get("prepare_token").and_then(JsonValue::as_str);
    let Some(prepare_token) = prepare_token.filter(|s| !s.is_empty()) else {
        return Err("ChatGPT sentinel prepare returned no prepare_token".to_string());
    };

    let requirements_url = format!("{}/backend-api/sentinel/chat-requirements", base_url.trim_end_matches('/'));
    let mut req_headers = base_headers;
    req_headers.push((prepare_header.to_string(), prepare_token.to_string()));
    let requirements = post_json(&requirements_url, &req_headers, &json!({}))
        .await
        .map_err(|e| e.message)?;

    let mut tokens: Vec<(String, String)> = Vec::new();
    if let Some(token) = requirements.get("token").and_then(JsonValue::as_str) {
        if !token.is_empty() {
            tokens.push((requirements_header.to_string(), token.to_string()));
        }
    }
    let pow_required = requirements
        .get("proofofwork")
        .and_then(|p| p.get("required"))
        .and_then(JsonValue::as_bool)
        == Some(true);
    if pow_required {
        let pow = requirements.get("proofofwork").cloned().unwrap_or(JsonValue::Null);
        let proof = solve_proof_of_work(&ProofOfWorkInput {
            seed: pow.get("seed").and_then(JsonValue::as_str).unwrap_or("").to_string(),
            difficulty: pow
                .get("difficulty")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string(),
            user_agent: user_agent.to_string(),
        })?;
        tokens.push((proof_header.to_string(), proof));
    }
    Ok(tokens)
}

pub fn module_name() -> &'static str {
    "open-sse/executors/chatgpt-web/sentinel.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv1a_matches_js_shape() {
        // Konsisten JS: h awal sama, output 8 hex char lowercase.
        let h = sentinel_hash("seed");
        assert_eq!(h.len(), 8);
        assert!(h.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert_eq!(sentinel_hash(""), sentinel_hash(""));
    }

    #[test]
    fn prepare_token_prefix() {
        let t = build_prepare_token("UA");
        assert!(t.starts_with("gAAAAAC"), "{t}");
    }

    #[test]
    fn pow_missing_seed_errors() {
        let err = solve_proof_of_work(&ProofOfWorkInput {
            seed: String::new(),
            difficulty: "ffff".into(),
            user_agent: "UA".into(),
        })
        .unwrap_err();
        assert!(err.contains("without seed/difficulty"), "{err}");
    }
}
