//! Translator request/response contract cases.
//!
//! Source cases: 9router `tests/translator/*.test.js` — fixtures below are
//! the request bodies from `format-roundtrip.test.js`, `bugs-kiro.test.js`,
//! `bugs-codexCli-responses.test.js`, `bugs-3905-deepseek-tool-type.test.js`
//! and `golden-request.test.js` (the stable, representative subset).
//!
//! Honest status: `router9-rs` is a binary crate (no `[lib]` target), so this
//! standalone integration-test crate cannot import `crate::open_sse_translator`
//! directly. Therefore:
//! - contract tests (`*_contract`) assert fixture well-formedness here;
//! - live behavioural tests for all 8 upstream cases run inside the binary
//!   test target at `open-sse/translator/behavioural_tests.rs`
//!   (`cargo test --bin 9router-rs behavioural_tests`).

use serde_json::Value;

// ---------------------------------------------------------------------------
// Fixtures (request bodies copied from upstream tests, see module docs)
// ---------------------------------------------------------------------------

fn claude_tool_roundtrip_body() -> Value {
    serde_json::json!({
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
    })
}

fn claude_parallel_tool_body() -> Value {
    serde_json::json!({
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
    })
}

fn openai_weather_tool_body() -> Value {
    serde_json::json!({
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
    })
}

fn responses_reasoning_body(effort: &str, model: &str) -> Value {
    serde_json::json!({
        "model": model,
        "input": "Use the requested effort",
        "reasoning": { "effort": effort }
    })
}

fn malformed_tool_arguments_body() -> Value {
    serde_json::json!({
        "messages": [
            { "role": "user", "content": "go" },
            { "role": "assistant", "content": "", "tool_calls": [
                { "id": "c1", "type": "function",
                  "function": { "name": "f", "arguments": "{not json" } }
            ]},
            { "role": "tool", "tool_call_id": "c1", "content": "r" }
        ]
    })
}

fn claude_tool_defs() -> Value {
    serde_json::json!([
        { "name": "get_weather", "description": "weather",
          "input_schema": { "type": "object" } }
    ])
}

// ---------------------------------------------------------------------------
// Fixture contract tests (pass now — guard the fixtures themselves)
// Case source: format-roundtrip.test.js
// ---------------------------------------------------------------------------

#[test]
fn claude_tool_roundtrip_fixture_pairs_tool_use_and_result() {
    let body = claude_tool_roundtrip_body();
    let msgs = body["messages"].as_array().expect("messages array");
    assert_eq!(msgs.len(), 3);
    assert_eq!(body["system"], "sys");
    let tool_use_id = msgs[1]["content"][0]["id"].as_str().unwrap();
    let result_id = msgs[2]["content"][0]["tool_use_id"].as_str().unwrap();
    assert_eq!(tool_use_id, result_id);
    assert_eq!(tool_use_id, "call_1");
}

#[test]
fn claude_parallel_tools_fixture_has_distinct_ids() {
    let body = claude_parallel_tool_body();
    let uses = body["messages"][0]["content"].as_array().unwrap();
    let results = body["messages"][1]["content"].as_array().unwrap();
    assert_eq!(uses.len(), 2);
    assert_ne!(uses[0]["id"], uses[1]["id"]);
    assert_eq!(uses[0]["id"], results[0]["tool_use_id"]);
    assert_eq!(uses[1]["id"], results[1]["tool_use_id"]);
}

// Case source: golden-request.test.js (baseBody)
#[test]
fn openai_weather_fixture_tool_call_arguments_are_valid_json() {
    let body = openai_weather_tool_body();
    let args = body["messages"][2]["tool_calls"][0]["function"]["arguments"]
        .as_str()
        .expect("arguments is a JSON string");
    let parsed: Value = serde_json::from_str(args).expect("arguments must parse");
    assert_eq!(parsed["city"], "NYC");
    assert_eq!(
        body["messages"][3]["tool_call_id"],
        body["messages"][2]["tool_calls"][0]["id"]
    );
}

// Case source: bugs-kiro.test.js (responses reasoning fixture)
#[test]
fn responses_reasoning_fixture_carries_effort_and_model() {
    for (effort, model) in [
        ("high", "gpt-5.6-sol"),
        ("medium", "gpt-5.6-terra"),
        ("low", "gpt-5.6-luna"),
    ] {
        let body = responses_reasoning_body(effort, model);
        assert_eq!(body["reasoning"]["effort"], effort);
        assert_eq!(body["model"], model);
    }
}

// Case source: bugs-kiro.test.js (malformed tool arguments fixture)
#[test]
fn malformed_tool_arguments_fixture_is_intentionally_invalid_json() {
    let body = malformed_tool_arguments_body();
    let args = body["messages"][1]["tool_calls"][0]["function"]["arguments"]
        .as_str()
        .unwrap();
    assert!(
        serde_json::from_str::<Value>(args).is_err(),
        "fixture must stay malformed: upstream asserts translateRequest does not throw on it"
    );
}

// Case source: bugs-3905-deepseek-tool-type.test.js (tools fixture +
// registry tripwire expectations)
#[test]
fn claude_tool_defs_fixture_is_typeless_by_design() {
    let tools = claude_tool_defs();
    let arr = tools.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["name"], "get_weather");
    assert!(
        arr[0].get("type").is_none(),
        "upstream fixture omits tools[].type; type:\"custom\" is added only by the translator for requireClaudeToolType providers"
    );
}

// ---------------------------------------------------------------------------
// Behavioural tests — executed inside the binary crate at
// `open-sse/translator/behavioural_tests.rs` (this harness crate cannot import
// the binary-only `router9-rs` translator module directly).
// ---------------------------------------------------------------------------

#[test]
#[ignore = "Runs in binary unit tests: open-sse/translator/behavioural_tests.rs::claude_to_openai_preserves_system_and_tool_ids"]
fn claude_to_openai_preserves_system_and_tool_ids_translate() {
    let _body = claude_tool_roundtrip_body();
    panic!("run via: cargo test --bin 9router-rs behavioural_tests");
}

#[test]
#[ignore = "Runs in binary unit tests: open-sse/translator/behavioural_tests.rs::claude_parallel_tool_calls_keep_distinct_ids"]
fn claude_parallel_tool_calls_keep_distinct_ids_translate() {
    let _body = claude_parallel_tool_body();
    panic!("run via: cargo test --bin 9router-rs behavioural_tests");
}

#[test]
#[ignore = "Runs in binary unit tests: open-sse/translator/behavioural_tests.rs::openai_to_claude_full_body"]
fn openai_to_claude_full_body_translate() {
    let _body = openai_weather_tool_body();
    panic!("run via: cargo test --bin 9router-rs behavioural_tests");
}

#[test]
#[ignore = "Runs in binary unit tests: open-sse/translator/behavioural_tests.rs::responses_to_kiro_preserves_reasoning_effort"]
fn responses_to_kiro_preserves_reasoning_effort_translate() {
    let _body = responses_reasoning_body("high", "gpt-5.6-sol");
    panic!("run via: cargo test --bin 9router-rs behavioural_tests");
}

#[test]
#[ignore = "Runs in binary unit tests: open-sse/translator/behavioural_tests.rs::openai_to_kiro_malformed_tool_arguments_do_not_throw"]
fn openai_to_kiro_malformed_tool_arguments_do_not_throw_translate() {
    let _body = malformed_tool_arguments_body();
    panic!("run via: cargo test --bin 9router-rs behavioural_tests");
}

#[test]
#[ignore = "Runs in binary unit tests: open-sse/translator/behavioural_tests.rs::should_default_claude_tool_type_is_provider_scoped"]
fn should_default_claude_tool_type_is_provider_scoped_translate() {
    let _tools = claude_tool_defs();
    panic!("run via: cargo test --bin 9router-rs behavioural_tests");
}

#[test]
#[ignore = "Runs in binary unit tests: open-sse/translator/behavioural_tests.rs::responses_function_call_arguments_become_string"]
fn responses_function_call_arguments_become_string_translate() {
    panic!("run via: cargo test --bin 9router-rs behavioural_tests");
}

#[test]
#[ignore = "Runs in binary unit tests: open-sse/translator/behavioural_tests.rs::openai_reasoning_effort_sets_claude_summarized_thinking"]
fn openai_reasoning_effort_sets_claude_summarized_thinking_translate() {
    panic!("run via: cargo test --bin 9router-rs behavioural_tests");
}
