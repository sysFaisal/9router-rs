//! Port dari 9router `open-sse/utils/sessionManager.js`.
//! Session Manager for Antigravity Cloud Code — session ID generation and
//! caching for prompt caching continuity. Mimics the Antigravity binary
//! behavior: generates a session ID at startup and keeps it for the process
//! lifetime, scoped per account/connection.
//! Mapping nama JS->Rust: `deriveSessionId` -> `derive_session_id`,
//! `generateBinaryStyleId` -> `generate_binary_style_id`,
//! `clearSessionStore` -> `clear_session_store`,
//! `resolveSessionIdentity` -> `resolve_session_identity`,
//! `resolveSessionId` -> `resolve_session_id`,
//! `resolveContinuationId` -> `resolve_continuation_id`,
//! `captureSessionId` -> `capture_session_id`,
//! `toNumericSessionId` -> `to_numeric_session_id`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - Argumen object JS (`{ headers, body, connectionId, workspaceId, scope }`)
//!   menjadi [`ResolveSessionIdentityOptions`]; `resolveContinuationId({...})`
//!   menjadi [`ResolveContinuationOptions`]. `None` mewakili field yang absen.
//!   `headers`/`body` adalah `Value` opsional (bentuk mentah apa adanya).
//! - Store `Map` JS menjadi `Vec` berurutan insert (lookup linear; store dibatasi
//!   1000/5000 entri): evict-tertua = elemen pertama, persis seperti iterasi
//!   `Map.keys()` JS. `resolveContinuationId` me-refresh urutan dengan
//!   remove+push mengikuti `delete`+`set` asal.
//! - Interval cleanup JS (tiap `sessionCleanupIntervalMs` = 30 menit, entri
//!   kedaluwarsa bila tidak dipakai > `sessionTtlMs` = 2 jam) tidak di-spawn
//!   sebagai thread; pruning dilakukan malas (lazy) pada setiap akses store.
//!   Hasil yang dikembalikan pemanggil identik; satu-satunya beda adalah entri
//!   kedaluwarsa yang masih tertinggal di memori sampai akses berikutnya.
//!   ponytail: lazy prune menggantikan `setInterval` cleanup; upgrade path:
//!   spawn interval thread bila perilaku background persis dibutuhkan.
//! - `MEMORY_CONFIG.sessionTtlMs` (`config/runtimeConfig.js:28`) disalin inline
//!   sebagai konstanta lokal; `runtimeConfig.rs` belum terport penuh.
//!   ponytail: ganti dengan import config saat runtimeConfig terport.
//! - Regex JS (`/_session_([a-f0-9-]+)$/`, `/^[a-z]+\/([0-9a-f-]{36})\//i`,
//!   `/^-?\d+$/`) diterjemahkan manual — tidak ada crate regex di workspace.
//! - Panjang JS (`.length`, unit UTF-16) dipertahankan via `utf16_len`.

use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

// `MEMORY_CONFIG.sessionTtlMs` (`config/runtimeConfig.js:28`) — lihat header.
const SESSION_TTL_MS: u128 = 2 * 60 * 60 * 1000;
const MAX_SESSIONS: usize = 1000;
const MAX_ASSISTANT_SESSIONS: usize = 5000;
const MAX_CONTINUATION_SESSIONS: usize = 5000;

// Client headers/body fields that carry an upstream session id (priority order)
const SESSION_HEADER_KEYS: &[&str] = &["x-session-id", "session-id", "session_id", "x-amp-thread-id"];
const CLAUDE_CODE_SESSION_HEADER: &str = "x-claude-code-session-id";
const ASSISTANT_MIN_LEN: usize = 50;
const ASSISTANT_CAP_LEN: usize = 50;

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn random_uuid() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn utf16_len(s: &str) -> usize {
    s.chars().map(|c| c.len_utf16()).sum()
}

/// `String.prototype.slice(start, start+len)` atas unit UTF-16 JS.
fn utf16_slice(s: &str, start: usize, len: usize) -> String {
    let mut out = String::new();
    let mut offset = 0usize;
    for c in s.chars() {
        let width = c.len_utf16();
        if offset >= start && offset < start + len {
            out.push(c);
        }
        offset += width;
    }
    out
}

fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// Koersi `String(x)` JS seadanya untuk nilai primitif (dipakai jalur
/// sessionId antigravity dan akumulasi teks assistant).
fn js_string_coerce(v: &Value) -> String {
    // `String(x)` JS: object -> "[object Object]", array -> join(",")
    // dengan null/undefined menjadi "".
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "null".to_string(),
        Value::Bool(b) => {
            if *b {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        Value::Number(n) => n.to_string(),
        Value::Array(items) => items
            .iter()
            .map(|item| {
                if item.is_null() {
                    String::new()
                } else {
                    js_string_coerce(item)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

#[derive(Debug, Clone)]
struct SessionEntry {
    session_id: String,
    last_used: u128,
}

#[derive(Debug, Clone)]
struct ContinuationEntry {
    continuation_id: String,
    last_used: u128,
}

fn runtime_store() -> &'static Mutex<Vec<(String, SessionEntry)>> {
    static STORE: OnceLock<Mutex<Vec<(String, SessionEntry)>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(Vec::new()))
}

fn assistant_store() -> &'static Mutex<Vec<(String, SessionEntry)>> {
    static STORE: OnceLock<Mutex<Vec<(String, SessionEntry)>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(Vec::new()))
}

fn continuation_store() -> &'static Mutex<Vec<(String, ContinuationEntry)>> {
    static STORE: OnceLock<Mutex<Vec<(String, ContinuationEntry)>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(Vec::new()))
}

fn prune_expired<T>(store: &mut Vec<(String, T)>, now: u128, last_used: fn(&T) -> u128) {
    store.retain(|(_, entry)| now.saturating_sub(last_used(entry)) <= SESSION_TTL_MS);
}

/// `normalizeSessionId(value)` lokal asal: trim, tolak kosong dan panjang > 256
/// (unit UTF-16, persis `.length` JS).
pub fn normalize_session_id(value: Option<&Value>) -> Option<String> {
    let Value::String(s) = value? else { return None };
    let v = s.trim();
    if v.is_empty() || utf16_len(v) > 256 {
        return None;
    }
    Some(v.to_string())
}

fn normalize_session_id_str(value: Option<&str>) -> Option<String> {
    let v = value?.trim();
    if v.is_empty() || utf16_len(v) > 256 {
        return None;
    }
    Some(v.to_string())
}

/// `generateBinaryStyleId()` — `crypto.randomUUID() + Date.now().toString()`.
pub fn generate_binary_style_id() -> String {
    format!("{}{}", random_uuid(), now_ms())
}

/// `deriveSessionId(connectionId)` — Get or create a session ID for the given
/// connection. Falsy (absen/kosong) selalu menghasilkan ID baru tanpa disimpan,
/// persis asal.
pub fn derive_session_id(connection_id: Option<&str>) -> String {
    let Some(connection_id) = connection_id.filter(|s| !s.is_empty()) else {
        return generate_binary_style_id();
    };
    let mut store = runtime_store().lock().unwrap_or_else(|e| e.into_inner());
    let now = now_ms();
    prune_expired(&mut store, now, |e| e.last_used);
    if let Some((_, existing)) = store.iter_mut().find(|(k, _)| k == connection_id) {
        existing.last_used = now;
        return existing.session_id.clone();
    }
    if store.len() >= MAX_SESSIONS {
        store.remove(0);
    }
    let session_id = generate_binary_style_id();
    store.push((
        connection_id.to_string(),
        SessionEntry {
            session_id: session_id.clone(),
            last_used: now,
        },
    ));
    session_id
}

/// `clearSessionStore()` — Clears all session IDs.
pub fn clear_session_store() {
    runtime_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    assistant_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    continuation_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}

fn sha16(text: &str) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(text.as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    hex[..16].to_string()
}

// Extract Claude Code session id from metadata.user_id (_session_{uuid} | JSON {session_id})
fn extract_claude_code_session(user_id: Option<&Value>) -> Option<String> {
    let Value::String(user_id) = user_id? else { return None };
    if user_id.is_empty() {
        return None;
    }
    // /_session_([a-f0-9-]+)$/ manual: kemunculan marker paling kiri yang
    // sisa sesudahnya murni [a-f0-9-] sampai akhir string.
    let mut search_from = 0usize;
    while let Some(rel) = user_id[search_from..].find("_session_") {
        let idx = search_from + rel;
        let suffix = &user_id[idx + "_session_".len()..];
        if !suffix.is_empty()
            && suffix
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || b == b'-')
        {
            return Some(suffix.to_string());
        }
        search_from = idx + 1;
    }
    if user_id.starts_with('{') {
        if let Ok(parsed) = serde_json::from_str::<Value>(user_id) {
            return normalize_session_id(parsed.get("session_id"));
        }
    }
    None
}

// Lowercase-key lookup for raw client headers
fn header_value(headers: Option<&Value>, key: &str) -> Option<String> {
    let Value::Object(map) = headers? else { return None };
    let direct = map.get(key).filter(|v| !v.is_null());
    let picked = match direct {
        Some(v) => Some(v),
        None => map.get(&key.to_lowercase()),
    };
    normalize_session_id(picked)
}

// Read client-provided session id from headers/body (no generation).
// Antigravity envelope carries session in request.sessionId; requestId embeds conversation uuid
fn extract_antigravity_session(body: Option<&Value>) -> Option<String> {
    let body = body?;
    // JS: `const sid = body?.request?.sessionId;
    //       if (sid != null && sid !== "") return normalizeSessionId(String(sid));`
    if let Some(sid) = body.get("request").and_then(|r| r.get("sessionId")) {
        if !sid.is_null() && sid.as_str() != Some("") {
            return normalize_session_id(Some(&Value::String(js_string_coerce(sid))));
        }
    }
    let request_id = body.get("requestId").and_then(|v| v.as_str())?;
    // pola `/^[a-z]+\/([0-9a-f-]{36})\//i` manual atas byte ASCII (pola hanya ASCII).
    let bytes = request_id.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
        i += 1;
    }
    if i == 0 || i >= bytes.len() || bytes[i] != b'/' {
        return None;
    }
    let start = i + 1;
    if start + 36 >= bytes.len() {
        return None;
    }
    let captured = &bytes[start..start + 36];
    if !captured
        .iter()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b) || (b'A'..=b'F').contains(b) || *b == b'-')
    {
        return None;
    }
    if bytes[start + 36] != b'/' {
        return None;
    }
    let captured = String::from_utf8_lossy(captured).into_owned();
    normalize_session_id(Some(&Value::String(captured)))
}

fn extract_client_session_id(
    headers: Option<&Value>,
    body: Option<&Value>,
    scope: &str,
) -> Option<String> {
    // Claude Code sends the session in a header AND in metadata.user_id; the header
    // survives translation to formats that drop metadata (e.g. Responses API).
    let claude_from_body = body
        .and_then(|b| b.get("metadata"))
        .and_then(|m| m.get("user_id"));
    let claude = extract_claude_code_session(claude_from_body)
        .or_else(|| header_value(headers, CLAUDE_CODE_SESSION_HEADER));
    if let Some(claude) = claude {
        return Some(format!("claude:{claude}"));
    }
    let antigravity = extract_antigravity_session(body);
    if let Some(antigravity) = antigravity {
        return Some(format!("antigravity:{antigravity}"));
    }
    for key in SESSION_HEADER_KEYS {
        if let Some(v) = header_value(headers, key) {
            return Some(v);
        }
    }
    let request_id = if scope == "kiro" {
        None
    } else {
        header_value(headers, "x-client-request-id")
    };
    if let Some(request_id) = request_id {
        return Some(request_id);
    }
    let metadata_user_id = if scope == "kiro" {
        None
    } else {
        body.and_then(|b| b.get("metadata")).and_then(|m| m.get("user_id"))
    };
    normalize_session_id(body.and_then(|b| b.get("prompt_cache_key")))
        .or_else(|| normalize_session_id(body.and_then(|b| b.get("session_id"))))
        .or_else(|| normalize_session_id(body.and_then(|b| b.get("conversation_id"))))
        .or_else(|| normalize_session_id(metadata_user_id))
}

fn request_messages(body: Option<&Value>) -> Vec<Value> {
    if let Some(messages) = body.and_then(|b| b.get("messages")).and_then(|m| m.as_array()) {
        return messages.clone();
    }
    if let Some(input) = body.and_then(|b| b.get("input")).and_then(|m| m.as_array()) {
        return input.clone();
    }
    Vec::new()
}

// Accumulate assistant text from OpenAI/Responses-style input/messages (cap-limited)
fn accumulate_assistant_text(body: Option<&Value>) -> String {
    let items = request_messages(body);
    let mut text = String::new();
    for item in &items {
        if item.get("role").and_then(|r| r.as_str()) != Some("assistant") {
            continue;
        }
        match item.get("content") {
            Some(Value::String(s)) => text.push_str(s),
            Some(Value::Array(parts)) => {
                for c in parts {
                    let picked = c.get("text").filter(|v| js_truthy(v)).or_else(|| c.get("output").filter(|v| js_truthy(v)));
                    if let Some(picked) = picked {
                        text.push_str(&js_string_coerce(picked));
                    }
                }
            }
            _ => {}
        }
        if utf16_len(&text) >= ASSISTANT_CAP_LEN {
            break;
        }
    }
    text
}

// Stable session id keyed on accumulated assistant text (avoids collision on identical first user prompt)
fn assistant_text_session_id(scope: &str, body: Option<&Value>) -> Option<String> {
    let text = accumulate_assistant_text(body);
    if utf16_len(&text) < ASSISTANT_MIN_LEN {
        return None;
    }
    let hash = sha16(&format!("{scope}:{}", utf16_slice(&text, 0, ASSISTANT_CAP_LEN)));
    let mut store = assistant_store().lock().unwrap_or_else(|e| e.into_inner());
    let now = now_ms();
    prune_expired(&mut store, now, |e| e.last_used);
    if let Some((_, existing)) = store.iter_mut().find(|(k, _)| *k == hash) {
        existing.last_used = now;
        return Some(existing.session_id.clone());
    }
    if store.len() >= MAX_ASSISTANT_SESSIONS {
        store.remove(0);
    }
    let session_id = generate_binary_style_id();
    store.push((
        hash,
        SessionEntry {
            session_id: session_id.clone(),
            last_used: now,
        },
    ));
    Some(session_id)
}

/// Opsi `resolveSessionIdentity({...})` asal.
#[derive(Debug, Clone, Default)]
pub struct ResolveSessionIdentityOptions {
    /// `headers` asal — raw client request headers.
    pub headers: Option<Value>,
    /// `body` asal — parsed request body.
    pub body: Option<Value>,
    /// `connectionId` asal — fallback scope.
    pub connection_id: Option<String>,
    /// `workspaceId` asal — provider workspace id (account-wide fallback).
    pub workspace_id: Option<String>,
    /// `scope` asal — provider scope to isolate cache keys across providers.
    pub scope: String,
}

/// Hasil `resolveSessionIdentity` asal: `{ sessionId, ephemeral }`.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionIdentity {
    pub session_id: String,
    pub ephemeral: bool,
}

/// `resolveSessionIdentity(opts)` — Resolve a conversation-stable session id.
/// Priority: client session → accumulated-assistant-text hash → workspaceId →
/// per-connection.
pub fn resolve_session_identity(opts: &ResolveSessionIdentityOptions) -> SessionIdentity {
    let scope = opts.scope.as_str();
    let client = extract_client_session_id(opts.headers.as_ref(), opts.body.as_ref(), scope);
    if let Some(client) = client {
        return SessionIdentity {
            session_id: client,
            ephemeral: false,
        };
    }
    let from_assistant = if scope == "kiro" {
        None
    } else {
        assistant_text_session_id(
            &format!("{scope}:{}", opts.connection_id.as_deref().unwrap_or("")),
            opts.body.as_ref(),
        )
    };
    if let Some(from_assistant) = from_assistant {
        return SessionIdentity {
            session_id: from_assistant,
            ephemeral: false,
        };
    }
    if let Some(ws) = normalize_session_id_str(opts.workspace_id.as_deref()) {
        return SessionIdentity {
            session_id: ws,
            ephemeral: false,
        };
    }
    if scope == "kiro" {
        return SessionIdentity {
            session_id: generate_binary_style_id(),
            ephemeral: true,
        };
    }
    SessionIdentity {
        session_id: derive_session_id(opts.connection_id.as_deref()),
        ephemeral: false,
    }
}

/// `resolveSessionId(opts)` — `resolveSessionIdentity(opts).sessionId`.
pub fn resolve_session_id(opts: &ResolveSessionIdentityOptions) -> String {
    resolve_session_identity(opts).session_id
}

/// Opsi `resolveContinuationId({...})` asal.
#[derive(Debug, Clone, Default)]
pub struct ResolveContinuationOptions {
    pub session_id: Option<String>,
    pub connection_id: Option<String>,
    pub scope: String,
    pub ephemeral: bool,
}

/// `resolveContinuationId({...})`.
pub fn resolve_continuation_id(opts: &ResolveContinuationOptions) -> String {
    if opts.ephemeral {
        return random_uuid();
    }
    let key = format!(
        "{}:{}:{}",
        opts.scope,
        opts.connection_id.as_deref().unwrap_or(""),
        opts.session_id.as_deref().unwrap_or("")
    );
    let mut store = continuation_store().lock().unwrap_or_else(|e| e.into_inner());
    let now = now_ms();
    prune_expired(&mut store, now, |e| e.last_used);
    if let Some(pos) = store.iter().position(|(k, _)| *k == key) {
        // JS: get -> update lastUsed -> delete -> set (pindah ke akhir Map).
        let (key, mut entry) = store.remove(pos);
        entry.last_used = now;
        let continuation_id = entry.continuation_id.clone();
        store.push((key, entry));
        return continuation_id;
    }
    let continuation_id = random_uuid();
    if store.len() >= MAX_CONTINUATION_SESSIONS {
        store.remove(0);
    }
    store.push((
        key,
        ContinuationEntry {
            continuation_id: continuation_id.clone(),
            last_used: now,
        },
    ));
    continuation_id
}

/// `captureSessionId(body, credentials, connectionId, scope = "")` — Capture
/// session id from request body + credentials (envelope still intact here).
pub fn capture_session_id(
    body: Option<&Value>,
    credentials: Option<&Value>,
    connection_id: Option<&str>,
    scope: &str,
) -> String {
    let headers = credentials.and_then(|c| c.get("rawHeaders")).cloned();
    resolve_session_id(&ResolveSessionIdentityOptions {
        headers,
        body: body.cloned(),
        connection_id: connection_id.map(|s| s.to_string()),
        workspace_id: None,
        scope: scope.to_string(),
    })
}

/// `toNumericSessionId(sessionId)` — Convert any session id to Antigravity
/// numeric format "-<int64>" (matches real AG / CLIProxyAPI). Already-numeric
/// ids (native AG sessionId) pass through unchanged.
pub fn to_numeric_session_id(session_id: Option<&Value>) -> Option<String> {
    let v = normalize_session_id(session_id)?;
    let numeric = {
        let t = v.strip_prefix('-').unwrap_or(&v);
        !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit())
    };
    if numeric {
        return Some(v);
    }
    use sha2::Digest;
    let digest = sha2::Sha256::digest(v.as_bytes());
    let head: u64 = u64::from_be_bytes(digest[0..8].try_into().unwrap());
    Some(format!("-{}", head & 0x7fff_ffff_ffff_ffffu64))
}
