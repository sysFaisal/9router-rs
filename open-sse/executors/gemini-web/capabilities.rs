//! Port dari 9router `open-sse/executors/gemini-web/capabilities.js` (94 baris).
//!
//! Guard kontrak request murni. `check_gemini_web_unsupported_controls`
//! diekspor tapi tidak dipanggil `execute` asal (yang hanya memakai
//! `requests_thinking_budget`) — dipertahankan apa adanya.

#![allow(dead_code)]

use serde_json::Value as JsonValue;

/// `GEMINI_WEB_UNSUPPORTED_CONTROL_CODE` asal.
pub const GEMINI_WEB_UNSUPPORTED_CONTROL_CODE: &str = "unsupported_control_for_provider";

fn normalize_string(value: Option<&JsonValue>) -> Option<String> {
    match value {
        Some(JsonValue::String(s)) if !s.trim().is_empty() => Some(s.trim().to_lowercase()),
        _ => None,
    }
}

/// `isForcingToolChoice(toolChoice)` asal.
pub fn is_forcing_tool_choice(tool_choice: Option<&JsonValue>) -> bool {
    if let Some(s) = normalize_string(tool_choice) {
        return matches!(s.as_str(), "required" | "any");
    }
    if let Some(obj) = tool_choice.and_then(JsonValue::as_object) {
        if let Some(t) = normalize_string(obj.get("type")) {
            return matches!(t.as_str(), "function" | "tool" | "any");
        }
    }
    false
}

/// `requestsThinkingBudget(reasoningEffort)` asal.
pub fn requests_thinking_budget(reasoning_effort: Option<&JsonValue>) -> bool {
    match normalize_string(reasoning_effort) {
        None => false,
        Some(e) => !matches!(e.as_str(), "none" | "minimal"),
    }
}

/// Pelanggaran `checkGeminiWebUnsupportedControls` asal (`{param, message}`).
#[derive(Debug, Clone, PartialEq)]
pub struct UnsupportedControl {
    pub param: &'static str,
    pub message: String,
}

/// `checkGeminiWebUnsupportedControls(body)` asal.
pub fn check_gemini_web_unsupported_controls(
    body: Option<&JsonValue>,
) -> Option<UnsupportedControl> {
    let body = body?;
    if !body.is_object() {
        return None;
    }
    if requests_thinking_budget(body.get("reasoning_effort")) {
        return Some(UnsupportedControl {
            param: "reasoning_effort",
            message: concat!(
                "Model provider \"gemini-web\" does not support \"reasoning_effort\". It drives the ",
                "gemini.google.com web UI through a typed prompt and has no thinking-budget control ",
                "to set, so any effort above \"minimal\" would be silently ignored. Remove ",
                "\"reasoning_effort\" (or send \"none\"/\"minimal\") or route to a reasoning-capable model."
            )
            .to_string(),
        });
    }
    if is_forcing_tool_choice(body.get("tool_choice")) {
        return Some(UnsupportedControl {
            param: "tool_choice",
            message: concat!(
                "Model provider \"gemini-web\" cannot guarantee a forced tool call. Its tool support is ",
                "prompt-emulated — the model is asked to emit a tool block and may answer with prose ",
                "instead — so \"tool_choice\" values that require one (\"required\", \"any\", or a named ",
                "function) cannot be honored. Use \"auto\" to keep best-effort tool calling, or route to ",
                "a model with native function calling."
            )
            .to_string(),
        });
    }
    None
}

pub fn module_name() -> &'static str {
    "open-sse/executors/gemini-web/capabilities.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn forcing_and_thinking() {
        assert!(is_forcing_tool_choice(Some(&json!("required"))));
        assert!(is_forcing_tool_choice(Some(&json!("any"))));
        assert!(!is_forcing_tool_choice(Some(&json!("auto"))));
        assert!(!is_forcing_tool_choice(Some(&json!("none"))));
        assert!(is_forcing_tool_choice(Some(
            &json!({"type": "function", "function": {"name": "f"}})
        )));
        assert!(is_forcing_tool_choice(Some(&json!({"type": "tool"}))));
        assert!(!is_forcing_tool_choice(Some(&json!({"type": "auto"}))));
        assert!(!is_forcing_tool_choice(None));
        assert!(!requests_thinking_budget(Some(&json!("none"))));
        assert!(!requests_thinking_budget(Some(&json!("minimal"))));
        assert!(requests_thinking_budget(Some(&json!("low"))));
        assert!(requests_thinking_budget(Some(&json!("high"))));
        assert!(!requests_thinking_budget(None));
    }

    #[test]
    fn unsupported_controls_order() {
        let v = check_gemini_web_unsupported_controls(Some(&json!({"reasoning_effort": "high"})))
            .unwrap();
        assert_eq!(v.param, "reasoning_effort");
        let v = check_gemini_web_unsupported_controls(Some(&json!({"tool_choice": "required"})))
            .unwrap();
        assert_eq!(v.param, "tool_choice");
        assert!(check_gemini_web_unsupported_controls(Some(
            &json!({"reasoning_effort": "none", "tool_choice": "auto"})
        ))
        .is_none());
    }
}
