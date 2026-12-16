//! Port dari 9router `open-sse/executors/perplexity-web.js` (505 baris).
//!
//! `PerplexityWebExecutor extends BaseExecutor("perplexity-web",
//! PROVIDERS["perplexity-web"])`. Endpoint SSE upstream dibaca dari registry
//! (`crate::registry`, `transport.baseUrl` =
//! `https://www.perplexity.ai/rest/sse/perplexity_ask`) — sama seperti asal
//! (`PROVIDERS["perplexity-web"].baseUrl`), bukan hardcode.
//!
//! Ritual port:
//! - `signal` (AbortSignal) kini dibawa sebagai
//!   `Option<CancellationToken>` dari `req.abort` (clone di trait
//!   `execute_streaming`/`execute_json`) dan dipoll di kepala loop
//!   streaming (`build_streaming_body`) dan loop agregasi non-streaming
//!   (`build_non_streaming_response`), plus kepala `execute_common`;
//!   `None` = perilaku lama. Fetch awal `proxy_aware_fetch` di
//!   `execute_common` tidak di-race — abort hanya terlihat pada cek
//!   sebelum/sesudahnya, error konstan values-free `"Request aborted"`.
//! - `log` JS diganti `tracing` dengan target `"PPLX-WEB"` persis asal.
//! - `fetch` biasa di proxyFetch.js asal memakai plain `fetch` (bukan
//!   `proxyAwareFetch`); di Rust itu dipetakan ke
//!   `crate::open_sse_utils_proxy_fetch` dengan proxyOptions `None`
//!   (pola vertex.rs) — perilaku direct/env-proxy yang sama.
//! - `crypto.randomUUID()` -> `uuid::Uuid::new_v4()` (crate `uuid` v4
//!   sudah ada di Cargo.toml).
//! - `Intl.DateTimeFormat().resolvedOptions().timeZone` tidak ada padanan
//!   stdlib tanpa crate IANA baru: dibaca dari env `TZ` bila berbentuk nama
//!   zona (mis. `Asia/Jakarta`), else `"UTC"` (fallback asal bila Intl tak
//!   ada). ponytail: upgrade ke crate tz bila Perplexity menuntut zona host
//!   yang persis.
//! - Cookie session-token (`__Secure-next-auth.session-token`) TIDAK pernah
//!   masuk log/tracing/error text; hanya prefix/provider/status yang di-log.
//! - Tanpa Playwright/browserPool: executor ini murni HTTP SSE.
//!
//! Regex asal direplikasi sebagai fungsi string manual (tidak ada crate
//! regex di Cargo.toml; dependency baru dilarang): `CITATION_RE`,
//! `GROK_TAG_RE`, `GROK_SELF_RE`, `XML_DECL_RE`, `RESPONSE_TAG_RE`,
//! `MULTI_SPACE`, `MULTI_NL` — urutan operasi di `clean_response` persis asal.
//!
//! Nama fungsi mengikuti mapping JS: `sessionKey -> session_key`,
//! `sessionLookup -> session_lookup`, `sessionStore -> session_store`,
//! `cleanResponse -> clean_response`, `readPplxSseEvents ->
//! read_pplx_sse_events`, `parseOpenAIMessages -> parse_openai_messages`,
//! `buildPplxRequestBody -> build_pplx_request_body`,
//! `formatToolsHint -> format_tools_hint`, `buildQuery -> build_query`,
//! `extractContent -> extract_content`,
//! `buildStreamingResponse -> build_streaming_response`,
//! `buildNonStreamingResponse -> build_non_streaming_response`.
//! `MODEL_MAP`/`THINKING_MAP`, `PPLX_API_VERSION`, `PPLX_USER_AGENT`,
//! `SESSION_*` tetap nama asal.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;
use serde_json::{json, Map, Value as JsonValue};

use super::base::{credential_str, BaseExecutor, Headers};
use super::default_executor::registry_value_to_json;

// ponytail (koordinator): util SSE dideklarasikan lokal SATU kali di
// tree-root executors (`super::open_sse_utils_sse`,
// `super::open_sse_utils_sse_constants`) sampai koordinator hoist ke
// `src/main.rs` sebagai `crate::open_sse_utils_sse` /
// `crate::open_sse_utils_sse_constants` — lalu ganti dua baris ini.
// ponytail: `sse_chunk` TIDAK diimpor di sini — frame streaming executor
// ini dibangun oleh `pplx_chunk_frame` (urutan key + system_fingerprint +
// logprobs persis asal, yang tidak sama dengan `chat_chunk_sse` util);
// `sse_chunk` tersedia untuk pemakai lain lewat
// `super::open_sse_utils_sse::sse_chunk`.
use super::open_sse_utils_sse_constants::{SSE_DONE, SSE_HEADERS_NO_BUFFER};

/// `PPLX_API_VERSION` asal.
pub const PPLX_API_VERSION: &str = "2.18";
/// `PPLX_USER_AGENT` asal.
pub const PPLX_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";

/// `MODEL_MAP` asal: model -> [mode, model_preference].
pub const MODEL_MAP: &[(&str, (&str, &str))] = &[
    ("pplx-auto", ("concise", "pplx_pro")),
    ("pplx-sonar", ("copilot", "experimental")),
    ("pplx-gpt", ("copilot", "gpt54")),
    ("pplx-gemini", ("copilot", "gemini31pro_high")),
    ("pplx-sonnet", ("copilot", "claude46sonnet")),
    ("pplx-opus", ("copilot", "claude46opus")),
    ("pplx-nemotron", ("copilot", "nv_nemotron_3_super")),
];

/// `THINKING_MAP` asal: model -> model_preference saat thinking aktif.
pub const THINKING_MAP: &[(&str, &str)] = &[
    ("pplx-gpt", "gpt54_thinking"),
    ("pplx-sonnet", "claude46sonnetthinking"),
    ("pplx-opus", "claude46opusthinking"),
];

fn model_map_get(model: &str) -> Option<(&'static str, &'static str)> {
    MODEL_MAP.iter().find(|(k, _)| *k == model).map(|(_, v)| *v)
}

fn thinking_map_get(model: &str) -> Option<&'static str> {
    THINKING_MAP.iter().find(|(k, _)| *k == model).map(|(_, v)| *v)
}

/// `SESSION_MAX_AGE_MS` asal.
pub const SESSION_MAX_AGE_MS: u128 = 3600_000;
/// `SESSION_MAX_ENTRIES` asal.
pub const SESSION_MAX_ENTRIES: usize = 200;

/// `true` bila token abort klien sudah ter-cancel; `None` = tidak pernah
/// abort (perilaku lama persis).
fn is_aborted(abort: &Option<tokio_util::sync::CancellationToken>) -> bool {
    abort.as_ref().is_some_and(|t| t.is_cancelled())
}

/// `Date.now()` asal (ms).
fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `PPLX_SSE_ENDPOINT` asal = `PROVIDERS["perplexity-web"].baseUrl`, dibaca
/// dari registry (entry `perplexity-web.rs` transport.baseUrl). Fallback
/// string registry yang sama bila lookup gagal (tidak pernah terjadi untuk
/// registry statis) agar executor tetap bisa gagal dengan pesan upstream.
fn pplx_sse_endpoint() -> String {
    crate::registry::by_id("perplexity-web")
        .and_then(|d| d.transport_base_url())
        .map(str::to_string)
        .unwrap_or_else(|| "https://www.perplexity.ai/rest/sse/perplexity_ask".to_string())
}

// --- session cache (port persis asal) ---

struct SessionEntry {
    backend_uuid: String,
    ts: u128,
}

static SESSION_CACHE: OnceLock<Mutex<HashMap<String, SessionEntry>>> = OnceLock::new();

fn session_cache() -> &'static Mutex<HashMap<String, SessionEntry>> {
    SESSION_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `sessionKey(history)` asal: FNV-1a atas
/// `${role}:${content}` digabung `"\n"`, hash `0x811c9dc5`, prime
/// `0x01000193`, iterasi per UTF-16 code unit (`charCodeAt` semantics —
/// karakter non-BMP menghasilkan dua unit surrogate, sama seperti JS).
/// Aritmetika JS memakai double: `hash ^= code` adalah XOR int32 lalu
/// `(hash * prime) >>> 0` mengalikan sebagai double presisi penuh lalu
/// mengonversi ke uint32. Direplikasi persis di bawah (bukan u32 wrapping,
/// yang berbeda saat hasil kali melebihi 2^53).
pub fn session_key(history: &[HistoryMsg]) -> String {
    let parts: Vec<String> = history
        .iter()
        .map(|h| format!("{}:{}", h.role, h.content))
        .collect();
    let s = parts.join("\n");
    // JS: `hash ^= code` adalah XOR int32 (ToInt32 kedua operand), lalu
    // `(hash * prime) >>> 0`: hash perantara (hasil XOR, masih dalam
    // rentang int32) dikalikan sebagai double presisi penuh, lalu
    // ToUint32. Nilai setelah `>>> 0` adalah uint32 [0, 2^32); XOR
    // berikutnya mengonversinya kembali ke int32. Di sini hash disimpan
    // sebagai i32 persis seperti variabel JS di antara iterasi.
    let mut hash: i32 = 0x811c_9dc5u32 as i32;
    for unit in s.encode_utf16() {
        hash ^= unit as i32;
        let prod = (hash as f64) * (0x0100_0193u32 as f64);
        hash = to_uint32_from_f64(prod) as i32;
    }
    format!("{:08x}", hash as u32)
}

/// JS `ToUint32(ToNumber(x))`: modulo 2^32 dari nilai double.
fn to_uint32_from_f64(x: f64) -> u32 {
    if !x.is_finite() {
        return 0;
    }
    let m = x.rem_euclid(4294967296.0);
    m as u32
}

/// `sessionLookup(history)` asal. TTL dihapus saat kedaluwarsa persis asal.
pub fn session_lookup(history: &[HistoryMsg]) -> Option<String> {
    if history.is_empty() {
        return None;
    }
    let key = session_key(history);
    let mut guard = session_cache().lock().unwrap_or_else(|e| e.into_inner());
    let entry = guard.get(&key)?;
    if now_ms().saturating_sub(entry.ts) > SESSION_MAX_AGE_MS {
        guard.remove(&key);
        return None;
    }
    Some(entry.backend_uuid.clone())
}

/// `sessionStore(history, currentMsg, responseText, backendUuid)` asal:
/// no-op bila `backendUuid` kosong/null; eviction entri tertua (ts
/// terkecil) bila melebihi 200 entri — persis asal.
pub fn session_store(
    history: &[HistoryMsg],
    current_msg: &str,
    response_text: &str,
    backend_uuid: Option<&str>,
) {
    let Some(backend_uuid) = backend_uuid.filter(|s| !s.is_empty()) else {
        return;
    };
    let mut full: Vec<HistoryMsg> = history.to_vec();
    full.push(HistoryMsg {
        role: "user".to_string(),
        content: current_msg.to_string(),
    });
    full.push(HistoryMsg {
        role: "assistant".to_string(),
        content: response_text.to_string(),
    });
    let key = session_key(&full);
    let mut guard = session_cache().lock().unwrap_or_else(|e| e.into_inner());
    guard.insert(
        key,
        SessionEntry {
            backend_uuid: backend_uuid.to_string(),
            ts: now_ms(),
        },
    );
    if guard.len() > SESSION_MAX_ENTRIES {
        let mut oldest_key: Option<String> = None;
        let mut oldest_ts = u128::MAX;
        for (k, v) in guard.iter() {
            if v.ts < oldest_ts {
                oldest_ts = v.ts;
                oldest_key = Some(k.clone());
            }
        }
        if let Some(k) = oldest_key {
            guard.remove(&k);
        }
    }
}

// --- cleanResponse + regex manual (tanpa crate regex) ---

/// `t.replace(/ {2,}/g, " ")` asal (MULTI_SPACE).
fn replace_multi_space(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run = 0usize;
    for c in text.chars() {
        if c == ' ' {
            run += 1;
        } else {
            if run >= 2 {
                out.push(' ');
            } else {
                for _ in 0..run {
                    out.push(' ');
                }
            }
            run = 0;
            out.push(c);
        }
    }
    if run >= 2 {
        out.push(' ');
    } else {
        for _ in 0..run {
            out.push(' ');
        }
    }
    out
}

/// `t.replace(/\n{3,}/g, "\n\n")` asal (MULTI_NL).
fn replace_multi_nl(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run = 0usize;
    for c in text.chars() {
        if c == '\n' {
            run += 1;
        } else {
            if run >= 3 {
                out.push_str("\n\n");
            } else {
                for _ in 0..run {
                    out.push('\n');
                }
            }
            run = 0;
            out.push(c);
        }
    }
    if run >= 3 {
        out.push_str("\n\n");
    } else {
        for _ in 0..run {
            out.push('\n');
        }
    }
    out
}

/// `t.replace(/<\\?xml[^?]*\\?>/g, "")` asal (XML_DECL_RE). `[^?]*` greedy
/// dengan backtrack ke `?>` terakhir dalam segmen tanpa `?` — lihat catatan
/// modul: karena segmen sampai `?` pertama tidak mengandung `?`, bentuk
/// `[^?]*\?>` hanya cocok bila tepat `?>` mengikuti; implementasi meniru
/// pencarian backtracking regex: cari `<?xml`, lalu `[^?]*` sedemikian
/// sehingga `[?]>` muncul sebelum `?` lain; bila tidak, lanjut dari
/// posisi `<?xml`+1.
fn strip_xml_decl(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && i + 4 < bytes.len()
            && bytes[i + 1] == b'?'
            && &bytes[i + 2..i + 5] == b"xml"
        {
            // cari `?>` pertama yang tercapai oleh [^?]*\<\?>: j = posisi
            // `?` dari `?>`, semua byte di antara tanpa `?`.
            let start = i + 5;
            let mut j = start;
            let mut matched_end: Option<usize> = None;
            while j < bytes.len() {
                if bytes[j] == b'?' {
                    if j + 1 < bytes.len() && bytes[j + 1] == b'>' {
                        matched_end = Some(j + 2);
                    }
                    break;
                }
                j += 1;
            }
            if let Some(end) = matched_end {
                i = end;
                continue;
            }
            // tidak cocok: salin '<' lalu lanjut dari i+1 (regex advance).
        }
        // salin satu char utuh (byte UTF-8 lead + continuation)
        let ch_len = utf8_len(bytes[i]);
        let end = (i + ch_len).min(bytes.len());
        out.push_str(&text[i..end]);
        i = end;
    }
    out
}

/// Panjang byte satu code point UTF-8 dari lead byte.
fn utf8_len(lead: u8) -> usize {
    if lead < 0x80 {
        1
    } else if lead >= 0xF0 {
        4
    } else if lead >= 0xE0 {
        3
    } else if lead >= 0xC0 {
        2
    } else {
        1
    }
}

/// `t.replace(/\\[\\d+\\]/g, "")` asal (CITATION_RE): `[` + satu/lebih digit
/// ASCII + `]`. Regex JS `\d` = [0-9].
fn strip_citations(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 && j < bytes.len() && bytes[j] == b']' {
                i = j + 1;
                continue;
            }
        }
        let ch_len = utf8_len(bytes[i]);
        let end = (i + ch_len).min(bytes.len());
        out.push_str(&text[i..end]);
        i = end;
    }
    out
}

/// `t.replace(/<grok:[^>]*>.*?<\\/grok:[^>]*>/gs, "")` asal (GROK_TAG_RE).
/// Karena `[^>]*` tidak boleh melewati `>`, opener berakhir deterministik
/// di `>` PERTAMA setelah `<grok:` (backtracking tidak punya alternatif:
/// mempersingkat `[^>]*` membuat literal `>` menabrak char non-`>`).
/// `.*?` lazy (flag `s`: lintas newline) lalu mengambil closing
/// `</grok:` + `[^>]*` + `>` pertama yang valid — kandidat pertama.
fn strip_grok_tags(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(end) = match_grok_tag_at(bytes, i) {
            i = end;
            continue;
        }
        let ch_len = utf8_len(bytes[i]);
        let e = (i + ch_len).min(bytes.len());
        out.push_str(&text[i..e]);
        i = e;
    }
    out
}

fn match_grok_tag_at(bytes: &[u8], start: usize) -> Option<usize> {
    // opener: `<grok:` lalu [^>]* lalu `>` pertama
    if !starts_with_at(bytes, start, b"<grok:") {
        return None;
    }
    let mut gt = start + 6;
    while gt < bytes.len() && bytes[gt] != b'>' {
        gt += 1;
    }
    if gt >= bytes.len() {
        return None;
    }
    // `.*?` lazy: closing `</grok:` pertama yang diikuti [^>]* + `>`
    let mut p = gt + 1;
    while p < bytes.len() {
        if starts_with_at(bytes, p, b"</grok:") {
            let mut q = p + 7;
            while q < bytes.len() && bytes[q] != b'>' {
                q += 1;
            }
            if q < bytes.len() {
                return Some(q + 1);
            }
            // Tanpa `>` sama sekali setelahnya, kandidat lebih panjang
            // juga gagal — regex gagal pada start ini.
            return None;
        }
        p += 1;
    }
    None
}

fn starts_with_at(bytes: &[u8], pos: usize, pat: &[u8]) -> bool {
    pos + pat.len() <= bytes.len() && &bytes[pos..pos + pat.len()] == pat
}

/// `t.replace(/<grok:[^>]*\\/>/g, "")` asal (GROK_SELF_RE): `<grok:` +
/// `[^>]*` + `/>`. `[^>]*` greedy = `/>` terakhir dalam segmen tanpa `>`.
fn strip_grok_self(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if starts_with_at(bytes, i, b"<grok:") {
            // segmen sampai `>` pertama (atau akhir string)
            let mut j = i + 6;
            while j < bytes.len() && bytes[j] != b'>' {
                j += 1;
            }
            if j < bytes.len() && j > i + 6 && bytes[j - 1] == b'/' {
                i = j + 1;
                continue;
            }
        }
        let ch_len = utf8_len(bytes[i]);
        let e = (i + ch_len).min(bytes.len());
        out.push_str(&text[i..e]);
        i = e;
    }
    out
}

/// `t.replace(/<\\/?response\\b[^>]*>/gi, "")` asal (RESPONSE_TAG_RE):
/// `<` + opsional `/` + `response` (case-insensitive) + word-boundary +
/// `[^>]*` + `>`. `\b` setelah huruf ASCII: char berikut bukan
/// [A-Za-z0-9_]. `[^>]*` greedy sampai `>` pertama (segmen tak mengandung
/// `>` sehingga hanya satu).
fn strip_response_tags(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let mut p = i + 1;
            if p < bytes.len() && bytes[p] == b'/' {
                p += 1;
            }
            if p + 8 <= bytes.len()
                && bytes[p..p + 8].eq_ignore_ascii_case(b"response")
            {
                let after = p + 8;
                let boundary_ok = after >= bytes.len()
                    || !(bytes[after].is_ascii_alphanumeric() || bytes[after] == b'_');
                if boundary_ok {
                    let mut q = after;
                    while q < bytes.len() && bytes[q] != b'>' {
                        q += 1;
                    }
                    if q < bytes.len() {
                        i = q + 1;
                        continue;
                    }
                }
            }
        }
        let ch_len = utf8_len(bytes[i]);
        let e = (i + ch_len).min(bytes.len());
        out.push_str(&text[i..e]);
        i = e;
    }
    out
}

/// `cleanResponse(text, strip = true)` asal — urutan operasi persis:
/// XML_DECL, CITATION, GROK_TAG, GROK_SELF, RESPONSE_TAG, lalu (bila
/// `strip`) MULTI_SPACE -> " ", MULTI_NL -> "\n\n", trim.
pub fn clean_response(text: &str, strip: bool) -> String {
    let mut t = strip_xml_decl(text);
    t = strip_citations(&t);
    t = strip_grok_tags(&t);
    t = strip_grok_self(&t);
    t = strip_response_tags(&t);
    if strip {
        t = replace_multi_space(&t);
        t = replace_multi_nl(&t);
        t = t.trim().to_string();
    }
    t
}

// --- tipe history / parse ---

/// `{ role, content }` di history asal (parseOpenAIMessages).
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryMsg {
    pub role: String,
    pub content: String,
}

/// Hasil `parseOpenAIMessages` asal: `{ systemMsg, history, currentMsg }`.
#[derive(Debug, Clone)]
pub struct ParsedMessages {
    pub system_msg: String,
    pub history: Vec<HistoryMsg>,
    pub current_msg: String,
}

/// Konversi JS `String(value)`: null/undefined -> "null"/"undefined" (di
/// sini pemanggil hanya mengirim nilai yang ada); bool/number via Display
/// JSON minimal.
fn js_string(value: &JsonValue) -> String {
    match value {
        JsonValue::Null => "null".to_string(),
        JsonValue::Bool(b) => b.to_string(),
        JsonValue::Number(n) => n.to_string(),
        JsonValue::String(s) => s.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

/// JS truthiness untuk nilai JSON.
fn js_truthy(value: Option<&JsonValue>) -> bool {
    match value {
        None | Some(JsonValue::Null) => false,
        Some(JsonValue::Bool(false)) => false,
        Some(JsonValue::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Some(JsonValue::String(s)) => !s.is_empty(),
        _ => true,
    }
}

/// `parseOpenAIMessages(messages)` asal.
pub fn parse_openai_messages(messages: &[JsonValue]) -> ParsedMessages {
    let mut system_msg = String::new();
    let mut history: Vec<HistoryMsg> = Vec::new();
    for msg in messages {
        let mut role = match msg.get("role") {
            Some(v) if js_truthy(Some(v)) => js_string(v),
            _ => "user".to_string(),
        };
        if role == "developer" {
            role = "system".to_string();
        }
        let mut content = String::new();
        if let Some(s) = msg.get("content").and_then(JsonValue::as_str) {
            content = s.to_string();
        } else if let Some(arr) = msg.get("content").and_then(JsonValue::as_array) {
            content = arr
                .iter()
                .filter(|c| c.get("type").and_then(JsonValue::as_str) == Some("text"))
                .map(|c| match c.get("text") {
                    Some(v) if js_truthy(Some(v)) => js_string(v),
                    _ => String::new(),
                })
                .collect::<Vec<_>>()
                .join(" ");
        }
        if content.trim().is_empty() {
            continue;
        }
        if role == "system" {
            system_msg.push_str(&content);
            system_msg.push('\n');
        } else if role == "user" || role == "assistant" {
            history.push(HistoryMsg { role, content });
        }
    }
    let mut current_msg = String::new();
    if let Some(last) = history.last() {
        if last.role == "user" {
            current_msg = history.pop().unwrap().content;
        }
    }
    ParsedMessages {
        system_msg,
        history,
        current_msg,
    }
}

/// `Intl.DateTimeFormat().resolvedOptions().timeZone` asal. ponytail: env
/// `TZ` berbentuk nama zona dipakai apa adanya; selain itu `"UTC"`
/// (fallback Intl asal). Tambah crate tz bila perlu zona host persis.
fn local_timezone() -> String {
    if let Ok(tz) = std::env::var("TZ") {
        let tz = tz.trim();
        let valid = !tz.is_empty()
            && tz
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+'));
        if valid {
            return tz.to_string();
        }
    }
    "UTC".to_string()
}

/// `buildPplxRequestBody(query, mode, modelPref, followUpUuid)` asal —
/// keys/nilai verbatim; `followUpUuid` null bila tidak ada follow-up (JS:
/// `undefined` di JSON.stringify hilang; di sini null eksplisit karena
/// serde tidak menghilangkan field — nilai yang dilihat Perplexity untuk
/// follow-up pertama tetap falsy).
pub fn build_pplx_request_body(
    query: &str,
    mode: &str,
    model_pref: &str,
    follow_up_uuid: Option<&str>,
) -> JsonValue {
    let tz = local_timezone();
    json!({
        "query_str": query,
        "params": {
            "query_str": query,
            "search_focus": "internet",
            "mode": mode,
            "model_preference": model_pref,
            "sources": ["web"],
            "attachments": [],
            "frontend_uuid": uuid::Uuid::new_v4().to_string(),
            "frontend_context_uuid": uuid::Uuid::new_v4().to_string(),
            "version": PPLX_API_VERSION,
            "language": "en-US",
            "timezone": tz,
            "search_recency_filter": null,
            "is_incognito": true,
            "use_schematized_api": true,
            "last_backend_uuid": follow_up_uuid,
        },
    })
}

/// `formatToolsHint(tools)` asal.
pub fn format_tools_hint(tools: Option<&JsonValue>) -> String {
    let Some(arr) = tools.and_then(JsonValue::as_array) else {
        return String::new();
    };
    if arr.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = arr
        .iter()
        .map(|t| {
            let fn_obj = t.get("function").filter(|v| js_truthy(Some(v))).unwrap_or(t);
            let name = fn_obj
                .get("name")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("unnamed");
            let desc_full = fn_obj
                .get("description")
                .and_then(JsonValue::as_str)
                .unwrap_or("");
            let desc = utf16_slice(desc_full.split('\n').next().unwrap_or(""), 0, 200);
            format!("- {name}: {desc}")
        })
        .collect();
    format!(
        "Available tools (reference only, cannot invoke):\n{}",
        lines.join("\n")
    )
}

/// JS `.slice(start, end)` berbasis UTF-16 code unit: potong pada batas
/// unit ke-`end`; bila memotong surrogate pair, JS menghasilkan lone
/// surrogate (di Rust diganti U+FFFD oleh from_utf16_lossy — beda hanya
/// pada kasus potong tepat di tengah surrogate, tidak teramati untuk
/// hint 200 char ini).
fn utf16_slice(s: &str, start: usize, end: usize) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    if start >= units.len() {
        return String::new();
    }
    let e = end.min(units.len());
    String::from_utf16_lossy(&units[start..e])
}

/// `buildQuery(parsed, followUpUuid, tools)` asal.
pub fn build_query(
    parsed: &ParsedMessages,
    follow_up_uuid: Option<&str>,
    tools: Option<&JsonValue>,
) -> String {
    if follow_up_uuid.is_some() {
        return parsed.current_msg.clone();
    }
    let mut obj = Map::new();
    let mut instr: Vec<String> = Vec::new();
    if !parsed.system_msg.trim().is_empty() {
        instr.push(parsed.system_msg.trim().to_string());
    }
    let tools_hint = format_tools_hint(tools);
    if !tools_hint.is_empty() {
        instr.push(tools_hint);
    }
    instr.push(
        "You have built-in web search. Answer questions directly using search results."
            .to_string(),
    );
    obj.insert(
        "instructions".to_string(),
        JsonValue::Array(instr.into_iter().map(JsonValue::String).collect()),
    );
    if !parsed.history.is_empty() {
        let hist: Vec<JsonValue> = parsed
            .history
            .iter()
            .map(|h| json!({ "role": h.role, "content": h.content }))
            .collect();
        obj.insert("history".to_string(), JsonValue::Array(hist));
    }
    if !parsed.current_msg.is_empty() {
        obj.insert(
            "query".to_string(),
            JsonValue::String(parsed.current_msg.clone()),
        );
    } else if parsed.history.is_empty() {
        obj.insert("query".to_string(), JsonValue::String(String::new()));
    }
    let json_str = serde_json::to_string(&JsonValue::Object(obj)).unwrap_or_default();
    if json_str.encode_utf16().count() > 96000 {
        // JS: json.slice(-96000) berbasis UTF-16 code unit.
        let units: Vec<u16> = json_str.encode_utf16().collect();
        let from = units.len() - 96000;
        String::from_utf16_lossy(&units[from..])
    } else {
        json_str
    }
}

// --- framing SSE upstream (readPplxSseEvents) ---

/// State framing `readPplxSseEvents` asal. `feed` mengembalikan event hasil
/// parse (atau penanda selesai) untuk tiap frame lengkap; `finish`
/// memproses sisa buffer asal (tail `data:`).
pub struct PplxSseReader {
    buffer: String,
    data_lines: Vec<String>,
    pending_bytes: Vec<u8>,
    done: bool,
}

impl Default for PplxSseReader {
    fn default() -> Self {
        PplxSseReader::new()
    }
}

impl PplxSseReader {
    pub fn new() -> Self {
        PplxSseReader {
            buffer: String::new(),
            data_lines: Vec::new(),
            pending_bytes: Vec::new(),
            done: false,
        }
    }

    /// `flush()` asal: gabung dataLines dengan "\n", trim; kosong/`[DONE]`
    /// -> "done"; parse error -> null (dilewati). Mengembalikan:
    /// `Some(Ok(event))` | `Some(Err(()))` = done | `None` = tidak yield.
    fn flush(&mut self) -> Option<Result<JsonValue, ()>> {
        if self.data_lines.is_empty() {
            return None;
        }
        let payload = self.data_lines.join("\n");
        self.data_lines.clear();
        let trimmed = payload.trim();
        if trimmed.is_empty() || trimmed == "[DONE]" {
            return Some(Err(()));
        }
        match serde_json::from_str::<JsonValue>(trimmed) {
            Ok(v) => Some(Ok(v)),
            Err(_) => None,
        }
    }

    /// Beri potongan bytes upstream; kembalikan semua event selesai dari
    /// potongan ini (urut). Pemakaian:
    /// `while !reader.done { match stream.next().await ... }`.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<JsonValue> {
        if self.done {
            return Vec::new();
        }
        self.pending_bytes.extend_from_slice(bytes);
        let text = decode_pending(&mut self.pending_bytes, false);
        self.buffer.push_str(&text);
        let mut events = Vec::new();
        loop {
            let Some(idx) = self.buffer.find('\n') else {
                break;
            };
            let raw_line: String = self.buffer.drain(..idx).collect();
            self.buffer.remove(0); // '\n'
            let line: &str = raw_line.strip_suffix('\r').unwrap_or(&raw_line);
            if line.is_empty() {
                match self.flush() {
                    Some(Err(())) => {
                        self.done = true;
                        break;
                    }
                    Some(Ok(v)) => events.push(v),
                    None => {}
                }
                continue;
            }
            if let Some(rest) = line.strip_prefix("data:") {
                self.data_lines.push(rest.trim_start().to_string());
            }
            if line == "event: end_of_stream" {
                self.done = true;
                break;
            }
        }
        events
    }

    /// Sisa buffer asal setelah upstream habis: decode final, bila trim
    /// mulai `data:` push satu dataLine, flush; yield bila bukan done.
    /// (`&mut self` alih-alih konsumsi agar state unfold tetap bisa dibawa;
    /// setelah finish reader ditandai done dan tidak dipakai lagi.)
    pub fn finish(&mut self) -> Vec<JsonValue> {
        if self.done {
            return Vec::new();
        }
        self.done = true;
        self.buffer
            .push_str(&decode_pending(&mut self.pending_bytes, true));
        if self.buffer.trim().starts_with("data:") {
            let t = self.buffer.trim().to_string();
            self.data_lines
                .push(t.strip_prefix("data:").unwrap_or("").trim_start().to_string());
        }
        match self.flush() {
            Some(Ok(v)) => vec![v],
            _ => Vec::new(),
        }
    }

    pub fn is_done(&self) -> bool {
        self.done
    }
}

/// `TextDecoder.decode(chunk, {stream:true})` asal: tahan tail UTF-8 tak
/// lengkap kecuali final (lossy U+FFFD) — pola sama dengan github.rs.
fn decode_pending(pending: &mut Vec<u8>, final_: bool) -> String {
    let mut end = pending.len();
    if !final_ {
        let mut i = pending.len();
        while i > 0 && (pending[i - 1] & 0xC0) == 0x80 {
            i -= 1;
        }
        if i > 0 {
            let lead = pending[i - 1];
            let need = if lead < 0x80 {
                1
            } else if lead >= 0xF0 {
                4
            } else if lead >= 0xE0 {
                3
            } else if lead >= 0xC0 {
                2
            } else {
                1
            };
            let have = pending.len() - (i - 1);
            if have < need && lead >= 0xC0 {
                end = i - 1;
            }
        }
    }
    let text = String::from_utf8_lossy(&pending[..end]).into_owned();
    pending.drain(..end);
    text
}

// --- extractContent ---

/// Chunk hasil `extractContent` asal (`{ thinking|delta|answer, backendUuid,
/// error?, done? }`).
#[derive(Debug, Clone)]
pub struct ContentChunk {
    pub thinking: Option<String>,
    pub delta: Option<String>,
    pub answer: Option<String>,
    pub backend_uuid: Option<String>,
    pub error: Option<String>,
    pub done: bool,
}

/// State `extractContent` asal; `push_event` mengembalikan chunk yang
/// di-yield asal untuk satu event (termasuk chunk done final di
/// `finish()`), dan `stopped` menandai `break`/`return` asal.
pub struct ExtractState {
    full_answer: String,
    backend_uuid: Option<String>,
    seen_len: usize,
    seen_thinking: std::collections::HashSet<String>,
    stopped: bool,
}

impl Default for ExtractState {
    fn default() -> Self {
        ExtractState::new()
    }
}

impl ExtractState {
    pub fn new() -> Self {
        ExtractState {
            full_answer: String::new(),
            backend_uuid: None,
            seen_len: 0,
            seen_thinking: std::collections::HashSet::new(),
            stopped: false,
        }
    }

    fn backend(&self) -> Option<String> {
        self.backend_uuid.clone()
    }

    fn thinking_chunk(&self, text: &str) -> ContentChunk {
        ContentChunk {
            thinking: Some(text.to_string()),
            delta: None,
            answer: None,
            backend_uuid: self.backend(),
            error: None,
            done: false,
        }
    }

    /// Proses satu event upstream; kembalikan chunk-chunk yang di-yield
    /// asal untuk event ini. `stopped=true` setelah error/final (asal:
    /// `return` pada error, `break` pada final — beda berikut: pada final
    /// chunk done final tetap di-yield oleh `finish()`).
    pub fn push_event(&mut self, event: &JsonValue) -> Vec<ContentChunk> {
        let mut out: Vec<ContentChunk> = Vec::new();
        if js_truthy(event.get("error_code")) || js_truthy(event.get("error_message")) {
            let msg = match event.get("error_message") {
                Some(v) if js_truthy(Some(v)) => js_string(v),
                _ => format!(
                    "Perplexity error: {}",
                    event
                        .get("error_code")
                        .map(js_string)
                        .unwrap_or_else(|| "undefined".to_string())
                ),
            };
            out.push(ContentChunk {
                thinking: None,
                delta: None,
                answer: None,
                backend_uuid: None,
                error: Some(msg),
                done: true,
            });
            self.stopped = true;
            return out;
        }
        if let Some(v) = event.get("backend_uuid").filter(|v| js_truthy(Some(v))) {
            self.backend_uuid = Some(js_string(v));
        }

        let blocks: Vec<JsonValue> = event
            .get("blocks")
            .and_then(JsonValue::as_array)
            .cloned()
            .unwrap_or_default();
        for block in &blocks {
            let usage = block
                .get("intended_usage")
                .and_then(JsonValue::as_str)
                .unwrap_or("");

            if usage == "pro_search_steps" {
                if let Some(steps) = block
                    .get("plan_block")
                    .and_then(|p| p.get("steps"))
                    .and_then(JsonValue::as_array)
                {
                    for step in steps {
                        let step_type = step.get("step_type").and_then(JsonValue::as_str).unwrap_or("");
                        if step_type == "SEARCH_WEB" {
                            if let Some(queries) = step
                                .get("search_web_content")
                                .and_then(|s| s.get("queries"))
                                .and_then(JsonValue::as_array)
                            {
                                for q in queries {
                                    let qr = q.get("query").and_then(JsonValue::as_str).unwrap_or("");
                                    if !qr.is_empty() && !self.seen_thinking.contains(qr) {
                                        self.seen_thinking.insert(qr.to_string());
                                        out.push(self.thinking_chunk(&format!("Searching: {qr}")));
                                    }
                                }
                            }
                        } else if step_type == "READ_RESULTS" {
                            if let Some(urls) = step
                                .get("read_results_content")
                                .and_then(|s| s.get("urls"))
                                .and_then(JsonValue::as_array)
                            {
                                for u in urls.iter().take(3) {
                                    let us = u.as_str().unwrap_or("");
                                    if !us.is_empty() && !self.seen_thinking.contains(us) {
                                        self.seen_thinking.insert(us.to_string());
                                        out.push(self.thinking_chunk(&format!("Reading: {us}")));
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if usage == "plan" {
                if let Some(goals) = block
                    .get("plan_block")
                    .and_then(|p| p.get("goals"))
                    .and_then(JsonValue::as_array)
                {
                    for goal in goals {
                        let desc = goal.get("description").and_then(JsonValue::as_str).unwrap_or("");
                        if !desc.is_empty() && !self.seen_thinking.contains(desc) {
                            self.seen_thinking.insert(desc.to_string());
                            out.push(self.thinking_chunk(desc));
                        }
                    }
                }
            }

            if !usage.contains("markdown") {
                continue;
            }
            let Some(mb) = block.get("markdown_block") else {
                continue;
            };
            let chunks: Vec<String> = mb
                .get("chunks")
                .and_then(JsonValue::as_array)
                .map(|a| a.iter().map(|c| c.as_str().unwrap_or("").to_string()).collect())
                .unwrap_or_default();
            if chunks.is_empty() {
                continue;
            }

            if mb.get("progress").and_then(JsonValue::as_str) == Some("DONE") {
                self.full_answer = chunks.join("");
                // Chunk done asal TIDAK di-yield untuk DONE markdown (hanya
                // assignment fullAnswer); builder streaming/non-streaming
                // mengambil fullAnswer dari chunk done FINAL extractContent
                // (finish()) — lihat finish(). seen_len TIDAK diperbarui
                // pada jalur ini di asal, dipertahankan persis.
            } else {
                let chunk_text = chunks.join("");
                let cumulative = format!("{}{}", self.full_answer, chunk_text);
                if utf16_len(&cumulative) > self.seen_len {
                    let delta = utf16_slice_from(&cumulative, self.seen_len);
                    self.full_answer = cumulative;
                    self.seen_len = utf16_len(&self.full_answer);
                    out.push(ContentChunk {
                        thinking: None,
                        delta: Some(delta),
                        answer: Some(self.full_answer.clone()),
                        backend_uuid: self.backend(),
                        error: None,
                        done: false,
                    });
                }
            }
        }

        if blocks.is_empty() {
            if let Some(text_v) = event.get("text").filter(|v| js_truthy(Some(v))) {
                let t = js_string(text_v).trim().to_string();
                if utf16_len(&t) > self.seen_len {
                    let delta = utf16_slice_from(&t, self.seen_len);
                    self.full_answer = t.clone();
                    self.seen_len = utf16_len(&t);
                    out.push(ContentChunk {
                        thinking: None,
                        delta: Some(delta),
                        answer: Some(t),
                        backend_uuid: self.backend(),
                        error: None,
                        done: false,
                    });
                }
            }
        }

        if js_truthy(event.get("final")) || event.get("status").and_then(JsonValue::as_str) == Some("COMPLETED") {
            self.stopped = true;
        }
        out
    }

    /// Yield final asal: `{ delta: "", answer: fullAnswer, backendUuid, done: true }`.
    pub fn finish(&self) -> ContentChunk {
        ContentChunk {
            thinking: None,
            delta: Some(String::new()),
            answer: Some(self.full_answer.clone()),
            backend_uuid: self.backend(),
            error: None,
            done: true,
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped
    }
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// JS `cumulative.slice(seenLen)` berbasis UTF-16 code unit.
fn utf16_slice_from(s: &str, start: usize) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    if start >= units.len() {
        return String::new();
    }
    String::from_utf16_lossy(&units[start..])
}

// --- response building ---

/// Frame OpenAI chunk yang dibangun executor ini (bukan `chatChunkSse`
/// util): `{ id, object, created, model, system_fingerprint: null, choices:
/// [{ index: 0, delta, finish_reason, logprobs: null }] }` — urutan key
/// persis asal, dibangun sebagai string manual (lihat catatan
/// `open_sse_utils_sse` soal `preserve_order`).
fn pplx_chunk_frame(
    cid: &str,
    created: u64,
    model: &str,
    delta: &JsonValue,
    finish_reason: Option<&str>,
) -> String {
    let ser = |v: &JsonValue| serde_json::to_string(v).unwrap_or_else(|_| "null".to_string());
    let finish_json = finish_reason
        .map(|f| JsonValue::String(f.to_string()))
        .unwrap_or(JsonValue::Null);
    format!(
        "data: {{\"id\":{},\"object\":\"chat.completion.chunk\",\"created\":{},\"model\":{},\"system_fingerprint\":null,\"choices\":[{{\"index\":0,\"delta\":{},\"finish_reason\":{},\"logprobs\":null}}]}}\n\n",
        ser(&JsonValue::String(cid.to_string())),
        created,
        ser(&JsonValue::String(model.to_string())),
        ser(delta),
        ser(&finish_json)
    )
}

/// Response JSON error (pola uc-web.rs/veoaifree-web.rs: status + body
/// dibangun lewat `axum::http::Response` -> `reqwest::Response::from`).
fn json_response(status: u16, body: &JsonValue) -> reqwest::Response {
    let text = serde_json::to_string(body).unwrap_or_default();
    let http_response = axum::http::Response::builder()
        .status(status)
        .header("Content-Type", "application/json")
        .body(text)
        .expect("valid response builder");
    reqwest::Response::from(http_response)
}

/// Penutup stream persis asal: frame finish "stop" + SSE_DONE lalu
/// sessionStore(history, currentMsg, cleanResponse(fullAnswer), uuid).
fn close_stream_frames(
    out: &mut String,
    full_answer: &str,
    resp_backend_uuid: &Option<String>,
    history: &[HistoryMsg],
    current_msg: &str,
    cid: &str,
    created: u64,
    model: &str,
) {
    out.push_str(&pplx_chunk_frame(cid, created, model, &json!({}), Some("stop")));
    out.push_str(SSE_DONE);
    session_store(
        history,
        current_msg,
        &clean_response(full_answer, true),
        resp_backend_uuid.as_deref(),
    );
}

/// Satu iterasi loop `extractContent` di `buildStreamingResponse` asal.
/// Mengembalikan true bila loop asal `break` (error/done).
fn apply_chunk_stream(
    chunk: &ContentChunk,
    out: &mut String,
    full_answer: &mut String,
    resp_backend_uuid: &mut Option<String>,
    cid: &str,
    created: u64,
    model: &str,
) -> bool {
    if let Some(b) = &chunk.backend_uuid {
        *resp_backend_uuid = Some(b.clone());
    }
    if let Some(err) = &chunk.error {
        out.push_str(&pplx_chunk_frame(
            cid,
            created,
            model,
            &json!({ "content": format!("[Error: {err}]") }),
            None,
        ));
        return true;
    }
    if let Some(thinking) = &chunk.thinking {
        out.push_str(&pplx_chunk_frame(
            cid,
            created,
            model,
            &json!({ "reasoning_content": format!("{thinking}\n") }),
            None,
        ));
        return false;
    }
    if chunk.done {
        // `fullAnswer = chunk.answer || fullAnswer` asal ("" falsy JS).
        if let Some(ans) = &chunk.answer {
            if !ans.is_empty() {
                *full_answer = ans.clone();
            }
        }
        return true;
    }
    if let Some(dt_raw) = &chunk.delta {
        if !dt_raw.is_empty() {
            let dt = clean_response(dt_raw, false);
            if !dt.is_empty() {
                out.push_str(&pplx_chunk_frame(
                    cid,
                    created,
                    model,
                    &json!({ "content": dt }),
                    None,
                ));
            }
        }
    }
    if let Some(ans) = &chunk.answer {
        if !ans.is_empty() {
            *full_answer = ans.clone();
        }
    }
    false
}

/// Proses event-event dari satu potongan upstream melalui extractContent;
/// kembalikan true bila loop asal break (chunk error/done diterapkan atau
/// extract stopped oleh final/error).
fn process_events_stream(
    events: &[JsonValue],
    out: &mut String,
    extract: &mut ExtractState,
    full_answer: &mut String,
    resp_backend_uuid: &mut Option<String>,
    cid: &str,
    created: u64,
    model: &str,
) -> bool {
    for ev in events {
        let chunks = extract.push_event(ev);
        for ch in &chunks {
            if apply_chunk_stream(ch, out, full_answer, resp_backend_uuid, cid, created, model) {
                return true;
            }
        }
        if extract.is_stopped() {
            return true;
        }
    }
    false
}

type StreamState = (
    futures_util::stream::BoxStream<'static, Result<axum::body::Bytes, reqwest::Error>>,
    PplxSseReader,
    ExtractState,
    String,
    Option<String>,
    bool,
    bool,
    String,
    String,
    u64,
    Vec<HistoryMsg>,
    String,
    Option<tokio_util::sync::CancellationToken>,
);

/// `buildStreamingResponse` asal sebagai stream `futures_util::stream`.
/// Urutan frame persis asal: role chunk -> loop extractContent
/// (error/thinking/delta) -> finish "stop" -> SSE_DONE -> sessionStore.
/// Kegagalan stream upstream di tengah jalan menghasilkan frame
/// `[Stream error: ...]` + finish "stop" + SSE_DONE persis asal (catch di
/// JS; sessionStore tidak dipanggil pada jalur itu).
pub fn build_streaming_body(
    upstream: reqwest::Response,
    model: String,
    cid: String,
    created: u64,
    history: Vec<HistoryMsg>,
    current_msg: String,
    abort: Option<tokio_util::sync::CancellationToken>,
) -> reqwest::Body {
    let upstream_stream: futures_util::stream::BoxStream<
        'static,
        Result<axum::body::Bytes, reqwest::Error>,
    > = Box::pin(upstream.bytes_stream());
    let init: StreamState = (
        upstream_stream,
        PplxSseReader::new(),
        ExtractState::new(),
        String::new(),
        None,
        false,
        false,
        model,
        cid,
        created,
        history,
        current_msg,
        abort,
    );
    let stream = futures_util::StreamExt::fuse(futures_util::stream::unfold(init, |state| async move {
        let (
            mut upstream,
            mut reader,
            mut extract,
            mut full_answer,
            mut resp_backend_uuid,
            mut started,
            mut finished,
            model,
            cid,
            created,
            history,
            current_msg,
            abort,
        ) = state;
        if finished {
            return None;
        }
        let mut out = String::new();
        if !started {
            started = true;
            out.push_str(&pplx_chunk_frame(
                &cid,
                created,
                &model,
                &json!({ "role": "assistant" }),
                None,
            ));
        }
        loop {
            if is_aborted(&abort) {
                // SECURITY: pesan konstan values-free; buffer parsial
                // dibuang, bukan EOF bersih (pola windsurf/trae).
                finished = true;
                let next: StreamState = (
                    upstream,
                    reader,
                    extract,
                    full_answer,
                    resp_backend_uuid,
                    started,
                    finished,
                    model,
                    cid,
                    created,
                    history,
                    current_msg,
                    abort,
                );
                return Some((Err("Request aborted".to_string()), next));
            }
            if extract.is_stopped() {
                // final/error upstream: asal break lalu close.
                close_stream_frames(
                    &mut out,
                    &full_answer,
                    &resp_backend_uuid,
                    &history,
                    &current_msg,
                    &cid,
                    created,
                    &model,
                );
                finished = true;
                let next: StreamState = (
                    upstream,
                    reader,
                    extract,
                    full_answer,
                    resp_backend_uuid,
                    started,
                    finished,
                    model,
                    cid,
                    created,
                    history,
                    current_msg,
                    abort,
                );
                return Some((Ok::<_, String>(axum::body::Bytes::from(out.into_bytes())), next));
            }
            let abort_token = abort.clone();
            let next_item = match abort_token {
                Some(token) => tokio::select! {
                    biased;
                    _ = token.cancelled() => {
                        finished = true;
                        let next: StreamState = (
                            upstream,
                            reader,
                            extract,
                            full_answer,
                            resp_backend_uuid,
                            started,
                            finished,
                            model,
                            cid,
                            created,
                            history,
                            current_msg,
                            abort,
                        );
                        return Some((Err("Request aborted".to_string()), next));
                    }
                    item = upstream.next() => item,
                },
                None => upstream.next().await,
            };
            match next_item {
                Some(Ok(bytes)) => {
                    let events = reader.feed(&bytes);
                    let brk = process_events_stream(
                        &events,
                        &mut out,
                        &mut extract,
                        &mut full_answer,
                        &mut resp_backend_uuid,
                        &cid,
                        created,
                        &model,
                    );
                    if brk {
                        close_stream_frames(
                            &mut out,
                            &full_answer,
                            &resp_backend_uuid,
                            &history,
                            &current_msg,
                            &cid,
                            created,
                            &model,
                        );
                        finished = true;
                        let next: StreamState = (
                            upstream,
                            reader,
                            extract,
                            full_answer,
                            resp_backend_uuid,
                            started,
                            finished,
                            model,
                            cid,
                            created,
                            history,
                            current_msg,
                            abort,
                        );
                        return Some((
                            Ok::<_, String>(axum::body::Bytes::from(out.into_bytes())),
                            next,
                        ));
                    }
                }
                Some(Err(e)) => {
                    // catch asal: [Stream error: ...] dengan finish stop,
                    // lalu SSE_DONE; sessionStore TIDAK dipanggil.
                    out.push_str(&pplx_chunk_frame(
                        &cid,
                        created,
                        &model,
                        &json!({ "content": format!("[Stream error: {e}]") }),
                        Some("stop"),
                    ));
                    out.push_str(SSE_DONE);
                    finished = true;
                    let next: StreamState = (
                        upstream,
                        reader,
                        extract,
                        full_answer,
                        resp_backend_uuid,
                        started,
                        finished,
                        model,
                        cid,
                        created,
                        history,
                        current_msg,
                        abort,
                    );
                    return Some((
                        Ok::<_, String>(axum::body::Bytes::from(out.into_bytes())),
                        next,
                    ));
                }
                None => {
                    // Habis: sisa buffer reader (tail data:) lalu chunk
                    // done final extractContent, lalu close asal.
                    let tail = reader.finish();
                    let brk = process_events_stream(
                        &tail,
                        &mut out,
                        &mut extract,
                        &mut full_answer,
                        &mut resp_backend_uuid,
                        &cid,
                        created,
                        &model,
                    );
                    if !brk {
                        let fin = extract.finish();
                        let _ = apply_chunk_stream(
                            &fin,
                            &mut out,
                            &mut full_answer,
                            &mut resp_backend_uuid,
                            &cid,
                            created,
                            &model,
                        );
                    }
                    close_stream_frames(
                        &mut out,
                        &full_answer,
                        &resp_backend_uuid,
                        &history,
                        &current_msg,
                        &cid,
                        created,
                        &model,
                    );
                    finished = true;
                    let next: StreamState = (
                        upstream,
                        reader,
                        extract,
                        full_answer,
                        resp_backend_uuid,
                        started,
                        finished,
                        model,
                        cid,
                        created,
                        history,
                        current_msg,
                        abort,
                    );
                    if out.is_empty() {
                        return None;
                    }
                    return Some((
                        Ok::<_, String>(axum::body::Bytes::from(out.into_bytes())),
                        next,
                    ));
                }
            }
            if !out.is_empty() {
                let next: StreamState = (
                    upstream,
                    reader,
                    extract,
                    full_answer,
                    resp_backend_uuid,
                    started,
                    finished,
                    model,
                    cid,
                    created,
                    history,
                    current_msg,
                    abort,
                );
                return Some((
                    Ok::<_, String>(axum::body::Bytes::from(out.into_bytes())),
                    next,
                ));
            }
        }
    }));
    reqwest::Body::wrap_stream(stream)
}

/// `buildNonStreamingResponse` asal: agregasi penuh, error upstream ->
/// 502 `PPLX_ERROR`, sukses -> chat.completion dengan usage
/// `ceil(len/4)` persis asal (JS `.length` = UTF-16 code unit).
pub async fn build_non_streaming_response(
    upstream: reqwest::Response,
    model: &str,
    cid: &str,
    created: u64,
    history: &[HistoryMsg],
    current_msg: &str,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> reqwest::Response {
    let mut reader = PplxSseReader::new();
    let mut extract = ExtractState::new();
    let mut full_answer = String::new();
    let mut resp_backend_uuid: Option<String> = None;
    let mut thinking_parts: Vec<String> = Vec::new();

    let mut upstream = upstream.bytes_stream();
    'outer: loop {
        if is_aborted(abort) {
            return json_response(
                499,
                &json!({
                    "error": { "message": "Request aborted", "type": "upstream_error", "code": "PPLX_ERROR" }
                }),
            );
        }
        if extract.is_stopped() {
            break;
        }
        match upstream.next().await {
            Some(Ok(bytes)) => {
                let events = reader.feed(&bytes);
                for ev in &events {
                    let chunks = extract.push_event(ev);
                    for chunk in &chunks {
                        if let Some(b) = &chunk.backend_uuid {
                            resp_backend_uuid = Some(b.clone());
                        }
                        if let Some(err) = &chunk.error {
                            return json_response(
                                502,
                                &json!({
                                    "error": { "message": err, "type": "upstream_error", "code": "PPLX_ERROR" }
                                }),
                            );
                        }
                        if let Some(t) = &chunk.thinking {
                            thinking_parts.push(t.clone());
                            continue;
                        }
                        if chunk.done {
                            // `fullAnswer = chunk.answer || fullAnswer` asal:
                            // answer "" (falsy JS) mempertahankan nilai lama.
                            if let Some(ans) = &chunk.answer {
                                if !ans.is_empty() {
                                    full_answer = ans.clone();
                                }
                            }
                            break 'outer;
                        }
                        if let Some(ans) = &chunk.answer {
                            if !ans.is_empty() {
                                full_answer = ans.clone();
                            }
                        }
                    }
                    if extract.is_stopped() {
                        break 'outer;
                    }
                }
            }
            Some(Err(_)) => {
                // JS: read() throw akan propagate keluar buildNonStreaming
                // (tidak ada catch) — di port ini diperlakukan sebagai
                // akhir stream (fail-open seperti jalur streaming asal
                // yang catch). ponytail: samakan bila chatCore butuh error.
                break;
            }
            None => {
                let tail = reader.finish();
                for ev in &tail {
                    let chunks = extract.push_event(ev);
                    for chunk in &chunks {
                        if let Some(b) = &chunk.backend_uuid {
                            resp_backend_uuid = Some(b.clone());
                        }
                        if let Some(err) = &chunk.error {
                            return json_response(
                                502,
                                &json!({
                                    "error": { "message": err, "type": "upstream_error", "code": "PPLX_ERROR" }
                                }),
                            );
                        }
                        if let Some(t) = &chunk.thinking {
                            thinking_parts.push(t.clone());
                            continue;
                        }
                        if chunk.done {
                            // `fullAnswer = chunk.answer || fullAnswer` asal:
                            // answer "" (falsy JS) mempertahankan nilai lama.
                            if let Some(ans) = &chunk.answer {
                                if !ans.is_empty() {
                                    full_answer = ans.clone();
                                }
                            }
                            break 'outer;
                        }
                        if let Some(ans) = &chunk.answer {
                            if !ans.is_empty() {
                                full_answer = ans.clone();
                            }
                        }
                    }
                }
                let fin = extract.finish();
                if let Some(b) = &fin.backend_uuid {
                    resp_backend_uuid = Some(b.clone());
                }
                if let Some(ans) = &fin.answer {
                    if !ans.is_empty() {
                        full_answer = ans.clone();
                    }
                }
                break;
            }
        }
    }

    let full_answer = clean_response(&full_answer, true);
    session_store(history, current_msg, &full_answer, resp_backend_uuid.as_deref());

    let reasoning_content: Option<String> = if thinking_parts.is_empty() {
        None
    } else {
        Some(thinking_parts.join("\n"))
    };
    let mut msg = json!({ "role": "assistant", "content": full_answer });
    if let Some(rc) = &reasoning_content {
        if let Some(obj) = msg.as_object_mut() {
            obj.insert("reasoning_content".to_string(), JsonValue::String(rc.clone()));
        }
    }
    let prompt_tokens = (utf16_len(current_msg) as f64 / 4.0).ceil() as u64;
    let completion_tokens = (utf16_len(&full_answer) as f64 / 4.0).ceil() as u64;

    json_response(
        200,
        &json!({
            "id": cid,
            "object": "chat.completion",
            "created": created,
            "model": model,
            "system_fingerprint": null,
            "choices": [{ "index": 0, "message": msg, "finish_reason": "stop", "logprobs": null }],
            "usage": {
                "prompt_tokens": prompt_tokens,
                "completion_tokens": completion_tokens,
                "total_tokens": prompt_tokens + completion_tokens,
            },
        }),
    )
}

// --- executor ---

/// `PerplexityWebExecutor extends BaseExecutor` (`super("perplexity-web",
/// PROVIDERS["perplexity-web"])`).
#[derive(Clone)]
pub struct PerplexityWebExecutor {
    pub base: BaseExecutor,
}

impl PerplexityWebExecutor {
    /// `constructor()`: `super("perplexity-web", PROVIDERS["perplexity-web"])`.
    pub fn new() -> Self {
        let config = crate::registry::by_id("perplexity-web")
            .and_then(|d| d.transport())
            .map(registry_value_to_json);
        PerplexityWebExecutor {
            base: BaseExecutor::new("perplexity-web", config),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `execute({model, body, stream, credentials, signal, log})` asal —
    /// port 1:1, mengembalikan `reqwest::Response` (kontrak ChatExecutor).
    /// `signal` kini dibawa sebagai `abort` dari `req.abort` (clone di
    /// trait); `log` diganti tracing target `"PPLX-WEB"`. Cookie
    /// session-token tidak pernah masuk log/error.
    pub async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        if is_aborted(&abort) {
            return Err("Request aborted".to_string());
        }
        let endpoint = self
            .base
            .cfg_str("baseUrl")
            .map(str::to_string)
            .unwrap_or_else(pplx_sse_endpoint);
        let messages = body.get("messages").and_then(JsonValue::as_array);
        let Some(messages) = messages.filter(|m| !m.is_empty()) else {
            return Ok(json_response(
                400,
                &json!({
                    "error": { "message": "Missing or empty messages array", "type": "invalid_request" }
                }),
            ));
        };

        let thinking = body.get("thinking").and_then(JsonValue::as_bool) == Some(true)
            || (body.get("reasoning_effort").is_some_and(|v| !v.is_null())
                && body.get("reasoning_effort").and_then(JsonValue::as_str) != Some("none"));

        let (pplx_mode, model_pref): (String, String);
        if thinking {
            if let Some(pref) = thinking_map_get(model) {
                pplx_mode = "copilot".to_string();
                model_pref = pref.to_string();
                tracing::info!(target: "PPLX-WEB", "Thinking mode → {model} using {model_pref}");
            } else if let Some((m, pref)) = model_map_get(model) {
                pplx_mode = m.to_string();
                model_pref = pref.to_string();
            } else {
                pplx_mode = "copilot".to_string();
                model_pref = model.to_string();
                tracing::info!(target: "PPLX-WEB", "Unmapped model {model}, using as raw preference");
            }
        } else if let Some((m, pref)) = model_map_get(model) {
            pplx_mode = m.to_string();
            model_pref = pref.to_string();
        } else {
            pplx_mode = "copilot".to_string();
            model_pref = model.to_string();
            tracing::info!(target: "PPLX-WEB", "Unmapped model {model}, using as raw preference");
        }

        let parsed = parse_openai_messages(messages);
        let follow_up_uuid = session_lookup(&parsed.history);
        if let Some(uuid) = &follow_up_uuid {
            let prefix: String = uuid.chars().take(12).collect();
            tracing::info!(target: "PPLX-WEB", "Session continue: {prefix}...");
        }

        let query = build_query(&parsed, follow_up_uuid.as_deref(), body.get("tools"));
        if query.trim().is_empty() {
            return Ok(json_response(
                400,
                &json!({
                    "error": { "message": "Empty query after processing", "type": "invalid_request" }
                }),
            ));
        }

        let pplx_body = build_pplx_request_body(&query, &pplx_mode, &model_pref, follow_up_uuid.as_deref());

        let mut headers = Headers::new();
        headers.set("Content-Type", "application/json");
        headers.set("Accept", "text/event-stream");
        headers.set("Origin", "https://www.perplexity.ai");
        headers.set("Referer", "https://www.perplexity.ai/");
        headers.set("User-Agent", PPLX_USER_AGENT);
        headers.set("X-App-ApiClient", "default");
        headers.set("X-App-ApiVersion", PPLX_API_VERSION);

        if let Some(token) = credential_str(credentials, "accessToken") {
            headers.set("Authorization", &format!("Bearer {token}"));
        } else if let Some(api_key) = credential_str(credentials, "apiKey") {
            // Cookie session-token: hanya dipakai sebagai header, tidak di-log.
            headers.set(
                "Cookie",
                &format!("__Secure-next-auth.session-token={api_key}"),
            );
        }

        tracing::info!(target: "PPLX-WEB", "Query to {model} (pref={model_pref}, mode={pplx_mode}), len={}", query.len());

        let body_str = serde_json::to_string(&pplx_body)
            .map_err(|e| format!("serialize request body: {e}"))?;
        let options = crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions::new(
            headers,
            Some(body_str.into_bytes()),
        );
        let response = match crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(
            &endpoint,
            &options,
            None,
        )
        .await
        {
            Ok(r) => r,
            Err(e) => {
                tracing::error!(target: "PPLX-WEB", "Fetch failed: {e}");
                return Ok(json_response(
                    502,
                    &json!({
                        "error": { "message": format!("Perplexity connection failed: {e}"), "type": "upstream_error" }
                    }),
                ));
            }
        };

        if !response.status().is_success() {
            let status = response.status().as_u16();
            let err_msg = if status == 401 || status == 403 {
                "Perplexity auth failed — session cookie may be expired. Re-paste your __Secure-next-auth.session-token."
            } else if status == 429 {
                "Perplexity rate limited. Wait a moment and retry."
            } else {
                // format mengikuti `Perplexity returned HTTP ${status}` asal
                return Ok(json_response(
                    status,
                    &json!({
                        "error": { "message": format!("Perplexity returned HTTP {status}"), "type": "upstream_error", "code": format!("HTTP_{status}") }
                    }),
                ));
            };
            tracing::warn!(target: "PPLX-WEB", "{err_msg}");
            return Ok(json_response(
                status,
                &json!({
                    "error": { "message": err_msg, "type": "upstream_error", "code": format!("HTTP_{status}") }
                }),
            ));
        }

        if is_aborted(&abort) {
            return Err("Request aborted".to_string());
        }
        let cid = format!(
            "chatcmpl-pplx-{}",
            &uuid::Uuid::new_v4().to_string()[..12]
        );
        let created = (now_ms() / 1000) as u64;

        if stream {
            let body = build_streaming_body(
                response,
                model.to_string(),
                cid.clone(),
                created,
                parsed.history.clone(),
                parsed.current_msg.clone(),
                abort.clone(),
            );
            let mut builder = axum::http::Response::builder().status(200);
            for (k, v) in SSE_HEADERS_NO_BUFFER {
                builder = builder.header(*k, *v);
            }
            let http_response = builder
                .body(body)
                .map_err(|e| format!("invalid response builder: {e}"))?;
            Ok(reqwest::Response::from(http_response))
        } else {
            Ok(build_non_streaming_response(
                response,
                model,
                &cid,
                created,
                &parsed.history,
                &parsed.current_msg,
                &abort,
            )
            .await)
        }
    }
}

impl Default for PerplexityWebExecutor {
    fn default() -> Self {
        PerplexityWebExecutor::new()
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for PerplexityWebExecutor {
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
    "open-sse/executors/perplexity-web.js"
}
