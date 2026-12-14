//! port dari 9router `open-sse/rtk/index.js`.
//! RTK port: compress tool_result content in LLM request bodies
//! Applied in chatCore on the source-format body, before translateRequest.
//! Fail-open: panic apa pun ditangkap di lapisan `compressMessages` dan
//! mengembalikan None (stats null), menyisakan body utuh untuk error awal;
//! error tengah jalan membatalkan stats tetapi mutasi yang sudah terjadi
//! dipertahankan persis perilaku asal.

#![allow(dead_code)]

use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

use serde_json::Value;

use crate::open_sse_rtk::applyFilter::safeApplyFn;
use crate::open_sse_rtk::autodetect::autoDetectFilter;
use crate::open_sse_rtk::constants::{MIN_COMPRESS_SIZE, NORMALIZE_MIN_CHARS, RAW_CAP};

pub mod applyFilter;
pub mod autodetect;
pub mod caveman;
pub mod cavemanPrompts;
pub mod constants;
pub mod customPrompt;
pub mod filters {
    #[path = "buildOutput.rs"]
    pub mod buildOutput;
    #[path = "dedupLog.rs"]
    pub mod dedupLog;
    #[path = "find.rs"]
    pub mod find;
    #[path = "gitDiff.rs"]
    pub mod gitDiff;
    #[path = "gitLog.rs"]
    pub mod gitLog;
    #[path = "gitStatus.rs"]
    pub mod gitStatus;
    #[path = "goTest.rs"]
    pub mod goTest;
    #[path = "grep.rs"]
    pub mod grep;
    #[path = "ls.rs"]
    pub mod ls;
    #[path = "pytest.rs"]
    pub mod pytest;
    #[path = "readNumbered.rs"]
    pub mod readNumbered;
    #[path = "searchList.rs"]
    pub mod searchList;
    #[path = "smartTruncate.rs"]
    pub mod smartTruncate;
    #[path = "tree.rs"]
    pub mod tree;
}
pub mod headroom;
pub mod ponytail;
pub mod ponytailPrompt;
pub mod pxpipe;
pub mod registry;
pub mod systemInject;

pub use crate::open_sse_rtk::autodetect::FilterDef;

// Upstream normalize stage: remove bytes that were never displayed (ANSI
// styling, \r progress redraws, trailing blanks). Every transform is inert.
/// Padanan `RE_ANSI_CSI = /\x1b\[[0-?]*[ -/]*[@-~]/g` asal.
fn stripAnsiCsi(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            let mut j = i + 2;
            while j < bytes.len() && (0x30..=0x3f).contains(&bytes[j]) {
                j += 1;
            }
            while j < bytes.len() && (0x20..=0x2f).contains(&bytes[j]) {
                j += 1;
            }
            if j < bytes.len() && (0x40..=0x7e).contains(&bytes[j]) {
                i = j + 1;
                continue;
            }
        }
        let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

/// Padanan `RE_ANSI_OSC = /\x1b\][\s\S]*?(?:\x07|\x1b\\)/g` asal (non-greedy
/// hingga BEL atau ESC-backslash pertama).
fn stripAnsiOsc(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b']' {
            let mut j = i + 2;
            let mut terminated_at: Option<usize> = None;
            while j < bytes.len() {
                if bytes[j] == 0x07 {
                    terminated_at = Some(j + 1);
                    break;
                }
                if bytes[j] == 0x1b && j + 1 < bytes.len() && bytes[j + 1] == b'\\' {
                    terminated_at = Some(j + 2);
                    break;
                }
                j += 1;
            }
            if let Some(end) = terminated_at {
                i = end;
                continue;
            }
            // Tanpa terminator: regex global tidak cocok; salin ESC apa adanya.
        }
        let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

// Upstream exempts Read results from every lossy transform: changing the
// model's view of bytes on disk makes a later Edit's old_string miss.
const READ_TOOL_NAMES: &[&str] = &["read", "read_file", "readfile", "read_file_v2", "view", "view_file"];

fn isReadTool(name: &str) -> bool {
    READ_TOOL_NAMES.contains(&name.to_lowercase().as_str())
}

pub fn normalizeToolResult(text: &str) -> String {
    // JS: typeof check + length; di Rust input selalu string.
    if text.chars().count() < NORMALIZE_MIN_CHARS {
        return text.to_string();
    }

    let mut out = text.to_string();
    if out.contains('\x1b') {
        out = stripAnsiOsc(&out);
        out = stripAnsiCsi(&out);
    }
    out = out.split('\n').map(normalizeLine).collect::<Vec<_>>().join("\n");

    // Never hand back something longer than the original.
    if out.chars().count() < text.chars().count() { out } else { text.to_string() }
}

fn normalizeLine(line: &str) -> String {
    // A progress redraw is a line containing \r: only what follows the last \r
    // was ever displayed. CRLF's trailing \r is a line ending, not a redraw.
    let mut l = line.strip_suffix('\r').unwrap_or(line);
    if let Some(last_cr) = l.rfind('\r') {
        l = &l[last_cr + '\r'.len_utf8()..];
    }
    l.trim_end().to_string()
}

/// Statistik kompres — padanan `{ bytesBefore, bytesAfter, hits }` asal.
#[derive(Debug, Default, Clone)]
pub struct RtkStats {
    pub bytes_before: usize,
    pub bytes_after: usize,
    pub hits: Vec<RtkHit>,
}

#[derive(Debug, Clone)]
pub struct RtkHit {
    pub shape: &'static str,
    pub filter: String,
    pub saved: usize,
}

// Map tool_call / tool_use id → tool name so Read results can be exempted.
fn buildToolNameMap(items: &[Value]) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = HashMap::new();
    for msg in items {
        if msg.is_null() {
            continue;
        }
        if let Some(content) = msg.get("content").and_then(Value::as_array) {
            for block in content {
                if block.get("type").and_then(Value::as_str) == Some("tool_use") {
                    if let (Some(id), Some(name)) = (block.get("id").and_then(Value::as_str), block.get("name").and_then(Value::as_str)) {
                        map.insert(id.to_string(), name.to_string());
                    }
                }
            }
        }
        if let Some(tool_calls) = msg.get("tool_calls").and_then(Value::as_array) {
            for tc in tool_calls {
                if let (Some(id), Some(name)) = (
                    tc.get("id").and_then(Value::as_str),
                    tc.get("function").and_then(|f| f.get("name")).and_then(Value::as_str),
                ) {
                    map.insert(id.to_string(), name.to_string());
                }
            }
        }
        if msg.get("type").and_then(Value::as_str) == Some("function_call") {
            if let (Some(call_id), Some(name)) = (msg.get("call_id").and_then(Value::as_str), msg.get("name").and_then(Value::as_str)) {
                map.insert(call_id.to_string(), name.to_string());
            }
        }
    }
    map
}

// Compress tool_result content in-place. Returns stats or null if disabled/failed.
pub fn compressMessages(body: &mut Value, enabled: bool) -> Option<RtkStats> {
    if !enabled {
        return None;
    }
    if body.is_null() {
        return None;
    }

    // Kiro format: conversationState.history + conversationState.currentMessage
    if body.get("conversationState").is_some_and(|v| !v.is_null()) {
        return compressKiroFormat(body, enabled);
    }

    // Support both OpenAI/Claude "messages" and OpenAI Responses "input"
    let has_messages = body.get("messages").is_some_and(Value::is_array);
    let has_input = body.get("input").is_some_and(Value::is_array);
    if !has_messages && !has_input {
        return None;
    }
    let key = if has_messages { "messages" } else { "input" };

    // Snapshot untuk tool-name map, lalu proses in-place pada body yang sama
    // (mutasi dipertahankan seperti objek JS asal).
    let items_snapshot: Vec<Value> = body.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
    let tool_names = buildToolNameMap(&items_snapshot);

    let body_ptr = body as *mut Value;
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut stats = RtkStats::default();
        // SAFETY: single-threaded; panic ditangkap di bawah (fail-open asal).
        let body = unsafe { &mut *body_ptr };
        let items_len = body.get(key).and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
        for i in 0..items_len {
            let Some(msg) = body.get_mut(key).and_then(Value::as_array_mut).and_then(|a| a.get_mut(i)) else {
                continue;
            };
            if msg.is_null() {
                continue;
            }

            // Shape 4: OpenAI Responses — top-level { type:"function_call_output", output: string | [{type:"input_text", text}] }
            if msg.get("type").and_then(Value::as_str) == Some("function_call_output") {
                let tool_name: Option<String> = msg.get("call_id").and_then(Value::as_str).and_then(|id| tool_names.get(id)).cloned();
                if let Some(output) = msg.get("output").and_then(Value::as_str).map(str::to_string) {
                    let compressed = compressText(&output, &mut stats, "openai-responses-string", tool_name.as_deref());
                    if let Some(obj) = msg.as_object_mut() {
                        obj.insert("output".to_string(), Value::String(compressed));
                    }
                } else if msg.get("output").is_some_and(Value::is_array) {
                    let parts_len = msg.get("output").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
                    for k in 0..parts_len {
                        let part = msg
                            .get_mut("output")
                            .and_then(Value::as_array_mut)
                            .and_then(|a| a.get_mut(k));
                        let Some(part) = part else { continue };
                        if part.get("type").and_then(Value::as_str) == Some("input_text") {
                            if let Some(text) = part.get("text").and_then(Value::as_str).map(str::to_string) {
                                let compressed = compressText(&text, &mut stats, "openai-responses-array", tool_name.as_deref());
                                if let Some(obj) = part.as_object_mut() {
                                    obj.insert("text".to_string(), Value::String(compressed));
                                }
                            }
                        }
                    }
                }
                continue;
            }

            // Shape 1: OpenAI tool message — { role:"tool", content: "string" }
            if msg.get("role").and_then(Value::as_str) == Some("tool")
                && msg.get("content").is_some_and(Value::is_string)
            {
                let content = msg.get("content").and_then(Value::as_str).unwrap_or("").to_string();
                let tool_name: Option<String> = msg.get("tool_call_id").and_then(Value::as_str).and_then(|id| tool_names.get(id)).cloned();
                let compressed = compressText(&content, &mut stats, "openai-tool", tool_name.as_deref());
                if let Some(obj) = msg.as_object_mut() {
                    obj.insert("content".to_string(), Value::String(compressed));
                }
                continue;
            }

            let has_content_array = msg.get("content").is_some_and(Value::is_array);
            if !has_content_array {
                continue;
            }

            // Shape 1b: OpenAI tool message — { role:"tool", content:[{type:"text", text:"..."}] }
            if msg.get("role").and_then(Value::as_str) == Some("tool") {
                let tool_name: Option<String> = msg.get("tool_call_id").and_then(Value::as_str).and_then(|id| tool_names.get(id)).cloned();
                let content_len = msg.get("content").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
                for k in 0..content_len {
                    let part = msg.get_mut("content").and_then(Value::as_array_mut).and_then(|a| a.get_mut(k));
                    let Some(part) = part else { continue };
                    if part.get("type").and_then(Value::as_str) == Some("text") {
                        if let Some(text) = part.get("text").and_then(Value::as_str).map(str::to_string) {
                            let compressed = compressText(&text, &mut stats, "openai-tool-array", tool_name.as_deref());
                            if let Some(obj) = part.as_object_mut() {
                                obj.insert("text".to_string(), Value::String(compressed));
                            }
                        }
                    }
                }
                continue;
            }

            // Shape 2/3: blocks array with tool_result entries
            let content_len = msg.get("content").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
            for j in 0..content_len {
                let block = msg.get_mut("content").and_then(Value::as_array_mut).and_then(|a| a.get_mut(j));
                let Some(block) = block else { continue };
                if block.get("type").and_then(Value::as_str) != Some("tool_result") {
                    continue;
                }
                if block.get("is_error").and_then(Value::as_bool) == Some(true) {
                    continue; // preserve error traces
                }

                let tool_name: Option<String> = block
                    .get("tool_use_id")
                    .and_then(Value::as_str)
                    .and_then(|id| tool_names.get(id))
                    .cloned();
                if let Some(content) = block.get("content").and_then(Value::as_str).map(str::to_string) {
                    // Shape 2: claude string form
                    let compressed = compressText(&content, &mut stats, "claude-string", tool_name.as_deref());
                    if let Some(obj) = block.as_object_mut() {
                        obj.insert("content".to_string(), Value::String(compressed));
                    }
                } else if block.get("content").is_some_and(Value::is_array) {
                    // Shape 3: claude array form — compress each text part
                    let inner_len = block.get("content").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
                    for k in 0..inner_len {
                        let part = block.get_mut("content").and_then(Value::as_array_mut).and_then(|a| a.get_mut(k));
                        let Some(part) = part else { continue };
                        if part.get("type").and_then(Value::as_str) == Some("text") {
                            if let Some(text) = part.get("text").and_then(Value::as_str).map(str::to_string) {
                                let compressed = compressText(&text, &mut stats, "claude-array", tool_name.as_deref());
                                if let Some(obj) = part.as_object_mut() {
                                    obj.insert("text".to_string(), Value::String(compressed));
                                }
                            }
                        }
                    }
                }
            }
        }
        stats
    }));

    match result {
        Ok(stats) => Some(stats),
        Err(_) => {
            eprintln!("[RTK] compressMessages error: panic caught (fail-open)");
            None
        }
    }
}

// Compress Kiro format: conversationState.history[].userInputMessage.userInputMessageContext.toolResults[].content[].text
fn compressKiroFormat(body: &mut Value, _enabled: bool) -> Option<RtkStats> {
    let body_ptr = body as *mut Value;
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut stats = RtkStats::default();
        // SAFETY: single-threaded; panic ditangkap di bawah (fail-open asal).
        let body = unsafe { &mut *body_ptr };
        let history_snapshot: Vec<Value> = body
            .get("conversationState")
            .and_then(|cs| cs.get("history"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut all_messages: Vec<Value> = history_snapshot;
        if let Some(current) = body.get("conversationState").and_then(|cs| cs.get("currentMessage")).filter(|v| !v.is_null()) {
            all_messages.push(current.clone());
        }

        let tool_names = buildKiroToolNameMap(&all_messages);
        let history_len = body
            .get("conversationState")
            .and_then(|cs| cs.get("history"))
            .and_then(Value::as_array)
            .map(|a| a.len())
            .unwrap_or(0);
        let has_current = body
            .get("conversationState")
            .and_then(|cs| cs.get("currentMessage"))
            .is_some_and(|v| !v.is_null());

        // Indeks gabungan: 0..history_len dari history, +1 currentMessage bila ada.
        let total = history_len + usize::from(has_current);
        for idx in 0..total {
            let container_key = if idx < history_len { Some(("history", idx)) } else { None };
            let tool_results_len = {
                let msg: Option<&Value> = match container_key {
                    Some((_, i)) => body
                        .get("conversationState")
                        .and_then(|cs| cs.get("history"))
                        .and_then(Value::as_array)
                        .and_then(|a| a.get(i)),
                    None => body
                        .get("conversationState")
                        .and_then(|cs| cs.get("currentMessage")),
                };
                let Some(msg) = msg else { continue };
                msg.get("userInputMessage")
                    .and_then(|u| u.get("userInputMessageContext"))
                    .and_then(|c| c.get("toolResults"))
                    .and_then(Value::as_array)
                    .map(|a| a.len())
                    .unwrap_or(0)
            };
            if tool_results_len == 0 {
                continue;
            }
            for tr_idx in 0..tool_results_len {
                // status === "error" → skip (preserve error traces)
                let is_error = {
                    let msg: Option<&Value> = match container_key {
                        Some((_, i)) => body
                            .get("conversationState")
                            .and_then(|cs| cs.get("history"))
                            .and_then(Value::as_array)
                            .and_then(|a| a.get(i)),
                        None => body.get("conversationState").and_then(|cs| cs.get("currentMessage")),
                    };
                    msg.and_then(|m| m.get("userInputMessage"))
                        .and_then(|u| u.get("userInputMessageContext"))
                        .and_then(|c| c.get("toolResults"))
                        .and_then(Value::as_array)
                        .and_then(|a| a.get(tr_idx))
                        .and_then(|tr| tr.get("status"))
                        .and_then(Value::as_str)
                        == Some("error")
                };
                if is_error {
                    continue;
                }
                let tool_use_id: Option<String> = {
                    let msg: Option<&Value> = match container_key {
                        Some((_, i)) => body
                            .get("conversationState")
                            .and_then(|cs| cs.get("history"))
                            .and_then(Value::as_array)
                            .and_then(|a| a.get(i)),
                        None => body.get("conversationState").and_then(|cs| cs.get("currentMessage")),
                    };
                    msg.and_then(|m| m.get("userInputMessage"))
                        .and_then(|u| u.get("userInputMessageContext"))
                        .and_then(|c| c.get("toolResults"))
                        .and_then(Value::as_array)
                        .and_then(|a| a.get(tr_idx))
                        .and_then(|tr| tr.get("toolUseId"))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                };
                let tool_name: Option<String> = tool_use_id.as_deref().and_then(|id| tool_names.get(id)).cloned();

                let content_len = {
                    let msg: Option<&Value> = match container_key {
                        Some((_, i)) => body
                            .get("conversationState")
                            .and_then(|cs| cs.get("history"))
                            .and_then(Value::as_array)
                            .and_then(|a| a.get(i)),
                        None => body.get("conversationState").and_then(|cs| cs.get("currentMessage")),
                    };
                    msg.and_then(|m| m.get("userInputMessage"))
                        .and_then(|u| u.get("userInputMessageContext"))
                        .and_then(|c| c.get("toolResults"))
                        .and_then(Value::as_array)
                        .and_then(|a| a.get(tr_idx))
                        .and_then(|tr| tr.get("content"))
                        .and_then(Value::as_array)
                        .map(|a| a.len())
                        .unwrap_or(0)
                };
                for part_idx in 0..content_len {
                    let msg: Option<&mut Value> = match container_key {
                        Some((_, i)) => body
                            .get_mut("conversationState")
                            .and_then(|cs| cs.get_mut("history"))
                            .and_then(Value::as_array_mut)
                            .and_then(|a| a.get_mut(i)),
                        None => body
                            .get_mut("conversationState")
                            .and_then(|cs| cs.get_mut("currentMessage")),
                    };
                    let Some(msg) = msg else { continue };
                    let Some(part) = msg
                        .get_mut("userInputMessage")
                        .and_then(|u| u.get_mut("userInputMessageContext"))
                        .and_then(|c| c.get_mut("toolResults"))
                        .and_then(Value::as_array_mut)
                        .and_then(|a| a.get_mut(tr_idx))
                        .and_then(|tr| tr.get_mut("content"))
                        .and_then(Value::as_array_mut)
                        .and_then(|a| a.get_mut(part_idx))
                    else {
                        continue;
                    };
                    if let Some(text) = part.get("text").and_then(Value::as_str).map(str::to_string) {
                        let compressed = compressText(&text, &mut stats, "kiro-tool-result", tool_name.as_deref());
                        if let Some(obj) = part.as_object_mut() {
                            obj.insert("text".to_string(), Value::String(compressed));
                        }
                    }
                }
            }
        }
        stats
    }));

    match result {
        Ok(stats) => Some(stats),
        Err(_) => {
            eprintln!("[RTK] compressKiroFormat error: panic caught (fail-open)");
            None
        }
    }
}

fn buildKiroToolNameMap(messages: &[Value]) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = HashMap::new();
    for msg in messages {
        let Some(uses) = msg
            .get("assistantResponseMessage")
            .and_then(|a| a.get("toolUses"))
            .and_then(Value::as_array)
        else {
            continue;
        };
        for use_tool in uses {
            if let (Some(id), Some(name)) = (
                use_tool.get("toolUseId").and_then(Value::as_str),
                use_tool.get("name").and_then(Value::as_str),
            ) {
                map.insert(id.to_string(), name.to_string());
            }
        }
    }
    map
}

fn charLen(s: &str) -> usize {
    s.chars().count()
}

fn compressText(text: &str, stats: &mut RtkStats, shape: &'static str, tool_name: Option<&str>) -> String {
    let bytes_in = charLen(text);
    stats.bytes_before += bytes_in;

    if bytes_in < MIN_COMPRESS_SIZE || bytes_in > RAW_CAP {
        stats.bytes_after += bytes_in;
        return text.to_string();
    }

    // Never rewrite file contents the model may quote back in a later Edit.
    if let Some(name) = tool_name {
        if isReadTool(name) {
            stats.bytes_after += bytes_in;
            return text.to_string();
        }
    }

    // Normalise only when the tool is known and is not a Read; an unknown tool
    // could be a reader under another name.
    let base = match tool_name {
        Some(_) => normalizeToolResult(text),
        None => text.to_string(),
    };
    let detected = autoDetectFilter(&base);
    let mut out = match detected {
        Some(f) => safeApplyFn(Some(f.apply), f.name, &base),
        None => base.clone(),
    };

    // A filter that saves nothing must not discard the normalisation.
    if out.is_empty() || charLen(&out) >= bytes_in {
        out = base.clone();
    }
    if out.is_empty() || charLen(&out) >= bytes_in {
        stats.bytes_after += bytes_in;
        return text.to_string();
    }

    stats.bytes_after += charLen(&out);
    let filter_label = match detected {
        Some(f) if out != base => f.name.to_string(),
        _ => "normalize".to_string(),
    };
    stats.hits.push(RtkHit {
        shape,
        filter: filter_label,
        saved: bytes_in - charLen(&out),
    });
    out
}

// Convenience: format a log line from stats
pub fn formatRtkLog(stats: &RtkStats) -> Option<String> {
    if stats.hits.is_empty() {
        return None;
    }
    let saved = stats.bytes_before as i64 - stats.bytes_after as i64;
    let pct: String = if stats.bytes_before > 0 {
        format!("{:.1}", saved as f64 / stats.bytes_before as f64 * 100.0)
    } else {
        "0".to_string()
    };
    let mut filters: Vec<&str> = Vec::new();
    for h in &stats.hits {
        if !filters.contains(&h.filter.as_str()) {
            filters.push(h.filter.as_str());
        }
    }
    Some(format!(
        "[RTK] saved {}B / {}B ({}%) via [{}] hits={}",
        saved,
        stats.bytes_before,
        pct,
        filters.join(","),
        stats.hits.len()
    ))
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use super::*;

    fn dup_log_block() -> String {
        // >= 500 char, dedup-log menyusut.
        let mut s = String::new();
        for _ in 0..100 {
            s.push_str("same line here\n");
        }
        s
    }

    #[test]
    fn disabled_returns_none() {
        let mut body = json!({"messages": []});
        assert!(compressMessages(&mut body, false).is_none());
    }

    #[test]
    fn openai_tool_string_compressed() {
        let raw = dup_log_block();
        let mut body = json!({
            "messages": [
                {"role": "assistant", "tool_calls": [{"id": "c1", "function": {"name": "bash"}}]},
                {"role": "tool", "tool_call_id": "c1", "content": raw},
            ]
        });
        let stats = compressMessages(&mut body, true).expect("stats");
        assert!(stats.bytes_after < stats.bytes_before, "{:?}", stats);
        let content = body["messages"][1]["content"].as_str().unwrap();
        assert!(content.len() < raw.len());
        assert!(content.contains("duplicate lines"), "{}", content);
    }

    #[test]
    fn claude_error_tool_result_skipped() {
        let raw = dup_log_block();
        let mut body = json!({
            "messages": [
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "t1", "is_error": true, "content": raw},
                ]},
            ]
        });
        let stats = compressMessages(&mut body, true).expect("stats");
        assert_eq!(stats.bytes_after, stats.bytes_before);
        assert_eq!(body["messages"][0]["content"][0]["content"].as_str().unwrap(), raw.as_str());
    }

    #[test]
    fn claude_string_form_compressed() {
        let raw = dup_log_block();
        let mut body = json!({
            "messages": [
                {"role": "assistant", "content": [
                    {"type": "tool_use", "id": "t1", "name": "bash", "input": {}},
                ]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "t1", "content": raw},
                ]},
            ]
        });
        let stats = compressMessages(&mut body, true).expect("stats");
        assert!(stats.bytes_after < stats.bytes_before);
        let content = body["messages"][1]["content"][0]["content"].as_str().unwrap();
        assert!(content.contains("duplicate lines"));
    }

    #[test]
    fn read_tool_exempt() {
        let raw = dup_log_block();
        let mut body = json!({
            "messages": [
                {"role": "assistant", "content": [
                    {"type": "tool_use", "id": "t1", "name": "read_file", "input": {}},
                ]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "t1", "content": raw},
                ]},
            ]
        });
        let stats = compressMessages(&mut body, true).expect("stats");
        assert_eq!(stats.bytes_after, stats.bytes_before);
        assert_eq!(body["messages"][1]["content"][0]["content"].as_str().unwrap(), raw.as_str());
    }

    #[test]
    fn tiny_input_passthrough() {
        let mut body = json!({
            "messages": [{"role": "tool", "tool_call_id": "x", "content": "tiny"}]
        });
        let stats = compressMessages(&mut body, true).expect("stats");
        assert_eq!(stats.bytes_before, 4);
        assert_eq!(body["messages"][0]["content"], "tiny");
    }

    #[test]
    fn kiro_error_status_skipped() {
        let raw = dup_log_block();
        let mut body = json!({
            "conversationState": {
                "history": [{
                    "userInputMessage": {
                        "userInputMessageContext": {
                            "toolResults": [{"toolUseId": "k1", "status": "error", "content": [{"text": raw}]}]
                        }
                    }
                }]
            }
        });
        let stats = compressMessages(&mut body, true).expect("stats");
        assert_eq!(stats.bytes_after, stats.bytes_before);
    }

    #[test]
    fn normalize_strips_ansi_and_redraws() {
        let mut text = String::from("\x1b[31mRED\x1b[0m");
        text.push_str(&"x".repeat(500));
        text.push_str("progress\rfinal");
        let out = normalizeToolResult(&text);
        assert!(!out.contains('\x1b'), "{:?}", out);
        assert!(!out.contains("progress"), "{}", out);
        assert!(out.contains("final"), "{}", out);
    }

    #[test]
    fn normalize_below_floor_unchanged() {
        let text = "short \x1b[31m";
        assert_eq!(normalizeToolResult(text), text);
    }

    #[test]
    fn format_log_none_without_hits() {
        assert!(formatRtkLog(&RtkStats::default()).is_none());
    }
}
