//! port dari 9router `open-sse/rtk/systemInject.js`.
//! Shared system-prompt injector: appends an instruction into the system message of
//! the final request body, dispatching by format so it works for translated and
//! native-passthrough flows. Used by caveman.js and ponytail.js.
//! Fail-open: panic apa pun ditangkap dan body dibiarkan utuh.

#![allow(dead_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};

use serde_json::{json, Value};

// ponytail: konstanta format/schema dari translator Rust yang sudah terport
// (`crate::open_sse_translator::formats::FORMATS`, `...::schema::{ROLE,
// OPENAI_BLOCK, CLAUDE_BLOCK, RESPONSES_ITEM}`). Tree rtk belum terdaftar di
// crate root, jadi path tersebut belum ter-resolve saat `cargo check` slice
// ini; koordinator mendaftarkannya bersamaan dengan `open_sse_rtk`.
// CLAUDE_SYSTEM_PROMPT dari config/appConstants.js:190 (nilai persis asal):
// "You are Claude Code, Anthropic's official CLI for Claude."
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{CLAUDE_BLOCK, OPENAI_BLOCK, RESPONSES_ITEM, ROLE};

const CLAUDE_SYSTEM_PROMPT: &str = "You are Claude Code, Anthropic's official CLI for Claude.";

const SEP: &str = "\n\n";

/// Padanan `injectSystemPrompt(body, format, prompt)` asal (mutasi in-place).
pub fn injectSystemPrompt(body: &mut Value, format: &str, prompt: &str) {
    let body_ptr = body as *mut Value;
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: single-threaded body mutation; catch_unwind menahan panic.
        let body = unsafe { &mut *body_ptr };
        inject_inner(body, format, prompt);
    }));
}

fn inject_inner(body: &mut Value, format: &str, prompt: &str) {
    if body.is_null() || prompt.is_empty() {
        return;
    }
    if !body.is_object() {
        return;
    }

    // Kiro wire shape is unique (conversationState) — handle directly.
    if isKiroBody(body) || format == FORMATS::KIRO {
        injectKiroSystem(body, prompt);
        return;
    }

    // Claude/Gemini own a dedicated system field, yet their bodies also carry
    // messages[]/contents[] — decide by format label before the shape sniff below.
    // Anthropic rejects a "system" role inside messages[] (no such input role).
    if format == FORMATS::CLAUDE {
        injectClaudeSystem(body, prompt);
        return;
    }
    if format == FORMATS::GEMINI
        || format == FORMATS::GEMINI_CLI
        || format == FORMATS::VERTEX
        || format == FORMATS::ANTIGRAVITY
    {
        // Antigravity wraps Gemini shape in body.request → injectGeminiSystem handles it
        injectGeminiSystem(body, prompt);
        return;
    }

    // Dispatch by actual wire shape for OpenAI-shaped formats.
    // instructions string takes precedence; messages[] means Chat; input[] means Responses.
    if body.get("instructions").is_some_and(Value::is_string) {
        injectInstructionsSystem(body, prompt);
        return;
    }
    if body.get("messages").is_some_and(Value::is_array) {
        injectChatSystem(body, prompt);
        return;
    }
    if body.get("input").is_some_and(Value::is_array) {
        // Responses input[]: empty array already normalized elsewhere; string stays untouched here
        injectResponsesInputSystem(body, prompt);
        return;
    }
    if body.get("input").is_some_and(Value::is_string) {
        // string input must stay untouched
        return;
    }

    // OpenAI-shaped but no array (e.g. empty body) — no-op
}

fn isKiroBody(body: &Value) -> bool {
    let Some(cs) = body.get("conversationState") else { return false };
    if !cs.is_object() {
        return false;
    }
    // A top-level `systemPrompt` used to be the marker, but the Kiro translator no
    // longer emits it (kiro.dev rejects the field), so gate on the turn shape.
    let history_turn = cs
        .get("history")
        .and_then(Value::as_array)
        .is_some_and(|h| h.iter().any(|it| it.get("userInputMessage").is_some() || it.get("assistantResponseMessage").is_some()));
    history_turn
        || cs
            .get("currentMessage")
            .and_then(|m| m.get("userInputMessage"))
            .is_some_and(|u| !u.is_null())
}

// Exact idempotency: prompt present as its own SEP-delimited segment (or the
// whole string), not as a substring of unrelated text.
fn hasPrompt(haystack: &str, prompt: &str) -> bool {
    if haystack.is_empty() {
        return false;
    }
    if haystack == prompt {
        return true;
    }
    haystack.split(SEP).any(|seg| seg == prompt)
}

fn dedupStringAppend(curr: &str, prompt: &str) -> String {
    if curr.is_empty() {
        return prompt.to_string();
    }
    if hasPrompt(curr, prompt) {
        return curr.to_string();
    }
    format!("{}{}{}", curr, SEP, prompt)
}

// ---- OpenAI instructions string ----
fn injectInstructionsSystem(body: &mut Value, prompt: &str) {
    let Some(curr) = body.get("instructions").and_then(Value::as_str).map(str::to_string) else { return };
    if hasPrompt(&curr, prompt) {
        return;
    }
    let next = if curr.is_empty() { prompt.to_string() } else { format!("{}{}{}", curr, SEP, prompt) };
    if let Some(obj) = body.as_object_mut() {
        obj.insert("instructions".to_string(), json!(next));
    }
}

// ---- Chat messages[] ----
fn injectChatSystem(body: &mut Value, prompt: &str) {
    let Some(arr) = body.get_mut("messages").and_then(Value::as_array_mut) else { return };
    // Exact idempotency: scan existing system/developer content for full prompt
    if containsPromptInMessages(arr, prompt) {
        return;
    }
    let idx = arr.iter().position(|m| {
        let role = m.get("role").and_then(Value::as_str);
        role == Some(ROLE::SYSTEM) || role == Some(ROLE::DEVELOPER)
    });
    match idx {
        Some(i) => appendToChatMessage(&mut arr[i], prompt),
        None => {
            // create typed system message at index 0; fail-open on frozen/proxy
            arr.insert(0, json!({"role": ROLE::SYSTEM, "content": prompt}));
        }
    }
}

fn containsPromptInMessages(arr: &[Value], prompt: &str) -> bool {
    for m in arr {
        let role = m.get("role").and_then(Value::as_str);
        if role != Some(ROLE::SYSTEM) && role != Some(ROLE::DEVELOPER) {
            continue;
        }
        match m.get("content") {
            Some(Value::String(c)) => {
                if hasPrompt(c, prompt) {
                    return true;
                }
            }
            Some(Value::Array(parts)) => {
                for part in parts {
                    if let Some(t) = part.get("text").and_then(Value::as_str) {
                        if hasPrompt(t, prompt) {
                            return true;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    false
}

fn appendToChatMessage(msg: &mut Value, prompt: &str) {
    if !msg.is_object() {
        return;
    }
    match msg.get_mut("content") {
        Some(Value::String(c)) => {
            let next = dedupStringAppend(c, prompt);
            if next != *c {
                *c = next;
            }
        }
        Some(Value::Array(blocks)) => {
            // already deduped at message level; but guard block-level too
            if blocks.iter().any(|b| b.get("text").and_then(Value::as_str) == Some(prompt)) {
                return;
            }
            blocks.push(json!({"type": OPENAI_BLOCK::TEXT, "text": prompt}));
        }
        _ => {
            if let Some(obj) = msg.as_object_mut() {
                obj.insert("content".to_string(), json!(prompt));
            }
        }
    }
}

// ---- Responses input[] ----
fn injectResponsesInputSystem(body: &mut Value, prompt: &str) {
    let Some(arr) = body.get_mut("input").and_then(Value::as_array_mut) else { return };
    // instructions already handled above
    if containsPromptInResponsesInput(arr, prompt) {
        return;
    }
    // find system/developer message items only (type === message)
    let idx = arr.iter().position(|m| {
        m.get("type").and_then(Value::as_str) == Some(RESPONSES_ITEM::MESSAGE)
            && matches!(m.get("role").and_then(Value::as_str), Some(ROLE::SYSTEM) | Some(ROLE::DEVELOPER))
    });
    match idx {
        Some(i) => appendToResponsesMessage(&mut arr[i], prompt),
        None => {
            let msg = json!({
                "type": RESPONSES_ITEM::MESSAGE,
                "role": ROLE::SYSTEM,
                "content": [{"type": RESPONSES_ITEM::INPUT_TEXT, "text": prompt}],
            });
            arr.insert(0, msg);
        }
    }
}

fn containsPromptInResponsesInput(arr: &[Value], prompt: &str) -> bool {
    for item in arr {
        if item.get("type").and_then(Value::as_str) != Some(RESPONSES_ITEM::MESSAGE) {
            continue;
        }
        if !matches!(item.get("role").and_then(Value::as_str), Some(ROLE::SYSTEM) | Some(ROLE::DEVELOPER)) {
            continue;
        }
        match item.get("content") {
            Some(Value::String(c)) => {
                if hasPrompt(c, prompt) {
                    return true;
                }
            }
            Some(Value::Array(parts)) => {
                for part in parts {
                    if let Some(t) = part.get("text").and_then(Value::as_str) {
                        if hasPrompt(t, prompt) {
                            return true;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    false
}

fn appendToResponsesMessage(msg: &mut Value, prompt: &str) {
    if !msg.is_object() {
        return;
    }
    match msg.get_mut("content") {
        Some(Value::String(c)) => {
            let next = dedupStringAppend(c, prompt);
            if next != *c {
                *c = next;
            }
        }
        Some(Value::Array(blocks)) => {
            if blocks.iter().any(|b| b.get("text").and_then(Value::as_str) == Some(prompt)) {
                return;
            }
            blocks.push(json!({"type": RESPONSES_ITEM::INPUT_TEXT, "text": prompt}));
        }
        _ => {
            if let Some(obj) = msg.as_object_mut() {
                obj.insert(
                    "content".to_string(),
                    json!([{"type": RESPONSES_ITEM::INPUT_TEXT, "text": prompt}]),
                );
            }
        }
    }
}

// ---- Claude ----
fn injectClaudeSystem(body: &mut Value, prompt: &str) {
    match body.get("system").cloned() {
        Some(Value::String(sys)) => {
            if hasPrompt(&sys, prompt) {
                return;
            }
            let next = if sys.is_empty() { prompt.to_string() } else { format!("{}{}{}", sys, SEP, prompt) };
            if let Some(obj) = body.as_object_mut() {
                obj.insert("system".to_string(), json!(next));
            }
        }
        Some(Value::Array(mut sys)) => {
            if sys.iter().any(|b| b.get("text").and_then(Value::as_str) == Some(prompt)) {
                return;
            }
            let block = json!({"type": CLAUDE_BLOCK::TEXT, "text": prompt});
            let mut last_cache_idx: Option<usize> = None;
            for i in (0..sys.len()).rev() {
                if sys[i].get("cache_control").is_some_and(|v| !v.is_null()) {
                    last_cache_idx = Some(i);
                    break;
                }
            }
            let mut insert_at = last_cache_idx.unwrap_or(sys.len());
            // OAuth-backed Anthropic nodes reject Opus/Sonnet unless system[0] is the
            // Claude Code identity line. With a single cached block the splice index
            // is 0, so inserting there moves the identity to system[1] and yields a
            // bare 429 (#5756). Keep the identity first.
            if let Some(t) = sys.get(insert_at).and_then(|b| b.get("text")).and_then(Value::as_str) {
                if t.starts_with(CLAUDE_SYSTEM_PROMPT) {
                    insert_at += 1;
                }
            }
            if insert_at <= sys.len() {
                sys.insert(insert_at, block);
            }
            if let Some(obj) = body.as_object_mut() {
                obj.insert("system".to_string(), Value::Array(sys));
            }
        }
        _ => {
            // absent/null
            if let Some(obj) = body.as_object_mut() {
                obj.insert("system".to_string(), json!(prompt));
            }
        }
    }
}

// ---- Gemini ----
fn injectGeminiSystem(body: &mut Value, prompt: &str) {
    // Antigravity wraps Gemini shape in body.request → injectGeminiSystem handles it
    let use_request = body.get("request").is_some_and(Value::is_object);
    // Operate on target without holding refs across mutation.
    let target_is_request = use_request;
    let has_snake = {
        let target: &Value = if target_is_request { body.get("request").unwrap() } else { body };
        target.as_object().is_some_and(|o| o.contains_key("system_instruction"))
    };
    let key = if has_snake { "system_instruction" } else { "systemInstruction" };

    let already = {
        let target: &Value = if target_is_request { body.get("request").unwrap() } else { body };
        target
            .get(key)
            .and_then(|s| s.get("parts"))
            .and_then(Value::as_array)
            .is_some_and(|parts| parts.iter().any(|p| p.get("text").and_then(Value::as_str) == Some(prompt)))
    };
    if already {
        return;
    }

    let target: &mut Value = if target_is_request {
        body.get_mut("request").unwrap()
    } else {
        body
    };
    let has_parts_array = target
        .get(key)
        .and_then(|s| s.get("parts"))
        .is_some_and(Value::is_array);
    if has_parts_array {
        if let Some(parts) = target.get_mut(key).and_then(|s| s.get_mut("parts")).and_then(Value::as_array_mut) {
            parts.push(json!({"text": prompt}));
        }
        return;
    }
    if let Some(obj) = target.as_object_mut() {
        obj.insert(key.to_string(), json!({"parts": [{"text": prompt}]}));
    }
}

// ---- Kiro ----
// The prompt is appended to the first user turn's content — the same place the
// Kiro translator already mirrors the system text via its contentPrefix.
//
// A top-level `systemPrompt` is deliberately NOT written: the kiro.dev gateway
// answers any body carrying that field with
//   400 {"message":"Improperly formed request.","reason":"REQUEST_BODY_INVALID"}
// The translator stopped emitting it in v0.5.59, but this injector kept adding
// it back, so every kr/ model failed whenever an RTK prompt (caveman, ponytail)
// was active.
fn injectKiroSystem(body: &mut Value, prompt: &str) {
    let Some(cs) = body.get_mut("conversationState") else { return };
    // Cari targetMsg: history[].userInputMessage lalu currentMessage.userInputMessage.
    let mut targeted = false;
    if let Some(hist) = cs.get_mut("history").and_then(Value::as_array_mut) {
        for item in hist.iter_mut() {
            if item.get("userInputMessage").is_some_and(|u| !u.is_null()) {
                appendKiroContent(item.get_mut("userInputMessage").unwrap(), prompt);
                targeted = true;
                break;
            }
        }
    }
    if !targeted {
        if let Some(user) = cs
            .get_mut("currentMessage")
            .and_then(|m| m.get_mut("userInputMessage"))
        {
            appendKiroContent(user, prompt);
        }
    }
}

fn appendKiroContent(target_msg: &mut Value, prompt: &str) {
    let content = target_msg
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let next = dedupStringAppend(&content, prompt);
    if next == content {
        return; // already injected — idempotent across retries
    }
    if let Some(obj) = target_msg.as_object_mut() {
        obj.insert("content".to_string(), json!(next));
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use super::*;

    #[test]
    fn chat_prepends_system_when_absent() {
        let mut body = json!({"messages": [{"role": "user", "content": "hi"}]});
        injectSystemPrompt(&mut body, "openai", "BE TERSE");
        assert_eq!(body["messages"][0]["role"], "system");
        assert!(body["messages"][0]["content"].as_str().unwrap().contains("BE TERSE"));
    }

    #[test]
    fn chat_appends_to_existing_system_once() {
        let mut body = json!({"messages": [{"role": "system", "content": "base"}]});
        injectSystemPrompt(&mut body, "openai", "EXTRA");
        injectSystemPrompt(&mut body, "openai", "EXTRA");
        let c = body["messages"][0]["content"].as_str().unwrap();
        assert_eq!(c.matches("EXTRA").count(), 1);
        assert!(c.starts_with("base\n\nEXTRA"), "{}", c);
    }

    #[test]
    fn claude_string_system_appended() {
        let mut body = json!({"system": "sys", "messages": []});
        injectSystemPrompt(&mut body, "claude", "EXTRA");
        assert_eq!(body["system"].as_str().unwrap(), "sys\n\nEXTRA");
    }

    #[test]
    fn claude_identity_block_stays_first() {
        let mut body = json!({
            "system": [{"type": "text", "text": "You are Claude Code, Anthropic's official CLI for Claude.", "cache_control": {"type": "ephemeral"}}],
            "messages": []
        });
        injectSystemPrompt(&mut body, "claude", "EXTRA");
        let sys = body["system"].as_array().unwrap();
        assert!(sys[0]["text"].as_str().unwrap().starts_with("You are Claude Code"), "{:?}", sys);
        assert_eq!(sys[1]["text"], "EXTRA");
    }

    #[test]
    fn instructions_string_takes_precedence() {
        let mut body = json!({"instructions": "base", "messages": [{"role": "user", "content": "hi"}]});
        injectSystemPrompt(&mut body, "openai", "EXTRA");
        assert_eq!(body["instructions"], "base\n\nEXTRA");
        assert_eq!(body["messages"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn gemini_uses_snake_key_when_present() {
        let mut body = json!({"system_instruction": {"parts": [{"text": "a"}]}, "contents": []});
        injectSystemPrompt(&mut body, "gemini", "EXTRA");
        let parts = body["system_instruction"]["parts"].as_array().unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[1]["text"], "EXTRA");
    }

    #[test]
    fn kiro_appends_to_first_user_turn_never_system_prompt() {
        let mut body = json!({
            "conversationState": {
                "history": [{"userInputMessage": {"content": "hello"}}],
            }
        });
        injectSystemPrompt(&mut body, "kiro", "EXTRA");
        assert_eq!(body["conversationState"]["history"][0]["userInputMessage"]["content"], "hello\n\nEXTRA");
        assert!(body.get("systemPrompt").is_none());
    }

    #[test]
    fn responses_input_prepends_message() {
        let mut body = json!({"input": [{"type": "message", "role": "user", "content": [{"type": "input_text", "text": "hi"}]}]});
        injectSystemPrompt(&mut body, "openai-responses", "EXTRA");
        let input = body["input"].as_array().unwrap();
        assert_eq!(input[0]["role"], "system");
        assert_eq!(input[0]["content"][0]["text"], "EXTRA");
    }

    #[test]
    fn string_input_untouched_and_null_body_noop() {
        let mut body = json!({"input": "plain string"});
        injectSystemPrompt(&mut body, "openai", "EXTRA");
        assert_eq!(body["input"], "plain string");
        let mut null_body = Value::Null;
        injectSystemPrompt(&mut null_body, "openai", "EXTRA");
        assert!(null_body.is_null());
        let mut empty = json!({});
        injectSystemPrompt(&mut empty, "openai", "");
        assert_eq!(empty, json!({}));
    }
}
