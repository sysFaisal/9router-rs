//! ponytail: port dari 9router `open-sse/services/emptyFailover.js`
//!
//! ponytail: `peek_stream_for_content`/`reconstruct_stream` JS membaca
//! `ReadableStream` web (async getReader). Di Rust body streaming adalah
//! `bytes::Bytes`/`String` yang sudah ter-buffer pemanggil; fungsi di sini
//! mempertahankan signature keputusan + head bytes sebagai `Vec<Vec<u8>>` seam
//! untuk pemanggil stream nyata (reqwest `Body` -> chunk iterator). Logika
//! scan/inspeksi (murni, sinkron) diport 1:1 penuh.

use crate::open_sse_translator::concerns_finish_reason::to_open_ai_finish;
use crate::open_sse_translator::schema::blocks::{CLAUDE_BLOCK, RESPONSES_ITEM};
use crate::open_sse_translator::schema::finish_reasons::{
    OPENAI_FINISH, NO_RETRY_EMPTY_FINISH, RESPONSES_INCOMPLETE_REASON, RESPONSES_STATUS,
};
use crate::open_sse_translator::schema::stream_events::{
    CLAUDE_DELTA, CLAUDE_EVENT, RESPONSES_EVENT, RESPONSES_EVENT_PREFIX,
};
use crate::open_sse_translator::FORMATS;
use crate::open_sse_utils_stream_helpers::parse_sse_line;
use serde_json::Value;

pub fn empty_peek_deadline_ms() -> u64 {
    const DEFAULT_MS: u64 = 45 * 1000;
    match std::env::var("EMPTY_PEEK_DEADLINE_MS") {
        Ok(raw) if !raw.is_empty() => raw
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|n| *n > 0)
            .map(|n| n as u64)
            .unwrap_or(DEFAULT_MS),
        _ => DEFAULT_MS,
    }
}

/// OpenAI chat content test.
pub fn delta_has_client_content(delta: Option<&Value>) -> bool {
    let Some(delta) = delta else { return false };
    if !delta.is_object() && !delta.is_array() {
        return false;
    }
    let c = delta.get("content");
    if let Some(s) = c.and_then(|v| v.as_str()) {
        if !s.is_empty() {
            return true;
        }
    }
    if let Some(arr) = c.and_then(|v| v.as_array()) {
        if !arr.is_empty() {
            return true;
        }
    }
    if let Some(tc) = delta.get("tool_calls").and_then(|v| v.as_array()) {
        if !tc.is_empty() {
            return true;
        }
    }
    if let Some(s) = delta.get("output_text").and_then(|v| v.as_str()) {
        if !s.is_empty() {
            return true;
        }
    }
    false
}

fn non_empty_string(s: Option<&str>) -> bool {
    s.map(|s| !s.is_empty()).unwrap_or(false)
}

#[derive(Debug, Clone, PartialEq)]
pub struct InspectResult {
    pub content: bool,
    pub finish_reason: Option<String>,
}

fn inspect_claude_event(obj: &Value) -> InspectResult {
    let mut content = false;
    let mut finish_reason = None;
    let typ = obj.get("type").and_then(|v| v.as_str());
    if typ == Some(CLAUDE_EVENT::CONTENT_BLOCK_DELTA) {
        let d = obj.get("delta").cloned().unwrap_or(Value::Null);
        let d_obj = d.as_object();
        if let Some(d_obj) = d_obj {
            let dtype = d_obj.get("type").and_then(|v| v.as_str());
            if dtype == Some(CLAUDE_DELTA::TEXT)
                && non_empty_string(d_obj.get("text").and_then(|v| v.as_str()))
            {
                content = true;
            }
            if dtype == Some(CLAUDE_DELTA::INPUT_JSON)
                && non_empty_string(d_obj.get("partial_json").and_then(|v| v.as_str()))
            {
                content = true;
            }
        }
    } else if typ == Some(CLAUDE_EVENT::CONTENT_BLOCK_START) {
        let b = obj.get("content_block").cloned().unwrap_or(Value::Null);
        if let Some(b_obj) = b.as_object() {
            let btype = b_obj.get("type").and_then(|v| v.as_str());
            if btype == Some(CLAUDE_BLOCK::TOOL_USE) {
                content = true;
            }
            if btype == Some(CLAUDE_BLOCK::TEXT)
                && non_empty_string(b_obj.get("text").and_then(|v| v.as_str()))
            {
                content = true;
            }
        }
    } else if typ == Some(CLAUDE_EVENT::MESSAGE_DELTA) {
        if let Some(stop_reason) = obj
            .get("delta")
            .and_then(|d| d.get("stop_reason"))
            .and_then(|v| v.as_str())
        {
            finish_reason = Some(to_open_ai_finish(Some(stop_reason), FORMATS::CLAUDE));
        }
    }
    InspectResult { content, finish_reason }
}

fn inspect_responses_event(obj: &Value) -> InspectResult {
    let mut content = false;
    let mut finish_reason: Option<String> = None;
    match obj.get("type").and_then(|v| v.as_str()) {
        Some(RESPONSES_EVENT::OUTPUT_TEXT_DELTA)
        | Some(RESPONSES_EVENT::FUNCTION_CALL_ARGUMENTS_DELTA)
        | Some(RESPONSES_EVENT::CUSTOM_TOOL_CALL_INPUT_DELTA) => {
            content = non_empty_string(obj.get("delta").and_then(|v| v.as_str()));
        }
        Some(RESPONSES_EVENT::OUTPUT_TEXT_DONE) => {
            content = non_empty_string(obj.get("text").and_then(|v| v.as_str()));
        }
        Some(RESPONSES_EVENT::OUTPUT_ITEM_ADDED) | Some(RESPONSES_EVENT::OUTPUT_ITEM_DONE) => {
            let item_type = obj.get("item").and_then(|i| i.get("type")).and_then(|v| v.as_str());
            content = matches!(
                item_type,
                Some(RESPONSES_ITEM::FUNCTION_CALL) | Some(RESPONSES_ITEM::CUSTOM_TOOL_CALL)
            );
        }
        Some(RESPONSES_EVENT::COMPLETED) => {
            finish_reason = Some(OPENAI_FINISH::STOP.to_string());
        }
        Some(RESPONSES_EVENT::INCOMPLETE) => {
            let reason = obj
                .get("response")
                .and_then(|r| r.get("incomplete_details"))
                .and_then(|d| d.get("reason"))
                .and_then(|v| v.as_str());
            finish_reason = Some(match reason {
                Some(RESPONSES_INCOMPLETE_REASON::CONTENT_FILTER) => {
                    OPENAI_FINISH::CONTENT_FILTER.to_string()
                }
                Some(RESPONSES_INCOMPLETE_REASON::MAX_OUTPUT_TOKENS) => {
                    OPENAI_FINISH::LENGTH.to_string()
                }
                _ => RESPONSES_STATUS::INCOMPLETE.to_string(),
            });
        }
        Some(RESPONSES_EVENT::FAILED) => {
            finish_reason = Some(RESPONSES_STATUS::FAILED.to_string());
        }
        _ => {}
    }
    InspectResult { content, finish_reason }
}

/// Inspect one complete client-format SSE line. Non-data lines and "[DONE]" carry nothing.
pub fn inspect_sse_line(line: &str) -> InspectResult {
    let trimmed = line.trim_start();
    let Some(parsed) = parse_sse_line(trimmed, None) else {
        return InspectResult { content: false, finish_reason: None };
    };
    if parsed.get("done").is_some() {
        return InspectResult { content: false, finish_reason: None };
    }
    let has_choices_array = parsed.get("choices").map(|v| v.is_array()).unwrap_or(false);
    if let Some(typ) = parsed.get("type").and_then(|v| v.as_str()) {
        if !has_choices_array {
            if typ.starts_with(RESPONSES_EVENT_PREFIX) {
                return inspect_responses_event(&parsed);
            } else {
                return inspect_claude_event(&parsed);
            }
        }
    }
    let mut content = false;
    let mut finish_reason: Option<String> = None;
    if let Some(choices) = parsed.get("choices").and_then(|v| v.as_array()) {
        for choice in choices {
            let delta_msg = choice.get("delta").or_else(|| choice.get("message"));
            if delta_has_client_content(delta_msg) {
                content = true;
            }
            if let Some(fr) = choice.get("finish_reason") {
                if let Some(s) = fr.as_str() {
                    if !s.is_empty() {
                        finish_reason = Some(s.to_string());
                    }
                } else if !fr.is_null() {
                    finish_reason = Some(fr.to_string());
                }
            }
        }
    }
    InspectResult { content, finish_reason }
}

#[derive(Debug, Clone)]
pub struct SseScanState {
    pub saw_content: bool,
    pub finish_reason: Option<String>,
    pub pending: String,
}

impl Default for SseScanState {
    fn default() -> Self {
        Self { saw_content: false, finish_reason: None, pending: String::new() }
    }
}

/// Scan COMPLETE lines of decoded SSE buffer; trailing fragment returned in `pending`.
pub fn scan_sse_buffer<'s>(text: &str, state: &'s mut SseScanState) -> &'s mut SseScanState {
    let mut lines: Vec<&str> = text.split('\n').collect();
    state.pending = lines.pop().unwrap_or("").to_string();
    for line in lines {
        let info = inspect_sse_line(line);
        if info.content {
            state.saw_content = true;
        }
        if info.finish_reason.is_some() {
            state.finish_reason = info.finish_reason;
        }
    }
    state
}

/// True when a finished, content-less stream should NOT be retried.
pub fn is_no_retry_finish(finish_reason: Option<&str>) -> bool {
    let Some(fr) = finish_reason else { return false };
    if fr.is_empty() {
        return false;
    }
    NO_RETRY_EMPTY_FINISH
        .iter()
        .any(|f| f.eq_ignore_ascii_case(fr))
}

/// Seam result for `peekStreamForContent` (JS ReadableStream reader).
#[derive(Debug, Clone)]
pub struct PeekResult {
    pub outcome: &'static str, // "content" | "empty"
    pub timed_out: bool,
    pub head: Vec<Vec<u8>>,
    pub finish_reason: Option<String>,
    pub error: Option<String>,
}

/// Peek a buffered/chunked SSE body: scan chunks until first content frame,
/// end of chunks, or deadline. `chunks` adalah seam pembaca stream pemanggil;
/// deadline diukur terhadap akumulasi waktu baca bila pemanggil memberi
/// `elapsed_ms_per_chunk`, selain itu deadline hanya menandai timedOut saat
/// batas terlampaui berdasarkan `read_elapsed_ms` kumulatif yang diteruskan.
/// ponytail: pemanggil reqwest streaming memberi chunk + elapsed nyata; versi
/// sinkron ini selalu mengembalikan `head` semua chunk yang terbaca sampai
/// keputusan, dan pemanggil mereplay head lalu melanjutkan reader sisanya
/// (lihat `reconstruct_stream`).
pub fn peek_stream_for_content(
    chunks: &[Vec<u8>],
    deadline_ms: Option<u64>,
    elapsed_ms_per_chunk: &[u64],
) -> PeekResult {
    let valid_deadline = deadline_ms
        .filter(|d| *d > 0)
        .unwrap_or_else(empty_peek_deadline_ms);
    let mut state = SseScanState::default();
    let mut text_buf = String::new();
    let mut head: Vec<Vec<u8>> = Vec::new();
    let mut elapsed: u64 = 0;
    for (idx, chunk) in chunks.iter().enumerate() {
        elapsed = elapsed.saturating_add(elapsed_ms_per_chunk.get(idx).copied().unwrap_or(0));
        if elapsed > valid_deadline {
            return PeekResult {
                outcome: "content",
                timed_out: true,
                head,
                finish_reason: state.finish_reason.clone(),
                error: None,
            };
        }
        head.push(chunk.clone());
        text_buf.push_str(&String::from_utf8_lossy(chunk));
        scan_sse_buffer(&text_buf.clone(), &mut state);
        text_buf = state.pending.clone();
        if state.saw_content {
            return PeekResult {
                outcome: "content",
                timed_out: false,
                head,
                finish_reason: state.finish_reason.clone(),
                error: None,
            };
        }
    }
    if !text_buf.is_empty() {
        let final_text = format!("{text_buf}\n");
        scan_sse_buffer(&final_text, &mut state);
    }
    PeekResult {
        outcome: if state.saw_content { "content" } else { "empty" },
        timed_out: false,
        head,
        finish_reason: state.finish_reason.clone(),
        error: None,
    }
}

/// Rebuild stream bytes: replay buffered head, then pending chunk, then remainder.
/// JS `ReadableStream` -> bytes sinkron untuk seam pemanggil.
pub fn reconstruct_stream(
    head: Vec<Vec<u8>>,
    pending_chunk: Option<Vec<u8>>,
    remainder: Vec<Vec<u8>>,
) -> Vec<u8> {
    let mut out = Vec::new();
    for chunk in head {
        out.extend_from_slice(&chunk);
    }
    if let Some(chunk) = pending_chunk {
        out.extend_from_slice(&chunk);
    }
    for chunk in remainder {
        out.extend_from_slice(&chunk);
    }
    out
}

pub fn module_name() -> &'static str {
    "open-sse/services/emptyFailover.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn delta_content_rules() {
        assert!(delta_has_client_content(Some(&json!({"content": "hi"}))));
        assert!(delta_has_client_content(Some(&json!({"content": [{"type":"text"}]}))));
        assert!(delta_has_client_content(Some(&json!({"tool_calls": [{"id":"1"}]}))));
        assert!(!delta_has_client_content(Some(&json!({"role": "assistant"}))));
        assert!(!delta_has_client_content(Some(&json!({"reasoning_content": "think"}))));
        assert!(!delta_has_client_content(Some(&json!({"content": ""}))));
        assert!(!delta_has_client_content(None));
    }

    #[test]
    fn inspect_formats() {
        let line = "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"},\"finish_reason\":null}]}";
        let r = inspect_sse_line(line);
        assert!(r.content);
        let claude = "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"yo\"}}";
        assert!(inspect_sse_line(claude).content);
        let resp = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"x\"}";
        assert!(inspect_sse_line(resp).content);
        let done = "data: [DONE]";
        assert!(!inspect_sse_line(done).content);
        let empty_finish = "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}";
        let r = inspect_sse_line(empty_finish);
        assert!(!r.content);
        assert_eq!(r.finish_reason.as_deref(), Some("stop"));
    }

    #[test]
    fn scan_and_no_retry() {
        let mut state = SseScanState::default();
        let text = "data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\ndata: {\"cho";
        scan_sse_buffer(text, &mut state);
        assert!(state.saw_content);
        assert_eq!(state.pending, "data: {\"cho");
        assert!(is_no_retry_finish(Some("content_filter")));
        assert!(is_no_retry_finish(Some("CONTENT_FILTER")));
        assert!(!is_no_retry_finish(Some("stop")));
        assert!(!is_no_retry_finish(None));
    }

    #[test]
    fn peek_decisions() {
        let chunks = vec![b"data: {\"choices\":[{\"delta\":{}}]}\n".to_vec()];
        let r = peek_stream_for_content(&chunks, Some(45000), &[0]);
        assert_eq!(r.outcome, "empty");
        let chunks2 = vec![b"data: {\"choices\":[{\"delta\":{\"content\":\"x\"}}]}\n".to_vec()];
        let r2 = peek_stream_for_content(&chunks2, Some(45000), &[0]);
        assert_eq!(r2.outcome, "content");
        assert_eq!(reconstruct_stream(vec![b"a".to_vec()], Some(b"b".to_vec()), vec![b"c".to_vec()]), b"abc");
    }
}
