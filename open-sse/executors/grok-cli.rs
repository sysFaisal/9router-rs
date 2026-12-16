//! Port dari 9router `open-sse/executors/grok-cli.js` (552 baris).
//!
//! `GrokCliExecutor extends BaseExecutor` dengan `super("grok-cli",
//! PROVIDERS["grok-cli"])`; `buildUrl`, `refreshCredentials`,
//! `needsRefresh`, `buildHeaders`, `parseError`, `transformRequest`,
//! dan `execute` (lazy agent id) di-override persis asal. Pola
//! mengikuti executor yang sudah terport (`gemini-cli.rs`, `azure.rs`,
//! `default.rs`, `base.rs`).
//!
//! Dependensi:
//! - `normalizeResponsesInput` ->
//!   `crate::open_sse_translator::formats::responses_api::normalize_responses_input`.
//! - `resolveSessionId` -> `crate::open_sse_utils_session_manager::resolve_session_id`.
//! - `getConsistentMachineId` (open-sse/shared/machineId.js) ->
//!   `crate::stub_shared_utils_machineId::get_consistent_machine_id`
//!   (crate root, pola `src/proxy.rs`); versi sinkron, nilai efektif sama
//!   (hex 16 char pertama sha256(raw+salt)).
//! - `GROK_CLI_*`/`supportsGrokCliReasoningEffort` ->
//!   `super::grok_cli_config` (deklarasi lokal tree-root executors).
//! - `getModelUpstreamId` -> `super::provider_models::get_model_upstream_id`
//!   (slice terbatas providerModels, deklarasi lokal tree-root).
//! - `MEMORY_CONFIG.sessionTtlMs` -> `super::runtime_config_grokcli::MEMORY_CONFIG`
//!   (deklarasi lokal tree-root karena `runtime_config` di `opencode.rs`
//!   adalah modul file-local; konstanta asal 2 jam).
//! - `refreshProviderCredentials`/`shouldRefreshCredentials`
//!   (services/oauthCredentialManager.js) terport:
//!   `refreshTokenByProvider` nyata + merge manager (lihat
//!   `refresh_credentials`/`needs_refresh` di bawah).
//!
//! Perbedaan yang dipaksa bahasa:
//! - State JS per-instance (`_currentSessionId`, `_currentReqId`,
//!   `_currentTurnIdx`, `_agentId`, `_currentModel`) disimpan di
//!   `Arc<Mutex<..>>` ([`GrokCliState`]) karena closure `execute_with`
//!   menuntut `Clone + Send`.
//! - `requestKey` JS adalah object `body` itu sendiri (WeakMap per
//!   identitas object). Di Rust body diteruskan sebagai `&JsonValue`;
//!   kuncinya memakai alamat pointer body, sehingga retry atas body yang
//!   sama dalam satu `execute_with` memakai turn yang sama persis asal.
//!   ponytail: alamat bisa dipakai ulang setelah body lama bebas — sama
//!   seperti WeakMap JS yang entri-nya mati bersama object, tabrakan
//!   hanya mungkin bila alamat teralokasi ulang dengan turn tersimpan;
//!   upgrade path: teruskan request id eksplisit dari chatCore bila ada.
//! - `sessionTurnStore`/`requestTurnStore` JS (`Map`/`WeakMap` berurutan
//!   sisip) menjadi `Vec` berurutan insert ([`session_turn_store`]/
//!   [`request_turn_store`]): evict-tertua = elemen pertama, persis
//!   iterasi `Map.keys()` asal.
//! - Regex JS (`SERVER_ID_PATTERN`, `GROK_CLI_NATIVE_ITEM_ID`) diterjemahkan
//!   manual tanpa crate regex (bukan dependensi baru).
//!
//! Nama fungsi mengikuti mapping JS: `countGrokCliUserTurns ->
//! count_grok_cli_user_turns`, `resolveGrokCliTurnIdx ->
//! resolve_grok_cli_turn_idx`, `_resetGrokCliTurnStore ->
//! _reset_grok_cli_turn_store`, `_getGrokCliTurnStoreSize ->
//! _get_grok_cli_turn_store_size`, `normalizeGrokCliEffort ->
//! normalize_grok_cli_effort`, `resolveGrokCliSessionId ->
//! resolve_grok_cli_session_id`, `normalizeGrokCliInput ->
//! normalize_grok_cli_input` (mutasikan `&mut JsonValue` mengikuti
//! mutasi object asal), `buildUrl -> build_url`, `buildHeaders ->
//! build_headers`, `transformRequest -> transform_request`,
//! `parseError -> parse_error`, `refreshCredentials -> refresh_credentials`,
//! `needsRefresh -> needs_refresh`.

#![allow(dead_code)]

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value as JsonValue};

use super::base::{credential_str, BaseExecutor, ExecuteArgs, Headers};
use super::grok_cli_config::{GROK_CLI_CLIENT_IDENTIFIER, GROK_CLI_VERSION};
pub use super::grok_cli_config::supports_grok_cli_reasoning_effort;
use super::provider_models::get_model_upstream_id;
use crate::open_sse_utils_session_manager::{resolve_session_id, ResolveSessionIdentityOptions};

// Re-export nama JS persis asal (`export { supportsGrokCliReasoningEffort }
// from "../config/grokCli.js"`): tersedia sebagai
// `crate::open_sse_executors::grok_cli::supports_grok_cli_reasoning_effort`.

/// `EFFORT_LEVELS` (grok-cli.js).
pub const EFFORT_LEVELS: &[&str] = &["low", "medium", "high", "xhigh"];
/// `GROK_CLI_TURN_STORE_MAX` (grok-cli.js).
pub const GROK_CLI_TURN_STORE_MAX: usize = 5000;

/// `HOSTED_TOOL_TYPES` (grok-cli.js): tool yang dieksekusi server-side.
const HOSTED_TOOL_TYPES: &[&str] = &[
    "web_search",
    "x_search",
    "web_search_preview",
    "file_search",
    "image_generation",
    "code_interpreter",
    "mcp",
    "local_shell",
];

/// `RESPONSES_API_ALLOWLIST` (grok-cli.js): field yang diterima
/// cli-chat-proxy Responses API.
const RESPONSES_API_ALLOWLIST: &[&str] = &[
    "model",
    "input",
    "instructions",
    "tools",
    "tool_choice",
    "stream",
    "store",
    "reasoning",
    "include",
    "temperature",
    "top_p",
    "max_output_tokens",
    "parallel_tool_calls",
    "text",
    "metadata",
    "prompt_cache_key",
];

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn random_uuid() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// JS truthiness untuk nilai JSON: null/undefined/false/0/"" falsy;
/// array/object selalu truthy.
fn js_truthy(value: Option<&JsonValue>) -> bool {
    match value {
        None | Some(JsonValue::Null) | Some(JsonValue::Bool(false)) => false,
        Some(JsonValue::Bool(true)) => true,
        Some(JsonValue::Number(n)) => n.as_f64().map(|f| f != 0.0 && !f.is_nan()).unwrap_or(true),
        Some(JsonValue::String(s)) => !s.is_empty(),
        Some(JsonValue::Array(_)) | Some(JsonValue::Object(_)) => true,
    }
}

/// `item && typeof item === "object" && !Array.isArray(item)` (grok-cli.js).
fn is_record(value: &JsonValue) -> bool {
    value.is_object()
}

/// Baca string credential/psd non-kosong (truthy JS untuk string).
fn psd_str<'a>(credentials: &'a JsonValue, key: &str) -> Option<&'a str> {
    credentials
        .get("providerSpecificData")
        .and_then(|d| d.get(key))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
}

// --- turn store (sessionTurnStore / requestTurnStore asal) ---

#[derive(Debug, Clone)]
struct TurnEntry {
    turn: u64,
    last_used: u128,
}

fn session_turn_store() -> &'static Mutex<Vec<(String, TurnEntry)>> {
    static STORE: OnceLock<Mutex<Vec<(String, TurnEntry)>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(Vec::new()))
}

fn request_turn_store() -> &'static Mutex<Vec<(String, u64)>> {
    static STORE: OnceLock<Mutex<Vec<(String, u64)>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(Vec::new()))
}

/// `countGrokCliUserTurns(input)` — jumlah item user (role `user`, type
/// kosong/`message`) dalam array input; minimal 1. Non-array -> 1.
pub fn count_grok_cli_user_turns(input: Option<&JsonValue>) -> u64 {
    let Some(JsonValue::Array(items)) = input else {
        return 1;
    };
    let mut n: u64 = 0;
    for item in items {
        if !is_record(item) {
            continue;
        }
        let item_type = item.get("type").and_then(JsonValue::as_str).unwrap_or("");
        // Responses message items (type omitted or "message") with role user
        if item.get("role").and_then(JsonValue::as_str) == Some("user")
            && (item_type.is_empty() || item_type == "message")
        {
            n += 1;
        }
    }
    n.max(1)
}

/// `resolveGrokCliTurnIdx(sessionId, input, requestKey = null)` — indeks
/// turn monoton per session: jumlah user-turn dari payload, tidak pernah
/// mundur dari nilai terakhir session ini dalam proses; request baru
/// (requestKey baru) menaikkan turn, retry (requestKey sama) memakai
/// nilai tersimpan. `request_key` None mewakili `null` asal.
pub fn resolve_grok_cli_turn_idx(
    session_id: Option<&str>,
    input: Option<&JsonValue>,
    request_key: Option<&str>,
) -> u64 {
    let from_input = count_grok_cli_user_turns(input);
    let Some(session_id) = session_id.filter(|s| !s.is_empty()) else {
        return from_input;
    };

    if let Some(key) = request_key {
        let store = request_turn_store().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, turn)) = store.iter().find(|(k, _)| k == key) {
            return *turn;
        }
    }

    let now = now_ms();
    let ttl_ms = super::runtime_config_grokcli::MEMORY_CONFIG.session_ttl_ms as u128;
    let mut store = session_turn_store().lock().unwrap_or_else(|e| e.into_inner());
    let existing_pos = store.iter().position(|(k, _)| k == session_id);
    let prev = match existing_pos {
        Some(pos) if now.saturating_sub(store[pos].1.last_used) <= ttl_ms => store[pos].1.turn,
        _ => 0,
    };
    if let Some(pos) = existing_pos {
        store.remove(pos);
    }

    // A new delta-style request advances the turn; retries reuse requestKey.
    let turn = if prev > 0 {
        let advanced = if request_key.is_some() { prev + 1 } else { prev };
        from_input.max(advanced)
    } else {
        from_input
    };
    while store.len() >= GROK_CLI_TURN_STORE_MAX {
        store.remove(0);
    }
    store.push((
        session_id.to_string(),
        TurnEntry { turn, last_used: now },
    ));
    drop(store);

    if let Some(key) = request_key {
        let mut requests = request_turn_store().lock().unwrap_or_else(|e| e.into_inner());
        requests.push((key.to_string(), turn));
    }
    turn
}

/// `_resetGrokCliTurnStore()` — test helper: kosongkan counter in-memory.
pub fn _reset_grok_cli_turn_store() {
    session_turn_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    request_turn_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}

/// `_getGrokCliTurnStoreSize()` — jumlah session di turn store.
pub fn _get_grok_cli_turn_store_size() -> usize {
    session_turn_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .len()
}

/// `normalizeGrokCliEffort(value)` — trim+lowercase; `max` -> `xhigh`;
/// level valid apa adanya; selain itu (termasuk non-string/kosong) -> `high`.
pub fn normalize_grok_cli_effort(value: Option<&str>) -> &'static str {
    let effort = value.map(|v| v.trim().to_lowercase()).unwrap_or_default();
    if effort == "max" {
        return "xhigh";
    }
    for level in EFFORT_LEVELS {
        if effort == *level {
            return level;
        }
    }
    "high"
}

/// `resolveGrokCliSessionId(credentials, body)` — ponytail asal: clients
/// without stable thread metadata share one connection session; split
/// further when their wire format exposes a durable conversation id.
pub fn resolve_grok_cli_session_id(credentials: &JsonValue, body: &JsonValue) -> String {
    let explicit_body = json!({
        "prompt_cache_key": body.get("prompt_cache_key").cloned().unwrap_or(JsonValue::Null),
        "session_id": body.get("session_id").cloned().unwrap_or(JsonValue::Null),
        "conversation_id": body.get("conversation_id").cloned().unwrap_or(JsonValue::Null),
        "metadata": body.get("metadata").cloned().unwrap_or(JsonValue::Null),
    });
    let connection_id = credential_str(credentials, "connectionId")
        .or_else(|| credential_str(credentials, "id"))
        .map(str::to_string);
    resolve_session_id(&ResolveSessionIdentityOptions {
        headers: credentials.get("rawHeaders").cloned(),
        body: Some(explicit_body),
        connection_id,
        workspace_id: psd_str(credentials, "workspaceId").map(str::to_string),
        scope: "grok-cli".to_string(),
    })
}

/// `stringifyGrokCliToolOutput(output)` — string apa adanya; undefined
/// -> ""; lainnya `JSON.stringify`.
fn stringify_grok_cli_tool_output(output: Option<&JsonValue>) -> String {
    match output {
        None => String::new(),
        Some(JsonValue::String(s)) => s.clone(),
        Some(other) => serde_json::to_string(other).unwrap_or_default(),
    }
}

/// `isNativeGrokCliItemId(id)` — pola
/// `/^(?:rs|msg|fc)_[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i`
/// diterjemahkan manual (total 36 char uuid setelah prefix).
fn is_native_grok_cli_item_id(id: Option<&str>) -> bool {
    let Some(id) = id else { return false };
    let lower = id.to_lowercase();
    let rest = ["rs_", "msg_", "fc_"]
        .iter()
        .find_map(|prefix| lower.strip_prefix(prefix));
    let Some(rest) = rest else { return false };
    let parts: Vec<&str> = rest.split('-').collect();
    let lens = [8usize, 4, 4, 4, 12];
    parts.len() == 5
        && parts.iter().zip(lens.iter()).all(|(part, len)| {
            part.len() == *len
                && part.bytes().all(|b| b.is_ascii_hexdigit())
        })
}

/// `SERVER_ID_PATTERN.test(s)` — `/^(rs|fc|resp|msg)_/` case-sensitive.
fn is_server_generated_id(s: &str) -> bool {
    ["rs_", "fc_", "resp_", "msg_"].iter().any(|p| s.starts_with(p))
}

/// `normalizeGrokCliInputItem(item)` — `None` mewakili return `null` asal
/// (item dibuang). Field `internal_chat_message_metadata_passthrough`
/// selalu dibuang; urutan key objek hasil mengikuti literal asal.
fn normalize_grok_cli_input_item(item: &JsonValue) -> Option<JsonValue> {
    if !is_record(item) {
        // Asal mengembalikan apa adanya (termasuk falsy yang lalu dibuang
        // filter(Boolean) pemanggil).
        return Some(item.clone());
    }
    let item_type = item.get("type").and_then(JsonValue::as_str).unwrap_or("");
    let mut clean = Map::new();
    for (k, v) in item.as_object().unwrap() {
        if k != "internal_chat_message_metadata_passthrough" {
            clean.insert(k.clone(), v.clone());
        }
    }

    if item_type == "reasoning" {
        let id_ok = is_native_grok_cli_item_id(item.get("id").and_then(JsonValue::as_str));
        let encrypted_ok = item
            .get("encrypted_content")
            .map(|v| v.is_string())
            .unwrap_or(false);
        if !id_ok || !encrypted_ok {
            return None;
        }
        return Some(JsonValue::Object(clean));
    }

    if item_type == "custom_tool_call" {
        let call_id = call_id_of(item);
        let name = item
            .get("name")
            .and_then(JsonValue::as_str)
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let call_id = call_id?;
        if name.is_empty() {
            return None;
        }
        let input_value = item
            .get("input")
            .filter(|v| !v.is_null())
            .or_else(|| item.get("arguments"));
        let arguments = serde_json::to_string(&json!({
            "input": stringify_grok_cli_tool_output(input_value)
        }))
        .unwrap_or_default();
        let mut out = Map::new();
        out.insert("type".to_string(), json!("function_call"));
        out.insert("call_id".to_string(), call_id);
        out.insert("name".to_string(), json!(name));
        out.insert("arguments".to_string(), json!(arguments));
        return Some(JsonValue::Object(out));
    }

    if item_type == "custom_tool_call_output" || item_type == "function_call_output" {
        let call_id = call_id_of(item)?;
        let mut out = Map::new();
        out.insert("type".to_string(), json!("function_call_output"));
        out.insert("call_id".to_string(), call_id);
        out.insert(
            "output".to_string(),
            json!(stringify_grok_cli_tool_output(item.get("output"))),
        );
        return Some(JsonValue::Object(out));
    }

    if item_type == "function_call" {
        let call_id = call_id_of(item);
        let name = item
            .get("name")
            .and_then(JsonValue::as_str)
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let call_id = call_id?;
        if name.is_empty() {
            return None;
        }
        let arguments = match item.get("arguments") {
            Some(JsonValue::String(s)) => s.clone(),
            other => serde_json::to_string(
                other.filter(|v| !v.is_null()).unwrap_or(&JsonValue::Object(Map::new())),
            )
            .unwrap_or_else(|_| "{}".to_string()),
        };
        let mut out = Map::new();
        out.insert("type".to_string(), json!("function_call"));
        if is_native_grok_cli_item_id(item.get("id").and_then(JsonValue::as_str)) {
            out.insert("id".to_string(), item.get("id").cloned().unwrap_or(JsonValue::Null));
        }
        out.insert("call_id".to_string(), call_id);
        out.insert("name".to_string(), json!(name));
        out.insert("arguments".to_string(), json!(arguments));
        if let Some(status) = item.get("status").and_then(JsonValue::as_str) {
            out.insert("status".to_string(), json!(status));
        }
        return Some(JsonValue::Object(out));
    }

    Some(JsonValue::Object(clean))
}

/// `item.call_id || item.id` (truthy JS) sebagai nilai JSON.
fn call_id_of(item: &JsonValue) -> Option<JsonValue> {
    let call_id = item.get("call_id").filter(|v| js_truthy(Some(v)));
    let id = item.get("id").filter(|v| js_truthy(Some(v)));
    call_id.or(id).cloned()
}

/// `normalizeGrokCliInput(body)` — mutasi `body.input` persis asal:
/// normalisasi tiap item, buang hasil falsy, lalu buang
/// `function_call_output` yatim (call_id tanpa function_call pasangannya).
/// Body tanpa array `input` tidak disentuh.
pub fn normalize_grok_cli_input(body: &mut JsonValue) {
    let Some(input) = body.get("input").and_then(JsonValue::as_array) else {
        return;
    };
    let normalized: Vec<JsonValue> = input
        .iter()
        .filter_map(normalize_grok_cli_input_item)
        .filter(|item| js_truthy(Some(item)))
        .collect();
    let mut call_ids: HashSet<String> = HashSet::new();
    for item in &normalized {
        if item.get("type").and_then(JsonValue::as_str) == Some("function_call") {
            if let Some(call_id) = item.get("call_id").filter(|v| js_truthy(Some(v))) {
                call_ids.insert(call_id.to_string());
            }
        }
    }
    let kept: Vec<JsonValue> = normalized
        .into_iter()
        .filter(|item| {
            if item.get("type").and_then(JsonValue::as_str) != Some("function_call_output") {
                return true;
            }
            match item.get("call_id") {
                Some(call_id) => call_ids.contains(&call_id.to_string()),
                None => false,
            }
        })
        .collect();
    if let Some(obj) = body.as_object_mut() {
        obj.insert("input".to_string(), JsonValue::Array(kept));
    }
}

/// `stripStoredItemReferences(body)` — buang referensi item tersimpan
/// server (`store=false` tidak bisa menyelesaikan): item string ber-id
/// server, item `item_reference`, dan hapus field `id` server-generated
/// yang bukan native id pada object lain.
fn strip_stored_item_references(body: &mut JsonValue) {
    let Some(input) = body.get_mut("input").and_then(JsonValue::as_array_mut) else {
        return;
    };
    let mut kept: Vec<JsonValue> = Vec::with_capacity(input.len());
    for mut item in input.drain(..) {
        let drop_item = match &item {
            JsonValue::String(s) => is_server_generated_id(s),
            JsonValue::Object(_) => {
                if item.get("type").and_then(JsonValue::as_str) == Some("item_reference") {
                    true
                } else {
                    if let Some(id) = item.get("id").and_then(JsonValue::as_str).map(str::to_string) {
                        if is_server_generated_id(&id) && !is_native_grok_cli_item_id(Some(&id)) {
                            if let Some(obj) = item.as_object_mut() {
                                obj.remove("id");
                            }
                        }
                    }
                    false
                }
            }
            _ => false,
        };
        if !drop_item {
            kept.push(item);
        }
    }
    *input = kept;
}

/// `GROK_CLI_FREEFORM_TOOL_PARAMETERS` (grok-cli.js) untuk tool `custom`.
fn freeform_tool_parameters() -> JsonValue {
    json!({
        "type": "object",
        "properties": { "input": { "type": "string" } },
        "required": ["input"]
    })
}

/// `normalizeGrokCliTools(body)` — flatten bentuk Chat Completions tool
/// menjadi format flat Responses; hosted tools (web_search/x_search/...)
/// passthrough apa adanya. Tool kosong/invalid dibuang beserta
/// `tool_choice` yang menunjuk nama tak valid.
fn normalize_grok_cli_tools(body: &mut JsonValue) {
    let tools_is_empty = match body.get("tools") {
        Some(JsonValue::Array(arr)) => arr.is_empty(),
        _ => true,
    };
    if tools_is_empty {
        if let Some(obj) = body.as_object_mut() {
            obj.remove("tools");
            obj.remove("tool_choice");
        }
        return;
    }

    let mut valid_names: HashSet<String> = HashSet::new();
    let mut hosted_types: HashSet<String> = HashSet::new();
    let tools = body.get("tools").and_then(JsonValue::as_array).unwrap().clone();
    let mut kept_tools: Vec<JsonValue> = Vec::new();

    for tool in &tools {
        if !is_record(tool) {
            continue;
        }
        let tool_type = tool.get("type").and_then(JsonValue::as_str).unwrap_or("");

        if tool_type != "function" {
            if HOSTED_TOOL_TYPES.contains(&tool_type) {
                hosted_types.insert(tool_type.to_string());
                kept_tools.push(tool.clone());
                continue;
            }
            // Nested function shape without type / bare function: fall through.
            let has_function = js_truthy(tool.get("function"));
            let has_name_string = tool.get("name").map(|v| v.is_string()).unwrap_or(false);
            if !(tool_type.is_empty() && has_function) && !(tool_type.is_empty() || has_name_string) {
                continue;
            }
        }

        let is_function = tool_type == "function"
            || tool_type.is_empty()
            || js_truthy(tool.get("function"))
            || tool.get("name").map(|v| v.is_string()).unwrap_or(false);
        if !is_function || HOSTED_TOOL_TYPES.contains(&tool_type) {
            if HOSTED_TOOL_TYPES.contains(&tool_type) {
                kept_tools.push(tool.clone());
            }
            continue;
        }

        let function_obj = tool
            .get("function")
            .filter(|f| is_record(f))
            .cloned()
            .unwrap_or(JsonValue::Null);
        let raw_name = tool
            .get("name")
            .and_then(JsonValue::as_str)
            .map(str::to_string)
            .or_else(|| {
                function_obj
                    .get("name")
                    .and_then(JsonValue::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default();
        let name = raw_name.trim();
        if name.is_empty() {
            continue;
        }

        let description = tool
            .get("description")
            .and_then(JsonValue::as_str)
            .map(str::to_string)
            .or_else(|| function_obj.get("description").and_then(JsonValue::as_str).map(str::to_string))
            .unwrap_or_default();
        let parameters = if tool_type == "custom" {
            freeform_tool_parameters()
        } else if tool.get("parameters").map(is_record).unwrap_or(false) {
            tool.get("parameters").cloned().unwrap()
        } else if function_obj.get("parameters").map(is_record).unwrap_or(false) {
            function_obj.get("parameters").cloned().unwrap()
        } else {
            json!({ "type": "object", "properties": {} })
        };

        // JS opsional: object lama dihapus total lalu field baru diset
        // berurutan (type, name<=128, description?, parameters).
        let sliced_name: String = name.chars().take(128).collect();
        let mut rebuilt = Map::new();
        rebuilt.insert("type".to_string(), json!("function"));
        rebuilt.insert("name".to_string(), json!(sliced_name));
        if !description.is_empty() {
            rebuilt.insert("description".to_string(), json!(description));
        }
        rebuilt.insert("parameters".to_string(), parameters);
        valid_names.insert(sliced_name);
        kept_tools.push(JsonValue::Object(rebuilt));
    }

    let Some(obj) = body.as_object_mut() else { return };
    if kept_tools.is_empty() {
        obj.remove("tools");
        obj.remove("tool_choice");
        return;
    }
    obj.insert("tools".to_string(), JsonValue::Array(kept_tools));

    let choice_is_object = obj
        .get("tool_choice")
        .map(is_record)
        .unwrap_or(false);
    if choice_is_object {
        let choice_type = obj
            .get("tool_choice")
            .and_then(|c| c.get("type"))
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        if choice_type == "function" || choice_type == "custom" {
            let raw_name = obj
                .get("tool_choice")
                .and_then(|c| c.get("name").filter(|v| !v.is_null()))
                .or_else(|| {
                    obj.get("tool_choice")
                        .and_then(|c| c.get("function"))
                        .and_then(|f| f.get("name"))
                })
                .cloned();
            let name: String = raw_name
                .and_then(|v| v.as_str().map(|s| s.trim().chars().take(128).collect()))
                .unwrap_or_default();
            if name.is_empty() || !valid_names.contains(&name) {
                obj.remove("tool_choice");
            } else {
                obj.insert(
                    "tool_choice".to_string(),
                    json!({ "type": "function", "name": name }),
                );
            }
        } else if !hosted_types.contains(&choice_type) {
            obj.remove("tool_choice");
        }
    }
}

/// `resolveEffortFromModel(modelId)` — suffix `-{level}` di akhir model id.
fn resolve_effort_from_model(model_id: Option<&str>) -> Option<&'static str> {
    let model_id = model_id?;
    for level in EFFORT_LEVELS {
        if model_id.ends_with(&format!("-{level}")) {
            return Some(level);
        }
    }
    None
}

/// State per-instance JS (`_currentSessionId` dst) — lihat doc modul.
#[derive(Clone, Default)]
struct GrokCliState {
    current_session_id: Option<String>,
    current_req_id: Option<String>,
    current_turn_idx: u64,
    agent_id: Option<String>,
    current_model: Option<String>,
}

/// `GrokCliExecutor` (grok-cli.js) — `BaseExecutor("grok-cli")` langsung
/// (bukan DefaultExecutor).
#[derive(Clone)]
pub struct GrokCliExecutor {
    pub base: BaseExecutor,
    state: Arc<Mutex<GrokCliState>>,
}

impl GrokCliExecutor {
    /// `constructor()`: `super("grok-cli", PROVIDERS["grok-cli"])` +
    /// field `_currentSessionId=null`, `_currentReqId=null`,
    /// `_currentTurnIdx=1`, `_agentId=null`.
    pub fn new() -> Self {
        let config = crate::registry::by_id("grok-cli")
            .and_then(|d| d.transport())
            .map(super::default_executor::registry_value_to_json);
        GrokCliExecutor {
            base: BaseExecutor::new("grok-cli", config),
            state: Arc::new(Mutex::new(GrokCliState {
                current_turn_idx: 1,
                ..GrokCliState::default()
            })),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, GrokCliState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `buildUrl()` — `return this.config.baseUrl`.
    pub fn build_url(
        &self,
        _model: &str,
        _stream: bool,
        _url_index: usize,
        _credentials: &JsonValue,
    ) -> Result<String, String> {
        self.base
            .cfg_str("baseUrl")
            .map(str::to_string)
            .ok_or_else(|| "provider grok-cli has no baseUrl in registry".to_string())
    }

    /// `refreshCredentials(credentials, log, proxyOptions)` asal:
    /// tanpa refreshToken -> null; selain itu delegasi
    /// `refreshTokenByProvider("grok-cli", credentials)` (xAI device-code
    /// token) lalu gabung hasil manager.
    pub async fn refresh_credentials(&self, credentials: &JsonValue) -> Option<JsonValue> {
        credentials
            .get("refreshToken")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())?;
        let refreshed = crate::sse_services::token_refresh::refresh_token_by_provider(
            "grok-cli",
            credentials,
        )
        .await?;
        crate::open_sse_services_oauth_credential_manager::merge_refreshed_credentials(
            "grok-cli",
            Some(credentials),
            Some(&refreshed),
            None,
        )
    }

    /// `needsRefresh(credentials)` asal:
    /// `shouldRefreshCredentials("grok-cli", credentials)`.
    pub fn needs_refresh(&self, credentials: &JsonValue) -> bool {
        crate::open_sse_services_oauth_credential_manager::should_refresh_credentials(
            "grok-cli",
            Some(credentials),
            None,
        )
    }

    /// `buildHeaders(credentials, stream = true)` — port 1:1: header base,
    /// header statis registry yang belum ada, fingerprint klien Grok,
    /// session/req/turn/agent/model-override, identitas email/userid.
    pub fn build_headers(&self, credentials: &JsonValue, stream: bool) -> Headers {
        let mut headers = self.base.build_headers(credentials, stream);

        // Static fingerprint from registry
        if let Some(static_headers) = self.base.cfg("headers").and_then(JsonValue::as_object) {
            for (k, v) in static_headers {
                if !v.is_null() && !headers.contains(k) {
                    if let Some(s) = v.as_str() {
                        headers.set(k, s);
                    }
                }
            }
        }

        let client_identifier = self
            .base
            .cfg_str("clientIdentifier")
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| headers.get("x-grok-client-identifier").map(str::to_string))
            .unwrap_or_else(|| GROK_CLI_CLIENT_IDENTIFIER.to_string());
        headers.set("x-grok-client-identifier", &client_identifier);

        let client_version = self
            .base
            .cfg_str("clientVersion")
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| headers.get("x-grok-client-version").map(str::to_string))
            .unwrap_or_else(|| GROK_CLI_VERSION.to_string());
        headers.set("x-grok-client-version", &client_version);

        let state = self.lock_state();
        let fallback_session = credential_str(credentials, "connectionId")
            .map(str::to_string)
            .unwrap_or_else(random_uuid);
        let session_id = state
            .current_session_id
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or(fallback_session);
        let req_id = state.current_req_id.clone().unwrap_or_else(random_uuid);
        headers.set("x-grok-session-id", &session_id);
        // CLI uses the same id for conv + session on chat turns
        headers.set("x-grok-conv-id", &session_id);
        headers.set("x-grok-req-id", &req_id);
        headers.set("x-grok-turn-idx", &state.current_turn_idx.max(1).to_string());
        if let Some(agent_id) = &state.agent_id {
            headers.set("x-grok-agent-id", agent_id);
        }
        // Surface model override (CLI always sets this)
        if let Some(current_model) = &state.current_model {
            headers.set("x-grok-model-override", current_model);
        }
        drop(state);

        // Identity: mapTokens stores email top-level AND in providerSpecificData;
        // fall back either way so OAuth connections always fingerprint like the CLI.
        let email = psd_str(credentials, "email").or_else(|| credential_str(credentials, "email"));
        if let Some(email) = email {
            headers.set("x-email", email);
        }
        let user_id = psd_str(credentials, "userId")
            .or_else(|| credential_str(credentials, "userId"))
            .or_else(|| credential_str(credentials, "providerUserId"));
        if let Some(user_id) = user_id {
            headers.set("x-userid", user_id);
        }

        headers
    }

    /// `parseError(response, bodyText)`: 402 spending-limit disurfacing
    /// sebagai payment/quota (code hanya bila string), sisanya base.
    pub fn parse_error(status: u16, body_text: &str) -> JsonValue {
        if status == 402 && !body_text.is_empty() {
            if let Ok(parsed) = serde_json::from_str::<JsonValue>(body_text) {
                let code = parsed.get("code").cloned().unwrap_or(JsonValue::Null);
                let msg = parsed
                    .get("error")
                    .filter(|v| js_truthy(Some(v)))
                    .or_else(|| parsed.get("message").filter(|v| js_truthy(Some(v))));
                let message = match msg {
                    Some(JsonValue::String(s)) => s.clone(),
                    _ => body_text.to_string(),
                };
                let mut out = Map::new();
                out.insert("status".to_string(), json!(402));
                out.insert("message".to_string(), json!(message));
                if code.is_string() {
                    out.insert("code".to_string(), code);
                }
                return JsonValue::Object(out);
            }
        }
        BaseExecutor::parse_error(status, body_text)
    }

    /// `transformRequest(model, body, stream, credentials)` — port 1:1:
    /// session/req/agent dari kredensial, normalisasi Responses input,
    /// fallback input kosong, normalisasi input+referensi+tools Grok,
    /// turn idx, stream/store, resolusi model upstream (strip suffix
    /// effort + `getModelUpstreamId` gcli lalu grok-cli), reasoning
    /// effort prioritas explicit > reasoning_effort > suffix model >
    /// default, include encrypted reasoning, buang sisa Chat Completions
    /// dan kunci di luar allowlist Responses.
    pub fn transform_request(
        &self,
        model: &str,
        body: &JsonValue,
        _stream: bool,
        credentials: &JsonValue,
    ) -> JsonValue {
        let mut body = body.clone();
        if !body.is_object() {
            return body;
        }
        // requestKey JS = object body (WeakMap); di Rust alamat pointer
        // body — lihat doc modul.
        let request_key = format!("{:p}", &body);

        // Session / request ids for headers — stable per client conversation when possible
        let session_id = resolve_grok_cli_session_id(credentials, &body);
        let agent_id = psd_str(credentials, "deviceId")
            .or_else(|| psd_str(credentials, "agentId"))
            .map(str::to_string);
        {
            let mut state = self.lock_state();
            state.current_session_id = Some(session_id.clone());
            state.current_req_id = Some(random_uuid());
            state.agent_id = agent_id;
        }

        // Normalize Responses input
        let input_value = body.get("input").cloned().unwrap_or(JsonValue::Null);
        if let Some(normalized) =
            crate::open_sse_translator::formats::responses_api::normalize_responses_input(&input_value)
        {
            if let Some(obj) = body.as_object_mut() {
                obj.insert("input".to_string(), JsonValue::Array(normalized));
            }
        }

        // Chat Completions clients arrive with messages[] — translator should have
        // converted already, but guard empty input.
        let input_empty = match body.get("input") {
            None => true,
            Some(JsonValue::Null) => true,
            Some(JsonValue::Array(arr)) => arr.is_empty(),
            Some(_) => false,
        };
        if input_empty {
            let messages = body
                .get("messages")
                .and_then(JsonValue::as_array)
                .cloned()
                .unwrap_or_default();
            if !messages.is_empty() {
                // Soft fallback: map messages → input messages (string content only)
                let mapped: Vec<JsonValue> = messages
                    .iter()
                    .map(|m| {
                        let role = m
                            .get("role")
                            .and_then(JsonValue::as_str)
                            .unwrap_or("user")
                            .to_string();
                        let content = match m.get("content") {
                            Some(JsonValue::String(s)) => s.clone(),
                            Some(other) => {
                                serde_json::to_string(other).unwrap_or_default()
                            }
                            None => serde_json::to_string(&JsonValue::String(String::new()))
                                .unwrap_or_default(),
                        };
                        json!({ "type": "message", "role": role, "content": content })
                    })
                    .collect();
                if let Some(obj) = body.as_object_mut() {
                    obj.insert("input".to_string(), JsonValue::Array(mapped));
                    obj.remove("messages");
                }
            } else if let Some(obj) = body.as_object_mut() {
                obj.insert(
                    "input".to_string(),
                    json!([{ "type": "message", "role": "user", "content": "..." }]),
                );
            }
        }

        // Keep role:"system" as-is — official grok-pager HAR sends system, not developer
        // (Codex converts system→developer; Grok CLI does not).
        normalize_grok_cli_input(&mut body);
        strip_stored_item_references(&mut body);
        normalize_grok_cli_tools(&mut body);

        // Turn index after input is finalized (user-message count, monotonic per session)
        let turn_idx = resolve_grok_cli_turn_idx(
            Some(session_id.as_str()),
            body.get("input"),
            Some(request_key.as_str()),
        );
        self.lock_state().current_turn_idx = turn_idx;

        if let Some(obj) = body.as_object_mut() {
            obj.insert("stream".to_string(), JsonValue::Bool(true));
            obj.insert("store".to_string(), JsonValue::Bool(false));
        }

        // Resolve upstream model id (strip effort suffix virtual models)
        let requested_model: String = body
            .get("model")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| model.to_string());
        let model_effort = resolve_effort_from_model(Some(requested_model.as_str()));
        let mut resolved_model = requested_model.clone();
        if let Some(effort) = model_effort {
            let suffix = format!("-{effort}");
            if let Some(stripped) = resolved_model.strip_suffix(&suffix) {
                resolved_model = stripped.to_string();
            }
        }
        let upstream_gcli = get_model_upstream_id("gcli", &resolved_model, None);
        if !upstream_gcli.is_empty() {
            resolved_model = upstream_gcli;
        }
        // Also try provider id key
        if resolved_model == requested_model {
            let upstream_provider = get_model_upstream_id("grok-cli", &resolved_model, None);
            if !upstream_provider.is_empty() {
                resolved_model = upstream_provider;
            }
        }
        if let Some(obj) = body.as_object_mut() {
            obj.insert("model".to_string(), JsonValue::String(resolved_model.clone()));
        }
        self.lock_state().current_model = Some(resolved_model.clone());

        // Reasoning effort priority: explicit > reasoning_effort > model suffix > default high.
        // grok-build and Composer reject reasoningEffort but still accept summary/encrypted continuity.
        let supports_reasoning_effort = supports_grok_cli_reasoning_effort(Some(resolved_model.as_str()));
        let reasoning_is_object = body.get("reasoning").map(is_record).unwrap_or(false);
        if !reasoning_is_object {
            let mut reasoning = Map::new();
            reasoning.insert("summary".to_string(), json!("concise"));
            if supports_reasoning_effort {
                let effort_value = effort_candidate_str(
                    body.get("reasoning_effort").and_then(JsonValue::as_str),
                    model_effort,
                );
                reasoning.insert(
                    "effort".to_string(),
                    json!(normalize_grok_cli_effort(effort_value)),
                );
            }
            if let Some(obj) = body.as_object_mut() {
                obj.insert("reasoning".to_string(), JsonValue::Object(reasoning));
            }
        } else {
            // effort = body.reasoning.effort || body.reasoning_effort || modelEffort
            let nested_effort: Option<JsonValue> = body
                .get("reasoning")
                .and_then(|r| r.get("effort"))
                .cloned()
                .filter(|v| js_truthy(Some(v)));
            let top_effort: Option<JsonValue> = body
                .get("reasoning_effort")
                .cloned()
                .filter(|v| js_truthy(Some(v)));
            let effort_value = effort_candidate3_str(
                nested_effort.as_ref().and_then(JsonValue::as_str),
                top_effort.as_ref().and_then(JsonValue::as_str),
                model_effort,
            );
            if let Some(reasoning_obj) = body
                .get_mut("reasoning")
                .and_then(JsonValue::as_object_mut)
            {
                if supports_reasoning_effort {
                    reasoning_obj.insert(
                        "effort".to_string(),
                        json!(normalize_grok_cli_effort(effort_value)),
                    );
                } else {
                    reasoning_obj.remove("effort");
                }
                if !js_truthy(reasoning_obj.get("summary")) {
                    reasoning_obj.insert("summary".to_string(), json!("concise"));
                }
            }
        }
        if let Some(obj) = body.as_object_mut() {
            obj.remove("reasoning_effort");
        }

        // Encrypted reasoning for multi-turn continuity (CLI always requests this)
        let effort_is_none = body
            .get("reasoning")
            .and_then(|r| r.get("effort"))
            .and_then(JsonValue::as_str)
            == Some("none");
        if body.get("reasoning").is_some() && !effort_is_none {
            let mut include: Vec<JsonValue> = body
                .get("include")
                .and_then(JsonValue::as_array)
                .cloned()
                .unwrap_or_default();
            if !include
                .iter()
                .any(|v| v.as_str() == Some("reasoning.encrypted_content"))
            {
                include.push(json!("reasoning.encrypted_content"));
            }
            if let Some(obj) = body.as_object_mut() {
                obj.insert("include".to_string(), JsonValue::Array(include));
            }
        }

        // Drop Chat Completions leftovers that Responses rejects
        if let Some(obj) = body.as_object_mut() {
            for key in [
                "messages",
                "max_tokens",
                "max_completion_tokens",
                "n",
                "seed",
                "logprobs",
                "top_logprobs",
                "frequency_penalty",
                "presence_penalty",
                "logit_bias",
                "user",
                "stream_options",
                "prompt_cache_retention",
                "safety_identifier",
                "previous_response_id", // store=false → cannot resolve
            ] {
                obj.remove(key);
            }
            let keys: Vec<String> = obj.keys().cloned().collect();
            for key in keys {
                if !RESPONSES_API_ALLOWLIST.contains(&key.as_str()) {
                    obj.remove(&key);
                }
            }
        }

        body
    }

    /// `execute(args)` — lazy-resolve stable agent id once per process bila
    /// connection tidak punya deviceId, lalu `super.execute(args)`.
    /// ponytail asal: `transformRequest` menimpa `_agentId` dari kredensial
    /// setiap request — dipertahankan persis (lazy id hanya bertahan bila
    /// transform tidak jalan lebih dulu pada jalur ini, sama seperti JS).
    async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        let device_id = psd_str(credentials, "deviceId").map(str::to_string);
        {
            let mut state = self.lock_state();
            if state.agent_id.is_none() && device_id.is_none() {
                let mid = crate::stub_shared_utils_machineId::get_consistent_machine_id(Some(
                    "grok-cli-agent",
                ));
                // Format as UUID-ish for header aesthetics (slice JS atas
                // string 16-char hex: slice(17,20) kosong — dipertahankan).
                let chars: Vec<char> = mid.chars().collect();
                let slice = |start: usize, len: usize| -> String {
                    chars.iter().skip(start).take(len).collect()
                };
                let mut last = slice(0, 12);
                while last.chars().count() < 12 {
                    last.push('0');
                }
                state.agent_id = Some(
                    [
                        slice(0, 8),
                        slice(8, 12),
                        format!("5{}", slice(13, 16)),
                        format!("a{}", slice(17, 20)),
                        last,
                    ]
                    .join("-"),
                );
            } else if let Some(device_id) = &device_id {
                state.agent_id = Some(device_id.clone());
            }
        }

        let me = self.clone();
        let result = self
            .base
            .execute_with(
                ExecuteArgs {
                    model,
                    body,
                    stream,
                    credentials,
                    provider_overrides: None,
                    abort,
                },
                {
                    let me = me.clone();
                    move |m, s, idx, c| me.build_url(m, s, idx, c)
                },
                {
                    let me = me.clone();
                    move |c, s, _url, _m, _b| Ok(me.build_headers(c, s))
                },
                {
                    let me = me.clone();
                    move |m, b, s, c| me.transform_request(m, b, s, c)
                },
            )
            .await?;
        Ok(result.response)
    }
}

/// Kandidat effort JS `a || b` (truthy pertama) untuk string: kosong
/// diperlakukan falsy seperti JS, sama seperti `normalize_grok_cli_effort`
/// yang hanya menerima string valid.
fn effort_candidate_str<'a>(a: Option<&'a str>, b: Option<&'a str>) -> Option<&'a str> {
    match a {
        Some(s) if !s.is_empty() => Some(s),
        _ => b,
    }
}

/// Kandidat effort JS `a || b || c` (truthy pertama) untuk string.
fn effort_candidate3_str<'a>(
    a: Option<&'a str>,
    b: Option<&'a str>,
    c: Option<&'a str>,
) -> Option<&'a str> {
    match a {
        Some(s) if !s.is_empty() => Some(s),
        _ => match b {
            Some(s) if !s.is_empty() => Some(s),
            _ => c,
        },
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for GrokCliExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, true, &req.credentials, Some(req.abort.clone())).await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, false, &req.credentials, Some(req.abort.clone())).await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/grok-cli.js"
}
