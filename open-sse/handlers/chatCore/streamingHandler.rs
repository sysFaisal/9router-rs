//! Port dari `open-sse/handlers/chatCore/streamingHandler.js` 1:1.
//!
//! ponytail (seam IO): JS `providerResponse` (fetch `Response` dengan body
//! stream) direpresentasikan [`CoreUpstreamResponse`] (status + headers +
//! body ter-buffer) — sama seperti `sseToJsonHandler.rs`/`nonStreamingHandler.rs`.
//! `chatCore.rs` (koordinator) meneruskan upstream + [`StreamingContext`] ke
//! [`handle_streaming_response`]; hasil `success=false` membawa JSON error
//! persis asal (`{error:{message:"[status]: ..."}}`), hasil sukses membawa
//! bytes SSE tertransformasi + headers SSE/CORS + forwarded upstream.
//! Pipe ter-buffer: [`PipeState`] dipakai untuk tap watchdog persis asal;
//! `handle_error` pada controller dipanggil di blok non-SSE persis asal.
//! Callback `on_stream_complete`/`on_request_success` tidak diikat di struct
//! ini (callback Rust tidak bisa disimpan di Value) — pemanggil wiring
//! [`build_on_stream_complete`] secara manual bila perlu; detail awal
//! (`saveRequestDetail`) diteruskan via `initial_detail` pada hasil.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use crate::db::driver::DbPool;
use crate::db::repos::requestDetailsRepo;
// ponytail: `HTTP_STATUS` runtimeConfig penuh belum terport; nilai lokal
// (504 persis asal, lihat `runtimeConfig.rs` batch-3 http_status).
const GATEWAY_TIMEOUT: u16 = 504;
use crate::open_sse_handlers_chat_core_request_detail::{
    build_request_detail, extract_request_config, format_done_line,
};
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::needs_translation;
use crate::open_sse_utils_request_logger::RequestLogger;
use crate::open_sse_utils_responses_stream_helpers::build_aborted_responses_terminal_bytes;
use crate::open_sse_utils_sse_constants::SSE_HEADERS_CORS;
use crate::open_sse_utils_stream::{
    create_passthrough_stream_with_logger, create_sse_transform_stream_with_logger,
};
use crate::open_sse_utils_stream_handler::{stream_stall_timeout_ms, PipeState, StreamController};
use crate::open_sse_utils_stream_helpers::build_stream_error_bytes;
use crate::open_sse_utils_upstream_headers::upstream_response_headers;

/// `CODEX_SOURCE_TO_TARGET` asal.
fn codex_source_to_target(source_format: &str) -> Option<&'static str> {
    match source_format {
        FORMATS::OPENAI_RESPONSES => Some(FORMATS::OPENAI_RESPONSES),
        FORMATS::CLAUDE => Some(FORMATS::CLAUDE),
        FORMATS::ANTIGRAVITY => Some(FORMATS::ANTIGRAVITY),
        FORMATS::GEMINI => Some(FORMATS::ANTIGRAVITY),
        FORMATS::GEMINI_CLI => Some(FORMATS::ANTIGRAVITY),
        _ => None,
    }
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/chatCore/streamingHandler.js"
}

/// Padanan `providerResponse` JS yang ter-buffer (lihat header modul).
#[derive(Debug, Clone)]
pub struct CoreUpstreamResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub content_type: String,
    pub body: Vec<u8>,
}

impl CoreUpstreamResponse {
    pub fn header(&self, name: &str) -> Option<String> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    }
}

/// Konteks `handleStreamingResponse({...})` asal (tanpa callback — lihat header).
pub struct StreamingContext {
    pub provider: String,
    pub model: String,
    pub source_format: String,
    pub target_format: String,
    pub user_agent: Option<String>,
    pub body: Option<Value>,
    pub stream: Option<Value>,
    pub translated_body: Option<Value>,
    pub final_body: Option<Value>,
    pub request_start_ms: u128,
    pub connection_id: Option<String>,
    pub req_logger: Option<RequestLogger>,
    pub tool_name_map: Option<HashMap<String, String>>,
    pub custom_tool_names: Option<HashSet<String>>,
    pub stream_detail_id: Option<String>,
    pub pxpipe: Option<Value>,
    pub req_tag: String,
    pub api_key: Option<String>,
    pub credentials: Option<Value>,
    pub client_raw_request: Option<Value>,
}

pub struct StreamingOutcome {
    pub success: bool,
    pub status: u16,
    pub body: Value,
    pub sse_bytes: Vec<u8>,
    pub headers: Vec<(String, String)>,
    pub initial_detail: Value,
}

/// `PROVIDERS[provider]?.format` asal (registry Rust).
fn provider_format(provider: &str) -> Option<&'static str> {
    crate::registry::by_id(provider)
        .and_then(|d| d.jget(&["transport", "format"]))
        .and_then(|v| v.as_str())
}

/// `PROVIDERS[provider]?.stallTimeoutMs || STREAM_STALL_TIMEOUT_MS` asal.
fn provider_stall_timeout_ms(provider: &str) -> i64 {
    let configured = crate::registry::by_id(provider)
        .and_then(|d| d.jget(&["transport", "stallTimeoutMs"]))
        .and_then(|v| v.as_f64())
        .filter(|n| *n != 0.0);
    configured.map(|n| n as i64).unwrap_or_else(|| stream_stall_timeout_ms() as i64)
}

/// `buildTransformStream({...})` asal — memilih stream transform/passthrough.
///
/// `on_stream_complete` adalah callback sinkron Rust; caller yang perlu
/// completion tracking mengikatnya lewat [`StreamingArgs::on_stream_complete`]
/// di [`build_transform_stream`] langsung.
#[allow(clippy::too_many_arguments)]
pub fn build_transform_stream(
    provider: &str,
    source_format: &str,
    target_format: &str,
    user_agent: Option<&str>,
    req_logger: Option<RequestLogger>,
    tool_name_map: Option<HashMap<String, String>>,
    custom_tool_names: Option<Vec<String>>,
    model: Option<&str>,
    connection_id: Option<&str>,
    body: Option<Value>,
    on_stream_complete: Option<Box<dyn FnMut(crate::open_sse_utils_stream::StreamComplete, Option<Value>, Option<u128>)>>,
    api_key: Option<&str>,
    credentials: Option<Value>,
) -> crate::open_sse_utils_stream::SseStream {
    let ua_lower = user_agent.map(|u| u.to_lowercase());
    // Client yang sudah bicara Responses native (Droid, Codex CLI/TUI/exec):
    // jangan diterjemahkan lagi. UA Codex 0.179+ = `codex_exec/<ver>`, yang
    // lebih baru = `codex_cli_rs/<ver>`; `codex-cli` hanya UA lama.
    let is_droid_cli = ua_lower
        .as_ref()
        .map(|u| {
            u.contains("droid")
                || u.contains("codex-cli")
                || u.contains("codex_cli_rs")
                || u.contains("codex_exec")
                || u.contains("codex-tui")
        })
        .unwrap_or(false);
    let is_responses_provider = provider_format(provider) == Some(FORMATS::OPENAI_RESPONSES);
    let needs_codex_translation = is_responses_provider
        && target_format == FORMATS::OPENAI_RESPONSES
        && !is_droid_cli;

    if needs_codex_translation {
        let codex_target = codex_source_to_target(source_format).unwrap_or(FORMATS::OPENAI);
        return create_sse_transform_stream_with_logger(
            FORMATS::OPENAI_RESPONSES,
            codex_target,
            Some(provider),
            req_logger,
            tool_name_map,
            model,
            connection_id,
            body,
            on_stream_complete,
            api_key,
            custom_tool_names,
            credentials,
        );
    }

    if needs_translation(target_format, source_format) {
        return create_sse_transform_stream_with_logger(
            target_format,
            source_format,
            Some(provider),
            req_logger,
            tool_name_map,
            model,
            connection_id,
            body,
            on_stream_complete,
            api_key,
            custom_tool_names,
            credentials,
        );
    }

    create_passthrough_stream_with_logger(
        Some(provider),
        req_logger,
        model,
        connection_id,
        body,
        on_stream_complete,
        api_key,
        tool_name_map,
    )
}

fn strip_html_tags(text: &str) -> String {
    // `.replace(/<[^>]*>/g, "")` asal.
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '<' {
            for next in chars.by_ref() {
                if next == '>' {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn extract_title(body_text: &str) -> String {
    // `/<title>([^<]+)<\/title>/i` asal.
    let lower = body_text.to_lowercase();
    let Some(start) = lower.find("<title>") else {
        return String::new();
    };
    let after = &lower[start + "<title>".len()..];
    let Some(end_rel) = after.find('<') else {
        return String::new();
    };
    body_text[start + "<title>".len()..start + "<title>".len() + end_rel].to_string()
}

/// Sanitasi judul asal: strip tag, collapse CRLF, trim, slice 160.
pub fn sanitize_non_sse_title(body_text: &str) -> String {
    let raw_title = extract_title(body_text);
    let no_tags = strip_html_tags(&raw_title);
    let collapsed = no_tags
        .split(['\r', '\n'])
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let trimmed = collapsed.trim();
    // `.slice(0, 160)` per code unit JS — untuk judul ASCII luar rentang ini
    // identik char-wise.
    trimmed.chars().take(160).collect()
}

/// `handleStreamingResponse({...})` asal — varian seam ter-buffer.
#[allow(clippy::too_many_arguments)]
pub fn handle_streaming_response(
    upstream: &CoreUpstreamResponse,
    ctx: &StreamingContext,
    stream_controller: Option<&StreamController>,
    on_stream_complete: Option<Box<dyn FnMut(crate::open_sse_utils_stream::StreamComplete, Option<Value>, Option<u128>)>>,
) -> StreamingOutcome {
    let upstream_content_type = upstream.content_type.to_lowercase();
    let is_ollama_ndjson = upstream_content_type.contains("application/x-ndjson")
        && provider_format(&ctx.provider) == Some(FORMATS::OLLAMA);

    let now_ms = chrono::Utc::now().timestamp_millis().max(0) as u128;
    let elapsed_ms = now_ms.saturating_sub(ctx.request_start_ms) as i64;
    let provider_request = ctx
        .final_body
        .clone()
        .filter(|v| !v.is_null())
        .or_else(|| ctx.translated_body.clone())
        .unwrap_or(Value::Null);
    let initial_detail = build_request_detail(
        &json!({
            "provider": ctx.provider,
            "model": ctx.model,
            "connectionId": ctx.connection_id,
            "latency": {"ttft": 0, "total": elapsed_ms},
            "tokens": {"prompt_tokens": 0, "completion_tokens": 0},
            "request": extract_request_config(
                ctx.body.as_ref().unwrap_or(&Value::Null),
                ctx.stream.as_ref().unwrap_or(&Value::Null),
            ),
            "providerRequest": provider_request,
            "providerResponse": "[Streaming - raw response not captured]",
            "response": {"content": "[Streaming in progress...]", "thinking": Value::Null, "type": "streaming"},
            "pxpipe": ctx.pxpipe.clone().unwrap_or(Value::Null),
            "status": "success",
        }),
        Some(&json!({"id": ctx.stream_detail_id})),
    );

    if !upstream_content_type.is_empty()
        && !is_ollama_ndjson
        && !upstream_content_type.contains("text/event-stream")
        && !upstream_content_type.contains("application/json")
    {
        let body_text = String::from_utf8_lossy(&upstream.body).to_string();
        let sanitized_title = sanitize_non_sse_title(&body_text);
        let short_body = if body_text.chars().count() < 200 {
            let stripped = strip_html_tags(&body_text);
            stripped.trim().chars().take(160).collect::<String>()
        } else {
            String::new()
        };
        let short_msg = if !sanitized_title.is_empty() {
            sanitized_title
        } else if !short_body.is_empty() {
            short_body
        } else {
            format!("Upstream returned non-SSE response ({upstream_content_type})")
        };
        let status = if upstream.status == 0 { 502 } else { upstream.status };
        let log_msg = format!(
            "BLOCKED {status} · {}/{ } · non-SSE ({upstream_content_type})\n    {short_msg}",
            ctx.provider, ctx.model
        );
        // `log?.errorLine` asal; bila logger Rust tersedia pakai itu, selain itu warn.
        if !ctx.req_tag.is_empty() {
            crate::stub_sse_utils_logger::error_line(&ctx.req_tag, "✗", &log_msg);
        } else {
            tracing::warn!(
                "[STREAM] {} | {} | blocked pipe: {} [{}]",
                ctx.provider,
                ctx.model,
                short_msg,
                status
            );
        }
        if let Some(controller) = stream_controller {
            controller.handle_error("Error", &format!("upstream non-SSE: {status}"), None);
        }
        return StreamingOutcome {
            success: false,
            status,
            body: json!({"error": {"message": format!("[{status}]: {short_msg}")}}),
            sse_bytes: Vec::new(),
            headers: vec![
                ("Content-Type".to_string(), "application/json".to_string()),
                ("Access-Control-Allow-Origin".to_string(), "*".to_string()),
            ],
            initial_detail,
        };
    }

    let mut transform = build_transform_stream(
        &ctx.provider,
        &ctx.source_format,
        &ctx.target_format,
        ctx.user_agent.as_deref(),
        ctx.req_logger.clone(),
        ctx.tool_name_map.clone(),
        ctx.custom_tool_names.as_ref().map(|s| s.iter().cloned().collect()),
        Some(&ctx.model),
        ctx.connection_id.as_deref(),
        ctx.body.clone(),
        on_stream_complete,
        ctx.api_key.as_deref(),
        ctx.credentials.clone(),
    );

    // Terminal bytes pada abort (persis asal).
    let is_responses_passthrough =
        ctx.source_format == FORMATS::OPENAI_RESPONSES && ctx.target_format == FORMATS::OPENAI_RESPONSES;
    let _on_abort_terminal: Box<dyn Fn(&str) -> Vec<u8>> = if is_responses_passthrough {
        Box::new(|_| build_aborted_responses_terminal_bytes())
    } else {
        let fmt = ctx.source_format.clone();
        Box::new(move |message: &str| {
            build_stream_error_bytes(GATEWAY_TIMEOUT, message, &fmt)
        })
    };

    let stall_ms = provider_stall_timeout_ms(&ctx.provider);
    let mut pipe = PipeState::new(Some(stall_ms.max(0) as u64));
    pipe.on_chunk(upstream.body.len());

    let mut sse_bytes = transform.push_chunk(&upstream.body);
    sse_bytes.extend_from_slice(&transform.flush());
    pipe.on_upstream_eof();

    let mut headers: Vec<(String, String)> = SSE_HEADERS_CORS
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    for (name, value) in upstream_response_headers(Some(&upstream.headers)) {
        if let Some(entry) = headers.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(&name)) {
            entry.1 = value;
        } else {
            headers.push((name, value));
        }
    }

    StreamingOutcome {
        success: true,
        status: if upstream.status == 0 { 200 } else { upstream.status },
        body: Value::Null,
        sse_bytes,
        headers,
        initial_detail,
    }
}

/// Helper persist detail awal (JS fire-and-forget dengan catch log).
pub async fn save_streaming_initial_detail(db: &DbPool, detail: &Value) {
    if let Err(err) = requestDetailsRepo::save_request_detail(db, detail).await {
        tracing::error!("[RequestDetail] Failed to save streaming request: {err}");
    }
}

/// `buildOnStreamComplete({...})` asal — mengembalikan closure completion
/// yang pemanggil jalankan saat stream selesai. Detail disimpan lewat
/// `db` (bila diberikan) karena Rust tidak punya `usageDb` global seperti JS;
/// `saveUsageStats` tetap dipanggil persis asal.
#[allow(clippy::too_many_arguments)]
pub fn build_on_stream_complete(
    db: Option<DbPool>,
    provider: &str,
    model: &str,
    connection_id: Option<&str>,
    api_key: Option<&str>,
    request_start_ms: u128,
    body: Option<&Value>,
    stream: Option<&Value>,
    final_body: Option<&Value>,
    translated_body: Option<&Value>,
    client_raw_request: Option<&Value>,
    pxpipe: Option<&Value>,
    req_tag: &str,
) -> (Box<dyn FnMut(crate::open_sse_utils_stream::StreamComplete, Option<Value>, Option<u128>)>, String) {
    // `${Date.now()}-${Math.random().toString(36).slice(2, 11)}` asal.
    let now_ms = chrono::Utc::now().timestamp_millis().max(0);
    let suffix: String = {
        let mut x = (now_ms as u64).wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let mut s = String::new();
        for _ in 0..9 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let digit = (x % 36) as u32;
            let c = if digit < 10 {
                char::from_digit(digit, 10).unwrap()
            } else {
                char::from_u32(b'a' as u32 + digit - 10).unwrap()
            };
            s.push(c);
        }
        s
    };
    let stream_detail_id = format!("{now_ms}-{suffix}");

    let provider = provider.to_string();
    let model = model.to_string();
    let connection_id = connection_id.map(str::to_string);
    let api_key = api_key.map(str::to_string);
    let body_v = body.cloned();
    let stream_v = stream.cloned();
    let final_v = final_body.cloned();
    let translated_v = translated_body.cloned();
    let client_raw = client_raw_request.cloned();
    let pxpipe_v = pxpipe.cloned();
    let req_tag = req_tag.to_string();
    let detail_id = stream_detail_id.clone();

    let on_complete: Box<dyn FnMut(crate::open_sse_utils_stream::StreamComplete, Option<Value>, Option<u128>)> =
        Box::new(move |content_obj, usage, ttft_at| {
            let now = chrono::Utc::now().timestamp_millis().max(0) as u128;
            let ttft_ms = match ttft_at {
                Some(t) => t.saturating_sub(request_start_ms) as i64,
                None => now.saturating_sub(request_start_ms) as i64,
            };
            let total_ms = now.saturating_sub(request_start_ms) as i64;
            let latency = json!({"ttft": ttft_ms, "total": total_ms});
            let safe_content = if content_obj.content.is_empty() {
                "[Empty streaming response]".to_string()
            } else {
                content_obj.content.clone()
            };
            let safe_thinking = if content_obj.thinking.is_empty() {
                Value::Null
            } else {
                Value::String(content_obj.thinking.clone())
            };
            let detail = build_request_detail(
                &json!({
                    "provider": provider,
                    "model": model,
                    "connectionId": connection_id,
                    "latency": latency,
                    "tokens": usage.clone().unwrap_or_else(|| json!({"prompt_tokens": 0, "completion_tokens": 0})),
                    "request": extract_request_config(
                        body_v.as_ref().unwrap_or(&Value::Null),
                        stream_v.as_ref().unwrap_or(&Value::Null),
                    ),
                    "providerRequest": final_v.clone().filter(|v| !v.is_null()).or_else(|| translated_v.clone()).unwrap_or(Value::Null),
                    "providerResponse": safe_content,
                    "response": {"content": safe_content, "thinking": safe_thinking, "type": "streaming"},
                    "pxpipe": pxpipe_v.clone().unwrap_or(Value::Null),
                    "status": "success",
                }),
                Some(&json!({"id": detail_id})),
            );
            if let Some(db) = &db {
                let db2 = db.clone();
                tokio::spawn(async move {
                    if let Err(err) = requestDetailsRepo::save_request_detail(&db2, &detail).await {
                        tracing::error!("[RequestDetail] Failed to update streaming content: {err}");
                    }
                });
            }
            if let Some(db) = &db {
                let db2 = db.clone();
                let endpoint = client_raw.as_ref().and_then(|c| c.get("endpoint")).and_then(Value::as_str).map(str::to_string);
                let usage_v = usage.clone();
                let provider_c = provider.clone();
                let model_c = model.clone();
                let conn_c = connection_id.clone();
                let api_key_c = api_key.clone();
                tokio::spawn(async move {
                    crate::open_sse_handlers_chat_core_request_detail::save_usage_stats(
                        &db2,
                        Some(&provider_c),
                        Some(&model_c),
                        usage_v.as_ref(),
                        conn_c.as_deref(),
                        api_key_c.as_deref(),
                        endpoint.as_deref(),
                        "STREAM USAGE",
                        true,
                    )
                    .await;
                });
            }
            crate::stub_sse_utils_logger::line(req_tag_ref(&req_tag), "📊", &format_done_line(usage.as_ref(), Some(&latency)));
        });

    (on_complete, stream_detail_id)
}

fn req_tag_ref(tag: &str) -> &str {
    tag
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_sse_blocked_and_sanitized() {
        let upstream = CoreUpstreamResponse {
            status: 502,
            headers: vec![("content-type".into(), "text/html".into())],
            content_type: "text/html; charset=utf-8".into(),
            body: b"<html><head><title>Bad <b>Gateway</b> 502</title></head><body>x</body></html>".to_vec(),
        };
        let ctx = StreamingContext {
            provider: "openai".into(),
            model: "gpt-4o".into(),
            source_format: FORMATS::OPENAI.into(),
            target_format: FORMATS::OPENAI.into(),
            user_agent: None,
            body: None,
            stream: None,
            translated_body: None,
            final_body: None,
            request_start_ms: 0,
            connection_id: None,
            req_logger: None,
            tool_name_map: None,
            custom_tool_names: None,
            stream_detail_id: Some("d1".into()),
            pxpipe: None,
            req_tag: "🟢".into(),
            api_key: None,
            credentials: None,
            client_raw_request: None,
        };
        let out = handle_streaming_response(&upstream, &ctx, None, None);
        assert!(!out.success);
        assert_eq!(out.status, 502);
        let msg = out.body["error"]["message"].as_str().unwrap();
        assert!(msg.starts_with("[502]: "), "{msg}");
        assert!(!msg.contains("<b>"), "{msg}");
    }

    #[test]
    fn ollama_ndjson_not_blocked() {
        // Provider ollama-local berformat ollama di registry; upstream ndjson
        // harus lolos blok non-SSE (isOllamaNdjson).
        let upstream = CoreUpstreamResponse {
            status: 200,
            headers: vec![],
            content_type: "application/x-ndjson".into(),
            body: b"{\"message\":{\"content\":\"hi\"}}\n".to_vec(),
        };
        let ctx = StreamingContext {
            provider: "ollama-local".into(),
            model: "llama3".into(),
            source_format: FORMATS::OLLAMA.into(),
            target_format: FORMATS::OLLAMA.into(),
            user_agent: None,
            body: None,
            stream: None,
            translated_body: None,
            final_body: None,
            request_start_ms: 0,
            connection_id: None,
            req_logger: None,
            tool_name_map: None,
            custom_tool_names: None,
            stream_detail_id: None,
            pxpipe: None,
            req_tag: String::new(),
            api_key: None,
            credentials: None,
            client_raw_request: None,
        };
        let out = handle_streaming_response(&upstream, &ctx, None, None);
        assert!(out.success, "ollama ndjson must pass: {:?}", out.body);
    }
}
