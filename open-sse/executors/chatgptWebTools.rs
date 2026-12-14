//! Port dari 9router `open-sse/executors/chatgptWebTools.js` (119 baris).
//!
//! Helper emulasi tool-call untuk executor web-cookie (Perplexity Web,
//! Gemini Web, dst.): parsing `<tool>{...}</tool>` pada response JSON
//! tuntas menjadi OpenAI `tool_calls`, lalu replay sebagai SSE tuntas
//! bila streaming. File ini BUKAN provider executor (asal bernama dari
//! pemanggil pertama, tetapi dipakai bersama): tidak ada varian
//! `Executor`/`SPECIALIZED_PROVIDERS`/`get_executor` untuknya — `index.js`
//! asal juga tidak mendaftarkannya sebagai executor.
//!
//! Export asal: `buildToolModeResponse -> build_tool_mode_response`
//! (satu-satunya export publik; `applyToolCallsToJsonResponse`,
//! `toolCompletionToSseStream`, `sseChunk` adalah fungsi lokal asal).
//!
//! Perbedaan yang dipaksa port:
//! - `Response` JS (`fetch`) menjadi `reqwest::Response` yang dibangun
//!   ulang lewat `http::Response` (pola `claude.rs::rebuild_response`),
//!   tanpa crate baru. Kegagalan parse JSON mempertahankan body/status
//!   apa adanya (asal: catch mengembalikan body mentah), header tetap
//!   `application/json` / `SSE_HEADERS` (status streaming selalu 200).
//! - Body streaming dibangun sebagai `String` tuntas (JS:
//!   `ReadableStream` enqueue chunk per tool call); hasil byte dan urutan
//!   token SSE sama dengan asal.
//! - `meta` asal `{idSeed, cid, created, model}` menjadi struct
//!   [`ToolModeMeta`]; `idSeed` default `"cgpt"` persis asal.
//! - `bufferedJson.ok` menjadi parameter `ok: bool` eksplisit (asal
//!   membaca `.ok` Response fetch); `response.text()`/`.json()` JS
//!   diwakili body `String` input dan parse `serde_json`.
//!
//! Nama fungsi mengikuti mapping: `applyToolCallsToJsonResponse ->
//! apply_tool_calls_to_json_response`, `toolCompletionToSseStream ->
//! tool_completion_to_sse_stream`, `sseChunk -> sse_chunk`.

#![allow(dead_code)]

use serde_json::{json, Value};

use crate::open_sse_translator::web_tools::build_tool_aware_result;

/// `SSE_HEADERS` asal.
pub const SSE_HEADERS: &[(&str, &str)] = &[
    ("Content-Type", "text/event-stream"),
    ("Cache-Control", "no-cache"),
    ("X-Accel-Buffering", "no"),
];

/// `meta` asal `buildToolModeResponse(bufferedJson, requestedTools, stream, meta)`.
#[derive(Debug, Clone)]
pub struct ToolModeMeta {
    /// `meta.idSeed ?? "cgpt"`.
    pub id_seed: Option<String>,
    /// `meta.cid`.
    pub cid: String,
    /// `meta.created`.
    pub created: i64,
    /// `meta.model`.
    pub model: String,
}

/// `sseChunk(data)` — `data: <json>\n\n`.
fn sse_chunk(data: &Value) -> String {
    format!("data: {}\n\n", serde_json::to_string(data).unwrap_or_default())
}

/// Bangun ulang `reqwest::Response` dari status/header/body teks
/// (pola `claude.rs::rebuild_response`; tanpa crate baru).
fn rebuild_response(status: u16, headers: &[(&str, &str)], body: String) -> reqwest::Response {
    let mut builder = axum::http::Response::builder().status(status);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let http_response = builder.body(body).expect("valid response builder");
    reqwest::Response::from(http_response)
}

/// `applyToolCallsToJsonResponse(response, requestedTools, idSeed)` —
/// parse `<tool>` dari `choices[0].message.content` JSON tuntas; gagal
/// parse mempertahankan body/status apa adanya (asal: catch).
async fn apply_tool_calls_to_json_response(
    response: reqwest::Response,
    requested_tools: Option<&[Value]>,
    id_seed: &str,
) -> reqwest::Response {
    let status = response.status().as_u16();
    let body_text = response
        .text()
        .await
        .unwrap_or_default();
    match serde_json::from_str::<Value>(&body_text) {
        Ok(mut json_value) => {
            let raw_content = json_value
                .get("choices")
                .and_then(Value::as_array)
                .and_then(|choices| choices.first())
                .and_then(|choice| choice.get("message"))
                .and_then(|message| message.get("content"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let outcome = build_tool_aware_result(
                &raw_content,
                requested_tools,
                id_seed,
            );
            if let Some(tool_calls) = outcome.tool_calls {
                if let Some(choice) = json_value
                    .get_mut("choices")
                    .and_then(Value::as_array_mut)
                    .and_then(|choices| choices.first_mut())
                {
                    if let Value::Object(choice_obj) = choice {
                        choice_obj.insert(
                            "message".to_string(),
                            json!({
                                "role": "assistant",
                                "content": Value::Null,
                                "tool_calls": tool_calls,
                            }),
                        );
                        choice_obj.insert(
                            "finish_reason".to_string(),
                            Value::String(outcome.finish_reason),
                        );
                    }
                }
            } else if let Some(content) = json_value
                .get_mut("choices")
                .and_then(Value::as_array_mut)
                .and_then(|choices| choices.first_mut())
                .and_then(|choice| choice.get_mut("message"))
                .and_then(|message| message.get_mut("content"))
            {
                *content = Value::String(outcome.content);
            }
            let body = serde_json::to_string(&json_value).unwrap_or_default();
            rebuild_response(status, &[("Content-Type", "application/json")], body)
        }
        Err(_) => rebuild_response(
            status,
            &[("Content-Type", "application/json")],
            body_text,
        ),
    }
}

/// `toolCompletionToSseStream(completion, cid, created, model)` — replay
/// `chat.completion` sebagai SSE tuntas: chunk role, satu delta per tool
/// call (selalu dengan `index`), chunk terminal `finish_reason`, lalu
/// `[DONE]`; tanpa tool_calls satu delta content terminal.
fn tool_completion_to_sse_stream(
    completion: &Value,
    cid: &str,
    created: i64,
    model: &str,
) -> String {
    let choice = completion
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .cloned()
        .unwrap_or(Value::Null);
    let message = choice
        .get("message")
        .cloned()
        .unwrap_or(Value::Null);
    let finish_reason = choice
        .get("finish_reason")
        .and_then(Value::as_str)
        .unwrap_or("stop")
        .to_string();
    let chunk = |delta: Value, fr: Option<&str>| -> String {
        sse_chunk(&json!({
            "id": cid,
            "object": "chat.completion.chunk",
            "created": created,
            "model": model,
            "system_fingerprint": Value::Null,
            "choices": [{
                "index": 0,
                "delta": delta,
                "finish_reason": fr.map(|s| Value::String(s.to_string())).unwrap_or(Value::Null),
                "logprobs": Value::Null,
            }],
        }))
    };
    let mut out = String::new();
    out.push_str(&chunk(json!({ "role": "assistant" }), None));
    let tool_calls = message.get("tool_calls").cloned().unwrap_or(Value::Null);
    if let Some(calls) = tool_calls.as_array() {
        if !calls.is_empty() {
            for (index, call) in calls.iter().enumerate() {
                let mut with_index = serde_json::Map::new();
                with_index.insert("index".to_string(), json!(index));
                if let Some(call_obj) = call.as_object() {
                    for (key, value) in call_obj {
                        with_index.insert(key.clone(), value.clone());
                    }
                }
                out.push_str(&chunk(
                    json!({ "tool_calls": [Value::Object(with_index)] }),
                    None,
                ));
            }
            out.push_str(&chunk(json!({}), Some(&finish_reason)));
        } else {
            let content = message
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            out.push_str(&chunk(json!({ "content": content }), Some(&finish_reason)));
        }
    } else {
        let content = message
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        out.push_str(&chunk(json!({ "content": content }), Some(&finish_reason)));
    }
    out.push_str("data: [DONE]\n\n");
    out
}

/// `buildToolModeResponse(bufferedJson, requestedTools, stream, meta)` —
/// bentuk tool-mode: `!ok` mengembalikan apa adanya; non-streaming
/// mengembalikan JSON completion yang sudah direwrite; streaming
/// mengembalikan replay SSE (status 200, `SSE_HEADERS`).
pub async fn build_tool_mode_response(
    buffered_json: reqwest::Response,
    requested_tools: Option<&[Value]>,
    stream: bool,
    meta: &ToolModeMeta,
) -> reqwest::Response {
    if !buffered_json.status().is_success() {
        return buffered_json;
    }
    let id_seed = meta.id_seed.as_deref().unwrap_or("cgpt");
    let json_response =
        apply_tool_calls_to_json_response(buffered_json, requested_tools, id_seed).await;
    if !stream {
        return json_response;
    }
    let completion = json_response.json::<Value>().await.unwrap_or(Value::Null);
    let body = tool_completion_to_sse_stream(&completion, &meta.cid, meta.created, &meta.model);
    rebuild_response(200, SSE_HEADERS, body)
}

pub fn module_name() -> &'static str {
    "open-sse/executors/chatgptWebTools.js"
}
