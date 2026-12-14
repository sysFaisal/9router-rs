//! port dari 9router `open-sse/utils/responsesStreamHelpers.js` — 1:1.
//!
//! ponytail: `FORMATS` dari `crate::open_sse_translator::formats`;
//! `formatSSE` dari `crate::open_sse_utils_stream_helpers` (format openai
//! persis asal).

#![allow(dead_code)]

use serde_json::{json, Value};

use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_utils_stream_helpers::format_sse;

/// `OPENAI_RESPONSES_TERMINAL_EVENTS` asal (Set).
const OPENAI_RESPONSES_TERMINAL_EVENTS: &[&str] = &[
    "response.completed",
    "response.done",
    "response.failed",
    "error",
];

/// `getOpenAIResponsesEventName(eventName, chunk)` asal.
pub fn get_openai_responses_event_name<'a>(
    event_name: Option<&'a str>,
    chunk: Option<&'a Value>,
) -> Option<&'a str> {
    if let Some(name) = event_name {
        return Some(name);
    }
    chunk
        .and_then(|c| c.get("type"))
        .and_then(Value::as_str)
}

/// `isOpenAIResponsesTerminalEvent(eventName, chunk)` asal.
pub fn is_openai_responses_terminal_event(
    event_name: Option<&str>,
    chunk: Option<&Value>,
) -> bool {
    let event_type = get_openai_responses_event_name(event_name, chunk);
    if let Some(t) = event_type {
        if OPENAI_RESPONSES_TERMINAL_EVENTS.contains(&t) {
            return true;
        }
    }
    let status = chunk
        .and_then(|c| c.get("response"))
        .and_then(|r| r.get("status"))
        .and_then(Value::as_str);
    status == Some("completed") || status == Some("failed")
}

/// `buildAbortedResponsesTerminalBytes()` asal (bytes).
pub fn build_aborted_responses_terminal_bytes() -> Vec<u8> {
    format!("{}data: [DONE]\n\n", format_incomplete_openai_responses_stream_failure())
        .into_bytes()
}

/// `formatIncompleteOpenAIResponsesStreamFailure()` asal.
pub fn format_incomplete_openai_responses_stream_failure() -> String {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let payload = json!({
        "event": "response.failed",
        "data": {
            "type": "response.failed",
            "response": {
                "id": format!("resp_{}", now_ms),
                "status": "failed",
                "error": {
                    "type": "stream_error",
                    "code": "stream_disconnected",
                    "message": "stream closed before response.completed",
                },
            },
        },
    });
    format_sse(Some(&payload), FORMATS::OPENAI_RESPONSES)
}

pub fn module_name() -> &'static str {
    "open-sse/utils/responsesStreamHelpers.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_detection_and_failed_frame() {
        assert!(is_openai_responses_terminal_event(Some("response.completed"), None));
        assert!(!is_openai_responses_terminal_event(Some("response.output_text.delta"), None));
        let frame = format_incomplete_openai_responses_stream_failure();
        assert!(frame.starts_with("event: response.failed\n"));
        assert!(frame.contains("stream_disconnected"));
        assert_eq!(
            get_openai_responses_event_name(None, Some(&json!({"type": "error"}))),
            Some("error")
        );
    }
}
