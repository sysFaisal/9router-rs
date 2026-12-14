//! Port dari 9router `open-sse/translator/request/openai-to-gemini.js`.
//! Translator: OpenAI Chat Completions -> Gemini / Gemini CLI
//! (Cloud Code envelope) / Antigravity (request side).
//! Mapping nama JS->Rust: `openaiToGeminiRequest` -> `openai_to_gemini_request`,
//! `openaiToGeminiCLIRequest` -> `openai_to_gemini_cli_request`,
//! `openaiToAntigravityRequest` -> `openai_to_antigravity_request`,
//! `openaiToGeminiBase` -> `openai_to_gemini_base`,
//! `sanitizeGeminiFunctionName` -> `sanitize_gemini_function_name`,
//! `createToolCallIdUniquifier` -> `create_tool_call_id_uniquifier`,
//! `ToolCallIdUniquifier::next` -> `next`,
//! `wrapInCloudCodeEnvelope` -> `wrap_in_cloud_code_envelope`,
//! `wrapInCloudCodeEnvelopeForClaude` -> `wrap_in_cloud_code_envelope_for_claude`,
//! `isClaudeModel` -> `is_claude_model`,
//! `generateUUID` -> `generate_uuid`.
//!
//! Registrasi dilakukan eksplisit oleh [`super::super::init_translators`]
//! via [`register_openai_gemini_request`] (3 `register` di akhir file asal).
//!
//! Dependensi asal (import persis): `formats/gemini.js` (sudah terport:
//! `convert_openai_content_to_parts`, `extract_text_content_with`,
//! `try_parse_json`, `generate_request_id`, `generate_session_id`,
//! `generate_project_id`, `clean_json_schema_for_antigravity`,
//! `normalize_gemini_contents`, `default_safety_settings`),
//! `providers/capabilities.js` `isGemini4Model` terport penuh sebagai
//! `crate::providers_capabilities::is_gemini4_model`, dan
//! `openai-to-claude.js` `openaiToClaudeRequestForAntigravity` terport di
//! `openai-to-claude.rs` sebagai
//! `open_ai_to_claude_request_for_antigravity`.
//!
//! ponytail (dependensi belum terport — lokal minimal, menunjuk file asal):
//! - `DEFAULT_THINKING_AG_SIGNATURE` / `DEFAULT_THINKING_GEMINI_CLI_SIGNATURE`
//!   dari `open-sse/config/defaultThinkingSignature.js:4,8` — nilai persis
//!   inline sebagai konstanta lokal; file config utuh tidak diport di slice
//!   ini. Upgrade path: tambahkan modul config itu lalu impor dari sana.
//! - `deriveSessionId` / `toNumericSessionId` dari
//!   `open-sse/utils/sessionManager.js:45-66,252-259` — port 1:1 lokal
//!   (fn `derive_session_id` / `to_numeric_session_id` di bawah): store
//!   in-memory `Mutex<HashMap>` per connectionId, cap 1000 (evict tertua),
//!   `generateBinaryStyleId` = UUIDv4 + ms timestamp; TTL eviction 2 jam
//!   (`MEMORY_CONFIG.sessionTtlMs`, `config/runtimeConfig.js:28`) hanya
//!   dipangkas saat deriveSessionId dipanggil (tidak ada interval cleanup
//!   seperti asal). `toNumericSessionId`: normalisasi trim/len<=256, id
//!   numerik passthrough, sisanya `-<u64>` BE dari SHA-256(v) & 2^63-1.
//!   Upgrade path: pindahkan ke `open-sse/utils/sessionManager.rs` saat
//!   diport penuh lalu impor dari sana.
//! - `getGeminiThoughtSignatureSync` dari
//!   `open-sse/services/thoughtSignatureStore.js` — store file itu di 9road
//!   (`open-sse/services/thoughtSignatureStore.rs`) masih stub Fase 0 dan
//!   worker paralelnya belum mendarat sebagai port penuh. Karena itu di
//!   sini dipakai tiruan lokal minimal in-memory
//!   (`get_gemini_thought_signature_sync`): selalu `None` (tidak ada
//!   signature yang pernah disimpan). Akibat 1:1 untuk kondisi saat ini:
//!   fallback ke signature default asal persis sama (caller memakai
//!   `cachedSig || signature`). Upgrade path: ganti pemanggilan dengan
//!   `crate::open_sse_services::thought_signature_store::get_gemini_thought_signature_sync`
//!   saat port penuh layanan itu terdaftar; dua titik pemanggilan di file
//!   ini (`openai_to_gemini_base`, `wrap_in_cloud_code_envelope_for_claude`).
//!
//! Perbedaan yang dipaksa bahasa (JS `undefined` tidak punya beda di
//! `serde_json::Value`): field yang bernilai `tc.id` / `tc.function?.name` /
//! `block.id` / `block.input` / `block.tool_use_id` saat hilang menjadi
//! `Value::Null` dan tetap ditulis (di JS `undefined` di dalam object
//! hilang saat JSON.stringify, kecuali template string — khusus
//! `sanitizeGeminiFunctionName(undefined)` menghasilkan `"_unknown"`
//! mengikuti gerbang `if (!name)` asal). `fn.function.name` hilang di
//! declaration: `sanitize_gemini_function_name("")` -> `"_unknown"`
//! (JS: `sanitizeGeminiFunctionName(undefined)` -> `"_unknown"`), sama.
//! Urutan key JSON mengikuti urutan insert asal persis (serde_json
//! `preserve_order` di crate root).

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::open_sse_translator::formats::gemini::{
    clean_json_schema_for_antigravity, convert_openai_content_to_parts, default_safety_settings,
    extract_text_content_with, generate_project_id, generate_request_id, generate_session_id,
    normalize_gemini_contents, try_parse_json,
};
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{CLAUDE_BLOCK, GEMINI_ROLE, OPENAI_BLOCK, ROLE};
use crate::providers_capabilities::is_gemini4_model;

use super::openai_to_claude::open_ai_to_claude_request_for_antigravity;

// ponytail: lihat header file — konstanta defaultThinkingSignature.js asal.
const DEFAULT_THINKING_AG_SIGNATURE: &str = "EuwGCukGAXLI2nxwZIq54WWSoL/YN0P3TsDZ7zRnLi8g0S4aVr2HUGxvaHKySuY6HAVzcE0GPGjXrytLIldxthSvfxgUlJh6Qa9Z+Oj5QZBlYdg6HaJ6yuY5R7waE6rdwBsRf7Ft2j3DJ9rMi9qhWFqApewYtPhls3VHtuvND3l8Rm09+lbAXQs6KKWEWrxNLKTBkfpMgXhRERc/TQRMZu1twAablm6/Zk1tsYRvfWKLsNbeKF+CCojJdXJKvnR/8Ouuoa+Y2Ti20hcW7aZIIjZDFYPU//k6Ybmhg69J/imbFai2ckhfLaisqdDkdoIiBJScTOUvYqP6AE9d4MsydSC+UlhIMk4hoP76R8vUSCZRMkjOaDXstf/QoVZKbt94wyRZgAJ1G0BqI8L5ow86kLpA4wJEtxsRGymOE4bKUvApveBakYDNM9APkf+LbtbzWSseGjoZcSlycF9iN8Q2XNYKRrHbv3Lr5Y8JjdH/5y/6SHkNehTEZugaeGnSPSyCTWto1kQgHpxdWmhkLfJGNUGLmue7Mesj4TSms4J33mRpYVhNB/J333FCqIP0hr/E7BkkjEn7yZ4X7SQlh+xKPurapsnHRwiKmtsilmEFrnTE9iQr+pMr6M29qqFNv1tr5yumbaJw8JW9sB15tNsRv+dW6BjNanbsKz7HCgKUBc8tGy+7YuhXzAfViyRefcjK7eZW0Fbyt7AbybJTKz78W8NH7ye6LAwzOebXpeZ4D43fNIt8bKh26qgduSQv/7o+pAflkuqHZ99YWgHQ8h8OkZFi3eOiSYjsjhdZ/czWOdoPI/OnqIldzMPF5YlrKBLFX8VhRKVmqgsmWf5PHGulHhMkVlS+XG2UIseGy69ARa93D78Gsa+1n1kJr7EEB7Rh+27vUMxVYLdz1yMSvE5nalTAlg/ZeG8+XQ0cHuAI3KbQpHW2Q++RdXfm5JzD5WdJZUU+Zn8t8UUn85BH4RxZLeE0qJikgSsKoYVBc6YhiMjhPgkR95ReimY4Z0xCJdRo1gjexOFeODZMpQF6Yxnoic7IrdgsFA3iePTbFnPp3IAM1fAThWhXJUn3QInUOTd5o1qmTmn6REbL15g/JQNl+dqUoPkhleeb2V3kjqp1okmO3wMZbPknR3S1LZNmlS72/iBQUm+n2b/RCn4PjmM2";

const DEFAULT_THINKING_GEMINI_CLI_SIGNATURE: &str = "CiQBjz1rX/AlslZWMe5RgBt4Tv9j4+YNZTTez+JH2/+5oAlICygKXgGPPWtf7/Sux9eLYap/bmYAdPqFThLXj+l7o0DLu/hdgU98MA9ZrlRDNHXx+T0tuY8AcnjPZbiDyOq2bE11Fjhsk6p5axqayaapC/Pt9GczcgIQf1z15WTxCeKWAPYKYQGPPWtfDYj0nlNFNoTlU39RC91Z16xFKJ2MLEmkm+NvimsoOJ6be3g2BssNPtJ/9BKDXRA5cVs17tBeeW72lH8TMB5999udtxHM2SiUsnWsrHlfVuGSCpNQQ+5REw8HNvEKkgEBjz1rXzBNWrqZGbjun55K+vgYPBhJO2qZ67uRWXUA5/qcU12U/mbi5XoA3swoxYE8LEXfZvFFC9WG/W28QNCA0Qd4Trk/WkWiAwZmB8a84Fs14rkv3wqyxwFavPkJorqurAfd2XzGiFy0sB0ITCOPYi1HzDGV5WfXk6b9k+jT66/RuzGa8EcSOWo/QtC3Bkhgowo4AY89a1/f/tw8A02zjIoK7JVDAbf8W4UfmbApJJhwXIiGtu1M0JItObx7g2reYqT+HHL2Q/R4VDc=";

/// JS truthiness untuk `Value`: object/array truthy walau kosong; string
/// kosong, angka 0, false, null falsy.
fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn js_truthy_opt(v: Option<&Value>) -> bool {
    v.is_some_and(js_truthy)
}

/// `v || fallback` JS (truthiness) — fallback adalah nilai statis terpisah.
fn or_str<'a>(v: Option<&'a Value>, fallback: &'a str) -> &'a str {
    match v {
        Some(Value::String(s)) if !s.is_empty() => s.as_str(),
        _ => fallback,
    }
}

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(|x| x.as_str())
}

fn type_is(v: &Value, expected: &str) -> bool {
    str_field(v, "type") == Some(expected)
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `crypto.randomUUID()` (generateUUID lokal asal).
fn generate_uuid() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// `generateBinaryStyleId()` (`utils/sessionManager.js:74-76` asal):
/// `crypto.randomUUID() + Date.now().toString()`.
fn generate_binary_style_id() -> String {
    format!("{}{}", generate_uuid(), now_ms())
}

// ---------------------------------------------------------------------------
// ponytail: `deriveSessionId`/`toNumericSessionId` dari
// `open-sse/utils/sessionManager.js` (lihat header file).
// ---------------------------------------------------------------------------

struct SessionEntry {
    session_id: String,
    last_used: u128,
}

fn session_store() -> &'static Mutex<HashMap<String, SessionEntry>> {
    static STORE: OnceLock<Mutex<HashMap<String, SessionEntry>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

const MAX_SESSIONS: usize = 1000;
// `MEMORY_CONFIG.sessionTtlMs` = 2 * 60 * 60 * 1000 (`config/runtimeConfig.js:28`).
const SESSION_TTL_MS: u128 = 2 * 60 * 60 * 1000;

/// `normalizeSessionId(value)` lokal (`sessionManager.js:104-109` asal):
/// trim, tolak kosong dan panjang > 256.
fn normalize_session_id(value: Option<&Value>) -> Option<String> {
    let Value::String(s) = value? else { return None };
    let v = s.trim();
    if v.is_empty() || v.chars().count() > 256 {
        return None;
    }
    Some(v.to_string())
}

/// `deriveSessionId(connectionId)` — port 1:1 (lihat header file).
/// JS: falsy connectionId -> generateBinaryStyleId() baru tiap call
/// (tidak disimpan). Di sini `None` mewakili falsy (null/undefined/""),
/// dan string kosong juga dianggap falsy (truthiness JS).
fn derive_session_id(connection_id: Option<&str>) -> String {
    let Some(connection_id) = connection_id.filter(|s| !s.is_empty()) else {
        return generate_binary_style_id();
    };
    let mut store = session_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let now = now_ms();
    // TTL eviction lokal (asal: interval cleanup 30 menit) — dipangkas di
    // sini agar hasil derive identik tanpa background thread.
    store.retain(|_, entry| now.saturating_sub(entry.last_used) <= SESSION_TTL_MS);
    if let Some(existing) = store.get_mut(connection_id) {
        existing.last_used = now;
        return existing.session_id.clone();
    }
    if store.len() >= MAX_SESSIONS {
        // Evict entri tertua (JS: key pertama dalam urutan insert Map;
        // HashMap tidak berurutan — ambil lastUsed terkecil sebagai
        // padanan terdekat).
        let oldest = store
            .iter()
            .min_by_key(|(_, e)| e.last_used)
            .map(|(k, _)| k.clone());
        if let Some(oldest) = oldest {
            store.remove(&oldest);
        }
    }
    let session_id = generate_binary_style_id();
    store.insert(
        connection_id.to_string(),
        SessionEntry {
            session_id: session_id.clone(),
            last_used: now,
        },
    );
    session_id
}

/// `toNumericSessionId(sessionId)` — port 1:1 (`sessionManager.js:252-259`).
/// Sudah numerik (`/^-?\d+$/`) lolos apa adanya; selain itu
/// `-<BigInt64BE(sha256(v)[0..8]) & 0x7fffffffffffffff>`.
fn to_numeric_session_id(session_id: Option<&Value>) -> Option<String> {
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

// ---------------------------------------------------------------------------
// ponytail: `getGeminiThoughtSignatureSync` dari
// `open-sse/services/thoughtSignatureStore.js` (lihat header file).
// ---------------------------------------------------------------------------

/// Tiruan lokal minimal: store penuh belum terport, selalu tidak ada
/// signature tersimpan (caller jatuh ke signature default asal persis).
fn get_gemini_thought_signature_sync(_tool_call_id: &str, _session_id: Option<&str>, _model: &str) -> Option<String> {
    None
}

/// `credentials?._clientSessionId` (string; Value lain di-stringify
/// mengikuti `String(sid)` JS di jalur sessionId antigravity).
fn client_session_id(credentials: Option<&Value>) -> Option<String> {
    let raw = credentials?.get("_clientSessionId").filter(|v| !v.is_null())?;
    match raw {
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

fn credential_str<'a>(credentials: Option<&'a Value>, key: &str) -> Option<&'a str> {
    credentials?.get(key).and_then(|v| v.as_str())
}

/// `String(x)` JS untuk id (template fallback `name = origId`):
/// string apa adanya; null/undefined menjadi "null"/"undefined".
fn js_string(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "null".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(other) => other.to_string(),
    }
}

/// Sanitize function names for Gemini API.
/// Gemini requires: starts with [a-zA-Z_], followed by [a-zA-Z0-9_.:\-], max 64 chars.
/// Replace any invalid character with '_' and truncate to 64.
fn sanitize_gemini_function_name(name: Option<&str>) -> String {
    let Some(name) = name.filter(|n| !n.is_empty()) else {
        return "_unknown".to_string();
    };
    let mut sanitized: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if !sanitized
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
    {
        sanitized = format!("_{sanitized}");
    }
    sanitized.chars().take(64).collect()
}

/// Rewrites duplicate tool_call_ids so every emitted functionCall id is unique.
/// (komentar #4532 asal dipertahankan di header fungsi asal; logika sama.)
struct ToolCallIdUniquifier {
    used: HashSet<String>,
}

fn create_tool_call_id_uniquifier() -> ToolCallIdUniquifier {
    ToolCallIdUniquifier {
        used: HashSet::new(),
    }
}

impl ToolCallIdUniquifier {
    fn next(&mut self, id: &str) -> String {
        if !self.used.contains(id) {
            self.used.insert(id.to_string());
            return id.to_string();
        }
        let mut n = 2u64;
        let mut candidate = format!("{id}-{n}");
        while self.used.contains(&candidate) {
            n += 1;
            candidate = format!("{id}-{n}");
        }
        self.used.insert(candidate.clone());
        candidate
    }
}

struct ToolCallRef {
    orig_id: Option<Value>,
    emit_id: Option<Value>,
    name: Option<Value>,
}

/// Core: Convert OpenAI request to Gemini format (base for all variants).
fn openai_to_gemini_base(
    model: &str,
    body: &Value,
    _stream: bool,
    signature: &str,
    session_id: Option<&str>,
) -> Value {
    let mut result = Map::new();
    result.insert("model".to_string(), json!(model));
    result.insert("contents".to_string(), Value::Array(Vec::new()));
    result.insert("generationConfig".to_string(), Value::Object(Map::new()));
    result.insert("safetySettings".to_string(), default_safety_settings());

    // Generation config — Gemini 4 removed the sampling params, forwarding them fails the request
    let allow_sampling = !is_gemini4_model(model);
    let generation_config = result
        .get_mut("generationConfig")
        .and_then(|v| v.as_object_mut())
        .expect("generationConfig inserted as object above");
    if allow_sampling && body.get("temperature").is_some() {
        generation_config.insert(
            "temperature".to_string(),
            body.get("temperature").unwrap().clone(),
        );
    }
    if allow_sampling && body.get("top_p").is_some() {
        generation_config.insert("topP".to_string(), body.get("top_p").unwrap().clone());
    }
    if allow_sampling && body.get("top_k").is_some() {
        generation_config.insert("topK".to_string(), body.get("top_k").unwrap().clone());
    }
    if body.get("max_tokens").is_some() {
        generation_config.insert(
            "maxOutputTokens".to_string(),
            body.get("max_tokens").unwrap().clone(),
        );
    }
    let messages: Vec<Value> = body
        .get("messages")
        .and_then(|m| m.as_array())
        .cloned()
        .unwrap_or_default();
    let has_messages = body.get("messages").is_some_and(|m| m.is_array());
    let messages_len = messages.len();

    // Build tool_call_id -> name map
    let mut tc_id_to_name: HashMap<Value, Value> = HashMap::new();
    if has_messages {
        for msg in &messages {
            if str_field(msg, "role") == Some(ROLE::ASSISTANT) && js_truthy_opt(msg.get("tool_calls")) {
                if let Some(calls) = msg.get("tool_calls").and_then(|t| t.as_array()) {
                    for tc in calls {
                        if type_is(tc, OPENAI_BLOCK::FUNCTION)
                            && js_truthy_opt(tc.get("id"))
                            && js_truthy_opt(tc.get("function").and_then(|f| f.get("name")))
                        {
                            tc_id_to_name.insert(
                                tc.get("id").unwrap().clone(),
                                tc.get("function")
                                    .and_then(|f| f.get("name"))
                                    .unwrap()
                                    .clone(),
                            );
                        }
                    }
                }
            }
        }
    }

    // Build tool responses cache (queued per id — #4273).
    let mut tool_responses: HashMap<Value, Vec<Value>> = HashMap::new();
    if has_messages {
        for msg in &messages {
            if str_field(msg, "role") == Some(ROLE::TOOL) && js_truthy_opt(msg.get("tool_call_id")) {
                tool_responses
                    .entry(msg.get("tool_call_id").unwrap().clone())
                    .or_default()
                    .push(msg.get("content").cloned().unwrap_or(Value::Null));
            }
        }
    }
    let mut tool_response_cursor: HashMap<Value, usize> = HashMap::new();

    // Gemini validates functionCall ids unique across WHOLE history (#4532).
    let mut tool_call_id_uniquifier = create_tool_call_id_uniquifier();

    // Convert messages
    if has_messages {
        for (i, msg) in messages.iter().enumerate() {
            let role = str_field(msg, "role");
            let content = msg.get("content").cloned().unwrap_or(Value::Null);

            if role == Some(ROLE::SYSTEM) && messages_len > 1 {
                let text = match &content {
                    Value::String(s) => s.clone(),
                    other => extract_text_content_with(other, ""),
                };
                result.insert(
                    "systemInstruction".to_string(),
                    json!({"role": GEMINI_ROLE::USER, "parts": [{"text": text}]}),
                );
            } else if role == Some(ROLE::USER) || (role == Some(ROLE::SYSTEM) && messages_len == 1) {
                let parts = convert_openai_content_to_parts(&content);
                if !parts.is_empty() {
                    if let Some(contents) = result
                        .get_mut("contents")
                        .and_then(|c| c.as_array_mut())
                    {
                        contents.push(json!({"role": GEMINI_ROLE::USER, "parts": parts}));
                    }
                }
            } else if role == Some(ROLE::ASSISTANT) {
                let mut parts: Vec<Value> = Vec::new();

                // Thinking/reasoning → thought part with signature
                if js_truthy_opt(msg.get("reasoning_content")) {
                    parts.push(json!({
                        "thought": true,
                        "text": msg.get("reasoning_content").unwrap().clone()
                    }));
                    parts.push(json!({"thoughtSignature": signature, "text": ""}));
                }

                if js_truthy(&content) {
                    let text = match &content {
                        Value::String(s) => s.clone(),
                        other => extract_text_content_with(other, ""),
                    };
                    if !text.is_empty() {
                        parts.push(json!({"text": text}));
                    }
                }

                if msg.get("tool_calls").is_some_and(|t| t.is_array()) {
                    let tool_calls = msg
                        .get("tool_calls")
                        .and_then(|t| t.as_array())
                        .unwrap()
                        .to_vec();
                    let mut tool_call_ids: Vec<ToolCallRef> = Vec::new();
                    let mut first_function_call_seen = false;
                    for tc in &tool_calls {
                        if !type_is(tc, OPENAI_BLOCK::FUNCTION) {
                            continue;
                        }

                        let args_raw = tc
                            .get("function")
                            .and_then(|f| f.get("arguments"))
                            .filter(|a| js_truthy(a));
                        let args_input = match args_raw {
                            Some(a) => a.clone(),
                            None => json!("{}"),
                        };
                        let args = try_parse_json(&args_input);
                        let tc_id_str = tc.get("id").and_then(|v| v.as_str());
                        let cached_sig = if js_truthy_opt(tc.get("id")) {
                            get_gemini_thought_signature_sync(
                                tc_id_str.unwrap_or(""),
                                session_id,
                                model,
                            )
                        } else {
                            None
                        };
                        // First call gets cached signature or fallback; sibling calls remain unsigned if no cached sig
                        let call_sig: Option<&str> = match &cached_sig {
                            Some(s) if !s.is_empty() => Some(s.as_str()),
                            _ if !first_function_call_seen => Some(signature),
                            _ => None,
                        };
                        first_function_call_seen = true;

                        // Emitted id is uniquified; the thought-signature lookup above stays
                        // on the ORIGINAL id so a cached signature is still found. #4532
                        let emit_id_value: Option<Value> = match tc.get("id").filter(|v| js_truthy(v)) {
                            Some(Value::String(s)) => Some(Value::String(tool_call_id_uniquifier.next(s))),
                            Some(other) => {
                                let s = js_string(Some(other));
                                Some(Value::String(tool_call_id_uniquifier.next(&s)))
                            }
                            None => None,
                        };

                        let mut part = json!({
                            "functionCall": {
                                "id": emit_id_value.clone().unwrap_or(Value::Null),
                                "name": sanitize_gemini_function_name(
                                    tc.get("function").and_then(|f| f.get("name")).and_then(|n| n.as_str())
                                ),
                                "args": args
                            }
                        });
                        if let Some(sig) = call_sig {
                            if let Some(obj) = part.as_object_mut() {
                                obj.insert("thoughtSignature".to_string(), json!(sig));
                            }
                        }
                        parts.push(part);
                        // The NAME travels with the pair (#4273).
                        tool_call_ids.push(ToolCallRef {
                            orig_id: tc.get("id").cloned(),
                            emit_id: emit_id_value,
                            name: tc.get("function").and_then(|f| f.get("name")).cloned(),
                        });
                    }

                    if !parts.is_empty() {
                        if let Some(contents) = result
                            .get_mut("contents")
                            .and_then(|c| c.as_array_mut())
                        {
                            contents.push(json!({"role": GEMINI_ROLE::MODEL, "parts": parts}));
                        }
                    }

                    // Check if there are actual tool responses in the next messages
                    let is_intermediate = i < messages_len - 1;
                    let has_actual_responses = tool_call_ids.iter().any(|entry| {
                        let key = entry.orig_id.clone().unwrap_or(Value::Null);
                        let cursor = tool_response_cursor.get(&key).copied().unwrap_or(0);
                        let available = tool_responses.get(&key).map(|q| q.len()).unwrap_or(0);
                        cursor < available
                    });

                    if has_actual_responses || is_intermediate {
                        let mut tool_parts: Vec<Value> = Vec::new();
                        for entry in &tool_call_ids {
                            // Content resolves on the ORIGINAL id (#4273 #4532).
                            let key = entry.orig_id.clone().unwrap_or(Value::Null);
                            let cursor = tool_response_cursor.get(&key).copied().unwrap_or(0);
                            let resp: Value =
                                if let Some(queue) = tool_responses.get(&key).filter(|q| cursor < q.len()) {
                                    let value = queue[cursor].clone();
                                    tool_response_cursor.insert(key.clone(), cursor + 1);
                                    value
                                } else {
                                    json!("")
                                };

                            // Name comes from THIS call (#4273).
                            let name_value: Value = match &entry.name {
                                Some(v) if js_truthy(v) => v.clone(),
                                _ => tc_id_to_name.get(&key).cloned().unwrap_or(Value::Null),
                            };
                            let name: String = if js_truthy(&name_value) {
                                name_value
                                    .as_str()
                                    .map(|s| s.to_string())
                                    .unwrap_or_else(|| js_string(Some(&name_value)))
                            } else {
                                let raw = match &entry.orig_id {
                                    Some(Value::String(s)) => s.clone(),
                                    other => js_string(other.as_ref()),
                                };
                                let id_parts: Vec<&str> = raw.split('-').collect();
                                if id_parts.len() > 2 {
                                    id_parts[..id_parts.len() - 2].join("-")
                                } else {
                                    raw
                                }
                            };

                            let mut parsed_resp = try_parse_json(&resp);
                            if parsed_resp.is_null() {
                                parsed_resp = json!({"result": resp});
                            } else if !parsed_resp.is_object() {
                                parsed_resp = json!({"result": parsed_resp});
                            }

                            tool_parts.push(json!({
                                "functionResponse": {
                                    "id": entry.emit_id.clone().unwrap_or(Value::Null),
                                    "name": sanitize_gemini_function_name(Some(&name)),
                                    "response": {"result": parsed_resp}
                                }
                            }));
                        }
                        if !tool_parts.is_empty() {
                            if let Some(contents) = result
                                .get_mut("contents")
                                .and_then(|c| c.as_array_mut())
                            {
                                contents.push(json!({"role": GEMINI_ROLE::USER, "parts": tool_parts}));
                            }
                        }
                    }
                } else if !parts.is_empty() {
                    if let Some(contents) = result
                        .get_mut("contents")
                        .and_then(|c| c.as_array_mut())
                    {
                        contents.push(json!({"role": GEMINI_ROLE::MODEL, "parts": parts}));
                    }
                }
            }
        }
    }

    // Convert tools
    if body.get("tools").is_some_and(|t| t.is_array()) {
        let tools = body.get("tools").and_then(|t| t.as_array()).unwrap();
        if !tools.is_empty() {
            let mut function_declarations: Vec<Value> = Vec::new();
            for t in tools {
                // Check if already in Anthropic/Claude format (no type field, direct name/description/input_schema)
                if js_truthy_opt(t.get("name")) && js_truthy_opt(t.get("input_schema")) {
                    let mut cleaned_schema = t
                        .get("input_schema")
                        .filter(|s| js_truthy(s))
                        .cloned()
                        .unwrap_or_else(|| json!({"type": "object", "properties": {}}));
                    clean_json_schema_for_antigravity(&mut cleaned_schema);
                    function_declarations.push(json!({
                        "name": sanitize_gemini_function_name(str_field(t, "name")),
                        "description": or_str(t.get("description"), ""),
                        "parameters": cleaned_schema
                    }));
                }
                // OpenAI format
                else if type_is(t, OPENAI_BLOCK::FUNCTION) && js_truthy_opt(t.get("function")) {
                    let fn_val = t.get("function").unwrap();
                    let mut cleaned_schema = fn_val
                        .get("parameters")
                        .filter(|p| js_truthy(p))
                        .cloned()
                        .unwrap_or_else(|| json!({"type": "object", "properties": {}}));
                    clean_json_schema_for_antigravity(&mut cleaned_schema);
                    function_declarations.push(json!({
                        "name": sanitize_gemini_function_name(
                            fn_val.get("name").and_then(|n| n.as_str())
                        ),
                        "description": or_str(fn_val.get("description"), ""),
                        "parameters": cleaned_schema
                    }));
                }
            }

            if !function_declarations.is_empty() {
                result.insert(
                    "tools".to_string(),
                    json!([{"functionDeclarations": function_declarations}]),
                );
            }
        }
    }

    let normalized = {
        let contents = result
            .get("contents")
            .and_then(|c| c.as_array())
            .cloned()
            .unwrap_or_default();
        normalize_gemini_contents(&contents, Some(model))
    };
    result.insert("contents".to_string(), Value::Array(normalized));
    Value::Object(result)
}

/// OpenAI -> Gemini (standard API).
pub fn openai_to_gemini_request(model: &str, body: &Value, stream: bool) -> Value {
    openai_to_gemini_base(model, body, stream, DEFAULT_THINKING_AG_SIGNATURE, None)
}

/// OpenAI -> Gemini CLI (Cloud Code Assist).
pub fn openai_to_gemini_cli_request(model: &str, body: &Value, stream: bool) -> Value {
    openai_to_gemini_base(model, body, stream, DEFAULT_THINKING_GEMINI_CLI_SIGNATURE, None)
}

fn openai_to_gemini_request_with_credentials(
    model: &str,
    body: &Value,
    stream: bool,
    credentials: Option<&Value>,
) -> Value {
    let session_id = client_session_id(credentials);
    openai_to_gemini_base(
        model,
        body,
        stream,
        DEFAULT_THINKING_AG_SIGNATURE,
        session_id.as_deref(),
    )
}

fn openai_to_gemini_cli_request_with_credentials(
    model: &str,
    body: &Value,
    stream: bool,
    credentials: Option<&Value>,
) -> Value {
    let session_id = client_session_id(credentials);
    let mut gemini = openai_to_gemini_base(
        model,
        body,
        stream,
        DEFAULT_THINKING_GEMINI_CLI_SIGNATURE,
        session_id.as_deref(),
    );
    // Thinking is normalized centrally by applyThinking (thinkingUnified.js) after translation.

    // Clean schema for tools
    let declarations: Vec<Value> = gemini
        .get("tools")
        .and_then(|t| t.as_array())
        .and_then(|arr| arr.first())
        .and_then(|first| first.get("functionDeclarations"))
        .and_then(|d| d.as_array())
        .cloned()
        .unwrap_or_default();
    if !declarations.is_empty() {
        let cleaned: Vec<Value> = declarations
            .into_iter()
            .map(|mut fn_val| {
                if fn_val.get("parameters").is_some_and(js_truthy) {
                    let mut schema = fn_val.get("parameters").unwrap().clone();
                    clean_json_schema_for_antigravity(&mut schema);
                    if let Some(obj) = fn_val.as_object_mut() {
                        obj.insert("parameters".to_string(), schema);
                    }
                }
                fn_val
            })
            .collect();
        if let Some(tools) = gemini.get_mut("tools").and_then(|t| t.as_array_mut()) {
            if let Some(first) = tools.first_mut() {
                if let Some(obj) = first.as_object_mut() {
                    obj.insert("functionDeclarations".to_string(), Value::Array(cleaned));
                }
            }
        }
    }

    gemini
}

/// Wrap Gemini CLI format in Cloud Code wrapper.
fn wrap_in_cloud_code_envelope(
    model: &str,
    gemini_cli: &Value,
    credentials: Option<&Value>,
    is_antigravity: bool,
) -> Value {
    // Antigravity must never carry a made-up project.
    let project_id = match credential_str(credentials, "projectId").filter(|s| !s.is_empty()) {
        Some(p) => p.to_string(),
        None if is_antigravity => String::new(),
        None => generate_project_id(),
    };

    let numeric_or_derived = to_numeric_session_id(credentials.and_then(|c| c.get("_clientSessionId")));
    let session_id = match numeric_or_derived {
        Some(s) if !s.is_empty() => s,
        _ if is_antigravity => derive_session_id(
            credential_str(credentials, "email").or_else(|| credential_str(credentials, "connectionId")),
        ),
        _ => generate_session_id(),
    };

    let mut request = Map::new();
    request.insert("sessionId".to_string(), json!(session_id));
    request.insert(
        "contents".to_string(),
        gemini_cli.get("contents").cloned().unwrap_or(Value::Null),
    );
    request.insert(
        "systemInstruction".to_string(),
        gemini_cli.get("systemInstruction").cloned().unwrap_or(Value::Null),
    );
    request.insert(
        "generationConfig".to_string(),
        gemini_cli.get("generationConfig").cloned().unwrap_or(Value::Null),
    );
    request.insert(
        "tools".to_string(),
        gemini_cli.get("tools").cloned().unwrap_or(Value::Null),
    );

    // Antigravity specific fields (NOTE: jangan kirim requestType — lihat asal).
    if !is_antigravity {
        // Keep safetySettings for Gemini CLI
        request.insert(
            "safetySettings".to_string(),
            gemini_cli.get("safetySettings").cloned().unwrap_or(Value::Null),
        );
    }

    if gemini_cli
        .get("tools")
        .and_then(|t| t.as_array())
        .is_some_and(|arr| !arr.is_empty())
    {
        request.insert(
            "toolConfig".to_string(),
            json!({"functionCallingConfig": {"mode": "VALIDATED"}}),
        );
    }

    let mut envelope = Map::new();
    envelope.insert("project".to_string(), json!(project_id));
    envelope.insert("model".to_string(), json!(model));
    envelope.insert(
        "userAgent".to_string(),
        json!(if is_antigravity { "antigravity" } else { "gemini-cli" }),
    );
    envelope.insert(
        "requestId".to_string(),
        json!(if is_antigravity {
            format!("agent-{}", generate_uuid())
        } else {
            generate_request_id()
        }),
    );
    envelope.insert("request".to_string(), Value::Object(request));
    Value::Object(envelope)
}

/// Wrap Claude format in Cloud Code envelope for Antigravity.
fn wrap_in_cloud_code_envelope_for_claude(
    model: &str,
    claude_request: &Value,
    credentials: Option<&Value>,
    signature: &str,
) -> Value {
    // No fabricated project for Antigravity — the executor fails fast on an empty one.
    let project_id = credential_str(credentials, "projectId")
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_default();

    let numeric_or_derived = to_numeric_session_id(credentials.and_then(|c| c.get("_clientSessionId")));
    let session_id = match numeric_or_derived {
        Some(s) if !s.is_empty() => s,
        _ => derive_session_id(
            credential_str(credentials, "email").or_else(|| credential_str(credentials, "connectionId")),
        ),
    };

    let mut envelope = json!({
        "project": project_id,
        "model": model,
        "userAgent": "antigravity",
        "requestId": format!("agent-{}", generate_uuid()),
        "request": {
            "sessionId": session_id,
            "contents": [],
            "generationConfig": {
                "temperature": claude_request.get("temperature").filter(|t| js_truthy(t)).cloned().unwrap_or(json!(1)),
                "maxOutputTokens": claude_request.get("max_tokens").filter(|t| js_truthy(t)).cloned().unwrap_or(json!(4096))
            }
        }
    });

    // Build tool_use id -> name map so functionResponse can use the correct name
    let mut tool_use_id_to_name: HashMap<Value, Value> = HashMap::new();
    if claude_request.get("messages").is_some_and(|m| m.is_array()) {
        if let Some(messages) = claude_request.get("messages").and_then(|m| m.as_array()) {
            for msg in messages {
                if let Some(content) = msg.get("content").and_then(|c| c.as_array()) {
                    for block in content {
                        if type_is(block, CLAUDE_BLOCK::TOOL_USE)
                            && js_truthy_opt(block.get("id"))
                            && js_truthy_opt(block.get("name"))
                        {
                            tool_use_id_to_name.insert(
                                block.get("id").unwrap().clone(),
                                block.get("name").unwrap().clone(),
                            );
                        }
                    }
                }
            }
        }
    }

    // Convert Claude messages to Gemini contents
    if claude_request.get("messages").is_some_and(|m| m.is_array()) {
        if let Some(messages) = claude_request.get("messages").and_then(|m| m.as_array()).cloned() {
            for msg in &messages {
                let mut parts: Vec<Value> = Vec::new();

                if let Some(content_arr) = msg.get("content").and_then(|c| c.as_array()) {
                    let mut first_tool_use_seen = false;
                    for block in content_arr {
                        if type_is(block, CLAUDE_BLOCK::TEXT) {
                            parts.push(json!({"text": block.get("text").cloned().unwrap_or(Value::Null)}));
                        } else if type_is(block, CLAUDE_BLOCK::TOOL_USE) {
                            let block_id_str = block.get("id").and_then(|v| v.as_str()).unwrap_or("");
                            let cached_sig = if js_truthy_opt(block.get("id")) {
                                get_gemini_thought_signature_sync(
                                    block_id_str,
                                    client_session_id(credentials).as_deref(),
                                    model,
                                )
                            } else {
                                None
                            };
                            let call_sig: Option<&str> = match &cached_sig {
                                Some(s) if !s.is_empty() => Some(s.as_str()),
                                _ if !first_tool_use_seen => Some(signature),
                                _ => None,
                            };
                            first_tool_use_seen = true;

                            let mut part = json!({
                                "functionCall": {
                                    "id": block.get("id").cloned().unwrap_or(Value::Null),
                                    "name": sanitize_gemini_function_name(str_field(block, "name")),
                                    "args": block.get("input").filter(|v| js_truthy(v)).cloned().unwrap_or_else(|| json!({}))
                                }
                            });
                            if let Some(sig) = call_sig {
                                if let Some(obj) = part.as_object_mut() {
                                    obj.insert("thoughtSignature".to_string(), json!(sig));
                                }
                            }
                            parts.push(part);
                        } else if type_is(block, CLAUDE_BLOCK::TOOL_RESULT) {
                            let mut content_val = block.get("content").cloned().unwrap_or(Value::Null);
                            if let Some(arr) = content_val.as_array().cloned() {
                                let joined = arr
                                    .iter()
                                    .map(|c| {
                                        if type_is(c, CLAUDE_BLOCK::TEXT) {
                                            c.get("text")
                                                .and_then(|t| t.as_str())
                                                .unwrap_or("")
                                                .to_string()
                                        } else {
                                            serde_json::to_string(c).unwrap_or_default()
                                        }
                                    })
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                content_val = json!(joined);
                            }
                            // Resolve the original tool name from the id
                            let tool_use_key = block.get("tool_use_id").cloned().unwrap_or(Value::Null);
                            let resolved_name = match tool_use_id_to_name.get(&tool_use_key) {
                                Some(name_val) if js_truthy(name_val) => {
                                    sanitize_gemini_function_name(name_val.as_str())
                                }
                                _ => "tool".to_string(),
                            };
                            let parsed = try_parse_json(&content_val);
                            let result_value = if js_truthy(&parsed) { parsed } else { content_val };
                            parts.push(json!({
                                "functionResponse": {
                                    "id": tool_use_key,
                                    "name": resolved_name,
                                    "response": {"result": result_value}
                                }
                            }));
                        }
                    }
                } else if let Some(text) = msg.get("content").and_then(|c| c.as_str()) {
                    parts.push(json!({"text": text}));
                }

                if !parts.is_empty() {
                    let role = if str_field(msg, "role") == Some(ROLE::ASSISTANT) {
                        GEMINI_ROLE::MODEL
                    } else {
                        GEMINI_ROLE::USER
                    };
                    if let Some(contents) = envelope
                        .get_mut("request")
                        .and_then(|r| r.get_mut("contents"))
                        .and_then(|c| c.as_array_mut())
                    {
                        contents.push(json!({"role": role, "parts": parts}));
                    }
                }
            }
        }
    }

    // Convert Claude tools to Gemini functionDeclarations
    if claude_request.get("tools").is_some_and(|t| t.is_array()) {
        let mut function_declarations: Vec<Value> = Vec::new();
        if let Some(tools) = claude_request.get("tools").and_then(|t| t.as_array()) {
            for tool in tools {
                if js_truthy_opt(tool.get("name")) && js_truthy_opt(tool.get("input_schema")) {
                    let mut cleaned_schema = tool.get("input_schema").unwrap().clone();
                    clean_json_schema_for_antigravity(&mut cleaned_schema);
                    function_declarations.push(json!({
                        "name": sanitize_gemini_function_name(str_field(tool, "name")),
                        "description": or_str(tool.get("description"), ""),
                        "parameters": cleaned_schema
                    }));
                }
            }
        }
        if !function_declarations.is_empty() {
            if let Some(req) = envelope.get_mut("request").and_then(|r| r.as_object_mut()) {
                req.insert("tools".to_string(), json!([{"functionDeclarations": function_declarations}]));
                req.insert(
                    "toolConfig".to_string(),
                    json!({"functionCallingConfig": {"mode": "VALIDATED"}}),
                );
            }
        }
    }

    let mut system_parts: Vec<Value> = Vec::new();
    // Merge user system prompt from claudeRequest
    if js_truthy_opt(claude_request.get("system")) {
        let system_val = claude_request.get("system").unwrap();
        match system_val {
            Value::Array(blocks) => {
                for block in blocks {
                    if js_truthy_opt(block.get("text")) {
                        system_parts.push(json!({"text": block.get("text").cloned().unwrap_or(Value::Null)}));
                    }
                }
            }
            Value::String(s) => {
                system_parts.push(json!({"text": s}));
            }
            _ => {}
        }
    }

    if !system_parts.is_empty() {
        if let Some(req) = envelope.get_mut("request").and_then(|r| r.as_object_mut()) {
            req.insert(
                "systemInstruction".to_string(),
                json!({"role": GEMINI_ROLE::USER, "parts": system_parts}),
            );
        }
    }

    let normalized = {
        let contents = envelope
            .get("request")
            .and_then(|r| r.get("contents"))
            .and_then(|c| c.as_array())
            .cloned()
            .unwrap_or_default();
        normalize_gemini_contents(&contents, Some(model))
    };
    if let Some(req) = envelope.get_mut("request").and_then(|r| r.as_object_mut()) {
        req.insert("contents".to_string(), Value::Array(normalized));
    }
    envelope
}

/// Detect if model should use Claude backend in Antigravity.
fn is_claude_model(model: &str) -> bool {
    model.to_lowercase().contains("claude")
}

/// OpenAI -> Antigravity (Sandbox Cloud Code with wrapper).
pub fn openai_to_antigravity_request(model: &str, body: &Value, stream: bool) -> Value {
    openai_to_antigravity_request_with_credentials(model, body, stream, None)
}

fn openai_to_antigravity_request_with_credentials(
    model: &str,
    body: &Value,
    stream: bool,
    credentials: Option<&Value>,
) -> Value {
    if is_claude_model(model) {
        let claude_request = open_ai_to_claude_request_for_antigravity(model, body, stream);
        return wrap_in_cloud_code_envelope_for_claude(
            model,
            &claude_request,
            credentials,
            DEFAULT_THINKING_AG_SIGNATURE,
        );
    }

    let gemini_cli = openai_to_gemini_cli_request_with_credentials(model, body, stream, credentials);
    wrap_in_cloud_code_envelope(model, &gemini_cli, credentials, true)
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.OPENAI, FORMATS.GEMINI, openaiToGeminiRequest, null)`,
/// `register(FORMATS.OPENAI, FORMATS.GEMINI_CLI, wrapInCloudCodeEnvelope(openaiToGeminiCLIRequest), null)`,
/// `register(FORMATS.OPENAI, FORMATS.ANTIGRAVITY, openaiToAntigravityRequest, null)`.
pub fn register_openai_gemini_request() {
    crate::open_sse_translator::register_request(
        FORMATS::OPENAI,
        FORMATS::GEMINI,
        |model, body, stream, credentials, _opts| {
            openai_to_gemini_request_with_credentials(model, body, stream, credentials)
        },
    );
    crate::open_sse_translator::register_request(
        FORMATS::OPENAI,
        FORMATS::GEMINI_CLI,
        |model, body, stream, credentials, _opts| {
            wrap_in_cloud_code_envelope(
                model,
                &openai_to_gemini_cli_request_with_credentials(model, body, stream, credentials),
                credentials,
                false,
            )
        },
    );
    crate::open_sse_translator::register_request(
        FORMATS::OPENAI,
        FORMATS::ANTIGRAVITY,
        |model, body, stream, credentials, _opts| {
            openai_to_antigravity_request_with_credentials(model, body, stream, credentials)
        },
    );
}
