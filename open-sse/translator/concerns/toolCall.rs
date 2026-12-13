//! Port dari 9router `open-sse/translator/concerns/toolCall.js`.
//! Tool call helper functions for translator — hanya yang dipakai pipeline
//! core `translate.rs` (`ensure_tool_call_ids`, `fix_missing_tool_responses`)
//! plus helper pendukungnya. Sisa file asal (`fallback_tool_call_id`,
//! `get_tool_call_ids` dst. dipakai pair response) diport di sini juga bila
//! murni lokal — lihat daftar di bawah.
//!
//! CATATAN SCOPE: file ini di luar daftar scope slice translator-core Fase 4
//! (scope hanya `index/formats/schema/errors` + pair yang lolos gerbang
//! concerns). File ini dibuat karena pipeline core membutuhkannya dan isinya
//! murni lokal (tanpa dependensi `services/`/`utils/` stub) — koordinator
//! dapat memindahkannya ke slice concerns berikutnya bila perlu; isinya
//! tetap 1:1 dari `concerns/toolCall.js` asal.

use serde_json::{json, Value};

use crate::open_sse_translator::formats::FORMATS;

// Anthropic tool_use.id must match: ^[a-zA-Z0-9_-]+$
fn tool_id_pattern_ok(id: &str) -> bool {
    !id.is_empty()
        && id.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// `fallbackToolCallId(index)` — Fallback streaming tool_call id when provider omits one.
pub fn fallback_tool_call_id(index: Option<i64>) -> String {
    match index {
        None => format!("call_{}", now_ms()),
        Some(i) => format!("call_{}_{}", i, now_ms()),
    }
}

pub fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `generateToolCallId(msgIndex, tcIndex, toolName)` — Generate deterministic
/// tool call ID from position + tool name (cache-friendly).
pub fn generate_tool_call_id(msg_index: i64, tc_index: i64, tool_name: &str) -> String {
    let name = if !tool_name.is_empty() {
        let sanitized: String = tool_name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        format!("_{sanitized}")
    } else {
        String::new()
    };
    format!("call_msg{msg_index}_tc{tc_index}{name}")
}

// Sanitize ID to match Anthropic pattern: keep only alphanumeric, underscore, hyphen
fn sanitize_tool_id(id: Option<&str>) -> Option<String> {
    let id = id?;
    if id.is_empty() {
        return None;
    }
    let sanitized: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if sanitized.is_empty() {
        None
    } else {
        Some(sanitized)
    }
}

/// `ensureToolCallIds(body)` — Ensure all tool_calls have valid id field and
/// arguments is string (some providers require it). Mutasi in-place mengikuti asal.
pub fn ensure_tool_call_ids(body: &mut Value) -> &mut Value {
    let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) else {
        return body;
    };
    for i in 0..messages.len() {
        let msg_index = i as i64;
        let msg = &mut messages[i];
        let role = msg.get("role").and_then(|r| r.as_str()).map(|s| s.to_string());

        if role.as_deref() == Some("assistant")
            && msg.get("tool_calls").is_some_and(|v| v.is_array())
        {
            if let Some(tcs) = msg.get_mut("tool_calls").and_then(|v| v.as_array_mut()) {
                for (j, tc) in tcs.iter_mut().enumerate() {
                    // Validate or regenerate ID for Anthropic compatibility
                    let id_valid = tc
                        .get("id")
                        .and_then(|v| v.as_str())
                        .is_some_and(|s| !s.is_empty() && tool_id_pattern_ok(s));
                    if !id_valid {
                        let old_id = tc.get("id").and_then(|v| v.as_str()).map(|s| s.to_string());
                        let fname = tc
                            .get("function")
                            .and_then(|f| f.get("name"))
                            .and_then(|n| n.as_str())
                            .unwrap_or("")
                            .to_string();
                        let new_id = sanitize_tool_id(old_id.as_deref())
                            .unwrap_or_else(|| generate_tool_call_id(msg_index, j as i64, &fname));
                        if let Value::Object(o) = tc {
                            o.insert("id".to_string(), json!(new_id));
                        }
                    }
                    if tc.get("type").is_none_or(|v| v.is_null()) {
                        if let Value::Object(o) = tc {
                            o.insert("type".to_string(), json!("function"));
                        }
                    }
                    // Ensure arguments is JSON string, not object
                    let args_needs_string = tc
                        .get("function")
                        .and_then(|f| f.get("arguments"))
                        .is_some_and(|a| !a.is_null() && !a.is_string());
                    if args_needs_string {
                        let args = tc["function"]["arguments"].clone();
                        let encoded = serde_json::to_string(&args).unwrap_or_default();
                        if let Some(f) = tc.get_mut("function").and_then(|f| f.as_object_mut()) {
                            f.insert("arguments".to_string(), json!(encoded));
                        }
                    }
                }
            }
        }

        // Validate tool_call_id in tool messages (role: "tool")
        let tool_call_id_bad = role.as_deref() == Some("tool")
            && msg.get("tool_call_id").and_then(|v| v.as_str()).is_some_and(|s| {
                !s.is_empty() && !tool_id_pattern_ok(s)
            });
        if tool_call_id_bad {
            let old = msg.get("tool_call_id").and_then(|v| v.as_str()).map(|s| s.to_string());
            let new_id = sanitize_tool_id(old.as_deref())
                .unwrap_or_else(|| generate_tool_call_id(msg_index, 0, ""));
            if let Value::Object(o) = msg {
                o.insert("tool_call_id".to_string(), json!(new_id));
            }
        }

        // Also validate tool_use blocks in content (Claude format)
        if msg.get("content").is_some_and(|c| c.is_array()) {
            if let Some(content) = msg.get_mut("content").and_then(|c| c.as_array_mut()) {
                for (k, block) in content.iter_mut().enumerate() {
                    let btype = block.get("type").and_then(|t| t.as_str()).map(|s| s.to_string());
                    if btype.as_deref() == Some("tool_use")
                        && block.get("id").and_then(|v| v.as_str()).is_some_and(|s| {
                            !s.is_empty() && !tool_id_pattern_ok(s)
                        })
                    {
                        let old = block.get("id").and_then(|v| v.as_str()).map(|s| s.to_string());
                        let bname = block.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        let new_id = sanitize_tool_id(old.as_deref())
                            .unwrap_or_else(|| generate_tool_call_id(msg_index, k as i64, &bname));
                        if let Value::Object(o) = block {
                            o.insert("id".to_string(), json!(new_id));
                        }
                    }
                    if btype.as_deref() == Some("tool_result")
                        && block.get("tool_use_id").and_then(|v| v.as_str()).is_some_and(|s| {
                            !s.is_empty() && !tool_id_pattern_ok(s)
                        })
                    {
                        let old = block.get("tool_use_id").and_then(|v| v.as_str()).map(|s| s.to_string());
                        let new_id = sanitize_tool_id(old.as_deref())
                            .unwrap_or_else(|| generate_tool_call_id(msg_index, k as i64, ""));
                        if let Value::Object(o) = block {
                            o.insert("tool_use_id".to_string(), json!(new_id));
                        }
                    }
                }
            }
        }
    }
    body
}

/// `getToolCallIds(msg)` — Get tool_call ids from assistant message
/// (OpenAI format: tool_calls, Claude format: tool_use in content).
pub fn get_tool_call_ids(msg: &Value) -> Vec<String> {
    if msg.get("role").and_then(|r| r.as_str()) != Some("assistant") {
        return Vec::new();
    }
    let mut ids: Vec<String> = Vec::new();
    // OpenAI format: tool_calls array
    if let Some(tcs) = msg.get("tool_calls").and_then(|v| v.as_array()) {
        for tc in tcs {
            if let Some(id) = tc.get("id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                ids.push(id.to_string());
            }
        }
    }
    // Claude format: tool_use blocks in content
    if let Some(content) = msg.get("content").and_then(|c| c.as_array()) {
        for block in content {
            if block.get("type").and_then(|t| t.as_str()) == Some("tool_use") {
                if let Some(id) = block.get("id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                    ids.push(id.to_string());
                }
            }
        }
    }
    ids
}

/// `hasToolResults(msg, toolCallIds)` — Check if user message has tool_result
/// for given ids (OpenAI format: role=tool, Claude format: tool_result in content).
pub fn has_tool_results(msg: Option<&Value>, tool_call_ids: &[String]) -> bool {
    let Some(msg) = msg else { return false };
    if tool_call_ids.is_empty() {
        return false;
    }
    // OpenAI format: role = "tool" with tool_call_id
    if msg.get("role").and_then(|r| r.as_str()) == Some("tool")
        && msg.get("tool_call_id").is_some_and(|v| !v.is_null())
    {
        let id = msg
            .get("tool_call_id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        if let Some(id) = id {
            return tool_call_ids.iter().any(|x| x == &id);
        }
        return false;
    }
    // Claude format: tool_result blocks in user message content
    if msg.get("role").and_then(|r| r.as_str()) == Some("user") {
        if let Some(content) = msg.get("content").and_then(|c| c.as_array()) {
            for block in content {
                if block.get("type").and_then(|t| t.as_str()) == Some("tool_result") {
                    if let Some(tuid) = block.get("tool_use_id").and_then(|v| v.as_str()) {
                        if tool_call_ids.iter().any(|x| x == tuid) {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

/// `fixMissingToolResponses(body)` — Fix missing tool responses - insert empty
/// tool_result if assistant has tool_use but next message has no tool_result.
pub fn fix_missing_tool_responses(body: &mut Value) -> &mut Value {
    let Some(messages) = body.get("messages").and_then(|m| m.as_array()).cloned() else {
        return body;
    };
    let mut new_messages: Vec<Value> = Vec::new();
    for i in 0..messages.len() {
        let msg = &messages[i];
        let next_msg = messages.get(i + 1);
        new_messages.push(msg.clone());

        // Check if this is assistant with tool_calls/tool_use
        let tool_call_ids = get_tool_call_ids(msg);
        if tool_call_ids.is_empty() {
            continue;
        }

        // Check if next message has tool_result
        if !has_tool_results(next_msg, &tool_call_ids) && next_msg.is_some() {
            // Insert tool responses for each tool_call
            for id in &tool_call_ids {
                // OpenAI format: role = "tool"
                new_messages.push(json!({
                    "role": "tool",
                    "tool_call_id": id,
                    "content": ""
                }));
            }
        }
    }
    if let Value::Object(o) = body {
        o.insert("messages".to_string(), Value::Array(new_messages));
    }
    body
}

/// `defaultClaudeToolType(tools)` (concerns/toolCall.js asal) — Default
/// `type: "custom"` on Claude-format tools that arrive without one.
pub fn default_claude_tool_type(tools: &[Value]) -> Vec<Value> {
    tools
        .iter()
        .map(|tool| {
            if tool.get("type").is_some_and(|t| !t.is_null() && t.as_str().is_some_and(|s| !s.is_empty())) {
                tool.clone()
            } else {
                let mut out = tool.as_object().cloned().unwrap_or_default();
                out.insert("type".to_string(), json!("custom"));
                Value::Object(out)
            }
        })
        .collect()
}

/// `shouldDefaultClaudeToolType(provider, finalFormat, tools, PROVIDERS)`
/// (concerns/toolCall.js asal).
///
/// ponytail: parameter `providers` di JS adalah map `PROVIDERS`; di Rust
/// slice ini membaca quirks dari `crate::registry` bila terdaftar (harness
/// scratch menyediakannya, dan crate dishonest menyediakannya), dengan
/// fallback `false` bila accessor/quirks tidak ada. Upgrade path: terima
/// quirks sebagai parameter eksplisit dari pemanggil translator.
pub fn should_default_claude_tool_type(
    provider: Option<&str>,
    final_format: &str,
    tools: Option<&[Value]>,
) -> bool {
    if final_format != FORMATS::CLAUDE {
        return false;
    }
    if tools.is_none() {
        return false;
    }
    match provider {
        Some(p) => quirk_require_claude_tool_type(p),
        None => false,
    }
}

fn quirk_require_claude_tool_type(provider: &str) -> bool {
    crate::registry::by_id(provider)
        .and_then(|def| def.get("quirks"))
        .and_then(|q| q.get("requireClaudeToolType"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}
