//! Port dari 9router `open-sse/executors/kiro.js` (1332 baris).
//!
//! `KiroExecutor extends BaseExecutor("kiro", PROVIDERS.kiro)`:
//! - `execute` delegasi ke loop base (fallback endpoint + retry), lalu
//!   transform frame biner AWS EventStream menjadi SSE OpenAI
//!   (`transformEventStreamToSSE`).
//! - Integrity gate opsional: stream hasil transform dibaca PENUH ke
//!   memori (`maxBytes`), diinspeksi, dan bila invalid dilakukan SATU
//!   retry terbatas dengan instruksi repair di turn user saat ini
//!   (`attachIntegrityGate`/`runIntegrityRecovery`). Dimatikan env
//!   `KIRO_INTEGRITY_GATE=off`.
//! - Fallback CreateResponse (`POST /v1/responses`) pada 429
//!   `USER_REQUEST_RATE_EXCEEDED`, atau langsung bila env mode `always`.
//!
//! Mapping nama: `buildHeaders -> build_headers`,
//! `getOrderedBaseUrls -> get_ordered_base_urls`, `buildUrl -> build_url`,
//! `shouldRetry -> should_retry`, `transformRequest -> transform_request`,
//! `executeCreateResponse -> execute_create_response`,
//! `attachIntegrityGate -> attach_integrity_gate`,
//! `runIntegrityRecovery -> run_integrity_recovery`,
//! `integrityFailureSSE -> integrity_failure_sse`,
//! `readRecoverableIntegrityAttempt -> read_recoverable_integrity_attempt`,
//! `readIntegrityAttempt -> read_integrity_attempt`,
//! `transformEventStreamToSSE -> transform_event_stream_to_sse` (mesin
//! state [`KiroSseState`]; helper bebas [`normalize_stop_reason`],
//! [`stop_disposition`], [`merge_stop_reason`], [`is_ellipsis_only`],
//! [`is_short_future_action`], [`append_repair_instruction`]),
//! `refreshCredentials -> refresh_credentials`, kontrak trait `execute`
//! (`execute`/`execute_streaming`/`execute_common`).
//!
//! ponytail (perbedaan yang dipaksa bahasa/kontrak, upgrade path):
//! - `log` JS tidak ada di `ExecutorRequest` kontrak trait; `log` ->
//!   `tracing` target `"KIRO"`. `proxyOptions` dibaca dari
//!   `credentials.proxyOptions` bila pemanggil menyisipkannya, selain itu
//!   `None`.
//! - `signal` JS kini terhubung: `req.abort` (CancellationToken) di-thread
//!   sebagai `Option<CancellationToken>` clone lewat `execute_common` ke
//!   `execute_base_once` (kepala loop retry + semua jeda retry),
//!   `execute_create_response` (jeda 429 1500ms), `attach_integrity_gate`/
//!   `run_integrity_recovery`/`read_integrity_attempt` (kepala loop baca
//!   EventStream), dan field `abort` [`KiroSseState`] (kepala `poll_next`
//!   jalur stream langsung). Titik yang belum terjangkau: await
//!   `proxy_aware_fetch` itu sendiri (hanya dibatasi timeout; di
//!   `execute_base_once` timeout connect, di integrity gate timeout
//!   ttft/stall), read upstream yang sedang Pending (`poll_next` tidak
//!   mendaftarkan waker token — abort terlihat di poll/iterasi
//!   berikutnya), dan unfold stream CreateResponse. Token `None`
//!   (pemanggil non-req) = perilaku lama persis.
//! - `AbortController` gate + `readWithTimeout` -> `tokio::select!` atas
//!   watch-channel cancel + `tokio::time::timeout` per-read; heartbeat
//!   pertama (`: kiro-validation`) disisipkan di depan payload buffer
//!   saat release (JS `start` langsung enqueue heartbeat pertama lalu
//!   interval 10s; di sini body gate dibaca PENUH sebelum release, jadi
//!   heartbeat 10s berikutnya tidak terlihat client — urutan byte hasil
//!   identik: heartbeat pertama selalu di depan payload utuh. Di JS
//!   heartbeat interval tetap muncul selama validasi lama; di sini
//!   `attachIntegrityGate` menunggu `runIntegrityRecovery` selesai dulu,
//!   jadi validasi >10s tidak menghasilkan heartbeat tengah — beda
//!   terlihat-client saja, bytes akhir sama.
//! - `response.clone()` untuk peeking 429 -> body error dibaca sekali
//!   lalu di-rebuild via `axum::http::Response -> reqwest::Response::from`
//!   (pola `commandcode.rs`); status/header dipertahankan.
//! - Regex JS (heuristik future-action) diterjemahkan manual per segmen
//!   (pola `bedrock.rs`); tidak ada crate regex di workspace.
//! - `shouldRetry` subclass: `BaseExecutor::execute_with` tidak menerima
//!   hook status->fallback selain 429, jadi loop `execute` di file ini
//!   meniru loop base 1:1 (retry `tryRetry` + `should_retry` override)
//!   supaya `KIRO_ENDPOINT_FALLBACK_STATUSES=[401,403,404]` tetap jalan.
//!   Bila base menerima hook, loop ini bisa diganti `execute_with`.
//! - `STREAM_FIRST_CHUNK_TIMEOUT_MS` (`config/runtimeConfig.js`) belum
//!   terdaftar di crate root; nilai lokal 200s persis asal dipakai
//!   (env `KIRO_TOOL_CALL_REPAIR_TIMEOUT_MS` tetap menang di atasnya).
//! - `structuredClone` -> `Clone` serde_json; `uuidv4()` -> crate `uuid`
//!   (sudah dependensi workspace); `console.error` -> `tracing::error!`.
//!   Token tidak pernah di-log.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{Stream, StreamExt};
use serde_json::{json, Map, Value as JsonValue};
use tokio::sync::watch;

use crate::open_sse_config_aws_constants::AWS_EVENTSTREAM;
use crate::open_sse_config_kiro_constants::{
    resolve_kiro_model, KIRO_CODEWHISPERER_TARGET, KIRO_ENDPOINT_FALLBACK_STATUSES,
    KIRO_RUNTIME_REGIONS,
};
use crate::open_sse_executors::base::{
    credential_str, headers_from_json, resolve_retry_entry, BaseExecutor, Headers,
    DEFAULT_RETRY_CONFIG,
};
use crate::open_sse_shared_kiro_identity::build_kiro_identity_headers;
use crate::open_sse_utils_aws_event_stream::{crc32, parse_event_frame, EventFrame, EventStreamLimits};
use crate::open_sse_utils_kiro_create_response::{
    build_kiro_create_response_body, build_kiro_create_response_headers,
    build_kiro_create_response_url, process_create_response_event,
    CreateResponseSseState,
};
use crate::open_sse_utils_sse_constants::{SSE_DONE, SSE_HEADERS};
use crate::providers_capabilities::get_capabilities_for_model;

// --- konstanta modul (kiro.js baris 25-149) ---

/// `KIRO_REPAIR_BUFFER_MAX_BYTES`.
const KIRO_REPAIR_BUFFER_MAX_BYTES: usize = 8 * 1024 * 1024;
/// `KIRO_SERVICE_REGIONS` — regions per service host; region di luar set
/// tidak pernah disambung ke hostname.
const KIRO_SERVICE_REGIONS: &[(&str, &[&str])] = &[
    ("q", &["us-east-1", "eu-central-1"]),
    ("runtime", KIRO_RUNTIME_REGIONS),
    ("codewhisperer", &["us-east-1"]),
];
/// `KIRO_REPAIR_HEARTBEAT_MS`.
const KIRO_REPAIR_HEARTBEAT_MS: u64 = 10_000;
/// `KIRO_SHORT_FINAL_MAX_CHARS`.
const KIRO_SHORT_FINAL_MAX_CHARS: usize = 800;
/// `EVENTSTREAM_MAX_MESSAGE_BYTES` / `EVENTSTREAM_MAX_HEADERS_BYTES`.
const EVENTSTREAM_MAX_MESSAGE_BYTES: usize = AWS_EVENTSTREAM.max_message_bytes;
const EVENTSTREAM_MAX_HEADERS_BYTES: usize = AWS_EVENTSTREAM.max_headers_bytes;
// ponytail: STREAM_FIRST_CHUNK_TIMEOUT_MS (runtimeConfig, env 200s) belum
// terdaftar di crate root — nilai persis asal di sini.
const STREAM_FIRST_CHUNK_TIMEOUT_MS_LOCAL: u64 = 200 * 1000;

/// `KIRO_EVENT_TYPES`.
const KIRO_EVENT_TYPES: &[&str] = &[
    "assistantResponseEvent",
    "reasoningContentEvent",
    "codeEvent",
    "toolUseEvent",
    "messageStopEvent",
    "metadataEvent",
    "MetadataEvent",
    "contextUsageEvent",
    "meteringEvent",
    "metricsEvent",
];

/// `REPAIR_INSTRUCTIONS`.
fn repair_instruction(kind: &str) -> &'static str {
    match kind {
        "tool" => "Retry the previous response because its Kiro tool_call wrapper was malformed. If you use the wrapper tool named tool_call, its input must contain a non-empty name and an arguments field.",
        "ellipsis" => "Retry the previous response because it ended with only an ellipsis. Return the complete final answer, not only ... or ….",
        "short_final" => "Retry the previous response because its final only announced a future action. Complete the check now and return the result or a concrete blocker.",
        _ => "Retry the previous incomplete Kiro response.",
    }
}

/// `KIRO_TRUNCATION_STOP_REASONS`.
const KIRO_TRUNCATION_STOP_REASONS: &[&str] = &["model_context_window_exceeded", "max_tokens"];

/// `envPositiveInt(name, fallback)`.
fn env_positive_int(name: &str, fallback: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|n| *n > 0)
        .map(|n| n as u64)
        .unwrap_or(fallback)
}

fn concat_chunks(chunks: &[Vec<u8>]) -> Vec<u8> {
    let total: usize = chunks.iter().map(|c| c.len()).sum();
    let mut out = Vec::with_capacity(total);
    for chunk in chunks {
        out.extend_from_slice(chunk);
    }
    out
}

/// `appendRepairInstruction(body, kind)` — instruksi masuk ke turn user
/// saat ini, BUKAN `systemPrompt` top-level (kiro.dev menjawab 400
/// `REQUEST_BODY_INVALID` untuk field itu; salin komentar asal).
fn append_repair_instruction(body: &JsonValue, kind: &str) -> JsonValue {
    let mut repaired = body.clone();
    let instruction = repair_instruction(kind);
    let msg = repaired
        .get_mut("conversationState")
        .and_then(|cs| cs.get_mut("currentMessage"))
        .and_then(|cm| cm.get_mut("userInputMessage"));
    if let Some(msg) = msg {
        let content = msg
            .get("content")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        let next = if content.is_empty() {
            instruction.to_string()
        } else {
            format!("{content}\n\n{instruction}")
        };
        if let Some(obj) = msg.as_object_mut() {
            obj.insert("content".to_string(), JsonValue::String(next));
        }
    }
    repaired
}

/// `normalizeStopReason(value)`.
fn normalize_stop_reason(value: Option<&JsonValue>) -> Option<String> {
    // JS `String(value || "")`: falsy (undefined/null/0/""/false) -> "";
    // truthy number/obj -> String(value) ("42", "[object Object]" for {}).
    // serde_json Object to_string gives JSON text, not "[object Object]" —
    // ponytail: object stopReasons never occur upstream (always string wire).
    let raw = value
        .and_then(|v| match v {
            JsonValue::Null | JsonValue::Bool(false) => None,
            JsonValue::Number(n) if n.as_f64() == Some(0.0) => None,
            JsonValue::String(s) => Some(s.clone()),
            other => Some(match other {
                JsonValue::Object(_) => "[object Object]".to_string(),
                JsonValue::Array(_) => other
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|e| match e {
                                JsonValue::Null => String::new(),
                                JsonValue::String(s) => s.clone(),
                                JsonValue::Bool(b) => b.to_string(),
                                JsonValue::Number(n) => n.to_string(),
                                _ => "[object Object]".to_string(),
                            })
                            .collect::<Vec<_>>()
                            .join(",")
                    })
                    .unwrap_or_default(),
                _ => other.to_string(),
            }),
        })
        .unwrap_or_default();
    // JS: String(value || "").trim() before camelCase insert + collapse.
    let raw = raw.trim().to_string();
    let mut spaced = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if i > 0 && chars[i - 1].is_ascii_lowercase() && c.is_ascii_uppercase() {
            spaced.push('_');
        }
        spaced.push(*c);
    }
    let lowered = spaced.to_lowercase();
    let mut reason = String::with_capacity(lowered.len());
    let mut last_us = false;
    for c in lowered.chars() {
        if c.is_whitespace() || c == '-' {
            if !last_us {
                reason.push('_');
                last_us = true;
            }
        } else {
            reason.push(c);
            last_us = false;
        }
    }
    // ponytail: underscore runs are NOT collapsed like JS /[\s-]+/g (mixed -> single
    // "_"); preserved as-is since normalized stop reasons never carry "_" + space mixes.
    match reason.as_str() {
        "endturn" | "end_turn" | "stop" | "stop_sequence" => Some("end_turn".to_string()),
        "tooluse" | "tool_use" | "tool_calls" => Some("tool_use".to_string()),
        "maxtokens" | "max_tokens" | "max_output_tokens" | "length" => {
            Some("max_tokens".to_string())
        }
        "" => None,
        _ => Some(reason),
    }
}

/// `stopDisposition(stopReason, hasToolCalls)`.
fn stop_disposition(stop_reason: Option<&str>, has_tool_calls: bool) -> &'static str {
    match stop_reason {
        Some("malformed_model_output") | Some("invalid_model_output") => {
            "retryable_protocol_failure"
        }
        Some("cancelled") | Some("pause_turn") | Some("model_context_window_exceeded") => {
            "terminal_incomplete"
        }
        Some(other) if other == "refusal" || is_refusal_like(other) => "terminal_refusal",
        Some("max_tokens") => {
            if has_tool_calls {
                "terminal_incomplete"
            } else {
                "length"
            }
        }
        Some(other) => {
            if other == "end_turn" || other == "tool_use" {
                // jatuh ke cabang bawah asal
                if has_tool_calls || other == "tool_use" {
                    "tool_use"
                } else {
                    "complete"
                }
            } else if is_refusal_like(other) {
                "terminal_refusal"
            } else {
                "unknown_failure"
            }
        }
        None => {
            if has_tool_calls {
                "tool_use"
            } else {
                "complete"
            }
        }
    }
}

/// `/(?:content.*filter|guardrail|safety|policy|blocked)/u` manual
/// (case-insensitive via lowercase; `.*` = substring apa pun di antaranya).
fn is_refusal_like(s: &str) -> bool {
    let lower = s.to_lowercase();
    lower.contains("guardrail")
        || lower.contains("safety")
        || lower.contains("policy")
        || lower.contains("blocked")
        || lower
            .find("content")
            .is_some_and(|i| lower[i + "content".len()..].contains("filter"))
}

fn stop_severity(stop_reason: Option<&str>) -> i32 {
    match stop_disposition(stop_reason, false) {
        "terminal_refusal" => 6,
        "terminal_incomplete" => 5,
        "unknown_failure" => 4,
        "retryable_protocol_failure" => 3,
        "length" => 2,
        _ => 1,
    }
}

/// `mergeStopReason(current, incoming)`.
fn merge_stop_reason(current: Option<String>, incoming: Option<String>) -> Option<String> {
    match (current, incoming) {
        (cur, None) => cur,
        (None, inc) => inc,
        (Some(cur), Some(inc)) => {
            if stop_severity(Some(&inc)) > stop_severity(Some(&cur)) {
                Some(inc)
            } else {
                Some(cur)
            }
        }
    }
}

/// `isEllipsisOnly(value)`.
fn is_ellipsis_only(value: &str) -> bool {
    let t = value.trim();
    t == "..." || t == "…"
}

// --- heuristik short-final (kiro.js baris 55-65, 192-200) ---
// ponytail: regex JS diterjemahkan manual per segmen (tanpa crate regex).

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// `\b` JS pada posisi `i` (sebelum char `chars[i]`, sesudah `chars[i-1]`).
fn word_boundary_prefix(chars: &[char], i: usize) -> bool {
    let before_word = i > 0 && is_word_char(chars[i - 1]);
    let at_word = i < chars.len() && is_word_char(chars[i]);
    before_word != at_word
}

/// Cocokkan literal `lit` pada `chars[i..]`; kembalikan posisi char
/// sesudahnya bila cocok. Semua pencocokan pola di file ini berbasis char
/// (indeks byte string hanya dipakai di perpotongan dengan `str::find`
/// yang hasilnya dikonversi eksplisit).
fn starts_at(chars: &[char], i: usize, lit: &str) -> Option<usize> {
    let lit_chars: Vec<char> = lit.chars().collect();
    if chars.get(i..i + lit_chars.len()) == Some(lit_chars.as_slice()) {
        Some(i + lit_chars.len())
    } else {
        None
    }
}

/// Posisi char pertama >= `from` tempat `lit` mulai (padan `str::find`
/// untuk pencarian berulang).
fn find_at(chars: &[char], from: usize, lit: &str) -> Option<usize> {
    let lit_chars: Vec<char> = lit.chars().collect();
    if lit_chars.is_empty() || chars.len() < lit_chars.len() {
        return None;
    }
    chars
        .windows(lit_chars.len())
        .enumerate()
        .skip(from)
        .find(|(_, w)| *w == lit_chars.as_slice())
        .map(|(i, _)| i)
}

/// `\s*` JS pada `chars` mulai `i` (Unicode whitespace).
fn skip_ws(chars: &[char], mut i: usize) -> usize {
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    i
}

/// `[\s,:-]*` pada `chars` mulai `i`.
fn skip_sep_ws(chars: &[char], mut i: usize) -> usize {
    while i < chars.len() && (chars[i].is_whitespace() || matches!(chars[i], ',' | ':')) {
        i += 1;
    }
    i
}

/// Alternasi kata kerja Inggris untuk cabang verb bersama.
fn en_verb_at(chars: &[char], i: usize) -> Option<usize> {
    for verb in [
        "verify",
        "check",
        "confirm",
        "validate",
        "investigate",
        "trace",
        "continue",
        "follow up",
        "test",
    ] {
        if let Some(end) = starts_at(chars, i, verb) {
            // \b sesudah verb (JS: `test\b`). Verbs tidak saling awalan,
            // jadi gagal boundary = verb ini bukan yang cocok; lanjut verb
            // berikut (tidak perlu, tapi aman bila list berubah).
            if end >= chars.len() || !is_word_char(chars[end]) {
                return Some(end);
            }
            continue;
        }
    }
    None
}

/// `ENGLISH_FUTURE_ACTION` / cabang Inggris `SHORT_FUTURE_ACTION`:
/// `^(?:(?:next|now|then)\b[\s,:-]*)?(?:i(?:'ll| will| am going to| need to)|let me)\s+(verb)\b`
fn english_future_action_at_start(text: &str) -> bool {
    let lower = text.to_lowercase();
    let chars: Vec<char> = lower.chars().collect();
    let mut i = 0usize;
    // prefix opsional (?:next|now|then)\b[\s,:-]*
    for word in ["next", "now", "then"] {
        if starts_at(&chars, 0, word).is_some() && word_boundary_prefix(&chars, word.chars().count()) {
            i = skip_sep_ws(&chars, word.chars().count());
            break;
        }
    }
    // subjek: i'll | i will | i am going to | i need to | let me
    let subject_end = if let Some(e) = starts_at(&chars, i, "i'll") {
        Some(e)
    } else if let Some(e) = starts_at(&chars, i, "i will") {
        Some(e)
    } else if let Some(e) = starts_at(&chars, i, "i am going to") {
        Some(e)
    } else if let Some(e) = starts_at(&chars, i, "i need to") {
        Some(e)
    } else if let Some(e) = starts_at(&chars, i, "let me") {
        Some(e)
    } else {
        None
    };
    let Some(subject_end) = subject_end else {
        return false;
    };
    // \s+ wajib (minimal satu whitespace).
    let j = skip_ws(&chars, subject_end);
    if j == subject_end {
        return false;
    }
    en_verb_at(&chars, j).is_some()
}

/// `ENGLISH_RESULT_CLAUSE`:
/// `(?:[:;\n]|[.!?]\s+\S|\b(?:status|checksum|response|deployment)\s+(?:is|are|was|were|matches?|equals?|returned)\b)`
fn english_result_clause(text: &str) -> bool {
    let lower = text.to_lowercase();
    let chars: Vec<char> = lower.chars().collect();
    if lower.contains(':') || lower.contains(';') || lower.contains('\n') {
        return true;
    }
    for i in 0..chars.len() {
        if matches!(chars[i], '.' | '!' | '?') {
            let j = skip_ws(&chars, i + 1);
            if j > i + 1 && j < chars.len() {
                return true;
            }
        }
    }
    for kw in ["status", "checksum", "response", "deployment"] {
        let kw_n = kw.chars().count();
        let mut start = 0usize;
        while let Some(pos) = find_at(&chars, start, kw) {
            if word_boundary_prefix(&chars, pos) {
                let j = skip_ws(&chars, pos + kw_n);
                if j > pos + kw_n {
                    for form in ["is", "are", "was", "were", "matches", "match", "equals", "equal", "returned"] {
                        if let Some(end) = starts_at(&chars, j, form) {
                            if end == chars.len() || !is_word_char(chars[end]) {
                                return true;
                            }
                        }
                    }
                }
            }
            start = pos + kw_n;
        }
    }
    false
}

/// Kata kerja Cina mandiri (kelompok 补|查|確認|驗證|繼續|檢查|測試 dst.).
fn zh_verb_at(chars: &[char], i: usize) -> Option<usize> {
    for verb in ["補齊", "補查", "補", "抓取", "查", "確認", "驗證", "繼續", "檢查", "測試"] {
        if let Some(end) = starts_at(chars, i, verb) {
            return Some(end);
        }
    }
    None
}

/// Cabang Cina `SHORT_FUTURE_ACTION` penuh (kiro.js:55), termasuk cabang
/// `我(?:會|要|將)(?:再|重新)?(?:補(?:齊|查)?|抓取|查(?:詢)?|確認|驗證|追(?:查|蹤)?|繼續|檢查|測試)`
/// yang TIDAK ada di `CHINESE_FUTURE_ACTION` (kiro.js:61, beda verb set).
fn chinese_short_future_action_at_start(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let verb_at = |i: usize| -> bool {
        starts_at(&chars, i, "追").is_some() || zh_verb_at(&chars, i).is_some()
    };
    // Cabang adverbial (verb-set CHINESE_FUTURE_ACTION): 現在|接著|接下來|下一步
    // [，,:：\s]*(?:我(?:只)?(?:會|要|將|再)?\s*)? then verb.
    for adv in ["現在", "接著", "接下來", "下一步"] {
        if let Some(mut p) = starts_at(&chars, 0, adv) {
            while p < chars.len()
                && (chars[p].is_whitespace() || matches!(chars[p], '，' | ',' | ':' | '：'))
            {
                p += 1;
            }
            if let Some(mut q) = starts_at(&chars, p, "我") {
                if let Some(r) = starts_at(&chars, q, "只") {
                    q = r;
                }
                for m in ["會", "要", "將", "再"] {
                    if let Some(r) = starts_at(&chars, q, m) {
                        q = r;
                        break;
                    }
                }
                q = skip_ws(&chars, q);
                if verb_at(q) {
                    return true;
                }
            }
            if verb_at(p) {
                return true;
            }
        }
    }
    // Cabang 我只再 (verb-set CHINESE_FUTURE_ACTION).
    if let Some(p) = starts_at(&chars, 0, "我只再") {
        if verb_at(p) {
            return true;
        }
    }
    // Cabang saya (verb-set SHORT_FUTURE_ACTION): 我(?:會|要|將)(?:再|重新)?
    // verb: 補(?:齊|查)?|抓取|查(?:詢)?|確認|驗證|追(?:查|蹤)?|繼續|檢查|測試.
    // zh_verb_at sudah mencakup 補齊|補查|補|抓取|查|確認|驗證 + 追 via verb_at;
    // 查詢 dimulai 查 sehingga zh_verb_at("查") cukup untuk awalan verb (JS
    // match tidak butuh mengkonsumsi詢 untuk boolean test).
    if let Some(p) = starts_at(&chars, 0, "我") {
        let mut modal: Option<usize> = None;
        for m in ["會", "要", "將"] {
            if let Some(r) = starts_at(&chars, p, m) {
                modal = Some(r);
                break;
            }
        }
        if let Some(mut q) = modal {
            if let Some(r) = starts_at(&chars, q, "重新") {
                q = r;
            } else if let Some(r) = starts_at(&chars, q, "再") {
                q = r;
            }
            if verb_at(q) {
                return true;
            }
        }
    }
    false
}

/// `CHINESE_FUTURE_ACTION` (kiro.js:61) — verb-set lebih sempit dari cabang
/// `SHORT_FUTURE_ACTION` (kiro.js:55).
fn chinese_future_action_at_start(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let verb_at = |i: usize| -> bool {
        starts_at(&chars, i, "追").is_some() || zh_verb_at(&chars, i).is_some()
    };
    for adv in ["現在", "接著", "接下來", "下一步"] {
        if let Some(mut p) = starts_at(&chars, 0, adv) {
            while p < chars.len()
                && (chars[p].is_whitespace() || matches!(chars[p], '，' | ',' | ':' | '：'))
            {
                p += 1;
            }
            if let Some(mut q) = starts_at(&chars, p, "我") {
                if let Some(r) = starts_at(&chars, q, "只") {
                    q = r;
                }
                for m in ["會", "要", "將", "再"] {
                    if let Some(r) = starts_at(&chars, q, m) {
                        q = r;
                        break;
                    }
                }
                q = skip_ws(&chars, q);
                if verb_at(q) {
                    return true;
                }
            }
            if verb_at(p) {
                return true;
            }
        }
    }
    if let Some(p) = starts_at(&chars, 0, "我只再") {
        if verb_at(p) {
            return true;
        }
    }
    if let Some(p) = starts_at(&chars, 0, "我") {
        let mut modal: Option<usize> = None;
        for m in ["會", "要", "將"] {
            if let Some(r) = starts_at(&chars, p, m) {
                modal = Some(r);
                break;
            }
        }
        if let Some(mut q) = modal {
            if let Some(r) = starts_at(&chars, q, "重新") {
                q = r;
            } else if let Some(r) = starts_at(&chars, q, "再") {
                q = r;
            }
            if verb_at(q) {
                return true;
            }
        }
    }
    false
}

/// `SHORT_FUTURE_ACTION` penuh (kiro.js:55).
fn short_future_action_at_start(text: &str) -> bool {
    chinese_short_future_action_at_start(text) || english_future_action_at_start(text)
}

/// `CHINESE_RESULT_CLAUSE`:
/// `(?:[。！？]\s*\S|(?:版本|狀態|回應|結果|部署|校驗碼)(?:是|為|等於|顯示))`
fn chinese_result_clause(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    for i in 0..chars.len() {
        if matches!(chars[i], '。' | '！' | '？') {
            // \s*\S : whitespace opsional lalu non-whitespace.
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() {
                return true;
            }
        }
    }
    let schars: Vec<char> = text.chars().collect();
    for kw in ["版本", "狀態", "回應", "結果", "部署", "校驗碼"] {
        let mut from = 0usize;
        while let Some(pos) = find_at(&schars, from, kw) {
            let end = pos + kw.chars().count();
            for form in ["是", "為", "等於", "顯示"] {
                if starts_at(&schars, end, form).is_some() {
                    return true;
                }
            }
            from = end;
        }
    }
    false
}

/// `OBSERVED_TRAILING_FUTURE_ACTION`:
/// `/^目前證據顯示[\s\S]{1,700}[。.!?；;]\s*最後補查\s+504\s+access\s+log[，,]\s*確認\s+host[／/]路徑與是否為集中流量[。.!]?$/iu`
fn observed_trailing_future_action(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("目前證據顯示") else {
        return false;
    };
    // [\s\S]{1,700} lalu tanda baca terminator.
    let chars: Vec<char> = rest.chars().collect();
    let total = chars.len();
    for split in 1..=700.min(total) {
        if split >= total || !matches!(chars[split], '。' | '.' | '!' | '?' | '；' | ';') {
            continue;
        }
        let mut i = split + 1;
        while i < total && chars[i].is_whitespace() {
            i += 1;
        }
        let tail_start: String = chars[i..].iter().collect();
        if let Some(after) = tail_start.strip_prefix("最後補查") {
            let mut j = after.trim_start();
            if let Some(after) = j.strip_prefix("504") {
                j = after.trim_start();
                if let Some(after) = j.strip_prefix("access") {
                    j = after.trim_start();
                    if let Some(after) = j.strip_prefix("log") {
                        let mut k = after;
                        if let Some(a2) = k.strip_prefix('，').or_else(|| k.strip_prefix(',')) {
                            k = a2.trim_start();
                            if let Some(after) = k.strip_prefix("確認") {
                                k = after.trim_start();
                                if let Some(after) = k.strip_prefix("host") {
                                    k = after;
                                    if let Some(after) = k.strip_prefix('／').or_else(|| k.strip_prefix('/')) {
                                        k = after;
                                        if let Some(after) = k.strip_prefix("路徑與是否為集中流量") {
                                            let mut m = after;
                                            if let Some(c) = m.chars().next() {
                                                if matches!(c, '。' | '.' | '!') {
                                                    m = &m[c.len_utf8()..];
                                                }
                                            }
                                            if m.is_empty() {
                                                return true;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    false
}

/// `USER_WAIT` (kiro.js:63). Pola JS `\b(?:after|when|once)\s+you\b` dst.:
/// JS `\b` = transisi word char ASCII; `\s+` di antaranya.
fn user_wait(text: &str) -> bool {
    let lower = text.to_lowercase();
    let chars: Vec<char> = lower.chars().collect();
    // literal Cina (contains cukup; pola asal tanpa \b untuk ini)
    for lit in ["請你", "請先", "你先", "你需要", "你可以", "你提供", "你確認", "你批准", "你允許", "等待你", "等待使用者", "等你", "核准", "同意", "授權"] {
        if text.contains(lit) {
            return true;
        }
    }
    // \b(?:after|when|once)\s+you\b
    for w in ["after", "when", "once"] {
        let w_n = w.chars().count();
        let mut from = 0usize;
        while let Some(pos) = find_at(&chars, from, w) {
            if word_boundary_prefix(&chars, pos) {
                let j = skip_ws(&chars, pos + w_n);
                if j > pos + w_n {
                    if let Some(end) = starts_at(&chars, j, "you") {
                        if end >= chars.len() || !is_word_char(chars[end]) {
                            return true;
                        }
                    }
                }
            }
            from = pos + w_n;
        }
    }
    // \byour\s+(?:approval|confirmation|permission|input)\b
    {
        let mut from = 0usize;
        while let Some(pos) = find_at(&chars, from, "your") {
            if word_boundary_prefix(&chars, pos) {
                let j = skip_ws(&chars, pos + 4);
                if j > pos + 4 {
                    for noun in ["approval", "confirmation", "permission", "input"] {
                        if let Some(end) = starts_at(&chars, j, noun) {
                            if end >= chars.len() || !is_word_char(chars[end]) {
                                return true;
                            }
                        }
                    }
                }
            }
            from = pos + 4;
        }
    }
    // \bwaiting?\s+for\s+you\b — 'wait'/'waiting' + ws+ + 'for' + ws+ + 'you' + \b
    for w in ["waiting", "wait"] {
        let w_n = w.chars().count();
        let mut from = 0usize;
        while let Some(pos) = find_at(&chars, from, w) {
            if word_boundary_prefix(&chars, pos) {
                let j = skip_ws(&chars, pos + w_n);
                if j > pos + w_n {
                    if let Some(f_end) = starts_at(&chars, j, "for") {
                        let k = skip_ws(&chars, f_end);
                        if k > f_end {
                            if let Some(end) = starts_at(&chars, k, "you") {
                                if end >= chars.len() || !is_word_char(chars[end]) {
                                    return true;
                                }
                            }
                        }
                    }
                }
            }
            from = pos + w_n;
        }
    }
    // \bplease\s+(?:approve|confirm|provide|send)\b
    {
        let mut from = 0usize;
        while let Some(pos) = find_at(&chars, from, "please") {
            if word_boundary_prefix(&chars, pos) {
                let j = skip_ws(&chars, pos + "please".len());
                if j > pos + "please".len() {
                    for verb in ["approve", "confirm", "provide", "send"] {
                        if let Some(end) = starts_at(&chars, j, verb) {
                            if end >= chars.len() || !is_word_char(chars[end]) {
                                return true;
                            }
                        }
                    }
                }
            }
            from = pos + "please".len();
        }
    }
    false
}

/// `COMPLETED_FINAL` (kiro.js:64). JS: literal Cina via alternasi
/// `已(?:經)?完成|完成(?:了|驗證|確認)|...` — padanan contains list di bawah
/// mencakup semua formasinya (termasuk 已經完成/已完成/完成驗證/完成確認/完成了).
fn completed_final(text: &str) -> bool {
    let lower = text.to_lowercase();
    for lit in ["已經完成", "已完成", "完成驗證", "完成確認", "完成了", "修復完成", "確認無誤", "驗證完成", "驗證通過", "測試通過", "測試均通過", "結論", "總結"] {
        if text.contains(lit) {
            return true;
        }
    }
    let chars: Vec<char> = lower.chars().collect();
    for w in ["done", "completed", "fixed", "verified", "confirmed", "passed", "in conclusion", "summary", "is complete", "are complete"] {
        if lower_contains_word_at(&chars, w) {
            return true;
        }
    }
    false
}

/// `RESULT_EVIDENCE` (kiro.js:65): `\b(?:found|shows?|showed|because|therefore|succeeded|failed|healthy|green|no errors?)\b`.
fn result_evidence(text: &str) -> bool {
    let lower = text.to_lowercase();
    for lit in ["顯示", "發現", "因此", "成功", "失敗", "正常", "無錯誤", "沒有錯誤"] {
        if text.contains(lit) {
            return true;
        }
    }
    let chars: Vec<char> = lower.chars().collect();
    for w in ["found", "shows", "show", "showed", "because", "therefore", "succeeded", "failed", "healthy", "green", "no errors", "no error"] {
        if lower_contains_word_at(&chars, w) {
            return true;
        }
    }
    false
}

/// `\b{word}\b` (i flag sudah diterapkan pemanggil via lowercase) di `chars`.
fn lower_contains_word_at(chars: &[char], word: &str) -> bool {
    let w_n = word.chars().count();
    let mut from = 0usize;
    while let Some(pos) = find_at(chars, from, word) {
        let end = pos + w_n;
        let pre = !word_boundary_at(chars, pos);
        let post = end >= chars.len() || !is_word_char(chars[end]);
        if pre && post {
            return true;
        }
        from = end;
    }
    false
}

/// `\b` prefix saja (transisi ke word char), padan `word_boundary_prefix`
/// untuk posisi awal kata.
fn word_boundary_at(chars: &[char], i: usize) -> bool {
    let before_word = i > 0 && is_word_char(chars[i - 1]);
    let at_word = i < chars.len() && is_word_char(chars[i]);
    before_word != at_word
}

/// `isShortFutureAction(value)` — port 1:1 (urutan cek sama).
fn is_short_future_action(value: &str) -> bool {
    let text_owned = value.trim().replace('’', "'");
    let text = text_owned.as_str();
    if observed_trailing_future_action(text) {
        return true;
    }
    if english_future_action_at_start(text) && english_result_clause(text) {
        return false;
    }
    if chinese_future_action_at_start(text) && chinese_result_clause(text) {
        return false;
    }
    let char_len = text.chars().count();
    char_len > 0
        && char_len <= KIRO_SHORT_FINAL_MAX_CHARS
        && short_future_action_at_start(text)
        && !user_wait(text)
        && !completed_final(text)
        && !result_evidence(text)
}

// --- encode/inspect SSE (kiro.js 202-227) ---

fn encode_sse_error_bytes(code: &str, message: &str, details: Option<&JsonValue>) -> Vec<u8> {
    let mut err = Map::new();
    err.insert("message".to_string(), JsonValue::String(message.to_string()));
    err.insert("type".to_string(), JsonValue::String("upstream_error".to_string()));
    err.insert("code".to_string(), JsonValue::String(code.to_string()));
    if let Some(d) = details {
        err.insert("details".to_string(), d.clone());
    }
    let mut root = Map::new();
    root.insert("error".to_string(), JsonValue::Object(err));
    let line = format!("data: {}\n\n", serde_json::to_string(&JsonValue::Object(root)).unwrap_or_default());
    let mut out = line.into_bytes();
    out.extend_from_slice(SSE_DONE.as_bytes());
    out
}

/// Keadaan inspeksi SSE untuk integrity gate (`inspectSSEChunk` asal).
#[derive(Default)]
struct InspectState {
    content: String,
    reasoning: String,
    has_tool_calls: bool,
    error: Option<JsonValue>,
}

fn inspect_sse_chunk(chunk: &[u8], state: &mut InspectState) {
    let text = String::from_utf8_lossy(chunk);
    for line in text.split('\n') {
        if !line.starts_with("data: ") {
            continue;
        }
        let data = line[6..].trim();
        if data.is_empty() || data == "[DONE]" {
            continue;
        }
        let Ok(event) = serde_json::from_str::<JsonValue>(data) else {
            continue;
        };
        if let Some(err) = event.get("error").filter(|e| !e.is_null()) {
            state.error = Some(err.clone());
        }
        if let Some(choices) = event.get("choices").and_then(JsonValue::as_array) {
            for choice in choices {
                let delta = choice.get("delta").cloned().unwrap_or(JsonValue::Null);
                if let Some(c) = delta.get("content").and_then(JsonValue::as_str) {
                    state.content.push_str(c);
                }
                if let Some(r) = delta.get("reasoning_content").and_then(JsonValue::as_str) {
                    state.reasoning.push_str(r);
                }
                if delta
                    .get("tool_calls")
                    .and_then(JsonValue::as_array)
                    .is_some_and(|a| !a.is_empty())
                {
                    state.has_tool_calls = true;
                }
            }
        }
    }
}

// --- wrapper state stream (transformEventStreamToSSE, kiro.js 749-1310) ---

/// Keadaan `transformEventStreamToSSE` asal. Stream keluaran di-buffer di
/// `pending` lalu di-yield per panggilan `next()` (sama pola bedrock).
struct KiroSseState<S> {
    upstream: std::pin::Pin<Box<S>>,
    buffer: Vec<u8>,
    chunk_index: usize,
    tool_counter: usize,
    tools: Vec<BufferedTool>,
    buffered_tool_bytes: usize,
    has_text: bool,
    has_reasoning: bool,
    has_code: bool,
    has_tool_calls: bool,
    saw_tool_use: bool,
    explicit_stop: bool,
    stop_reason: Option<String>,
    terminal_provenance: Option<String>,
    transport_state: String,
    total_content_length: usize,
    context_usage_percentage: f64,
    has_context_usage: bool,
    has_metering: bool,
    usage: Option<JsonValue>,
    in_thinking: bool,
    tool_validation_error: Option<String>,
    dropped_tools: usize,
    validated_frames: usize,
    finished: bool,
    pending: Vec<u8>,
    pending_pos: usize,
    failed: bool,
    response_id: String,
    created: i64,
    model: String,
    context_window: i64,
    event_counts: HashMap<String, usize>,
    max_tool_bytes: usize,
    max_raw_bytes: usize,
    diagnostics_slot: Arc<std::sync::Mutex<Option<JsonValue>>>,
    /// Token abort klien (`req.abort`); `None` = tidak pernah abort.
    /// Dicek per iterasi `poll_next`; tidak mendaftarkan waker (lihat
    /// ponytail header modul).
    abort: Option<tokio_util::sync::CancellationToken>,
    terminal_reported: bool,
}

#[derive(Clone)]
struct BufferedTool {
    id: String,
    name: String,
    input_kind: Option<ToolInputKind>,
    input_chunks: Vec<String>,
    input_object: Option<JsonValue>,
    input_bytes: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum ToolInputKind {
    Str,
    Obj,
}

/// Error internal proses event: `BufferExceeded` fatal (provenance
/// `integrity_buffer_exceeded`), `Message` ditolak per-fragment (asal:
/// `toolValidationError` dipertahankan, tool lain tetap utuh).
enum ProcessError {
    BufferExceeded(String),
    Message(String),
}

/// Hasil `run_integrity_recovery` per attempt (discriminated union asal).
enum IntegrityAttempt {
    Complete { bytes: Vec<u8> },
    TerminalStop { message: Option<String>, diagnostics: IntegrityDiagnostics },
    /// Buffer-exceeded readIntegrityAttempt mengembalikan diagnostics parsial
    /// JS `{ terminal_provenance }` saja (bukan safeDiagnostics).
    TerminalStopPartial { message: Option<String> },
    UpstreamError { message: Option<String>, diagnostics: IntegrityDiagnostics },
    InvalidTool { message: Option<String>, diagnostics: IntegrityDiagnostics },
    Ellipsis { diagnostics: IntegrityDiagnostics },
    ShortFinal { diagnostics: IntegrityDiagnostics },
    MissingTerminal { message: Option<String>, diagnostics: IntegrityDiagnostics },
    RetryableStop { message: Option<String>, diagnostics: IntegrityDiagnostics },
}

impl IntegrityAttempt {
    fn kind(&self) -> &'static str {
        match self {
            IntegrityAttempt::Complete { .. } => "complete",
            IntegrityAttempt::TerminalStop { .. } | IntegrityAttempt::TerminalStopPartial { .. } => "terminal_stop",
            IntegrityAttempt::UpstreamError { .. } => "upstream_error",
            IntegrityAttempt::InvalidTool { .. } => "invalid_tool",
            IntegrityAttempt::Ellipsis { .. } => "ellipsis",
            IntegrityAttempt::ShortFinal { .. } => "short_final",
            IntegrityAttempt::MissingTerminal { .. } => "missing_terminal",
            IntegrityAttempt::RetryableStop { .. } => "retryable_stop",
        }
    }
    fn message(&self) -> Option<String> {
        match self {
            IntegrityAttempt::TerminalStop { message, .. }
            | IntegrityAttempt::TerminalStopPartial { message, .. }
            | IntegrityAttempt::UpstreamError { message, .. }
            | IntegrityAttempt::InvalidTool { message, .. }
            | IntegrityAttempt::MissingTerminal { message, .. }
            | IntegrityAttempt::RetryableStop { message, .. } => message.clone(),
            _ => None,
        }
    }
    fn diagnostics_json(&self) -> Option<JsonValue> {
        // JS `.filter(Boolean)` atas diagnostics attempts: ellipsis/short_final
        // selalu punya diagnostics. Complete tidak pernah masuk attempts
        // (attempts hanya dibangun dari kegagalan), jadi None.
        match self {
            IntegrityAttempt::Complete { .. } => None,
            IntegrityAttempt::TerminalStopPartial { .. } => Some(
                json!({ "terminal_provenance": "integrity_buffer_exceeded" }),
            ),
            IntegrityAttempt::TerminalStop { diagnostics, .. }
            | IntegrityAttempt::UpstreamError { diagnostics, .. }
            | IntegrityAttempt::InvalidTool { diagnostics, .. }
            | IntegrityAttempt::Ellipsis { diagnostics, .. }
            | IntegrityAttempt::ShortFinal { diagnostics, .. }
            | IntegrityAttempt::MissingTerminal { diagnostics, .. }
            | IntegrityAttempt::RetryableStop { diagnostics, .. } => {
                Some(diagnostics.to_json())
            }
        }
    }
}

/// Diagnostics aman untuk error SSE (field `safeDiagnostics` asal).
#[derive(Clone, Debug)]
struct IntegrityDiagnostics {
    attempt: String,
    terminal_provenance: String,
    transport_state: String,
    stop_reason: Option<String>,
    stop_disposition: String,
    response_state: String,
    event_counts: HashMap<String, usize>,
    incomplete_frame_bytes: usize,
}

impl IntegrityDiagnostics {
    fn to_json(&self) -> JsonValue {
        let mut counts = Map::new();
        let mut keys: Vec<&String> = self.event_counts.keys().collect();
        keys.sort();
        // Urutan insert asal adalah urutan kemunculan event; Map serde_json
        // mempertahankan urutan bila preserve_order aktif. Di sini urutan
        // tidak kritis (details untuk diagnosis), kunci JSON sama.
        for k in keys {
            counts.insert(k.clone(), JsonValue::from(self.event_counts[k] as u64));
        }
        json!({
            "attempt": self.attempt,
            "terminal_provenance": self.terminal_provenance,
            "transport_state": self.transport_state,
            "stop_reason": self.stop_reason,
            "stop_disposition": self.stop_disposition,
            "response_state": self.response_state,
            "event_counts": JsonValue::Object(counts),
            "incomplete_frame_bytes": self.incomplete_frame_bytes,
        })
    }
}

/// Opsi internal gate (`options` di `readIntegrityAttempt` asal bila
/// dibaca dari `attachIntegrityGate`).
#[derive(Clone)]
struct IntegrityOptionsShared {
    max_bytes: usize,
    ttft_timeout_ms: u64,
    stall_timeout_ms: u64,
    retry_on_stall: bool,
}

// --- helpers kecil ---

fn now_ms_i128() -> i128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i128)
        .unwrap_or(0)
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn psd_str<'a>(credentials: &'a JsonValue, key: &str) -> Option<&'a str> {
    credentials
        .get("providerSpecificData")
        .and_then(|d| d.get(key))
        .and_then(JsonValue::as_str)
}

/// `registry_value_to_json` (duplikat pola bedrock/azure agar modul ini
/// berdiri sendiri; koordinator boleh menyatukan).
fn registry_value_to_json(value: &crate::registry::Value) -> JsonValue {
    use crate::registry::Value as V;
    match value {
        V::Null => JsonValue::Null,
        V::Bool(b) => JsonValue::Bool(*b),
        V::Int(n) => JsonValue::Number((*n).into()),
        V::Float(f) => serde_json::Number::from_f64(*f)
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Null),
        V::Str(s) => JsonValue::String((*s).to_string()),
        V::Arr(items) => JsonValue::Array(items.iter().map(registry_value_to_json).collect()),
        V::Obj(pairs) => {
            let mut map = Map::new();
            for (k, v) in *pairs {
                map.insert((*k).to_string(), registry_value_to_json(v));
            }
            JsonValue::Object(map)
        }
    }
}

fn provider_transport_json(provider: &str) -> Option<JsonValue> {
    let def = crate::registry::by_id(provider)?;
    def.transport().map(registry_value_to_json)
}

/// `headers` dari panggilan CreateResponse (vec `(&'static str, String)`)
/// menjadi [`Headers`] terurut.
fn headers_from_pairs(pairs: &[(&'static str, String)]) -> Headers {
    let mut h = Headers::new();
    for (k, v) in pairs {
        h.set(k, v);
    }
    h
}

/// Response SSE statis dari byte buffer (pola `commandcode.rs`).
fn sse_response_from_bytes(
    status: reqwest::StatusCode,
    body: Vec<u8>,
) -> Result<reqwest::Response, String> {
    let mut builder = axum::http::Response::builder().status(status.as_u16());
    for (name, value) in SSE_HEADERS {
        builder = builder.header(*name, *value);
    }
    let http_response = builder
        .body(axum::body::Bytes::from(body))
        .map_err(|e| format!("build SSE response: {e}"))?;
    Ok(reqwest::Response::from(http_response))
}

/// Response SSE streaming dari stream `bytes` (pola `bedrock.rs`).
fn sse_response_from_stream<S>(
    status: reqwest::StatusCode,
    stream: S,
) -> Result<reqwest::Response, String>
where
    S: Stream<Item = Result<axum::body::Bytes, String>> + Send + 'static,
{
    let mut builder = axum::http::Response::builder().status(status.as_u16());
    for (name, value) in SSE_HEADERS {
        builder = builder.header(*name, *value);
    }
    let http_response = builder
        .body(reqwest::Body::wrap_stream(stream))
        .map_err(|e| format!("build SSE response: {e}"))?;
    Ok(reqwest::Response::from(http_response))
}

/// `true` bila token abort klien sudah ter-cancel; `None` = tidak pernah
/// abort (perilaku lama persis).
fn is_aborted(abort: &Option<tokio_util::sync::CancellationToken>) -> bool {
    abort.as_ref().is_some_and(|t| t.is_cancelled())
}

/// Jeda retry yang bisa diinterupsi token abort — salinan identik
/// `sleep_or_abort` base.rs:222 (privat di sana, tidak terlihat dari modul
/// ini). `abort: None` = sleep polos. Error abort konstan values-free:
/// "Request aborted" (tanpa URL/token/kredensial).
async fn sleep_or_abort(
    wait_ms: u64,
    abort: &Option<tokio_util::sync::CancellationToken>,
) -> Result<(), String> {
    if wait_ms == 0 {
        return Ok(());
    }
    match abort {
        Some(token) => tokio::select! {
            biased;
            _ = token.cancelled() => Err("Request aborted".to_string()),
            _ = tokio::time::sleep(Duration::from_millis(wait_ms)) => Ok(()),
        },
        None => {
            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            Ok(())
        }
    }
}

/// Baca body response error TERBATAS (padan `readResponsePrefix` asal:
/// maks `max_bytes`, timeout per-read stall; cancel = drop future read).
async fn read_response_prefix_bounded(
    response: reqwest::Response,
    max_bytes: usize,
    timeout_ms: u64,
) -> String {
    let mut stream = response.bytes_stream();
    let mut chunks: Vec<Vec<u8>> = Vec::new();
    let mut total = 0usize;
    loop {
        if total >= max_bytes {
            break;
        }
        let step = tokio::time::timeout(Duration::from_millis(timeout_ms), stream.next()).await;
        match step {
            Ok(Some(Ok(bytes))) => {
                let remaining = max_bytes - total;
                let take = bytes.len().min(remaining);
                chunks.push(bytes[..take].to_vec());
                total += take;
                if bytes.len() > remaining {
                    break;
                }
            }
            Ok(Some(Err(_))) => break,
            Ok(None) => break,
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&concat_chunks(&chunks)).to_string()
}

/// Rebuild response error hasil peeking 429 (status dipertahankan;
/// `statusText` JS tidak punya padanan di reqwest — ponytail).
fn rebuild_error_response(status: reqwest::StatusCode, body: String) -> reqwest::Response {
    let builder = axum::http::Response::builder()
        .status(status.as_u16())
        .header("Content-Type", "application/json");
    let http_response = builder.body(body).expect("valid response builder");
    reqwest::Response::from(http_response)
}

// --- mesin state stream ---

impl<S> KiroSseState<S>
where
    S: Stream<Item = Result<axum::body::Bytes, reqwest::Error>> + Send + Unpin + 'static,
{
    fn new(
        upstream: S,
        model: &str,
        max_tool_bytes: Option<usize>,
        max_raw_bytes: Option<usize>,
        diagnostics_slot: Arc<std::sync::Mutex<Option<JsonValue>>>,
    ) -> Self {
        let capability_model = resolve_kiro_model(model).upstream;
        let ctx = get_capabilities_for_model(Some("kiro"), &capability_model).context_window;
        let now = now_ms_i128();
        KiroSseState {
            upstream: Box::pin(upstream),
            buffer: Vec::new(),
            chunk_index: 0,
            tool_counter: 0,
            tools: Vec::new(),
            buffered_tool_bytes: 0,
            has_text: false,
            has_reasoning: false,
            has_code: false,
            has_tool_calls: false,
            saw_tool_use: false,
            explicit_stop: false,
            stop_reason: None,
            terminal_provenance: None,
            transport_state: "consuming_response".to_string(),
            total_content_length: 0,
            context_usage_percentage: 0.0,
            has_context_usage: false,
            has_metering: false,
            usage: None,
            in_thinking: false,
            tool_validation_error: None,
            dropped_tools: 0,
            validated_frames: 0,
            finished: false,
            pending: Vec::new(),
            pending_pos: 0,
            failed: false,
            response_id: format!("chatcmpl-{now}"),
            created: now_secs(),
            model: model.to_string(),
            context_window: if ctx != 0 { ctx } else { 200_000 },
            event_counts: HashMap::new(),
            max_tool_bytes: max_tool_bytes.unwrap_or(KIRO_REPAIR_BUFFER_MAX_BYTES / 2),
            max_raw_bytes: max_raw_bytes.unwrap_or(EVENTSTREAM_MAX_MESSAGE_BYTES),
            diagnostics_slot,
            abort: None,
            terminal_reported: false,
        }
    }

    /// `diagnostics(overrides)` asal.
    fn diagnostics_map(&self, overrides: &[(String, JsonValue)]) -> JsonValue {
        let mut map = Map::new();
        map.insert(
            "terminal_provenance".to_string(),
            JsonValue::String(
                self.terminal_provenance
                    .clone()
                    .unwrap_or_else(|| "clean_eventstream_eof".to_string()),
            ),
        );
        map.insert(
            "transport_state".to_string(),
            JsonValue::String(self.transport_state.clone()),
        );
        map.insert(
            "stop_reason".to_string(),
            self.stop_reason
                .clone()
                .map(JsonValue::String)
                .unwrap_or(JsonValue::Null),
        );
        map.insert(
            "stop_disposition".to_string(),
            JsonValue::String(
                stop_disposition(self.stop_reason.as_deref(), self.has_tool_calls).to_string(),
            ),
        );
        map.insert(
            "response_state".to_string(),
            JsonValue::String(
                if self.has_tool_calls {
                    "valid_tool"
                } else if self.has_text || self.has_reasoning || self.has_code {
                    "text_reasoning"
                } else if self.explicit_stop {
                    "explicit_stop"
                } else {
                    "no_semantic_output"
                }
                .to_string(),
            ),
        );
        let mut counts = Map::new();
        for (k, v) in &self.event_counts {
            counts.insert(k.clone(), JsonValue::from(*v as u64));
        }
        map.insert("event_counts".to_string(), JsonValue::Object(counts));
        map.insert(
            "incomplete_frame_bytes".to_string(),
            JsonValue::from(self.buffer.len() as u64),
        );
        for (k, v) in overrides {
            map.insert(k.clone(), v.clone());
        }
        JsonValue::Object(map)
    }

    fn report_terminal(&mut self, detail: JsonValue) {
        if !self.terminal_reported {
            self.terminal_reported = true;
            if let Ok(mut slot) = self.diagnostics_slot.lock() {
                *slot = Some(detail);
            }
        }
    }

    /// `sseChunk(delta, finishReason, usage)` asal.
    fn sse_chunk_bytes(
        &self,
        delta: JsonValue,
        finish_reason: Option<&str>,
        usage: Option<&JsonValue>,
    ) -> Vec<u8> {
        let mut obj = Map::new();
        obj.insert("id".to_string(), JsonValue::String(self.response_id.clone()));
        obj.insert(
            "object".to_string(),
            JsonValue::String("chat.completion.chunk".to_string()),
        );
        obj.insert("created".to_string(), JsonValue::from(self.created));
        obj.insert("model".to_string(), JsonValue::String(self.model.clone()));
        let mut choice = Map::new();
        choice.insert("index".to_string(), JsonValue::from(0u64));
        choice.insert("delta".to_string(), delta);
        choice.insert(
            "finish_reason".to_string(),
            finish_reason
                .map(|f| JsonValue::String(f.to_string()))
                .unwrap_or(JsonValue::Null),
        );
        obj.insert("choices".to_string(), JsonValue::Array(vec![JsonValue::Object(choice)]));
        if let Some(u) = usage {
            obj.insert("usage".to_string(), u.clone());
        }
        format!(
            "data: {}\n\n",
            serde_json::to_string(&JsonValue::Object(obj)).unwrap_or_default()
        )
        .into_bytes()
    }

    /// `emitDelta(controller, delta)` asal.
    fn emit_delta(&mut self, delta: JsonValue) {
        let delta = if self.chunk_index == 0 {
            let mut with_role = Map::new();
            with_role.insert("role".to_string(), JsonValue::String("assistant".to_string()));
            if let JsonValue::Object(obj) = delta {
                for (k, v) in obj {
                    with_role.insert(k, v);
                }
            }
            JsonValue::Object(with_role)
        } else {
            delta
        };
        self.chunk_index += 1;
        let bytes = self.sse_chunk_bytes(delta, None, None);
        self.pending.extend_from_slice(&bytes);
    }

    /// `fail(controller, provenance, code, message, extra)` asal.
    fn fail(
        &mut self,
        provenance: &str,
        code: &str,
        message: &str,
        extra: &[(String, JsonValue)],
    ) {
        self.finished = true;
        self.failed = true;
        self.terminal_provenance = Some(provenance.to_string());
        let transport = extra
            .iter()
            .find(|(k, _)| k == "transport_state")
            .and_then(|(_, v)| v.as_str())
            .unwrap_or("corrupt_frame")
            .to_string();
        self.transport_state = transport;
        let mut overrides: Vec<(String, JsonValue)> = Vec::new();
        let disposition = extra
            .iter()
            .find(|(k, _)| k == "stop_disposition")
            .and_then(|(_, v)| v.as_str())
            .unwrap_or("terminal_incomplete")
            .to_string();
        overrides.push((
            "stop_disposition".to_string(),
            JsonValue::String(disposition),
        ));
        for (k, v) in extra {
            if k != "stop_disposition" {
                overrides.push((k.clone(), v.clone()));
            }
        }
        let detail = self.diagnostics_map(&overrides);
        self.report_terminal(detail.clone());
        let bytes = encode_sse_error_bytes(code, message, Some(&detail));
        self.pending.extend_from_slice(&bytes);
    }

    fn assert_tool_buffer_bound(&self) -> Result<(), ProcessError> {
        if self.buffered_tool_bytes <= self.max_tool_bytes {
            Ok(())
        } else {
            Err(ProcessError::BufferExceeded(
                "Kiro buffered tool input exceeded the integrity memory bound".to_string(),
            ))
        }
    }

    /// `parsedToolInput(tool)` asal.
    fn parsed_tool_input(tool: &BufferedTool) -> Result<JsonValue, String> {
        match tool.input_kind {
            None => Err("Kiro tool call is missing input".to_string()),
            Some(ToolInputKind::Obj) => Ok(tool.input_object.clone().unwrap_or(JsonValue::Null)),
            Some(ToolInputKind::Str) => {
                let joined = tool.input_chunks.join("");
                match serde_json::from_str::<JsonValue>(&joined) {
                    Ok(input) if input.is_object() => Ok(input),
                    _ => Err(format!(
                        "Kiro tool input must be valid object JSON ({})",
                        serde_json::from_str::<JsonValue>(&joined)
                            .err()
                            .map(|e| e.to_string())
                            .unwrap_or_else(|| "not an object".to_string())
                    )),
                }
            }
        }
    }

    fn append_tool_input(&mut self, tool_idx: usize, input: &JsonValue) -> Result<(), ProcessError> {
        // JS `appendToolInput` hanya `input === undefined` yang no-op; null /
        // number / array masuk cabang else dan throw "must be a JSON object".
        // Di sini input absent diubah pemanggil ke Null sentinel — dibedakan
        // lewat `tool_input_absent` (flag pemanggil); Null eksplisit payload
        // tetap throw (paritas JS).
        match input {
            JsonValue::String(s) => {
                if let Some(kind) = self.tools[tool_idx].input_kind {
                    if kind != ToolInputKind::Str {
                        return Err(ProcessError::Message(
                            "Kiro tool input changed fragment type".to_string(),
                        ));
                    }
                }
                self.tools[tool_idx].input_kind = Some(ToolInputKind::Str);
                if self.tools[tool_idx].input_chunks.is_empty() {
                    // inputChunks ||= [] asal
                }
                let n = utf8_len(s);
                self.tools[tool_idx].input_chunks.push(s.clone());
                self.buffered_tool_bytes += n;
            }
            JsonValue::Object(_) => {
                if let Some(kind) = self.tools[tool_idx].input_kind {
                    if kind != ToolInputKind::Obj {
                        return Err(ProcessError::Message(
                            "Kiro tool input changed fragment type".to_string(),
                        ));
                    }
                }
                self.tools[tool_idx].input_kind = Some(ToolInputKind::Obj);
                self.buffered_tool_bytes -= self.tools[tool_idx].input_bytes;
                let serialized = serde_json::to_string(input).unwrap_or_default();
                self.tools[tool_idx].input_bytes = utf8_len(&serialized);
                self.tools[tool_idx].input_object = Some(input.clone());
                self.buffered_tool_bytes += utf8_len(&serialized);
            }
            _ => {
                return Err(ProcessError::Message(
                    "Kiro tool input must be a JSON object".to_string(),
                ));
            }
        }
        self.assert_tool_buffer_bound()
    }

    /// `emitTools(controller)` asal.
    fn emit_tools(&mut self) -> Result<(), String> {
        let tools = std::mem::take(&mut self.tools);
        for tool in &tools {
            let input = match Self::parsed_tool_input(tool) {
                Ok(input) => {
                    if tool.name == "tool_call" {
                        let name_ok = input
                            .get("name")
                            .and_then(JsonValue::as_str)
                            .is_some_and(|n| !n.trim().is_empty());
                        if !name_ok {
                            self.dropped_tools += 1;
                            if self.tool_validation_error.is_none() {
                                self.tool_validation_error = Some(
                                    "Invalid Kiro tool_call payload: missing nested MCP tool name"
                                        .to_string(),
                                );
                            }
                            tracing::error!(target: "Kiro", "[Kiro] dropping unusable tool call {} ({}): {}", tool.id, tool.name, "missing nested MCP tool name");
                            continue;
                        }
                        if !input.as_object().is_some_and(|o| o.contains_key("arguments")) {
                            self.dropped_tools += 1;
                            if self.tool_validation_error.is_none() {
                                self.tool_validation_error = Some(
                                    "Invalid Kiro tool_call payload: missing nested MCP tool arguments"
                                        .to_string(),
                                );
                            }
                            tracing::error!(target: "Kiro", "[Kiro] dropping unusable tool call {} ({}): {}", tool.id, tool.name, "missing nested MCP tool arguments");
                            continue;
                        }
                    }
                    input
                }
                Err(msg) => {
                    self.dropped_tools += 1;
                    if self.tool_validation_error.is_none() {
                        self.tool_validation_error = Some(msg.clone());
                    }
                    tracing::error!(target: "Kiro", "[Kiro] dropping unusable tool call {} ({}): {}", tool.id, tool.name, msg);
                    continue;
                }
            };
            let index = self.tool_counter;
            self.tool_counter += 1;
            self.emit_delta(json!({
                "tool_calls": [{
                    "index": index,
                    "id": tool.id,
                    "type": "function",
                    "function": { "name": tool.name, "arguments": "" }
                }]
            }));
            let serialized = serde_json::to_string(&input).unwrap_or_default();
            self.emit_delta(json!({
                "tool_calls": [{ "index": index, "function": { "arguments": serialized } }]
            }));
            self.total_content_length += utf16_len(&tool.name) + utf16_len(&serialized);
            self.has_tool_calls = true;
        }
        self.buffered_tool_bytes = 0;
        if self.stop_reason.as_deref() == Some("tool_use")
            && !self.has_tool_calls
            && !self.has_text
            && !self.has_reasoning
            && !self.has_code
        {
            return Err(
                "Kiro tool_use stop reason did not include a complete tool call".to_string(),
            );
        }
        Ok(())
    }

    /// `processEvent(event, controller)` asal. `Ok(true)` lanjut,
    /// `Ok(false)` berhenti (fail sudah di-emit), `Err` = fragment ditolak.
    fn process_event(&mut self, event: &EventFrame) -> Result<bool, ProcessError> {
        let message_type = event.headers.get_str(":message-type");
        if message_type == Some("error") || message_type == Some("exception") {
            let mt = message_type.unwrap_or("");
            let msg = event
                .payload
                .as_ref()
                .and_then(|p| p.get("message"))
                .and_then(JsonValue::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("Kiro upstream sent an EventStream {mt}"));
            self.fail(
                "upstream_eventstream_error",
                "kiro_upstream_eventstream_error",
                &msg,
                &[(
                    "transport_state".to_string(),
                    JsonValue::String("upstream_error".to_string()),
                )],
            );
            return Ok(false);
        }

        let event_type = event.headers.get_str(":event-type").unwrap_or("").to_string();
        let key = if KIRO_EVENT_TYPES.contains(&event_type.as_str()) {
            event_type.clone()
        } else {
            "other".to_string()
        };
        *self.event_counts.entry(key).or_insert(0) += 1;

        let payload = event.payload.clone().unwrap_or(JsonValue::Null);

        if event_type == "assistantResponseEvent" {
            if let Some(content_str) = payload.get("content").and_then(JsonValue::as_str) {
                let mut content = content_str.to_string();
                if self.in_thinking {
                    match content.find("</thinking>") {
                        None => content = String::new(),
                        Some(end) => {
                            self.in_thinking = false;
                            content = content[end + "</thinking>".len()..]
                                .strip_prefix('\n')
                                .map(str::to_string)
                                .unwrap_or_else(|| content[end + "</thinking>".len()..].to_string());
                        }
                    }
                } else if let Some(start) = content.find("<thinking>") {
                    match content[start + "<thinking>".len()..].find("</thinking>") {
                        None => {
                            self.in_thinking = true;
                            content = content[..start].to_string();
                        }
                        Some(rel) => {
                            let end = start + "<thinking>".len() + rel;
                            let after = &content[end + "</thinking>".len()..];
                            let after = after.strip_prefix('\n').unwrap_or(after);
                            content = format!("{}{}", &content[..start], after);
                        }
                    }
                }
                if !content.is_empty() || !self.has_reasoning {
                    if !content.is_empty() {
                        self.has_text = true;
                    }
                    self.total_content_length += utf16_len(&content);
                    self.emit_delta(json!({ "content": content }));
                }
            }
        } else if event_type == "reasoningContentEvent" {
            // JS: `value = payload.reasoningContentEvent || payload || {}`;
            // `content = string ? value : value.text || value.content || ""` —
            // falsy "" / 0 / false / null fallback; non-string text/content
            // dipaksa string oleh JS (emit apa adanya).
            let value = payload
                .get("reasoningContentEvent")
                .filter(|v| !is_js_falsy(v))
                .cloned()
                .unwrap_or_else(|| payload.clone());
            let content: String = match &value {
                JsonValue::String(s) => s.clone(),
                other => {
                    let t = other.get("text").filter(|v| !is_js_falsy(v));
                    let c = other.get("content").filter(|v| !is_js_falsy(v));
                    match t.or(c) {
                        Some(JsonValue::String(s)) => s.clone(),
                        Some(v) => v.to_string(),
                        None => String::new(),
                    }
                }
            };
            if !content.is_empty() {
                self.has_reasoning = true;
                self.total_content_length += utf16_len(&content);
                self.emit_delta(json!({ "reasoning_content": content }));
            }
        } else if event_type == "codeEvent" {
            if let Some(content_str) = payload.get("content").and_then(JsonValue::as_str) {
                self.has_code = true;
                self.total_content_length += utf16_len(content_str);
                self.emit_delta(json!({ "content": content_str }));
            }
        } else if event_type == "toolUseEvent" {
            self.saw_tool_use = true;
            let values: Vec<JsonValue> = match &payload {
                JsonValue::Array(arr) => arr.clone(),
                other => vec![other.clone()],
            };
            // JS: `if (!values[0]) throw` — falsy (null/undefined/""/0/false)
            // ditolak; objek kosong {} truthy.
            if values.first().is_none_or(is_js_falsy) {
                return Err(ProcessError::Message("Kiro toolUseEvent is empty".to_string()));
            }
            for value in &values {
                let name = value
                    .get("name")
                    .and_then(JsonValue::as_str)
                    .map(str::trim)
                    .unwrap_or("")
                    .to_string();
                if name.is_empty() {
                    return Err(ProcessError::Message(
                        "Kiro toolUseEvent is missing a tool name".to_string(),
                    ));
                }
                // JS: `value.toolUseId == null` -> generated; selain string
                // non-blank -> throw. Null JSON = nullish.
                let id_opt = value.get("toolUseId").filter(|v| !v.is_null());
                let id = match id_opt {
                    None => format!("call_{}_{}", self.created, self.tools.len() + 1),
                    Some(JsonValue::String(s)) if !s.trim().is_empty() => s.clone(),
                    _ => {
                        return Err(ProcessError::Message(
                            "Kiro toolUseEvent has an invalid toolUseId".to_string(),
                        ));
                    }
                };
                let existing = self.tools.iter().position(|t| t.id == id);
                let tool_idx = match existing {
                    Some(idx) => {
                        if self.tools[idx].name != name {
                            return Err(ProcessError::Message(
                                "Kiro tool name changed between fragments".to_string(),
                            ));
                        }
                        idx
                    }
                    None => {
                        self.tools.push(BufferedTool {
                            id: id.clone(),
                            name: name.clone(),
                            input_kind: None,
                            input_chunks: Vec::new(),
                            input_object: None,
                            input_bytes: 0,
                        });
                        self.buffered_tool_bytes += utf8_len(&id) + utf8_len(&name) + 32;
                        self.assert_tool_buffer_bound()?;
                        self.tools.len() - 1
                    }
                };
                // JS: `appendToolInput(tool, value.input)` — absent = undefined
                // (no-op); explicit null masuk cabang else -> throw.
                if let Some(input_val) = value.get("input") {
                    self.append_tool_input(tool_idx, input_val)?;
                }
            }
        } else if event_type == "messageStopEvent" {
            self.explicit_stop = true;
            // JS: `payload.stopReason ?? payload.stop_reason` — nullish fallback.
            let reason_raw = nullish_get(&payload, "stopReason")
                .or_else(|| nullish_get(&payload, "stop_reason"));
            let reason = normalize_stop_reason(reason_raw)
                .unwrap_or_else(|| {
                    if self.saw_tool_use {
                        "tool_use".to_string()
                    } else {
                        "end_turn".to_string()
                    }
                });
            let merged = merge_stop_reason(self.stop_reason.clone(), Some(reason));
            if merged != self.stop_reason {
                self.terminal_provenance = Some("message_stop_event".to_string());
            }
            self.stop_reason = merged;
        } else if event_type == "metadataEvent" || event_type == "MetadataEvent" {
            // JS: `payload.metadataEvent || payload.metadata || payload` —
            // falsy fallback (bukan nullish).
            let metadata = payload
                .get("metadataEvent")
                .filter(|v| !is_js_falsy(v))
                .or_else(|| payload.get("metadata").filter(|v| !is_js_falsy(v)))
                .cloned()
                .unwrap_or_else(|| payload.clone());
            let reason_raw = nullish_get(&metadata, "stopReason")
                .or_else(|| nullish_get(&metadata, "stop_reason"));
            if let Some(reason) = normalize_stop_reason(reason_raw) {
                self.explicit_stop = true;
                let merged = merge_stop_reason(self.stop_reason.clone(), Some(reason));
                if merged != self.stop_reason {
                    self.terminal_provenance = Some("metadata_stop_reason".to_string());
                }
                self.stop_reason = merged;
            }
        } else if event_type == "contextUsageEvent" {
            // JS: Number(...) finite (NaN ditolak; null->0 finite!).
            if let Some(p) = js_number(payload.get("contextUsagePercentage")) {
                self.context_usage_percentage = p;
                self.has_context_usage = true;
            }
        } else if event_type == "meteringEvent" {
            self.has_metering = true;
            let metering = payload
                .get("meteringEvent")
                .filter(|v| !is_js_falsy(v))
                .cloned()
                .unwrap_or_else(|| payload.clone());
            if let Some(credits) = js_number(metering.get("usage")) {
                let mut usage = self.usage.clone().unwrap_or_else(|| json!({}));
                if let Some(obj) = usage.as_object_mut() {
                    obj.insert(
                        "kiro_credits".to_string(),
                        number_json(credits),
                    );
                    obj.insert(
                        "kiro_credit_unit".to_string(),
                        metering
                            .get("unit")
                            .and_then(JsonValue::as_str)
                            .map(|s| JsonValue::String(s.to_string()))
                            .unwrap_or_else(|| JsonValue::String("credit".to_string())),
                    );
                }
                self.usage = Some(usage);
            }
        } else if event_type == "metricsEvent" {
            let metrics = payload
                .get("metricsEvent")
                .filter(|v| !is_js_falsy(v))
                .cloned()
                .unwrap_or_else(|| payload.clone());
            let prompt = js_number(metrics.get("inputTokens")).unwrap_or(0.0);
            let completion = js_number(metrics.get("outputTokens")).unwrap_or(0.0);
            if prompt != 0.0 || completion != 0.0 {
                let mut usage = match self.usage.clone().unwrap_or_else(|| json!({})) {
                    JsonValue::Object(o) => o,
                    _ => Map::new(),
                };
                usage.insert("prompt_tokens".to_string(), number_json(prompt));
                usage.insert("completion_tokens".to_string(), number_json(completion));
                usage.insert("total_tokens".to_string(), number_json(prompt + completion));
                // JS `Number(a || b) || 0`: falsy a fallback ke b.
                let cache_read_raw = metrics
                    .get("cacheReadInputTokens")
                    .filter(|v| !is_js_falsy(v))
                    .or_else(|| metrics.get("cache_read_input_tokens"));
                let cache_create_raw = metrics
                    .get("cacheCreationInputTokens")
                    .filter(|v| !is_js_falsy(v))
                    .or_else(|| metrics.get("cache_creation_input_tokens"));
                let cache_read = js_number(cache_read_raw).unwrap_or(0.0);
                let cache_create = js_number(cache_create_raw).unwrap_or(0.0);
                if cache_read != 0.0 {
                    usage.insert(
                        "cache_read_input_tokens".to_string(),
                        number_json(cache_read),
                    );
                }
                if cache_create != 0.0 {
                    usage.insert(
                        "cache_creation_input_tokens".to_string(),
                        number_json(cache_create),
                    );
                }
                self.usage = Some(JsonValue::Object(usage));
            }
        }
        Ok(true)
    }

    /// `processBytes(chunk, controller)` asal. `Ok(false)` = selesai
    /// (fail sudah di-emit).
    fn process_bytes(&mut self, chunk: &[u8]) -> bool {
        let combined = self.buffer.len() + chunk.len();
        if combined > self.max_raw_bytes {
            self.fail(
                "corrupt_eventstream_frame",
                "kiro_missing_terminal",
                "Kiro EventStream buffered bytes exceed the protocol bound",
                &[],
            );
            return false;
        }
        self.buffer.extend_from_slice(chunk);
        loop {
            if self.buffer.len() < 12 {
                break;
            }
            if u32_be(&self.buffer, 8) != crc32(&self.buffer[..8]) {
                self.fail(
                    "corrupt_eventstream_frame",
                    "kiro_missing_terminal",
                    "Kiro EventStream prelude CRC mismatch",
                    &[],
                );
                return false;
            }
            let total_length = u32_be(&self.buffer, 0) as usize;
            let headers_length = u32_be(&self.buffer, 4) as usize;
            if total_length < 16
                || total_length > EVENTSTREAM_MAX_MESSAGE_BYTES
                || headers_length > EVENTSTREAM_MAX_HEADERS_BYTES
                || headers_length > total_length.saturating_sub(16)
            {
                self.fail(
                    "corrupt_eventstream_frame",
                    "kiro_missing_terminal",
                    "Kiro EventStream frame bounds are invalid",
                    &[],
                );
                return false;
            }
            if self.buffer.len() < total_length {
                break;
            }
            let frame: Vec<u8> = self.buffer.drain(..total_length).collect();
            let event = match parse_event_frame(&frame, EventStreamLimits::default()) {
                Ok(e) => e,
                Err(msg) => {
                    self.fail("corrupt_eventstream_frame", "kiro_missing_terminal", &msg, &[]);
                    return false;
                }
            };
            self.transport_state = "valid_complete_frame".to_string();
            self.validated_frames += 1;
            match self.process_event(&event) {
                Ok(true) => {}
                Ok(false) => return false,
                Err(ProcessError::BufferExceeded(msg)) => {
                    let transport = self.transport_state.clone();
                    self.fail(
                        "integrity_buffer_exceeded",
                        "kiro_integrity_buffer_exceeded",
                        &msg,
                        &[
                            (
                                "transport_state".to_string(),
                                JsonValue::String(transport),
                            ),
                            (
                                "stop_disposition".to_string(),
                                JsonValue::String("terminal_incomplete".to_string()),
                            ),
                        ],
                    );
                    return false;
                }
                Err(ProcessError::Message(msg)) => {
                    if self.tool_validation_error.is_none() {
                        self.tool_validation_error = Some(msg.clone());
                    }
                    tracing::error!(target: "Kiro", "[Kiro] tool fragment rejected, keeping {} buffered tool(s): {}", self.tools.len(), msg);
                    // JS `continue` ke frame berikut (bukan return false).
                    continue;
                }
            }
        }
        true
    }

    /// `finish(controller)` asal.
    fn finish(&mut self) {
        if self.finished {
            return;
        }
        if !self.buffer.is_empty() {
            self.fail(
                "incomplete_eventstream_frame",
                "kiro_missing_terminal",
                "Kiro EventStream ended with a truncated frame",
                &[(
                    "transport_state".to_string(),
                    JsonValue::String("incomplete_frame".to_string()),
                )],
            );
            return;
        }
        self.transport_state = "clean_eof".to_string();
        let declared_disposition =
            stop_disposition(self.stop_reason.as_deref(), self.saw_tool_use);
        let declared_truncated_after_output = declared_disposition == "terminal_incomplete"
            && self
                .stop_reason
                .as_deref()
                .is_some_and(|r| KIRO_TRUNCATION_STOP_REASONS.contains(&r))
            && self.chunk_index > 0;
        if declared_truncated_after_output {
            tracing::error!(target: "Kiro", "[Kiro] truncated after {} chunk(s) (stop_reason={}); keeping output", self.chunk_index, self.stop_reason.as_deref().unwrap_or(""));
        }
        if !declared_truncated_after_output
            && matches!(
                declared_disposition,
                "retryable_protocol_failure"
                    | "terminal_incomplete"
                    | "terminal_refusal"
                    | "unknown_failure"
            )
        {
            let code = match declared_disposition {
                "retryable_protocol_failure" => "kiro_retryable_protocol_failure",
                "terminal_refusal" => "kiro_terminal_refusal",
                "terminal_incomplete" => "kiro_terminal_incomplete",
                _ => "kiro_unknown_stop_reason",
            };
            let provenance = self
                .terminal_provenance
                .clone()
                .unwrap_or_else(|| "metadata_stop_reason".to_string());
            let transport = self.transport_state.clone();
            self.fail(
                &provenance,
                code,
                &format!(
                    "Kiro ended with non-success stop reason: {}",
                    self.stop_reason.as_deref().unwrap_or("")
                ),
                &[
                    (
                        "transport_state".to_string(),
                        JsonValue::String(transport),
                    ),
                    (
                        "stop_disposition".to_string(),
                        JsonValue::String(declared_disposition.to_string()),
                    ),
                ],
            );
            return;
        }
        if let Err(error) = self.emit_tools() {
            let transport = self.transport_state.clone();
            self.fail(
                "invalid_tool_call",
                "invalid_kiro_tool_call",
                &error,
                &[
                    (
                        "transport_state".to_string(),
                        JsonValue::String(transport),
                    ),
                    (
                        "stop_disposition".to_string(),
                        JsonValue::String("retryable_protocol_failure".to_string()),
                    ),
                ],
            );
            return;
        }
        if self.tool_validation_error.is_some()
            && !self.has_tool_calls
            && !self.has_text
            && !self.has_reasoning
            && !self.has_code
        {
            let msg = self.tool_validation_error.clone().unwrap_or_default();
            let transport = self.transport_state.clone();
            self.fail(
                "invalid_tool_call",
                "invalid_kiro_tool_call",
                &msg,
                &[
                    (
                        "transport_state".to_string(),
                        JsonValue::String(transport),
                    ),
                    (
                        "stop_disposition".to_string(),
                        JsonValue::String("retryable_protocol_failure".to_string()),
                    ),
                ],
            );
            return;
        }

        let has_output = self.has_text || self.has_reasoning || self.has_code || self.has_tool_calls;
        if !has_output && !self.explicit_stop {
            let transport = self.transport_state.clone();
            self.fail(
                "empty_response_eof",
                "kiro_missing_terminal",
                "Kiro EventStream ended without model output",
                &[(
                    "transport_state".to_string(),
                    JsonValue::String(transport),
                )],
            );
            return;
        }

        let disposition = stop_disposition(self.stop_reason.as_deref(), self.has_tool_calls);
        let truncated_after_output = disposition == "terminal_incomplete"
            && self
                .stop_reason
                .as_deref()
                .is_some_and(|r| KIRO_TRUNCATION_STOP_REASONS.contains(&r))
            && self.chunk_index > 0;
        if truncated_after_output {
            tracing::error!(target: "Kiro", "[Kiro] truncated after {} chunk(s) (stop_reason={}); closing as length", self.chunk_index, self.stop_reason.as_deref().unwrap_or(""));
        }
        if !truncated_after_output
            && matches!(
                disposition,
                "retryable_protocol_failure"
                    | "terminal_incomplete"
                    | "terminal_refusal"
                    | "unknown_failure"
            )
        {
            let code = match disposition {
                "retryable_protocol_failure" => "kiro_retryable_protocol_failure",
                "terminal_refusal" => "kiro_terminal_refusal",
                "terminal_incomplete" => "kiro_terminal_incomplete",
                _ => "kiro_unknown_stop_reason",
            };
            let provenance = self
                .terminal_provenance
                .clone()
                .unwrap_or_else(|| "metadata_stop_reason".to_string());
            let transport = self.transport_state.clone();
            self.fail(
                &provenance,
                code,
                &format!(
                    "Kiro ended with non-success stop reason: {}",
                    self.stop_reason.as_deref().unwrap_or("")
                ),
                &[
                    (
                        "transport_state".to_string(),
                        JsonValue::String(transport),
                    ),
                    (
                        "stop_disposition".to_string(),
                        JsonValue::String(disposition.to_string()),
                    ),
                ],
            );
            return;
        }

        if self.has_metering && self.has_context_usage {
            let has_total = self
                .usage
                .as_ref()
                .and_then(|u| u.get("total_tokens"))
                .is_some_and(|v| !v.is_null() && v.as_i64().unwrap_or(0) != 0);
            if !has_total {
                let completion = if self.total_content_length > 0 {
                    (self.total_content_length / 4).max(1) as i64
                } else {
                    0
                };
                let prompt = (self.context_usage_percentage
                    * self.context_window as f64
                    / 100.0) as i64;
                let mut usage = self.usage.clone().unwrap_or_else(|| json!({}));
                if let Some(obj) = usage.as_object_mut() {
                    obj.insert("prompt_tokens".to_string(), JsonValue::from(prompt));
                    obj.insert("completion_tokens".to_string(), JsonValue::from(completion));
                    obj.insert(
                        "total_tokens".to_string(),
                        JsonValue::from(prompt + completion),
                    );
                }
                self.usage = Some(usage);
            }
        }
        let finish_reason = if truncated_after_output {
            "length"
        } else if self.has_tool_calls {
            "tool_calls"
        } else if disposition == "length" {
            "length"
        } else {
            "stop"
        };
        let usage_clone = self.usage.clone();
        let bytes = self.sse_chunk_bytes(json!({}), Some(finish_reason), usage_clone.as_ref());
        self.pending.extend_from_slice(&bytes);
        self.pending.extend_from_slice(SSE_DONE.as_bytes());
        self.finished = true;
        let reported = if self
            .stop_reason
            .as_deref()
            .is_some_and(|r| KIRO_TRUNCATION_STOP_REASONS.contains(&r))
            && disposition == "terminal_incomplete"
            && self.chunk_index > 0
        {
            "length"
        } else {
            disposition
        };
        let detail = self.diagnostics_map(&[
            (
                "terminal_provenance".to_string(),
                JsonValue::String(
                    self.terminal_provenance
                        .clone()
                        .unwrap_or_else(|| "clean_eventstream_eof".to_string()),
                ),
            ),
            (
                "transport_state".to_string(),
                JsonValue::String(self.transport_state.clone()),
            ),
            (
                "stop_disposition".to_string(),
                JsonValue::String(
                    if truncated_after_output {
                        "length".to_string()
                    } else {
                        reported.to_string()
                    },
                ),
            ),
        ]);
        self.report_terminal(detail);
    }
}

impl<S> Stream for KiroSseState<S>
where
    S: Stream<Item = Result<axum::body::Bytes, reqwest::Error>> + Send + Unpin + 'static,
{
    type Item = Result<axum::body::Bytes, String>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        let this = &mut *self;
        loop {
            if this.pending_pos < this.pending.len() {
                let out = axum::body::Bytes::from(this.pending[this.pending_pos..].to_vec());
                this.pending.clear();
                this.pending_pos = 0;
                return std::task::Poll::Ready(Some(Ok(out)));
            }
            if this.finished {
                return std::task::Poll::Ready(None);
            }
            if is_aborted(&this.abort) {
                this.finished = true;
                return std::task::Poll::Ready(Some(Err("Request aborted".to_string())));
            }
            match this.upstream.as_mut().poll_next(cx) {
                std::task::Poll::Ready(Some(Ok(bytes))) => {
                    if bytes.is_empty() {
                        continue;
                    }
                    let chunks_before = this.chunk_index;
                    let frames_before = this.validated_frames;
                    let ok = this.process_bytes(&bytes);
                    if !ok {
                        // asal: reader.cancel lalu break; finish() no-op
                        // karena finished sudah true.
                        continue;
                    }
                    if this.validated_frames > frames_before && this.chunk_index == chunks_before {
                        this.pending.extend_from_slice(b": kiro-upstream\n\n");
                    }
                }
                std::task::Poll::Ready(Some(Err(e))) => {
                    let msg = format!("{e}");
                    if !this.finished {
                        this.fail(
                            "upstream_read_error",
                            "kiro_missing_terminal",
                            if msg.is_empty() {
                                "Kiro EventStream read failed"
                            } else {
                                &msg
                            },
                            &[(
                                "transport_state".to_string(),
                                JsonValue::String("upstream_error".to_string()),
                            )],
                        );
                    }
                }
                std::task::Poll::Ready(None) => {
                    this.finish();
                }
                std::task::Poll::Pending => return std::task::Poll::Pending,
            }
        }
    }
}

fn u32_be(data: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

/// `Number(value)` JS: null->0, true->1, false->0, ""/ws->0, string numerik
/// -> parse, obj/array -> NaN (None di sini), absent/undefined -> NaN.
fn js_number(v: Option<&JsonValue>) -> Option<f64> {
    match v {
        Some(JsonValue::Number(n)) => n.as_f64(),
        Some(JsonValue::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                Some(0.0)
            } else {
                t.parse::<f64>().ok()
            }
        }
        Some(JsonValue::Bool(b)) => Some(if *b { 1.0 } else { 0.0 }),
        Some(JsonValue::Null) => Some(0.0),
        _ => None,
    }
}

/// JS `String.length` (code unit UTF-16) untuk `totalContentLength`, dan
/// TextEncoder UTF-8 byteLength (`utf8_len`) untuk buffer-bound byte counts —
/// bedanya hanya untuk non-ASCII (CJK=2 UTF16 units vs 3 UTF8 bytes).
fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn utf8_len(s: &str) -> usize {
    s.len()
}

/// JS truthiness untuk nilai JSON: undefined(absent None)/null/false/0/""
/// falsy; objek/array (termasuk kosong) truthy.
fn is_js_falsy(v: &JsonValue) -> bool {
    match v {
        JsonValue::Null | JsonValue::Bool(false) => true,
        JsonValue::Number(n) => n.as_f64().map_or(true, |f| f == 0.0),
        JsonValue::String(s) => s.is_empty(),
        _ => false,
    }
}

/// `obj[key] ?? fallback`: absent atau null JSON -> None (absent).
fn nullish_get<'a>(obj: &'a JsonValue, key: &str) -> Option<&'a JsonValue> {
    obj.get(key).filter(|v| !v.is_null())
}

fn number_json(f: f64) -> JsonValue {
    serde_json::Number::from_f64(f)
        .map(JsonValue::Number)
        .unwrap_or(JsonValue::Null)
}

// --- executor ---

/// `KiroExecutor` (kiro.js) — `BaseExecutor("kiro", PROVIDERS.kiro)`.
#[derive(Clone)]
pub struct KiroExecutor {
    pub base: BaseExecutor,
}

impl Default for KiroExecutor {
    fn default() -> Self {
        Self::new()
    }
}

impl KiroExecutor {
    /// `constructor()`: `super("kiro", PROVIDERS.kiro)`.
    pub fn new() -> Self {
        let config = provider_transport_json("kiro");
        KiroExecutor {
            base: BaseExecutor::new("kiro", config),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `buildHeaders(credentials, stream = true, url = "")` — port 1:1.
    /// Urutan: config.headers, identity headers, Amz-Sdk-Request,
    /// Amz-Sdk-Invocation-Id, X-Amz-Target (hanya codewhisperer.*),
    /// Authorization/TokenType, x-amz-sso-bearer, agent-mode, machine-id,
    /// profile-arn.
    pub fn build_headers(
        &self,
        credentials: &JsonValue,
        _stream: bool,
        url: &str,
    ) -> Headers {
        let mut headers = Headers::new();
        headers.assign(&headers_from_json(self.base.cfg("headers")));
        let identity = build_kiro_identity_headers(Some(credentials), Some("streaming"));
        // HashMap tak terurut; urutan sisip JS dipertahankan eksplisit:
        // User-Agent lalu x-amz-user-agent (key object asal berurutan itu).
        if let Some(v) = identity.get("User-Agent") {
            headers.set("User-Agent", v);
        }
        if let Some(v) = identity.get("x-amz-user-agent") {
            headers.set("x-amz-user-agent", v);
        }
        headers.set("Amz-Sdk-Request", "attempt=1; max=3");
        headers.set("Amz-Sdk-Invocation-Id", &uuid::Uuid::new_v4().to_string());
        if url.contains("://codewhisperer.") {
            headers.set("X-Amz-Target", KIRO_CODEWHISPERER_TARGET);
        } else {
            headers.remove("X-Amz-Target");
        }

        let auth_method = credentials
            .get("providerSpecificData")
            .and_then(|d| d.get("authMethod"))
            .and_then(JsonValue::as_str);
        let is_api_key = auth_method == Some("api_key");
        let is_external_idp = auth_method == Some("external_idp");

        let api_key = credential_str(credentials, "apiKey").or_else(|| {
            if is_api_key {
                credential_str(credentials, "accessToken")
            } else {
                None
            }
        });
        if is_api_key {
            if let Some(key) = api_key {
                headers.set("Authorization", &format!("Bearer {key}"));
                headers.set("TokenType", "API_KEY");
            }
        } else if let Some(token) = credential_str(credentials, "accessToken") {
            headers.set("Authorization", &format!("Bearer {token}"));
            if is_external_idp {
                headers.set("TokenType", "EXTERNAL_IDP");
            }
        }

        if let Some(token) = credential_str(credentials, "accessToken") {
            headers.set("x-amz-sso-bearer", token);
        }
        headers.set("x-amzn-kiro-agent-mode", "spec");
        headers.set("x-amzn-codewhisperer-machine-id", "kiro-desktop");
        if let Some(profile_arn) = psd_str(credentials, "profileArn") {
            headers.set("x-amzn-codewhisperer-profile-arn", profile_arn);
        }
        headers
    }

    /// `getOrderedBaseUrls(credentials)` — port 1:1: surface amazonaws
    /// (q.* di depan) lebih dulu, regionalisasi HANYA bila region termasuk
    /// `KIRO_SERVICE_REGIONS[service]`.
    pub fn get_ordered_base_urls(&self, credentials: &JsonValue) -> Vec<String> {
        let base_urls = self.base.get_base_urls();
        let requested_region_owned;
        let requested_region: &str = match psd_str(credentials, "region") {
            Some(r) => {
                requested_region_owned = r.trim().to_string();
                &requested_region_owned
            }
            None => "us-east-1",
        };
        let regionalize = |u: &str| -> String {
            if !u.contains("amazonaws.com") {
                return u.to_string();
            }
            let Some(service) = extract_service(u) else {
                return u.to_string();
            };
            let Some(covered) = KIRO_SERVICE_REGIONS
                .iter()
                .find(|(name, _)| *name == service)
                .map(|(_, regions)| *regions)
            else {
                return u.to_string();
            };
            if !covered.contains(&requested_region) {
                return u.to_string();
            }
            replace_host_region(u, requested_region)
        };
        let amazon: Vec<String> = base_urls
            .iter()
            .filter(|u| u.contains("amazonaws.com"))
            .map(|u| regionalize(u))
            .collect();
        let others: Vec<String> = base_urls
            .iter()
            .filter(|u| !u.contains("amazonaws.com"))
            .map(|u| u.clone())
            .collect();
        let q: Vec<String> = amazon
            .iter()
            .filter(|u| u.contains("://q."))
            .cloned()
            .collect();
        let remaining: Vec<String> = amazon
            .iter()
            .filter(|u| !u.contains("://q."))
            .cloned()
            .collect();
        if !q.is_empty() {
            let mut out = q;
            out.extend(remaining);
            out.extend(others);
            out
        } else {
            let mut out = amazon;
            out.extend(others);
            out
        }
    }

    /// `buildUrl(model, stream, urlIndex = 0, credentials = null)` — port 1:1.
    pub fn build_url(
        &self,
        _model: &str,
        _stream: bool,
        url_index: usize,
        credentials: &JsonValue,
    ) -> String {
        let base_urls = self.get_ordered_base_urls(credentials);
        base_urls
            .get(url_index)
            .or_else(|| base_urls.first())
            .cloned()
            .or_else(|| self.base.cfg_str("baseUrl").map(str::to_string))
            .unwrap_or_default()
    }

    /// `shouldRetry(status, urlIndex)` — port 1:1: base (429) ATAU status
    /// di `KIRO_ENDPOINT_FALLBACK_STATUSES` dengan fallback tersisa.
    /// HTTP 400 payload-invalid terminal (komentar asal).
    pub fn should_retry(&self, status: u16, url_index: usize) -> bool {
        let has_fallback = url_index + 1 < self.base.get_fallback_count();
        self.base.should_retry(status, url_index)
            || (has_fallback
                && KIRO_ENDPOINT_FALLBACK_STATUSES.contains(&(status as i64)))
    }

    /// `transformRequest(model, body, stream, credentials)`: identitas.
    pub fn transform_request(
        &self,
        _model: &str,
        body: &JsonValue,
        _stream: bool,
        _credentials: &JsonValue,
    ) -> JsonValue {
        body.clone()
    }

    /// `refreshCredentials(credentials, log, proxyOptions)` — port 1:1
    /// (tanpa log JS; error refresh -> `None`, tidak pernah throw).
    pub async fn refresh_credentials(&self, credentials: &JsonValue) -> Option<JsonValue> {
        let refresh_token = credential_str(credentials, "refreshToken")?;
        let psd = credentials.get("providerSpecificData").cloned();
        let proxy_options = credentials.get("proxyOptions").cloned();
        crate::open_sse_services_token_refresh_providers::refresh_kiro_token(
            refresh_token,
            psd.as_ref(),
            proxy_options.as_ref(),
        )
        .await
    }

    /// `executeCreateResponse(args)` — port 1:1. Mengembalikan response
    /// SSE hasil transform; `Ok(None)` pada kegagalan jaringan (asal
    /// `null`); `Err("Request aborted")` bila token abort ter-cancel.
    /// ponytail: jeda 429 1500ms kini di-race ke token abort lewat
    /// `sleep_or_abort` (JS memeriksa `signal.aborted`); abort di tengah
    /// fetch/unfold CreateResponse belum terjangkau (lihat ponytail
    /// header modul).
    async fn execute_create_response(
        &self,
        model: &str,
        body: &JsonValue,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<Option<reqwest::Response>, String> {
        if is_aborted(&abort) {
            return Err("Request aborted".to_string());
        }
        let region_owned;
        let region: &str = match psd_str(credentials, "region") {
            Some(r) => {
                region_owned = r.trim().to_string();
                if region_owned.is_empty() {
                    "us-east-1"
                } else {
                    &region_owned
                }
            }
            None => "us-east-1",
        };
        let url = build_kiro_create_response_url(Some(region));
        let cr_body = build_kiro_create_response_body(Some(body), Some(credentials), model);
        let header_pairs = build_kiro_create_response_headers(Some(credentials), Some(body));
        let headers = headers_from_pairs(&header_pairs);
        let proxy_options = credentials
            .get("proxyOptions")
            .map(|v| crate::open_sse_utils_proxy_fetch::ProxyOptions::from_json(Some(v)));
        let payload = serde_json::to_string(&cr_body).unwrap_or_default();

        tracing::debug!(target: "KIRO", "CreateResponse -> {url} | model={}", cr_body.get("model").and_then(JsonValue::as_str).unwrap_or(""));

        let options = crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions {
            method: Some("POST".to_string()),
            headers: headers.clone(),
            body: Some(payload.clone().into_bytes()),
            ..Default::default()
        };
        let mut response = match crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(
            &url,
            &options,
            proxy_options.as_ref(),
        )
        .await
        {
            Ok(r) => r,
            Err(err) => {
                tracing::error!(target: "KIRO", "CreateResponse network failure: {err}");
                return Ok(None);
            }
        };

        // Kiro upstream strictly 1 concurrent: retry sekali setelah 1500ms.
        if response.status().as_u16() == 429 {
            tracing::warn!(target: "KIRO", "CreateResponse received 429, waiting 1500ms before retry...");
            sleep_or_abort(1500, &abort).await?;
            match crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(
                &url,
                &options,
                proxy_options.as_ref(),
            )
            .await
            {
                Ok(r) => response = r,
                Err(err) => {
                    tracing::error!(target: "KIRO", "CreateResponse network failure: {err}");
                    return Ok(None);
                }
            }
        }

        if !response.status().is_success() {
            tracing::warn!(target: "KIRO", "CreateResponse returned status {}", response.status());
            return Ok(Some(response));
        }

        // JS `transformCreateResponseStreamToSSE(response.body, model)`:
        // UTF-8 streaming decode + per-line transform via dep
        // `process_create_response_event` per baris `data:` (dep
        // `transform_create_response_sse_lines` append DONE di SETIAP panggilan,
        // jadi tidak dipakai per-chunk), enqueue `data: [DONE]` di EOF,
        // error stream -> `CreateResponse stream failed: ...`.
        // ponytail: baris dipotong per '\n' (tail dijahit); baris partial tanpa
        // '\n' awal ditahan sampai chunk berikutnya (JS TextDecoderStream
        // menahan split UTF-8 secara utuh; di sini lossy decode per chunk —
        // multibyte split antar-chunk bisa rusak, risiko sama pola bedrock).
        let status = response.status();
        let mut state = CreateResponseSseState::new(model);
        let upstream = response.bytes_stream();
        let body_stream = futures_util::StreamExt::fuse(futures_util::stream::unfold(
            (upstream, state, String::new(), false),
            |(mut up, mut st, mut tail, eof_done)| async move {
                if eof_done {
                    return None;
                }
                // Loop dalam satu panggilan unfold: chunk yang menghasilkan
                // output kosong dibaca lanjut tanpa yield (paritas JS
                // enqueue-per-line tak terlihat di luar).
                loop {
                    match up.next().await {
                        Some(Ok(bytes)) => {
                            let text = String::from_utf8_lossy(&bytes).to_string();
                            let joined = format!("{tail}{text}");
                            let mut last_nl = 0usize;
                            for (i, b) in joined.bytes().enumerate() {
                                if b == b'\n' {
                                    last_nl = i + 1;
                                }
                            }
                            let (head, rest) = if last_nl > 0 {
                                (joined[..last_nl].to_string(), joined[last_nl..].to_string())
                            } else {
                                (String::new(), joined)
                            };
                            match process_cr_head(&mut st, &head) {
                                Ok(out) if !out.is_empty() => {
                                    return Some((
                                        Ok(axum::body::Bytes::from(out)),
                                        (up, st, rest, false),
                                    ));
                                }
                                Ok(_) => {
                                    tail = rest;
                                    continue;
                                }
                                Err(e) => {
                                    return Some((
                                        Err::<axum::body::Bytes, String>(e),
                                        (up, st, rest, false),
                                    ));
                                }
                            }
                        }
                        Some(Err(e)) => {
                            return Some((
                                Err::<axum::body::Bytes, String>(format!(
                                    "CreateResponse stream failed: {e}"
                                )),
                                (up, st, tail, false),
                            ));
                        }
                        None => {
                            // EOF: baris tail terakhir + DONE satu kali (paritas
                            // JS `finally` enqueue DONE lalu close). Flag
                            // `eof_done` menutup unfold setelahnya.
                            match process_cr_head(&mut st, &tail) {
                                Ok(mut o) => {
                                    o.extend_from_slice(b"data: [DONE]\n\n");
                                    return Some((
                                        Ok(axum::body::Bytes::from(o)),
                                        (up, st, String::new(), true),
                                    ));
                                }
                                Err(e) => {
                                    return Some((
                                        Err::<axum::body::Bytes, String>(e),
                                        (up, st, String::new(), true),
                                    ));
                                }
                            }
                        }
                    }
                }
            },
        ));
        Ok(sse_response_from_stream(status, body_stream).ok())
    }

    /// Loop base 1:1 untuk kiro (lihat header modul soal `shouldRetry`).
    /// Mengembalikan `ExecuteResult`-setara (response saja cukup untuk
    /// kontrak trait; url/headers/body tidak dibawa ke atas).
    async fn execute_base_once(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        let fallback_count = self.base.get_fallback_count();
        let mut last_error: Option<String> = None;
        let mut last_status: u16 = 0;
        let mut retry_attempts_by_url: HashMap<usize, u32> = HashMap::new();
        let mut force_fresh_socket_by_url: HashMap<usize, bool> = HashMap::new();
        let provider_retry = self.base.cfg("retry").cloned();
        let retry_entry = |status_key: u16| -> (u32, u64) {
            if let Some(entry) = provider_retry
                .as_ref()
                .and_then(|r| r.get(status_key.to_string()))
            {
                return resolve_retry_entry(Some(entry));
            }
            match DEFAULT_RETRY_CONFIG.iter().find(|(s, _, _)| *s == status_key) {
                Some((_, attempts, delay_ms)) => (*attempts, *delay_ms),
                None => resolve_retry_entry(None),
            }
        };
        let mut url_index: i64 = 0;
        while url_index >= 0 && (url_index as usize) < fallback_count {
            if is_aborted(&abort) {
                return Err("Request aborted".to_string());
            }
            let idx = url_index as usize;
            let url = self.build_url(model, stream, idx, credentials);
            let transformed_body = self.transform_request(model, body, stream, credentials);
            let mut headers = self.build_headers(credentials, stream, &url);
            // User per-provider override wins (base.js:133); kontrak trait tidak
            // membawa providerOverrides — dibaca dari credentials bila ada.
            if let Some(ov) = credentials.get("providerOverrides") {
                headers.assign(&headers_from_json(ov.get("headers")));
            }
            retry_attempts_by_url.entry(idx).or_insert(0);

            let timeout_ms = self
                .base
                .cfg("timeoutMs")
                .and_then(JsonValue::as_u64)
                .filter(|n| *n > 0)
                .unwrap_or_else(crate::open_sse_executors::base::fetch_connect_timeout_ms);
            let body_str = serde_json::to_string(&transformed_body)
                .map_err(|e| format!("serialize request body: {e}"))?;
            // ponytail: header map invalid di base.rs `?` keluar loop sebagai
            // Err; di sini diperlakukan sebagai network error (retry 502 +
            // fallback) — beda kecil, endpoint kiro tidak memicu jalur ini.
            let headers_map = match headers.to_header_map() {
                Ok(m) => m,
                Err(e) => {
                    last_error = Some(e.clone());
                    let (attempts, delay_ms) = retry_entry(502);
                    let used = *retry_attempts_by_url.get(&idx).unwrap_or(&0);
                    if attempts > 0 && used < attempts {
                        *retry_attempts_by_url.entry(idx).or_insert(used) += 1;
                        sleep_or_abort(delay_ms, &abort).await?;
                        url_index -= 1;
                        continue;
                    }
                    if idx + 1 < fallback_count {
                        url_index += 1;
                        continue;
                    }
                    return Err(format!("upstream request failed for {url}: {e}"));
                }
            };
            let fetch_t0 = std::time::Instant::now();
            tracing::debug!(target: "FETCH", "{} → {} | body={}B | connectTimeout={}ms", self.base.provider.to_uppercase(), url, body_str.len(), timeout_ms);
            let _ = fetch_t0;
            let base_proxy = credentials.get("proxyOptions");
            let mut po_json: Option<JsonValue> = base_proxy.cloned();
            if force_fresh_socket_by_url.get(&idx).copied().unwrap_or(false) {
                let mut obj = match po_json.clone().unwrap_or_else(|| json!({})) {
                    JsonValue::Object(o) => o,
                    _ => Map::new(),
                };
                obj.insert("forceFreshSocket".to_string(), JsonValue::Bool(true));
                po_json = Some(JsonValue::Object(obj));
            }
            let proxy_options = po_json
                .as_ref()
                .map(|v| crate::open_sse_utils_proxy_fetch::ProxyOptions::from_json(Some(v)));
            let send = async {
                let request = crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions {
                    method: Some("POST".to_string()),
                    headers: headers.clone(),
                    body: Some(body_str.clone().into_bytes()),
                    force_fresh_socket: force_fresh_socket_by_url.get(&idx).copied().unwrap_or(false),
                    ..Default::default()
                };
                // ponytail: headers_map terkonversi ulang di proxyFetch dari
                // Headers; map di atas hanya untuk validasi dini (paritas
                // error-path base.rs). Client baru per attempt = fresh socket
                // (pola execute_with base.rs).
                let _ = &headers_map;
                crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(&url, &request, proxy_options.as_ref()).await
            };
            match tokio::time::timeout(Duration::from_millis(timeout_ms), send).await {
                Ok(Ok(response)) => {
                    let status = response.status().as_u16();
                    tracing::debug!(target: "FETCH", "{} ← {} | ttft={}ms | ct={} | cl={}", self.base.provider.to_uppercase(), status, fetch_t0.elapsed().as_millis(), response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or(""), response.headers().get(reqwest::header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).unwrap_or("?"));
                    // tryRetry(status)
                    let (attempts, delay_ms) = retry_entry(status);
                    let used = *retry_attempts_by_url.get(&idx).unwrap_or(&0);
                    if attempts > 0 && used < attempts {
                        *retry_attempts_by_url.entry(idx).or_insert(used) += 1;
                        if status == 502 {
                            force_fresh_socket_by_url.insert(idx, true);
                        }
                        tracing::debug!(target: "RETRY", "status {status} retry {}/{} after {}s", used + 1, attempts, delay_ms as f64 / 1000.0);
                        sleep_or_abort(delay_ms, &abort).await?;
                        url_index -= 1;
                        continue;
                    }
                    if self.should_retry(status, idx) {
                        tracing::debug!(target: "RETRY", "{status} on {url}, trying fallback {}", idx + 1);
                        last_status = status;
                        url_index += 1;
                        continue;
                    }
                    return Ok(response);
                }
                Ok(Err(error)) => {
                    last_error = Some(error.clone());
                    tracing::debug!(target: "FETCH", "{} ✖ Error: {}", self.base.provider.to_uppercase(), error);
                    let (attempts, delay_ms) = retry_entry(502);
                    let used = *retry_attempts_by_url.get(&idx).unwrap_or(&0);
                    if attempts > 0 && used < attempts {
                        *retry_attempts_by_url.entry(idx).or_insert(used) += 1;
                        force_fresh_socket_by_url.insert(idx, true);
                        tracing::debug!(target: "RETRY", "network \"{error}\" retry {}/{} after {}s", used + 1, attempts, delay_ms as f64 / 1000.0);
                        sleep_or_abort(delay_ms, &abort).await?;
                        url_index -= 1;
                        continue;
                    }
                    if idx + 1 < fallback_count {
                        tracing::debug!(target: "RETRY", "Error on {url}, trying fallback {}", idx + 1);
                        url_index += 1;
                        continue;
                    }
                    return Err(format!("upstream request failed for {url}: {error}"));
                }
                Err(_) => {
                    let error =
                        format!("Upstream did not send response headers within {timeout_ms} ms");
                    last_error = Some(error.clone());
                    let (attempts, delay_ms) = retry_entry(502);
                    let used = *retry_attempts_by_url.get(&idx).unwrap_or(&0);
                    if attempts > 0 && used < attempts {
                        *retry_attempts_by_url.entry(idx).or_insert(used) += 1;
                        force_fresh_socket_by_url.insert(idx, true);
                        tracing::debug!(target: "RETRY", "network \"{error}\" retry {}/{} after {}s", used + 1, attempts, delay_ms as f64 / 1000.0);
                        sleep_or_abort(delay_ms, &abort).await?;
                        url_index -= 1;
                        continue;
                    }
                    if idx + 1 < fallback_count {
                        tracing::debug!(target: "RETRY", "Error on {url}, trying fallback {}", idx + 1);
                        url_index += 1;
                        continue;
                    }
                    return Err(error);
                }
            }
        }
        Err(last_error
            .unwrap_or_else(|| format!("All {fallback_count} URLs failed with status {last_status}")))
    }

    /// `executeCommon(model, body, stream, credentials)` — port 1:1
    /// `execute(args)` JS ke kontrak trait.
    async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        let cr_mode = std::env::var("NINEROUTER_KIRO_CREATE_RESPONSE")
            .ok()
            .filter(|v| !v.is_empty())
            .or_else(|| std::env::var("KIRO_CREATE_RESPONSE").ok().filter(|v| !v.is_empty()))
            .unwrap_or_else(|| "auto".to_string())
            .to_lowercase();
        let has_conversation = body
            .get("conversationState")
            .is_some_and(|v| !v.is_null());

        // Direct mode: selalu CreateResponse bila conversationState ada.
        // JS: `if (crResult.response) return crResult` — non-ok pun dikembalikan
        // apa adanya (dua cabang ok/non-ok identik).
        if cr_mode == "always" && has_conversation {
            tracing::debug!(target: "KIRO", "Using /v1/responses CreateResponse (direct mode)");
            if let Some(resp) = self.execute_create_response(model, body, credentials, abort.clone()).await? {
                return Ok(resp);
            }
        }

        let mut result = self.execute_base_once(model, body, stream, credentials, abort.clone()).await?;

        // CreateResponse fallback pada 429 USER_REQUEST_RATE_EXCEEDED.
        if result.status().as_u16() == 429 && has_conversation && cr_mode != "off" {
            let status = result.status();
            let mut is_rate_exceeded = false;
            let error_body = match result.text().await {
                Ok(text) => {
                    is_rate_exceeded = text.contains("USER_REQUEST_RATE_EXCEEDED");
                    text
                }
                Err(_) => String::new(),
            };
            if is_rate_exceeded {
                tracing::warn!(target: "KIRO", "generateAssistantResponse hit USER_REQUEST_RATE_EXCEEDED, falling back to /v1/responses CreateResponse");
                match self.execute_create_response(model, body, credentials, abort.clone()).await? {
                    Some(fallback) => return Ok(fallback),
                    None => {
                        // JS: fallback gagal -> response asli tetap dipakai
                        // (body sudah terbaca; rebuild identik untuk handler
                        // hilir yang membaca status/body).
                        result = rebuild_error_response(status, error_body);
                    }
                }
            } else {
                result = rebuild_error_response(status, error_body);
            }
        }

        let integrity_off = std::env::var("KIRO_INTEGRITY_GATE")
            .map(|v| v == "off")
            .unwrap_or(false);

        if result.status().is_success() {
            if integrity_off {
                let slot = Arc::new(std::sync::Mutex::new(None));
                let status = result.status();
                let upstream = result.bytes_stream();
                let mut state = KiroSseState::new(upstream, model, None, None, slot);
                state.abort = abort.clone();
                return sse_response_from_stream(status, state);
            }
            return self.attach_integrity_gate(result, model, body, credentials, abort.clone()).await;
        }
        Ok(result)
    }

    /// `attachIntegrityGate(result, args)` — port 1:1 semantik (buffer
    /// penuh + satu retry), diimplementasikan sebagai future yang
    /// menyelesaikan stream SEBELUM response dikembalikan (pola
    /// `commandcode.rs` buffered replay): heartbeat pertama disisipkan
    /// di depan payload saat release (heartbeat interval 10s JS tidak
    /// terlihat client di sini — lihat header modul).
    async fn attach_integrity_gate(
        &self,
        raw_response: reqwest::Response,
        model: &str,
        body: &JsonValue,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        let max_bytes = env_positive_int(
            "KIRO_TOOL_CALL_REPAIR_BUFFER_MAX_BYTES",
            KIRO_REPAIR_BUFFER_MAX_BYTES as u64,
        ) as usize;
        let legacy_timeout = env_positive_int(
            "KIRO_TOOL_CALL_REPAIR_TIMEOUT_MS",
            STREAM_FIRST_CHUNK_TIMEOUT_MS_LOCAL,
        );
        let ttft_timeout_ms =
            env_positive_int("KIRO_TOOL_CALL_REPAIR_TTFT_TIMEOUT_MS", legacy_timeout);
        let stall_timeout_ms = env_positive_int(
            "KIRO_TOOL_CALL_REPAIR_STALL_TIMEOUT_MS",
            legacy_timeout,
        );
        let repair_enabled = credentials
            .get("providerSpecificData")
            .and_then(|d| d.get("kiroToolCallRepair"))
            .and_then(JsonValue::as_bool)
            .unwrap_or(true)
            && std::env::var("KIRO_TOOL_CALL_REPAIR").map(|v| v != "false").unwrap_or(true);

        let status = raw_response.status();
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let opts = IntegrityOptionsShared {
            max_bytes,
            ttft_timeout_ms,
            stall_timeout_ms,
            retry_on_stall: repair_enabled,
        };
        let recovery = self.run_integrity_recovery(
            raw_response,
            model,
            body,
            credentials,
            opts,
            cancel_rx,
            abort,
        );
        // ponytail: JS AbortController gate membatalkan read saat client
        // cancel stream keluaran; watch `cancel_tx` di sini tetap tidak
        // pernah di-set (stream keluaran adalah replay buffer; cancel
        // upstream tidak punya sinyal dari jalur itu). Token `req.abort`
        // kini di-thread ke recovery: dicek di kepala loop
        // `read_integrity_attempt` dan field `abort` KiroSseState-nya,
        // serta kepala loop + jeda retry `execute_base_once` — tapi
        // await fetch upstream itu sendiri tidak di-race (batas tetap:
        // timeout ttft/stall + maxBytes).
        let _ = cancel_tx;
        let bytes = recovery.await;
        // JS `start` langsung enqueue heartbeat pertama, lalu interval 10s.
        // Body gate dibaca PENUH sebelum release, jadi heartbeat pertama
        // tidak lagi terlihat sebagai chunk terpisah di hadapan client —
        // urutan byte hasil identik (heartbeat di depan payload utuh).
        let mut out = Vec::with_capacity(bytes.len() + 18);
        out.extend_from_slice(b": kiro-validation\n\n");
        out.extend_from_slice(&bytes);
        sse_response_from_bytes(status, out)
    }

    /// `runIntegrityRecovery(rawResponse, args, options)` — port 1:1:
    /// baca attempt pertama; bila incomplete, SATU retry dengan repair
    /// instruction (atau clone body polos untuk kind lain), baca attempt
    /// kedua, dan petakan kegagalan ke kode error SSE persis asal.
    /// `cancel_rx` adalah padanan `options.signal` (AbortSignal gate).
    async fn run_integrity_recovery(
        &self,
        raw_response: reqwest::Response,
        model: &str,
        body: &JsonValue,
        credentials: &JsonValue,
        options: IntegrityOptionsShared,
        cancel_rx: watch::Receiver<bool>,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Vec<u8> {
        let first = self
            .read_recoverable_integrity_attempt(raw_response, model, &options, "initial", cancel_rx.clone(), abort.clone())
            .await;
        match &first {
            IntegrityAttempt::Complete { bytes } => return bytes.clone(),
            IntegrityAttempt::TerminalStop { .. }
            | IntegrityAttempt::TerminalStopPartial { .. }
            | IntegrityAttempt::UpstreamError { .. } => {
                return self.integrity_failure_sse(&first);
            }
            IntegrityAttempt::InvalidTool { .. } if !options.retry_on_stall => {
                return encode_sse_error_bytes(
                    "invalid_kiro_tool_call",
                    &first.message().unwrap_or_default(),
                    first.diagnostics_json().as_ref(),
                );
            }
            _ => {}
        }

        let repair_kind = match first.kind() {
            "ellipsis" => Some("ellipsis"),
            "short_final" => Some("short_final"),
            "invalid_tool" => Some("tool"),
            _ => None,
        };
        let repair_body = match repair_kind {
            Some(kind) => append_repair_instruction(body, kind),
            None => body.clone(),
        };

        // Retry: BaseExecutor.prototype.execute.call(this, {...args, body:
        // repairBody, signal}) — loop base kiro tanpa transform/gate.
        let retry_result = self
            .execute_base_once(model, &repair_body, true, credentials, abort.clone())
            .await;
        let retry_response = match retry_result {
            Ok(resp) if resp.status().is_success() => resp,
            Ok(resp) => {
                // !ok: baca prefix error terbatas (asal: readResponsePrefix).
                let status = resp.status().as_u16();
                let cap = options.max_bytes.min(4096);
                let text = tokio::select! {
                    biased;
                    _ = wait_cancel(cancel_rx.clone()) => String::new(),
                    t = read_response_prefix_bounded(resp, cap, options.stall_timeout_ms) => t,
                };
                let msg = if text.is_empty() {
                    format!("Kiro integrity retry failed with HTTP {status}")
                } else {
                    text
                };
                return encode_sse_error_bytes(
                    "kiro_integrity_retry_upstream_error",
                    &msg,
                    Some(&json!({ "status": status })),
                );
            }
            Err(e) => {
                // JS: retry melempar -> readResponsePrefix(undefined) = "",
                // status fallback 502; pesan = prefix bila ada.
                let msg = if e.is_empty() {
                    "Kiro integrity retry failed with HTTP 502".to_string()
                } else {
                    e
                };
                return encode_sse_error_bytes(
                    "kiro_integrity_retry_upstream_error",
                    &msg,
                    Some(&json!({ "status": 502 })),
                );
            }
        };

        let second = self
            .read_recoverable_integrity_attempt(retry_response, model, &options, "retry", cancel_rx, abort)
            .await;
        match &second {
            IntegrityAttempt::Complete { bytes } => return bytes.clone(),
            IntegrityAttempt::TerminalStop { .. }
            | IntegrityAttempt::TerminalStopPartial { .. }
            | IntegrityAttempt::UpstreamError { .. } => {
                return self.integrity_failure_sse(&second);
            }
            _ => {}
        }
        let code = match second.kind() {
            "ellipsis" => "kiro_ellipsis_retry_failed",
            "short_final" => "kiro_short_final_retry_failed",
            "invalid_tool" => "kiro_tool_call_repair_retry_failed",
            _ => "kiro_missing_terminal_retry_failed",
        };
        let mut attempts: Vec<JsonValue> = Vec::new();
        if let Some(d) = first.diagnostics_json() {
            attempts.push(d);
        }
        if let Some(d) = second.diagnostics_json() {
            attempts.push(d);
        }
        let message = format!(
            "Kiro integrity validation failed after one bounded retry: {}",
            second.message().unwrap_or_else(|| second.kind().to_string())
        );
        encode_sse_error_bytes(
            code,
            &message,
            Some(&json!({ "attempts": attempts })),
        )
    }

    /// `integrityFailureSSE(attempt)`.
    fn integrity_failure_sse(&self, attempt: &IntegrityAttempt) -> Vec<u8> {
        let diagnostics = attempt.diagnostics_json();
        let disposition = diagnostics
            .as_ref()
            .and_then(|d| d.get("stop_disposition"))
            .and_then(JsonValue::as_str)
            .unwrap_or("");
        let provenance = diagnostics
            .as_ref()
            .and_then(|d| d.get("terminal_provenance"))
            .and_then(JsonValue::as_str)
            .unwrap_or("");
        let code = if provenance == "integrity_buffer_exceeded" {
            "kiro_integrity_buffer_exceeded"
        } else if matches!(attempt, IntegrityAttempt::UpstreamError { .. }) {
            "kiro_upstream_eventstream_error"
        } else if disposition == "terminal_refusal" {
            "kiro_terminal_refusal"
        } else if disposition == "terminal_incomplete" {
            "kiro_terminal_incomplete"
        } else {
            "kiro_unknown_stop_reason"
        };
        let message = attempt
            .message()
            .unwrap_or_else(|| "Kiro stream ended with a terminal failure".to_string());
        encode_sse_error_bytes(code, &message, diagnostics.as_ref())
    }

    /// `readRecoverableIntegrityAttempt(...)` — port 1:1 (tangani error
    /// transport sebagai `missing_terminal` dengan diagnostics tetap).
    async fn read_recoverable_integrity_attempt(
        &self,
        raw_response: reqwest::Response,
        model: &str,
        options: &IntegrityOptionsShared,
        attempt: &str,
        cancel_rx: watch::Receiver<bool>,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> IntegrityAttempt {
        match self
            .read_integrity_attempt(raw_response, model, options, attempt, cancel_rx, abort)
            .await
        {
            Ok(a) => a,
            Err(msg) => {
                let mut counts = HashMap::new();
                counts.insert("".to_string(), 0usize); // placeholder dihapus bawah
                counts.clear();
                IntegrityAttempt::MissingTerminal {
                    message: Some(msg),
                    diagnostics: IntegrityDiagnostics {
                        attempt: attempt.to_string(),
                        terminal_provenance: "transport_read_error".to_string(),
                        transport_state: "upstream_error".to_string(),
                        stop_reason: None,
                        stop_disposition: "terminal_incomplete".to_string(),
                        response_state: "no_semantic_output".to_string(),
                        event_counts: counts,
                        incomplete_frame_bytes: 0,
                    },
                }
            }
        }
    }

    /// `readIntegrityAttempt(rawResponse, model, options, attempt)` —
    /// port 1:1: transform, baca penuh dengan timeout ttft/stall per-chunk,
    /// batasi `maxBytes`, inspeksi SSE hasil transform, klasifikasikan.
    async fn read_integrity_attempt(
        &self,
        raw_response: reqwest::Response,
        model: &str,
        options: &IntegrityOptionsShared,
        attempt: &str,
        cancel_rx: watch::Receiver<bool>,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<IntegrityAttempt, String> {
        let slot = Arc::new(std::sync::Mutex::new(None));
        let max_tool_bytes = (options.max_bytes / 2).max(1);
        let upstream = raw_response.bytes_stream();
        let mut state = KiroSseState::new(upstream, model, Some(max_tool_bytes), None, slot.clone());
        state.abort = abort.clone();
        let mut chunks: Vec<Vec<u8>> = Vec::new();
        let mut total_bytes = 0usize;
        let mut saw_chunk = false;
        let mut output = InspectState::default();

        loop {
            if *cancel_rx.borrow() || is_aborted(&abort) {
                return Err("Request aborted".to_string());
            }
            let timeout_ms = if saw_chunk {
                options.stall_timeout_ms
            } else {
                options.ttft_timeout_ms
            };
            let phase = if saw_chunk {
                "stalled"
            } else {
                "timed out before first chunk"
            };
            let step = tokio::select! {
                biased;
                _ = wait_cancel(cancel_rx.clone()) => {
                    return Err("Request aborted".to_string());
                }
                r = tokio::time::timeout(Duration::from_millis(timeout_ms), state.next()) => r,
            };
            match step {
                Ok(Some(Ok(bytes))) => {
                    saw_chunk = true;
                    total_bytes += bytes.len();
                    if total_bytes > options.max_bytes {
                        // JS: reader.cancel lalu return { kind: "terminal_stop",
                        // diagnostics: { terminal_provenance: "integrity_buffer_exceeded" } }
                        // — diagnostics HANYA provenance (field lain undefined).
                        return Ok(IntegrityAttempt::TerminalStopPartial {
                            message: Some(format!(
                                "Kiro integrity buffer exceeded {} bytes",
                                options.max_bytes
                            )),
                        });
                    }
                    inspect_sse_chunk(&bytes, &mut output);
                    chunks.push(bytes.to_vec());
                }
                Ok(Some(Err(e))) => return Err(e),
                Ok(None) => break,
                Err(_) => {
                    return Err(format!("Kiro integrity validation {phase}"));
                }
            }
        }

        let diag_value = slot.lock().ok().and_then(|g| g.clone());
        let safe = safe_diagnostics(diag_value.as_ref(), attempt, &state);
        let disposition = safe.stop_disposition.clone();
        if disposition == "retryable_protocol_failure" {
            let kind = if safe.terminal_provenance == "invalid_tool_call" {
                IntegrityAttempt::InvalidTool {
                    message: output_error_message(&output),
                    diagnostics: safe,
                }
            } else {
                IntegrityAttempt::RetryableStop {
                    message: output_error_message(&output),
                    diagnostics: safe,
                }
            };
            return Ok(kind);
        }
        if matches!(
            disposition.as_str(),
            "terminal_incomplete" | "terminal_refusal" | "unknown_failure"
        ) {
            let attempt_kind = if safe.terminal_provenance == "upstream_eventstream_error" {
                IntegrityAttempt::UpstreamError {
                    message: output_error_message(&output),
                    diagnostics: safe,
                }
            } else if safe.terminal_provenance == "integrity_buffer_exceeded" {
                IntegrityAttempt::TerminalStop {
                    message: output_error_message(&output),
                    diagnostics: safe,
                }
            } else if matches!(
                safe.terminal_provenance.as_str(),
                "metadata_stop_reason" | "message_stop_event"
            ) {
                IntegrityAttempt::TerminalStop {
                    message: output_error_message(&output),
                    diagnostics: safe,
                }
            } else {
                IntegrityAttempt::MissingTerminal {
                    message: output_error_message(&output),
                    diagnostics: safe,
                }
            };
            return Ok(attempt_kind);
        }
        if output.error.is_some() {
            return Ok(IntegrityAttempt::MissingTerminal {
                message: output_error_message(&output),
                diagnostics: safe,
            });
        }
        if !output.has_tool_calls {
            if is_ellipsis_only(output.content.trim())
                || (output.content.trim().is_empty() && is_ellipsis_only(&output.reasoning))
            {
                return Ok(IntegrityAttempt::Ellipsis { diagnostics: safe });
            }
            if is_short_future_action(&output.content) {
                return Ok(IntegrityAttempt::ShortFinal { diagnostics: safe });
            }
        }
        Ok(IntegrityAttempt::Complete {
            bytes: concat_chunks(&chunks),
        })
    }
}

/// `transformEventStreamToSSE(response, model, options)` — port 1:1 ke
/// stream state [`KiroSseState`]. `options.toolSpecs` diabaikan persis
/// asal (hanya diteruskan, tidak dipakai transformer).
pub fn transform_event_stream_to_sse<S>(
    upstream: S,
    model: &str,
    max_tool_bytes: Option<usize>,
) -> KiroSseState<S>
where
    S: Stream<Item = Result<axum::body::Bytes, reqwest::Error>> + Send + Unpin + 'static,
{
    KiroSseState::new(
        upstream,
        model,
        max_tool_bytes,
        None,
        Arc::new(std::sync::Mutex::new(None)),
    )
}

/// Diagnostics aman dari slot terminal (`safeDiagnostics` asal).
fn safe_diagnostics(
    diag: Option<&JsonValue>,
    attempt: &str,
    state: &KiroSseState<impl Stream<Item = Result<axum::body::Bytes, reqwest::Error>>>,
) -> IntegrityDiagnostics {
    let get_str = |key: &str| -> Option<String> {
        diag.and_then(|d| d.get(key))
            .and_then(JsonValue::as_str)
            .map(str::to_string)
    };
    let mut counts: HashMap<String, usize> = HashMap::new();
    if let Some(obj) = diag.and_then(|d| d.get("event_counts")).and_then(JsonValue::as_object) {
        for (k, v) in obj {
            counts.insert(k.clone(), v.as_u64().unwrap_or(0) as usize);
        }
    }
    if counts.is_empty() {
        counts = state.event_counts.clone();
    }
    IntegrityDiagnostics {
        attempt: attempt.to_string(),
        terminal_provenance: get_str("terminal_provenance")
            .unwrap_or_else(|| "missing_terminal_diagnostics".to_string()),
        transport_state: get_str("transport_state").unwrap_or_else(|| "unknown".to_string()),
        stop_reason: get_str("stop_reason"),
        stop_disposition: get_str("stop_disposition")
            .unwrap_or_else(|| "terminal_incomplete".to_string()),
        response_state: get_str("response_state")
            .unwrap_or_else(|| "no_semantic_output".to_string()),
        event_counts: counts,
        incomplete_frame_bytes: diag
            .and_then(|d| d.get("incomplete_frame_bytes"))
            .and_then(JsonValue::as_u64)
            .unwrap_or(state.buffer.len() as u64) as usize,
    }
}

fn output_error_message(output: &InspectState) -> Option<String> {
    output
        .error
        .as_ref()
        .and_then(|e| e.get("message"))
        .and_then(JsonValue::as_str)
        .map(str::to_string)
}

/// Proses head SSE CreateResponse per baris `data:` via dep event fn
/// (parse gagal -> skip, padan JS `catch {}` per baris; DONE penutup
/// ditambahkan pemanggil sekali di EOF).
fn process_cr_head(state: &mut CreateResponseSseState, head: &str) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::new();
    for raw_line in head.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line).trim();
        if !line.starts_with("data:") {
            continue;
        }
        let data_str = line[5..].trim();
        if data_str.is_empty() || data_str == "[DONE]" {
            continue;
        }
        let Ok(parsed) = serde_json::from_str::<JsonValue>(data_str) else {
            continue;
        };
        let bytes = process_create_response_event(state, &parsed)?;
        out.extend_from_slice(&bytes);
    }
    Ok(out)
}

/// Tunggu watch cancel == true (padanan `AbortSignal` gate).
async fn wait_cancel(mut rx: watch::Receiver<bool>) {
    loop {
        if *rx.borrow() {
            return;
        }
        if rx.changed().await.is_err() {
            return;
        }
    }
}


/// Ekstrak service dari hostname `//{service}.{region}.amazonaws.com`
/// (padan regex asal `/\/\/([a-z]+)\.[a-z0-9-]+\.amazonaws\.com/`).
fn extract_service(url: &str) -> Option<&str> {
    let start = url.find("//")? + 2;
    let rest = &url[start..];
    let dot = rest.find('.')?;
    let service = &rest[..dot];
    if service.is_empty()
        || !service.bytes().all(|b| b.is_ascii_lowercase())
    {
        return None;
    }
    // Host berikutnya harus cocok pola region.amazonaws.com
    let after = &rest[dot + 1..];
    let host_end = after.find('/').unwrap_or(after.len());
    let host = &after[..host_end];
    let suffix = ".amazonaws.com";
    let region_part = host.strip_suffix(suffix)?;
    if region_part.is_empty()
        || !region_part
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return None;
    }
    Some(service)
}

/// Ganti region hostname (`{service}.{region}.amazonaws.com` ->
/// `{service}.{requested}.amazonaws.com`), pola regex asal.
fn replace_host_region(url: &str, region: &str) -> String {
    let Some(svc_start_rel) = url.find("//") else {
        return url.to_string();
    };
    let svc_start = svc_start_rel + 2;
    let rest = &url[svc_start..];
    let Some(dot1) = rest.find('.') else {
        return url.to_string();
    };
    let region_start_in_rest = dot1 + 1;
    let region_rest = &rest[region_start_in_rest..];
    let Some(region_end_rel) = region_rest.find(".amazonaws.com") else {
        return url.to_string();
    };
    let region_end = region_start_in_rest + region_end_rel;
    format!(
        "{}{}{}{}",
        &url[..svc_start],
        &rest[..region_start_in_rest],
        region,
        &rest[region_end..]
    )
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for KiroExecutor {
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
    "open-sse/executors/kiro.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_reason_normalization_and_disposition() {
        assert_eq!(
            normalize_stop_reason(Some(&json!("endTurn"))).as_deref(),
            Some("end_turn")
        );
        assert_eq!(
            normalize_stop_reason(Some(&json!("toolUse"))).as_deref(),
            Some("tool_use")
        );
        assert_eq!(
            normalize_stop_reason(Some(&json!("maxTokens"))).as_deref(),
            Some("max_tokens")
        );
        assert_eq!(
            normalize_stop_reason(Some(&json!("model_context_window_exceeded"))).as_deref(),
            Some("model_context_window_exceeded")
        );
        assert_eq!(normalize_stop_reason(None), None);
        assert_eq!(stop_disposition(Some("model_context_window_exceeded"), false), "terminal_incomplete");
        assert_eq!(stop_disposition(Some("max_tokens"), true), "terminal_incomplete");
        assert_eq!(stop_disposition(Some("max_tokens"), false), "length");
        assert_eq!(stop_disposition(None, false), "complete");
        assert_eq!(stop_disposition(Some("content_filter"), false), "terminal_refusal");
        // JS: severity(both end_turn/tool_use) == 1, tie -> current wins.
        assert_eq!(
            merge_stop_reason(Some("end_turn".into()), Some("tool_use".into())),
            Some("end_turn".to_string())
        );
        assert_eq!(
            merge_stop_reason(Some("end_turn".into()), Some("max_tokens".into())),
            Some("max_tokens".to_string())
        );
    }

    #[test]
    fn ellipsis_and_short_final_heuristics() {
        assert!(is_ellipsis_only("..."));
        assert!(is_ellipsis_only(" … "));
        assert!(!is_ellipsis_only(".."));
        // Inggris: janji aksi masa depan tanpa bukti -> short final.
        assert!(is_short_future_action("I'll check that next."));
        // Dengan klausa hasil -> bukan short final.
        assert!(!is_short_future_action("I'll check: status is green"));
        // Ada penantian user -> bukan short final.
        assert!(!is_short_future_action("I'll verify once you approve"));
        // Panjang wajar, bukan janji -> bukan.
        assert!(!is_short_future_action("The deployment completed successfully."));
        // Cina: janji lanjutan.
        assert!(is_short_future_action("我會再確認一次"));
    }

    #[test]
    fn service_region_extraction() {
        assert_eq!(
            extract_service("https://q.us-east-1.amazonaws.com/generateAssistantResponse"),
            Some("q")
        );
        assert_eq!(
            extract_service("https://codewhisperer.us-east-1.amazonaws.com/generateAssistantResponse"),
            Some("codewhisperer")
        );
        assert_eq!(extract_service("https://runtime.us-east-1.kiro.dev/x"), None);
        assert_eq!(
            replace_host_region(
                "https://q.us-east-1.amazonaws.com/generateAssistantResponse",
                "eu-central-1"
            ),
            "https://q.eu-central-1.amazonaws.com/generateAssistantResponse"
        );
    }

    #[test]
    fn ordered_urls_q_first_and_region_gate() {
        let exec = KiroExecutor::new();
        let creds_eu = json!({ "providerSpecificData": { "region": "eu-central-1" } });
        let urls = exec.get_ordered_base_urls(&creds_eu);
        assert!(urls[0].contains("://q.eu-central-1.amazonaws.com"), "{urls:?}");
        // codewhisperer hanya us-east-1 (di luar set eu) -> tidak diregionalkan.
        assert!(
            urls.iter().any(|u| u.contains("codewhisperer.us-east-1.amazonaws.com")),
            "{urls:?}"
        );
        assert!(urls.last().unwrap().contains("kiro.dev"), "{urls:?}");

        let creds_us = json!({ "providerSpecificData": { "region": "us-east-1" } });
        let urls_us = exec.get_ordered_base_urls(&creds_us);
        assert!(urls_us[0].contains("://q.us-east-1.amazonaws.com"), "{urls_us:?}");

        // Region tak dikenal tidak pernah masuk hostname.
        let creds_bad = json!({ "providerSpecificData": { "region": "evil-1" } });
        let urls_bad = exec.get_ordered_base_urls(&creds_bad);
        assert!(urls_bad.iter().all(|u| !u.contains("evil-1")), "{urls_bad:?}");
    }

    #[test]
    fn build_headers_auth_variants() {
        let exec = KiroExecutor::new();
        let url_q = "https://q.us-east-1.amazonaws.com/generateAssistantResponse";
        let url_cw = "https://codewhisperer.us-east-1.amazonaws.com/generateAssistantResponse";
        let creds = json!({
            "accessToken": "tok",
            "providerSpecificData": { "authMethod": "external_idp", "profileArn": "arn:x" }
        });
        let h = exec.build_headers(&creds, true, url_cw);
        assert_eq!(h.get("X-Amz-Target"), Some(KIRO_CODEWHISPERER_TARGET));
        assert_eq!(h.get("Authorization"), Some("Bearer tok"));
        assert_eq!(h.get("TokenType"), Some("EXTERNAL_IDP"));
        assert_eq!(h.get("x-amz-sso-bearer"), Some("tok"));
        assert_eq!(h.get("x-amzn-codewhisperer-profile-arn"), Some("arn:x"));

        let h_q = exec.build_headers(&creds, true, url_q);
        assert_eq!(h_q.get("X-Amz-Target"), None);

        let creds_key = json!({
            "accessToken": "keytok",
            "providerSpecificData": { "authMethod": "api_key" }
        });
        let hk = exec.build_headers(&creds_key, true, url_q);
        assert_eq!(hk.get("Authorization"), Some("Bearer keytok"));
        assert_eq!(hk.get("TokenType"), Some("API_KEY"));
    }

    #[test]
    fn repair_instruction_appends_to_user_turn_only() {
        let body = json!({
            "conversationState": {
                "currentMessage": { "userInputMessage": { "content": "hello" } }
            },
            "systemPrompt": "keep"
        });
        let out = append_repair_instruction(&body, "ellipsis");
        let content = out["conversationState"]["currentMessage"]["userInputMessage"]["content"]
            .as_str()
            .unwrap();
        assert!(content.starts_with("hello\n\nRetry the previous response because it ended with only an ellipsis."));
        assert!(out.get("systemPrompt").is_some());
    }

    #[test]
    fn sse_error_encoding_shape() {
        let bytes = encode_sse_error_bytes("custom_code", "boom", Some(&json!({ "a": 1 })));
        let text = String::from_utf8(bytes).unwrap();
        // serde_json Map tanpa preserve_order mengurutkan key abjad (code < details < message < type);
        // bentuk JSON setara JS, urutan byte berbeda (ponytail, lihat header modul utils/sse).
        assert!(text.starts_with("data: {\"error\":{\"code\":\"custom_code\",\"details\":{\"a\":1},\"message\":\"boom\",\"type\":\"upstream_error\"}}"));
        assert!(text.ends_with("data: [DONE]\n\n"));
    }
}
