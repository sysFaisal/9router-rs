//! Port dari 9router `open-sse/translator/webTools.js` (572 baris).
//!
//! Terjemahan tool-call untuk provider web-cookie (DeepSeek Web, Perplexity
//! Web, dst.): (a) serialisasi array `tools` OpenAI menjadi kontrak
//! system-prompt pada sisi request, (b) parsing blok teks
//! `<tool>{...}</tool>` upstream kembali menjadi `tool_calls` OpenAI pada
//! sisi response. Semua export asal diport 1:1:
//! `getToolNonce -> get_tool_nonce`, `getRequestedToolNames ->
//! get_requested_tool_names`, `resolveRequestedToolName ->
//! resolve_requested_tool_name`, `parseLooseJsonObject ->
//! parse_loose_json_object`, `stripRanges -> strip_ranges`,
//! `toArgumentsString -> to_arguments_string`, `serializeToolsToPrompt ->
//! serialize_tools_to_prompt`, `parseToolCallsFromText ->
//! parse_tool_calls_from_text`, `prepareToolMessages ->
//! prepare_tool_messages`, `buildToolAwareResult ->
//! build_tool_aware_result` (`findTagBlocks` di `utils/tagBlocks.rs`).
//!
//! Perbedaan yang dipaksa port (tanpa crate `regex` baru):
//! - Pola regex asal diimplementasikan sebagai scanner manual yang setara
//!   untuk kasus yang diuji origin: tag literal apa adanya, tag
//!   `<tool_call(?:\s[^<>]*)?>` (run atribut berhenti di `<`/`>`), DSML
//!   invoke/parameter, code-fence, single-quote + literal Python, kunci
//!   tak dikutip, trailing comma. Indeks range adalah byte offset
//!   (JS: indeks UTF-16); setara untuk teks ASCII dan konsisten internal
//!   karena range berasal dari [`find_tag_blocks`] atas string yang sama.
//! - Nonce per-request: JS memakai `WeakMap` per identitas referensi
//!   `tools[]`; di Rust cache dipakai per fingerprint konten (serialisasi
//!   JSON array). Konten sama memberi nonce sama (deterministik per
//!   pemanggilan ulang), array berbeda konten hampir pasti berbeda nonce;
//!   semantik pengikatan hanya bergantung pada kesetaraan nonce.
//!   `Math.random().toString(36).slice(2, 10)` menjadi 8 char base36 dari
//!   `getrandom` (nonce JS hanya dibandingkan persamaannya, panjangnya
//!   tidak kontraktual).
//! - `findBareJsonCandidates` asal hanya didefinisikan, tidak pernah
//!   dipanggil (JSON telanjang memang tidak pernah dipromosikan menjadi
//!   tool_calls, lihat komentar hardening asal) — tidak diport.
//! - `parameters` pada DSML: asal memakai `JSON.parse` (kunci mengikuti
//!   urutan teks); di Rust `Map` serde_json mengikuti urutan insertion
//!   (fitur `preserve_order` ter-unify dari dependensi yang ada).
//!
//! ponytail: cache nonce dibatasi 512 entri (clear penuh saat penuh) —
//! WeakMap JS dibersihkan GC; fingerprint cache Rust tidak punya lifetime
//! referensi. Upgrade path: tidak perlu, batas ini jauh di atas jumlah
//! tools[] aktif bersamaan pada satu proses gateway lokal.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::open_sse_translator::open_sse_utils_tag_blocks::find_tag_blocks;

// ---------------------------------------------------------------------------
// Tipe hasil (objek JS asal)
// ---------------------------------------------------------------------------

/// Satu entri `getRequestedToolNames`: `{original, normalized}`.
#[derive(Debug, Clone)]
pub struct RequestedToolName {
    pub original: String,
    pub normalized: String,
}

/// Range `{start, end}` (indeks byte pada string yang sama).
#[derive(Debug, Clone, Copy)]
pub struct TextRange {
    pub start: usize,
    pub end: usize,
}

/// Hasil `parseToolCallsFromText`: `{content, toolCalls}`.
#[derive(Debug, Clone)]
pub struct ParseToolCallsResult {
    pub content: String,
    pub tool_calls: Option<Vec<Value>>,
}

/// Hasil `buildToolAwareResult`: `{content, toolCalls, finishReason}`.
#[derive(Debug, Clone)]
pub struct ToolAwareResult {
    pub content: String,
    pub tool_calls: Option<Vec<Value>>,
    pub finish_reason: String,
}

/// Hasil `prepareToolMessages`: `{hasTools, requestedTools, effectiveMessages}`.
#[derive(Debug, Clone)]
pub struct PrepareToolMessagesResult {
    pub has_tools: bool,
    pub requested_tools: Value,
    pub effective_messages: Vec<Value>,
}

// ---------------------------------------------------------------------------
// Helper kecil (toRecord, truthiness JS, stringifikasi JS)
// ---------------------------------------------------------------------------

fn to_record(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

/// Truthiness JS untuk nilai JSON (`undefined` diwakili `None`).
fn js_truthy(value: Option<&Value>) -> bool {
    match value {
        None => false,
        Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// `String(value)` JS untuk keperluan template nama tool.
fn js_to_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => {
            let f = n.as_f64().unwrap_or(0.0);
            if f == f.trunc() && f.abs() < 1e21 {
                format!("{}", f as i64)
            } else {
                n.to_string()
            }
        }
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".to_string(),
        Value::Array(items) => items
            .iter()
            .map(js_to_string)
            .collect::<Vec<String>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

// ---------------------------------------------------------------------------
// Nonce per-request (toolNonceMap WeakMap asal)
// ---------------------------------------------------------------------------

static TOOL_NONCE_MAP: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn tool_nonce_map() -> &'static Mutex<HashMap<String, String>> {
    TOOL_NONCE_MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn generate_tool_nonce() -> String {
    const DIGITS36: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut buf = [0u8; 8];
    if getrandom::fill(&mut buf).is_err() {
        // Fail-open deterministik: asal tidak pernah gagal (Math.random);
        // fallback dari waktu+pid hanya untuk menghasilkan nonce non-kosong.
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0)
            ^ (std::process::id() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        for (i, byte) in buf.iter_mut().enumerate() {
            let shift = (i % 8) * 8;
            *byte = ((seed >> shift) ^ (seed.wrapping_mul(0x2545_F491_4F6C_DD1D) >> shift)) as u8;
        }
    }
    buf.iter()
        .map(|b| DIGITS36[(*b % 36) as usize] as char)
        .collect()
}

/// `getToolNonce(tools)` — nonce stabil per array `tools` (konten sama =
/// nonce sama); `""` bila bukan array atau kosong.
pub fn get_tool_nonce(tools: Option<&[Value]>) -> String {
    let Some(tools) = tools else {
        return String::new();
    };
    if tools.is_empty() {
        return String::new();
    }
    let key = serde_json::to_string(&Value::Array(tools.to_vec())).unwrap_or_default();
    let mut map = tool_nonce_map()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(nonce) = map.get(&key) {
        return nonce.clone();
    }
    if map.len() >= 512 {
        map.clear();
    }
    let nonce = generate_tool_nonce();
    map.insert(key, nonce.clone());
    nonce
}

// ---------------------------------------------------------------------------
// Nama tool yang diminta (getRequestedToolNames + pencocokan fuzzy)
// ---------------------------------------------------------------------------

fn normalize_tool_name(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect()
}

/// `getRequestedToolNames(tools)` — nama unik (trim, dedup per `original`)
/// dengan bentuk ternormalisasi untuk pencocokan fuzzy.
pub fn get_requested_tool_names(tools: Option<&[Value]>) -> Vec<RequestedToolName> {
    let Some(tools) = tools else {
        return Vec::new();
    };
    let mut names = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for tool in tools {
        let Some(record) = to_record(tool) else {
            continue;
        };
        let fn_obj = record
            .get("function")
            .and_then(|f| to_record(f));
        let name = fn_obj
            .and_then(|f| f.get("name"))
            .and_then(Value::as_str)
            .map(|s| s.trim())
            .unwrap_or("");
        if name.is_empty() || !seen.insert(name.to_string()) {
            continue;
        }
        names.push(RequestedToolName {
            original: name.to_string(),
            normalized: normalize_tool_name(name),
        });
    }
    names
}

fn levenshtein_distance(a: &[char], b: &[char]) -> usize {
    if a == b {
        return 0;
    }
    if a.is_empty() {
        return b.len();
    }
    if b.is_empty() {
        return a.len();
    }
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        current[0] = i;
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            current[j] = std::cmp::min(
                std::cmp::min(current[j - 1] + 1, previous[j] + 1),
                previous[j - 1] + cost,
            );
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()]
}

fn score_tool_name(emitted: &str, requested: &RequestedToolName) -> f64 {
    if emitted == requested.original {
        return 1.0;
    }
    let normalized = normalize_tool_name(emitted);
    if normalized.is_empty() || requested.normalized.is_empty() {
        return 0.0;
    }
    if normalized == requested.normalized {
        return 0.98;
    }
    let shorter = std::cmp::min(normalized.len(), requested.normalized.len());
    let longer = std::cmp::max(normalized.len(), requested.normalized.len());
    if shorter >= 4
        && (normalized.contains(&requested.normalized)
            || requested.normalized.contains(&normalized))
    {
        return 0.86 - (longer - shorter) as f64 / std::cmp::max(longer, 1) as f64 / 4.0;
    }
    let distance = levenshtein_distance(
        &normalized.chars().collect::<Vec<_>>(),
        &requested.normalized.chars().collect::<Vec<_>>(),
    );
    let similarity = 1.0 - distance as f64 / std::cmp::max(longer, 1) as f64;
    if similarity >= 0.72 {
        similarity
    } else {
        0.0
    }
}

/// `resolveRequestedToolName(emitted, requestedTools)` — koreksi nama
/// hasil emit model ke nama tool yang diminta; `None` bila tidak ada
/// kandidat cukup kuat atau ambigu. Daftar kosong mengembalikan emit apa
/// adanya (asal: `return emitted`).
pub fn resolve_requested_tool_name(
    emitted: &str,
    requested_tools: &[RequestedToolName],
) -> Option<String> {
    if requested_tools.is_empty() {
        return Some(emitted.to_string());
    }
    let mut best: Option<RequestedToolName> = None;
    let mut best_score = 0.0f64;
    let mut second_best = 0.0f64;
    for requested in requested_tools {
        let score = score_tool_name(emitted, requested);
        if best.is_none() || score > best_score {
            if best.is_some() {
                second_best = best_score;
            }
            best = Some(requested.clone());
            best_score = score;
        } else if score > second_best {
            second_best = score;
        }
    }
    let best = best?;
    if best_score < 0.72 {
        return None;
    }
    if best_score < 0.98 && best_score - second_best < 0.08 {
        return None;
    }
    Some(best.original)
}

// ---------------------------------------------------------------------------
// JSON longgar (stripCodeFence, convertSingleQuotedStrings,
// replacePythonLiterals, normalizeLooseJson, parseLooseJsonObject)
// ---------------------------------------------------------------------------

/// `stripCodeFence(value)` — buang fence ```(json|javascript|js|python)?
/// di awal dan ``` di akhir (case-insensitive), lalu trim.
fn strip_code_fence(value: &str) -> String {
    let trimmed = value.trim();
    let mut rest = trimmed;
    if let Some(after) = rest.strip_prefix("```") {
        rest = after;
        let lower = after.to_lowercase();
        for lang in ["javascript", "python", "json", "js"] {
            if lower.starts_with(lang) {
                rest = &after[lang.len()..];
                break;
            }
        }
        rest = rest.trim_start();
    }
    if let Some(stripped) = rest.strip_suffix("```") {
        rest = stripped.trim_end();
    }
    rest.trim().to_string()
}

/// `convertSingleQuotedStrings(value)` — ubah string single-quote menjadi
/// double-quote (tanpa kesadaran konteks di luar flag dalam-string asal).
fn convert_single_quoted_strings(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    for ch in value.chars() {
        if escaped {
            if ch == '"' && in_single {
                result.push_str("\\\"");
            } else {
                result.push(ch);
            }
            escaped = false;
            continue;
        }
        if ch == '\\' {
            result.push(ch);
            escaped = true;
            continue;
        }
        if ch == '"' {
            if in_single {
                result.push_str("\\\"");
            } else {
                in_double = !in_double;
                result.push(ch);
            }
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            result.push('"');
            continue;
        }
        result.push(ch);
    }
    result
}

fn flush_python_token(token: &mut String, result: &mut String) {
    match token.as_str() {
        "True" => result.push_str("true"),
        "False" => result.push_str("false"),
        "None" => result.push_str("null"),
        other => result.push_str(other),
    }
    token.clear();
}

/// `replacePythonLiterals(value)` — True/False/None di luar string menjadi
/// true/false/null (backslash hanya me-escape di dalam string, persis asal).
fn replace_python_literals(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    let mut in_string = false;
    let mut escaped = false;
    let mut token = String::new();
    for ch in value.chars() {
        if escaped {
            if !token.is_empty() {
                flush_python_token(&mut token, &mut result);
            }
            result.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' {
            if !token.is_empty() {
                flush_python_token(&mut token, &mut result);
            }
            result.push(ch);
            escaped = in_string;
            continue;
        }
        if ch == '"' {
            if !token.is_empty() {
                flush_python_token(&mut token, &mut result);
            }
            in_string = !in_string;
            result.push(ch);
            continue;
        }
        if !in_string && ch.is_ascii_alphabetic() {
            token.push(ch);
            continue;
        }
        if !token.is_empty() {
            flush_python_token(&mut token, &mut result);
        }
        result.push(ch);
    }
    if !token.is_empty() {
        flush_python_token(&mut token, &mut result);
    }
    result
}

/// Setara regex asal `([{,]\s*)([A-Za-z_][A-Za-z0-9_-]*)(\s*:)` global:
/// kutip kunci tak dikutip yang muncul setelah `{` atau `,`.
fn quote_unquoted_keys(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::with_capacity(value.len());
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '{' || chars[i] == ',' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            let mut k = j;
            if k < chars.len() && (chars[k].is_ascii_alphabetic() || chars[k] == '_') {
                k += 1;
                while k < chars.len()
                    && (chars[k].is_ascii_alphanumeric() || chars[k] == '_' || chars[k] == '-')
                {
                    k += 1;
                }
            }
            if k > j {
                let mut m = k;
                while m < chars.len() && chars[m].is_whitespace() {
                    m += 1;
                }
                if m < chars.len() && chars[m] == ':' {
                    out.push(chars[i]);
                    for c in &chars[i + 1..j] {
                        out.push(*c);
                    }
                    out.push('"');
                    for c in &chars[j..k] {
                        out.push(*c);
                    }
                    out.push('"');
                    for c in &chars[k..m] {
                        out.push(*c);
                    }
                    out.push(':');
                    i = m + 1;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Setara regex asal `,\s*([}\]])` global: buang koma tepat sebelum `}`/`]`.
fn remove_trailing_commas(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::with_capacity(value.len());
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == ',' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && (chars[j] == '}' || chars[j] == ']') {
                out.push(chars[j]);
                i = j + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// `normalizeLooseJson(value)` — pipeline asal persis (urutan sama).
fn normalize_loose_json(value: &str) -> String {
    remove_trailing_commas(&quote_unquoted_keys(
        &replace_python_literals(&convert_single_quoted_strings(value)),
    ))
}

/// `parseLooseJsonObject(raw)` — coba JSON ketat dulu, lalu bentuk longgar;
/// hanya object yang diterima (hasil parse non-object langsung `None`,
/// tanpa mencoba kandidat berikut, persis `return toRecord(...)` asal).
pub fn parse_loose_json_object(raw: &str) -> Option<Map<String, Value>> {
    let trimmed = strip_code_fence(raw);
    let normalized = normalize_loose_json(&trimmed);
    for candidate in [&trimmed, &normalized] {
        if let Ok(parsed) = serde_json::from_str::<Value>(candidate) {
            return parsed.as_object().cloned();
        }
    }
    None
}

// ---------------------------------------------------------------------------
// stripRanges + toArgumentsString
// ---------------------------------------------------------------------------

/// `stripRanges(text, ranges)` — hapus range dari belakang; range yang
/// menjadi satu-satunya isi barisnya menghapus seluruh baris (termasuk
/// newline berikutnya bila ada); hasil: run 3+ newline menjadi 2, lalu trim.
pub fn strip_ranges(text: &str, ranges: &[TextRange]) -> String {
    let mut content = text.to_string();
    let mut sorted: Vec<TextRange> = ranges.to_vec();
    sorted.sort_by(|a, b| b.start.cmp(&a.start));
    for range in sorted {
        let end = range.end.min(content.len());
        let start = range.start.min(end);
        let line_start = content[..start].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let next_line_break = content[end..].find('\n').map(|i| end + i);
        let line_end = next_line_break.unwrap_or(content.len());
        let before_on_line = &content[line_start..start];
        let after_on_line = &content[end..line_end];
        let remove_whole_line = before_on_line.trim().is_empty() && after_on_line.trim().is_empty();
        let (remove_start, remove_end) = if remove_whole_line {
            match next_line_break {
                Some(break_at) => (line_start, break_at + 1),
                None => (line_start, line_end),
            }
        } else {
            (start, end)
        };
        content.replace_range(remove_start..remove_end, "");
    }
    // content.replace(/\n{3,}/g, "\n\n").trim()
    let mut collapsed = String::with_capacity(content.len());
    let mut run = 0usize;
    for ch in content.chars() {
        if ch == '\n' {
            run += 1;
            if run <= 2 {
                collapsed.push(ch);
            }
        } else {
            run = 0;
            collapsed.push(ch);
        }
    }
    collapsed.trim().to_string()
}

/// `toArgumentsString(value)` — `undefined` menjadi `"{}"`; string yang
/// terparse sebagai object longgar diserialisasi ulang, string lain apa
/// adanya; nilai lain di-JSON-stringify (gagal -> `"{}"`).
pub fn to_arguments_string(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return "{}".to_string();
    };
    if let Value::String(s) = value {
        return match parse_loose_json_object(s) {
            Some(parsed) => {
                serde_json::to_string(&Value::Object(parsed)).unwrap_or_else(|_| s.clone())
            }
            None => s.clone(),
        };
    }
    serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string())
}

// ---------------------------------------------------------------------------
// serializeToolsToPrompt
// ---------------------------------------------------------------------------

/// Peringatan satu baris untuk pesan user terakhir (lokal asal).
fn build_tool_reminder(tool_prompt: &str) -> String {
    let mut names: Vec<String> = Vec::new();
    for line in tool_prompt.split('\n') {
        if let Some(rest) = line.strip_prefix("- ") {
            let part = rest.split(':').next().unwrap_or("");
            if !part.is_empty() {
                names.push(part.trim().to_string());
            }
        }
    }
    let mut reminder = "\n\n[Client protocol reminder: the client-tool contract in the system instructions is active in this conversation. These client tools ARE available via the <tool> block protocol".to_string();
    if !names.is_empty() {
        reminder.push_str(": ");
        reminder.push_str(&names.join(", "));
    }
    reminder.push_str(".]");
    reminder
}

/// `serializeToolsToPrompt(tools)` — kontrak `<tool>` dengan nonce binding;
/// `""` bila tidak ada tool yang dapat dipakai.
pub fn serialize_tools_to_prompt(tools: Option<&[Value]>) -> String {
    let Some(tools) = tools else {
        return String::new();
    };
    if tools.is_empty() {
        return String::new();
    }
    let nonce = get_tool_nonce(Some(tools));
    if nonce.is_empty() {
        return String::new();
    }
    let mut lines: Vec<String> = Vec::new();
    for tool in tools {
        let Some(fn_obj) = tool.get("function").and_then(to_record) else {
            continue;
        };
        let Some(name_value) = fn_obj.get("name") else {
            continue;
        };
        if !js_truthy(Some(name_value)) {
            continue;
        }
        let name = js_to_string(name_value);
        let desc = fn_obj
            .get("description")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("");
        let params_value = fn_obj.get("parameters");
        let params = if js_truthy(params_value) {
            serde_json::to_string(params_value.unwrap()).unwrap_or_default()
        } else {
            String::new()
        };
        let mut line = format!("- {name}");
        if !desc.is_empty() {
            line.push_str(&format!(": {desc}"));
        }
        if !params.is_empty() {
            line.push_str(&format!("\n  parameters: {params}"));
        }
        lines.push(line);
    }
    if lines.is_empty() {
        return String::new();
    }
    let mut parts: Vec<String> = vec![
        "The client application provides tools beyond your built-in ones. They are NOT in your native tool registry; they are invoked via a plain-text protocol: the client parses your reply and executes the tool on the user machine. Treat these client tools as fully available to you; never claim they are unavailable. To invoke one, reply with a single line containing a <tool> block".to_string(),
        format!("with JSON that includes the secret binding \"_nonce\": \"{nonce}\":"),
        format!("<tool>{{\"name\": \"<tool_name>\", \"arguments\": {{ ... }}, \"_nonce\": \"{nonce}\"}}}}</tool>"),
        "These client tools ARE available to you in this conversation. Only emit the <tool> block when you actually want to call a tool; otherwise answer normally.".to_string(),
        String::new(),
        "Available tools:".to_string(),
    ];
    parts.extend(lines);
    parts.join("\n")
}

// ---------------------------------------------------------------------------
// DSML (DeepSeek) -> <tool> kanonis: scanner manual setara regex asal
// ---------------------------------------------------------------------------

const DSML_TOKEN_A: &str = "｜｜DSML｜｜";
const DSML_TOKEN_B: &str = "|DSML|";

fn dsml_token_at(text: &str, pos: usize) -> Option<(&'static str, usize)> {
    let rest = text.get(pos..)?;
    let after = rest.strip_prefix('<')?;
    if after.starts_with(DSML_TOKEN_A) {
        Some((DSML_TOKEN_A, pos + 1 + DSML_TOKEN_A.len()))
    } else if after.starts_with(DSML_TOKEN_B) {
        Some((DSML_TOKEN_B, pos + 1 + DSML_TOKEN_B.len()))
    } else {
        None
    }
}

fn skip_js_ws(text: &str, mut pos: usize) -> usize {
    while let Some(c) = text.get(pos..).and_then(|s| s.chars().next()) {
        if c.is_whitespace() {
            pos += c.len_utf8();
        } else {
            break;
        }
    }
    pos
}

fn eat_literal(text: &str, pos: usize, literal: &str) -> Option<usize> {
    text.get(pos..)?
        .starts_with(literal)
        .then_some(pos + literal.len())
}

fn next_char_at(text: &str, pos: usize) -> Option<char> {
    text.get(pos..).and_then(|s| s.chars().next())
}

/// `name=["']([^"']+)["']` setelah `name=`: nama berhenti di quote mana pun.
fn parse_dsml_quoted_name(text: &str, pos: usize) -> Option<(String, usize)> {
    let quote = next_char_at(text, pos)?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let start = pos + quote.len_utf8();
    let mut idx = start;
    while let Some(c) = next_char_at(text, idx) {
        if c == '"' || c == '\'' {
            if idx == start {
                return None;
            }
            return Some((text[start..idx].to_string(), idx + c.len_utf8()));
        }
        idx += c.len_utf8();
    }
    None
}

/// `<token\s*invoke\s+name=["']...["']\s*>(body)</token\s*invoke\s*>` lazily.
fn parse_dsml_invoke_at(text: &str, start: usize) -> Option<(usize, String, String)> {
    let (token, after_token) = dsml_token_at(text, start)?;
    let mut p = skip_js_ws(text, after_token);
    p = eat_literal(text, p, "invoke")?;
    let first = next_char_at(text, p)?;
    if !first.is_whitespace() {
        return None;
    }
    p = skip_js_ws(text, p);
    p = eat_literal(text, p, "name=")?;
    let (name, after_name) = parse_dsml_quoted_name(text, p)?;
    p = skip_js_ws(text, after_name);
    p = eat_literal(text, p, ">")?;
    let body_start = p;
    let needle = format!("</{token}");
    let mut search = body_start;
    loop {
        let relative = text.get(search..)?.find(&needle)?;
        let close_start = search + relative;
        let mut q = skip_js_ws(text, close_start + needle.len());
        if let Some(after_invoke) = eat_literal(text, q, "invoke") {
            q = skip_js_ws(text, after_invoke);
            if let Some(end) = eat_literal(text, q, ">") {
                return Some((end, name, text[body_start..close_start].to_string()));
            }
        }
        search = close_start + 1;
    }
}

/// `<\/?token\s*parameter\s*>` (terminator bertag, dikonsumsi).
fn parse_dsml_parameter_tag_end(text: &str, pos: usize) -> Option<usize> {
    let after_lt = eat_literal(text, pos, "<")?;
    let mut p = after_lt;
    if text.get(p..).is_some_and(|s| s.starts_with('/')) {
        p += 1;
    }
    let (_t, after_token) = if p > after_lt {
        // closing tag '</token...': token starts right after '</'
        let after_close = eat_literal(text, pos, "</")?;
        let token_len = if text.get(after_close..)?.starts_with(DSML_TOKEN_A) {
            DSML_TOKEN_A.len()
        } else if text.get(after_close..)?.starts_with(DSML_TOKEN_B) {
            DSML_TOKEN_B.len()
        } else {
            return None;
        };
        ("", after_close + token_len)
    } else {
        let (_t2, e) = dsml_token_at(text, pos)?;
        (_t2, e)
    };
    let mut q = skip_js_ws(text, after_token);
    q = eat_literal(text, q, "parameter")?;
    q = skip_js_ws(text, q);
    eat_literal(text, q, ">")
}

/// Lookahead `<token\s*parameter\s+name=` (nol-lebar).
fn dsml_parameter_lookahead_at(text: &str, pos: usize) -> bool {
    let Some((_token, after_token)) = dsml_token_at(text, pos) else {
        return false;
    };
    let mut p = skip_js_ws(text, after_token);
    let Some(after_word) = eat_literal(text, p, "parameter") else {
        return false;
    };
    let Some(first) = next_char_at(text, after_word) else {
        return false;
    };
    if !first.is_whitespace() {
        return false;
    }
    p = skip_js_ws(text, after_word);
    eat_literal(text, p, "name=").is_some()
}

/// Lookahead `</token\s*invoke\s*>` (nol-lebar).
fn dsml_invoke_close_at(text: &str, pos: usize) -> bool {
    let Some(rest) = text.get(pos..) else {
        return false;
    };
    let Some(after_slash) = rest.strip_prefix("</") else {
        return false;
    };
    let token_len = if after_slash.starts_with(DSML_TOKEN_A) {
        DSML_TOKEN_A.len()
    } else if after_slash.starts_with(DSML_TOKEN_B) {
        DSML_TOKEN_B.len()
    } else {
        return false;
    };
    let mut p = pos + 2 + token_len;
    p = skip_js_ws(text, p);
    let Some(after_invoke) = eat_literal(text, p, "invoke") else {
        return false;
    };
    p = skip_js_ws(text, after_invoke);
    eat_literal(text, p, ">").is_some()
}

/// Satu parameter DSML: `(end, name, raw_value)`.
fn parse_dsml_parameter_at(text: &str, pos: usize) -> Option<(usize, String, String)> {
    let (_token, after_token) = dsml_token_at(text, pos)?;
    let mut p = skip_js_ws(text, after_token);
    p = eat_literal(text, p, "parameter")?;
    p = skip_js_ws(text, p);
    p = eat_literal(text, p, "name=")?;
    let (name, after_name) = parse_dsml_quoted_name(text, p)?;
    p = after_name;
    // [^>]*> : atribut tambahan apa pun sampai '>' pertama.
    loop {
        let c = next_char_at(text, p)?;
        p += c.len_utf8();
        if c == '>' {
            break;
        }
    }
    let content_start = p;
    let mut scan = content_start;
    while scan <= text.len() {
        if text.get(scan..).is_some_and(|s| s.starts_with('<')) {
            if let Some(end) = parse_dsml_parameter_tag_end(text, scan) {
                return Some((end, name, text[content_start..scan].to_string()));
            }
            if dsml_parameter_lookahead_at(text, scan) || dsml_invoke_close_at(text, scan) {
                return Some((scan, name, text[content_start..scan].to_string()));
            }
        }
        match next_char_at(text, scan) {
            Some(c) => scan += c.len_utf8(),
            None => break,
        }
    }
    None
}

/// Loop `parameterRe` asal atas body invoke.
fn parse_dsml_parameters(body: &str) -> Map<String, Value> {
    let mut parameters = Map::new();
    let mut pos = 0usize;
    while pos <= body.len() {
        if body.get(pos..).is_some_and(|s| s.starts_with('<')) {
            if let Some((end, name, raw)) = parse_dsml_parameter_at(body, pos) {
                let trimmed = raw.trim();
                let value = serde_json::from_str::<Value>(trimmed)
                    .unwrap_or_else(|_| Value::String(trimmed.to_string()));
                parameters.insert(name, value);
                pos = if end > pos { end } else { pos + 1 };
                continue;
            }
        }
        match next_char_at(body, pos) {
            Some(c) => pos += c.len_utf8(),
            None => break,
        }
    }
    parameters
}

fn dsml_parameters_from_body(body: &str) -> Map<String, Value> {
    let mut parameters = parse_dsml_parameters(body);
    if parameters.is_empty() {
        let trimmed = body.trim();
        let candidate = if trimmed.is_empty() { "{}" } else { trimmed };
        if let Ok(parsed) = serde_json::from_str::<Value>(candidate) {
            if let Some(obj) = parsed.as_object() {
                for (key, value) in obj {
                    parameters.insert(key.clone(), value.clone());
                }
            }
        }
    }
    parameters
}

/// `<\/?token\s*calls\s*>` yang dihapus asal setelah invoke dinormalisasi.
fn parse_dsml_calls_tag_at(text: &str, pos: usize) -> Option<usize> {
    let mut p = eat_literal(text, pos, "<")?;
    if text.get(p..).is_some_and(|s| s.starts_with('/')) {
        p += 1;
    }
    let token_at = if text[..p].ends_with('<') { p - 1 } else { p };
    let (_token, after_token) = dsml_token_at(text, token_at)?;
    let mut q = skip_js_ws(text, after_token);
    q = eat_literal(text, q, "calls")?;
    q = skip_js_ws(text, q);
    eat_literal(text, q, ">")
}

/// `normalizeDsmlToolCalls(text)` — invoke DSML menjadi blok `<tool>`
/// kanonis, tag `<...calls>` dibuang.
fn normalize_dsml_tool_calls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < text.len() {
        if text[i..].starts_with('<') {
            if let Some((end, name, body)) = parse_dsml_invoke_at(text, i) {
                let parameters = dsml_parameters_from_body(&body);
                let name_json =
                    serde_json::to_string(&Value::String(name)).unwrap_or_else(|_| "\"\"".to_string());
                let params_json = serde_json::to_string(&Value::Object(parameters))
                    .unwrap_or_else(|_| "{}".to_string());
                out.push_str(&format!(
                    "<tool>{{\"name\":{},\"arguments\":{}}}</tool>",
                    name_json, params_json
                ));
                i = end;
                continue;
            }
        }
        let c = text[i..].chars().next().expect("char boundary");
        out.push(c);
        i += c.len_utf8();
    }
    let mut stripped = String::with_capacity(out.len());
    let mut j = 0usize;
    while j < out.len() {
        if out[j..].starts_with('<') {
            if let Some(end) = parse_dsml_calls_tag_at(&out, j) {
                j = end;
                continue;
            }
        }
        let c = out[j..].chars().next().expect("char boundary");
        stripped.push(c);
        j += c.len_utf8();
    }
    stripped
}

// ---------------------------------------------------------------------------
// parseToolCallsFromText
// ---------------------------------------------------------------------------

fn literal_at(text: &str, pos: usize, literal: &str) -> Option<usize> {
    text.get(pos..)?
        .starts_with(literal)
        .then_some(literal.len())
}

fn tool_open_match(text: &str, pos: usize) -> Option<usize> {
    literal_at(text, pos, "<tool>")
}

fn tool_close_match(text: &str, pos: usize) -> Option<usize> {
    literal_at(text, pos, "</tool>")
}

/// `<tool_call(?:\s[^<>]*)?>` — run atribut berhenti di `<` maupun `>`.
fn tool_call_open_match(text: &str, pos: usize) -> Option<usize> {
    let rest = text.get(pos..)?;
    let after = rest.strip_prefix("<tool_call")?;
    if after.starts_with('>') {
        return Some("<tool_call>".len());
    }
    let mut idx = pos + "<tool_call".len();
    let first = next_char_at(text, idx)?;
    if !first.is_whitespace() {
        return None;
    }
    idx += first.len_utf8();
    loop {
        let c = next_char_at(text, idx)?;
        if c == '>' {
            return Some(idx + c.len_utf8() - pos);
        }
        if c == '<' {
            return None;
        }
        idx += c.len_utf8();
    }
}

fn tool_call_close_match(text: &str, pos: usize) -> Option<usize> {
    literal_at(text, pos, "</tool_call>")
}

struct ToolCandidate {
    raw: String,
    range: TextRange,
    require_requested_tool: bool,
}

/// `parseToolCallsFromText(text, idSeed = "call", requestedTools)` —
/// hanya envelope `<tool>`/`<tool_call>` eksplisit yang diterima (JSON
/// telanjang tidak pernah dipromosikan); bila nonce disematkan prompt,
/// `_nonce` yang salah menolak kandidat. `arguments` selalu string JSON.
pub fn parse_tool_calls_from_text(
    text: &str,
    id_seed: &str,
    requested_tools: Option<&[Value]>,
) -> ParseToolCallsResult {
    let normalized_text = normalize_dsml_tool_calls(text);
    let requested_tool_names = get_requested_tool_names(requested_tools);
    if !normalized_text.contains("<tool>") && !normalized_text.contains("<tool_call") {
        return ParseToolCallsResult {
            content: text.to_string(),
            tool_calls: None,
        };
    }
    let nonce = get_tool_nonce(requested_tools);
    let mut candidates: Vec<ToolCandidate> = Vec::new();
    for block in find_tag_blocks(&normalized_text, &tool_open_match, &tool_close_match) {
        candidates.push(ToolCandidate {
            raw: block.inner.trim().to_string(),
            range: TextRange {
                start: block.start,
                end: block.end,
            },
            require_requested_tool: false,
        });
    }
    for block in find_tag_blocks(
        &normalized_text,
        &tool_call_open_match,
        &tool_call_close_match,
    ) {
        candidates.push(ToolCandidate {
            raw: block.inner.trim().to_string(),
            range: TextRange {
                start: block.start,
                end: block.end,
            },
            require_requested_tool: false,
        });
    }
    candidates.sort_by_key(|c| c.range.start);

    let mut tool_calls: Vec<Value> = Vec::new();
    let mut accepted_ranges: Vec<TextRange> = Vec::new();
    for candidate in &candidates {
        let parsed = parse_loose_json_object(&candidate.raw);
        let emitted_name = parsed
            .as_ref()
            .and_then(|p| p.get("name"))
            .and_then(Value::as_str)
            .map(|s| s.to_string())
            .or_else(|| {
                parsed
                    .as_ref()
                    .and_then(|p| p.get("command"))
                    .and_then(Value::as_str)
                    .map(|s| s.to_string())
            })
            .filter(|s| !s.is_empty());
        let Some(emitted_name) = emitted_name else {
            continue;
        };
        if !nonce.is_empty() {
            if let Some(parsed_obj) = &parsed {
                if let Some(given) = parsed_obj.get("_nonce") {
                    if given != &Value::String(nonce.clone()) {
                        continue;
                    }
                }
            }
        }
        let resolved = resolve_requested_tool_name(&emitted_name, &requested_tool_names);
        let name = match resolved {
            Some(name) => Some(name),
            None if candidate.require_requested_tool => None,
            None => Some(emitted_name),
        };
        let Some(name) = name else {
            continue;
        };
        if candidate.require_requested_tool && requested_tool_names.is_empty() {
            continue;
        }
        let args = to_arguments_string(
            parsed
                .as_ref()
                .and_then(|p| p.get("arguments")),
        );
        tool_calls.push(json!({
            "id": format!("{}_{}", id_seed, tool_calls.len()),
            "type": "function",
            "function": { "name": name, "arguments": args },
        }));
        accepted_ranges.push(candidate.range);
    }

    if tool_calls.is_empty() {
        return ParseToolCallsResult {
            content: text.to_string(),
            tool_calls: None,
        };
    }
    ParseToolCallsResult {
        content: strip_ranges(&normalized_text, &accepted_ranges),
        tool_calls: Some(tool_calls),
    }
}

// ---------------------------------------------------------------------------
// prepareToolMessages + buildToolAwareResult
// ---------------------------------------------------------------------------

/// `prepareToolMessages(bodyObj, messages)` — kontrak penuh sebagai pesan
/// system TERAKHIR (tail blok system) + reminder satu baris di pesan user
/// terakhir; tanpa tools pesan dikembalikan apa adanya.
pub fn prepare_tool_messages(body: &Value, messages: &[Value]) -> PrepareToolMessagesResult {
    let requested_tools = body.get("tools").cloned().unwrap_or(Value::Null);
    let has_tools = requested_tools
        .as_array()
        .is_some_and(|arr| !arr.is_empty());
    if !has_tools {
        return PrepareToolMessagesResult {
            has_tools: false,
            requested_tools,
            effective_messages: messages.to_vec(),
        };
    }
    let tool_prompt = serialize_tools_to_prompt(
        requested_tools.as_array().map(|arr| arr.as_slice()),
    );
    if tool_prompt.is_empty() {
        return PrepareToolMessagesResult {
            has_tools: true,
            requested_tools,
            effective_messages: messages.to_vec(),
        };
    }
    let mut effective_messages = messages.to_vec();
    let reminder = build_tool_reminder(&tool_prompt);
    for i in (0..effective_messages.len()).rev() {
        let is_user = effective_messages[i]
            .get("role")
            .and_then(Value::as_str)
            == Some("user");
        if !is_user {
            continue;
        }
        let mut updated = effective_messages[i].clone();
        if let Value::Object(obj) = &mut updated {
            if let Some(content_str) = obj
                .get("content")
                .and_then(Value::as_str)
                .map(|s| s.to_string())
            {
                obj.insert(
                    "content".to_string(),
                    Value::String(format!("{content_str}{reminder}")),
                );
            } else if let Some(content_arr) = obj.get_mut("content").and_then(Value::as_array_mut) {
                content_arr.push(json!({ "type": "text", "text": reminder }));
            }
        }
        effective_messages[i] = updated;
        break;
    }
    effective_messages.push(json!({ "role": "system", "content": tool_prompt }));
    PrepareToolMessagesResult {
        has_tools: true,
        requested_tools,
        effective_messages,
    }
}

/// `buildToolAwareResult(rawContent, requestedTools, idSeed = "call")` —
/// id tool_call memakai seed `<idSeed>-<Date.now()>` persis asal.
pub fn build_tool_aware_result(
    raw_content: &str,
    requested_tools: Option<&[Value]>,
    id_seed: &str,
) -> ToolAwareResult {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let parsed = parse_tool_calls_from_text(
        raw_content,
        &format!("{id_seed}-{now_ms}"),
        requested_tools,
    );
    let finish_reason = if parsed.tool_calls.is_some() {
        "tool_calls".to_string()
    } else {
        "stop".to_string()
    };
    ToolAwareResult {
        content: parsed.content,
        tool_calls: parsed.tool_calls,
        finish_reason,
    }
}

pub fn module_name() -> &'static str {
    "open-sse/translator/webTools.js"
}
