//! Port dari 9router `open-sse/executors/opencode.js` (545 baris).
//!
//! `OpenCodeExecutor extends BaseExecutor` dengan `super("opencode",
//! PROVIDERS.opencode)`; `prepareRequestCredentials`, `transformRequest`,
//! `execute` (overload retry + session drop + TLS client), `buildUrl`, dan
//! `buildHeaders` di-override persis asal. Pola mengikuti executor yang
//! sudah terport (`opencode-zen.rs`, `opencode-go.rs`, `default.rs`,
//! `base.rs`).
//!
//! Dependensi:
//! - `resolveSessionId` -> `crate::open_sse_utils_session_manager::resolve_session_id`.
//! - `isMuseSparkModel` -> `crate::open_sse_providers_models_helpers::is_muse_spark_model`.
//! - `ANTHROPIC_API_VERSION` -> `crate::open_sse_providers_shared::ANTHROPIC_API_VERSION`.
//! - `normalizeResponsesInput`/`clampResponsesCallId`/`coerceResponsesArguments`/
//!   `coerceResponsesOutput` -> `crate::open_sse_translator::formats::responses_api`.
//! - `getThinkingLevels` -> modul lokal `thinking_levels` (lihat deklarasi
//!   di bawah); `injectReasoningContent` -> `reasoning_content_injector`;
//!   `applyFingerprintTools` -> `opencode_fingerprint`;
//!   `opencodeTlsFetch` -> `opencode_tls_client`.
//! - `MEMORY_CONFIG` -> modul lokal `runtime_config` (hanya field
//!   sessionTtlMs/sessionCleanupIntervalMs, nilai persis asal).
//!
//! Perbedaan yang dipaksa bahasa:
//! - `setInterval` cleanup JS diganti pembersihan lazy pada akses store
//!   (prune entri kedaluwarsa saat get/set) — semantik TTL sama tanpa
//!   thread background.
//! - `AbortSignal` asal diteruskan sebagai `CancellationToken`:
//!   `ExecuteArgs.abort`, flag `signal_aborted` jalur TLS, dan race
//!   backoff terhadap token (`Request aborted` bila batal).
//! - Jalur TLS impersonation (`opencodeTlsFetch`) dipasang sebagai hook
//!   `direct_fetch` pada clone `BaseExecutor` (lihat `execute_common`):
//!   adapter proxyCapable mengembalikan error TLS/proxy apa adanya — bukan
//!   sukses palsu, bukan fallback direct diam-diam.
//! - `classifyRejection` membaca clone body respons; di Rust body
//!   dibaca penuh untuk klasifikasi 429/403 dan respons non-retryable
//!   dibangun ulang dari bytes yang sama agar tetap utuh untuk pemanggil.

#![allow(dead_code)]

// ponytail (koordinator): deklarasi lokal SATU tempat untuk dependensi
// yang belum terdaftar di `src/main.rs` — hoist ke deklarasi crate root
// (`open_sse_providers_thinking_levels`, `open_sse_utils_reasoning_content_injector`,
// `open_sse_utils_opencode_fingerprint`, `open_sse_services_opencode_tls_client`)
// saat koordinator menata; lalu ganti path import di file ini.
// `runtime_config` sudah ter-hoist ke crate root.
pub use crate::open_sse_providers_thinking_levels as thinking_levels;

#[path = "../utils/reasoningContentInjector.rs"]
pub mod reasoning_content_injector;

#[path = "../utils/opencodeFingerprint.rs"]
pub mod opencode_fingerprint;

#[path = "../services/opencodeTlsClient.rs"]
pub mod opencode_tls_client;

pub use crate::open_sse_config_runtime_config as runtime_config;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{json, Map, Value as JsonValue};
use sha2::{Digest, Sha256};

use super::base::{DirectFetchFuture, ExecuteArgs, Headers};
use super::default_executor::DefaultExecutor;
use crate::open_sse_providers_models_helpers::is_muse_spark_model;
use crate::open_sse_providers_shared::ANTHROPIC_API_VERSION;
use crate::open_sse_utils_session_manager::resolve_session_id;

/// OpenCode v2 UA shape: opencode/<channel>/<version>/<client>. Upstream rejects
/// the v1 "opencode/1.18.x" form with 403 FreeTierError since 2026-10-14.
pub const OPENCODE_UA: &str = "opencode/latest/2.0.26/cli";
pub const OPENCODE_CLIENT: &str = "cli";
pub const MAX_SESSION_LENGTH: usize = 256;
pub const MAX_TOOL_NAME_LEN: usize = 128;
pub const SESSION_HEADER: &str = "x-opencode-session";
pub const SESSION_FIELD: &str = "_opencodeSession";
/// `OPENCODE_SESSION_RE = /^ses_[0-9a-f]{12}[0-9A-Za-z]{14}$/` — manual
/// tanpa crate regex (bukan dependensi baru; pola tetap persis asal).
pub const OPENCODE_SESSION_RE_LEN: usize = 30;
const BASE62_CHARS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// Free-lane load shedding: total attempts (first try + retries) and backoff.
/// Live bursts last ~20 s (a request that kept failing for 8 s succeeded at 19 s),
/// so the schedule below covers 800+1600+2400+3200+4000*3 = ~20 s.
pub const OPENCODE_OVERLOAD_ATTEMPTS: usize = 8;
pub const OPENCODE_OVERLOAD_BASE_MS: u64 = 800;
pub const OPENCODE_OVERLOAD_MAX_MS: u64 = 4000;
pub const OPENCODE_OVERLOAD_RE: &str = "overloaded";

/// Apakah string cocok `OPENCODE_SESSION_RE` (`^ses_[0-9a-f]{12}[0-9A-Za-z]{14}$`).
pub fn is_opencode_session_id(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("ses_") else {
        return false;
    };
    let bytes = rest.as_bytes();
    if bytes.len() != 26 {
        return false;
    }
    bytes[..12]
        .iter()
        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        && bytes[12..].iter().all(|b| b.is_ascii_alphanumeric())
}

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn unstable_random() -> String {
    let mut bytes = [0u8; 14];
    let _ = getrandom::fill(&mut bytes);
    let mut out = String::with_capacity(14);
    for byte in bytes {
        out.push(BASE62_CHARS[(byte % 62) as usize] as char);
    }
    out
}

// Session prefix = 12 hex of ~(timeMs * 0x1000 + counter), low 48 bits, like the CLI.
// Upstream decodes it and rejects a non-small counter with 403 FreeTierError
// (live probes: counter 0–16 pass, >=100 fail), so the counter must stay real.
const SESSION_PREFIX_MASK: u64 = (1u64 << 48) - 1;

fn descending_time_hex(time: u64, counter_value: u64) -> String {
    let value = (!time.wrapping_mul(0x1000).wrapping_add(counter_value)) & SESSION_PREFIX_MASK;
    format!("{value:012x}")
}

// ponytail: state proses `lastTimestamp`/`counter` asal (module-level let)
// disimpan sebagai static Mutex — semantik counter per-milisek sama.
static SESSION_COUNTER_STATE: OnceLock<Mutex<(u64, u64)>> = OnceLock::new();

fn session_counter_state() -> &'static Mutex<(u64, u64)> {
    SESSION_COUNTER_STATE.get_or_init(|| Mutex::new((0, 0)))
}

pub fn generate_session_id(timestamp_ms: Option<u128>) -> String {
    let timestamp = timestamp_ms
        .unwrap_or_else(now_ms) as u64;
    let mut guard = session_counter_state()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if timestamp != guard.0 {
        guard.0 = timestamp;
        guard.1 = 0;
    }
    guard.1 += 1;
    let counter = guard.1;
    drop(guard);
    format!(
        "ses_{}{}",
        descending_time_hex(timestamp, counter),
        unstable_random()
    )
}

#[derive(Debug, Clone)]
struct SessionEntry {
    session_id: String,
    last_used: u128,
}

type SessionStore = Vec<(String, SessionEntry)>;

fn session_store() -> &'static Mutex<SessionStore> {
    static STORE: OnceLock<Mutex<SessionStore>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(Vec::new()))
}

fn translated_session_store() -> &'static Mutex<SessionStore> {
    static STORE: OnceLock<Mutex<SessionStore>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(Vec::new()))
}

const MAX_TRANSLATED_SESSIONS: usize = 5000;
const MAX_STABLE_SESSIONS: usize = 1000;

// Upstream decodes the prefix timestamp and refuses sessions whose time is in
// the future or older than the free-tier window (live probes 2026-10-26: a
// Date.now() session passed 10/10 while digest-derived ones passed 1/10). A
// digest is uniform over 2^36 ms, so most translated ids were refused even
// though their shape matched. Mint with the current time and memoize per
// conversation so a conversation keeps one stable, valid session.
pub fn translate_session_id(session_id: Option<&str>, client_tool: Option<&str>) -> String {
    if let Some(session_id) = session_id {
        let trimmed = session_id.trim();
        if is_opencode_session_id(trimmed) {
            return trimmed.to_string();
        }
    }
    let key = format!(
        "{}\0{}",
        client_tool.filter(|t| !t.is_empty()).unwrap_or("generic"),
        session_id.unwrap_or("")
    );
    let now = now_ms();
    let ttl = runtime_config::MEMORY_CONFIG.session_ttl_ms as u128;
    {
        let mut guard = translated_session_store()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        // Lazy prune: pengganti setInterval cleanup asal.
        guard.retain(|(_, entry)| now.saturating_sub(entry.last_used) <= ttl);
        if let Some((_, entry)) = guard.iter_mut().find(|(k, _)| *k == key) {
            entry.last_used = now;
            return entry.session_id.clone();
        }
        let translated = format!(
            "ses_{}{}",
            descending_time_hex(now as u64, 1),
            unstable_random()
        );
        if guard.len() >= MAX_TRANSLATED_SESSIONS {
            guard.remove(0);
        }
        guard.push((
            key,
            SessionEntry {
                session_id: translated.clone(),
                last_used: now,
            },
        ));
        return translated;
    }
}

fn normalize_session(value: Option<&JsonValue>) -> Option<String> {
    let value = value?.as_str()?;
    let normalized = value.trim();
    if normalized.is_empty() || normalized.chars().count() > MAX_SESSION_LENGTH {
        return None;
    }
    Some(normalized.to_string())
}

fn native_session(headers: Option<&JsonValue>) -> Option<String> {
    let obj = headers.and_then(JsonValue::as_object)?;
    for (key, value) in obj {
        if key.to_lowercase() == SESSION_HEADER {
            let normalized = normalize_session(Some(value))?;
            if is_opencode_session_id(&normalized) {
                return Some(normalized);
            }
            // Asal: loop berlanjut ke entri berikutnya (bukan return null
            // segera) — di JS `if (normalized && RE.test) return`, selain
            // itu iterasi lanjut. Karena key header unik per object,
            // perilaku ini setara untuk object biasa.
        }
    }
    None
}

fn identity_key(credentials: &JsonValue) -> String {
    let connection_id: Option<String> = credentials
        .get("connectionId")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| credentials.get("id").and_then(JsonValue::as_str).filter(|s| !s.is_empty()))
        .map(str::to_string);
    if let Some(connection_id) = connection_id {
        let truncated: String = connection_id.chars().take(128).collect();
        return format!("opencode:conn:{truncated}");
    }
    let raw = credentials.get("rawHeaders").cloned().unwrap_or(JsonValue::Null);
    let auth = raw
        .get("authorization")
        .or_else(|| raw.get("Authorization"))
        .or_else(|| raw.get("x-api-key"))
        .or_else(|| raw.get("X-Api-Key"))
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    if !auth.is_empty() {
        let mut hasher = Sha256::new();
        hasher.update(auth.as_bytes());
        let digest = hasher.finalize();
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        return format!("opencode:auth:{}", &hex[..32]);
    }
    "opencode:default".to_string()
}

// Upstream free-tier quota is accounted per session. Minting a fresh
// x-opencode-session on every request burns through it and surfaces as
// 429 FreeUsageLimitError with growing reset-after delays, while the real
// CLI reuses one long-lived canonical session per conversation. Mirror
// that: one stable canonical session per downstream identity, evicted
// after MEMORY_CONFIG.sessionTtlMs like the other session stores.
pub fn stable_session_id(credentials: &JsonValue) -> String {
    let key = identity_key(credentials);
    let now = now_ms();
    let ttl = runtime_config::MEMORY_CONFIG.session_ttl_ms as u128;
    let mut guard = session_store().lock().unwrap_or_else(|e| e.into_inner());
    guard.retain(|(_, entry)| now.saturating_sub(entry.last_used) <= ttl);
    if let Some(pos) = guard.iter().position(|(k, _)| *k == key) {
        let (existing_key, mut entry) = guard.remove(pos);
        entry.last_used = now;
        let session_id = entry.session_id.clone();
        guard.push((existing_key, entry));
        return session_id;
    }
    let session = generate_session_id(Some(now));
    if guard.len() >= MAX_STABLE_SESSIONS {
        guard.remove(0);
    }
    guard.push((
        key,
        SessionEntry {
            session_id: session.clone(),
            last_used: now,
        },
    ));
    session
}

// The memoized sessions above are never refreshed on failure, so once upstream
// spends or flags one, every later request reuses it and fails the same way
// until restart (#5559). Drop the rejected id so the next request mints a fresh
// one. Match by value, not identity key: a concurrent request may already have
// minted a replacement, which must survive.
pub fn forget_opencode_session(session_id: Option<&str>) -> bool {
    let Some(session_id) = session_id.filter(|s| !s.is_empty()) else {
        return false;
    };
    let mut removed = false;
    for store in [session_store(), translated_session_store()] {
        let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
        let before = guard.len();
        guard.retain(|(_, entry)| entry.session_id != session_id);
        if guard.len() != before {
            removed = true;
        }
    }
    removed
}

fn body_has_session_hints(body: Option<&JsonValue>) -> bool {
    let Some(body) = body.filter(|b| b.is_object()) else {
        return false;
    };
    let non_empty_str = |key: &str| -> bool {
        body.get(key)
            .and_then(JsonValue::as_str)
            .is_some_and(|s| !s.trim().is_empty())
    };
    if non_empty_str("session_id")
        || non_empty_str("conversation_id")
        || non_empty_str("prompt_cache_key")
    {
        return true;
    }
    if body
        .get("metadata")
        .and_then(|m| m.get("user_id"))
        .and_then(JsonValue::as_str)
        .is_some_and(|s| !s.trim().is_empty())
    {
        return true;
    }
    if let Some(req) = body.get("request").and_then(|r| r.get("sessionId")) {
        if !req.is_null() && req.to_string() != "\"\"" && !req.as_str().is_some_and(|s| s.is_empty()) {
            // JS: `body.request.sessionId != null && String(...) !== ""`
            let text = match req {
                JsonValue::String(s) => s.clone(),
                other => other.to_string(),
            };
            if !text.is_empty() {
                return true;
            }
        }
    }
    let arr = body
        .get("messages")
        .and_then(JsonValue::as_array)
        .or_else(|| body.get("input").and_then(JsonValue::as_array));
    if let Some(arr) = arr {
        let mut assistant_text = String::new();
        for msg in arr {
            if msg.get("role").and_then(JsonValue::as_str) == Some("assistant") {
                match msg.get("content") {
                    Some(JsonValue::String(s)) => assistant_text.push_str(s),
                    Some(JsonValue::Array(parts)) => {
                        for part in parts {
                            assistant_text.push_str(
                                part.get("text")
                                    .and_then(JsonValue::as_str)
                                    .or_else(|| part.get("output").and_then(JsonValue::as_str))
                                    .unwrap_or(""),
                            );
                        }
                    }
                    _ => {}
                }
                if assistant_text.chars().count() >= 50 {
                    return true;
                }
            }
        }
    }
    false
}

// Strip the thinking suffix "model(level)" so registry lookups hit the base id.
pub fn base_model_id(model: Option<&str>) -> String {
    let model = model.unwrap_or("");
    // JS: `.replace(/\([^()]+\)\s*$/, "")` lalu `.trim()`.
    let trimmed_end = model.trim_end();
    if trimmed_end.ends_with(')') {
        if let Some(idx) = trimmed_end.rfind('(') {
            let inner = &trimmed_end[idx + 1..trimmed_end.len() - 1];
            if !inner.is_empty() && !inner.contains('(') && !inner.contains(')') {
                return trimmed_end[..idx].trim().to_string();
            }
        }
    }
    model.trim().to_string()
}

// Models served by /inference/v1/responses; every other model stays on /chat/completions.
const RESPONSES_MODELS: &[&str] = &[
    "muse-spark-1.2-contributor-free",
    "muse-spark-1.3-contributor-free",
];
const MESSAGES_MODELS: &[&str] = &["union-alpha"];

fn is_responses_model(model: Option<&str>) -> bool {
    let base = base_model_id(model);
    RESPONSES_MODELS.contains(&base.as_str()) || is_muse_spark_model(Some(&base))
}

fn is_messages_model(model: Option<&str>) -> bool {
    MESSAGES_MODELS.contains(&base_model_id(model).as_str())
}

pub fn has_valid_opencode_version(ua: &str) -> bool {
    // Port manual dari `/^opencode\/[a-z0-9-]+\/(\d+)\.\d+\.\d+\/[a-z0-9-]+$/i`.
    let lower = ua.to_lowercase();
    let Some(rest) = lower.strip_prefix("opencode/") else {
        return false;
    };
    let Some((channel, tail)) = rest.split_once('/') else {
        return false;
    };
    if channel.is_empty()
        || !channel
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return false;
    }
    let parts: Vec<&str> = tail.split('/').collect();
    if parts.len() != 2 {
        return false;
    }
    let version = parts[0];
    let client = parts[1];
    if client.is_empty()
        || !client
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return false;
    }
    let version_parts: Vec<&str> = version.split('.').collect();
    if version_parts.len() != 3 {
        return false;
    }
    for part in &version_parts {
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
    }
    version_parts[0].parse::<i64>().map(|major| major >= 2).unwrap_or(false)
}

pub fn resolve_opencode_session(
    body: Option<&JsonValue>,
    credentials: &JsonValue,
    provider_session_id: Option<&str>,
    client_tool: Option<&str>,
) -> String {
    let headers = credentials.get("rawHeaders").cloned().unwrap_or(JsonValue::Null);
    if let Some(native) = native_session(Some(&headers)) {
        return native;
    }

    let mut incoming: Option<String> = None;
    if let Some(obj) = headers.as_object() {
        for (key, value) in obj {
            if key.to_lowercase() == SESSION_HEADER {
                incoming = normalize_session(Some(value));
                break;
            }
        }
    }

    let hinted = incoming.or_else(|| {
        provider_session_id.and_then(|s| {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed.chars().count() > MAX_SESSION_LENGTH {
                None
            } else {
                Some(trimmed.to_string())
            }
        })
    });
    if let Some(hinted) = hinted {
        return translate_session_id(Some(&hinted), client_tool);
    }

    let has_connection = credentials
        .get("connectionId")
        .and_then(JsonValue::as_str)
        .is_some_and(|s| !s.is_empty());
    if has_connection || body_has_session_hints(body) {
        let via_manager = resolve_session_id(
            &crate::open_sse_utils_session_manager::ResolveSessionIdentityOptions {
                headers: Some(headers.clone()),
                body: body.cloned(),
                connection_id: credentials
                    .get("connectionId")
                    .and_then(JsonValue::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                workspace_id: None,
                scope: "opencode".to_string(),
            },
        );
        if !via_manager.is_empty() {
            return translate_session_id(Some(&via_manager), client_tool);
        }
    }

    stable_session_id(credentials)
}

/// Argumen `prepareRequestCredentials({ body, credentials, providerSessionId, clientTool })`.
#[derive(Debug, Clone, Default)]
pub struct PrepareCredentialsArgs<'a> {
    pub body: Option<&'a JsonValue>,
    pub credentials: Option<&'a JsonValue>,
    pub provider_session_id: Option<&'a str>,
    pub client_tool: Option<&'a str>,
}

fn normalize_responses_tools(body: &mut JsonValue) {
    let Some(tools) = body.get_mut("tools") else { return };
    let Some(tools) = tools.as_array_mut() else { return };
    let mut valid_names: HashSet<String> = HashSet::new();
    let mut kept: Vec<JsonValue> = Vec::with_capacity(tools.len());
    for tool in tools.iter() {
        let Some(obj) = tool.as_object() else { continue };
        let fn_obj = obj.get("function").filter(|f| f.is_object());
        let raw_name = match obj.get("name").and_then(JsonValue::as_str) {
            Some(n) => n.to_string(),
            None => fn_obj
                .and_then(|f| f.get("name"))
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string(),
        };
        let name = raw_name.trim();
        if name.is_empty() {
            continue;
        }
        let description = match obj.get("description").and_then(JsonValue::as_str) {
            Some(d) => d.to_string(),
            None => fn_obj
                .and_then(|f| f.get("description"))
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string(),
        };
        let mut parameters: JsonValue = match obj.get("parameters").filter(|p| p.is_object()) {
            Some(p) => p.clone(),
            None => match fn_obj
                .and_then(|f| f.get("parameters"))
                .filter(|p| p.is_object())
            {
                Some(p) => p.clone(),
                None => json!({ "type": "object", "properties": {} }),
            },
        };
        if parameters.get("type").and_then(JsonValue::as_str) == Some("object")
            && parameters.get("properties").is_none()
        {
            if let Some(map) = parameters.as_object_mut() {
                map.insert("properties".to_string(), json!({}));
            }
        }
        let truncated_name: String = name.chars().take(MAX_TOOL_NAME_LEN).collect();
        let mut next = Map::new();
        next.insert("type".to_string(), JsonValue::String("function".to_string()));
        next.insert(
            "name".to_string(),
            JsonValue::String(truncated_name.clone()),
        );
        if !description.is_empty() {
            next.insert("description".to_string(), JsonValue::String(description));
        }
        next.insert("parameters".to_string(), parameters);
        valid_names.insert(truncated_name);
        kept.push(JsonValue::Object(next));
    }
    *tools = kept;

    let drop_choice = match body.get("tool_choice") {
        Some(choice) if choice.is_object() => {
            choice.get("type").and_then(JsonValue::as_str) == Some("function") && {
                let n = choice
                    .get("name")
                    .and_then(JsonValue::as_str)
                    .map(str::trim)
                    .unwrap_or("");
                n.is_empty() || !valid_names.contains(n)
            }
        }
        _ => false,
    };
    if drop_choice {
        if let Some(obj) = body.as_object_mut() {
            obj.remove("tool_choice");
        }
    }
}

fn sanitize_responses_items(body: &mut JsonValue) {
    let Some(input) = body.get_mut("input") else { return };
    let Some(items) = input.as_array_mut() else { return };
    let mut kept: Vec<JsonValue> = Vec::with_capacity(items.len());
    for item in items.drain(..) {
        let Some(obj) = item.as_object() else {
            kept.push(item);
            continue;
        };
        let item_type = obj.get("type").and_then(JsonValue::as_str).unwrap_or("").to_string();
        // Strip prior-turn reasoning items: OpenCode Free uses public/pooled credentials
        // (`Bearer public`) routing to an upstream OpenAI/Console account pool.
        // OpenAI Responses API strictly enforces that reasoning `encrypted_content`
        // can only be decrypted by the exact caller/account that issued it; sending it
        // across different accounts or rotating proxy relays triggers:
        // [invalid_request_error] reasoning `encrypted_content` was not issued to this caller (400).
        // Furthermore, under stateless mode (store=false), omitting encrypted_content
        // causes OpenAI to reject the referenced reasoning item as "not found or was deleted".
        // Dropping prior reasoning items allows multi-turn conversations and tool-calling
        // loops to succeed cleanly.
        if item_type == "reasoning" {
            continue;
        }
        let mut next = item.clone();
        if let Some(map) = next.as_object_mut() {
            map.remove("encrypted_content");
            map.remove("reasoning_encrypted_content");
        }
        if item_type == "function_call" {
            let name_raw = obj
                .get("name")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if name_raw.is_empty() {
                continue;
            }
            let truncated: String = name_raw.chars().take(MAX_TOOL_NAME_LEN).collect();
            if let Some(map) = next.as_object_mut() {
                map.insert("name".to_string(), JsonValue::String(truncated));
                let call_id = crate::open_sse_translator::formats::responses_api::clamp_responses_call_id(
                    obj.get("call_id").and_then(JsonValue::as_str),
                );
                map.insert("call_id".to_string(), JsonValue::String(call_id));
                let arguments =
                    crate::open_sse_translator::formats::responses_api::coerce_responses_arguments(
                        obj.get("arguments"),
                    );
                map.insert("arguments".to_string(), JsonValue::String(arguments));
            }
            kept.push(next);
            continue;
        }
        if item_type == "function_call_output" {
            if let Some(map) = next.as_object_mut() {
                let call_id = crate::open_sse_translator::formats::responses_api::clamp_responses_call_id(
                    obj.get("call_id").and_then(JsonValue::as_str),
                );
                map.insert("call_id".to_string(), JsonValue::String(call_id));
                let output =
                    crate::open_sse_translator::formats::responses_api::coerce_responses_output(
                        obj.get("output"),
                    );
                map.insert("output".to_string(), JsonValue::String(output));
            }
            kept.push(next);
            continue;
        }
        kept.push(next);
    }
    *items = kept;
}

fn normalize_opencode_reasoning(model: &str, body: &mut JsonValue) {
    let Some(obj) = body.as_object_mut() else { return };
    let current = obj.get("reasoning").cloned();
    let current_reasoning = current
        .as_ref()
        .filter(|c| c.is_object())
        .cloned()
        .unwrap_or(JsonValue::Null);
    let requested_effort: Option<String> = match obj.get("reasoning_effort") {
        Some(JsonValue::String(s)) => Some(s.clone()),
        _ => current_reasoning
            .get("effort")
            .and_then(JsonValue::as_str)
            .map(str::to_string),
    };
    let Some(requested_effort) = requested_effort else {
        return;
    };

    let clean_model = base_model_id(Some(if model.is_empty() {
        obj.get("model").and_then(JsonValue::as_str).unwrap_or("")
    } else {
        model
    }));
    let supported_levels =
        thinking_levels::get_thinking_levels(Some("opencode"), Some(&clean_model));
    let mut effort = requested_effort.to_lowercase().trim().to_string();
    if (effort == "max" || effort == "ultra")
        && supported_levels
            .as_ref()
            .is_some_and(|levels| !levels.is_empty())
    {
        let levels = supported_levels.as_ref().unwrap();
        if !levels.iter().any(|l| l == &effort) {
            if effort == "ultra" && levels.iter().any(|l| l == "max") {
                effort = "max".to_string();
            } else if levels.iter().any(|l| l == "xhigh") {
                effort = "xhigh".to_string();
            }
        }
    }

    let mut reasoning = match &current_reasoning {
        JsonValue::Object(m) => m.clone(),
        _ => Map::new(),
    };
    reasoning.insert("effort".to_string(), JsonValue::String(effort));
    if reasoning
        .get("summary")
        .is_none_or(|s| s.is_null() || s.as_str() == Some(""))
    {
        reasoning.insert("summary".to_string(), JsonValue::String("auto".to_string()));
    }
    obj.insert("reasoning".to_string(), JsonValue::Object(reasoning));
    obj.remove("reasoning_effort");
}

// Chat Completions lane: the free backend validates reasoning_effort against the
// plain OpenAI enum (none|minimal|low|medium|high|xhigh|max) and answers 400
// "Invalid option" for anything else — including "auto", which adaptive thinking
// (Claude Code's thinking:{type:"adaptive"}) arrives as. Omitting the field lets
// the upstream pick its own default, which is what adaptive means; same rationale
// as the Responses path above, which rejects "unknown variant `auto`".
fn drop_adaptive_reasoning_effort(body: &mut JsonValue) {
    if body.get("reasoning_effort").and_then(JsonValue::as_str) == Some("auto") {
        if let Some(obj) = body.as_object_mut() {
            obj.remove("reasoning_effort");
        }
    }
}

enum Rejection {
    Overload,
    Session,
}

/// `classifyRejection(response)` — 429/403 saja; body 429 dibaca untuk
/// `\bOverloaded\b`/`overloaded` case-insensitive, gagal baca = session.
fn rejection_kind(status: u16, body_text: &str) -> Option<Rejection> {
    if status != 429 && status != 403 {
        return None;
    }
    if status == 403 {
        return Some(Rejection::Session);
    }
    if body_text.to_lowercase().contains(OPENCODE_OVERLOAD_RE) {
        Some(Rejection::Overload)
    } else {
        Some(Rejection::Session)
    }
}

/// `OpenCodeExecutor` (opencode.js) — `BaseExecutor("opencode",
/// PROVIDERS.opencode)` dengan override session/UA/retry/fingerprint.
#[derive(Clone)]
pub struct OpenCodeExecutor {
    pub inner: DefaultExecutor,
}

impl OpenCodeExecutor {
    /// `constructor()`: `super("opencode", PROVIDERS.opencode)`.
    pub fn new() -> Self {
        OpenCodeExecutor {
            inner: DefaultExecutor::new("opencode"),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.inner.provider
    }

    /// `prepareRequestCredentials({ body, credentials, providerSessionId, clientTool })`.
    pub fn prepare_request_credentials(&self, args: &PrepareCredentialsArgs<'_>) -> JsonValue {
        let source: JsonValue = args
            .credentials
            .cloned()
            .unwrap_or_else(|| JsonValue::Object(Map::new()));
        let session = resolve_opencode_session(
            args.body,
            &source,
            args.provider_session_id,
            args.client_tool,
        );
        let mut next = match source {
            JsonValue::Object(map) => map,
            other => {
                let mut map = Map::new();
                if let Some(obj) = other.as_object() {
                    for (k, v) in obj {
                        map.insert(k.clone(), v.clone());
                    }
                }
                map
            }
        };
        next.insert(SESSION_FIELD.to_string(), JsonValue::String(session));
        JsonValue::Object(next)
    }

    /// `transformRequest(model, body, stream, credentials)` — port 1:1.
    pub fn transform_request(
        &self,
        model: &str,
        body: &JsonValue,
        _stream: bool,
        _credentials: &JsonValue,
    ) -> JsonValue {
        let mut out = body.clone();
        if !out.is_object() {
            return reasoning_content_injector::inject_reasoning_content(
                &self.inner.provider,
                model,
                &out,
            );
        }
        if let Some(obj) = out.as_object_mut() {
            if !model.is_empty() && obj.get("model").is_none_or(|v| v.is_null()) {
                obj.insert("model".to_string(), JsonValue::String(model.to_string()));
            }
            // Zen rejects non-streaming requests on free models with 403 FreeTierError;
            // always stream upstream and let the handler layer aggregate for non-stream clients.
            obj.insert("stream".to_string(), JsonValue::Bool(true));
        }
        let effective_model = if model.is_empty() {
            out.get("model").and_then(JsonValue::as_str).unwrap_or("").to_string()
        } else {
            model.to_string()
        };
        if is_responses_model(Some(&effective_model)) {
            if let Some(obj) = out.as_object_mut() {
                // ponytail: only models confirmed auto-only; widen the allowlist when evidence appears.
                let tool_choice_matches = obj
                    .get("tool_choice")
                    .is_some_and(|v| v != &JsonValue::String("auto".to_string()));
                let in_allowlist = self
                    .inner
                    .base
                    .cfg("quirks")
                    .and_then(|q| q.get("forceAutoToolChoiceModels"))
                    .and_then(JsonValue::as_array)
                    .is_some_and(|arr| {
                        arr.iter().any(|v| {
                            v.as_str().is_some_and(|s| s == base_model_id(Some(model)))
                        })
                    });
                if tool_choice_matches && in_allowlist {
                    obj.insert("tool_choice".to_string(), JsonValue::String("auto".to_string()));
                }
            }
            if let Some(input) = out.get("input").cloned() {
                if let Some(normalized) =
                    crate::open_sse_translator::formats::responses_api::normalize_responses_input(
                        &input,
                    )
                {
                    if let Some(obj) = out.as_object_mut() {
                        obj.insert("input".to_string(), JsonValue::Array(normalized));
                    }
                }
            }
            let needs_placeholder = match out.get("input") {
                Some(v) => !v.is_array() || v.as_array().is_some_and(|a| a.is_empty()),
                None => true,
            };
            if needs_placeholder {
                if let Some(obj) = out.as_object_mut() {
                    obj.insert(
                        "input".to_string(),
                        json!([{
                            "type": "message",
                            "role": "user",
                            "content": [{ "type": "input_text", "text": "..." }]
                        }]),
                    );
                }
            }
            if let Some(obj) = out.as_object_mut() {
                // Responses API names the output cap max_output_tokens and takes thinking
                // as reasoning:{effort,summary} — normalize the Chat fields at this boundary.
                if !obj.contains_key("max_output_tokens") {
                    if let Some(v) = obj.get("max_completion_tokens").cloned() {
                        obj.insert("max_output_tokens".to_string(), v);
                    } else if let Some(v) = obj.get("max_tokens").cloned() {
                        obj.insert("max_output_tokens".to_string(), v);
                    }
                }
                obj.remove("max_tokens");
                obj.remove("max_completion_tokens");
            }
            normalize_opencode_reasoning(model, &mut out);
            if let Some(obj) = out.as_object_mut() {
                obj.insert("stream".to_string(), JsonValue::Bool(true));
                obj.insert("store".to_string(), JsonValue::Bool(false));
            }
            normalize_responses_tools(&mut out);
            sanitize_responses_items(&mut out);
            // Free-tier fingerprint tools are required even when an agent client
            // already supplied tools. ZCode/Claude Code requests normally have
            // non-empty tool arrays; skipping cloaking here triggers 403 FreeTierError.
            let _ = opencode_fingerprint::apply_fingerprint_tools(&mut out, true, false);
        } else {
            drop_adaptive_reasoning_effort(&mut out);
            let claude = is_messages_model(Some(&effective_model));
            let _ = opencode_fingerprint::apply_fingerprint_tools(&mut out, false, claude);
        }
        reasoning_content_injector::inject_reasoning_content(&self.inner.provider, model, &out)
    }

    // Free tier moved from /zen/v1 to /inference/v1 (OpenCode v2); /zen/v1 now
    // answers every free request with 403 FreeTierError.
    pub fn build_url(
        &self,
        model: &str,
        _stream: bool,
        _url_index: usize,
        _credentials: &JsonValue,
    ) -> Result<String, String> {
        // `this.config.baseUrl` asal = transport.baseUrl registry (super).
        let base = self
            .inner
            .base
            .cfg_str("baseUrl")
            .ok_or_else(|| "provider opencode has no baseUrl in registry".to_string())?
            .to_string();
        let base = base.strip_suffix('/').unwrap_or(&base).to_string();
        if is_responses_model(Some(model)) {
            return Ok(format!("{base}/inference/v1/responses"));
        }
        if is_messages_model(Some(model)) {
            return Ok(format!("{base}/inference/v1/messages"));
        }
        Ok(format!("{base}/inference/v1/chat/completions"))
    }

    pub fn build_headers(
        &self,
        credentials: &JsonValue,
        stream: bool,
        url: &str,
    ) -> Headers {
        let raw = credentials.get("rawHeaders").and_then(JsonValue::as_object);
        let lower: HashMap<String, String> = raw
            .map(|obj| {
                obj.iter()
                    .filter_map(|(k, v)| {
                        v.as_str().map(|s| (k.to_lowercase(), s.to_string()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let downstream_ua = lower.get("user-agent").cloned().unwrap_or_default();
        let is_opencode_downstream = has_valid_opencode_version(&downstream_ua);

        let session = credentials
            .get(SESSION_FIELD)
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                self.prepare_request_credentials(&PrepareCredentialsArgs {
                    body: None,
                    credentials: Some(credentials),
                    provider_session_id: None,
                    client_tool: None,
                })
                .get(SESSION_FIELD)
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string()
            });

        // Mirrors the v2 CLI. Upstream needs x-opencode-session-id next to
        // x-opencode-session, and rejects any x-opencode-request (v1 only) with 403.
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/json");
        headers.set("Authorization", "Bearer public");
        headers.set(
            "User-Agent",
            if is_opencode_downstream {
                &downstream_ua
            } else {
                OPENCODE_UA
            },
        );
        let client = lower
            .get("x-opencode-client")
            .filter(|s| !s.is_empty())
            .map(|s| s.as_str())
            .unwrap_or(OPENCODE_CLIENT);
        headers.set("x-opencode-client", client);
        headers.set("x-opencode-session", &session);
        headers.set("x-opencode-session-id", &session);
        headers.set("x-session-affinity", &session);
        headers.set("x-session-id", &session);
        let project = lower
            .get("x-opencode-project")
            .filter(|s| !s.is_empty())
            .map(|s| s.as_str())
            .unwrap_or("global");
        headers.set("x-opencode-project", project);
        headers.set("Accept", if stream { "text/event-stream" } else { "*/*" });
        if url.ends_with("/messages") {
            headers.set("anthropic-version", ANTHROPIC_API_VERSION);
        }
        headers
    }

    async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        // `execute(args)` asal: siapkan kredensial sesi dulu, lalu
        // super.execute dengan directFetch = opencodeTlsFetch (adapter
        // proxyCapable di proxyFetch.js). Di port ini hook tersebut
        // dipasang pada clone BaseExecutor di bawah; error TLS/proxy
        // dikembalikan apa adanya (strict membungkusnya) — tanpa fallback
        // direct diam-diam.
        let prepared = self.prepare_request_credentials(&PrepareCredentialsArgs {
            body: Some(body),
            credentials: Some(credentials),
            provider_session_id: credentials.get("providerSessionId").and_then(JsonValue::as_str),
            client_tool: credentials.get("clientTool").and_then(JsonValue::as_str),
        });
        let session_id = prepared
            .get(SESSION_FIELD)
            .and_then(JsonValue::as_str)
            .map(str::to_string);

        // Adapter `directFetch` proxyCapable asal: Vercel relay menang,
        // strict + intended + tak ter-resolve gagal sebelum fetch apa pun,
        // selain itu `opencode_tls_fetch` dengan proxy ter-resolve (atau
        // "" untuk direct). Di-hoist sebelum loop agar hook yang sama
        // dipakai setiap attempt.
        let fetch_abort = abort.clone();
        let mut base = self.inner.base.clone();
        base.direct_fetch = Some(Arc::new(
            move |url: String,
                  headers: Headers,
                  body: String,
                  credentials: JsonValue|
             -> DirectFetchFuture {
                let signal_aborted = fetch_abort.as_ref().is_some_and(|t| t.is_cancelled());
                Box::pin(async move {
                    let po = crate::open_sse_services_token_refresh::proxy_options_from_credentials(
                        Some(&credentials),
                    );
                    let proxy_url =
                        crate::open_sse_utils_proxy_fetch::resolve_proxy_url(&url, po.as_ref());
                    let strict = po.as_ref().is_some_and(|o| o.strict_proxy);
                    let relay_configured = po
                        .as_ref()
                        .and_then(|o| o.vercel_relay_url.as_deref())
                        .is_some_and(|s| !s.trim().is_empty());
                    if relay_configured {
                        let options =
                            crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions {
                                method: Some("POST".to_string()),
                                headers: headers.clone(),
                                body: Some(body.into_bytes()),
                                ..Default::default()
                            };
                        match crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(
                            &url,
                            &options,
                            po.as_ref(),
                        )
                        .await
                        {
                            Ok(resp) => Ok(resp),
                            Err(e) => Err(opencode_tls_client::sanitize(
                                &e.to_string(),
                                po.as_ref()
                                    .and_then(|o| o.vercel_relay_url.as_deref()),
                            )),
                        }
                    } else if strict
                        && po.as_ref().is_some_and(|o| o.is_proxy_intended())
                        && proxy_url.is_none()
                    {
                        Err("[ProxyFetch] Proxy required but none resolved (strictProxy=true)"
                            .to_string())
                    } else {
                        let mut headers_obj = Map::new();
                        for (k, v) in &headers.0 {
                            headers_obj.insert(k.clone(), JsonValue::String(v.clone()));
                        }
                        match opencode_tls_client::opencode_tls_fetch(
                            &url,
                            opencode_tls_client::OpencodeTlsFetchOptions {
                                method: Some("POST".to_string()),
                                headers: Some(JsonValue::Object(headers_obj)),
                                body: Some(body),
                                signal_aborted,
                                timeout_ms: None,
                                proxy_url: proxy_url.clone(),
                            },
                        )
                        .await
                        {
                            Ok(resp) => Ok(resp),
                            // Adapter proxyCapable asal me-rethrow error apa adanya:
                            // tidak ada fallback direct.
                            Err(e) => {
                                if strict {
                                    Err(format!(
                                        "[ProxyFetch] Proxy required but failed (strictProxy=true): {}",
                                        e.message
                                    ))
                                } else {
                                    Err(e.message)
                                }
                            }
                        }
                    }
                })
            },
        ));

        // The free lane sheds load with 429 "The inference service is overloaded.
        // Please try again later." even after the request passes the TLS gate, and
        // the OpenCode CLI retries it. Match that behaviour here: inspect a clone of
        // the body, retry transient overloads with backoff, and hand back every
        // other response untouched.
        let mut attempt: usize = 1;
        loop {
            let mut effective_body = body.clone();
            if let Some(obj) = effective_body.as_object_mut() {
                obj.insert("model".to_string(), JsonValue::String(model.to_string()));
                obj.insert("stream".to_string(), JsonValue::Bool(stream));
            }
            let me = self.clone();
            let result = base
                .execute_with(
                    ExecuteArgs {
                        model,
                        body: &effective_body,
                        stream,
                        credentials: &prepared,
                        provider_overrides: None,
                        abort: abort.clone(),
                    },
                    {
                        let me = me.clone();
                        move |m, s, idx, c| me.build_url(m, s, idx, c)
                    },
                    {
                        let me = me.clone();
                        move |c, s, url, _m, _b| Ok(me.build_headers(c, s, url))
                    },
                    {
                        let me = me.clone();
                        move |m, b, s, c| me.transform_request(m, b, s, c)
                    },
                )
                .await?;
            let response = result.response;
            let status = response.status().as_u16();
            let headers_snapshot = response.headers().clone();
            if status != 429 && status != 403 {
                return Ok(response);
            }
            // Baca body untuk klasifikasi; respons non-retryable dibangun
            // ulang dari bytes yang sama agar tetap utuh untuk pemanggil.
            let text_result = response.text().await;
            let (kind, body_text) = match text_result {
                Ok(text) => (rejection_kind(status, &text), text),
                Err(_) => (Some(Rejection::Session), String::new()),
            };
            let kind = match kind {
                Some(k) => k,
                None => {
                    return Ok(rebuild_response(status, headers_snapshot, body_text));
                }
            };
            match kind {
                Rejection::Session => {
                    // A client-supplied native session is not ours to replace; this only
                    // drops ids we minted, so the next request starts on a fresh one.
                    if forget_opencode_session(session_id.as_deref()) {
                        tracing::debug!(target: "SESSION", "OpenCode {status}: dropped cached session, next request re-mints");
                    }
                    return Ok(rebuild_response(status, headers_snapshot, body_text));
                }
                Rejection::Overload => {
                    // Backoff di-race terhadap token abort di bawah.
                    if attempt >= OPENCODE_OVERLOAD_ATTEMPTS {
                        return Ok(rebuild_response(status, headers_snapshot, body_text));
                    }
                    tracing::debug!(target: "RETRY", "OpenCode free lane overloaded, retry {attempt}/{}",
                        OPENCODE_OVERLOAD_ATTEMPTS - 1);
                    let backoff = (OPENCODE_OVERLOAD_BASE_MS * attempt as u64)
                        .min(OPENCODE_OVERLOAD_MAX_MS);
                    // `sleep(backoff + Math.random() * 250, signal)` asal.
                    let jitter_ms = (now_ms() % 251) as u64;
                    match &abort {
                        Some(token) => tokio::select! {
                            biased;
                            _ = token.cancelled() => return Err("Request aborted".to_string()),
                            _ = tokio::time::sleep(Duration::from_millis(backoff + jitter_ms)) => {},
                        },
                        None => tokio::time::sleep(Duration::from_millis(backoff + jitter_ms)).await,
                    }
                    attempt += 1;
                }
            }
        }
    }
}

/// Bangun ulang `reqwest::Response` dari status/header/teks (pola
/// `rebuild_response` di claude.rs/minimax-code.rs; tanpa crate baru).
fn rebuild_response(
    status: u16,
    headers: reqwest::header::HeaderMap,
    body_text: String,
) -> reqwest::Response {
    let mut builder = axum::http::Response::builder().status(status);
    for (name, value) in headers.iter() {
        if name.as_str().eq_ignore_ascii_case("x-9r-proxy-via") {
            continue;
        }
        builder = builder.header(name.as_str(), value.as_bytes());
    }
    let http_response = builder.body(body_text).expect("valid response builder");
    reqwest::Response::from(http_response)
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for OpenCodeExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, true, &req.credentials, Some(req.abort.clone()))
            .await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, false, &req.credentials, Some(req.abort.clone()))
            .await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/opencode.js"
}
