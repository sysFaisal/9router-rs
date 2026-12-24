//! Behavioural translator tests ported from upstream 9Router
//! `tests/translator/*.test.js` (formerly `#[ignore]`d stubs in
//! `tests/harness/translator.rs`). Runs directly against the live Rust
//! translator engine (`crate::open_sse_translator`).

use serde_json::{json, Value};

use super::concerns_tool_call::should_default_claude_tool_type;
use super::{init_translators, translate_request, TranslateRequestParams, FORMATS};

fn default_params() -> TranslateRequestParams {
    TranslateRequestParams::default()
}

fn params_with_provider(provider: &str) -> TranslateRequestParams {
    TranslateRequestParams {
        provider: Some(provider.to_string()),
        ..TranslateRequestParams::default()
    }
}

/// Upstream: `tests/translator/format-roundtrip.test.js`
/// claude->openai keeps system, tool_use, and tool_result with matching id `call_1`.
#[test]
fn claude_to_openai_preserves_system_and_tool_ids() {
    init_translators();
    let body = json!({
        "system": "sys",
        "max_tokens": 100,
        "messages": [
            { "role": "user", "content": "question" },
            { "role": "assistant", "content": [
                { "type": "tool_use", "id": "call_1", "name": "search", "input": { "q": "x" } }
            ]},
            { "role": "user", "content": [
                { "type": "tool_result", "tool_use_id": "call_1", "content": "result" }
            ]}
        ]
    });

    let out = translate_request(
        FORMATS::CLAUDE,
        FORMATS::OPENAI,
        "gpt-4o",
        &body,
        false,
        &default_params(),
    );
    let msgs = out["messages"].as_array().expect("messages array");
    assert!(
        msgs.iter().any(|m| m["role"] == "system" && m["content"] == "sys"),
        "expected system message, got: {msgs:?}"
    );
    let assistant = msgs
        .iter()
        .find(|m| m["role"] == "assistant")
        .expect("assistant message");
    assert_eq!(assistant["tool_calls"][0]["id"], "call_1");
    assert_eq!(assistant["tool_calls"][0]["function"]["name"], "search");

    let tool_msg = msgs
        .iter()
        .find(|m| m["role"] == "tool")
        .expect("tool message");
    assert_eq!(tool_msg["tool_call_id"], "call_1");
    assert_eq!(tool_msg["content"], "result");
}

/// Upstream: `tests/translator/format-roundtrip.test.js`
/// parallel tool_use `call_a`/`call_b` -> 2 distinct tool_calls + 2 tool messages.
#[test]
fn claude_parallel_tool_calls_keep_distinct_ids() {
    init_translators();
    let body = json!({
        "messages": [
            { "role": "assistant", "content": [
                { "type": "tool_use", "id": "call_a", "name": "f1", "input": {} },
                { "type": "tool_use", "id": "call_b", "name": "f2", "input": {} }
            ]},
            { "role": "user", "content": [
                { "type": "tool_result", "tool_use_id": "call_a", "content": "ra" },
                { "type": "tool_result", "tool_use_id": "call_b", "content": "rb" }
            ]}
        ]
    });

    let out = translate_request(
        FORMATS::CLAUDE,
        FORMATS::OPENAI,
        "gpt-4o",
        &body,
        false,
        &default_params(),
    );
    let msgs = out["messages"].as_array().expect("messages array");
    let assistant = msgs
        .iter()
        .find(|m| m["role"] == "assistant")
        .expect("assistant message");
    let tool_calls = assistant["tool_calls"].as_array().expect("tool_calls array");
    assert_eq!(tool_calls.len(), 2, "expected 2 tool_calls: {tool_calls:?}");
    assert_eq!(tool_calls[0]["id"], "call_a");
    assert_eq!(tool_calls[1]["id"], "call_b");

    let tool_msgs: Vec<&Value> = msgs.iter().filter(|m| m["role"] == "tool").collect();
    assert_eq!(tool_msgs.len(), 2, "expected 2 tool messages: {msgs:?}");
    assert_eq!(tool_msgs[0]["tool_call_id"], "call_a");
    assert_eq!(tool_msgs[1]["tool_call_id"], "call_b");
}

/// Upstream: `tests/translator/golden-request.test.js`
/// openai->claude converts system, image data URL, tool_calls/tool, and tools.
#[test]
fn openai_to_claude_full_body() {
    init_translators();
    let body = json!({
        "messages": [
            { "role": "system", "content": "You are helpful." },
            { "role": "user", "content": [
                { "type": "text", "text": "What's in this image?" },
                { "type": "image_url", "image_url": { "url": "data:image/png;base64,IMGDATA", "detail": "high" } }
            ]},
            { "role": "assistant", "content": "", "tool_calls": [
                { "id": "call_1", "type": "function",
                  "function": { "name": "get_weather", "arguments": "{\"city\":\"NYC\"}" } }
            ]},
            { "role": "tool", "tool_call_id": "call_1", "content": "sunny" }
        ],
        "tools": [
            { "type": "function", "function": {
                "name": "get_weather", "description": "Get weather",
                "parameters": { "type": "object",
                    "properties": { "city": { "type": "string" } },
                    "required": ["city"] } } }
        ],
        "temperature": 0.7
    });

    let out = translate_request(
        FORMATS::OPENAI,
        FORMATS::CLAUDE,
        "claude-sonnet-4-5",
        &body,
        false,
        &params_with_provider("claude"),
    );
    let system_text = out["system"].to_string();
    assert!(
        system_text.contains("You are helpful."),
        "expected system text in claude body: {out}"
    );
    let msgs = out["messages"].as_array().expect("messages array");
    let has_image = msgs.iter().any(|m| {
        m["content"].as_array().is_some_and(|blocks| {
            blocks.iter().any(|b| {
                b["type"] == "image"
                    && b["source"]["type"] == "base64"
                    && b["source"]["data"] == "IMGDATA"
            })
        })
    });
    assert!(has_image, "expected base64 image block in claude body: {out}");

    let has_tool_use = msgs.iter().any(|m| {
        m["role"] == "assistant"
            && m["content"].as_array().is_some_and(|blocks| {
                blocks.iter().any(|b| {
                    b["type"] == "tool_use"
                        && b["id"] == "call_1"
                        && b["name"] == "get_weather"
                        && b["input"]["city"] == "NYC"
                })
            })
    });
    assert!(has_tool_use, "expected tool_use block: {out}");

    let has_tool_result = msgs.iter().any(|m| {
        m["role"] == "user"
            && m["content"].as_array().is_some_and(|blocks| {
                blocks.iter().any(|b| {
                    b["type"] == "tool_result"
                        && b["tool_use_id"] == "call_1"
                })
            })
    });
    assert!(has_tool_result, "expected tool_result block: {out}");
    assert_eq!(out["tools"][0]["name"], "get_weather");
    assert_eq!(out["tools"][0]["input_schema"]["type"], "object");
}

/// Upstream: `tests/translator/bugs-kiro.test.js`
/// `reasoning.effort` must land in `additionalModelRequestFields.reasoning.effort`
/// with no `<thinking_mode>` systemPrompt injection.
#[test]
fn responses_to_kiro_preserves_reasoning_effort() {
    init_translators();
    let body = json!({
        "model": "gpt-5.6-sol",
        "input": "Use the requested effort",
        "reasoning": { "effort": "high" }
    });

    let out = translate_request(
        FORMATS::OPENAI_RESPONSES,
        FORMATS::KIRO,
        "gpt-5.6-sol",
        &body,
        true,
        &params_with_provider("kiro"),
    );
    assert_eq!(
        out["additionalModelRequestFields"]["reasoning"]["effort"],
        "high",
        "expected reasoning.effort in additionalModelRequestFields: {out}"
    );
    assert!(
        !out.to_string().contains("<thinking_mode>"),
        "must not inject <thinking_mode> tag into Kiro request: {out}"
    );
}

/// Upstream: `tests/translator/bugs-kiro.test.js`
/// malformed tool arguments must not panic or abort translation.
#[test]
fn openai_to_kiro_malformed_tool_arguments_do_not_throw() {
    init_translators();
    let body = json!({
        "messages": [
            { "role": "user", "content": "go" },
            { "role": "assistant", "content": "", "tool_calls": [
                { "id": "c1", "type": "function",
                  "function": { "name": "f", "arguments": "{not json" } }
            ]},
            { "role": "tool", "tool_call_id": "c1", "content": "r" }
        ]
    });

    let out = translate_request(
        FORMATS::OPENAI,
        FORMATS::KIRO,
        "claude-sonnet-4-5",
        &body,
        true,
        &params_with_provider("kiro"),
    );
    assert!(out.is_object(), "expected translated object: {out}");
}

/// Upstream: `tests/translator/bugs-3905-deepseek-tool-type.test.js`
/// `shouldDefaultClaudeToolType` is true only for providers declaring
/// `quirks.requireClaudeToolType` (minimax/minimax-cn), false for others.
#[test]
fn should_default_claude_tool_type_is_provider_scoped() {
    let tools = vec![json!({
        "name": "get_weather",
        "description": "weather",
        "input_schema": { "type": "object" }
    })];

    assert!(should_default_claude_tool_type(
        Some("minimax"),
        FORMATS::CLAUDE,
        Some(&tools)
    ));
    assert!(should_default_claude_tool_type(
        Some("minimax-cn"),
        FORMATS::CLAUDE,
        Some(&tools)
    ));
    assert!(!should_default_claude_tool_type(
        Some("deepseek"),
        FORMATS::CLAUDE,
        Some(&tools)
    ));
    assert!(!should_default_claude_tool_type(
        Some("claude"),
        FORMATS::CLAUDE,
        Some(&tools)
    ));
    assert!(!should_default_claude_tool_type(
        Some("minimax"),
        FORMATS::OPENAI,
        Some(&tools)
    ));
    assert!(!should_default_claude_tool_type(
        Some("minimax"),
        FORMATS::CLAUDE,
        None
    ));
}

/// Upstream: `tests/translator/bugs-codexCli-responses.test.js`
/// function_call arguments object -> JSON string; OpenAI->Responses maps
/// developer->instructions and clamps call_id to <=64 chars.
#[test]
fn responses_function_call_arguments_become_string() {
    init_translators();
    let long_id = format!("call_{}", "a".repeat(80));
    let body = json!({
        "model": "gpt-5",
        "input": [
            {
                "type": "function_call",
                "call_id": "call_1",
                "name": "search",
                "arguments": { "q": "rust" }
            },
            {
                "type": "function_call_output",
                "call_id": "call_1",
                "output": "ok"
            }
        ]
    });
    let openai_out = translate_request(
        FORMATS::OPENAI_RESPONSES,
        FORMATS::OPENAI,
        "gpt-5",
        &body,
        false,
        &default_params(),
    );
    let args = openai_out["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .find(|m| m["role"] == "assistant")
        .and_then(|m| m["tool_calls"][0]["function"]["arguments"].as_str())
        .expect("arguments must be serialized to JSON string");
    let parsed: Value = serde_json::from_str(args).expect("arguments must be valid JSON");
    assert_eq!(parsed["q"], "rust");

    let dev_body = json!({
        "model": "gpt-5",
        "messages": [
            { "role": "developer", "content": "Be concise." },
            { "role": "user", "content": "hi" },
            { "role": "assistant", "content": "", "tool_calls": [
                { "id": long_id, "type": "function",
                  "function": { "name": "f", "arguments": "{}" } }
            ]},
            { "role": "tool", "tool_call_id": long_id, "content": "done" }
        ]
    });
    let resp_out = translate_request(
        FORMATS::OPENAI,
        FORMATS::OPENAI_RESPONSES,
        "gpt-5",
        &dev_body,
        true,
        &default_params(),
    );
    assert_eq!(
        resp_out["instructions"], "Be concise.",
        "developer role should map to instructions: {resp_out}"
    );
    for item in resp_out["input"].as_array().expect("input array") {
        if let Some(cid) = item.get("call_id").and_then(Value::as_str) {
            assert!(cid.len() <= 64, "call_id must be clamped to <=64 chars: {cid}");
        }
    }
}

/// Upstream: `tests/translator/openai-thinking-display.test.js`
/// `reasoning_effort != "none"` towards Claude sets `thinking.display = "summarized"`;
/// `effort = "none"` or absent does not force summarized thinking.
#[test]
fn openai_reasoning_effort_sets_claude_summarized_thinking() {
    init_translators();
    let with_effort = json!({
        "model": "claude-sonnet-4-5",
        "messages": [{ "role": "user", "content": "think carefully" }],
        "reasoning_effort": "high"
    });
    let out_high = translate_request(
        FORMATS::OPENAI,
        FORMATS::CLAUDE,
        "claude-sonnet-4-5",
        &with_effort,
        true,
        &params_with_provider("claude"),
    );
    assert_eq!(
        out_high["thinking"]["display"], "summarized",
        "expected thinking.display=summarized when reasoning_effort=high: {out_high}"
    );

    let without_effort = json!({
        "model": "claude-sonnet-4-5",
        "messages": [{ "role": "user", "content": "say hi" }],
        "reasoning_effort": "none"
    });
    let out_none = translate_request(
        FORMATS::OPENAI,
        FORMATS::CLAUDE,
        "claude-sonnet-4-5",
        &without_effort,
        true,
        &params_with_provider("claude"),
    );
    assert_ne!(
        out_none.get("thinking").and_then(|t| t.get("display")).and_then(Value::as_str),
        Some("summarized"),
        "must not set summarized display when reasoning_effort=none: {out_none}"
    );
}
