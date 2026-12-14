//! Port dari 9router `open-sse/services/antigravity429Guard.js` (137 baris).
//!
//! Dua guard asal dipertahankan 1:1:
//! - budget 429 per-request (`ANTIGRAVITY_MAX_429_ATTEMPTS`, 1..12, default 2)
//!   lintas host selama satu `execute` — di Rust state diteruskan eksplisit
//!   sebagai struct [`Antigravity429RequestBudget`] (JS WeakMap per body
//!   object tidak punya padanan; pemanggil menyimpan satu budget per
//!   panggilan `execute` dan memindahkannya ke retry),
//! - record in-memory refusal per fingerprint request: re-send identik
//!   dijawab lokal dengan replay 429 sampai block berakhir (base 2 mnt,
//!   ganda per strike, maks 30 mnt, strike window 1 jam, maks 500 entri).
//!
//! ponytail: dideklarasikan lokal SATU tempat di tree-root executors
//! (`open-sse/executors/index.rs` sebagai `antigravity_429_guard`) karena
//! belum terdaftar di `src/main.rs`; koordinator hoist bila perlu.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

/// `ANTIGRAVITY_429_ATTEMPTS_DEFAULT` asal.
pub const ANTIGRAVITY_429_ATTEMPTS_DEFAULT: i64 = 2;
const ANTIGRAVITY_429_ATTEMPTS_MAX: i64 = 12;
/// `REFUSAL_BLOCK_BASE_MS` asal.
pub const REFUSAL_BLOCK_BASE_MS: u64 = 2 * 60 * 1000;
/// `REFUSAL_BLOCK_MAX_MS` asal.
pub const REFUSAL_BLOCK_MAX_MS: u64 = 30 * 60 * 1000;
// `REFUSAL_STRIKE_WINDOW_MS` asal.
const REFUSAL_STRIKE_WINDOW_MS: u64 = 60 * 60 * 1000;
const REFUSAL_MEMORY_MAX_ENTRIES: usize = 500;

/// `ANTIGRAVITY_REFUSAL_REPLAY_MARKER` asal.
pub const ANTIGRAVITY_REFUSAL_REPLAY_MARKER: &str =
    "9router is not resending it to Antigravity";

// --- attempt budget (env) ---

/// `getAntigravity429AttemptBudget(env)` asal.
/// `ANTIGRAVITY_MAX_429_ATTEMPTS`: 1..12, default 2.
pub fn get_antigravity_429_attempt_budget() -> i64 {
    match std::env::var("ANTIGRAVITY_MAX_429_ATTEMPTS") {
        Ok(raw) => {
            let n = raw.trim().parse::<i64>().unwrap_or(i64::MIN);
            if n < 1 {
                ANTIGRAVITY_429_ATTEMPTS_DEFAULT
            } else {
                n.min(ANTIGRAVITY_429_ATTEMPTS_MAX)
            }
        }
        Err(_) => ANTIGRAVITY_429_ATTEMPTS_DEFAULT,
    }
}

/// Budget state per-request (asal: object `{max, count}` dari WeakMap).
/// Di Rust diteruskan eksplisit oleh pemanggil antar-attempt/retry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Antigravity429RequestBudget {
    pub max: i64,
    pub count: i64,
}

impl Antigravity429RequestBudget {
    /// `getAntigravity429RequestBudget(body)` asal untuk body baru.
    pub fn new() -> Self {
        Antigravity429RequestBudget {
            max: get_antigravity_429_attempt_budget(),
            count: 0,
        }
    }
}

impl Default for Antigravity429RequestBudget {
    fn default() -> Self {
        Self::new()
    }
}

// --- refusal memory ---

#[derive(Debug, Clone, Copy)]
struct RefusalEntry {
    blocked_until: u64,
    strikes: u32,
}

fn refusals() -> &'static Mutex<Vec<(String, RefusalEntry)>> {
    static REFUSALS: std::sync::OnceLock<Mutex<Vec<(String, RefusalEntry)>>> =
        std::sync::OnceLock::new();
    REFUSALS.get_or_init(|| Mutex::new(Vec::new()))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn prune_refusals(map: &mut Vec<(String, RefusalEntry)>, now: u64) {
    map.retain(|(_, e)| e.blocked_until + REFUSAL_STRIKE_WINDOW_MS >= now);
    while map.len() > REFUSAL_MEMORY_MAX_ENTRIES {
        map.remove(0); // asal: Map keys().next() = tertua (urutan insert)
    }
}

/// `fingerprintAntigravityRequest(accountId, envelope)` asal: sha256 hex
/// dari JSON `[accountId, model, systemInstruction, contents, tools,
/// toolConfig, generationConfig]` (null bila field absen). `None` bila
/// envelope bukan object.
pub fn fingerprint_antigravity_request(
    account_id: Option<&str>,
    envelope: Option<&serde_json::Value>,
) -> Option<String> {
    let envelope = envelope?;
    if !envelope.is_object() {
        return None;
    }
    let empty = serde_json::Map::new();
    let request = envelope
        .get("request")
        .filter(|r| r.is_object())
        .cloned()
        .unwrap_or(serde_json::Value::Object(empty));
    let null = serde_json::Value::Null;
    let material = serde_json::json!([
        account_id.map(|s| serde_json::Value::String(s.to_string())).unwrap_or(null.clone()),
        envelope.get("model").cloned().unwrap_or(null.clone()),
        request.get("systemInstruction").cloned().unwrap_or(null.clone()),
        request.get("contents").cloned().unwrap_or(null.clone()),
        request.get("tools").cloned().unwrap_or(null.clone()),
        request.get("toolConfig").cloned().unwrap_or(null.clone()),
        request.get("generationConfig").cloned().unwrap_or(null),
    ]);
    let s = serde_json::to_string(&material).ok()?;
    let mut hasher = Sha256::new();
    hasher.update(s.as_bytes());
    Some(hex_encode(&hasher.finalize()))
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// `rememberAntigravity429Refusal(key, upstreamHintMs, now)` asal.
/// Mengembalikan `{blockMs, strikes}`; `None` bila key falsy.
pub fn remember_antigravity_429_refusal(
    key: Option<&str>,
    upstream_hint_ms: Option<u64>,
) -> Option<(u64, u32)> {
    let key = key?;
    if key.is_empty() {
        return None;
    }
    let now = now_ms();
    let mut map = refusals().lock().unwrap_or_else(|e| e.into_inner());
    let previous = map.iter().find(|(k, _)| k == key).map(|(_, e)| *e);
    let strikes = match previous {
        Some(p) if p.blocked_until + REFUSAL_STRIKE_WINDOW_MS >= now => p.strikes + 1,
        _ => 1,
    };
    let block_ms = match upstream_hint_ms {
        Some(h) if h > 0 => h.min(REFUSAL_BLOCK_MAX_MS),
        _ => {
            let exp = REFUSAL_BLOCK_BASE_MS
                .checked_shl(strikes.saturating_sub(1).min(30))
                .unwrap_or(REFUSAL_BLOCK_MAX_MS);
            exp.min(REFUSAL_BLOCK_MAX_MS)
        }
    };
    map.retain(|(k, _)| k != key); // asal: delete lalu set (recency)
    map.push((
        key.to_string(),
        RefusalEntry {
            blocked_until: now + block_ms,
            strikes,
        },
    ));
    prune_refusals(&mut map, now);
    Some((block_ms, strikes))
}

/// `getActiveAntigravityRefusal(key, now)` asal.
pub fn get_active_antigravity_refusal(key: Option<&str>) -> Option<ActiveRefusal> {
    let key = key?;
    if key.is_empty() {
        return None;
    }
    let now = now_ms();
    let map = refusals().lock().unwrap_or_else(|e| e.into_inner());
    let entry = map.iter().find(|(k, _)| k == key).map(|(_, e)| *e)?;
    if entry.blocked_until <= now {
        return None;
    }
    Some(ActiveRefusal {
        remaining_ms: entry.blocked_until - now,
        strikes: entry.strikes,
    })
}

/// `{remainingMs, strikes}` asal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveRefusal {
    pub remaining_ms: u64,
    pub strikes: u32,
}

/// `buildAntigravityRefusalReplayResponse(refusal)` asal: Response 429
/// lokal berbadan Google error shape + header Retry-After.
pub fn build_antigravity_refusal_replay_response(refusal: &ActiveRefusal) -> reqwest::Response {
    let seconds = ((refusal.remaining_ms + 999) / 1000).max(1);
    let message = format!(
        "Antigravity refused this exact request with 429 RESOURCE_EXHAUSTED and {ANTIGRAVITY_REFUSAL_REPLAY_MARKER} \
         for another {seconds}s (repeat {}), to avoid hammering the upstream. If the account still has quota, \
         the upstream is refusing the request content itself (for example a third-party agent identity in the system prompt); \
         change the request or use another provider.",
        refusal.strikes
    );
    let body = serde_json::json!({
        "error": { "code": 429, "message": message, "status": "RESOURCE_EXHAUSTED" }
    });
    let text = serde_json::to_string(&body).unwrap_or_default();
    let http_response = axum::http::Response::builder()
        .status(429)
        .header("Content-Type", "application/json")
        .header("Retry-After", seconds.to_string())
        .body(text)
        .expect("valid refusal replay response");
    reqwest::Response::from(http_response)
}

/// `isAntigravityRefusalReplay(status, errorMessage)` asal.
pub fn is_antigravity_refusal_replay(status: u16, error_message: &str) -> bool {
    status == 429 && error_message.contains(ANTIGRAVITY_REFUSAL_REPLAY_MARKER)
}

/// `resetAntigravity429GuardForTests()` asal.
pub fn reset_antigravity_429_guard_for_tests() {
    let mut map = refusals().lock().unwrap_or_else(|e| e.into_inner());
    map.clear();
    let _ = HashMap::<String, u8>::new();
}

pub fn module_name() -> &'static str {
    "open-sse/services/antigravity429Guard.js"
}
