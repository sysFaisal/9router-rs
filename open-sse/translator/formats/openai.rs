//! Port dari 9router `open-sse/translator/formats/openai.js`.
//! OpenAI helper functions for translator.

use serde_json::{json, Map, Value};

use super::super::schema::{CLAUDE_BLOCK, OPENAI_BLOCK, ROLE, VALID_OPENAI_CONTENT_TYPES};

// Re-export valid-type lists (moved to schema/blocks.rs) to keep existing importers working.
pub use super::super::schema::VALID_OPENAI_MESSAGE_TYPES;

/// Opsi `filterToOpenAIFormat(body, opts)` asal: `opts.preserveCacheControl`.
#[derive(Debug, Clone, Copy, Default)]
pub struct FilterOptions {
    pub preserve_cache_control: bool,
}

/// `stripBlock` (lokal di `filterToOpenAIFormat` asal): hapus `signature`,
/// hapus `cache_control` kecuali `preserveCacheControl` dan marker ada.
fn strip_block(block: &Value, keep_cache: bool) -> Value {
    let Some(obj) = block.as_object() else {
        return block.clone();
    };
    let cache = obj.get("cache_control").cloned();
    let mut rest = obj.clone();
    rest.remove("signature");
    rest.remove("cache_control");
    if keep_cache {
        if let Some(c) = cache {
            rest.insert("cache_control".to_string(), c);
        }
    }
    Value::Object(rest)
}

/// `filterToOpenAIFormat(body, opts)` — Filter messages to OpenAI standard format.
/// Remove: thinking, redacted_thinking, signature, and other non-OpenAI blocks.
/// Mutasi mengikuti asal (body diubah in-place, lalu dikembalikan).
pub fn filter_to_openai_format<'a>(body: &'a mut Value, opts: &FilterOptions) -> &'a mut Value {
    let keep_cache = opts.preserve_cache_control;
    let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) else {
        return body;
    };

    let mapped: Vec<Value> = messages
        .iter_mut()
        .map(|msg| {
            // Normalize developer role to system (many providers don't support developer)
            if msg.get("role").and_then(|r| r.as_str()) == Some(ROLE::DEVELOPER) {
                if let Value::Object(o) = msg {
                    o.insert("role".to_string(), json!(ROLE::SYSTEM));
                }
            }

            // Keep tool messages as-is (OpenAI format)
            let role = msg.get("role").and_then(|r| r.as_str());
            if role == Some(ROLE::TOOL) {
                return msg.clone();
            }

            // Keep assistant messages with tool_calls as-is
            if role == Some(ROLE::ASSISTANT) && msg.get("tool_calls").is_some_and(|v| !v.is_null()) {
                return msg.clone();
            }

            // Handle string content
            if msg.get("content").is_some_and(|c| c.is_string()) {
                return msg.clone();
            }

            // Handle array content
            if let Some(content) = msg.get("content").and_then(|c| c.as_array()) {
                let mut filtered_content: Vec<Value> = Vec::new();
                for block in content {
                    let btype = block.get("type").and_then(|t| t.as_str());
                    // Skip thinking blocks
                    if btype == Some(CLAUDE_BLOCK::THINKING)
                        || btype == Some(CLAUDE_BLOCK::REDACTED_THINKING)
                    {
                        continue;
                    }
                    // Only keep valid OpenAI content types
                    if btype.is_some_and(|t| VALID_OPENAI_CONTENT_TYPES.contains(&t)) {
                        filtered_content.push(strip_block(block, keep_cache));
                    } else if btype == Some(CLAUDE_BLOCK::TOOL_USE) {
                        // Convert tool_use to tool_calls format (handled separately)
                        continue;
                    } else if btype == Some(CLAUDE_BLOCK::TOOL_RESULT) {
                        // Keep tool_result but clean it
                        filtered_content.push(strip_block(block, keep_cache));
                    }
                }
                // If all content was filtered, add empty text
                if filtered_content.is_empty() {
                    filtered_content.push(json!({ "type": OPENAI_BLOCK::TEXT, "text": "" }));
                }
                let mut out = msg.clone();
                if let Value::Object(o) = &mut out {
                    o.insert("content".to_string(), Value::Array(filtered_content));
                }
                return out;
            }

            msg.clone()
        })
        .collect();

    // Filter out messages with only empty text (but NEVER filter tool messages)
    let kept: Vec<Value> = mapped
        .into_iter()
        .filter(|msg| {
            // Always keep tool messages
            if msg.get("role").and_then(|r| r.as_str()) == Some(ROLE::TOOL) {
                return true;
            }
            // Always keep assistant messages with tool_calls
            if msg.get("role").and_then(|r| r.as_str()) == Some(ROLE::ASSISTANT)
                && msg.get("tool_calls").is_some_and(|v| !v.is_null())
            {
                return true;
            }
            match msg.get("content") {
                Some(c) if c.is_string() => {
                    c.as_str().map(|s| !s.trim().is_empty()).unwrap_or(true)
                }
                Some(c) if c.is_array() => c
                    .as_array()
                    .map(|arr| {
                        arr.iter().any(|b| {
                            let t = b.get("type").and_then(|x| x.as_str());
                            (t == Some(OPENAI_BLOCK::TEXT)
                                && b.get("text")
                                    .and_then(|x| x.as_str())
                                    .is_some_and(|s| !s.trim().is_empty()))
                                || t != Some(OPENAI_BLOCK::TEXT)
                        })
                    })
                    .unwrap_or(true),
                _ => true,
            }
        })
        .collect();

    if let Value::Object(obj) = body {
        obj.insert("messages".to_string(), Value::Array(kept));
    }

    // Remove empty tools array (some providers like QWEN reject it)
    let tools_empty = body
        .get("tools")
        .and_then(|t| t.as_array())
        .is_some_and(|a| a.is_empty());
    if tools_empty {
        if let Value::Object(obj) = body {
            obj.remove("tools");
        }
    }

    // Normalize tools to OpenAI format (from Claude, Gemini, etc.)
    let tools_nonempty = body
        .get("tools")
        .and_then(|t| t.as_array())
        .is_some_and(|a| !a.is_empty());
    if tools_nonempty {
        let tools = body.get("tools").and_then(|t| t.as_array()).cloned().unwrap_or_default();
        let mut out: Vec<Value> = Vec::new();
        for tool in &tools {
            // Already OpenAI format
            if tool.get("type").and_then(|t| t.as_str()) == Some(OPENAI_BLOCK::FUNCTION)
                && tool.get("function").is_some_and(|f| !f.is_null())
            {
                out.push(tool.clone());
                continue;
            }
            // Claude format: {name, description, input_schema}
            let has_claude_shape = tool.get("input_schema").is_some()
                || tool.get("description").is_some();
            if has_claude_shape && tool.get("name").is_some_and(|n| !n.is_null()) {
                out.push(json!({
                    "type": OPENAI_BLOCK::FUNCTION,
                    "function": {
                        "name": tool.get("name").cloned().unwrap_or(Value::Null),
                        "description": tool.get("description").and_then(|d| d.as_str()).unwrap_or(""),
                        "parameters": tool.get("input_schema").cloned().unwrap_or_else(|| json!({"type": "object", "properties": {}}))
                    }
                }));
                continue;
            }
            // Gemini format: {functionDeclarations: [{name, description, parameters}]}
            if let Some(decls) = tool.get("functionDeclarations").and_then(|t| t.as_array()) {
                for fd in decls {
                    out.push(json!({
                        "type": OPENAI_BLOCK::FUNCTION,
                        "function": {
                            "name": fd.get("name").cloned().unwrap_or(Value::Null),
                            "description": fd.get("description").and_then(|d| d.as_str()).unwrap_or(""),
                            "parameters": fd.get("parameters").cloned().unwrap_or_else(|| json!({"type": "object", "properties": {}}))
                        }
                    }));
                }
                continue;
            }
            out.push(tool.clone());
        }
        if let Value::Object(obj) = body {
            obj.insert("tools".to_string(), Value::Array(out));
        }
    }

    // Normalize tool_choice to OpenAI format
    if body.get("tool_choice").is_some_and(|t| t.is_object()) {
        let choice = body.get("tool_choice").cloned().unwrap_or(Value::Null);
        let ctype = choice.get("type").and_then(|t| t.as_str()).map(|s| s.to_string());
        if let Value::Object(obj) = body {
            match ctype.as_deref() {
                // Claude format: {type: "auto|any|tool", name?: "..."}
                Some("auto") => {
                    obj.insert("tool_choice".to_string(), json!("auto"));
                }
                Some("any") => {
                    obj.insert("tool_choice".to_string(), json!("required"));
                }
                Some("tool") => {
                    if let Some(name) = choice.get("name").filter(|n| !n.is_null()) {
                        obj.insert(
                            "tool_choice".to_string(),
                            json!({"type": OPENAI_BLOCK::FUNCTION, "function": {"name": name}}),
                        );
                    }
                }
                _ => {}
            }
        }
    }

    let _ = Map::<String, Value>::new();
    body
}
