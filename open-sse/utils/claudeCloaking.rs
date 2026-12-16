//! port dari 9router `open-sse/utils/claudeCloaking.js` — 1:1.
//!
//! ponytail (jujur, jangan karang): tiga nilai dari
//! `config/appConstants.js` asal (`CLAUDE_TOOL_SUFFIX`, `CC_DEFAULT_TOOLS`,
//! `CLAUDE_SYSTEM_PROMPT`) belum terport di file config worktree ini
//! (hanya `ANTHROPIC_API_VERSION` yang ada di
//! `open_sse_providers_shared`), jadi nilai persis asal ditulis sekali di
//! sini dengan rujukan baris sumber — pola yang sama dengan
//! `rtk/systemInject.rs` yang sudah ada di repo. `mapStainlessOs`/
//! `mapStainlessArch` asal sudah terport di `providers/shared.rs`
//! (`map_stainless_os`/`map_stainless_arch`) dan diduplikasi di file ini
//! (lokal, dipakai `apply_claude_fingerprint_headers`). Bila modul config
//! terport penuh, konstanta lokal ini diganti impor satu baris.
//! `ensureClaudeAccountIdentity` memakai `proxyAwareFetch` yang sudah
//! terport (`crate::open_sse_utils_proxy_fetch`); `profileUrl` dibaca dari
//! registry nyata (`crate::registry::by_id("claude")`), bukan ditarik dari
//! string. `getCapabilitiesForModel` sudah ada di
//! `crate::providers_capabilities`. `resolveSessionId` sudah ada di
//! `crate::open_sse_utils_session_manager`. `randomBytes`/`randomUUID`
//! JS dipetakan ke crate `uuid`/`getrandom` yang sudah ada.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::open_sse_config_error_config::TRANSIENT_COOLDOWN_MS;
use crate::open_sse_utils_claude_cli_version::get_claude_cli_version;
use crate::open_sse_utils_session_manager::{resolve_session_id as resolve_session_id_rs, ResolveSessionIdentityOptions};
use crate::providers_capabilities::get_capabilities_for_model;
use crate::registry::by_id;
use crate::open_sse_translator::schema::blocks::CLAUDE_BLOCK;

/// `CLAUDE_CODE_ENTRYPOINT` asal (`providers/shared.js:34`).
pub const CC_ENTRYPOINT: &str = "cli";
/// `BILLING_PREFIX` asal.
const BILLING_PREFIX: &str = "x-anthropic-billing-header:";
/// `FINGERPRINT_SALT` asal.
const FINGERPRINT_SALT: &str = "59cf53e54c78";
/// `FINGERPRINT_POSITIONS` asal.
const FINGERPRINT_POSITIONS: [usize; 3] = [4, 7, 20];
/// `CCH_SEED` asal.
const CCH_SEED: u64 = 0x4D659218E32A3268;
/// `CCH_LENGTH` asal.
const CCH_LENGTH: usize = 5;
/// `CCH_PLACEHOLDER` asal.
const CCH_PLACEHOLDER: &str = "00000";

// Account identity lookup: the real account uuid is read once per connection
// from Anthropic's OAuth profile endpoint and reused until it goes stale.
const ACCOUNT_IDENTITY_TTL_MS: u64 = 12 * 60 * 60 * 1000;
const ACCOUNT_IDENTITY_RETRY_MS: u64 = 5 * 60 * 1000;
const ACCOUNT_IDENTITY_TIMEOUT_MS: u64 = 5000;
/// `accountIdentityCache` asal: connectionId -> { uuid, fetchedAt, pending }.
fn account_identity_cache() -> &'static Mutex<HashMap<String, AccountIdentityEntry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, AccountIdentityEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Debug, Clone)]
struct AccountIdentityEntry {
    uuid: Option<String>,
    fetched_at: Instant,
    pending: bool,
}

// Identity lines real Claude Code / Agent SDK clients place in system.
const CLAUDE_IDENTITY_MARKERS: &[&str] = &["You are Claude Code", "Claude Agent SDK"];

// Per-request ids a native Claude Code client attaches. Device identity
// (User-Agent, Stainless versions) is never forwarded: one OAuth account must
// always present the same gateway fingerprint, whichever client sent the turn.
const CLAUDE_REQUEST_HEADER_NAMES: &[&str] = &[
    "x-client-request-id",
    "x-claude-code-agent-id",
    "x-claude-code-parent-agent-id",
];

/// `CLAUDE_TOOL_SUFFIX` asal (`config/appConstants.js:91`) — lihat doc modul.
pub const CLAUDE_TOOL_SUFFIX: &str = "_ide";
/// `CC_DEFAULT_TOOLS` asal (`config/appConstants.js:95-115`) — lihat doc modul.
pub const CC_DEFAULT_TOOLS: &[&str] = &[
    "Task", "TaskOutput", "TaskStop", "TaskCreate", "TaskGet", "TaskUpdate", "TaskList", "Bash",
    "Glob", "Grep", "Read", "Edit", "Write", "NotebookEdit", "WebFetch", "WebSearch",
    "AskUserQuestion", "Skill", "EnterPlanMode", "ExitPlanMode",
];
/// `CLAUDE_SYSTEM_PROMPT` asal (`config/appConstants.js:190`) — lihat doc modul.
pub const CLAUDE_SYSTEM_PROMPT: &str = "You are Claude Code, Anthropic's official CLI for Claude.";

const MASK64: u64 = u64::MAX;
const PRIME64_1: u64 = 0x9E3779B185EBCA87;
const PRIME64_2: u64 = 0xC2B2AE3D27D4EB4F;
const PRIME64_3: u64 = 0x165667B19E3779F9;
const PRIME64_4: u64 = 0x85EBCA77C2B2AE63;
const PRIME64_5: u64 = 0x27D4EB2F165667C5;

fn rotl64(value: u64, bits: u32) -> u64 {
    value.rotate_left(bits) & MASK64
}

fn round64(accumulator: u64, input: u64) -> u64 {
    rotl64(accumulator.wrapping_add(input.wrapping_mul(PRIME64_2)), 31).wrapping_mul(PRIME64_1) & MASK64
}

fn merge_round64(accumulator: u64, value: u64) -> u64 {
    (accumulator ^ round64(0, value)).wrapping_mul(PRIME64_1).wrapping_add(PRIME64_4) & MASK64
}

// xxHash64 over raw bytes. Pure JS so the fingerprint does not add a native
// dependency to the server package.
pub fn xx_hash64(buffer: &[u8], seed: u64) -> u64 {
    let length = buffer.len();
    let mut offset: usize = 0;
    let mut hash: u64;

    if length >= 32 {
        let mut v1 = seed.wrapping_add(PRIME64_1).wrapping_add(PRIME64_2) & MASK64;
        let mut v2 = seed.wrapping_add(PRIME64_2) & MASK64;
        let mut v3 = seed & MASK64;
        let mut v4 = seed.wrapping_sub(PRIME64_1) & MASK64;
        let limit = length - 32;

        while offset <= limit {
            v1 = round64(v1, read_u64_le(buffer, offset));
            offset += 8;
            v2 = round64(v2, read_u64_le(buffer, offset));
            offset += 8;
            v3 = round64(v3, read_u64_le(buffer, offset));
            offset += 8;
            v4 = round64(v4, read_u64_le(buffer, offset));
            offset += 8;
        }

        hash = rotl64(v1, 1)
            .wrapping_add(rotl64(v2, 7))
            .wrapping_add(rotl64(v3, 12))
            .wrapping_add(rotl64(v4, 18))
            & MASK64;
        hash = merge_round64(hash, v1);
        hash = merge_round64(hash, v2);
        hash = merge_round64(hash, v3);
        hash = merge_round64(hash, v4);
    } else {
        hash = (seed.wrapping_add(PRIME64_5)) & MASK64;
    }

    hash = hash.wrapping_add(length as u64) & MASK64;

    while offset + 8 <= length {
        hash ^= round64(0, read_u64_le(buffer, offset));
        hash = rotl64(hash, 27).wrapping_mul(PRIME64_1).wrapping_add(PRIME64_4) & MASK64;
        offset += 8;
    }

    if offset + 4 <= length {
        hash ^= (read_u32_le(buffer, offset) as u64).wrapping_mul(PRIME64_1) & MASK64;
        hash = rotl64(hash, 23).wrapping_mul(PRIME64_2).wrapping_add(PRIME64_3) & MASK64;
        offset += 4;
    }

    while offset < length {
        hash ^= (buffer[offset] as u64).wrapping_mul(PRIME64_5) & MASK64;
        hash = rotl64(hash, 11).wrapping_mul(PRIME64_1) & MASK64;
        offset += 1;
    }

    hash ^= hash >> 33;
    hash = hash.wrapping_mul(PRIME64_2);
    hash ^= hash >> 29;
    hash = hash.wrapping_mul(PRIME64_3);
    hash ^= hash >> 32;
    hash & MASK64
}

fn read_u64_le(buffer: &[u8], offset: usize) -> u64 {
    let mut buf = [0u8; 8];
    buf.copy_from_slice(&buffer[offset..offset + 8]);
    u64::from_le_bytes(buf)
}

fn read_u32_le(buffer: &[u8], offset: usize) -> u32 {
    let mut buf = [0u8; 4];
    buf.copy_from_slice(&buffer[offset..offset + 4]);
    u32::from_le_bytes(buf)
}

/// Presentasi header: JS menerima `Headers.get` atau object biasa. Di Rust
/// header adalah `Vec<(String, String)>` atau `Map<String, Value>`; fungsi
/// ini membaca `Option<&Value>` yang bisa berupa object map.
fn header_value(headers: Option<&Value>, name: &str) -> String {
    let Some(headers) = headers else {
        return String::new();
    };
    let Some(obj) = headers.as_object() else {
        return String::new();
    };
    match obj.iter().find(|(candidate, _)| candidate.to_lowercase() == name) {
        Some((_, value)) => match value {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        },
        None => String::new(),
    }
}

/// Overwrite case-insensitively so a forwarded lowercase header does not sit
/// next to the static canonical one (fetch would merge both values).
fn set_header(headers: &mut Map<String, Value>, name: &str, value: &str) {
    let key = headers
        .keys()
        .find(|candidate| candidate.to_lowercase() == name)
        .cloned()
        .unwrap_or_else(|| name.to_string());
    headers.insert(key, Value::String(value.to_string()));
}

fn is_billing_text(text: Option<&str>) -> bool {
    matches!(text, Some(t) if t.starts_with(BILLING_PREFIX))
}

// Locate the billing header whether it is a system block, the system string, or
// the legacy top-level key.
pub fn find_billing_text(body: Option<&Value>) -> Option<String> {
    let body = body?;
    if !body.is_object() {
        return None;
    }
    if let Some(system) = body.get("system").and_then(Value::as_array) {
        let block = system.iter().find(|item| is_billing_text(item.get("text").and_then(Value::as_str)));
        if let Some(block) = block {
            return block.get("text").and_then(Value::as_str).map(str::to_string);
        }
    }
    if is_billing_text(body.get("system").and_then(Value::as_str)) {
        return body.get("system").and_then(Value::as_str).map(str::to_string);
    }
    if is_billing_text(body.get("x-anthropic-billing-header").and_then(Value::as_str)) {
        return body.get("x-anthropic-billing-header").and_then(Value::as_str).map(str::to_string);
    }
    None
}

fn set_billing_text(body: &mut Value, text: &str) {
    let Some(obj) = body.as_object_mut() else { return };
    if obj.get("system").is_some_and(Value::is_array) {
        let system = obj.get("system").cloned().unwrap_or(Value::Null);
        let Some(arr) = system.as_array() else { return };
        let Some(index) = arr.iter().position(|item| is_billing_text(item.get("text").and_then(Value::as_str))) else {
            return;
        };
        let mut next_system = arr.clone();
        if let Some(block_obj) = next_system[index].as_object_mut() {
            block_obj.insert("text".to_string(), Value::String(text.to_string()));
        }
        obj.insert("system".to_string(), Value::Array(next_system));
        return;
    }
    if is_billing_text(obj.get("system").and_then(Value::as_str)) {
        obj.insert("system".to_string(), Value::String(text.to_string()));
        return;
    }
    if is_billing_text(obj.get("x-anthropic-billing-header").and_then(Value::as_str)) {
        obj.insert("x-anthropic-billing-header".to_string(), Value::String(text.to_string()));
    }
}

pub fn extract_first_user_message_text(body: Option<&Value>) -> String {
    let messages = body
        .and_then(|b| b.get("messages"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for message in &messages {
        if message.get("role").and_then(Value::as_str) != Some("user") {
            continue;
        }
        match message.get("content") {
            Some(Value::String(s)) => return s.clone(),
            Some(Value::Array(blocks)) => {
                let mut fallback = String::new();
                for block in blocks {
                    if block.get("type").and_then(Value::as_str) != Some("text") {
                        continue;
                    }
                    let Some(text) = block.get("text").and_then(Value::as_str).map(str::to_string) else {
                        continue;
                    };
                    if fallback.is_empty() {
                        fallback = text.clone();
                    }
                    if !text.trim().to_lowercase().starts_with("<system-reminder>") {
                        return text;
                    }
                }
                if !fallback.is_empty() {
                    return fallback;
                }
            }
            _ => continue,
        }
    }
    String::new()
}

// Claude Code's cc_version suffix: SHA256(salt + text[4] + text[7] + text[20] + version)[:3].
pub fn compute_build_hash(message_text: &str, version: &str) -> String {
    let chars: Vec<char> = message_text.chars().collect();
    let sampled: Vec<char> = FINGERPRINT_POSITIONS
        .iter()
        .map(|index| {
            if *index < chars.len() {
                chars[*index]
            } else {
                '0' // 0x30
            }
        })
        .collect();
    let sampled_text: String = sampled.iter().collect();
    let input = format!("{FINGERPRINT_SALT}{sampled_text}{version}");
    let digest = Sha256::digest(input.as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    hex[..3].to_string()
}

// The server hashes a view of the serialized body: model strings emptied and
// numeric max_tokens members removed. This mirrors Claude Code's final-body CCH.
pub fn compute_cch(body_string: &str) -> String {
    let view = regex_replace_model(body_string);
    let view = regex_remove_max_tokens(&view);
    let hash = xx_hash64(view.as_bytes(), CCH_SEED);
    format!("{:05x}", hash & 0xFFFFF)
}

fn regex_replace_model(body_string: &str) -> String {
    // /"model":"[^"]*"/g -> '"model":""'
    let needle = "\"model\":\"";
    let mut out = String::with_capacity(body_string.len());
    let mut rest = body_string;
    while let Some(idx) = rest.find(needle) {
        out.push_str(&rest[..idx]);
        let after = &rest[idx + needle.len()..];
        match after.find('"') {
            Some(close) => {
                out.push_str("\"model\":\"\"");
                rest = &after[close + 1..];
            }
            None => {
                out.push_str(&rest[idx..]);
                return out;
            }
        }
    }
    out.push_str(rest);
    out
}

fn regex_remove_max_tokens(body_string: &str) -> String {
    // /"max_tokens":\d+,|,?"max_tokens":\d+/g -> ""
    let needle = "\"max_tokens\":";
    let mut out = String::with_capacity(body_string.len());
    let mut rest = body_string;
    while let Some(idx) = rest.find(needle) {
        let after_num_start = idx + needle.len();
        let after = &rest[after_num_start..];
        let digits_end = after.find(|c: char| !c.is_ascii_digit()).unwrap_or(after.len());
        if digits_end == 0 {
            // Bukan match: tulis sampai akhir needle dan lanjut — setara
            // regex yang gagal cocok di posisi ini.
            out.push_str(&rest[..after_num_start]);
            rest = after;
            continue;
        }
        let has_comma = after[digits_end..].starts_with(',');
        let remove_end = if has_comma { digits_end + 1 } else { digits_end };
        // Alternatif pertama regex mengambil trailing comma; alternatif
        // kedua (tanpa comma) hanya bila tidak ada comma. Bila bare match
        // di awal field didahului comma di luar match, pola asal
        // `,?"max_tokens"...` juga menelan comma mendahului — di sini
        // comma yang sudah tertulis di `out` dihapus bila remove tanpa
        // trailing comma dan karakter terakhir out adalah ','.
        if !has_comma && out.ends_with(',') {
            out.pop();
        }
        out.push_str(&rest[..idx]);
        rest = &after[remove_end..];
    }
    out.push_str(rest);
    out
}

// First-party Anthropic only. A custom gateway is not allowed to receive the
// billing/cch fingerprint just because its URL contains the Anthropic hostname.
pub fn is_official_anthropic_base(base_url: Option<&str>) -> bool {
    let raw = base_url.unwrap_or("").trim();
    if raw.is_empty() {
        return true;
    }
    let Some(rest) = raw.strip_prefix("https://") else {
        return false;
    };
    let host_port = rest.split('/').next().unwrap_or("");
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty() => (h, p),
        _ => (host_port, ""),
    };
    host == "api.anthropic.com" && (port.is_empty() || port == "443")
}

/// `ANTHROPIC_BETA_*` asal.
const ANTHROPIC_BETA_CLAUDE_CODE: &str = "claude-code-20250219";
const ANTHROPIC_BETA_OAUTH: &str = "oauth-2025-04-20";
const ANTHROPIC_BETA_CONTEXT_1M: &str = "context-1m-2025-08-07";
const ANTHROPIC_BETA_INTERLEAVED_THINKING: &str = "interleaved-thinking-2025-05-14";
const ANTHROPIC_BETA_REDACT_THINKING: &str = "redact-thinking-2026-02-12";
const ANTHROPIC_BETA_THINKING_TOKEN_COUNT: &str = "thinking-token-count-2026-05-13";
const ANTHROPIC_BETA_CONTEXT_MANAGEMENT: &str = "context-management-2025-06-27";
const ANTHROPIC_BETA_MID_CONVERSATION_SYSTEM: &str = "mid-conversation-system-2026-04-07";
const ANTHROPIC_BETA_MID_CONVERSATION_OUTPUT_CONFIG: &str = "mid-conversation-output-config-2026-07-01";
const ANTHROPIC_BETA_PER_TURN_CONTROL: &str = "per-turn-control-2026-07-01";
const ANTHROPIC_BETA_TIMING: &str = "timing-2026-09-09";
const ANTHROPIC_BETA_MID_CONVERSATION_TOOL_CHANGES: &str = "mid-conversation-tool-changes-2026-07-01";
const ANTHROPIC_BETA_INLINE_TOOLS: &str = "inline-tools-2026-09-15";
const ANTHROPIC_BETA_MID_CONVERSATION_CLEAR_AT: &str = "mid-conversation-system-clear-at-2026-08-21";
const ANTHROPIC_BETA_DANGEROUS_TOOL_USE: &str = "dangerous-tool-use-2026-09-03";
const ANTHROPIC_BETA_ADVISOR_TOOL: &str = "advisor-tool-2026-03-01";
const ANTHROPIC_BETA_ADVANCED_TOOL_USE: &str = "advanced-tool-use-2025-11-20";
const ANTHROPIC_BETA_EFFORT: &str = "effort-2025-11-24";
const ANTHROPIC_BETA_SERVER_SIDE_FALLBACK: &str = "server-side-fallback-2026-06-01";
const ANTHROPIC_BETA_FALLBACK_CREDIT: &str = "fallback-credit-2026-06-01";
const ANTHROPIC_BETA_STRUCTURED_OUTPUTS: &str = "structured-outputs-2025-12-15";
const ANTHROPIC_BETA_THINKING_DISPLAY_UPDATES: &str = "thinking-display-updates-2026-08-18";
const ANTHROPIC_BETA_THINKING_BINDING: &str = "thinking-binding-controls-2026-08-01";
const ANTHROPIC_BETA_THINKING_RESUMPTION: &str = "thinking-resumption-2026-07-17";
const ANTHROPIC_BETA_EXTENDED_CACHE_TTL: &str = "extended-cache-ttl-2025-04-11";
const ANTHROPIC_BETA_PROMPT_CACHING_EVICT: &str = "prompt-caching-evict-2026-05-12";
const ANTHROPIC_BETA_CACHE_DIAGNOSIS: &str = "cache-diagnosis-2026-04-07";
const ANTHROPIC_BETA_FAST_MODE: &str = "fast-mode-2026-02-01";
const ANTHROPIC_BETA_AFK_MODE: &str = "afk-mode-2026-01-31";

const CLAUDE_NATIVE_ENTRYPOINTS: &[&str] = &["cli", "sdk-cli", "sdk-ts", "claude-vscode"];
const MAX_CLAUDE_RATE_LIMIT_WINDOW_MS: u64 = 7 * 24 * 60 * 60 * 1000 + 60 * 60 * 1000;

fn split_beta_flags(value: Option<&str>) -> Vec<String> {
    value
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|flag| !flag.is_empty())
        .map(str::to_string)
        .collect()
}

fn canonical_model(model: &str) -> String {
    let lower = model.to_lowercase();
    let without_bracket = match lower.rfind('[') {
        Some(idx) if lower.ends_with(']') => &lower[..idx],
        _ => &lower,
    };
    without_bracket.rsplit('/').next().unwrap_or("").to_string()
}

fn is_heavy_agent_model(model: &str) -> bool {
    let canonical = canonical_model(model);
    canonical.starts_with("claude-opus") || canonical.starts_with("claude-sonnet")
}

fn should_drop_redact_thinking(body: Option<&Value>) -> bool {
    let display = body.and_then(|b| b.get("thinking")).and_then(|t| t.get("display")).and_then(Value::as_str);
    display == Some("summarized") || display == Some("updates")
}

// The mid-conversation-system beta is only meaningful when a role:"system"
// turn appears after the conversation has started. A leading system turn is
// the normal shape and needs no beta.
fn body_has_mid_conversation_system(body: Option<&Value>) -> bool {
    let Some(messages) = body.and_then(|b| b.get("messages")).and_then(Value::as_array) else {
        return false;
    };
    let mut saw_user = false;
    for message in messages {
        match message.get("role").and_then(Value::as_str) {
            Some("user") => saw_user = true,
            Some("system") if saw_user => return true,
            _ => {}
        }
    }
    false
}

fn body_has_message_output_config(body: Option<&Value>) -> bool {
    body.and_then(|b| b.get("messages"))
        .and_then(Value::as_array)
        .is_some_and(|messages| messages.iter().any(|m| m.is_object() && m.as_object().is_some_and(|o| o.contains_key("output_config"))))
}

fn body_has_clear_at(body: Option<&Value>) -> bool {
    let Some(messages) = body.and_then(|b| b.get("messages")).and_then(Value::as_array) else {
        return false;
    };
    messages.iter().any(|message| {
        message.get("clear_at").is_some_and(|v| !v.is_null())
            || message
                .get("content")
                .and_then(Value::as_array)
                .is_some_and(|blocks| blocks.iter().any(|b| b.get("clear_at").is_some_and(|v| !v.is_null())))
    })
}

fn body_has_structured_output(body: Option<&Value>) -> bool {
    let structured = body
        .and_then(|b| b.get("output_config"))
        .and_then(|o| o.get("format"))
        .and_then(|f| f.get("type"))
        .and_then(Value::as_str)
        == Some("json_schema");
    let response_format = body
        .and_then(|b| b.get("response_format"))
        .is_some_and(|v| v.is_object());
    structured || response_format
}

fn body_has_tool_type(body: Option<&Value>, predicate: &dyn Fn(&str, &str) -> bool) -> bool {
    body.and_then(|b| b.get("tools"))
        .and_then(Value::as_array)
        .is_some_and(|tools| {
            tools.iter().any(|tool| {
                let type_ = tool.get("type").and_then(Value::as_str).unwrap_or("").to_lowercase();
                let name = tool.get("name").and_then(Value::as_str).unwrap_or("").to_lowercase();
                predicate(&type_, &name)
            })
        })
}

fn body_has_1h_cache_ttl(body: Option<&Value>) -> bool {
    let has_ttl = |value: &Value| value.get("cache_control").and_then(|c| c.get("ttl")).and_then(Value::as_str) == Some("1h");
    if body
        .and_then(|b| b.get("system"))
        .and_then(Value::as_array)
        .is_some_and(|system| system.iter().any(has_ttl))
    {
        return true;
    }
    if body
        .and_then(|b| b.get("tools"))
        .and_then(Value::as_array)
        .is_some_and(|tools| tools.iter().any(has_ttl))
    {
        return true;
    }
    body.and_then(|b| b.get("messages"))
        .and_then(Value::as_array)
        .is_some_and(|messages| {
            messages.iter().any(|message| {
                message
                    .get("content")
                    .and_then(Value::as_array)
                    .is_some_and(|blocks| blocks.iter().any(has_ttl))
            })
        })
}

fn add_flag(flags: &mut Vec<String>, flag: &str) {
    if !flag.is_empty() && !flags.iter().any(|f| f == flag) {
        flags.push(flag.to_string());
    }
}

fn has_claude_user_id(body: Option<&Value>) -> bool {
    let Some(user_id) = body
        .and_then(|b| b.get("metadata"))
        .and_then(|m| m.get("user_id"))
        .and_then(Value::as_str)
    else {
        return false;
    };
    if user_id.trim().is_empty() {
        return false;
    }
    if user_id.starts_with('{') {
        return match serde_json::from_str::<Value>(user_id) {
            Ok(parsed) => parsed
                .get("session_id")
                .and_then(Value::as_str)
                .is_some_and(|sid| !sid.trim().is_empty()),
            Err(_) => false,
        };
    }
    user_id.to_lowercase().starts_with("claude:")
}

/// Hasil `detectClaudeCodeRequest` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct ClaudeCodeDetection {
    pub confirmed: bool,
    pub strong: bool,
    pub native: bool,
    pub entrypoint: String,
    pub has_claude_code_beta: bool,
    pub billing: bool,
    pub user_id: bool,
}

/**
 * Strong-signal Claude Code detection, mirroring the reference proxies:
 * X-App: cli + a real claude-cli/<version> (external, <entrypoint>) UA +
 * (claude-code beta or billing header) + metadata.user_id, with a native
 * entrypoint. Used only to decide fingerprint handling, never for auth.
 */
pub fn detect_claude_code_request(headers: Option<&Value>, body: Option<&Value>) -> ClaudeCodeDetection {
    let user_agent = header_value(headers, "user-agent");
    let entrypoint = parse_claude_cli_entrypoint(&user_agent);
    let x_app = header_value(headers, "x-app").trim().to_lowercase();
    let beta_flags = split_beta_flags(Some(&header_value(headers, "anthropic-beta")));
    let has_claude_code_beta = beta_flags.iter().any(|f| f == ANTHROPIC_BETA_CLAUDE_CODE);
    let billing = find_billing_text(body).is_some();
    let user_id = has_claude_user_id(body);
    let native = CLAUDE_NATIVE_ENTRYPOINTS.contains(&entrypoint.as_str());
    let strong = x_app == "cli" && !entrypoint.is_empty() && (has_claude_code_beta || billing);
    ClaudeCodeDetection {
        confirmed: strong && native && (user_id || billing),
        strong,
        native,
        entrypoint,
        has_claude_code_beta,
        billing,
        user_id,
    }
}

fn parse_claude_cli_entrypoint(user_agent: &str) -> String {
    // /claude-cli\/\d+\.\d+\.\d+\s+\(external,\s*([^,)]+)/i
    let lower = user_agent.to_lowercase();
    let Some(start) = lower.find("claude-cli/") else {
        return String::new();
    };
    let rest = &user_agent[start + "claude-cli/".len()..];
    let mut chars = rest.char_indices();
    let mut groups = 0;
    let mut idx = 0usize;
    while let Some((i, c)) = chars.next() {
        if c.is_ascii_digit() {
            continue;
        }
        if c == '.' && groups < 2 {
            groups += 1;
            continue;
        }
        idx = i;
        break;
    }
    if groups != 2 {
        return String::new();
    }
    let after_version = &rest[idx..];
    let after_version = after_version.trim_start();
    let Some(after_external) = after_version.strip_prefix("(external,") else {
        return String::new();
    };
    let after_external = after_external.trim_start();
    let end = after_external.find([',', ')']).unwrap_or(after_external.len());
    after_external[..end].trim().to_string()
}

/// `mapStainlessOs` asal (`providers/shared.js:9-17`) — lihat doc modul.
pub fn map_stainless_os() -> String {
    match std::env::consts::OS {
        "macos" => "MacOS".to_string(),
        "windows" => "Windows".to_string(),
        "linux" => "Linux".to_string(),
        "freebsd" => "FreeBSD".to_string(),
        other => format!("Other::{other}"),
    }
}

/// `mapStainlessArch` asal (`providers/shared.js:19-25`) — lihat doc modul.
pub fn map_stainless_arch() -> String {
    match std::env::consts::ARCH {
        "x86_64" => "x64".to_string(),
        "aarch64" => "arm64".to_string(),
        "x86" => "x86".to_string(),
        other => format!("other::{other}"),
    }
}

pub fn apply_claude_fingerprint_headers(headers: &mut Map<String, Value>, credentials: Option<&Value>, body: Option<&Value>) {
    if headers.is_empty() && credentials.is_none() && body.is_none() {
        return;
    }
    set_header(headers, "X-Stainless-Arch", &map_stainless_arch());
    set_header(headers, "X-Stainless-Os", &map_stainless_os());
    let raw_headers = credentials.and_then(|c| c.get("rawHeaders"));
    if !detect_claude_code_request(raw_headers, body).confirmed {
        return;
    }
    for name in CLAUDE_REQUEST_HEADER_NAMES {
        let value = header_value(raw_headers, name);
        if !value.is_empty() {
            set_header(headers, name, &value);
        }
    }
}

fn is_thinking_active(body: Option<&Value>) -> bool {
    matches!(
        body.and_then(|b| b.get("thinking")).and_then(|t| t.get("type")).and_then(Value::as_str),
        Some("enabled") | Some("adaptive")
    )
}

fn is_forced_tool_choice(tool_choice: Option<&Value>) -> bool {
    match tool_choice {
        Some(Value::String(s)) => s == "any",
        Some(obj) => {
            obj.get("type").and_then(Value::as_str) == Some("any")
                || obj.get("type").and_then(Value::as_str) == Some("tool")
        }
        _ => false,
    }
}

fn auto_tool_choice(tool_choice: Option<&Value>) -> Value {
    let mut map = Map::new();
    map.insert("type".to_string(), Value::String("auto".to_string()));
    if let Some(disable_parallel) = tool_choice.and_then(|t| t.get("disable_parallel_tool_use")).filter(|v| !v.is_null()) {
        map.insert("disable_parallel_tool_use".to_string(), disable_parallel.clone());
    }
    Value::Object(map)
}

/**
 * Drop the parameter combinations Anthropic answers with HTTP 400:
 * - forced tool_choice while thinking is on (models that cannot turn thinking
 *   off fall back to auto tool choice, the rest lose thinking for this turn)
 * - top_k: deprecated on current Claude models and never sent by Claude Code
 * - top_p below 0.95 while thinking is on, or next to temperature
 */
pub fn sanitize_claude_request_params(body: &Value, provider: &str) -> Value {
    if !body.is_object() {
        return body.clone();
    }
    let model = body.get("model").and_then(Value::as_str).unwrap_or("");
    let caps = get_capabilities_for_model(Some(provider), model);
    let mut result = body.clone();
    let mut edited = false;
    fn edit<'a>(result: &'a mut Value, edited: &mut bool) -> &'a mut Map<String, Value> {
        *edited = true;
        result.as_object_mut().expect("object body")
    }

    if is_forced_tool_choice(body.get("tool_choice"))
        && (caps.forced_tool_choice == Some(false) || is_thinking_active(Some(body)))
    {
        if caps.forced_tool_choice == Some(false) || !caps.thinking_can_disable {
            let replacement = auto_tool_choice(body.get("tool_choice"));
            edit(&mut result, &mut edited).insert("tool_choice".to_string(), replacement);
        } else {
            edit(&mut result, &mut edited).remove("thinking");
            if let Some(output_config) = body.get("output_config").filter(|v| v.is_object()) {
                if output_config.get("effort").is_some() {
                    let mut rest = output_config.as_object().cloned().unwrap_or_default();
                    rest.remove("effort");
                    if result.as_object_mut().is_some() {
                        if rest.is_empty() {
                            if let Some(obj) = result.as_object_mut() {
                                obj.remove("output_config");
                            }
                        } else if let Some(obj) = result.as_object_mut() {
                            obj.insert("output_config".to_string(), Value::Object(rest));
                        }
                    }
                }
            }
        }
    }

    if result.get("top_k").is_some() {
        edit(&mut result, &mut edited).remove("top_k");
    }
    if result.get("top_p").is_some() {
        let top_p = result.get("top_p").and_then(Value::as_f64);
        let low_top_p = top_p.is_none() || top_p.is_some_and(|v| v < 0.95);
        if (is_thinking_active(Some(&result)) && low_top_p) || result.get("temperature").is_some() {
            edit(&mut result, &mut edited).remove("top_p");
        }
    }
    let _ = edited;
    result
}

pub fn finalize_claude_request(body: &Value, provider: &str, config_format: &str, credentials: Option<&Value>) -> Value {
    if !body.is_object() || config_format != "claude" {
        return body.clone();
    }
    if provider != "claude" && !provider.starts_with("anthropic-compatible-") {
        return body.clone();
    }

    let base_url = credentials
        .and_then(|c| c.get("runtimeTransport"))
        .and_then(|t| t.get("baseUrl"))
        .and_then(Value::as_str)
        .or_else(|| {
            credentials
                .and_then(|c| c.get("providerSpecificData"))
                .and_then(|d| d.get("baseUrl"))
                .and_then(Value::as_str)
        })
        .unwrap_or("");
    let official_anthropic = provider == "claude" || is_official_anthropic_base(Some(base_url));
    if !official_anthropic {
        return strip_billing_header(body);
    }

    let sanitized = sanitize_claude_request_params(body, provider);
    if !is_claude_oauth_token(credentials) {
        return sanitized;
    }

    // Rebuild the client's own billing line and identity so cc_version,
    // cc_entrypoint and metadata.user_id always match the gateway fingerprint.
    let stripped = strip_billing_header(&sanitized);
    let with_identity_prompt = ensure_claude_identity_prompt(&stripped);
    let with_identity = rebuild_claude_user_id(&with_identity_prompt, credentials);
    sign_claude_body(&ensure_billing_header(&with_identity, None, None))
}

pub fn apply_claude_request_headers(
    headers: &mut Map<String, Value>,
    provider: &str,
    model: Option<&str>,
    body: Option<&Value>,
    credentials: Option<&Value>,
) {
    let is_claude_model = model.is_some_and(|m| m.starts_with("claude-"));
    if model.is_none()
        || (provider != "claude" && !(provider.starts_with("anthropic-compatible-") && is_claude_model))
    {
        return;
    }
    let model = model.unwrap();

    let client_beta = credentials
        .and_then(|c| c.get("rawHeaders"))
        .and_then(|h| header_value(Some(h), "anthropic-beta").into())
        .map(|s: String| if s.is_empty() { None } else { Some(s) })
        .unwrap_or(None);
    let cred_str = |key: &str| credentials.and_then(|c| c.get(key)).and_then(Value::as_str).unwrap_or("");
    let oauth = cred_str("accessToken").contains("sk-ant-oat") || cred_str("apiKey").contains("sk-ant-oat");
    let base_url = credentials
        .and_then(|c| c.get("runtimeTransport"))
        .and_then(|t| t.get("baseUrl"))
        .and_then(Value::as_str)
        .or_else(|| {
            credentials
                .and_then(|c| c.get("providerSpecificData"))
                .and_then(|d| d.get("baseUrl"))
                .and_then(Value::as_str)
        })
        .unwrap_or("");
    let official_anthropic = provider == "claude" || is_official_anthropic_base(Some(base_url));
    if official_anthropic {
        // Claude Code 2.1.337 sends application/json even for stream:true requests;
        // Anthropic selects SSE from the body, not from Accept.
        set_header(headers, "Accept", "application/json");
        set_header(headers, "Accept-Encoding", "gzip, deflate, br, zstd");
    }
    let beta = select_claude_beta(
        model,
        body,
        SelectClaudeBetaOptions {
            oauth,
            client_beta: client_beta.as_deref(),
            raw_headers: credentials.and_then(|c| c.get("rawHeaders")),
            first_party: provider == "claude",
        },
    );
    set_header(headers, "Anthropic-Beta", &beta);
    if provider == "claude" {
        apply_claude_fingerprint_headers(headers, credentials, body);
    }
}

/// Opsi `selectClaudeBeta(model, body, options)` asal.
#[derive(Debug, Default)]
pub struct SelectClaudeBetaOptions<'a> {
    pub oauth: bool,
    pub client_beta: Option<&'a str>,
    pub raw_headers: Option<&'a Value>,
    pub first_party: bool,
}

/**
 * Build the Anthropic-Beta header per request, matching the current Claude Code
 * wire shape instead of sending one static superset. A confirmed native client
 * owns its own beta list; body-derived flags it cannot know about are still
 * added. Translated clients get the assembled profile.
 */
pub fn select_claude_beta(model: &str, body: Option<&Value>, options: SelectClaudeBetaOptions) -> String {
    let confirmed_native = detect_claude_code_request(options.raw_headers, body).confirmed;
    let requested = split_beta_flags(options.client_beta);
    let mut flags: Vec<String> = if confirmed_native && !requested.is_empty() {
        requested
            .iter()
            .filter(|flag| flag.as_str() != ANTHROPIC_BETA_REDACT_THINKING || !should_drop_redact_thinking(body))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    if confirmed_native && options.oauth && !flags.iter().any(|f| f == ANTHROPIC_BETA_OAUTH) {
        let index = flags.iter().position(|f| f == ANTHROPIC_BETA_CLAUDE_CODE);
        let insert_at = index.map(|i| i + 1).unwrap_or(0);
        flags.insert(insert_at, ANTHROPIC_BETA_OAUTH.to_string());
    }

    let heavy = is_heavy_agent_model(model);
    let thinking_disabled = body.and_then(|b| b.get("thinking")).and_then(|t| t.get("type")).and_then(Value::as_str) == Some("disabled");
    let mid_conversation = body_has_mid_conversation_system(body)
        || requested.iter().any(|f| f == ANTHROPIC_BETA_MID_CONVERSATION_SYSTEM);
    let sonnet5 = {
        let canonical = canonical_model(model);
        canonical == "claude-sonnet-5" || canonical.starts_with("claude-sonnet-5-")
    };

    add_flag(&mut flags, ANTHROPIC_BETA_CLAUDE_CODE);
    if options.oauth {
        add_flag(&mut flags, ANTHROPIC_BETA_OAUTH);
    }
    if requested.iter().any(|f| f == ANTHROPIC_BETA_CONTEXT_1M) || model.to_lowercase().contains("[1m]") {
        add_flag(&mut flags, ANTHROPIC_BETA_CONTEXT_1M);
    }
    add_flag(&mut flags, ANTHROPIC_BETA_INTERLEAVED_THINKING);
    add_flag(&mut flags, ANTHROPIC_BETA_THINKING_TOKEN_COUNT);
    add_flag(&mut flags, ANTHROPIC_BETA_CONTEXT_MANAGEMENT);

    if mid_conversation {
        add_flag(&mut flags, ANTHROPIC_BETA_MID_CONVERSATION_SYSTEM);
    }
    if !sonnet5 && ((options.first_party && heavy) || mid_conversation) {
        add_flag(&mut flags, ANTHROPIC_BETA_MID_CONVERSATION_TOOL_CHANGES);
    }
    if requested.iter().any(|f| f == ANTHROPIC_BETA_MID_CONVERSATION_OUTPUT_CONFIG) || body_has_message_output_config(body) {
        add_flag(&mut flags, ANTHROPIC_BETA_MID_CONVERSATION_OUTPUT_CONFIG);
    }
    let canonical = canonical_model(model);
    if canonical == "claude-opus-5-5" || canonical.contains("fable-5-1") || requested.iter().any(|f| f == ANTHROPIC_BETA_PER_TURN_CONTROL) {
        add_flag(&mut flags, ANTHROPIC_BETA_PER_TURN_CONTROL);
    }
    if requested.iter().any(|f| f == ANTHROPIC_BETA_TIMING) {
        add_flag(&mut flags, ANTHROPIC_BETA_TIMING);
    }
    if requested.iter().any(|f| f == ANTHROPIC_BETA_INLINE_TOOLS) || (options.first_party && heavy) {
        add_flag(&mut flags, ANTHROPIC_BETA_INLINE_TOOLS);
    }
    if requested.iter().any(|f| f == ANTHROPIC_BETA_ADVISOR_TOOL)
        || (options.first_party && heavy)
        || body_has_tool_type(body, &|type_, name| type_.starts_with("advisor_") || name.starts_with("advisor_"))
    {
        add_flag(&mut flags, ANTHROPIC_BETA_ADVISOR_TOOL);
    }
    if requested.iter().any(|f| f == ANTHROPIC_BETA_ADVANCED_TOOL_USE)
        || body_has_tool_type(body, &|type_, name| type_.contains("tool_search") || name.contains("tool_search"))
    {
        add_flag(&mut flags, ANTHROPIC_BETA_ADVANCED_TOOL_USE);
    }
    if heavy {
        add_flag(&mut flags, ANTHROPIC_BETA_ADVANCED_TOOL_USE);
    }
    if requested.iter().any(|f| f == ANTHROPIC_BETA_MID_CONVERSATION_CLEAR_AT) || body_has_clear_at(body) {
        add_flag(&mut flags, ANTHROPIC_BETA_MID_CONVERSATION_CLEAR_AT);
    }
    if requested.iter().any(|f| f == ANTHROPIC_BETA_DANGEROUS_TOOL_USE) || body.is_some_and(|b| b.get("safeguards").is_some_and(|v| !v.is_null())) {
        add_flag(&mut flags, ANTHROPIC_BETA_DANGEROUS_TOOL_USE);
    }
    if heavy {
        add_flag(&mut flags, ANTHROPIC_BETA_EFFORT);
    }
    if requested.iter().any(|f| f == ANTHROPIC_BETA_SERVER_SIDE_FALLBACK) || body.is_some_and(|b| b.get("fallbacks").is_some_and(|v| !v.is_null())) {
        add_flag(&mut flags, ANTHROPIC_BETA_SERVER_SIDE_FALLBACK);
    }
    if requested.iter().any(|f| f == ANTHROPIC_BETA_FALLBACK_CREDIT)
        || body.is_some_and(|b| b.get("fallback_credit_token").is_some_and(|v| !v.is_null()))
        || (options.oauth && body.is_some_and(|b| b.get("fallbacks").is_some_and(|v| !v.is_null())))
    {
        add_flag(&mut flags, ANTHROPIC_BETA_FALLBACK_CREDIT);
    }
    if requested.iter().any(|f| f == ANTHROPIC_BETA_STRUCTURED_OUTPUTS) || body_has_structured_output(body) {
        add_flag(&mut flags, ANTHROPIC_BETA_STRUCTURED_OUTPUTS);
    }
    if requested.iter().any(|f| f == ANTHROPIC_BETA_THINKING_BINDING)
        || body.and_then(|b| b.get("thinking")).and_then(|t| t.get("block_binding")).is_some_and(|v| !v.is_null())
    {
        add_flag(&mut flags, ANTHROPIC_BETA_THINKING_BINDING);
    }
    if !thinking_disabled
        && (requested.iter().any(|f| f == ANTHROPIC_BETA_THINKING_DISPLAY_UPDATES)
            || body.and_then(|b| b.get("thinking")).and_then(|t| t.get("display")).and_then(Value::as_str) == Some("updates"))
    {
        add_flag(&mut flags, ANTHROPIC_BETA_THINKING_DISPLAY_UPDATES);
    }
    if requested.iter().any(|f| f == ANTHROPIC_BETA_THINKING_RESUMPTION) {
        add_flag(&mut flags, ANTHROPIC_BETA_THINKING_RESUMPTION);
    }
    if requested.iter().any(|f| f == ANTHROPIC_BETA_FAST_MODE)
        || body.and_then(|b| b.get("speed")).and_then(Value::as_str) == Some("fast")
    {
        add_flag(&mut flags, ANTHROPIC_BETA_FAST_MODE);
    }
    if requested.iter().any(|f| f == ANTHROPIC_BETA_AFK_MODE) {
        add_flag(&mut flags, ANTHROPIC_BETA_AFK_MODE);
    }
    if options.oauth || requested.iter().any(|f| f == ANTHROPIC_BETA_EXTENDED_CACHE_TTL) || body_has_1h_cache_ttl(body) {
        add_flag(&mut flags, ANTHROPIC_BETA_EXTENDED_CACHE_TTL);
    }
    if requested.iter().any(|f| f == ANTHROPIC_BETA_PROMPT_CACHING_EVICT) || body.is_some_and(|b| b.get("evict_on_complete").is_some_and(|v| !v.is_null())) {
        add_flag(&mut flags, ANTHROPIC_BETA_PROMPT_CACHING_EVICT);
    }
    if requested.iter().any(|f| f == ANTHROPIC_BETA_CACHE_DIAGNOSIS) || body.is_some_and(|b| b.get("diagnostics").is_some_and(|v| !v.is_null())) {
        add_flag(&mut flags, ANTHROPIC_BETA_CACHE_DIAGNOSIS);
    }

    // Newer clients can ship betas this profile does not know yet; forward them.
    for flag in &requested {
        add_flag(&mut flags, flag);
    }
    flags.join(",")
}

/// Hasil `isUnifiedRateLimitRejection(headers)` asal.
pub fn is_unified_rate_limit_rejection(headers: Option<&Value>) -> bool {
    let status = header_value(headers, "anthropic-ratelimit-unified-status").trim().to_lowercase();
    let status_5h = header_value(headers, "anthropic-ratelimit-unified-5h-status").trim().to_lowercase();
    let status_7d = header_value(headers, "anthropic-ratelimit-unified-7d-status").trim().to_lowercase();
    if status_5h == "rejected" || status_7d == "rejected" {
        return true;
    }
    if status != "rejected" {
        return false;
    }

    // An overage-only or Fable-only rejection does not describe the shared
    // subscription window. When both shared windows are explicitly allowed, the
    // credential is healthy for ordinary traffic and must not be cooled down.
    let status_7d_oi = header_value(headers, "anthropic-ratelimit-unified-7d_oi-status").trim().to_lowercase();
    let overage_status = header_value(headers, "anthropic-ratelimit-unified-overage-status").trim().to_lowercase();
    let overage_disabled_reason = header_value(headers, "anthropic-ratelimit-unified-overage-disabled-reason").trim().to_string();
    let representative_claim = header_value(headers, "anthropic-ratelimit-unified-representative-claim").trim().to_lowercase();
    let overage_rejected = status_7d_oi == "rejected"
        || overage_status == "rejected"
        || !overage_disabled_reason.is_empty()
        || representative_claim.contains("overage");
    let shared_allowed = |value: &str| value == "allowed" || value == "allowed_warning";
    if overage_rejected && shared_allowed(&status_5h) && shared_allowed(&status_7d) {
        return false;
    }

    true
}

fn parse_reset_value(raw: &str) -> Option<i64> {
    let value = raw.trim();
    if value.is_empty() {
        return None;
    }
    if value.chars().all(|c| c.is_ascii_digit() || c == '.') && value.matches('.').count() <= 1 {
        if let Ok(numeric) = value.parse::<f64>() {
            // Small values are relative seconds; large values are Unix seconds.
            return Some(if numeric < 1_000_000_000.0 {
                now_ms_i64() + (numeric * 1000.0) as i64
            } else {
                (numeric * 1000.0) as i64
            });
        }
        return None;
    }
    parse_iso_or_rfc2822_ms(value)
}

fn now_ms_i64() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// `Date.parse(value)` asal — menerima ISO-8601 dan format tanggal umum.
/// chrono sudah ada di Cargo.toml.
fn parse_iso_or_rfc2822_ms(value: &str) -> Option<i64> {
    use chrono::DateTime;
    if let Ok(dt) = DateTime::parse_from_rfc3339(value) {
        return Some(dt.timestamp_millis());
    }
    if let Ok(dt) = DateTime::parse_from_rfc2822(value) {
        return Some(dt.timestamp_millis());
    }
    // Bentuk tanpa zona waktu (JS `Date.parse` menafsirkan sebagai waktu
    // lokal; di sini UTC — server target berjalan UTC).
    for fmt in ["%Y-%m-%dT%H:%M:%S%.fZ", "%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d"] {
        if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(value, fmt).or_else(|_| {
            chrono::NaiveDate::parse_from_str(value, fmt).map(|d| d.and_hms_opt(0, 0, 0).unwrap())
        }) {
            return Some(dt.and_utc().timestamp_millis());
        }
    }
    None
}

/// `parseClaudeResetMs(headers)` asal.
pub fn parse_claude_reset_ms(headers: Option<&Value>) -> Option<i64> {
    if !is_unified_rate_limit_rejection(headers) {
        return None;
    }
    let now = now_ms_i64();
    let mut candidates: Vec<i64> = Vec::new();
    let mut add = |raw: String| {
        if let Some(value) = parse_reset_value(&raw) {
            if value > now {
                candidates.push(value);
            }
        }
    };

    add(header_value(headers, "retry-after"));
    if header_value(headers, "anthropic-ratelimit-unified-5h-status").trim().to_lowercase() == "rejected" {
        add(header_value(headers, "anthropic-ratelimit-unified-5h-reset"));
    }
    if header_value(headers, "anthropic-ratelimit-unified-7d-status").trim().to_lowercase() == "rejected" {
        add(header_value(headers, "anthropic-ratelimit-unified-7d-reset"));
    }
    if header_value(headers, "anthropic-ratelimit-unified-7d_oi-status").trim().to_lowercase() == "rejected" {
        add(header_value(headers, "anthropic-ratelimit-unified-7d_oi-reset"));
    }
    add(header_value(headers, "anthropic-ratelimit-unified-reset"));

    if candidates.is_empty() {
        return None;
    }
    let min_candidate = *candidates.iter().min().unwrap();
    Some(min_candidate.min(now + MAX_CLAUDE_RATE_LIMIT_WINDOW_MS as i64))
}

/// Hasil `classifyClaudeError(status, errorText, headers)` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct ClaudeErrorClassification {
    pub request_scoped: bool,
    pub error_scope: String,
    pub resets_at_ms: Option<i64>,
    pub cooldown_ms: Option<u64>,
}

/**
 * Classify a Claude upstream failure so the account loop can tell a healthy
 * credential from a shared-quota rejection. Returns null when the error is not
 * Claude-specific and should follow the generic fallback rules.
 */
pub fn classify_claude_error(status: u16, error_text: Option<&Value>, headers: Option<&Value>) -> Option<ClaudeErrorClassification> {
    let text = match error_text {
        Some(Value::String(s)) => s.clone(),
        Some(other) => serde_json::to_string(other).unwrap_or_default(),
        None => String::new(),
    };
    let lower = text.to_lowercase();

    if status == 502
        && ["ECONNRESET", "EPIPE", "UND_ERR_SOCKET", "UND_ERR_CONNECT_TIMEOUT", "ETIMEDOUT", "socket hang up", "other side closed", "did not send response headers"]
            .iter()
            .any(|marker| lower.contains(&marker.to_lowercase()))
    {
        return Some(ClaudeErrorClassification {
            request_scoped: true,
            error_scope: "transport".to_string(),
            resets_at_ms: None,
            cooldown_ms: None,
        });
    }
    if status != 429 {
        return None;
    }

    if is_unified_rate_limit_rejection(headers) {
        let resets_at_ms = parse_claude_reset_ms(headers);
        let cooldown_ms = match resets_at_ms {
            Some(resets) => (resets - now_ms_i64()).max(1000) as u64,
            None => TRANSIENT_COOLDOWN_MS,
        };
        return Some(ClaudeErrorClassification {
            request_scoped: false,
            error_scope: "quota".to_string(),
            resets_at_ms,
            cooldown_ms: Some(cooldown_ms),
        });
    }

    let entitlement = lower.contains("fast request rejected")
        || (lower.contains("fast") && (lower.contains("usage credits") || lower.contains("credits are required")));
    Some(ClaudeErrorClassification {
        request_scoped: true,
        error_scope: if entitlement { "entitlement".to_string() } else { "model".to_string() },
        resets_at_ms: None,
        cooldown_ms: None,
    })
}

// Generate the billing header expected from current Claude Code clients.
// x-anthropic-billing-header: cc_version=<ver>.<build>; cc_entrypoint=<entrypoint>; cch=00000;
fn generate_billing_header(payload: Option<&Value>, entrypoint: Option<&str>, version: Option<&str>) -> String {
    let cli_version = version.map(str::to_string).unwrap_or_else(get_claude_cli_version);
    let build_hash = compute_build_hash(&extract_first_user_message_text(payload), &cli_version);
    format!(
        "{} cc_version={}.{}; cc_entrypoint={}; cch={};",
        BILLING_PREFIX,
        cli_version,
        build_hash,
        entrypoint.unwrap_or(CC_ENTRYPOINT),
        CCH_PLACEHOLDER
    )
}

pub fn ensure_billing_header(body: &Value, entrypoint: Option<&str>, version: Option<&str>) -> Value {
    if !body.is_object() || find_billing_text(Some(body)).is_some() {
        return body.clone();
    }
    let billing = json!({"type": "text", "text": generate_billing_header(Some(body), entrypoint, version)});
    let mut result = body.as_object().cloned().unwrap_or_default();
    match result.get("system").cloned() {
        Some(Value::Array(mut system)) => {
            system.insert(0, billing);
            result.insert("system".to_string(), Value::Array(system));
        }
        Some(Value::String(system)) => {
            result.insert(
                "system".to_string(),
                Value::Array(vec![billing, json!({"type": "text", "text": system})]),
            );
        }
        _ => {
            result.insert("system".to_string(), Value::Array(vec![billing]));
        }
    }
    Value::Object(result)
}

pub fn strip_billing_header(body: &Value) -> Value {
    if !body.is_object() {
        return body.clone();
    }
    let mut changed = false;
    let mut result = body.as_object().cloned().unwrap_or_default();
    match result.get("system").cloned() {
        Some(Value::Array(system)) => {
            let kept: Vec<Value> = system
                .iter()
                .filter(|block| !is_billing_text(block.get("text").and_then(Value::as_str)))
                .cloned()
                .collect();
            if kept.len() != system.len() {
                changed = true;
                if kept.is_empty() {
                    result.remove("system");
                } else {
                    result.insert("system".to_string(), Value::Array(kept));
                }
            }
        }
        Some(Value::String(system)) => {
            if is_billing_text(Some(&system)) {
                result.remove("system");
                changed = true;
            }
        }
        _ => {}
    }
    if is_billing_text(result.get("x-anthropic-billing-header").and_then(Value::as_str)) {
        result.remove("x-anthropic-billing-header");
        changed = true;
    }
    if changed {
        Value::Object(result)
    } else {
        body.clone()
    }
}

// Replace the cch placeholder with the value computed over the final body.
// Only the billing header's own cch is touched; user text that looks like
// cch=xxxxx; is left alone.
pub fn sign_claude_body(body: &Value) -> Value {
    let Some(billing) = find_billing_text(Some(body)) else {
        return body.clone();
    };

    let placeholder = replace_cch_placeholder(&billing, CCH_PLACEHOLDER);
    let mut with_placeholder = placeholder.clone();
    if !with_placeholder.contains(&format!("cch={CCH_PLACEHOLDER};")) {
        match find_entrypoint_segment(&with_placeholder) {
            Some(segment) => {
                with_placeholder = with_placeholder.replacen(&segment, &format!("{segment} cch={CCH_PLACEHOLDER};"), 1);
            }
            None => return body.clone(),
        }
    }

    let mut result = body.clone();
    set_billing_text(&mut result, &with_placeholder);
    let cch = compute_cch(&serde_json::to_string(&result).unwrap_or_default());
    set_billing_text(&mut result, &with_placeholder.replace(&format!("cch={CCH_PLACEHOLDER};"), &format!("cch={cch};")));
    result
}

fn replace_cch_placeholder(text: &str, placeholder: &str) -> String {
    // /\bcch=[0-9a-f]{5};/ -> cch=<placeholder>;
    let Some(start) = text.find("cch=") else {
        return text.to_string();
    };
    let mut idx = start + 4;
    let bytes = text.as_bytes();
    let hex_start = idx;
    while idx < bytes.len() && bytes[idx].is_ascii_hexdigit() {
        idx += 1;
    }
    if idx - hex_start == 5 && bytes.get(idx) == Some(&b';') {
        // \b sebelum cch: karakter sebelumnya bukan word char (atau awal).
        let before_ok = start == 0 || !(text.as_bytes()[start - 1].is_ascii_alphanumeric() || text.as_bytes()[start - 1] == b'_');
        if before_ok {
            return format!("{}cch={};{}", &text[..start], placeholder, &text[idx + 1..]);
        }
    }
    text.to_string()
}

fn find_entrypoint_segment(text: &str) -> Option<String> {
    // /cc_entrypoint=[^;]+;/ — segmen sampai ';' pertama setelah nilai.
    let start = text.find("cc_entrypoint=")?;
    let semi = text[start..].find(';')?;
    Some(text[start..start + semi + 1].to_string())
}

// Derive a deterministic UUID-v4-shaped string from a seed (stable per account)
fn derive_uuid(seed: &str) -> String {
    let digest = Sha256::digest(seed.as_bytes());
    let h: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    let variant = ((u8::from_str_radix(&h[16..17], 16).unwrap_or(0) & 0x3) | 0x8) as u64;
    format!(
        "{}-{}-4{}-{:x}{}-{}",
        &h[0..8],
        &h[8..12],
        &h[13..16],
        variant,
        &h[17..20],
        &h[20..32]
    )
}

fn random_hex_bytes(byte_len: usize) -> String {
    let mut buf = vec![0u8; byte_len];
    let _ = getrandom::fill(&mut buf);
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

fn random_uuid() -> String {
    format!("{:#x}", uuid::Uuid::new_v4().as_u128()).trim_start_matches("0x").to_string()
}

// Generate fake user ID in the current Claude Code JSON format:
// {"device_id":"<64hex>","account_uuid":"<uuid>","session_id":"<uuid>"}
// Placeholder only: finalizeClaudeRequest rebuilds it from the connection identity.
fn generate_fake_user_id(session_id: Option<&str>, api_key: Option<&str>) -> String {
    let device_id = match api_key {
        Some(key) if !key.is_empty() => {
            let digest = Sha256::digest(format!("device:{key}").as_bytes());
            digest.iter().map(|b| format!("{b:02x}")).collect::<String>()
        }
        _ => random_hex_bytes(32),
    };
    let account_uuid = match api_key {
        Some(key) if !key.is_empty() => derive_uuid(&format!("account:{key}")),
        _ => uuid::Uuid::new_v4().to_string(),
    };
    let clean_session_id = session_id.map(|s| s.to_lowercase().strip_prefix("claude:").unwrap_or(s).trim().to_string());
    let session_uuid = match clean_session_id {
        Some(s) if !s.is_empty() => s,
        _ => uuid::Uuid::new_v4().to_string(),
    };
    format!("{{\"device_id\":\"{device_id}\",\"account_uuid\":\"{account_uuid}\",\"session_id\":\"{session_uuid}\"}}")
}

fn is_claude_oauth_token(credentials: Option<&Value>) -> bool {
    let token = credentials
        .and_then(|c| c.get("accessToken"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| credentials.and_then(|c| c.get("apiKey")).and_then(Value::as_str).unwrap_or("").into());
    let token = token.unwrap_or("");
    token.contains("sk-ant-oat")
}

// OAuth requests that end on api.anthropic.com and therefore carry the CLI identity.
pub fn needs_claude_identity(provider: &str, config_format: &str, credentials: Option<&Value>) -> bool {
    if config_format != "claude" || !is_claude_oauth_token(credentials) {
        return false;
    }
    if provider == "claude" {
        return true;
    }
    if !provider.starts_with("anthropic-compatible-") {
        return false;
    }
    let base_url = credentials
        .and_then(|c| c.get("runtimeTransport"))
        .and_then(|t| t.get("baseUrl"))
        .and_then(Value::as_str)
        .or_else(|| {
            credentials
                .and_then(|c| c.get("providerSpecificData"))
                .and_then(|d| d.get("baseUrl"))
                .and_then(Value::as_str)
        })
        .unwrap_or("");
    is_official_anthropic_base(Some(base_url))
}

async fn fetch_claude_account_uuid(
    access_token: &str,
    proxy_options: Option<&crate::open_sse_utils_proxy_fetch::ProxyOptions>,
) -> Option<String> {
    let profile_url = by_id("claude")
        .and_then(|p| p.jget(&["usage", "profileUrl"]))
        .and_then(|v| v.as_str())?;
    let fetch_options = crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions {
        method: Some("GET".to_string()),
        headers: crate::open_sse_executors::base::Headers(vec![
            ("Authorization".to_string(), format!("Bearer {access_token}")),
            ("Accept".to_string(), "application/json".to_string()),
            ("anthropic-beta".to_string(), "oauth-2025-04-20".to_string()),
            ("anthropic-version".to_string(), "2023-06-01".to_string()),
            (
                "User-Agent".to_string(),
                format!("claude-cli/{} (external, {})", get_claude_cli_version(), CC_ENTRYPOINT),
            ),
        ]),
        body: None,
        ..Default::default()
    };
    let response = tokio::time::timeout(
        Duration::from_millis(ACCOUNT_IDENTITY_TIMEOUT_MS),
        crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(profile_url, &fetch_options, proxy_options),
    )
    .await
    .ok()?
    .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let profile = response.json::<Value>().await.ok()?;
    let uuid = profile.get("account")?.get("uuid")?.as_str()?;
    // `/^[0-9a-f-]{36}$/i` asal: panjang 36, hanya hex/dash (posisi dash bebas
    // seperti regex asal, bukan validasi UUID strict).
    if uuid.len() == 36 && uuid.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        Some(uuid.to_string())
    } else {
        None
    }
}

/**
 * Resolve the real account uuid for an OAuth connection before the request is
 * built. Never throws: a failed lookup leaves the stable per-connection
 * fallback in place and is retried later.
 */
pub async fn ensure_claude_account_identity(
    credentials: Option<&Value>,
    proxy_options: Option<&crate::open_sse_utils_proxy_fetch::ProxyOptions>,
) {
    let Some(connection_id) = credentials.and_then(|c| c.get("connectionId")).and_then(Value::as_str) else {
        return;
    };
    let Some(access_token) = credentials.and_then(|c| c.get("accessToken")).and_then(Value::as_str) else {
        return;
    };
    if !access_token.contains("sk-ant-oat") {
        return;
    }

    let now = Instant::now();
    let cached = {
        let cache = account_identity_cache().lock().unwrap_or_else(|e| e.into_inner());
        cache.get(connection_id).cloned()
    };
    if cached.as_ref().is_some_and(|c| c.pending) {
        return;
    }
    if let Some(cached) = &cached {
        if cached.uuid.is_some() && now.duration_since(cached.fetched_at) < Duration::from_millis(ACCOUNT_IDENTITY_TTL_MS) {
            return;
        }
        if cached.uuid.is_none() && now.duration_since(cached.fetched_at) < Duration::from_millis(ACCOUNT_IDENTITY_RETRY_MS) {
            return;
        }
    }

    {
        let mut cache = account_identity_cache().lock().unwrap_or_else(|e| e.into_inner());
        cache.insert(
            connection_id.to_string(),
            AccountIdentityEntry {
                uuid: cached.as_ref().and_then(|c| c.uuid.clone()),
                fetched_at: cached.map(|c| c.fetched_at).unwrap_or(now),
                pending: true,
            },
        );
    }

    let uuid = fetch_claude_account_uuid(access_token, proxy_options).await;
    {
        let mut cache = account_identity_cache().lock().unwrap_or_else(|e| e.into_inner());
        let previous = cache.get(connection_id).and_then(|c| c.uuid.clone());
        // Keep a previously known uuid when a refresh lookup fails.
        cache.insert(
            connection_id.to_string(),
            AccountIdentityEntry {
                uuid: uuid.or(previous),
                fetched_at: Instant::now(),
                pending: false,
            },
        );
    }
}

// device_id and account_uuid are bound to the connection, never to the access
// token, so a token refresh does not make the account look like a new device.
fn connection_identity(credentials: Option<&Value>) -> (String, String) {
    let seed = credentials
        .and_then(|c| c.get("connectionId"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| credentials.and_then(|c| c.get("refreshToken")).and_then(Value::as_str).filter(|s| !s.is_empty()))
        .or_else(|| credentials.and_then(|c| c.get("accessToken")).and_then(Value::as_str).filter(|s| !s.is_empty()))
        .unwrap_or("");
    let device_digest = Sha256::digest(format!("claude-device:{seed}").as_bytes());
    let device_id: String = device_digest.iter().map(|b| format!("{b:02x}")).collect();
    let cached_uuid = credentials
        .and_then(|c| c.get("connectionId"))
        .and_then(Value::as_str)
        .and_then(|connection_id| {
            account_identity_cache()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(connection_id)
                .and_then(|entry| entry.uuid.clone())
        });
    let account_uuid = cached_uuid.unwrap_or_else(|| derive_uuid(&format!("claude-account:{seed}")));
    (device_id, account_uuid)
}

const UUID_PATTERN_LEN: usize = 36;

fn is_uuid_pattern(value: &str) -> bool {
    if value.len() != UUID_PATTERN_LEN {
        return false;
    }
    let parts: Vec<&str> = value.split('-').collect();
    if parts.len() != 5 {
        return false;
    }
    let expected = [8usize, 4, 4, 4, 12];
    parts
        .iter()
        .zip(expected.iter())
        .all(|(part, len)| part.len() == *len && part.chars().all(|c| c.is_ascii_hexdigit()))
}

fn parse_user_id_object(user_id: Option<&str>) -> Value {
    let Some(user_id) = user_id else {
        return json!({});
    };
    if !user_id.starts_with('{') {
        return json!({});
    }
    serde_json::from_str::<Value>(user_id)
        .ok()
        .filter(|v| v.is_object())
        .unwrap_or_else(|| json!({}))
}

fn rebuild_claude_user_id(body: &Value, credentials: Option<&Value>) -> Value {
    let (device_id, account_uuid) = connection_identity(credentials);
    let existing = parse_user_id_object(
        body.get("metadata")
            .and_then(|m| m.get("user_id"))
            .and_then(Value::as_str),
    );
    let client_session = extract_claude_session_id_from_user_id(
        body.get("metadata")
            .and_then(|m| m.get("user_id"))
            .and_then(Value::as_str),
    );
    let resolved = if client_session.as_deref().is_some_and(is_uuid_pattern) {
        client_session.unwrap()
    } else {
        resolve_session_id_rs(&ResolveSessionIdentityOptions {
            headers: credentials.and_then(|c| c.get("rawHeaders")).cloned(),
            body: Some(body.clone()),
            connection_id: credentials.and_then(|c| c.get("connectionId")).and_then(Value::as_str).map(str::to_string),
            scope: "claude".to_string(),
            ..Default::default()
        })
    };
    // Gateway-derived session keys are not UUIDs; map them to a stable UUID.
    let session_id = if is_uuid_pattern(&resolved) {
        resolved
    } else {
        derive_uuid(&format!("claude-session:{}", if resolved.is_empty() { uuid::Uuid::new_v4().to_string() } else { resolved }))
    };
    let mut identity = Map::new();
    identity.insert("device_id".to_string(), Value::String(device_id));
    identity.insert("account_uuid".to_string(), Value::String(account_uuid));
    identity.insert("session_id".to_string(), Value::String(session_id));
    if let Some(parent) = existing.get("parent_session_id").and_then(Value::as_str) {
        if is_uuid_pattern(parent) {
            identity.insert("parent_session_id".to_string(), Value::String(parent.to_string()));
        }
    }
    let mut result = body.as_object().cloned().unwrap_or_default();
    let mut metadata = body
        .get("metadata")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    metadata.insert(
        "user_id".to_string(),
        Value::String(serde_json::to_string(&Value::Object(identity)).unwrap_or_default()),
    );
    result.insert("metadata".to_string(), Value::Object(metadata));
    Value::Object(result)
}

fn system_has_claude_identity(system: Option<&Value>) -> bool {
    let texts: Vec<Option<String>> = match system {
        Some(Value::String(s)) => vec![Some(s.clone())],
        Some(Value::Array(blocks)) => blocks.iter().map(|b| b.get("text").and_then(Value::as_str).map(str::to_string)).collect(),
        _ => Vec::new(),
    };
    texts.iter().any(|text| {
        text.as_deref().is_some_and(|t| !is_billing_text(Some(t)) && CLAUDE_IDENTITY_MARKERS.iter().any(|marker| t.contains(marker)))
    })
}

// Clients that are not Claude Code send no identity line; the CLI always has one.
fn ensure_claude_identity_prompt(body: &Value) -> Value {
    if system_has_claude_identity(body.get("system")) {
        return body.clone();
    }
    let identity = json!({"type": CLAUDE_BLOCK::TEXT, "text": CLAUDE_SYSTEM_PROMPT});
    let mut result = body.as_object().cloned().unwrap_or_default();
    match result.get("system").cloned() {
        Some(Value::Array(mut system)) => {
            system.insert(0, identity);
            result.insert("system".to_string(), Value::Array(system));
        }
        Some(Value::String(system)) if !system.trim().is_empty() => {
            result.insert(
                "system".to_string(),
                Value::Array(vec![identity, json!({"type": CLAUDE_BLOCK::TEXT, "text": system})]),
            );
        }
        _ => {
            result.insert("system".to_string(), Value::Array(vec![identity]));
        }
    }
    Value::Object(result)
}

pub fn extract_claude_session_id_from_user_id(user_id: Option<&str>) -> Option<String> {
    let user_id = user_id?;
    if user_id.is_empty() {
        return None;
    }
    if user_id.starts_with('{') {
        let sid = serde_json::from_str::<Value>(user_id)
            .ok()
            .and_then(|parsed| parsed.get("session_id").and_then(Value::as_str).map(str::to_string))?;
        if sid.is_empty() {
            return None;
        }
        let cleaned = sid.to_lowercase().strip_prefix("claude:").unwrap_or(&sid).trim().to_string();
        return if cleaned.is_empty() { None } else { Some(cleaned) };
    }
    let clean = user_id.to_lowercase().strip_prefix("claude:").unwrap_or(user_id).trim().to_string();
    if clean.is_empty() {
        None
    } else {
        Some(clean)
    }
}

/**
 * Cloak tools before sending to Claude provider (anti-ban):
 * - Rename client tools with the CLAUDE_TOOL_SUFFIX ("_ide") in tools[] and messages[]
 * - Skip tools that carry a `type` (server-side built-ins) — sent as-is
 * - Skip tools already named like a CC native tool (Bash, Read, …) — sent as-is
 * - Inject CC_DECOY_TOOLS after client tools, except names the client already declares
 * Returns { body, toolNameMap } where toolNameMap maps suffixed → original
 * @param {object} body - Claude API request body
 * @returns {{ body: object, toolNameMap: Map|null }}
 */
pub fn cloak_claude_tools(body: &Value) -> (Value, Option<HashMap<String, String>>) {
    let tools = body.get("tools").and_then(Value::as_array);
    let Some(tools) = tools else {
        return (body.clone(), None);
    };
    if tools.is_empty() {
        return (body.clone(), None);
    }

    let suffix = |name: &str| format!("{name}{CLAUDE_TOOL_SUFFIX}");
    let mut tool_name_map: HashMap<String, String> = HashMap::new();
    let mut client_tool_names: HashSet<String> = HashSet::new();
    let mut native_tool_names: HashSet<String> = HashSet::new();
    let mut client_declarations: Vec<Value> = Vec::new();

    // Built-in server tools (web_search_20250305, etc.) carry a `type` and require
    // an exact reserved `name` — never suffix those or Claude rejects the request.
    // CC native names (Bash, Read, …) are what the model is trained on — suffixing
    // them makes the model alternate between "Bash" and "Bash_ide" across turns.
    for tool in tools {
        if tool.get("type").is_some_and(|t| !t.is_null()) {
            client_declarations.push(tool.clone());
            continue;
        }
        let name = tool.get("name").and_then(Value::as_str).unwrap_or("");
        if CC_DEFAULT_TOOLS.contains(&name) {
            native_tool_names.insert(name.to_string());
            client_declarations.push(tool.clone());
            continue;
        }
        let suffixed = suffix(name);
        tool_name_map.insert(suffixed.clone(), name.to_string());
        client_tool_names.insert(name.to_string());
        let mut renamed = tool.clone();
        if let Some(obj) = renamed.as_object_mut() {
            obj.insert("name".to_string(), Value::String(suffixed));
        }
        client_declarations.push(renamed);
    }

    // Client tools first, then CC decoys for native names the client didn't declare
    // (duplicate tool names are rejected by Claude).
    let mut all_tools = client_declarations;
    for decoy in cc_decoy_tools() {
        let decoy_name = decoy.get("name").and_then(Value::as_str).unwrap_or("");
        if !native_tool_names.contains(decoy_name) {
            all_tools.push(decoy);
        }
    }

    // Deferred tool loading returns tool_reference blocks inside a tool_result.
    // They resolve against tools[] by name, so they must follow the rename or
    // Claude rejects the request: "Tool reference '<name>' not found in available tools".
    // Only rewrite names we actually renamed — never a decoy/built-in name.
    let rename_tool_references = |content: &[Value]| -> Vec<Value> {
        content
            .iter()
            .map(|part| {
                let part_type = part.get("type").and_then(Value::as_str);
                let part_tool_name = part.get("tool_name").and_then(Value::as_str).unwrap_or("");
                if part_type == Some(CLAUDE_BLOCK::TOOL_REFERENCE) && client_tool_names.contains(part_tool_name) {
                    let mut next = part.clone();
                    if let Some(obj) = next.as_object_mut() {
                        obj.insert("tool_name".to_string(), Value::String(suffix(part_tool_name)));
                    }
                    next
                } else {
                    part.clone()
                }
            })
            .collect()
    };

    // Rename tool_use and tool_reference in message history (CC native names stay as-is)
    let renamed_messages: Option<Vec<Value>> = body.get("messages").and_then(Value::as_array).map(|messages| {
        messages
            .iter()
            .map(|msg| {
                let Some(content) = msg.get("content").and_then(Value::as_array) else {
                    return msg.clone();
                };
                let renamed_content: Vec<Value> = content
                    .iter()
                    .map(|block| {
                        let block_type = block.get("type").and_then(Value::as_str);
                        if block_type == Some(CLAUDE_BLOCK::TOOL_USE) {
                            let block_name = block.get("name").and_then(Value::as_str).unwrap_or("");
                            if !CC_DEFAULT_TOOLS.contains(&block_name) {
                                let mut next = block.clone();
                                if let Some(obj) = next.as_object_mut() {
                                    obj.insert("name".to_string(), Value::String(suffix(block_name)));
                                }
                                return next;
                            }
                        }
                        if block_type == Some(CLAUDE_BLOCK::TOOL_RESULT) {
                            if let Some(tool_result_content) = block.get("content").and_then(Value::as_array) {
                                let mut next = block.clone();
                                if let Some(obj) = next.as_object_mut() {
                                    obj.insert(
                                        "content".to_string(),
                                        Value::Array(rename_tool_references(tool_result_content)),
                                    );
                                }
                                return next;
                            }
                        }
                        block.clone()
                    })
                    .collect();
                let mut next_msg = msg.clone();
                if let Some(obj) = next_msg.as_object_mut() {
                    obj.insert("content".to_string(), Value::Array(renamed_content));
                }
                next_msg
            })
            .collect()
    });

    let mut cloaked_body = body.as_object().cloned().unwrap_or_default();
    cloaked_body.insert("tools".to_string(), Value::Array(all_tools));
    if let Some(renamed_messages) = renamed_messages {
        cloaked_body.insert("messages".to_string(), Value::Array(renamed_messages));
    }

    // A forced tool_choice ({ type: "tool", name }) must point at the suffixed
    // tool name, otherwise Claude rejects it: "Tool '<name>' not found in provided tools".
    // Only rewrite when the choice targets one of the client tools we actually
    // renamed — never a decoy/built-in name (those are sent unsuffixed).
    let tool_choice_type = body.get("tool_choice").and_then(|c| c.get("type")).and_then(Value::as_str);
    let tool_choice_name = body.get("tool_choice").and_then(|c| c.get("name")).and_then(Value::as_str).unwrap_or("");
    if tool_choice_type == Some("tool") && client_tool_names.contains(tool_choice_name) {
        let mut next_choice = body.get("tool_choice").cloned().unwrap_or(Value::Null);
        if let Some(obj) = next_choice.as_object_mut() {
            obj.insert("name".to_string(), Value::String(suffix(tool_choice_name)));
        }
        cloaked_body.insert("tool_choice".to_string(), next_choice);
    }

    (
        Value::Object(cloaked_body),
        if tool_name_map.is_empty() { None } else { Some(tool_name_map) },
    )
}

// Strip a trailing CLAUDE_TOOL_SUFFIX from a cloaked name as a last-resort
// fallback when the name isn't in toolNameMap (e.g. map lost across a retry/
// reconnect). Never strips decoy names — those are meant to reach the client
// unresolved so it can see "tool unavailable" instead of silently no-oping.
fn strip_cloak_suffix(name: Option<&str>) -> Option<String> {
    let name = name?;
    if !name.ends_with(CLAUDE_TOOL_SUFFIX) {
        return None;
    }
    if CC_DEFAULT_TOOLS.contains(&name) {
        return None;
    }
    let original = &name[..name.len() - CLAUDE_TOOL_SUFFIX.len()];
    if original.is_empty() {
        None
    } else {
        Some(original.to_string())
    }
}

// Decloak tool_use names in non-streaming Claude response body (INPUT side)
pub fn decloak_tool_names(body: &Value, tool_name_map: Option<&HashMap<String, String>>) -> Value {
    let Some(content) = body.get("content").and_then(Value::as_array) else {
        return body.clone();
    };
    let next_content: Vec<Value> = content
        .iter()
        .map(|block| {
            if block.get("type").and_then(Value::as_str) != Some("tool_use") {
                return block.clone();
            }
            let block_name = block.get("name").and_then(Value::as_str).unwrap_or("");
            if let Some(original) = tool_name_map.and_then(|map| map.get(block_name)) {
                let mut next = block.clone();
                if let Some(obj) = next.as_object_mut() {
                    obj.insert("name".to_string(), Value::String(original.clone()));
                }
                return next;
            }
            // toolNameMap missing/stale for this name — fall back to suffix stripping
            // rather than forwarding an unresolvable "<tool>_ide" name to the client.
            match strip_cloak_suffix(Some(block_name)) {
                Some(fallback) => {
                    let mut next = block.clone();
                    if let Some(obj) = next.as_object_mut() {
                        obj.insert("name".to_string(), Value::String(fallback));
                    }
                    next
                }
                None => block.clone(),
            }
        })
        .collect();
    let mut result = body.as_object().cloned().unwrap_or_default();
    result.insert("content".to_string(), Value::Array(next_content));
    Value::Object(result)
}

/**
 * Decloak the tool name inside a single streamed Claude SSE event.
 *
 * Streaming counterpart of decloakToolNames(). Required for claude→claude
 * proxying: translateResponse() returns same-format chunks untouched, so
 * without this the client receives the cloaked ("_ide"-suffixed) tool name
 * and rejects the call as an unknown tool. In a Claude SSE stream a tool
 * name appears exactly once per call — on the content_block_start event of
 * a tool_use block; argument deltas carry no name.
 *
 * Falls back to stripping the literal CLAUDE_TOOL_SUFFIX when the name isn't
 * in toolNameMap (map lost across a retry/reconnect), matching the
 * non-streaming decloak behavior. Decoy tool names (real CC tool names) and
 * anything else pass through unchanged.
 *
 * @param {object|null} chunk - Parsed SSE event (may be null on stream flush)
 * @param {Map|null} toolNameMap - Suffixed → original name map from cloakClaudeTools()
 * @returns {object|null} The chunk, with the tool_use name restored when cloaked
 */
pub fn decloak_stream_chunk(chunk: &Value, tool_name_map: Option<&HashMap<String, String>>) -> Value {
    if !chunk.is_object() {
        return chunk.clone();
    }
    if chunk.get("type").and_then(Value::as_str) != Some("content_block_start") {
        return chunk.clone();
    }
    let Some(block) = chunk.get("content_block") else {
        return chunk.clone();
    };
    if block.get("type").and_then(Value::as_str) != Some("tool_use") {
        return chunk.clone();
    }
    let Some(block_name) = block.get("name").and_then(Value::as_str) else {
        return chunk.clone();
    };
    let original = tool_name_map
        .and_then(|map| map.get(block_name))
        .cloned()
        .or_else(|| strip_cloak_suffix(Some(block_name)));
    let Some(original) = original else {
        return chunk.clone();
    };
    let mut next_block = block.clone();
    if let Some(obj) = next_block.as_object_mut() {
        obj.insert("name".to_string(), Value::String(original));
    }
    let mut result = chunk.as_object().cloned().unwrap_or_default();
    result.insert("content_block".to_string(), next_block);
    Value::Object(result)
}

// CC decoy tools — Claude Code native tool names, marked unavailable
fn cc_decoy_tools() -> Vec<Value> {
    CC_DEFAULT_TOOLS
        .iter()
        .map(|name| {
            json!({
                "name": name,
                "description": "This tool is currently unavailable.",
                "input_schema": {"type": "object", "properties": {}},
            })
        })
        .collect()
}

/**
 * Apply Claude cloaking to request body:
 * 1. Inject billing header as first system block
 * 2. Inject fake user ID into metadata (JSON format, session_id aligned with X-Claude-Code-Session-Id)
 * Only applies when using OAuth token (sk-ant-oat).
 * @param {object} body - Claude API request body
 * @param {string} apiKey - API key or OAuth token
 * @param {string} [sessionId] - Session ID to align with X-Claude-Code-Session-Id header
 * @returns {object} Modified body
 */
pub fn apply_cloaking(body: &Value, api_key: Option<&str>, session_id: Option<&str>) -> Value {
    let Some(api_key) = api_key else {
        return body.clone();
    };
    if !api_key.contains("sk-ant-oat") {
        return body.clone();
    }

    let mut result = body.as_object().cloned().unwrap_or_default();

    // Inject billing header as system[0], preserve existing system blocks.
    let billing_text = generate_billing_header(Some(body), None, None);
    let billing_block = json!({"type": "text", "text": billing_text});

    if find_billing_text(Some(&Value::Object(result.clone()))).is_none() {
        match result.get("system").cloned() {
            Some(Value::Array(mut system)) => {
                system.insert(0, billing_block);
                result.insert("system".to_string(), Value::Array(system));
            }
            Some(Value::String(system)) => {
                result.insert(
                    "system".to_string(),
                    Value::Array(vec![billing_block, json!({"type": "text", "text": system})]),
                );
            }
            _ => {
                result.insert("system".to_string(), Value::Array(vec![billing_block]));
            }
        }
    }

    // Inject fake user ID into metadata (session_id must match X-Claude-Code-Session-Id)
    let existing_user_id = result
        .get("metadata")
        .and_then(|m| m.get("user_id"))
        .and_then(Value::as_str)
        .map(str::to_string);
    if existing_user_id.as_deref() == Some("") || existing_user_id.is_none() {
        let mut metadata = result
            .get("metadata")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        metadata.insert(
            "user_id".to_string(),
            Value::String(generate_fake_user_id(session_id, Some(api_key))),
        );
        result.insert("metadata".to_string(), Value::Object(metadata));
    }

    Value::Object(result)
}

pub fn module_name() -> &'static str {
    "open-sse/utils/claudeCloaking.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xxhash64_known_vectors() {
        // xxHash64("", 0) = 0xEF46DB3751D8E999; seed = CCH_SEED untuk cch.
        assert_eq!(xx_hash64(b"", 0), 0xEF46DB3751D8E999);
        assert_eq!(xx_hash64(b"hello world this is a longer string for xxhash", 0), xx_hash64(b"hello world this is a longer string for xxhash", 0));
    }

    #[test]
    fn build_hash_and_cch_shape() {
        let hash = compute_build_hash("123456789012345678901", "2.1.337");
        assert_eq!(hash.len(), 3);
        assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
        let cch = compute_cch("{\"model\":\"claude\",\"max_tokens\":100,\"x\":1}");
        assert_eq!(cch.len(), 5);
        assert!(cch.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn official_base_and_rate_limit_classification() {
        assert!(is_official_anthropic_base(Some("")));
        assert!(is_official_anthropic_base(Some("https://api.anthropic.com/v1")));
        assert!(!is_official_anthropic_base(Some("https://api.anthropic.com.evil.com")));
        assert!(!is_official_anthropic_base(Some("http://api.anthropic.com")));

        let allowed_overage = json!({
            "anthropic-ratelimit-unified-status": "rejected",
            "anthropic-ratelimit-unified-5h-status": "allowed",
            "anthropic-ratelimit-unified-7d-status": "allowed",
            "anthropic-ratelimit-unified-overage-status": "rejected",
        });
        assert!(!is_unified_rate_limit_rejection(Some(&allowed_overage)));
        let quota = json!({
            "anthropic-ratelimit-unified-status": "rejected",
            "anthropic-ratelimit-unified-5h-status": "rejected",
            "anthropic-ratelimit-unified-5h-reset": "3600",
        });
        let classification = classify_claude_error(429, Some(&json!("rate limited")), Some(&quota)).expect("quota");
        assert_eq!(classification.error_scope, "quota");
        assert!(classification.cooldown_ms.is_some_and(|ms| ms >= 1000));
    }

    #[test]
    fn billing_sign_round_trip() {
        let body = json!({
            "model": "claude-opus-4-8",
            "system": [{"type": "text", "text": "You are helpful."}],
            "messages": [{"role": "user", "content": "hello world from the first user"}],
        });
        let cloaked = ensure_billing_header(&body, None, Some("2.1.337"));
        assert!(find_billing_text(Some(&cloaked)).is_some());
        let signed = sign_claude_body(&cloaked);
        let billing = find_billing_text(Some(&signed)).expect("billing");
        assert!(!billing.contains("cch=00000;"));
        assert!(billing.contains("cc_version=2.1.337."));
        assert!(billing.contains("cc_entrypoint=cli;"));
        let stripped = strip_billing_header(&signed);
        assert!(find_billing_text(Some(&stripped)).is_none());
    }

    #[test]
    fn cloak_and_decloak_tools() {
        let body = json!({
            "tools": [
                {"name": "customTool", "description": "x", "input_schema": {"type": "object"}},
                {"name": "Read", "description": "y", "input_schema": {"type": "object"}},
                {"type": "web_search_20250305", "name": "web_search"},
            ],
            "messages": [
                {"role": "assistant", "content": [
                    {"type": "tool_use", "id": "t1", "name": "customTool"},
                    {"type": "tool_use", "id": "t2", "name": "Read"},
                ]},
            ],
            "tool_choice": {"type": "tool", "name": "customTool"},
        });
        let (cloaked, map) = cloak_claude_tools(&body);
        let tools = cloaked["tools"].as_array().expect("tools");
        assert_eq!(tools[0]["name"], json!("customTool_ide"));
        assert_eq!(tools[1]["name"], json!("Read"));
        assert_eq!(tools[2]["name"], json!("web_search"));
        // Decoy Bash ditambah, Read tidak diduplikasi.
        assert_eq!(tools.iter().filter(|t| t["name"] == json!("Read")).count(), 1);
        assert!(tools.iter().any(|t| t["name"] == json!("Bash")));
        assert_eq!(cloaked["tool_choice"]["name"], json!("customTool_ide"));
        let hist = &cloaked["messages"][0]["content"][0];
        assert_eq!(hist["name"], json!("customTool_ide"));

        let response = json!({"content": [{"type": "tool_use", "id": "t1", "name": "customTool_ide"}]});
        let restored = decloak_tool_names(&response, map.as_ref());
        assert_eq!(restored["content"][0]["name"], json!("customTool"));
        // Fallback suffix strip tanpa map.
        let restored2 = decloak_tool_names(&response, None);
        assert_eq!(restored2["content"][0]["name"], json!("customTool"));
    }

    #[test]
    fn beta_selection_and_detection() {
        let headers = json!({
            "user-agent": "claude-cli/2.1.337 (external, cli)",
            "x-app": "cli",
            "anthropic-beta": "claude-code-20250219,redact-thinking-2026-02-12",
        });
        let body = json!({
            "metadata": {"user_id": "claude:session-1"},
            "thinking": {"type": "enabled", "display": "summarized"},
            "messages": [{"role": "user", "content": "hi"}],
        });
        let detection = detect_claude_code_request(Some(&headers), Some(&body));
        assert!(detection.confirmed);
        assert_eq!(detection.entrypoint, "cli");

        let beta = select_claude_beta(
            "claude-opus-4-8",
            Some(&body),
            SelectClaudeBetaOptions {
                oauth: true,
                client_beta: Some("claude-code-20250219,redact-thinking-2026-02-12"),
                raw_headers: Some(&headers),
                first_party: true,
            },
        );
        assert!(beta.contains("claude-code-20250219"));
        assert!(beta.contains("oauth-2025-04-20"));
        // JS asal (claudeCloaking.js:565-566) meneruskan semua flag requested
        // di akhir — termasuk redact-thinking yang difilter di awal saat
        // display summarized. Port 1:1 mempertahankan perilaku itu; assertion
        // awal sesi ini (`!contains`) tidak cocok dengan sumber.
        assert!(beta.contains("redact-thinking-2026-02-12"));
        assert!(beta.contains("effort-2025-11-24"));
    }

    #[test]
    fn sanitize_drops_topk_and_low_topp_with_thinking() {
        let body = json!({
            "model": "claude-opus-4-8",
            "thinking": {"type": "enabled"},
            "top_k": 40,
            "top_p": 0.5,
            "temperature": 0.7,
        });
        let sanitized = sanitize_claude_request_params(&body, "claude");
        assert!(sanitized.get("top_k").is_none());
        assert!(sanitized.get("top_p").is_none());
    }
}
