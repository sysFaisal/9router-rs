//! port dari 9router `open-sse/rtk/customPrompt.js`.
//! Custom system prompt injector: appends a user-authored instruction into the
//! system message of the final request body, just before dispatch.
//!
//! Independent of the built-in savers (caveman, ponytail): it has its own toggle
//! and text, so it works whether or not those are enabled.

#![allow(dead_code)]

use serde_json::Value;

use super::systemInject::injectSystemPrompt;

/// Padanan `injectCustomPrompt(body, format, text)` asal: `false` bila teks
/// kosong/whitespace-saja (atau None); selain itu suntik dan kembalikan `true`.
pub fn injectCustomPrompt(body: &mut Value, format: &str, text: Option<&str>) -> bool {
    let Some(text) = text else { return false };
    if text.trim().is_empty() {
        return false;
    }
    injectSystemPrompt(body, format, text);
    true
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use super::*;

    #[test]
    fn blank_text_rejected() {
        let mut body = json!({"messages": [{"role": "user", "content": "hi"}]});
        assert!(!injectCustomPrompt(&mut body, "openai", Some("   ")));
        assert!(!injectCustomPrompt(&mut body, "openai", None));
        assert_eq!(body["messages"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn real_text_injected() {
        let mut body = json!({"messages": [{"role": "user", "content": "hi"}]});
        assert!(injectCustomPrompt(&mut body, "openai", Some("CUSTOM RULE")));
        assert_eq!(body["messages"][0]["content"], "CUSTOM RULE");
    }
}
