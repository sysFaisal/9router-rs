//! Port dari 9router `open-sse/utils/kiroSessionReplay.js`.
//! Preserves Kiro cacheability by freezing the first user message (`msg0`) for
//! a session, replaying that exact message as the first history user on later
//! turns, and injecting volatile current-time context only into the current turn.
//! Mapping nama JS->Rust: `applyKiroSessionReplay` -> `apply_kiro_session_replay`,
//! `clearKiroSessionReplayStore` -> `clear_kiro_session_replay_store`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - Argumen object JS (`{ conversationId, connectionId, modelId, systemPrompt,
//!   contentPrefix, currentContentPrefix, history, currentMessage }`) menjadi
//!   [`ApplyKiroSessionReplayParams`]. Default JS (`""`/`[]`) menjadi field
//!   kosong/`Value::Null` yang diperlakukan setara oleh helper lokal
//!   (persis guard falsy asal).
//! - Store `Map` JS menjadi `Vec` berurutan insert; evict-tertua = elemen
//!   pertama, persis iterasi `Map.keys()` JS.
//! - Interval cleanup JS (tiap `sessionCleanupIntervalMs`, entri kedaluwarsa
//!   bila tidak dipakai > `sessionTtlMs`) tidak di-spawn sebagai thread;
//!   pruning dilakukan malas pada setiap pemanggilan.
//!   ponytail: lazy prune menggantikan `setInterval` cleanup; upgrade path:
//!   spawn interval thread bila perilaku background persis dibutuhkan.
//! - `MEMORY_CONFIG.sessionTtlMs` (`config/runtimeConfig.js:28`) disalin inline
//!   sebagai konstanta lokal. ponytail: ganti dengan import config saat
//!   runtimeConfig terport.

use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

// `MEMORY_CONFIG.sessionTtlMs` (`config/runtimeConfig.js:28`) — lihat header.
const SESSION_TTL_MS: u128 = 2 * 60 * 60 * 1000;
const MAX_SESSION_STARTS: usize = 5000;

#[derive(Debug, Clone)]
struct SessionStartEntry {
    session_start: Value,
    model_id: Option<String>,
    system_prompt: String,
    last_used: u128,
}

fn session_start_store() -> &'static Mutex<Vec<(String, SessionStartEntry)>> {
    static STORE: OnceLock<Mutex<Vec<(String, SessionStartEntry)>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(Vec::new()))
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn clone(value: &Value) -> Value {
    value.clone()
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

fn session_key(connection_id: Option<&str>, conversation_id: Option<&str>) -> String {
    format!(
        "{}:{}",
        connection_id.unwrap_or(""),
        conversation_id.unwrap_or("")
    )
}

/// `ensureUserMessageModelId(message, modelId)` lokal asal — mutasi in-place.
fn ensure_user_message_model_id(message: &mut Value, model_id: Option<&str>) {
    let Some(model_id) = model_id.filter(|m| !m.is_empty()) else { return };
    let Some(user) = message.get_mut("userInputMessage") else { return };
    let has_model = user.get("modelId").is_some_and(js_truthy);
    if !has_model {
        if let Value::Object(map) = user {
            map.insert("modelId".to_string(), Value::String(model_id.to_string()));
        }
    }
}

fn ensure_history_model_ids(history: &mut [Value], model_id: Option<&str>) {
    for item in history.iter_mut() {
        ensure_user_message_model_id(item, model_id);
    }
}

fn prefix_user_message(message: &Value, content_prefix: &str, model_id: Option<&str>) -> Value {
    let mut out = clone(message);
    if out.is_null() {
        out = json!({ "userInputMessage": { "content": "" } });
    }
    let has_user = out.get("userInputMessage").is_some_and(js_truthy);
    if !has_user {
        if let Value::Object(map) = &mut out {
            map.insert("userInputMessage".to_string(), json!({ "content": "" }));
        }
    }
    ensure_user_message_model_id(&mut out, model_id);
    if !content_prefix.is_empty() {
        let content = out
            .get("userInputMessage")
            .and_then(|u| u.get("content"))
            .and_then(|c| c.as_str())
            .unwrap_or("")
            .to_string();
        let next = if !content.is_empty() {
            format!("{content_prefix}\n\n{content}")
        } else {
            content_prefix.to_string()
        };
        if let Some(user) = out.get_mut("userInputMessage").and_then(|u| u.as_object_mut()) {
            user.insert("content".to_string(), Value::String(next));
        }
    }
    out
}

fn find_first_user_index(history: &[Value]) -> Option<usize> {
    history.iter().position(|item| {
        item.get("userInputMessage").is_some_and(js_truthy)
    })
}

fn has_tool_results(message: Option<&Value>) -> bool {
    message
        .and_then(|m| m.get("userInputMessage"))
        .and_then(|u| u.get("userInputMessageContext"))
        .and_then(|c| c.get("toolResults"))
        .and_then(|r| r.as_array())
        .is_some_and(|r| !r.is_empty())
}

fn can_replace_session_start(history: &[Value], first_user_index: Option<usize>) -> bool {
    first_user_index == Some(0) && !has_tool_results(history.first())
}

fn prune_expired(store: &mut Vec<(String, SessionStartEntry)>, now: u128) {
    store.retain(|(_, entry)| now.saturating_sub(entry.last_used) <= SESSION_TTL_MS);
}

/// Parameter `applyKiroSessionReplay({...})` asal.
#[derive(Debug, Clone, Default)]
pub struct ApplyKiroSessionReplayParams {
    pub conversation_id: Option<String>,
    pub connection_id: Option<String>,
    pub model_id: Option<String>,
    pub system_prompt: String,
    pub content_prefix: String,
    pub current_content_prefix: String,
    pub history: Vec<Value>,
    pub current_message: Option<Value>,
}

/// Hasil `applyKiroSessionReplay` asal: `{ history, currentMessage, replayed }`.
#[derive(Debug, Clone)]
pub struct ApplyKiroSessionReplayResult {
    pub history: Vec<Value>,
    pub current_message: Value,
    pub replayed: bool,
}

/// `applyKiroSessionReplay({...})` — Preserve Kiro cacheability by freezing the
/// first user message (`msg0`) for a session and replaying it exactly on later
/// turns.
pub fn apply_kiro_session_replay(
    params: &ApplyKiroSessionReplayParams,
) -> ApplyKiroSessionReplayResult {
    let key = session_key(
        params.connection_id.as_deref(),
        params.conversation_id.as_deref(),
    );
    let now = now_ms();

    let mut store = session_start_store().lock().unwrap_or_else(|e| e.into_inner());
    prune_expired(&mut store, now);

    let existing: Option<SessionStartEntry> = if params
        .conversation_id
        .as_deref()
        .is_some_and(|s| !s.is_empty())
    {
        store.iter().find(|(k, _)| *k == key).map(|(_, e)| e.clone())
    } else {
        None
    };

    let mut base_history: Vec<Value> = params.history.clone();
    let base_current = params
        .current_message
        .clone()
        .unwrap_or_else(|| json!({ "userInputMessage": { "content": "" } }));

    if let Some(mut existing) = existing {
        let matches = existing.model_id.as_deref() == params.model_id.as_deref()
            && existing.system_prompt == params.system_prompt;
        if matches {
            existing.last_used = now;
            // Tulis balik lastUsed (JS memutasi object yang sama).
            if let Some((_, entry)) = store.iter_mut().find(|(k, _)| *k == key) {
                entry.last_used = now;
            }
            let first_user_index = find_first_user_index(&base_history);
            let mut session_start = clone(&existing.session_start);
            ensure_user_message_model_id(&mut session_start, params.model_id.as_deref());
            if can_replace_session_start(&base_history, first_user_index) {
                let idx = first_user_index.expect("canReplace implies Some(0)");
                base_history[idx] = session_start;
            } else {
                base_history.insert(0, session_start);
                if base_history.len() == 1 {
                    base_history.push(json!({ "assistantResponseMessage": { "content": "..." } }));
                }
            }
            ensure_history_model_ids(&mut base_history, params.model_id.as_deref());
            let current_message = prefix_user_message(
                &base_current,
                &params.current_content_prefix,
                params.model_id.as_deref(),
            );
            return ApplyKiroSessionReplayResult {
                history: base_history,
                current_message,
                replayed: true,
            };
        }
    }

    let first_user_index = find_first_user_index(&base_history);
    let session_start: Value;
    let next_current: Value;
    if can_replace_session_start(&base_history, first_user_index) {
        let idx = first_user_index.expect("canReplace implies Some(0)");
        session_start = prefix_user_message(
            &base_history[idx],
            &params.content_prefix,
            params.model_id.as_deref(),
        );
        base_history[idx] = clone(&session_start);
        next_current = prefix_user_message(
            &base_current,
            &params.current_content_prefix,
            params.model_id.as_deref(),
        );
    } else if first_user_index.is_some() {
        let empty_user = json!({
            "userInputMessage": {
                "content": "",
                "modelId": params.model_id.clone().map(Value::String).unwrap_or(Value::Null),
            }
        });
        session_start = prefix_user_message(
            &empty_user,
            &params.content_prefix,
            params.model_id.as_deref(),
        );
        base_history.insert(0, clone(&session_start));
        next_current = prefix_user_message(
            &base_current,
            &params.current_content_prefix,
            params.model_id.as_deref(),
        );
    } else {
        session_start = prefix_user_message(
            &base_current,
            &params.content_prefix,
            params.model_id.as_deref(),
        );
        next_current = clone(&session_start);
    }

    if params.conversation_id.as_deref().is_some_and(|s| !s.is_empty()) {
        // rememberSessionStart: evict tertua bila store penuh (tanpa syarat,
        // persis asal), lalu set (Map.set pada key yang ada mempertahankan
        // posisi insert asal kecuali key itu yang ter-evict).
        if store.len() >= MAX_SESSION_STARTS {
            store.remove(0);
        }
        if let Some((_, entry)) = store.iter_mut().find(|(k, _)| *k == key) {
            *entry = SessionStartEntry {
                session_start: clone(&session_start),
                model_id: params.model_id.clone(),
                system_prompt: params.system_prompt.clone(),
                last_used: now,
            };
        } else {
            store.push((
                key,
                SessionStartEntry {
                    session_start: clone(&session_start),
                    model_id: params.model_id.clone(),
                    system_prompt: params.system_prompt.clone(),
                    last_used: now,
                },
            ));
        }
    }

    ensure_history_model_ids(&mut base_history, params.model_id.as_deref());
    ApplyKiroSessionReplayResult {
        history: base_history,
        current_message: next_current,
        replayed: false,
    }
}

/// `clearKiroSessionReplayStore()`.
pub fn clear_kiro_session_replay_store() {
    session_start_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}
