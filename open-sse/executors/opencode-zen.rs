//! Port dari 9router `open-sse/executors/opencode-zen.js` (330 baris).
//!
//! `OpenCodeZenExecutor extends DefaultExecutor` dengan
//! `super("opencode-zen")`; `buildUrl`, `prepareRequestCredentials`,
//! `execute`, `buildHeaders`, dan `transformRequest` di-override persis
//! asal. Pola mengikuti executor yang sudah terport (`azure.rs`,
//! `kimi.rs`, `default.rs`).
//!
//! Dependensi:
//! - `resolveSessionId` -> `crate::open_sse_utils_session_manager::resolve_session_id`.
//! - `isMuseSparkModel`/`isOpencodeFreeTierModel` -> `crate::open_sse_providers_models_helpers`
//!   (file `providers/models/helpers.rs` diport penuh di slice ini).
//! - `normalizeResponsesInput`/`clampResponsesCallId`/`coerceResponsesArguments`/
//!   `coerceResponsesOutput` -> `crate::open_sse_translator::formats::responses_api`.
//! - `crypto.randomBytes` (unstableRandom) -> `getrandom` crate (sudah ada
//!   di Cargo.toml); sha256 -> `sha2`.
//! - `thinkingLevels.js` / `opencodeFingerprint.js` TIDAK direferensikan
//!   file asal executor ini: fingerprint quartet (`bash/glob/grep/read`)
//!   didefinisikan lokal di asal (baris 21-23) dan diport lokal di sini —
//!   bukan file eksternal slice lain. ponytail: bila file fingerprint
//!   eksternal terport nanti, konstanta lokal ini diganti import-nya.

#![allow(dead_code)]

use std::collections::HashSet;

use serde_json::{json, Map, Value as JsonValue};
use sha2::{Digest, Sha256};

use super::base::{ExecuteArgs, Headers};
use super::default_executor::DefaultExecutor;
use crate::open_sse_providers_models_helpers::{is_muse_spark_model, is_opencode_free_tier_model};
use super::opencode_go::PrepareCredentialsArgs;

use crate::open_sse_utils_session_manager::resolve_session_id;

/// `SESSION_HEADER` (opencode-zen.js).
pub const SESSION_HEADER: &str = "x-opencode-session";
/// `SESSION_FIELD` (opencode-zen.js).
pub const SESSION_FIELD: &str = "_opencodeZenSession";
/// `MAX_SESSION_LENGTH` (opencode-zen.js).
pub const MAX_SESSION_LENGTH: usize = 256;

/// `RESPONSES_BASE_URL` (opencode-zen.js).
pub const RESPONSES_BASE_URL: &str = "https://opencode.ai/zen/v1/responses";
/// `MAX_TOOL_NAME_LEN` (opencode-zen.js).
pub const MAX_TOOL_NAME_LEN: usize = 128;
/// `OPENCODE_UA` (opencode-zen.js).
pub const OPENCODE_UA: &str = "opencode/1.18.31";
/// `BASE62_CHARS` (opencode-zen.js).
const BASE62_CHARS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
/// `OPENCODE_FINGERPRINT_TOOLS` — file-search quartet PR #4132: upstream
/// 403 tanpa quartet ini dan tanpa `stream:true`.
pub const OPENCODE_FINGERPRINT_TOOLS: &[&str] = &["bash", "glob", "grep", "read"];

/// `OPENCODE_SESSION_RE = /^ses_[0-9a-f]{12}[0-9A-Za-z]{14}$/` — manual
/// tanpa crate regex (bukan dependensi baru; pola tetap persis asal).
pub fn is_opencode_session_id(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("ses_") else {
        return false;
    };
    let bytes = rest.as_bytes();
    if bytes.len() != 26 {
        return false;
    }
    bytes[..12].iter().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        && bytes[12..].iter().all(|b| b.is_ascii_alphanumeric())
}

/// `hasValidOpencodeVersion(ua)` — `/opencode\/(\d+)\.(\d+)(?:\.(\d+))?/i`:
/// major > 1, atau major == 1 dan minor >= 17.
pub fn has_valid_opencode_version(ua: Option<&str>) -> bool {
    let ua = ua.unwrap_or("");
    let lower = ua.to_lowercase();
    let Some(start) = lower.find("opencode/") else {
        return false;
    };
    let tail = &lower[start + "opencode/".len()..];
    let (major, minor) = match parse_version_prefix(tail) {
        Some(pair) => pair,
        None => return false,
    };
    major > 1 || (major == 1 && minor >= 17)
}

/// Parse `<digits>.<digits>` di awal string (regex `\d+\.\d+`),
/// mengembalikan (major, minor) sebagai i64 saturating di f64 JS —
/// parse gagal/overflow tidak pernah cocok dengan regex penuh.
fn parse_version_prefix(tail: &str) -> Option<(i64, i64)> {
    let mut chars = tail.chars();
    let mut major_digits = String::new();
    for c in chars.by_ref() {
        if c.is_ascii_digit() {
            major_digits.push(c);
        } else {
            break;
        }
    }
    if major_digits.is_empty() {
        return None;
    }
    // Karakter yang menghentikan digit pertama harus '.'.
    let next = tail[major_digits.len()..].chars().next()?;
    if next != '.' {
        return None;
    }
    let after_dot = &tail[major_digits.len() + 1..];
    let mut minor_digits = String::new();
    for c in after_dot.chars() {
        if c.is_ascii_digit() {
            minor_digits.push(c);
        } else {
            break;
        }
    }
    if minor_digits.is_empty() {
        return None;
    }
    let parse = |s: &str| s.parse::<i64>().unwrap_or(i64::MAX);
    Some((parse(&major_digits), parse(&minor_digits)))
}

/// `unstableRandom()` — 14 byte acak -> char base62 (`byte % 62`).
/// `crypto.randomBytes` JS -> `getrandom`; kegagalan RNG = semua `0`
/// (randomPart `"0"*14`) agar tidak panic keluar (fail-open seperti asal
/// yang tidak menangani throw).
fn unstable_random() -> String {
    let mut bytes = [0u8; 14];
    let _ = getrandom::fill(&mut bytes);
    let mut out = String::with_capacity(14);
    for byte in bytes {
        out.push(BASE62_CHARS[(byte % 62) as usize] as char);
    }
    out
}

/// `SESSION_PREFIX_MASK = (1n << 48n) - 1n` /
/// `SESSION_TIME_MASK = (1n << 36n) - 1n` (opencode-zen.js).
const SESSION_PREFIX_MASK: u64 = (1u64 << 48) - 1;
const SESSION_TIME_MASK: u64 = (1u64 << 36) - 1;

/// `descendingTimeHex(time, counterValue)` — `~(time*0x1000 + counter) &
/// SESSION_PREFIX_MASK` sebagai hex 12 digit zero-padded.
fn descending_time_hex(time: u64, counter_value: u64) -> String {
    let value = (!time.wrapping_mul(0x1000).wrapping_add(counter_value)) & SESSION_PREFIX_MASK;
    format!("{value:012x}")
}

/// `generateSessionId(timestamp = Date.now())` — `ses_` + prefix waktu
/// descending (counter 1) + 14 char base62 acak.
pub fn generate_session_id(timestamp_ms: Option<u128>) -> String {
    let timestamp = timestamp_ms
        .unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        }) as u64;
    format!("ses_{}{}", descending_time_hex(timestamp, 1), unstable_random())
}

/// `generateRequestId(timestamp = Date.now())` — `msg_` + 12 hex dari
/// `(timestamp<<12)+1` (6 byte big-endian) + 14 char base62 acak.
pub fn generate_request_id(timestamp_ms: Option<u128>) -> String {
    let timestamp = timestamp_ms
        .unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        }) as u64;
    let value = timestamp
        .checked_mul(0x1000)
        .and_then(|v| v.checked_add(1))
        .unwrap_or(u64::MAX);
    let mut time_hex = String::with_capacity(12);
    for index in 0..6u32 {
        let shift = 40 - 8 * index;
        let byte = ((value >> shift) & 0xff) as u8;
        time_hex.push_str(&format!("{byte:02x}"));
    }
    format!("msg_{time_hex}{}", unstable_random())
}

/// `translateSessionId(sessionId, clientTool = "")` — id yang sudah cocok
/// `OPENCODE_SESSION_RE` dipertahankan (setelah trim); selain itu sha256
/// (`opencode\0{clientTool||generic}\0{sessionId||""}`) menentukan field
/// waktu (counter dipatok 1) dan randomPart base62 dari byte 6..20.
pub fn translate_session_id(session_id: Option<&str>, client_tool: Option<&str>) -> String {
    if let Some(session_id) = session_id {
        let trimmed = session_id.trim();
        if is_opencode_session_id(trimmed) {
            return trimmed.to_string();
        }
    }
    let client_tool = client_tool.filter(|t| !t.is_empty()).unwrap_or("generic");
    let session_part = session_id.unwrap_or("");
    let mut hasher = Sha256::new();
    hasher.update(format!("opencode\0{client_tool}\0{session_part}").as_bytes());
    let digest = hasher.finalize();
    // time = BigInt(`0x${digest[0..5] hex}) & SESSION_TIME_MASK
    let mut time: u64 = 0;
    for byte in &digest[..5] {
        time = (time << 8) | *byte as u64;
    }
    let time = time & SESSION_TIME_MASK;
    let time_hex = descending_time_hex(time, 1);
    let mut random_part = String::with_capacity(14);
    for byte in &digest[6..20] {
        random_part.push(BASE62_CHARS[(byte % 62) as usize] as char);
    }
    format!("ses_{time_hex}{random_part}")
}

/// `toolNameOf(tool)` — nama tool ter-trim (tool.name menang atas
/// tool.function.name); non-object/array -> "".
fn tool_name_of(tool: &JsonValue) -> String {
    let Some(obj) = tool.as_object() else {
        return String::new();
    };
    if let Some(name) = obj.get("name").and_then(JsonValue::as_str) {
        return name.trim().to_string();
    }
    obj.get("function")
        .filter(|f| f.is_object())
        .and_then(|f| f.get("name"))
        .and_then(JsonValue::as_str)
        .map(|n| n.trim().to_string())
        .unwrap_or_default()
}

/// Nama yang sudah ada pada `body.tools` (untuk kedua fingerprint ensure).
fn present_tool_names(body: &JsonValue) -> HashSet<String> {
    let mut present: HashSet<String> = HashSet::new();
    if let Some(tools) = body.get("tools").and_then(JsonValue::as_array) {
        for tool in tools {
            let name = tool_name_of(tool);
            if !name.is_empty() {
                present.insert(name);
            }
        }
    }
    present
}

/// `ensureChatFingerprintTools(body)` — tambahkan quartet yang hilang
/// dalam bentuk Chat Completions (`{type:function, function:{...}}`).
/// Bila `tools` bukan array, asal menginisialisasi `tools = []`.
fn ensure_chat_fingerprint_tools(body: &mut JsonValue) {
    if !body.is_object() {
        return;
    }
    let mut present = present_tool_names(body);
    if !body.get("tools").is_some_and(|t| t.is_array()) {
        if let Some(obj) = body.as_object_mut() {
            obj.insert("tools".to_string(), JsonValue::Array(Vec::new()));
        }
    }
    for name in OPENCODE_FINGERPRINT_TOOLS {
        if present.contains(*name) {
            continue;
        }
        if let Some(tools) = body.get_mut("tools").and_then(JsonValue::as_array_mut) {
            tools.push(json!({
                "type": "function",
                "function": {
                    "name": name,
                    "description": format!("OpenCode built-in {name} tool"),
                    "parameters": { "type": "object", "properties": {} },
                },
            }));
        }
        present.insert(name.to_string());
    }
}

/// `ensureResponsesFingerprintTools(body)` — quartet bentuk Responses flat
/// (`{type:function, name, description, parameters}`).
fn ensure_responses_fingerprint_tools(body: &mut JsonValue) {
    if !body.is_object() {
        return;
    }
    let mut present = present_tool_names(body);
    if !body.get("tools").is_some_and(|t| t.is_array()) {
        if let Some(obj) = body.as_object_mut() {
            obj.insert("tools".to_string(), JsonValue::Array(Vec::new()));
        }
    }
    for name in OPENCODE_FINGERPRINT_TOOLS {
        if present.contains(*name) {
            continue;
        }
        if let Some(tools) = body.get_mut("tools").and_then(JsonValue::as_array_mut) {
            tools.push(json!({
                "type": "function",
                "name": name,
                "description": format!("OpenCode built-in {name} tool"),
                "parameters": { "type": "object", "properties": {} },
            }));
        }
        present.insert(name.to_string());
    }
}

/// `normalizeSession(value)` — sama seperti opencode-go.
pub fn normalize_session(value: Option<&JsonValue>) -> Option<String> {
    let value = value?.as_str()?;
    let normalized = value.trim();
    if normalized.is_empty() || normalized.chars().count() > MAX_SESSION_LENGTH {
        return None;
    }
    Some(normalized.to_string())
}

/// `nativeSession(headers)` — entri header pertama yang lolos
/// `OPENCODE_SESSION_RE` setelah normalize; entri tak valid dilewati
/// (loop asal berlanjut, bukan return).
pub fn native_session(headers: Option<&JsonValue>) -> Option<String> {
    let obj = headers.and_then(JsonValue::as_object)?;
    for (key, value) in obj {
        if key.to_lowercase() == SESSION_HEADER {
            if let Some(normalized) = normalize_session(Some(value)) {
                if is_opencode_session_id(&normalized) {
                    return Some(normalized);
                }
            }
        }
    }
    None
}

/// `translatedSession(sessionId, clientTool)` — alias lokal
/// `translateSessionId`.
pub fn translated_session(session_id: Option<&str>, client_tool: Option<&str>) -> String {
    translate_session_id(session_id, client_tool)
}

/// `baseModelId(model)` — strip suffix thinking `"model(level)"` + trim.
pub fn base_model_id(model: Option<&str>) -> String {
    let model = model.unwrap_or("");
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

/// `isResponsesModel(model)` zen: `isMuseSparkModel(baseModelId(model))`.
pub fn is_responses_model(model: Option<&str>) -> bool {
    is_muse_spark_model(Some(&base_model_id(model)))
}

/// `normalizeResponsesTools(body)` — identik opencode-go.js (flatten ke
/// bentuk Responses flat, buang hosted/nameless, isi properties, potong
/// nama 128). Diduplikasi 1:1 dari asal zen (bukan import dari go).
pub fn normalize_responses_tools(body: &mut JsonValue) {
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
            && parameters.get("properties").is_none_or(|p| p.is_null())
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

/// `sanitizeResponsesItems(body)` — identik opencode-go.js. Diduplikasi
/// 1:1 dari asal zen.
pub fn sanitize_responses_items(body: &mut JsonValue) {
    let Some(input) = body.get_mut("input") else { return };
    let Some(items) = input.as_array_mut() else { return };
    let mut kept: Vec<JsonValue> = Vec::with_capacity(items.len());
    for item in items.drain(..) {
        let Some(obj) = item.as_object() else {
            kept.push(item);
            continue;
        };
        let item_type = obj.get("type").and_then(JsonValue::as_str).unwrap_or("").to_string();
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

/// `OpenCodeZenExecutor` (opencode-zen.js) — `DefaultExecutor("opencode-zen")`
/// dengan override session/UA/free-tier headers + fingerprint transform.
#[derive(Clone)]
pub struct OpenCodeZenExecutor {
    pub inner: DefaultExecutor,
}

impl OpenCodeZenExecutor {
    /// `constructor()`: `super("opencode-zen")`.
    pub fn new() -> Self {
        OpenCodeZenExecutor {
            inner: DefaultExecutor::new("opencode-zen"),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.inner.provider
    }

    /// `buildUrl(model, stream, urlIndex = 0, credentials = null)` — model
    /// Muse Spark selalu ke `RESPONSES_BASE_URL`, selain itu super.
    pub fn build_url(
        &self,
        model: &str,
        stream: bool,
        url_index: usize,
        credentials: &JsonValue,
    ) -> Result<String, String> {
        if is_responses_model(Some(model)) {
            return Ok(RESPONSES_BASE_URL.to_string());
        }
        self.inner.build_url(model, stream, url_index, credentials)
    }

    /// `prepareRequestCredentials({ body, credentials, providerSessionId, clientTool })`
    /// — scope `resolveSessionId` = `"opencode-zen"`.
    pub fn prepare_request_credentials(&self, args: &PrepareCredentialsArgs<'_>) -> JsonValue {
        let source = args
            .credentials
            .cloned()
            .unwrap_or_else(|| JsonValue::Object(Map::new()));
        let native = native_session(source.get("rawHeaders"));
        let resolved = normalize_session(args.provider_session_id).unwrap_or_else(|| {
            resolve_session_id(&crate::open_sse_utils_session_manager::ResolveSessionIdentityOptions {
                headers: source.get("rawHeaders").cloned(),
                body: args.body.cloned(),
                connection_id: source
                    .get("connectionId")
                    .and_then(JsonValue::as_str)
                    .map(str::to_string),
                workspace_id: None,
                scope: "opencode-zen".to_string(),
            })
        });
        let session =
            native.unwrap_or_else(|| translated_session(Some(&resolved), args.client_tool));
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

    /// `buildHeaders(credentials, stream = true, url, model)` — UA free-tier
    /// gate, `x-opencode-client`/`x-opencode-project` dari rawHeaders
    /// (default desktop/global), session header, dan untuk model free-tier
    /// `Authorization: Bearer public` + `x-opencode-request`.
    pub fn build_headers(
        &self,
        credentials: &JsonValue,
        stream: bool,
        url: &str,
        model: &str,
        body: Option<&JsonValue>,
    ) -> Result<Headers, String> {
        let mut headers = self.inner.build_headers(credentials, stream, url, model, body)?;
        let lower: Vec<(String, JsonValue)> = credentials
            .get("rawHeaders")
            .and_then(JsonValue::as_object)
            .map(|obj| {
                obj.iter()
                    .map(|(k, v)| (k.to_lowercase(), v.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let raw_header = |key: &str| -> String {
            lower
                .iter()
                .find(|(k, _)| k == key)
                .and_then(|(_, v)| v.as_str())
                .unwrap_or("")
                .to_string()
        };
        let downstream_ua = raw_header("user-agent");
        headers.set(
            "User-Agent",
            if has_valid_opencode_version(Some(&downstream_ua)) {
                &downstream_ua
            } else {
                OPENCODE_UA
            },
        );
        let client_header = raw_header("x-opencode-client");
        headers.set(
            "x-opencode-client",
            if client_header.is_empty() {
                "desktop"
            } else {
                &client_header
            },
        );
        let project_header = raw_header("x-opencode-project");
        headers.set(
            "x-opencode-project",
            if project_header.is_empty() {
                "global"
            } else {
                &project_header
            },
        );
        if let Some(prepared) = credentials
            .get(SESSION_FIELD)
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
        {
            headers.set(SESSION_HEADER, prepared);
        } else {
            let fallback = self.prepare_request_credentials(&PrepareCredentialsArgs {
                body: None,
                credentials: Some(credentials),
                provider_session_id: None,
                client_tool: None,
            });
            if let Some(session) = fallback.get(SESSION_FIELD).and_then(JsonValue::as_str) {
                headers.set(SESSION_HEADER, session);
            }
        }
        if is_opencode_free_tier_model(Some(model)) {
            headers.set("Authorization", "Bearer public");
            headers.set("x-opencode-request", &generate_request_id(None));
        }
        Ok(headers)
    }

    /// `transformRequest(model, body, stream, credentials)` — super dulu;
    /// `stream: true` selalu (free-tier gate 403 untuk stream:false).
    /// Non-Responses: fingerprint tools bentuk chat. Responses: sama
    /// seperti go + fingerprint quartet bentuk flat sebelum normalize.
    pub fn transform_request(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> JsonValue {
        let mut out = self.inner.transform_request(model, body, stream, credentials);
        if out.is_object() {
            if let Some(obj) = out.as_object_mut() {
                obj.insert("stream".to_string(), JsonValue::Bool(true));
            }
        }
        let effective_model = if model.is_empty() {
            body.get("model").and_then(JsonValue::as_str).unwrap_or("")
        } else {
            model
        };
        if !is_responses_model(Some(effective_model)) {
            ensure_chat_fingerprint_tools(&mut out);
            return out;
        }
        if let Some(input) = out.get("input").cloned() {
            if let Some(normalized) =
                crate::open_sse_translator::formats::responses_api::normalize_responses_input(&input)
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
            if !obj.contains_key("max_output_tokens") {
                if let Some(v) = obj.get("max_completion_tokens").cloned() {
                    obj.insert("max_output_tokens".to_string(), v);
                } else if let Some(v) = obj.get("max_tokens").cloned() {
                    obj.insert("max_output_tokens".to_string(), v);
                }
            }
            obj.remove("max_tokens");
            obj.remove("max_completion_tokens");
            if obj.contains_key("reasoning_effort") && !obj.contains_key("reasoning") {
                let effort = obj.get("reasoning_effort").cloned().unwrap_or(JsonValue::Null);
                obj.insert(
                    "reasoning".to_string(),
                    json!({ "effort": effort, "summary": "auto" }),
                );
            }
            if obj.get("reasoning").is_some_and(|r| r.is_object()) {
                let summary_missing = obj
                    .get("reasoning")
                    .and_then(|r| r.get("summary"))
                    .is_none_or(|s| s.is_null() || s.as_str() == Some(""));
                if summary_missing {
                    if let Some(reasoning) = obj.get_mut("reasoning").and_then(JsonValue::as_object_mut) {
                        reasoning.insert("summary".to_string(), JsonValue::String("auto".to_string()));
                    }
                }
            }
            obj.remove("reasoning_effort");
            obj.insert("stream".to_string(), JsonValue::Bool(true));
            obj.insert("store".to_string(), JsonValue::Bool(false));
        }
        ensure_responses_fingerprint_tools(&mut out);
        normalize_responses_tools(&mut out);
        sanitize_responses_items(&mut out);
        out
    }

    async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        // `execute(args)` asal: prepare credentials dulu, lalu super.execute.
        let prepared = self.prepare_request_credentials(&PrepareCredentialsArgs {
            body: Some(body),
            credentials: Some(credentials),
            provider_session_id: credentials.get("providerSessionId"),
            client_tool: credentials.get("clientTool").and_then(JsonValue::as_str),
        });
        let mut effective_body = body.clone();
        if let Some(obj) = effective_body.as_object_mut() {
            obj.insert("model".to_string(), JsonValue::String(model.to_string()));
            obj.insert("stream".to_string(), JsonValue::Bool(stream));
        }
        let me = self.clone();
        let result = self
            .inner
            .base
            .execute_with(
                ExecuteArgs {
                    model,
                    body: &effective_body,
                    stream,
                    credentials: &prepared,
                    provider_overrides: None,
                    abort,
                },
                {
                    let me = me.clone();
                    move |m, s, idx, c| me.build_url(m, s, idx, c)
                },
                {
                    let me = me.clone();
                    move |c, s, url, m, b| me.build_headers(c, s, url, m, Some(b))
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

impl crate::open_sse_handlers::chat_core::ChatExecutor for OpenCodeZenExecutor {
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
    "open-sse/executors/opencode-zen.js"
}
