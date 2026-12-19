//! Port dari 9router `open-sse/translator/formats/claude.js`.
//! Claude helper functions for translator.
//!
//! Dependensi asal yang masih stub Fase 0 (di luar scope slice ini) ditangani
//! eksplisit dengan `ponytail:` di titik pemakaiannya:
//! - `PROVIDERS`/`getCapabilitiesForModel`/`isDeepSeekModel` (`providers/index.js`,
//!   `providers/capabilities.js`, `providers/models/helpers.js`) — registry 9router-rs
//!   (`crate::registry`) sudah ada, tapi accesor quirks/caps belum terekspos;
//!   slice ini membaca quirks lewat `crate::registry` bila ada, selain itu
//!   menerima parameter/None dan mencatat deferral-nya.
//! - `applyCloaking`/`resolveSessionId` (`utils/claudeCloaking.js`,
//!   `utils/sessionManager.js`) sudah terport dan dipakai di
//!   `prepare_claude_request`. `isValidClaudeSignature`
//!   (`utils/claudeSignature.js`) — masih stub Fase 0; langkah yang bergantung
//!   padanya dilewati eksplisit dengan komentar `ponytail:` per titik.
//!   `restoreClaudeThinking`/`isKnownClaudeSignature`
//!   (`services/claudeThinkingStore.js`) sudah terport penuh dan dipakai langsung.
//! - `DEFAULT_THINKING_CLAUDE_SIGNATURE` (`config/defaultThinkingSignature.js`)
//!   dan `DEFAULT_MAX_TOKENS` (`config/runtimeConfig.js`) disalin 1:1 ke modul
//!   lokal (file lokal di modul ini / `formats/maxTokens.rs`)
//!   mengikuti pola `executors/base.rs`, karena file config-nya masih stub
//!   Fase 0 di luar scope.

use serde_json::{json, Map, Value};

use super::super::schema::{CLAUDE_BLOCK, ROLE};
// ponytail: DEFAULT_THINKING_CLAUDE_SIGNATURE disalin 1:1 dari
// `config/defaultThinkingSignature.js` asal (file config masih stub Fase 0
// di luar scope slice ini). Pindahkan ke import config saat file itu diport;
// konstanta AG/VERTEX/GEMINI_CLI di file yang sama belum dipakai di slice ini
// (dipakai pair openai-to-gemini/vertex/antigravity yang tertunda).
const DEFAULT_THINKING_CLAUDE_SIGNATURE: &str = "EpwGCkYIChgCKkCzVUuRrg7CcglSUWEef4rH6o35g9UYS8ZPe0/VomQTBsFx6sttYNj5l8GqgW6ejuHyYqpFToxIbZl0bw17l5dJEgzCnqDO0Z8fRlMrNgsaDLS1cnCjC53KBqE0CCIwAADQdo1eO+7qPAmo8J4WR3JPmr92S97kmvr5K1iPMiOpkZNj8mEXW8uzBoOJs/9ZKoMFiqHJ3UObwaJDqFOW70E9oCwDoc6jesaWVAEdN5vWfKMpIkjFJjECdjIdkxyJNJ8Ib8yXVal3qwE7uThoPRqSZDdHB5mmwPEjWE/90cSYCbtX2YsJki1265CabBb8/QEkODXg4kgRrL+c8e8rRXz/dr1RswvaPuzEdGKHRNi9UooNUeOK4/ebx1KkP9YZttyohN9GWqlts36kOoW0Cfie/ABDgF9g534BPth/sstxDM6d79QlRmh6NxizyTF74DXJI34u0M4tTRchqE5pAq85SgdJaa+dix1yJPMji8m6nZkwJbscJb9rdc2MKyKWjz8QL2+rTSSuZ2F1k1qSsW0xNcI7qLcI12Vncfn/VqY6YOIZy/saZBR0ezXvN6g+UYbuIdyVg7AyIFZt3nbrO7/kmOEb2VKzygwklHGEIJHfFgMpH3JSrAzbZIowVHOF7VaJ+KXRFDCFin7hHTOiOsdg+1ij1mML9Z/x/9CP4b7OUcaQm1llDZPSHc6rZMNL3DdB+fW5YfmNgKU35S+7AMtA10nVILzDAk1UV4T2K9Do09JlI6rjOs9UuULlIN2Z0eE8YTlANR6uQcw7lMcdfqYE8tke4rDKc2dDiaS5vVe45VewICNpdXGN11yw8QqH7p27CR1HtN30e0tHXOR3bIwWk/Yb6O5fTaKG6Ri8e5ZCPvdD9HqepVi188nM0iTjJqL58F3ni04ECIhcbyaQWnuTes1Kw4CMwiZDLQkk8Hgz7HkUOf1btQTF/0nhD7ry0n0hAEg2PaDM3V6TjOjf4hEldRmeqERcQF1PfgKb6ZM12rlIIfUqKACczWJSzTV158+47HX36o0cgux6nFlv/DE+sEiRVxgB";
use super::max_tokens::DEFAULT_MAX_TOKENS;

const CACHE_CONTROL_5M_TYPE: &str = "ephemeral";
const TRAILING_USER_PLACEHOLDER: &str = "Continue.";

/// `CACHE_CONTROL_5M` (claude.js asal, lokal).
fn cache_control_5m() -> Value {
    json!({"type": CACHE_CONTROL_5M_TYPE})
}
/// `CACHE_CONTROL_1H` (claude.js asal, lokal).
fn cache_control_1h() -> Value {
    json!({"type": CACHE_CONTROL_5M_TYPE, "ttl": "1h"})
}

/// `lastCacheableToolIndex(tools)` (claude.js asal, Marta export).
/// Anthropic rejects a tool carrying BOTH defer_loading:true and cache_control
/// ("Tools defer_loading cannot use prompt caching", #3567). Anchor on the last
/// tool that CAN be cached instead of dropping caching.
pub fn last_cacheable_tool_index(tools: Option<&[Value]>) -> i64 {
    let Some(tools) = tools else { return -1 };
    for i in (0..tools.len()).rev() {
        if tools[i].get("defer_loading").and_then(|v| v.as_bool()) != Some(true) {
            return i as i64;
        }
    }
    -1
}

// Check if message has valid non-empty content
// A block type outside this list makes the whole message count as empty and be
// dropped by prepareClaudeRequest — so anything the caller can legitimately
// send alone must be listed. container_upload (Files API) is one of those:
// a user turn whose only block is a file reference is valid Anthropic input
// (#4316), and dropping it forwarded `messages: []` to the provider.
const CONTENTFUL_BLOCKS: &[&str] = &[
    CLAUDE_BLOCK::TOOL_USE,
    CLAUDE_BLOCK::TOOL_RESULT,
    CLAUDE_BLOCK::IMAGE,
    CLAUDE_BLOCK::DOCUMENT,
    CLAUDE_BLOCK::CONTAINER_UPLOAD,
];

fn is_contentful_block(block: &Value) -> bool {
    if block.is_null() {
        return false;
    }
    let btype = block.get("type").and_then(|t| t.as_str());
    if btype == Some(CLAUDE_BLOCK::TEXT) {
        return block
            .get("text")
            .and_then(|t| t.as_str())
            .is_some_and(|s| !s.trim().is_empty());
    }
    btype.is_some_and(|t| CONTENTFUL_BLOCKS.contains(&t))
}

/// `hasValidContent(msg)` (claude.js asal).
pub fn has_valid_content(msg: &Value) -> bool {
    if msg.get("content").and_then(|c| c.as_str()).is_some_and(|s| !s.trim().is_empty()) {
        return true;
    }
    match msg.get("content") {
        Some(c) if c.is_object() => is_contentful_block(c),
        Some(Value::Array(arr)) => arr.iter().any(is_contentful_block),
        _ => false,
    }
}

// Content may arrive as a single content block object (spec allows string | array;
// some clients send the bare object). Wrap it as a one-block array and strip any
// client-placed cache_control: a bare-object marker must never survive
// normalization, on any path, guard or no guard.
fn normalize_message_content(msg: &mut Value) {
    let is_bare = msg
        .get("content")
        .is_some_and(|c| c.is_object());
    if !is_bare {
        return;
    }
    if let Some(content) = msg.get_mut("content").and_then(|c| c.as_object_mut()) {
        content.remove("cache_control");
    }
    let taken = msg.get_mut("content").map(|c| std::mem::take(c)).unwrap_or(Value::Null);
    if let Some(o) = msg.as_object_mut() {
        o.insert("content".to_string(), Value::Array(vec![taken]));
    }
}

// Total blocks carrying cache_control across system, tools, and messages — the
// upstream Messages API allows at most 4 markers per request.
fn count_cache_control_blocks(body: &Value) -> usize {
    let mut n = 0usize;
    if let Some(system) = body.get("system").and_then(|s| s.as_array()) {
        for b in system {
            if b.get("cache_control").is_some_and(|v| !v.is_null()) {
                n += 1;
            }
        }
    }
    if let Some(tools) = body.get("tools").and_then(|t| t.as_array()) {
        for t in tools {
            if t.get("cache_control").is_some_and(|v| !v.is_null()) {
                n += 1;
            }
        }
    }
    if let Some(messages) = body.get("messages").and_then(|m| m.as_array()) {
        for m in messages {
            match m.get("content") {
                Some(Value::Array(blocks)) => {
                    for b in blocks {
                        if b.get("cache_control").is_some_and(|v| !v.is_null()) {
                            n += 1;
                        }
                    }
                }
                Some(c) if c.is_object() && c.get("cache_control").is_some_and(|v| !v.is_null()) => {
                    n += 1;
                }
                _ => {}
            }
        }
    }
    n
}

// Trim every marker past the 4-marker budget. The head anchors (last system
// block, last cacheable tool) are held; the remaining slots go to the tail-most
// of the other markers in document order. A plain "keep the last 4 in document
// order" rule would drop the head anchors first — they lead document order, yet
// they are exactly what re-anchoring exists to pin.
fn cap_cache_control_blocks(body: &mut Value) {
    // Identity-based head detection di JS memakai referensi object; di Rust
    // nilai dibandingkan berdasarkan posisi (indeks) yang sama.
    let system_len = body.get("system").and_then(|s| s.as_array()).map(|a| a.len()).unwrap_or(0);
    let tools_len = body.get("tools").and_then(|t| t.as_array()).map(|a| a.len()).unwrap_or(0);
    let last_tool = last_cacheable_tool_index(
        body.get("tools").and_then(|t| t.as_array()).map(|a| a.as_slice()),
    );
    let is_head_pos = |section: &str, idx: usize| -> bool {
        if section == "system" {
            system_len > 0 && idx == system_len - 1
        } else if section == "tools" {
            last_tool >= 0 && idx == last_tool as usize
        } else {
            false
        }
    };
    let _ = tools_len;

    // Kumpulkan lokasi (section, msg_idx, block_idx) marker dalam urutan dokumen.
    #[derive(Clone, Copy)]
    enum Loc {
        System(usize),
        Tool(usize),
        Msg(usize, usize),
    }
    let mut marked: Vec<Loc> = Vec::new();
    if let Some(system) = body.get("system").and_then(|s| s.as_array()) {
        for (i, b) in system.iter().enumerate() {
            if b.get("cache_control").is_some_and(|v| !v.is_null()) {
                marked.push(Loc::System(i));
            }
        }
    }
    if let Some(tools) = body.get("tools").and_then(|t| t.as_array()) {
        for (i, t) in tools.iter().enumerate() {
            if t.get("cache_control").is_some_and(|v| !v.is_null()) {
                marked.push(Loc::Tool(i));
            }
        }
    }
    if let Some(messages) = body.get("messages").and_then(|m| m.as_array()) {
        for (mi, m) in messages.iter().enumerate() {
            if let Some(blocks) = m.get("content").and_then(|c| c.as_array()) {
                for (bi, b) in blocks.iter().enumerate() {
                    if b.get("cache_control").is_some_and(|v| !v.is_null()) {
                        marked.push(Loc::Msg(mi, bi));
                    }
                }
            }
        }
    }

    let is_head = |loc: Loc| -> bool {
        match loc {
            Loc::System(i) => is_head_pos("system", i),
            Loc::Tool(i) => is_head_pos("tools", i),
            Loc::Msg(_, _) => false,
        }
    };
    let head_count = marked.iter().filter(|l| is_head(**l)).count();
    let keep = 4usize.saturating_sub(head_count);
    let rest: Vec<Loc> = marked.iter().copied().filter(|l| !is_head(*l)).collect();
    let drop_count = rest.len().saturating_sub(keep);
    for loc in rest.iter().take(drop_count) {
        match *loc {
            Loc::System(i) => {
                if let Some(b) = body.get_mut("system").and_then(|s| s.as_array_mut()).and_then(|a| a.get_mut(i)) {
                    if let Value::Object(o) = b {
                        o.remove("cache_control");
                    }
                }
            }
            Loc::Tool(i) => {
                if let Some(b) = body.get_mut("tools").and_then(|t| t.as_array_mut()).and_then(|a| a.get_mut(i)) {
                    if let Value::Object(o) = b {
                        o.remove("cache_control");
                    }
                }
            }
            Loc::Msg(mi, bi) => {
                if let Some(b) = body
                    .get_mut("messages")
                    .and_then(|m| m.as_array_mut())
                    .and_then(|a| a.get_mut(mi))
                    .and_then(|m| m.get_mut("content"))
                    .and_then(|c| c.as_array_mut())
                    .and_then(|a| a.get_mut(bi))
                {
                    if let Value::Object(o) = b {
                        o.remove("cache_control");
                    }
                }
            }
        }
    }
}

/// `fixToolUseOrdering(messages)` — Fix tool_use/tool_result ordering for Claude API.
/// Mutasi mengikuti asal (pesan diubah in-place, lalu array merged dikembalikan).
pub fn fix_tool_use_ordering(messages: &mut Vec<Value>) -> Vec<Value> {
    if messages.len() <= 1 {
        return messages.clone();
    }

    // Pass 1: Fix assistant messages with tool_use - remove text AFTER tool_use
    for msg in messages.iter_mut() {
        if msg.get("role").and_then(|r| r.as_str()) == Some(ROLE::ASSISTANT) {
            let content_arr = msg.get("content").and_then(|c| c.as_array()).cloned();
            if let Some(content) = content_arr {
                let has_tool_use = content
                    .iter()
                    .any(|b| b.get("type").and_then(|t| t.as_str()) == Some(CLAUDE_BLOCK::TOOL_USE));
                if has_tool_use {
                    // Keep only: thinking blocks + tool_use blocks (remove text blocks after tool_use)
                    let mut new_content: Vec<Value> = Vec::new();
                    let mut found_tool_use = false;
                    for block in &content {
                        let bt = block.get("type").and_then(|t| t.as_str());
                        if bt == Some(CLAUDE_BLOCK::TOOL_USE) {
                            found_tool_use = true;
                            new_content.push(block.clone());
                        } else if bt == Some(CLAUDE_BLOCK::THINKING)
                            || bt == Some(CLAUDE_BLOCK::REDACTED_THINKING)
                        {
                            new_content.push(block.clone());
                        } else if !found_tool_use {
                            // Keep text blocks BEFORE tool_use
                            new_content.push(block.clone());
                        }
                        // Skip text blocks AFTER tool_use
                    }
                    if let Value::Object(o) = msg {
                        o.insert("content".to_string(), Value::Array(new_content));
                    }
                }
            }
        }
    }

    // Pass 2: Merge consecutive same-role messages
    let mut merged: Vec<Value> = Vec::new();
    for msg in messages.clone() {
        let role = msg.get("role").cloned().unwrap_or(Value::Null);
        let last_role = merged.last().and_then(|m| m.get("role")).cloned();
        if last_role.is_some() && last_role == Some(role.clone()) {
            let last = merged.last_mut().unwrap();
            let last_content = to_block_array(last.get("content").cloned());
            let msg_content = to_block_array(msg.get("content").cloned());
            // Put tool_result first, then other content
            let mut tool_results: Vec<Value> = Vec::new();
            let mut other_content: Vec<Value> = Vec::new();
            for b in last_content.iter().chain(msg_content.iter()) {
                if b.get("type").and_then(|t| t.as_str()) == Some(CLAUDE_BLOCK::TOOL_RESULT) {
                    tool_results.push(b.clone());
                }
            }
            for b in last_content.iter().chain(msg_content.iter()) {
                if b.get("type").and_then(|t| t.as_str()) != Some(CLAUDE_BLOCK::TOOL_RESULT) {
                    other_content.push(b.clone());
                }
            }
            let mut combined = tool_results;
            combined.extend(other_content);
            if let Value::Object(o) = last {
                o.insert("content".to_string(), Value::Array(combined));
            }
        } else {
            // Ensure content is array
            let content = to_block_array(msg.get("content").cloned());
            merged.push(json!({"role": role, "content": content}));
        }
    }
    merged
}

fn to_block_array(content: Option<Value>) -> Vec<Value> {
    match content {
        Some(Value::Array(arr)) => arr,
        Some(other) => vec![json!({"type": CLAUDE_BLOCK::TEXT, "text": other})],
        None => vec![json!({"type": CLAUDE_BLOCK::TEXT, "text": Value::Null})],
    }
}

// Haiku 3.x/4.x reject thinking.type "adaptive" + output_config.effort; Haiku 5+ accepts
// ONLY adaptive (#5183). Version may follow "haiku" (haiku-4-5, haiku-4.5) or precede it
// (claude-4.5-haiku, claude-3-5-haiku). Unversioned "haiku" keeps the old, safe downgrade.
fn is_adaptive_thinking_unsupported(model: &str) -> bool {
    if !contains_haiku(model) {
        return false;
    }
    match haiku_version(model) {
        Some(v) => v < 5,
        None => true,
    }
}

fn contains_haiku(model: &str) -> bool {
    model.to_lowercase().contains("haiku")
}

fn haiku_version(model: &str) -> Option<i64> {
    // Regex asal: /haiku[-._]?(\d+)|(?<![\d.])(\d+)(?:[-._]\d+)?[-._]?haiku/i
    // Greedy sederhana tanpa crate regex: cari "haiku" lalu digit sesudahnya
    // (pola 1), atau digit sebelum "haiku" (pola 2 dengan lookbehind digit/titik).
    let lower = model.to_lowercase();
    let bytes = lower.as_bytes();
    // Pola 1: haiku[-._]?(\d+)
    if let Some(pos) = lower.find("haiku") {
        let mut i = pos + "haiku".len();
        if i < bytes.len() && matches!(bytes[i], b'-' | b'.' | b'_') {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i > start {
            return lower[start..i].parse().ok();
        }
    }
    // Pola 2: (?<![\d.])(\d+)(?:[-._]\d+)?[-._]?haiku
    for (idx, ch) in lower.char_indices() {
        if !ch.is_ascii_digit() {
            continue;
        }
        if idx > 0 && matches!(bytes[idx - 1], b'0'..=b'9' | b'.') {
            continue;
        }
        let mut i = idx;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        let first = &lower[idx..i];
        // (?:[-._]\d+)?
        if i < bytes.len() && matches!(bytes[i], b'-' | b'.' | b'_') {
            let mut j = i + 1;
            let dstart = j;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > dstart {
                i = j;
            }
        }
        // [-._]?
        if i < bytes.len() && matches!(bytes[i], b'-' | b'.' | b'_') {
            i += 1;
        }
        if lower[i..].starts_with("haiku") {
            return first.parse().ok();
        }
    }
    None
}

fn handles_thinking_blocks(provider: Option<&str>) -> bool {
    match provider {
        Some(p) => {
            p == "claude" || p.starts_with("anthropic-compatible") || p == "deepseek"
        }
        None => false,
    }
}

// Keep a signature Anthropic issued through this gateway whatever its format; otherwise fall back
// to the format check. A dropped one is warned once per prefix so a new format is noticed.
//
// `isKnownClaudeSignature` (`services/claudeThinkingStore.js`) sudah terport:
// signature yang dikenal store langsung keepable (format apa pun).
// ponytail: `isValidClaudeSignature` (`utils/claudeSignature.js`) masih stub
// Fase 0; fallback format di bawah hanya memakai cek dasar (base64 strict +
// byte marker 0x12 untuk awalan "E", sesuai cabang E-form `claudeSignature.js`
// asal) dan warning prefix setara asal. Upgrade path: pakai
// `isValidClaudeSignature` port penuh saat `claudeSignature.rs` diport.
fn is_keepable_claude_signature(signature: Option<&str>, provider: Option<&str>, model: Option<&str>) -> bool {
    // isKnownClaudeSignature asal: signature yang dikeluarkan Anthropic lewat
    // gateway ini (provider + model sama) selalu keepable, format apa pun.
    if crate::open_sse_services_claude_thinking_store::is_known_claude_signature(signature, provider, model) {
        return true;
    }
    let Some(sig) = signature else { return false };
    let trimmed = sig.trim();
    // stripCachePrefix asal: pisah pada "#" pertama bila ada.
    let stripped = match trimmed.find('#') {
        Some(idx) => trimmed[idx + 1..].trim(),
        None => trimmed,
    };
    if stripped.is_empty() || stripped.len() > 32 * 1024 * 1024 {
        return false;
    }
    if !stripped.starts_with('E') {
        warn_signature_prefix(stripped, provider, model);
        return false;
    }
    match base64_decode_strict(stripped) {
        Some(decoded) => {
            let ok = !decoded.is_empty() && decoded[0] == 0x12;
            if !ok {
                warn_signature_prefix(stripped, provider, model);
            }
            ok
        }
        None => {
            warn_signature_prefix(stripped, provider, model);
            false
        }
    }
}

fn warn_signature_prefix(signature: &str, provider: Option<&str>, model: Option<&str>) {
    // warnedSignaturePrefixes (Set lokal asal, maks 100 prefix, len prefix 4).
    use std::sync::Mutex;
    static WARNED: Mutex<Option<std::collections::HashSet<String>>> = Mutex::new(None);
    let prefix: String = signature.trim().chars().take(4).collect();
    if prefix.is_empty() {
        return;
    }
    let mut guard = WARNED.lock().unwrap_or_else(|e| e.into_inner());
    let set = guard.get_or_insert_with(std::collections::HashSet::new);
    if set.len() >= 100 || set.contains(&prefix) {
        return;
    }
    set.insert(prefix.clone());
    eprintln!(
        "[THINKING] {}/{}: dropped thinking with unrecognized signature (prefix \"{}\")",
        provider.unwrap_or(""),
        model.unwrap_or(""),
        prefix
    );
}

fn base64_decode_strict(sig: &str) -> Option<Vec<u8>> {
    // ponytail: base64 crate sudah dependensi root (Cargo.toml) untuk auth;
    // di sini decode manual minimal cukup untuk cek byte pertama (marker 0x12)
    // tanpa dependensi baru di tree translator.
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut vals: Vec<u8> = Vec::new();
    let mut padding = 0usize;
    for &b in sig.as_bytes() {
        if b == b'=' {
            padding += 1;
            vals.push(0);
            continue;
        }
        if padding > 0 {
            return None;
        }
        match alphabet.iter().position(|&c| c == b) {
            Some(v) => vals.push(v as u8),
            None => return None,
        }
    }
    if vals.len() % 4 != 0 {
        return None;
    }
    let mut out: Vec<u8> = Vec::new();
    for chunk in vals.chunks(4) {
        let n = ((chunk[0] as u32) << 18) | ((chunk[1] as u32) << 12) | ((chunk[2] as u32) << 6) | chunk[3] as u32;
        out.push((n >> 16) as u8);
        out.push((n >> 8) as u8);
        out.push(n as u8);
    }
    let keep = out.len().saturating_sub(padding);
    out.truncate(keep);
    // Strict round-trip check seperti `decodeStrictBase64` asal minimal:
    // panjang harus kelipatan 4 (sudah) — re-encode tidak dilakukan di sini.
    Some(out)
}

// Splice stored signed thinking back in front of the tool_use it preceded. Only when thinking
// is on: replaying thinking into a thinking-off request is not something Claude emitted.
fn restore_signed_thinking(msg: &mut Value, thinking_type: Option<&str>, model: Option<&str>, provider: Option<&str>, connection_id: Option<&str>) -> bool {
    if thinking_type != Some("enabled") && thinking_type != Some("adaptive") {
        return false;
    }
    let Some(content) = msg.get_mut("content").and_then(|c| c.as_array_mut()) else {
        return false;
    };
    let tool_use_ids: Vec<Value> = content
        .iter()
        .filter(|b| b.get("type").and_then(|t| t.as_str()) == Some(CLAUDE_BLOCK::TOOL_USE))
        .filter_map(|b| b.get("id").cloned())
        .collect();
    let ids_value = Value::Array(tool_use_ids);
    let Some(segments) = crate::open_sse_services_claude_thinking_store::restore_claude_thinking(
        Some(&ids_value),
        provider,
        model,
        connection_id,
    ) else {
        return false;
    };
    let Some(segments) = segments.as_array() else {
        return false;
    };
    let mut restored = false;
    let mut cursor = 0usize;
    for segment in segments {
        let Some(tool_use_id) = segment.get("toolUseId").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(blocks) = segment.get("blocks").and_then(|v| v.as_array()) else {
            continue;
        };
        let Some(owner) = content[cursor..].iter().position(|b| {
            b.get("type").and_then(|t| t.as_str()) == Some(CLAUDE_BLOCK::TOOL_USE)
                && b.get("id").and_then(|v| v.as_str()) == Some(tool_use_id)
        }) else {
            continue;
        };
        let owner = cursor + owner;
        let splice_at = cursor;
        for (offset, block) in blocks.iter().enumerate() {
            content.insert(splice_at + offset, block.clone());
        }
        cursor = owner + blocks.len() + 1;
        restored = restored || !blocks.is_empty();
    }
    restored
}

fn build_thinking_placeholder(provider: Option<&str>, unsigned: bool) -> Value {
    let mut block = Map::new();
    block.insert("type".to_string(), json!(CLAUDE_BLOCK::THINKING));
    block.insert("thinking".to_string(), json!("."));

    // DeepSeek's Anthropic-compatible endpoint requires a thinking block in
    // thinking mode, but it does not need Anthropic's signed-thinking fallback.
    // The same applies to DeepSeek models served through other providers'
    // Claude transports (opencode-go /messages).
    if provider != Some("deepseek") && !unsigned {
        block.insert(
            "signature".to_string(),
            json!(DEFAULT_THINKING_CLAUDE_SIGNATURE),
        );
    }
    Value::Object(block)
}

// Anthropic validates server_tool_use ids against this pattern and rejects the
// whole request with a 400 when one does not match. A combo that falls back to a
// provider with its own built-in tools (z.ai/glm emits OpenAI-style `call_` ids for
// its analyze_image tool) leaves such blocks in the history, so every later Claude
// turn carries a poisoned id.
fn is_claude_server_tool_use_id(id: &str) -> bool {
    // /^srvtoolu_[a-zA-Z0-9_]+$/
    let Some(rest) = id.strip_prefix("srvtoolu_") else {
        return false;
    };
    !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn has_foreign_server_tool_use_id(block: &Value) -> bool {
    block.get("type").and_then(|t| t.as_str()) == Some(CLAUDE_BLOCK::SERVER_TOOL_USE)
        && !is_claude_server_tool_use_id(
            block
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
        )
}

// Normalize a native Claude passthrough body to match Anthropic Messages API spec.
// Newer Cowork/Claude Code clients emit beta-only shapes that OAuth endpoints reject:
// 1. thinking.type "adaptive" → unsupported on Haiku
// 2. output_config.effort → unsupported on Haiku
// 3. bare content-block objects (content: {block} instead of [{block}]) → wrapped first
// 4. role "system" messages (mid-conversation-system beta) → only top-level system is allowed
// 5. server_tool_use blocks carrying a foreign (non-srvtoolu_) id → rejected outright
const MID_CONVERSATION_SYSTEM_MODEL_PREFIXES: &[&str] = &[
    "claude-opus",
    "claude-fable",
    "claude-sonnet-5-5",
    "claude-haiku-5-5",
];

fn mid_conversation_system_model_matches(model: &str) -> bool {
    // /^claude-(opus|fable|sonnet-5-5|haiku-5-5)/ — prefix match pada model mentah.
    MID_CONVERSATION_SYSTEM_MODEL_PREFIXES
        .iter()
        .any(|p| model.starts_with(p))
}

// Newer Claude models accept role:"system" turns behind the
// mid-conversation-system beta. Keeping them preserves operator-level
// authority; folding them into a user turn changes their meaning. Only keep
// them when the shape is one Anthropic accepts: a top-level system prompt,
// tools, the model capability, and at least one real user turn before the
// first system message.
pub fn should_use_mid_conversation_system(body: &Value, model: &str) -> bool {
    let has_system = match body.get("system") {
        Some(Value::String(s)) => !s.trim().is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        _ => false,
    };
    let has_tools = body
        .get("tools")
        .and_then(|t| t.as_array())
        .is_some_and(|a| !a.is_empty());
    let messages = body.get("messages").and_then(|m| m.as_array()).cloned().unwrap_or_default();
    let first_system = messages
        .iter()
        .position(|m| m.get("role").and_then(|r| r.as_str()) == Some(ROLE::SYSTEM));
    let has_user_before = match first_system {
        Some(idx) if idx > 0 => messages[..idx]
            .iter()
            .any(|m| m.get("role").and_then(|r| r.as_str()) == Some(ROLE::USER)),
        _ => false,
    };
    has_system && has_tools && has_user_before && mid_conversation_system_model_matches(model)
}

/// `normalizeClaudePassthrough(body, model, provider)` (claude.js asal).
pub fn normalize_claude_passthrough<'a>(body: &'a mut Value, model: &str, provider: Option<&str>) -> &'a mut Value {
    let keep_system_role = provider == Some("claude") && should_use_mid_conversation_system(body, model);
    if !body.is_object() {
        return body;
    }

    // 1. Downgrade adaptive thinking for models that don't support it
    let thinking_type = body
        .get("thinking")
        .and_then(|t| t.get("type"))
        .and_then(|t| t.as_str())
        .map(|s| s.to_string());
    if thinking_type.as_deref() == Some("adaptive") && is_adaptive_thinking_unsupported(model) {
        if let Value::Object(o) = body {
            o.insert(
                "thinking".to_string(),
                json!({"type": "enabled", "budget_tokens": 10000}),
            );
        }
    }

    // 2. Strip effort param for models that don't support it (keep other output_config fields)
    if is_adaptive_thinking_unsupported(model)
        && body.get("output_config").and_then(|c| c.get("effort")).is_some_and(|v| !v.is_null())
    {
        let empty = if let Some(oc) = body.get_mut("output_config").and_then(|c| c.as_object_mut()) {
            oc.remove("effort");
            oc.is_empty()
        } else {
            false
        };
        if empty {
            if let Value::Object(o) = body {
                o.remove("output_config");
            }
        }
    }

    let original_last_role = body
        .get("messages")
        .and_then(|m| m.as_array())
        .and_then(|a| a.last())
        .and_then(|m| m.get("role"))
        .and_then(|r| r.as_str())
        .map(|s| s.to_string());

    // 3. Wrap bare content-block objects as one-element arrays before folding.
    if let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) {
        for msg in messages.iter_mut() {
            normalize_message_content(msg);
        }
    }

    // 4. Fold mid-conversation system messages into the neighbouring turn.
    if body.get("messages").is_some_and(|m| m.is_array()) && !keep_system_role {
        let old_messages = body
            .get("messages")
            .and_then(|m| m.as_array())
            .cloned()
            .unwrap_or_default();
        let mut messages: Vec<Value> = Vec::new();
        for msg in &old_messages {
            if msg.get("role").and_then(|r| r.as_str()) != Some(ROLE::SYSTEM) {
                messages.push(msg.clone());
                continue;
            }
            let text = match msg.get("content") {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Array(blocks)) => blocks
                    .iter()
                    .map(|b| {
                        if let Some(s) = b.as_str() {
                            s.to_string()
                        } else {
                            b.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => String::new(),
            };
            if text.trim().is_empty() {
                continue;
            }

            // Copy-on-write: the caller's body is reused across account-fallback
            // attempts, so folding must never mutate the original message.
            let block = json!({"type": CLAUDE_BLOCK::TEXT, "text": text});
            let prev_is_user = messages
                .last()
                .and_then(|m| m.get("role"))
                .and_then(|r| r.as_str())
                == Some(ROLE::USER);
            if prev_is_user {
                let prev = messages.last_mut().unwrap().clone();
                let content = match prev.get("content") {
                    Some(Value::String(s)) => vec![json!({"type": CLAUDE_BLOCK::TEXT, "text": s.clone()})],
                    Some(Value::Array(a)) => a.clone(),
                    _ => Vec::new(),
                };
                let mut new_content = content;
                new_content.push(block);
                let mut updated = prev.clone();
                if let Value::Object(o) = &mut updated {
                    o.insert("content".to_string(), Value::Array(new_content));
                }
                *messages.last_mut().unwrap() = updated;
                continue;
            }
            messages.push(json!({"role": ROLE::USER, "content": [block]}));
        }
        if let Value::Object(o) = body {
            o.insert("messages".to_string(), Value::Array(messages));
        }
    }

    // 5. Drop thinking blocks whose signature is not Claude's (combo mixes models,
    // so foreign signatures leak into history and Anthropic rejects them).
    let thinking_enabled = body
        .get("thinking")
        .and_then(|t| t.get("type"))
        .and_then(|t| t.as_str())
        == Some("enabled");
    let mut dropped_server_tool_use_ids: Vec<String> = Vec::new();
    if let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) {
        for msg in messages.iter_mut() {
            if msg.get("role").and_then(|r| r.as_str()) != Some(ROLE::ASSISTANT) {
                continue;
            }
            let Some(content) = msg.get("content").and_then(|c| c.as_array()).cloned() else {
                continue;
            };
            let mut has_tool_use = false;
            let mut has_kept_thinking = false;
            let mut kept: Vec<Value> = Vec::new();
            for block in &content {
                let bt = block.get("type").and_then(|t| t.as_str());
                if bt == Some(CLAUDE_BLOCK::THINKING) || bt == Some(CLAUDE_BLOCK::REDACTED_THINKING) {
                    let sig = block.get("signature").and_then(|s| s.as_str());
                    if is_keepable_claude_signature(sig, provider, Some(model)) {
                        has_kept_thinking = true;
                        kept.push(block.clone());
                    }
                    continue;
                }
                if has_foreign_server_tool_use_id(block) {
                    if let Some(id) = block.get("id").filter(|v| !v.is_null()) {
                        dropped_server_tool_use_ids.push(id.as_str().map(|s| s.to_string()).unwrap_or_else(|| id.to_string()));
                    }
                    continue;
                }
                if bt == Some(CLAUDE_BLOCK::TOOL_USE) {
                    has_tool_use = true;
                }
                kept.push(block.clone());
            }
            let mut new_content = kept;
            if thinking_enabled && !has_kept_thinking && has_tool_use {
                new_content.insert(0, build_thinking_placeholder(Some("claude"), false));
            }
            if let Value::Object(o) = msg {
                o.insert("content".to_string(), Value::Array(new_content));
            }
        }
    }

    // A dropped server_tool_use leaves its result behind; Anthropic rejects a
    // tool_result that references an id no block declares, so both halves must go.
    if !dropped_server_tool_use_ids.is_empty() && body.get("messages").is_some_and(|m| m.is_array()) {
        if let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) {
            for msg in messages.iter_mut() {
                let Some(content) = msg.get("content").and_then(|c| c.as_array()).cloned() else {
                    continue;
                };
                let kept: Vec<Value> = content
                    .into_iter()
                    .filter(|block| {
                        let bt = block.get("type").and_then(|t| t.as_str());
                        let is_result = bt == Some(CLAUDE_BLOCK::TOOL_RESULT)
                            || bt == Some(CLAUDE_BLOCK::WEB_SEARCH_TOOL_RESULT);
                        if !is_result {
                            return true;
                        }
                        let tuid = block
                            .get("tool_use_id")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| {
                                block
                                    .get("tool_use_id")
                                    .map(|v| v.to_string())
                                    .unwrap_or_default()
                            });
                        !dropped_server_tool_use_ids.contains(&tuid)
                    })
                    .collect();
                if kept.len() != msg.get("content").and_then(|c| c.as_array()).map(|a| a.len()).unwrap_or(0) {
                    if let Value::Object(o) = msg {
                        o.insert("content".to_string(), Value::Array(kept));
                    }
                }
            }
        }
    }

    // 6. Drop empty text blocks and any message left with no content at all.
    let keep_signed_empty_thinking = provider == Some("claude") || provider == Some("anthropic");
    if body.get("messages").is_some_and(|m| m.is_array()) {
        let old = body.get("messages").and_then(|m| m.as_array()).cloned().unwrap_or_default();
        let mut filtered: Vec<Value> = Vec::new();
        for mut msg in old {
            match msg.get("content").cloned() {
                Some(Value::String(s)) => {
                    if !s.trim().is_empty() {
                        filtered.push(msg);
                    }
                }
                Some(Value::Array(blocks)) => {
                    let kept: Vec<Value> = blocks
                        .into_iter()
                        .filter(|block| {
                            let bt = block.get("type").and_then(|t| t.as_str());
                            if bt == Some(CLAUDE_BLOCK::TEXT) {
                                let t = block.get("text").and_then(|x| x.as_str()).unwrap_or("");
                                return !t.trim().is_empty();
                            }
                            if bt == Some(CLAUDE_BLOCK::THINKING) {
                                let t = block.get("thinking").and_then(|x| x.as_str()).unwrap_or("");
                                if !t.trim().is_empty() {
                                    return true;
                                }
                                return keep_signed_empty_thinking
                                    && is_keepable_claude_signature(
                                        block.get("signature").and_then(|s| s.as_str()),
                                        provider,
                                        Some(model),
                                    );
                            }
                            true
                        })
                        .collect();
                    if !kept.is_empty() {
                        if let Value::Object(o) = &mut msg {
                            o.insert("content".to_string(), Value::Array(kept));
                        }
                        filtered.push(msg);
                    }
                }
                _ => filtered.push(msg),
            }
        }
        let filtered = ensure_trailing_user_turn_vec(filtered, original_last_role.as_deref());
        if let Value::Object(o) = body {
            o.insert("messages".to_string(), Value::Array(filtered));
        }
    }

    body
}

// Newer Claude models reject a body that ends on an assistant turn ("does not
// support assistant message prefill"). Cleanup passes delete messages left empty,
// so a trailing user turn that was empty (or held only dropped blocks) silently
// turns the previous assistant turn into the last one. Restore a user turn only
// when the client did not itself end on assistant (real prefill is its choice).
pub fn ensure_trailing_user_turn<'a>(messages: &'a mut Vec<Value>, original_last_role: Option<&str>) -> &'a mut Vec<Value> {
    if original_last_role == Some(ROLE::ASSISTANT) {
        return messages;
    }
    let last_is_assistant = messages
        .last()
        .and_then(|m| m.get("role"))
        .and_then(|r| r.as_str())
        == Some(ROLE::ASSISTANT);
    if !last_is_assistant {
        return messages;
    }
    messages.push(json!({
        "role": ROLE::USER,
        "content": [{"type": CLAUDE_BLOCK::TEXT, "text": TRAILING_USER_PLACEHOLDER}]
    }));
    messages
}

fn ensure_trailing_user_turn_vec(mut messages: Vec<Value>, original_last_role: Option<&str>) -> Vec<Value> {
    ensure_trailing_user_turn(&mut messages, original_last_role);
    messages
}

// Put a 5m breakpoint on the last cache-eligible block of a message.
// thinking/redacted_thinking blocks do not accept cache_control.
fn mark_last_cacheable_block(msg: &mut Value) -> bool {
    let Some(content) = msg.get_mut("content").and_then(|c| c.as_array_mut()) else {
        return false;
    };
    for i in (0..content.len()).rev() {
        let block = &mut content[i];
        if !block.is_object() {
            continue;
        }
        let bt = block.get("type").and_then(|t| t.as_str()).map(|s| s.to_string());
        if bt.as_deref() == Some(CLAUDE_BLOCK::THINKING) || bt.as_deref() == Some(CLAUDE_BLOCK::REDACTED_THINKING) {
            continue;
        }
        if let Value::Object(o) = block {
            o.insert("cache_control".to_string(), cache_control_5m());
        }
        return true;
    }
    false
}

// In an agent's tool loop, a request ends with the results of the last
// assistant turn's tool calls -- after that turn's breakpoint. They go at the
// full input price, and the next request (which appends to them) writes them
// into the cache. When the 4-marker budget has room, a 5m breakpoint on that
// final user turn caches them now, and the next request reads them.
fn mark_final_tool_results(body: &mut Value) -> bool {
    let messages_len = body.get("messages").and_then(|m| m.as_array()).map(|a| a.len()).unwrap_or(0);
    if messages_len == 0 {
        return false;
    }
    let last_idx = messages_len - 1;
    let check = {
        let Some(last) = body.get("messages").and_then(|m| m.as_array()).and_then(|a| a.get(last_idx)) else {
            return false;
        };
        if last.get("role").and_then(|r| r.as_str()) != Some(ROLE::USER) {
            return false;
        }
        let Some(content) = last.get("content").and_then(|c| c.as_array()) else {
            return false;
        };
        if !content.iter().any(|b| b.get("type").and_then(|t| t.as_str()) == Some(CLAUDE_BLOCK::TOOL_RESULT)) {
            return false;
        }
        if content.iter().any(|b| b.get("cache_control").is_some_and(|v| !v.is_null())) {
            return false;
        }
        if count_cache_control_blocks(body) >= 4 {
            return false;
        }
        true
    };
    if !check {
        return false;
    }
    let Some(last) = body
        .get_mut("messages")
        .and_then(|m| m.as_array_mut())
        .and_then(|a| a.get_mut(last_idx))
    else {
        return false;
    };
    mark_last_cacheable_block(last)
}

// Re-anchor cache breakpoints on a Claude passthrough body (same policy as
// prepareClaudeRequest): last tool + last system block at 1h, last assistant at 5m.
// The client's own markers point at pre-normalization offsets, so they are dropped.
// Must run LAST, after every step that can reshape system/tools/messages
// (normalize, tool dedupe, token savers) — otherwise the anchor drifts off the tail.
pub fn anchor_claude_cache<'a>(body: &'a mut Value) -> &'a mut Value {
    if !body.is_object() {
        return body;
    }
    if let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) {
        for msg in messages.iter_mut() {
            normalize_message_content(msg);
        }
    }
    // Invalid markers first, whatever the budget: Anthropic rejects a tool that
    // carries BOTH defer_loading and cache_control (#3567). The re-anchor path
    // below strips them anyway; the over-budget early return used to forward
    // them untouched.
    if let Some(tools) = body.get_mut("tools").and_then(|t| t.as_array_mut()) {
        for t in tools.iter_mut() {
            if t.get("defer_loading").and_then(|v| v.as_bool()) == Some(true) {
                if let Value::Object(o) = t {
                    o.remove("cache_control");
                }
            }
        }
    }

    // Head anchors first, before any budget guard: the 1h TTL on system/tools is
    // the point of re-anchoring, and skipping it because the client spent its
    // budget would silently downgrade a cache hit to the 5m default.
    if let Some(system) = body.get_mut("system").and_then(|s| s.as_array_mut()) {
        let last = system.len().saturating_sub(1);
        let is_empty = system.is_empty();
        for (i, block) in system.iter_mut().enumerate() {
            if !block.is_object() {
                continue;
            }
            if !is_empty && i == last {
                if let Value::Object(o) = block {
                    o.insert("cache_control".to_string(), cache_control_1h());
                }
            } else if let Value::Object(o) = block {
                o.remove("cache_control");
            }
        }
    }

    if let Some(tools) = body.get_mut("tools").and_then(|t| t.as_array_mut()) {
        let last = {
            let owned: Vec<Value> = tools.clone();
            last_cacheable_tool_index(Some(&owned))
        };
        for (i, tool) in tools.iter_mut().enumerate() {
            if last >= 0 && i == last as usize {
                if let Value::Object(o) = tool {
                    o.insert("cache_control".to_string(), cache_control_1h());
                }
            } else if let Value::Object(o) = tool {
                o.remove("cache_control");
            }
        }
    }

    // Budget guard AFTER the head anchors: with the last system block and last
    // tool pinned, at most 2 slots remain. At >= 4 markers the client has spent
    // the rest of the budget and every remaining marker is itself a valid
    // breakpoint — re-anchoring the tail could only exceed 4, so trim instead.
    if count_cache_control_blocks(body) >= 4 {
        cap_cache_control_blocks(body);
        return body;
    }

    if body.get("messages").is_some_and(|m| m.is_array()) {
        let mut anchored = false;
        let msg_count = body.get("messages").and_then(|m| m.as_array()).map(|a| a.len()).unwrap_or(0);
        for i in (0..msg_count).rev() {
            let Some(msg) = body
                .get_mut("messages")
                .and_then(|m| m.as_array_mut())
                .and_then(|a| a.get_mut(i))
            else {
                continue;
            };
            let Some(content) = msg.get_mut("content").and_then(|c| c.as_array_mut()) else {
                continue;
            };
            for block in content.iter_mut() {
                if let Value::Object(o) = block {
                    o.remove("cache_control");
                }
            }
            // Prefer the last assistant turn: it ends a completed exchange, so the
            // prefix up to it stays byte-stable across the following requests.
            let is_assistant = msg.get("role").and_then(|r| r.as_str()) == Some(ROLE::ASSISTANT);
            if anchored || !is_assistant {
                continue;
            }
            anchored = mark_last_cacheable_block(msg);
        }

        // First turn of a conversation has no assistant yet — anchor the final
        // message instead, so the opening prompt is cached rather than paid twice.
        if !anchored {
            for i in (0..msg_count).rev() {
                if anchored {
                    break;
                }
                let Some(msg) = body
                    .get_mut("messages")
                    .and_then(|m| m.as_array_mut())
                    .and_then(|a| a.get_mut(i))
                else {
                    continue;
                };
                anchored = mark_last_cacheable_block(msg);
            }
        }

        // ...and a tool loop's final tool results, so the next step reads them.
        mark_final_tool_results(body);
    }

    body
}

/// `hoistToolResultImages(body)` (claude.js asal).
pub fn hoist_tool_result_images(body: &mut Value) -> bool {
    let Some(messages) = body.get("messages").and_then(|m| m.as_array()).cloned() else {
        return false;
    };
    let mut touched = false;
    let mut new_messages: Vec<Value> = Vec::new();
    for msg in &messages {
        if msg.get("role").and_then(|r| r.as_str()) != Some(ROLE::USER) {
            new_messages.push(msg.clone());
            continue;
        }
        let Some(content) = msg.get("content").and_then(|c| c.as_array()).cloned() else {
            new_messages.push(msg.clone());
            continue;
        };
        let mut hoisted: Vec<Value> = Vec::new();
        let mut new_content: Vec<Value> = Vec::new();
        for block in &content {
            if block.get("type").and_then(|t| t.as_str()) != Some(CLAUDE_BLOCK::TOOL_RESULT)
                || !block.get("content").is_some_and(|c| c.is_array())
            {
                new_content.push(block.clone());
                continue;
            }
            let inner = block.get("content").and_then(|c| c.as_array()).cloned().unwrap_or_default();
            let images: Vec<Value> = inner
                .iter()
                .filter(|c| c.get("type").and_then(|t| t.as_str()) == Some(CLAUDE_BLOCK::IMAGE))
                .cloned()
                .collect();
            if images.is_empty() {
                new_content.push(block.clone());
                continue;
            }
            let rest: Vec<Value> = inner
                .into_iter()
                .filter(|c| c.get("type").and_then(|t| t.as_str()) != Some(CLAUDE_BLOCK::IMAGE))
                .collect();
            let tool_use_id = block.get("tool_use_id").cloned().unwrap_or(Value::Null);
            hoisted.push(json!({
                "type": CLAUDE_BLOCK::TEXT,
                "text": format!("[Image from tool result {}]", value_display(&tool_use_id))
            }));
            hoisted.extend(images);
            let mut updated = block.clone();
            let rest_value = if rest.is_empty() {
                json!([{"type": CLAUDE_BLOCK::TEXT, "text": "(image attached below)"}])
            } else {
                Value::Array(rest)
            };
            if let Value::Object(o) = &mut updated {
                o.insert("content".to_string(), rest_value);
            }
            new_content.push(updated);
        }
        if hoisted.is_empty() {
            new_messages.push(msg.clone());
        } else {
            touched = true;
            // tool_result blocks must lead a user message; the hoisted image follows them.
            let mut combined = new_content;
            combined.extend(hoisted);
            let mut updated = msg.clone();
            if let Value::Object(o) = &mut updated {
                o.insert("content".to_string(), Value::Array(combined));
            }
            new_messages.push(updated);
        }
    }
    if touched {
        if let Value::Object(o) = body {
            o.insert("messages".to_string(), Value::Array(new_messages));
        }
    }
    touched
}

fn value_display(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "null".to_string(),
        other => other.to_string(),
    }
}

/// Quirks provider yang dibaca `prepare_claude_request` asal dari
/// `PROVIDERS[provider]?.quirks` (`providers/index.js`).
///
/// ponytail: `crate::registry` 9router-rs sudah punya `by_id` + `ProviderDef::get`,
/// tapi belum ada accessor quirks; slice ini menerima [`ProviderQuirks`] sebagai
/// parameter opsional (None = tidak ada quirks) dan registry lookup dilakukan
/// koordinator/pemanggil. Upgrade path: baca langsung dari `crate::registry`
/// saat accessor quirks ditambahkan di registry.
#[derive(Debug, Clone, Default)]
pub struct ProviderQuirks {
    pub drop_output_config: bool,
    pub claude_supported_tool_types: Option<Vec<String>>,
}

/// `getCapabilitiesForModel(provider, model)` asal direduksi ke field yang
/// benar-benar dibaca `prepareClaudeRequest` (`thinkingOffType`,
/// `forcedToolChoice`, `maxOutput`).
///
/// ponytail: `providers/capabilities.js` masih stub Fase 0 di luar scope —
/// pemanggil menyuplai nilai caps ini (atau None = default JS
/// `{thinkingOffType: undefined, forcedToolChoice: undefined, maxOutput: undefined}`).
/// Upgrade path: nilai diturunkan dari capabilities saat file itu diport.
#[derive(Debug, Clone, Default)]
pub struct ModelCaps {
    pub thinking_off_type: Option<String>,
    pub forced_tool_choice: Option<bool>,
    pub max_output: Option<u64>,
}

/// Parameter opsional `prepareClaudeRequest` asal. `session_id` adalah
/// fallback sesi bila argumen `session_id` eksplisit kosong; bila keduanya
/// kosong, `prepare_claude_request` me-resolve lewat
/// `resolve_session_id` (`utils/sessionManager.js`).
#[derive(Debug, Clone, Default)]
pub struct PrepareClaudeParams {
    pub quirks: Option<ProviderQuirks>,
    pub caps: Option<ModelCaps>,
    pub session_id: Option<String>,
}

/// `prepareClaudeRequest(body, provider, apiKey, connectionId, rawHeaders, sessionId)`
/// (claude.js asal) — Prepare request for Claude format endpoints.
///
/// Perbedaan yang dipaksa bahasa: registry quirks/caps sebagai parameter.
/// Cloaking OAuth (`applyCloaking` + `resolveSessionId`) dipasangkan di
/// akhir fungsi ini dari library `claudeCloaking`/`sessionManager`.
pub fn prepare_claude_request<'a>(
    body: &'a mut Value,
    provider: Option<&str>,
    api_key: Option<&str>,
    connection_id: Option<&str>,
    raw_headers: Option<&Value>,
    session_id: Option<&str>,
    params: &PrepareClaudeParams,
) -> &'a mut Value {
    let quirks = params.quirks.clone().unwrap_or_default();
    let caps = params.caps.clone().unwrap_or_default();

    // Older MiniMax models reject output_config, while M4 accepts output_config.effort.
    let model_str_owned = body.get("model").and_then(|m| m.as_str()).unwrap_or("").to_string();
    let model_str: &str = &model_str_owned;
    if quirks.drop_output_config && model_str != "MiniMax-M4" {
        if let Value::Object(o) = body {
            o.remove("output_config");
        }
    }

    // Claude Code puts a `context_management` block (context-editing strategy) in
    // every request; only Anthropic accepts it — gateways fronting other engines
    // answer 400 "context_management: Extra inputs are not permitted". Same-format
    // claude→claude requests skip body rebuilding in the translator, so the field
    // rides through to every non-Anthropic provider on the Claude transport.
    let is_anthropic_serving = provider == Some("claude")
        || provider.is_some_and(|p| p.starts_with("anthropic-compatible-"));
    if !is_anthropic_serving {
        if let Value::Object(o) = body {
            o.remove("context_management");
        }
    }

    // Models whose API rejects thinking "disabled" and forced tool use with a 400
    // (Sonnet 5.5). Runs on every Claude-bound body, so OpenAI clients, native
    // passthrough and the provider-level "off" override are all covered.
    let thinking_type = body
        .get("thinking")
        .and_then(|t| t.get("type"))
        .and_then(|t| t.as_str())
        .map(|s| s.to_string());
    if let (Some(off_type), Some("disabled")) = (&caps.thinking_off_type, thinking_type.as_deref()) {
        if let Value::Object(o) = body {
            o.insert("thinking".to_string(), json!({"type": off_type}));
        }
        // between_tools only accepts effort up to high.
        let effort = body
            .get("output_config")
            .and_then(|c| c.get("effort"))
            .and_then(|e| e.as_str())
            .map(|s| s.to_string());
        if matches!(effort.as_deref(), Some("xhigh") | Some("max")) {
            if let Some(oc) = body.get_mut("output_config").and_then(|c| c.as_object_mut()) {
                oc.insert("effort".to_string(), json!("high"));
            }
        }
    }
    if caps.forced_tool_choice == Some(false) {
        let tc_type = body
            .get("tool_choice")
            .and_then(|t| t.get("type"))
            .and_then(|t| t.as_str())
            .map(|s| s.to_string());
        if matches!(tc_type.as_deref(), Some("any") | Some("tool")) {
            let disable = body
                .get("tool_choice")
                .and_then(|t| t.get("disable_parallel_tool_use"))
                .cloned()
                .filter(|v| !v.is_null());
            let mut tc = Map::new();
            tc.insert("type".to_string(), json!("auto"));
            if let Some(d) = disable {
                tc.insert("disable_parallel_tool_use".to_string(), d);
            }
            if let Value::Object(o) = body {
                o.insert("tool_choice".to_string(), Value::Object(tc));
            }
        }
    }

    // Clamp max_tokens to the model's real output ceiling. Models whose caps
    // declare a higher maxOutput (e.g. Opus 4.8 / Sonnet 4.6 = 128000) are allowed
    // up to it, so max-effort thinking gets full budget; others fall back to the
    // conservative 64000 default.
    if let Some(max_tokens) = body.get("max_tokens").and_then(|v| v.as_u64()) {
        if max_tokens > 0 {
            let ceiling = caps.max_output.unwrap_or(DEFAULT_MAX_TOKENS);
            let mut new_max = max_tokens.min(ceiling);
            // Reconcile against thinking budget. applyThinking (thinkingUnified.js) runs
            // AFTER adjustMaxTokens capped max_tokens, and the claude-budget format maps
            // max effort → budget_tokens 128000 — larger than the clamped max_tokens.
            // Anthropic requires max_tokens strictly greater than budget_tokens (else 400).
            // Prefer raising max_tokens to preserve the requested thinking depth; if the
            // budget alone meets/exceeds the ceiling, cap output and shrink the budget so
            // some tokens remain for the answer.
            let thinking_type2 = body
                .get("thinking")
                .and_then(|t| t.get("type"))
                .and_then(|t| t.as_str())
                .map(|s| s.to_string());
            let budget = body
                .get("thinking")
                .and_then(|t| t.get("budget_tokens"))
                .and_then(|v| v.as_u64());
            if thinking_type2.as_deref() == Some("enabled") {
                if let Some(budget) = budget.filter(|b| *b > 0) {
                    if budget >= new_max {
                        new_max = (budget + 1024).min(ceiling);
                        if budget >= new_max {
                            let new_budget = new_max.saturating_sub(1024).max(1024);
                            if let Some(theta) = body.get_mut("thinking").and_then(|t| t.as_object_mut()) {
                                theta.insert("budget_tokens".to_string(), json!(new_budget));
                            }
                        }
                    }
                }
            }
            if let Value::Object(o) = body {
                o.insert("max_tokens".to_string(), json!(new_max));
            }
        }
    }

    // 1. System: remove all cache_control, add only to last block with ttl 1h
    if body.get("system").is_some_and(|s| s.is_array()) {
        let old_system = body.get("system").and_then(|s| s.as_array()).cloned().unwrap_or_default();
        let len = old_system.len();
        let new_system: Vec<Value> = old_system
            .iter()
            .enumerate()
            .map(|(i, block)| {
                let mut rest = block.as_object().cloned().unwrap_or_default();
                rest.remove("cache_control");
                if i + 1 == len {
                    rest.insert("cache_control".to_string(), cache_control_1h());
                }
                Value::Object(rest)
            })
            .collect();
        if let Value::Object(o) = body {
            o.insert("system".to_string(), Value::Array(new_system));
        }
    }

    // 2. Messages: process in optimized passes
    if body.get("messages").is_some_and(|m| m.is_array()) {
        let mut filtered_source = body.get("messages").and_then(|m| m.as_array()).cloned().unwrap_or_default();
        let len = filtered_source.len();
        let original_last_role = filtered_source
            .last()
            .and_then(|m| m.get("role"))
            .and_then(|r| r.as_str())
            .map(|s| s.to_string());

        // Pass 1: remove cache_control + filter empty messages
        let mut filtered: Vec<Value> = Vec::new();
        for (i, mut msg) in filtered_source.drain(..).enumerate() {
            normalize_message_content(&mut msg);

            // Remove cache_control from content blocks
            if let Some(content) = msg.get_mut("content").and_then(|c| c.as_array_mut()) {
                for block in content.iter_mut() {
                    if let Value::Object(o) = block {
                        o.remove("cache_control");
                    }
                }
            }

            // Keep final assistant even if empty, otherwise check valid content
            let is_final_assistant = i + 1 == len
                && msg.get("role").and_then(|r| r.as_str()) == Some("assistant");
            if is_final_assistant || has_valid_content(&msg) {
                filtered.push(msg);
            }
        }

        // Pass 1.5: Fix tool_use/tool_result ordering
        // Each tool_use must have tool_result in the NEXT message (not same message with other content)
        filtered = fix_tool_use_ordering(&mut filtered);
        filtered = ensure_trailing_user_turn_vec(filtered, original_last_role.as_deref());

        if let Value::Object(o) = body {
            o.insert("messages".to_string(), Value::Array(filtered.clone()));
        }

        // Check if thinking is enabled AND last message is from user
        let last_is_user = filtered
            .last()
            .and_then(|m| m.get("role"))
            .and_then(|r| r.as_str())
            == Some("user");

        // DeepSeek models also arrive behind OpenCode Go's /messages transport.
        // They carry the same thinking pass-back constraint as the official
        // DeepSeek provider (verified live 2026-08-15, PR #3332 discussion), so
        // they get the identical keep/placeholder handling below.
        // Extracted before the reverse pass borrows body mutably (restore needs it).
        let deepseek_served = provider == Some("deepseek")
            || (provider == Some("opencode-go") && is_deepseek_model(Some(model_str)));
        let body_thinking_type = body
            .get("thinking")
            .and_then(|t| t.get("type"))
            .and_then(|t| t.as_str())
            .map(|s| s.to_string());
        let thinking_enabled = last_is_user
            && (thinking_type.as_deref() == Some("enabled")
                || (deepseek_served && thinking_type.as_deref() == Some("adaptive")));

        // Pass 2 (reverse): add cache_control to last assistant + handle thinking for Anthropic
        let mut last_assistant_processed = false;
        let filtered_len = filtered.len();
        for i in (0..filtered_len).rev() {
            let Some(msg) = body
                .get_mut("messages")
                .and_then(|m| m.as_array_mut())
                .and_then(|a| a.get_mut(i))
            else {
                continue;
            };
            if msg.get("role").and_then(|r| r.as_str()) != Some("assistant") {
                continue;
            }
            if !msg.get("content").is_some_and(|c| c.is_array()) {
                continue;
            }
            // Add cache_control to last non-thinking block of first (from end) assistant with content
            // thinking/redacted_thinking blocks do not support cache_control
            if !last_assistant_processed {
                let content_len = msg.get("content").and_then(|c| c.as_array()).map(|a| a.len()).unwrap_or(0);
                if content_len > 0 {
                    let mut marked = false;
                    if let Some(content) = msg.get_mut("content").and_then(|c| c.as_array_mut()) {
                        for block in content.iter_mut().rev() {
                            let bt = block.get("type").and_then(|t| t.as_str()).map(|s| s.to_string());
                            if bt.as_deref() != Some(CLAUDE_BLOCK::THINKING)
                                && bt.as_deref() != Some(CLAUDE_BLOCK::REDACTED_THINKING)
                            {
                                if let Value::Object(o) = block {
                                    o.insert("cache_control".to_string(), json!({"type": "ephemeral"}));
                                }
                                marked = true;
                                break;
                            }
                        }
                    }
                    let _ = marked;
                    last_assistant_processed = true;
                }
            }

            // Handle thinking blocks for Anthropic-compatible endpoints.
            if handles_thinking_blocks(provider) || deepseek_served {
                let content = msg.get("content").and_then(|c| c.as_array()).cloned().unwrap_or_default();
                let mut has_tool_use = false;
                let mut has_kept_thinking = false;

                // Claude native: preserve valid signatures, drop invalid blocks.
                // anthropic-compatible: replace with default (safe fallback for lenient upstreams).
                // DeepSeek (official + opencode-go models): keep existing thinking as-is;
                // add an unsigned placeholder only if missing.
                // Every branch: a block with no visible thinking text goes — the upstream
                // Messages API rejects it outright (400 "each thinking block must contain
                // non-whitespace thinking"), and a valid signature does not save it.
                let is_claude_native = provider == Some("claude");
                let mut kept: Vec<Value> = Vec::new();
                for mut block in content {
                    let bt = block.get("type").and_then(|t| t.as_str()).map(|s| s.to_string());
                    let is_thinking = bt.as_deref() == Some(CLAUDE_BLOCK::THINKING)
                        || bt.as_deref() == Some(CLAUDE_BLOCK::REDACTED_THINKING);
                    if is_thinking {
                        // Anthropic accepts an empty-text block when its signature is genuine (newest models stream no thinking text).
                        let has_text = block
                            .get("thinking")
                            .and_then(|t| t.as_str())
                            .is_some_and(|s| !s.trim().is_empty());
                        let sig = block.get("signature").and_then(|s| s.as_str()).map(|s| s.to_string());
                        if !has_text
                            && !(is_claude_native
                                && is_keepable_claude_signature(sig.as_deref(), provider, Some(model_str)))
                        {
                            continue;
                        }
                        if is_claude_native {
                            if is_keepable_claude_signature(sig.as_deref(), provider, Some(model_str)) {
                                has_kept_thinking = true;
                                kept.push(block);
                            }
                        } else if deepseek_served {
                            has_kept_thinking = true;
                            kept.push(block);
                        } else {
                            if let Value::Object(o) = &mut block {
                                o.insert(
                                    "signature".to_string(),
                                    json!(DEFAULT_THINKING_CLAUDE_SIGNATURE),
                                );
                            }
                            has_kept_thinking = true;
                            kept.push(block);
                        }
                        continue;
                    }
                    if bt.as_deref() == Some(CLAUDE_BLOCK::TOOL_USE) {
                        has_tool_use = true;
                    }
                    kept.push(block);
                }

                // Non-Claude clients drop the signed blocks; put back the ones Anthropic issued for this turn.
                let mut has_kept = has_kept_thinking;
                if is_claude_native && !has_kept && has_tool_use {
                    // Scalars extracted up front (msg is a mutable borrow into body).
                    has_kept = has_kept || restore_signed_thinking(
                        msg,
                        body_thinking_type.as_deref(),
                        Some(model_str),
                        provider,
                        connection_id,
                    );
                    if has_kept_thinking != has_kept {
                        // restore mutated msg.content in place (JS: same array);
                        // sync kept so the final write below does not drop it.
                        if let Some(restored_content) = msg
                            .get("content")
                            .and_then(|c| c.as_array())
                            .cloned()
                        {
                            kept = restored_content;
                        }
                    }
                }
                has_kept_thinking = has_kept;

                // Add thinking block if thinking enabled + has tool_use but no thinking
                let mut final_content = kept;
                if thinking_enabled && !has_kept_thinking && has_tool_use {
                    final_content.insert(0, build_thinking_placeholder(provider, deepseek_served));
                }
                if let Value::Object(o) = msg {
                    o.insert("content".to_string(), Value::Array(final_content));
                }
            }
        }
    }

    // 3. Tools: filter built-in tools for non-Anthropic providers, then handle cache_control
    if body.get("tools").is_some_and(|t| t.is_array()) {
        // Strip built-in tools (e.g. web_search_20250305) and normalize to Anthropic-native shape
        // (drop `type` field, fold `function.{name,description,parameters}`) for non-Anthropic providers
        if provider != Some("claude") {
            // Provider-specific whitelist of Anthropic tool `type` values that the
            // upstream actually accepts. When the provider declares it
            // (e.g. DeepSeek — only web_search_*), keep only listed types; otherwise
            // keep the prior behaviour of dropping every non-function tool, which is
            // correct for OpenAI-compatible targets reached through this Claude-format
            // pass (their tools get normalized below to function-style).
            let supported_types = quirks.claude_supported_tool_types.clone();
            let has_whitelist = supported_types.is_some();
            let old_tools = body.get("tools").and_then(|t| t.as_array()).cloned().unwrap_or_default();
            let mut new_tools: Vec<Value> = Vec::new();
            for tool in &old_tools {
                let t = tool.get("type").and_then(|x| x.as_str()).map(|s| s.to_string());
                let keep = match t.as_deref() {
                    None => true,
                    Some("function") => true,
                    Some(tt) => match &supported_types {
                        Some(list) => list.iter().any(|x| x == tt),
                        None => false,
                    },
                };
                if !keep {
                    continue;
                }
                if tool.get("function").is_some_and(|f| !f.is_null()) {
                    new_tools.push(json!({
                        "name": tool["function"]["name"].clone(),
                        "description": tool["function"]["description"].clone(),
                        "input_schema": tool["function"]["parameters"].clone()
                    }));
                } else if has_whitelist {
                    // When the provider declared a supportedToolTypes whitelist, keep
                    // the surviving tools' `type` field intact — the upstream
                    // Anthropic-compatible endpoint (e.g. DeepSeek) requires it to
                    // route built-ins like web_search_* correctly. Without a
                    // whitelist, preserve prior behaviour and strip `type` so the
                    // tool is normalized to plain Anthropic shape.
                    new_tools.push(tool.clone());
                } else {
                    let mut rest = tool.as_object().cloned().unwrap_or_default();
                    rest.remove("type");
                    new_tools.push(Value::Object(rest));
                }
            }
            if let Value::Object(o) = body {
                o.insert("tools".to_string(), Value::Array(new_tools));
            }
        }

        let last_cacheable = {
            let tools_now = body.get("tools").and_then(|t| t.as_array()).cloned().unwrap_or_default();
            last_cacheable_tool_index(Some(&tools_now))
        };
        let tools_now = body.get("tools").and_then(|t| t.as_array()).cloned().unwrap_or_default();
        let mapped: Vec<Value> = tools_now
            .iter()
            .enumerate()
            .map(|(i, tool)| {
                let mut rest = tool.as_object().cloned().unwrap_or_default();
                rest.remove("cache_control");
                if last_cacheable >= 0 && i == last_cacheable as usize {
                    rest.insert("cache_control".to_string(), cache_control_1h());
                }
                Value::Object(rest)
            })
            .collect();
        if let Value::Object(o) = body {
            o.insert("tools".to_string(), Value::Array(mapped));
        }

        // Remove tools array and tool_choice if empty after filtering
        let empty_tools = body
            .get("tools")
            .and_then(|t| t.as_array())
            .is_some_and(|a| a.is_empty());
        if empty_tools {
            if let Value::Object(o) = body {
                o.remove("tools");
                o.remove("tool_choice");
            }
        }
    }

    // Anthropic itself reads images inside tool_result; other Anthropic-compatible
    // endpoints (OpenCode Go, Kimi, DeepSeek, GLM, MiniMax) accept image blocks
    // only as user content and silently drop them inside a tool result. Move a
    // tool's screenshot out of the result and into the same user turn.
    if provider != Some("claude")
        && !provider.is_some_and(|p| p.starts_with("anthropic-compatible"))
    {
        hoist_tool_result_images(body);
    }

    // A tool loop's final tool results: cached now, so the next step reads them.
    mark_final_tool_results(body);

    // Apply cloaking for OAuth tokens (billing header + fake user ID);
    // session_id in user_id must match X-Claude-Code-Session-Id for
    // fingerprint consistency. Mirror claude.js gating; `apply_cloaking`
    // itself no-ops for non-OAuth keys, so this stays fail-open.
    if body.is_object()
        && (provider == Some("claude")
            || provider.is_some_and(|p| p.starts_with("anthropic-compatible")))
        && api_key.is_some()
    {
        let sid = session_id
            .filter(|s| !s.is_empty())
            .or_else(|| params.session_id.as_deref().filter(|s| !s.is_empty()))
            .map(str::to_string)
            .unwrap_or_else(|| {
                crate::open_sse_utils_session_manager::resolve_session_id(
                    &crate::open_sse_utils_session_manager::ResolveSessionIdentityOptions {
                        headers: raw_headers.cloned(),
                        body: Some(body.clone()),
                        connection_id: connection_id.map(str::to_string),
                        scope: "claude".to_string(),
                        ..Default::default()
                    },
                )
            });
        *body = crate::open_sse_utils_claude_cloaking::apply_cloaking(
            body,
            api_key,
            Some(sid.as_str()),
        );
    }

    body
}

/// `isDeepSeekModel(modelId)` lokal (`providers/models/helpers.js` asal).
// ponytail: providers/models/helpers.rs masih stub Fase 0 di luar scope —
// regex lokal `/^deepseek-/i` pada base name (strip suffix `(...)` dan segmen
// path) mengikuti asal; upgrade path: import dari providers saat diport.
fn is_deepseek_model(model: Option<&str>) -> bool {
    let Some(model) = model.filter(|s| !s.is_empty()) else {
        return false;
    };
    let clean = {
        let trimmed_end = model.trim_end();
        match trimmed_end.rfind('(') {
            Some(i) if trimmed_end.ends_with(')') && !trimmed_end[i..].contains('(') => {
                trimmed_end[..i].trim()
            }
            _ => trimmed_end,
        }
    };
    // strip trailing "(...)" suffix seperti replace(/\([^()]+\)\s*$/, "")
    let clean = {
        let c = clean;
        if let Some(open) = c.rfind('(') {
            if c[open..].ends_with(')') && !c[open + 1..c.len() - 1].contains('(') {
                c[..open].trim()
            } else {
                c
            }
        } else {
            c
        }
    };
    let base = clean.rsplit('/').next().unwrap_or(clean);
    base.len() >= "deepseek-".len()
        && base[.. "deepseek-".len()].eq_ignore_ascii_case("deepseek-")
}

#[cfg(test)]
mod cloaking_wiring_tests {
    use super::*;

    fn text_contains_billing(value: &Value) -> bool {
        serde_json::to_string(value)
            .unwrap_or_default()
            .contains("x-anthropic-billing-header:")
    }

    #[test]
    fn apply_cloaking_second_call_is_noop_and_preserves_user_id() {
        let body = json!({
            "model": "claude-opus-4-8",
            "system": "be helpful",
            "messages": [{"role": "user", "content": "hi"}]
        });
        let once = crate::open_sse_utils_claude_cloaking::apply_cloaking(
            &body,
            Some("sk-ant-oat-test"),
            Some("11111111-1111-4111-8111-111111111111"),
        );
        let twice = crate::open_sse_utils_claude_cloaking::apply_cloaking(
            &once,
            Some("sk-ant-oat-test"),
            Some("22222222-2222-4222-8222-222222222222"),
        );
        assert_eq!(once, twice);
        assert_eq!(
            once["system"][0]["text"]
                .as_str()
                .map(|t| t.starts_with("x-anthropic-billing-header:"))
                .unwrap_or(false),
            true
        );

        let with_user_id = json!({
            "model": "claude-opus-4-8",
            "messages": [{"role": "user", "content": "hi"}],
            "metadata": {"user_id": "keep-me"}
        });
        let out = crate::open_sse_utils_claude_cloaking::apply_cloaking(
            &with_user_id,
            Some("sk-ant-oat-test"),
            Some("33333333-3333-4333-8333-333333333333"),
        );
        assert_eq!(out["metadata"]["user_id"], json!("keep-me"));
    }

    #[test]
    fn prepare_claude_request_cloaks_only_oauth_for_claude_providers() {
        let params = PrepareClaudeParams::default();
        let sid = "11111111-1111-4111-8111-111111111111";
        let mut body = json!({
            "model": "claude-opus-4-8",
            "messages": [{"role": "user", "content": "hi"}]
        });
        prepare_claude_request(
            &mut body,
            Some("claude"),
            Some("sk-ant-oat-test"),
            None,
            None,
            Some(sid),
            &params,
        );
        assert!(text_contains_billing(&body));
        let user_id = body["metadata"]["user_id"].as_str().expect("fake user_id set");
        let identity: Value = serde_json::from_str(user_id).expect("user_id is JSON");
        assert_eq!(identity["session_id"], json!(sid));

        let mut non_oauth = json!({
            "model": "claude-opus-4-8",
            "messages": [{"role": "user", "content": "hi"}]
        });
        prepare_claude_request(
            &mut non_oauth,
            Some("claude"),
            Some("sk-ant-api-key"),
            None,
            None,
            Some(sid),
            &params,
        );
        assert!(!text_contains_billing(&non_oauth));
        assert!(non_oauth["metadata"]["user_id"].is_null());

        let mut wrong_provider = json!({
            "model": "claude-opus-4-8",
            "messages": [{"role": "user", "content": "hi"}]
        });
        prepare_claude_request(
            &mut wrong_provider,
            Some("openai"),
            Some("sk-ant-oat-test"),
            None,
            None,
            Some(sid),
            &params,
        );
        assert!(!text_contains_billing(&wrong_provider));
    }
}
