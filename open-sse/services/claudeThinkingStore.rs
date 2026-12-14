//! Port dari 9router `open-sse/services/claudeThinkingStore.js` (221 baris).
//! Mapping nama JS->Rust snake_case: `storeClaudeThinking` ->
//! [`store_claude_thinking`], `restoreClaudeThinking` ->
//! [`restore_claude_thinking`], `forgetClaudeThinking` ->
//! [`forget_claude_thinking`], `rememberClaudeSignatures` ->
//! [`remember_claude_signatures`], `isKnownClaudeSignature` ->
//! [`is_known_claude_signature`], `buildThinkingRecoveryBody` ->
//! [`build_thinking_recovery_body`], `clearClaudeThinkingStore` ->
//! [`clear_claude_thinking_store`], `getClaudeThinkingStoreSize` ->
//! [`get_claude_thinking_store_size`].
//!
//! In-memory only, tanpa persistensi dan tanpa log atas
//! signature/thinking content. `Mutex` yang poison diperlakukan
//! fail-closed (store false, prune/no-op, restore None, seen false,
//! recovery None) tanpa panic keluar; [`clear_claude_thinking_store`]
//! tetap membersihkan state.
//!
//! Format blok Claude ditangani sebagai `serde_json::Value`: caller
//! menemukan `content` di request/response-nya dan meneruskan
//! referensinya atau `None` bila campo tidak bertipe array. Nilai
//! string hilang menjadi `None` (setara `typeof !== "string"` di JS).
//!
//! ponytail: `std::collections::HashMap` + dua `VecDeque` meniru urutan
//! insert `Map` JS untuk eviction oldest-first dan urutan iterasi
//! `seenSignatures` pada loop prune asal; naikkan ke `IndexMap` bila
//! urutan iterasi umum dibutuhkan.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// `TTL_MS` asal: 1 jam.
pub const TTL_MS: u64 = 1000 * 60 * 60;
pub const MAX_ENTRIES: usize = 1000;
pub const MAX_ENTRY_CHARS: usize = 2 * 1024 * 1024;
pub const MAX_TOTAL_CHARS: usize = 64 * 1024 * 1024;
/// `SEEN_TTL_MS` asal: 12 jam.
pub const SEEN_TTL_MS: u64 = 1000 * 60 * 60 * 12;
pub const MAX_SEEN: usize = 50_000;

#[derive(Clone)]
struct Segment {
    tool_use_id: String,
    blocks: Vec<Value>,
}

struct Entry {
    binding: String,
    segments: Vec<Segment>,
    size: usize,
    expires_at: u64,
}

#[derive(Default)]
struct State {
    entries: HashMap<String, Entry>,
    /// Urutan insert `entries` (pengganti preserving-order `Map` JS
    /// untuk oldest-first): key tertua di depan.
    entry_order: VecDeque<String>,
    seen: HashMap<String, u64>,
    /// Urutan insert `seen` (dipakai iterasi loop prune asal).
    seen_order: VecDeque<String>,
    total_chars: usize,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::default()));

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// `normalizeModel` asal: non-string -> `""`; trim+lowercase, leaf
/// setelah `/` terakhir, hapus suffix `(...)`/`[...]` di akhir, lalu
/// hapus `-YYYYYYYY` 8 digit di akhir.
fn normalize_model(model: Option<&str>) -> String {
    let Some(model) = model else {
        return String::new();
    };
    let leaf = model
        .trim()
        .to_lowercase()
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_string();
    let leaf = strip_trailing_suffix(&leaf);
    strip_trailing_date(&leaf)
}

/// `/\s*(\([^()]*\)|\[[^\[\]]*\])\s*$/` — suffix kurung siku/kurung
/// terakhir yang isinya tidak mengandung pasangan kurung sejenis.
fn strip_trailing_suffix(leaf: &str) -> String {
    let trimmed = leaf.trim_end();
    let Some(last) = trimmed.chars().last() else {
        return leaf.to_string();
    };
    let (open, close) = match last {
        ')' => ('(', ')'),
        ']' => ('[', ']'),
        _ => return leaf.to_string(),
    };
    let Some(open_idx) = trimmed.rfind(open) else {
        return leaf.to_string();
    };
    let inner = &trimmed[open_idx + open.len_utf8()..trimmed.len() - close.len_utf8()];
    if inner.contains(open) || inner.contains(close) {
        return leaf.to_string();
    }
    trimmed[..open_idx].trim_end().to_string()
}

/// `/-\d{8}$/` — delapan digit ASCII di akhir setelah `-`.
fn strip_trailing_date(leaf: &str) -> String {
    let bytes = leaf.as_bytes();
    if bytes.len() >= 9
        && bytes[bytes.len() - 9] == b'-'
        && bytes[bytes.len() - 8..].iter().all(u8::is_ascii_digit)
    {
        leaf[..bytes.len() - 9].to_string()
    } else {
        leaf.to_string()
    }
}

fn binding_key(provider: Option<&str>, model: Option<&str>, connection_id: Option<&str>) -> Option<String> {
    let provider = provider.filter(|p| !p.is_empty())?;
    let connection_id = connection_id.filter(|c| !c.is_empty())?;
    let m = normalize_model(model);
    if m.is_empty() {
        return None;
    }
    Some(format!("{provider}\u{0}{m}\u{0}{connection_id}"))
}

/// `blockSize` asal pada blok replayable (sudah dinormalisasi).
fn block_size(block: &Value) -> usize {
    let len = |key: &str| block.get(key).and_then(Value::as_str).map(|s| s.encode_utf16().count()).unwrap_or(0);
    if block.get("type").and_then(Value::as_str) == Some("thinking") {
        len("thinking") + len("signature")
    } else {
        len("data")
    }
}

fn delete_key(state: &mut State, key: &str) {
    if let Some(entry) = state.entries.remove(key) {
        state.total_chars = state.total_chars.saturating_sub(entry.size);
    }
}

/// `prune(now)` asal: buang kedaluwarsa, lalu oldest-first sampai
/// `size <= MAX_ENTRIES` dan `totalChars <= MAX_TOTAL_CHARS`.
/// Entri antrean yatim (key sudah terhapus) dibuang tanpa menghabiskan
/// kuota eviction — ekuivalen `keys().next()` pada `Map` hidup.
fn prune(state: &mut State, now: u64) {
    state.entries.retain(|_, entry| entry.expires_at > now);
    while state.entries.len() > MAX_ENTRIES || state.total_chars > MAX_TOTAL_CHARS {
        let Some(oldest) = pop_live_oldest(state) else {
            break;
        };
        delete_key(state, &oldest);
    }
    state.entry_order.retain(|k| state.entries.contains_key(k));
}

fn pop_live_oldest(state: &mut State) -> Option<String> {
    while let Some(key) = state.entry_order.pop_front() {
        if state.entries.contains_key(&key) {
            return Some(key);
        }
    }
    None
}

/// `replayableBlock` asal: null bila blok tidak bisa direplay persis.
fn replayable_block(block: &Value) -> Option<Value> {
    match block.get("type").and_then(Value::as_str) {
        Some("thinking") => {
            let signature = block.get("signature").and_then(Value::as_str).filter(|s| !s.is_empty())?;
            let thinking = block.get("thinking").and_then(Value::as_str).unwrap_or("");
            Some(json!({ "type": "thinking", "thinking": thinking, "signature": signature }))
        }
        Some("redacted_thinking") => {
            let data = block.get("data").and_then(Value::as_str).filter(|s| !s.is_empty())?;
            Some(json!({ "type": "redacted_thinking", "data": data }))
        }
        _ => None,
    }
}

/// `collectSegments` asal: satu segment per `tool_use` berisi blok
/// signed yang mendahuluinya; turn tak lengkap (blok thinking tidak
/// replayable, thinking setelah `tool_use` terakhir, size 0, atau
/// `> MAX_ENTRY_CHARS`) -> `None`.
fn collect_segments(content: &[Value]) -> Option<(Vec<Segment>, usize)> {
    let mut segments: Vec<Segment> = Vec::new();
    let mut pending: Vec<Value> = Vec::new();
    let mut size: usize = 0;
    for block in content {
        match block.get("type").and_then(Value::as_str) {
            Some("thinking") | Some("redacted_thinking") => {
                let replayable = replayable_block(block)?;
                size += block_size(&replayable);
                pending.push(replayable);
            }
            Some("tool_use") => {
                if let Some(id) = block.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                    segments.push(Segment {
                        tool_use_id: id.to_string(),
                        blocks: std::mem::take(&mut pending),
                    });
                }
            }
            _ => {}
        }
    }
    if segments.is_empty() || !pending.is_empty() || size == 0 || size > MAX_ENTRY_CHARS {
        return None;
    }
    Some((segments, size))
}

/// `storeClaudeThinking` — ingat signed thinking dari satu assistant
/// turn di bawah setiap `tool_use` id-nya. `content` adalah array
/// content Claude terurut; blok lain diabaikan. Poisoned lock atau
/// binding tak lengkap -> `false`.
pub fn store_claude_thinking(
    content: Option<&Value>,
    provider: Option<&str>,
    model: Option<&str>,
    connection_id: Option<&str>,
) -> bool {
    let Some(key) = binding_key(provider, model, connection_id) else {
        return false;
    };
    let Some(content) = content.and_then(Value::as_array) else {
        return false;
    };
    let Some((segments, size)) = collect_segments(content) else {
        return false;
    };

    let mut state = match STATE.lock() {
        Ok(g) => g,
        Err(_) => return false,
    };
    let now = now_ms();
    for segment in &segments {
        let id = &segment.tool_use_id;
        delete_key(&mut state, id);
        if !state.entries.contains_key(id) && !state.entry_order.contains(id) {
            state.entry_order.push_back(id.clone());
        }
        state.entries.insert(
            id.clone(),
            Entry {
                binding: key.clone(),
                segments: segments.clone(),
                size,
                expires_at: now + TTL_MS,
            },
        );
        state.total_chars += size;
    }
    prune(&mut state, now);
    true
}

/// `restoreClaudeThinking` — salinan segar segment untuk `toolUseId`
/// pertama yang dikenal, atau `None` bila tidak ada yang tersimpan
/// atau binding (provider + model + connection) berbeda pada record
/// pertama yang dikenal. Poisoned lock -> `None`.
pub fn restore_claude_thinking(
    tool_use_ids: Option<&Value>,
    provider: Option<&str>,
    model: Option<&str>,
    connection_id: Option<&str>,
) -> Option<Value> {
    let key = binding_key(provider, model, connection_id)?;
    let ids = tool_use_ids?.as_array()?;
    if ids.is_empty() {
        return None;
    }
    let mut state = STATE.lock().ok()?;
    prune(&mut state, now_ms());
    for id in ids {
        let Some(id) = id.as_str() else {
            continue;
        };
        let Some(entry) = state.entries.get(id) else {
            continue;
        };
        if entry.binding != key {
            return None;
        }
        let segments: Vec<Value> = entry
            .segments
            .iter()
            .map(|s| json!({ "toolUseId": s.tool_use_id, "blocks": s.blocks }))
            .collect();
        return Some(Value::Array(segments));
    }
    None
}

/// `forgetClaudeThinking` — hapus semua stored turn yang memuat salah
/// satu id yang diberikan. Non-array -> no-op; poisoned lock -> no-op.
pub fn forget_claude_thinking(tool_use_ids: Option<&Value>) {
    let Some(ids) = tool_use_ids.and_then(Value::as_array) else {
        return;
    };
    // ponytail: bentuk publik menerima `Option<&Value>` agar caller
    // dengan id terstruktur mentah bisa meneruskan apa adanya; caller
    // internal memakai slice langsung di bawah.
    let ids: Vec<&str> = ids.iter().filter_map(Value::as_str).collect();
    forget_by_ids(&ids);
}

fn forget_by_ids(ids: &[&str]) {
    let mut state = match STATE.lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    forget_in_state(&mut state, ids);
}

fn forget_in_state(state: &mut State, ids: &[&str]) {
    let mut doomed: HashSet<String> = HashSet::new();
    for id in ids {
        if let Some(entry) = state.entries.get(*id) {
            for segment in &entry.segments {
                doomed.insert(segment.tool_use_id.clone());
            }
        }
    }
    for id in &doomed {
        delete_key(state, id);
    }
}

fn seen_key(provider: Option<&str>, model: Option<&str>, signature: Option<&str>) -> Option<String> {
    let provider = provider.filter(|p| !p.is_empty())?;
    let signature = signature.filter(|s| !s.is_empty())?;
    let m = normalize_model(model);
    if m.is_empty() {
        return None;
    }
    let digest = Sha256::digest(signature.as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    Some(format!("{provider}\u{0}{m}\u{0}{hex}"))
}

/// `rememberClaudeSignatures` — ingat setiap signature thinking dalam
/// array `content` response Anthropic (key provider + normalized
/// model + sha256 hex), dengan LRU sederhana delete+insert dan loop
/// prune persis asal: berhenti pada entri valid pertama dalam batas,
/// selain itu hapus entri kedaluwarsa/overflow dari depan.
/// Poisoned lock -> no-op.
pub fn remember_claude_signatures(content: Option<&Value>, provider: Option<&str>, model: Option<&str>) {
    let Some(content) = content.and_then(Value::as_array) else {
        return;
    };
    let mut state = match STATE.lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    remember_in_state(&mut state, content, provider, model, now_ms());
}

fn remember_in_state(state: &mut State, content: &[Value], provider: Option<&str>, model: Option<&str>, now: u64) {
    for block in content {
        if block.get("type").and_then(Value::as_str) != Some("thinking") {
            continue;
        }
        let Some(key) = seen_key(provider, model, block.get("signature").and_then(Value::as_str)) else {
            continue;
        };
        state.seen.remove(&key);
        state.seen_order.retain(|k| k != &key);
        state.seen.insert(key.clone(), now + SEEN_TTL_MS);
        state.seen_order.push_back(key);
    }
    while let Some(front) = state.seen_order.front().cloned() {
        let within = state.seen.get(&front).is_some_and(|&exp| exp > now)
            && state.seen.len() <= MAX_SEEN;
        if within {
            break;
        }
        state.seen_order.pop_front();
        state.seen.remove(&front);
    }
}

/// `isKnownClaudeSignature` — true bila gateway ini melihat Anthropic
/// mengeluarkan `signature` untuk provider + model yang sama dan
/// belum kedaluwarsa. Poisoned lock -> `false`.
pub fn is_known_claude_signature(signature: Option<&str>, provider: Option<&str>, model: Option<&str>) -> bool {
    let Some(key) = seen_key(provider, model, signature) else {
        return false;
    };
    let state = match STATE.lock() {
        Ok(g) => g,
        Err(_) => return false,
    };
    state.seen.get(&key).is_some_and(|&exp| exp > now_ms())
}

/// `storedOwner` asal: toolUseId pertama (urutan insert) yang
/// segment-nya memuat blok yang sama (type + signature/data).
fn stored_owner(state: &State, block: &Value) -> Option<String> {
    let replayable = replayable_block(block)?;
    let same = |b: &Value| {
        if b.get("type") != replayable.get("type") {
            return false;
        }
        if replayable.get("type").and_then(Value::as_str) == Some("thinking") {
            b.get("signature") == replayable.get("signature")
        } else {
            b.get("data") == replayable.get("data")
        }
    };
    for id in state.entry_order.iter() {
        let Some(entry) = state.entries.get(id) else {
            continue;
        };
        if entry.segments.iter().any(|s| s.blocks.iter().any(&same)) {
            return Some(id.clone());
        }
    }
    None
}

/// Dua pola `THINKING_REJECTED_RE` asal, diterjemahkan manual
/// case-insensitive (tidak ada crate regex di workspace):
/// - `invalid\s+[`'"]?signature[`'"]?\s+in\s+[`'"]?thinking[`'"]?\s+block`
/// - `thinking[`'"]?\s+or\s+[`'"]?redacted_thinking[`'"]?\s+blocks\s+in\s+the\s+latest\s+assistant\s+message\s+cannot\s+be\s+modified`
fn thinking_rejected(error_text: &str) -> bool {
    let chars: Vec<char> = error_text.chars().collect();
    if invalid_signature_in_thinking(&chars) {
        return true;
    }
    thinking_blocks_cannot_be_modified(&chars)
}

fn skip_ws(chars: &[char], mut i: usize) -> usize {
    // JS `\s`: [ \t\n\v\f\r \u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000\ufeff]
    while i < chars.len() && is_js_space(chars[i]) {
        i += 1;
    }
    i
}

fn is_js_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r'
        | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
        | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

fn skip_quote(chars: &[char], mut i: usize) -> usize {
    if i < chars.len() && matches!(chars[i], '`' | '\'' | '"') {
        i += 1;
    }
    i
}

/// JS [`'"]?\s+ — quote opsional lalu whitespace wajib (`None` bila
/// tidak ada whitespace).
fn quote_opt_req_ws(chars: &[char], i: usize) -> Option<usize> {
    let after_quote = skip_quote(chars, i);
    let after_ws = skip_ws(chars, after_quote);
    if after_ws == after_quote {
        None
    } else {
        Some(after_ws)
    }
}

/// JS \s+[`'"]? — whitespace wajib lalu quote opsional.
fn req_ws_quote_opt(chars: &[char], i: usize) -> Option<usize> {
    let after_ws = skip_ws(chars, i);
    if after_ws == i {
        None
    } else {
        Some(skip_quote(chars, after_ws))
    }
}

fn matches_word(chars: &[char], i: usize, word: &str) -> Option<usize> {
    // Case-insensitive (flag `i`); kata regex literal ASCII.
    let end = i.checked_add(word.len())?;
    if end > chars.len() {
        return None;
    }
    for (offset, wc) in word.chars().enumerate() {
        if !chars[i + offset].eq_ignore_ascii_case(&wc) {
            return None;
        }
    }
    Some(end)
}

fn invalid_signature_in_thinking(chars: &[char]) -> bool {
    for start in 0..chars.len() {
        let Some(end) = matches_word(chars, start, "invalid") else {
            continue;
        };
        let Some(i) = req_ws_quote_opt(chars, end) else {
            continue;
        };
        let Some(end) = matches_word(chars, i, "signature") else {
            continue;
        };
        let Some(i) = req_ws_quote_opt(chars, skip_quote(chars, end)) else {
            continue;
        };
        let Some(end) = matches_word(chars, i, "in") else {
            continue;
        };
        let Some(i) = req_ws_quote_opt(chars, skip_quote(chars, end)) else {
            continue;
        };
        let Some(end) = matches_word(chars, i, "thinking") else {
            continue;
        };
        let Some(i) = req_ws_quote_opt(chars, skip_quote(chars, end)) else {
            continue;
        };
        if matches_word(chars, i, "block").is_some() {
            return true;
        }
    }
    false
}

fn thinking_blocks_cannot_be_modified(chars: &[char]) -> bool {
    for start in 0..chars.len() {
        let Some(end) = matches_word(chars, start, "thinking") else {
            continue;
        };
        // [`'"]?\s+or\s+[`'"]?redacted_thinking...
        let Some(i) = quote_opt_req_ws(chars, end) else {
            continue;
        };
        let Some(end) = matches_word(chars, i, "or") else {
            continue;
        };
        let Some(i) = req_ws_quote_opt(chars, end) else {
            continue;
        };
        let Some(end) = matches_word(chars, i, "redacted_thinking") else {
            continue;
        };
        // `redacted_thinking[`'"]?\s+blocks` — quote SEBELUM whitespace.
        let Some(mut pos) = quote_opt_req_ws(chars, end) else {
            continue;
        };
        // `blocks\s+in\s+the\s+latest\s+assistant\s+message\s+cannot\s+be\s+modified`
        let words = ["blocks", "in", "the", "latest", "assistant", "message", "cannot", "be", "modified"];
        let mut matched = true;
        for (idx, word) in words.iter().enumerate() {
            let Some(end) = matches_word(chars, pos, word) else {
                matched = false;
                break;
            };
            if idx + 1 < words.len() {
                match req_ws_quote_opt(chars, end) {
                    Some(next) => pos = next,
                    None => {
                        matched = false;
                        break;
                    }
                }
            }
        }
        if matched {
            return true;
        }
    }
    false
}

/// `buildThinkingRecoveryBody` — safety net sinkron: bila `error_text`
/// cocok pola penolakan thinking dan ada blok restored milik store,
/// lupakan owner-nya dan kembalikan salinan dangkal `body` tanpa blok
/// itu; selain itu `None`. Hanya pesan `assistant` yang diubah;
/// pesan non-assistant tidak disentuh. Lock disiapkan sekali selama
/// pemeriksaan owner agar tidak TOCTOU; forget dilakukan di lock yang
/// sama. Poisoned lock -> `None`.
pub fn build_thinking_recovery_body(error_text: &str, body: &Value) -> Option<Value> {
    let messages = body.get("messages").and_then(Value::as_array)?;
    let mut state = STATE.lock().ok()?;
    if state.entries.is_empty() {
        return None;
    }
    if !thinking_rejected(error_text) {
        return None;
    }

    let mut owners: Vec<String> = Vec::new();
    let mut changed = false;
    let new_messages: Vec<Value> = messages
        .iter()
        .map(|msg| {
            if msg.get("role").and_then(Value::as_str) != Some("assistant") {
                return msg.clone();
            }
            let Some(content) = msg.get("content").and_then(Value::as_array) else {
                return msg.clone();
            };
            let kept: Vec<Value> = content
                .iter()
                .filter(|block| {
                    let ty = block.get("type").and_then(Value::as_str);
                    if ty != Some("thinking") && ty != Some("redacted_thinking") {
                        return true;
                    }
                    match stored_owner(&state, block) {
                        Some(owner) => {
                            owners.push(owner);
                            false
                        }
                        None => true,
                    }
                })
                .cloned()
                .collect();
            if kept.len() == content.len() {
                msg.clone()
            } else {
                changed = true;
                let mut copy = msg.clone();
                if let Some(obj) = copy.as_object_mut() {
                    obj.insert("content".to_string(), Value::Array(kept));
                }
                copy
            }
        })
        .collect();

    if owners.is_empty() {
        return None;
    }
    let owner_refs: Vec<&str> = owners.iter().map(String::as_str).collect();
    forget_in_state(&mut state, &owner_refs);
    let _ = changed;
    let mut out = body.clone();
    if let Some(obj) = out.as_object_mut() {
        obj.insert("messages".to_string(), Value::Array(new_messages));
    }
    Some(out)
}

/// `clearClaudeThinkingStore`.
pub fn clear_claude_thinking_store() {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.entries.clear();
    state.entry_order.clear();
    state.seen.clear();
    state.seen_order.clear();
    state.total_chars = 0;
}

/// `getClaudeThinkingStoreSize` — jumlah entry saat ini. Memakai
/// `into_inner()` pada poison agar ukuran tetap terbaca setelah
/// panic di thread lain; state terkorupsi terburuk memang kosong.
pub fn get_claude_thinking_store_size() -> usize {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.entries.len()
}

pub fn module_name() -> &'static str {
    "open-sse/services/claudeThinkingStore.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    // ponytail: store global dipakai semua test; serialisasikan agar
    // clear/size tidak bentrok antar test paralel.
    static TEST_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

    // ponytail: seam waktu internal `*_at` di bawah hanya untuk
    // menguji TTL/cap tanpa API publik baru; bila test suite chatCore
    // (slice pemanggil) menguji jalur publik penuh, seam ini boleh
    // dibuang.
    fn store_at(
        content: &Value,
        provider: Option<&str>,
        model: Option<&str>,
        connection_id: Option<&str>,
        now: u64,
    ) -> bool {
        let Some(key) = binding_key(provider, model, connection_id) else {
            return false;
        };
        let Some(content) = content.as_array() else {
            return false;
        };
        let Some((segments, size)) = collect_segments(content) else {
            return false;
        };
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        for segment in &segments {
            let id = &segment.tool_use_id;
            delete_key(&mut state, id);
            if !state.entries.contains_key(id) && !state.entry_order.contains(id) {
                state.entry_order.push_back(id.clone());
            }
            state.entries.insert(
                id.clone(),
                Entry {
                    binding: key.clone(),
                    segments: segments.clone(),
                    size,
                    expires_at: now + TTL_MS,
                },
            );
            state.total_chars += size;
        }
        prune(&mut state, now);
        true
    }

    fn restore_at(
        tool_use_ids: &Value,
        provider: Option<&str>,
        model: Option<&str>,
        connection_id: Option<&str>,
        now: u64,
    ) -> Option<Value> {
        let key = binding_key(provider, model, connection_id)?;
        let ids = tool_use_ids.as_array()?;
        if ids.is_empty() {
            return None;
        }
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        prune(&mut state, now);
        for id in ids {
            let Some(id) = id.as_str() else {
                continue;
            };
            let Some(entry) = state.entries.get(id) else {
                continue;
            };
            if entry.binding != key {
                return None;
            }
            let segments: Vec<Value> = entry
                .segments
                .iter()
                .map(|s| json!({ "toolUseId": s.tool_use_id, "blocks": s.blocks }))
                .collect();
            return Some(Value::Array(segments));
        }
        None
    }

    fn bind() -> (Option<&'static str>, Option<&'static str>, Option<&'static str>) {
        (Some("claude"), Some("claude-opus-5-5"), Some("conn-a"))
    }

    fn turn() -> Value {
        json!([
            { "type": "thinking", "thinking": "", "signature": "SIG" },
            { "type": "tool_use", "id": "toolu_1", "name": "get_time", "input": {} },
        ])
    }

    #[test]
    fn store_restore_happy_and_deep_copy() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_claude_thinking_store();
        let (provider, model, conn) = bind();
        assert!(store_claude_thinking(Some(&turn()), provider, model, conn));
        let got = restore_claude_thinking(Some(&json!(["toolu_1"])), provider, model, conn)
            .expect("restore");
        assert_eq!(got[0]["toolUseId"], "toolu_1");
        assert_eq!(got[0]["blocks"][0]["signature"], "SIG");
        // Mutasi salinan tidak mengubah store.
        let mut got2 = got.clone();
        got2[0]["blocks"][0]["signature"] = json!("CHANGED");
        let again = restore_claude_thinking(Some(&json!(["toolu_1"])), provider, model, conn)
            .expect("restore again");
        assert_eq!(again[0]["blocks"][0]["signature"], "SIG");
    }

    #[test]
    fn binding_mismatch_returns_none() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_claude_thinking_store();
        let (provider, model, conn) = bind();
        assert!(store_claude_thinking(Some(&turn()), provider, model, conn));
        assert!(restore_claude_thinking(Some(&json!(["toolu_1"])), provider, Some("claude-opus-5-5"), Some("conn-b")).is_none());
        assert!(restore_claude_thinking(Some(&json!(["toolu_1"])), provider, Some("claude-sonnet-5-5"), conn).is_none());
        assert!(restore_claude_thinking(Some(&json!(["toolu_1"])), Some("anthropic"), model, conn).is_none());
        // Id kosong / non-array / tidak dikenal -> None.
        assert!(restore_claude_thinking(Some(&json!([])), provider, model, conn).is_none());
        assert!(restore_claude_thinking(Some(&json!("toolu_1")), provider, model, conn).is_none());
        assert!(restore_claude_thinking(None, provider, model, conn).is_none());
        assert!(restore_claude_thinking(Some(&json!(["zzz"])), provider, model, conn).is_none());
    }

    #[test]
    fn model_normalization_alias_suffix_date() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(normalize_model(Some("claude-opus-5-5-20261101")), "claude-opus-5-5");
        assert_eq!(normalize_model(Some("claude-opus-5-5[1m]")), "claude-opus-5-5");
        assert_eq!(normalize_model(Some("claude-opus-5-5(high)")), "claude-opus-5-5");
        assert_eq!(normalize_model(Some(" provider/Claude-Opus-5-5-20261101 ")), "claude-opus-5-5");
        assert_eq!(normalize_model(Some("x/y/claude-opus-5-5")), "claude-opus-5-5");
        assert_eq!(normalize_model(None), "");
        assert_eq!(normalize_model(Some("   ")), "");

        clear_claude_thinking_store();
        let (provider, _, conn) = bind();
        assert!(store_claude_thinking(Some(&turn()), provider, Some("claude-opus-5-5-20261101"), conn));
        assert!(restore_claude_thinking(Some(&json!(["toolu_1"])), provider, Some("claude-opus-5-5[1m]"), conn).is_some());
    }

    #[test]
    fn incomplete_and_oversize_return_false() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_claude_thinking_store();
        let (provider, model, conn) = bind();
        // Tanpa connectionId.
        assert!(!store_claude_thinking(Some(&turn()), provider, model, Some("")));
        assert!(!store_claude_thinking(Some(&turn()), provider, model, None));
        // Thinking tanpa signature (tidak replayable).
        let unsigned = json!([
            { "type": "thinking", "thinking": "x" },
            { "type": "tool_use", "id": "toolu_1" },
        ]);
        assert!(!store_claude_thinking(Some(&unsigned), provider, model, conn));
        // Thinking setelah tool_use terakhir (pending tidak kosong).
        let trailing = json!([
            { "type": "thinking", "thinking": "", "signature": "SIG" },
            { "type": "tool_use", "id": "toolu_1" },
            { "type": "thinking", "thinking": "", "signature": "SIG" },
            { "type": "tool_use", "id": "toolu_2" },
            { "type": "thinking", "thinking": "", "signature": "SIG" },
        ]);
        // segments non-empty + pending non-empty -> tolak.
        assert!(!store_claude_thinking(Some(&trailing), provider, model, conn));
        // tool_use lalu thinking tanpa tool_use sesudahnya: pending
        // tak terikat -> segmen kosong -> tolak juga.
        let trailing2 = json!([
            { "type": "tool_use", "id": "toolu_1" },
            { "type": "thinking", "thinking": "", "signature": "SIG" },
        ]);
        assert!(!store_claude_thinking(Some(&trailing2), provider, model, conn));
        // Tanpa tool_use / size 0.
        let no_tool = json!([{ "type": "thinking", "thinking": "", "signature": "SIG" }]);
        assert!(!store_claude_thinking(Some(&no_tool), provider, model, conn));
        let zero = json!([
            { "type": "tool_use", "id": "toolu_1" },
        ]);
        assert!(!store_claude_thinking(Some(&zero), provider, model, conn));
        // Oversize > MAX_ENTRY_CHARS (UTF-16 length pada thinking).
        let big = "x".repeat(MAX_ENTRY_CHARS + 1);
        let oversize = json!([
            { "type": "thinking", "thinking": big, "signature": "SIG" },
            { "type": "tool_use", "id": "toolu_1" },
        ]);
        assert!(!store_claude_thinking(Some(&oversize), provider, model, conn));
        // Non-array content.
        assert!(!store_claude_thinking(Some(&json!("nope")), provider, model, conn));
        assert!(!store_claude_thinking(None, provider, model, conn));
        assert_eq!(get_claude_thinking_store_size(), 0);
    }

    #[test]
    fn overwrite_forgets_all_and_total_chars() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_claude_thinking_store();
        let (provider, model, conn) = bind();
        let two = json!([
            { "type": "thinking", "thinking": "", "signature": "SIG" },
            { "type": "tool_use", "id": "toolu_1" },
            { "type": "thinking", "thinking": "", "signature": "SIG2" },
            { "type": "tool_use", "id": "toolu_2" },
        ]);
        assert!(store_claude_thinking(Some(&two), provider, model, conn));
        assert_eq!(get_claude_thinking_store_size(), 2);
        forget_claude_thinking(Some(&json!(["toolu_1"])));
        assert_eq!(get_claude_thinking_store_size(), 0);
        assert!(restore_claude_thinking(Some(&json!(["toolu_2"])), provider, model, conn).is_none());
        // Non-array aman.
        forget_claude_thinking(Some(&json!("toolu_1")));
        forget_claude_thinking(None);
    }

    #[test]
    fn seen_signature_hit_miss_and_alias() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_claude_thinking_store();
        let content = json!([{ "type": "thinking", "signature": "FUTURE" }]);
        remember_claude_signatures(Some(&content), Some("claude"), Some("claude-opus-5-5-20261101"));
        assert!(is_known_claude_signature(Some("FUTURE"), Some("claude"), Some("claude-opus-5-5")));
        assert!(is_known_claude_signature(Some("FUTURE"), Some("claude"), Some("claude-opus-5-5[1m]")));
        assert!(!is_known_claude_signature(Some("FUTURE"), Some("claude"), Some("claude-sonnet-5-5")));
        assert!(!is_known_claude_signature(Some("FUTURE"), Some("anthropic"), Some("claude-opus-5-5")));
        assert!(!is_known_claude_signature(Some("OTHER"), Some("claude"), Some("claude-opus-5-5")));
        assert!(!is_known_claude_signature(None, Some("claude"), Some("claude-opus-5-5")));
        assert!(!is_known_claude_signature(Some("FUTURE"), None, Some("claude-opus-5-5")));
    }

    #[test]
    fn recovery_only_when_regex_and_owner() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_claude_thinking_store();
        let (provider, model, conn) = bind();
        assert!(store_claude_thinking(Some(&turn()), provider, model, conn));
        let body = json!({
            "model": "claude-opus-5-5",
            "messages": [
                { "role": "user", "content": "hi" },
                { "role": "assistant", "content": turn() },
            ]
        });
        // Regex tidak cocok -> None.
        assert!(build_thinking_recovery_body("max_tokens: too large", &body).is_none());
        // Cocok + owner stored -> blok dibuang, owner dilupakan.
        let out = build_thinking_recovery_body(
            "Invalid `signature` in `thinking` block",
            &body,
        )
        .expect("recovery body");
        assert_eq!(out["messages"][1]["content"][0]["type"], "tool_use");
        assert_eq!(out["messages"][1]["content"].as_array().unwrap().len(), 1);
        assert_eq!(out["model"], "claude-opus-5-5");
        assert_eq!(get_claude_thinking_store_size(), 0);

        // Regex cocok tapi blok asing (tidak stored) -> None.
        assert!(store_claude_thinking(Some(&turn()), provider, model, conn));
        let foreign = json!({
            "model": "claude-opus-5-5",
            "messages": [
                { "role": "assistant", "content": [
                    { "type": "thinking", "thinking": "", "signature": "FOREIGN" },
                    { "type": "tool_use", "id": "toolu_9" },
                ]},
            ]
        });
        assert!(build_thinking_recovery_body("Invalid `signature` in `thinking` block", &foreign).is_none());
        // Pesan non-assistant tidak diubah walau bloknya cocok owner.
        let user_body = json!({
            "model": "claude-opus-5-5",
            "messages": [
                { "role": "user", "content": turn() },
            ]
        });
        assert!(build_thinking_recovery_body("Invalid `signature` in `thinking` block", &user_body).is_none());

        // Pola kedua.
        assert!(build_thinking_recovery_body(
            "`thinking` or `redacted_thinking` blocks in the latest assistant message cannot be modified",
            &body,
        ).is_some());
    }

    #[test]
    fn clear_and_size() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_claude_thinking_store();
        let (provider, model, conn) = bind();
        assert!(store_claude_thinking(Some(&turn()), provider, model, conn));
        let seen_content = json!([{ "type": "thinking", "signature": "FUTURE" }]);
        remember_claude_signatures(Some(&seen_content), provider, model);
        assert_eq!(get_claude_thinking_store_size(), 1);
        clear_claude_thinking_store();
        assert_eq!(get_claude_thinking_store_size(), 0);
        assert!(!is_known_claude_signature(Some("FUTURE"), provider, model));
    }

    #[test]
    fn ttl_expiry_via_internal_seam() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_claude_thinking_store();
        let (provider, model, conn) = bind();
        let now = 1_000_000u64;
        assert!(store_at(&turn(), provider, model, conn, now));
        assert!(restore_at(&json!(["toolu_1"]), provider, model, conn, now + TTL_MS - 1).is_some());
        assert!(restore_at(&json!(["toolu_1"]), provider, model, conn, now + TTL_MS).is_none());
    }

    #[test]
    fn cap_prune_oldest_first() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Fabrikasi state langsung agar cap tidak butuh 1001 turn.
        clear_claude_thinking_store();
        {
            let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
            for i in 0..1005 {
                let id = format!("toolu_{i}");
                state.entries.insert(
                    id.clone(),
                    Entry {
                        binding: "b".to_string(),
                        segments: vec![Segment {
                            tool_use_id: id.clone(),
                            blocks: vec![json!({ "type": "thinking", "thinking": "", "signature": "S" })],
                        }],
                        size: 1,
                        expires_at: u64::MAX,
                    },
                );
                state.entry_order.push_back(id);
                state.total_chars += 1;
            }
            prune(&mut state, 0);
            assert_eq!(state.entries.len(), MAX_ENTRIES);
            assert!(!state.entries.contains_key("toolu_0"));
            assert!(!state.entries.contains_key("toolu_4"));
            assert!(state.entries.contains_key("toolu_5"));
            assert!(state.entries.contains_key("toolu_1004"));
        }
    }

    #[test]
    fn seen_prune_loop_stops_at_valid() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_claude_thinking_store();
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let now = 5_000_000u64;
        state.seen.insert("old-expired".to_string(), now - 1);
        state.seen_order.push_back("old-expired".to_string());
        state.seen.insert("valid".to_string(), now + SEEN_TTL_MS);
        state.seen_order.push_back("valid".to_string());
        state.seen.insert("after-valid".to_string(), now - 1);
        state.seen_order.push_back("after-valid".to_string());
        remember_in_state(&mut state, &[], Some("claude"), Some("claude-opus-5-5"), now);
        assert!(!state.seen.contains_key("old-expired"));
        assert!(state.seen.contains_key("valid"));
        // Entri sesudah valid pertama tidak disentuh loop asal.
        assert!(state.seen.contains_key("after-valid"));
    }

    #[test]
    fn rejected_regex_manual() {
        assert!(thinking_rejected("Invalid `signature` in `thinking` block"));
        assert!(thinking_rejected("invalid signature in thinking block"));
        assert!(thinking_rejected("INVALID \"SIGNATURE\" IN 'THINKING' BLOCK"));
        assert!(thinking_rejected(
            "`thinking` or `redacted_thinking` blocks in the latest assistant message cannot be modified"
        ));
        assert!(thinking_rejected(
            "thinking or redacted_thinking blocks in the latest assistant message cannot be modified"
        ));
        assert!(!thinking_rejected("max_tokens: too large"));
        assert!(!thinking_rejected("invalidsignature in thinking block"));
        assert!(!thinking_rejected("thinking blocks in the latest assistant message cannot be modified"));
    }
}
