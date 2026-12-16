//! Port dari 9router `open-sse/utils/geminiLongDecode.js` (231 baris).
//!
//! Adaptasi ke model Rust `reqwest::Response`: hop berikutnya adalah
//! closure `FnMut(String) -> Fut<Output = Option<reqwest::Response>>`
//! yang mengirim ulang request identik dengan `continuationToken`
//! (pemanggil di executor). Stream digabung via `futures_util::stream::unfold`
//! membaca `bytes_stream` per hop; token tidak pernah di-log (hanya
//! prefix/status/hop-count), sama seperti asal.
//!
//! ponytail: dideklarasikan lokal SATU tempat di tree-root executors
//! (`open-sse/executors/index.rs` sebagai `gemini_long_decode`) karena
//! belum terdaftar di `src/main.rs`; koordinator hoist bila perlu.

#![allow(dead_code)]

use std::future::Future;
use std::pin::Pin;

use futures_util::StreamExt;
use serde_json::{Map, Value as JsonValue};

/// `GEMINI_HOP_OUTPUT_TOKENS` asal.
pub const GEMINI_HOP_OUTPUT_TOKENS: i64 = 65536;
/// `GEMINI_LONG_DECODE_MAX_OUTPUT` asal.
pub const GEMINI_LONG_DECODE_MAX_OUTPUT: i64 = 1048576;
/// `GEMINI_FINISH_CONTINUATION` asal.
pub const GEMINI_FINISH_CONTINUATION: &str = "CONTINUATION";
// `GEMINI_FINISH_MAX_TOKENS` asal (non-export di JS).
const GEMINI_FINISH_MAX_TOKENS: &str = "MAX_TOKENS";
// `MAX_HOPS` asal: 1M / 64K = 16 hops; cap hanya guard runaway.
const MAX_HOPS: usize = 20;

/// `supportsGeminiLongDecode(provider, model)` asal:
/// `getCapabilitiesForModel(provider, model)?.longDecode === true`.
pub fn supports_gemini_long_decode(provider: &str, model: &str) -> bool {
    crate::providers_capabilities::get_capabilities_for_model(Some(provider), model).long_decode
        .unwrap_or(false)
}

/// `wantsGeminiLongDecode(provider, model, generationConfig)` asal:
/// `maxOutputTokens > 65536 && supports...`.
pub fn wants_gemini_long_decode(
    provider: &str,
    model: &str,
    generation_config: Option<&JsonValue>,
) -> bool {
    let max_out = generation_config
        .and_then(|g| g.get("maxOutputTokens"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    max_out > GEMINI_HOP_OUTPUT_TOKENS as f64 && supports_gemini_long_decode(provider, model)
}

// --- unwrap/readContinuation/addGeminiUsage ---

fn unwrap<'a>(obj: &'a JsonValue) -> &'a JsonValue {
    if obj.is_object()
        && !obj.as_object().map(|m| m.contains_key("candidates")).unwrap_or(false)
        && obj.get("response").map(|r| r.is_object()).unwrap_or(false)
    {
        obj.get("response").unwrap()
    } else {
        obj
    }
}

fn read_continuation(resp: &JsonValue) -> (Option<JsonValue>, Option<String>) {
    let cand = resp
        .get("candidates")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .cloned();
    let is_cont = cand
        .as_ref()
        .and_then(|c| c.get("finishReason"))
        .and_then(|f| f.as_str())
        == Some(GEMINI_FINISH_CONTINUATION);
    let token = if is_cont {
        cand.as_ref()
            .and_then(|c| c.get("continuationToken"))
            .and_then(|t| t.as_str())
            .map(str::to_string)
            .or_else(|| {
                resp.get("continuationToken")
                    .and_then(|t| t.as_str())
                    .map(str::to_string)
            })
    } else {
        None
    };
    (cand, token)
}

/// `addGeminiUsage(total, usage)` asal: field numerik dijumlah, lainnya
/// (termasuk non-object) memakai nilai terbaru; total selalu object baru.
pub fn add_gemini_usage(total: &JsonValue, usage: Option<&JsonValue>) -> JsonValue {
    let Some(usage) = usage.filter(|u| u.is_object()) else {
        return total.clone();
    };
    let mut out: Map<String, JsonValue> = total
        .as_object()
        .cloned()
        .unwrap_or_default();
    for (k, v) in usage.as_object().unwrap() {
        if let Some(n) = v.as_f64() {
            let prev = out.get(k).and_then(|p| p.as_f64()).unwrap_or(0.0);
            out.insert(
                k.clone(),
                serde_json::json!(prev + n),
            );
        } else {
            out.insert(k.clone(), v.clone());
        }
    }
    JsonValue::Object(out)
}

fn rebuilt_headers(source: &reqwest::header::HeaderMap) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (k, v) in source.iter() {
        let ks = k.as_str().to_lowercase();
        if ks == "content-length" || ks == "content-encoding" {
            continue;
        }
        if let Ok(vs) = v.to_str() {
            out.push((k.as_str().to_string(), vs.to_string()));
        }
    }
    out
}

fn json_response_from(
    status: u16,
    headers: &[(String, String)],
    text: String,
) -> reqwest::Response {
    let mut builder = axum::http::Response::builder().status(status);
    for (k, v) in headers {
        builder = builder.header(k, v);
    }
    let http_response = builder.body(text).expect("valid rebuilt response");
    reqwest::Response::from(http_response)
}

// --- non-streaming: continueGeminiJson ---

type NextHopFuture = Pin<Box<dyn Future<Output = Option<reqwest::Response>> + Send>>;

/// Closure hop berikutnya: kirim request identik dengan token.
pub type NextHop = Box<dyn FnMut(String) -> NextHopFuture + Send>;

async fn safe_next_hop(
    next_hop: &mut NextHop,
    token: &str,
) -> Option<reqwest::Response> {
    match next_hop(token.to_string()).await {
        Some(resp) if resp.status().is_success() => Some(resp),
        Some(resp) => {
            let status = resp.status();
            let detail = resp.text().await.unwrap_or_default();
            tracing::warn!(
                target: "LONG_DECODE",
                "continuation hop failed: {status} {}",
                detail.chars().take(200).collect::<String>()
            );
            None
        }
        None => None,
    }
}

/// `continueGeminiJson(firstResponse, nextHop, {log})` asal: gabung semua
/// hop jadi satu generateContent response. Hop gagal -> finish MAX_TOKENS.
pub async fn continue_gemini_json(
    first_response: reqwest::Response,
    next_hop: &mut NextHop,
) -> reqwest::Response {
    let status = first_response.status().as_u16();
    let headers = rebuilt_headers(first_response.headers());
    let text = first_response.text().await.unwrap_or_default();
    let root: JsonValue = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(_) => return json_response_from(status, &headers, text),
    };
    let first = unwrap(&root).clone();
    let (mut cand, mut token) = read_continuation(&first);
    let role = cand
        .as_ref()
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("role"))
        .and_then(|r| r.as_str())
        .unwrap_or("model")
        .to_string();
    let mut parts: Vec<JsonValue> = cand
        .as_ref()
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.as_array())
        .cloned()
        .unwrap_or_default();
    let mut usage = add_gemini_usage(&JsonValue::Object(Map::new()), first.get("usageMetadata"));
    let mut last = first.clone();
    let mut hops = 1usize;

    while token.is_some() && hops < MAX_HOPS {
        let tok = token.take().unwrap();
        let Some(response) = safe_next_hop(next_hop, &tok).await else {
            break;
        };
        let next: JsonValue = match response.json().await {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(
                    target: "LONG_DECODE",
                    "continuation hop returned invalid JSON: {e}"
                );
                break;
            }
        };
        let next_u = unwrap(&next).clone();
        hops += 1;
        (cand, token) = read_continuation(&next_u);
        if let Some(c) = &cand {
            if let Some(p) = c.get("content").and_then(|x| x.get("parts")).and_then(|p| p.as_array()) {
                parts.extend(p.iter().cloned());
            }
        }
        usage = add_gemini_usage(&usage, next_u.get("usageMetadata"));
        last = next_u;
    }
    if hops > 1 {
        tracing::info!(target: "LONG_DECODE", "joined {hops} hops");
    }

    let last_candidates: Vec<JsonValue> = last
        .get("candidates")
        .and_then(|c| c.as_array())
        .cloned()
        .unwrap_or_default();
    let mut final_cand = last_candidates.first().cloned().unwrap_or_else(|| serde_json::json!({}));
    let prev_content = final_cand
        .get("content")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let mut content = prev_content
        .as_object()
        .cloned()
        .unwrap_or_default();
    content.insert("role".to_string(), JsonValue::String(role));
    content.insert("parts".to_string(), JsonValue::Array(parts));
    if let Some(obj) = final_cand.as_object_mut() {
        obj.insert("content".to_string(), JsonValue::Object(content));
        if obj.get("finishReason").and_then(|f| f.as_str()) == Some(GEMINI_FINISH_CONTINUATION) {
            obj.insert(
                "finishReason".to_string(),
                JsonValue::String(GEMINI_FINISH_MAX_TOKENS.to_string()),
            );
        }
    }
    let mut merged_cands = vec![final_cand];
    if last_candidates.len() > 1 {
        merged_cands.extend(last_candidates[1..].iter().cloned());
    }
    let mut merged = last.as_object().cloned().unwrap_or_default();
    merged.insert("candidates".to_string(), JsonValue::Array(merged_cands));
    if usage.as_object().map(|m| !m.is_empty()).unwrap_or(false) {
        merged.insert("usageMetadata".to_string(), usage);
    }
    let body = if root == first {
        JsonValue::Object(merged)
    } else {
        let mut wrapped = root.as_object().cloned().unwrap_or_default();
        wrapped.insert("response".to_string(), JsonValue::Object(merged));
        JsonValue::Object(wrapped)
    };
    json_response_from(status, &headers, serde_json::to_string(&body).unwrap_or_default())
}

// --- streaming: continueGeminiStream ---

fn transform_line(
    raw_line: &str,
    wrapped: &mut bool,
    usage_base: &JsonValue,
    hop_usage: &mut Option<JsonValue>,
    pending_token: &mut Option<String>,
) -> String {
    let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
    if !line.starts_with("data:") {
        return format!("{line}\n");
    }
    let payload = line[5..].trim_start();
    let mut obj: JsonValue = match serde_json::from_str(payload) {
        Ok(v) => v,
        Err(_) => return format!("{line}\n"),
    };
    if !obj.is_object() {
        return format!("{line}\n");
    }
    // unwrap untuk deteksi continuation (salinan kerja; obj asli tetap dikembalikan)
    let resp_clone = unwrap(&obj).clone();
    if resp_clone != obj {
        *wrapped = true;
    }
    let _ = read_continuation(&resp_clone); // token dibaca apply pada obj asli
    // Mutasi diterapkan pada obj asli (termasuk bentuk wrapped `{response}`).
    let mut apply = |target: &mut JsonValue| {
        let (cand, tok) = read_continuation(target);
        let _ = cand;
        if let Some(t) = tok {
            *pending_token = Some(t);
            if let Some(c) = target
                .get_mut("candidates")
                .and_then(|c| c.as_array_mut())
                .and_then(|a| a.first_mut())
            {
                if let Some(o) = c.as_object_mut() {
                    o.remove("finishReason");
                }
            }
            return;
        }
        if let Some(c) = target
            .get_mut("candidates")
            .and_then(|c| c.as_array_mut())
            .and_then(|a| a.first_mut())
        {
            if c.get("finishReason").and_then(|f| f.as_str()) == Some(GEMINI_FINISH_CONTINUATION) {
                if let Some(o) = c.as_object_mut() {
                    o.insert(
                        "finishReason".to_string(),
                        JsonValue::String(GEMINI_FINISH_MAX_TOKENS.to_string()),
                    );
                }
            }
        }
    };
    apply(&mut obj);
    // Hapus continuationToken dari cand + resp (asal: delete keduanya).
    let delete_tokens = |target: &mut JsonValue| {
        if let Some(c) = target
            .get_mut("candidates")
            .and_then(|c| c.as_array_mut())
            .and_then(|a| a.first_mut())
        {
            if let Some(o) = c.as_object_mut() {
                o.remove("continuationToken");
            }
        }
        if let Some(o) = target.as_object_mut() {
            o.remove("continuationToken");
        }
    };
    delete_tokens(&mut obj);
    // usageMetadata: offset kumulatif — diterapkan pada resp ter-unwrap.
    let carried = {
        let resp = if obj.get("candidates").is_some() {
            None
        } else {
            obj.get("response").cloned()
        };
        // (wrapped ditangani lewat penanganan response di bawah)
        resp
    };
    if let Some(resp) = carried {
        if let Some(u) = resp.get("usageMetadata").cloned() {
            *hop_usage = Some(u.clone());
            let summed = add_gemini_usage(usage_base, Some(&u));
            if let Some(o) = obj.get_mut("response").and_then(|r| r.as_object_mut()) {
                o.insert("usageMetadata".to_string(), summed);
            }
        }
    } else if let Some(u) = obj.get("usageMetadata").cloned() {
        *hop_usage = Some(u.clone());
        let summed = add_gemini_usage(usage_base, Some(&u));
        if let Some(o) = obj.as_object_mut() {
            o.insert("usageMetadata".to_string(), summed);
        }
    }
    format!("data: {}\n", serde_json::to_string(&obj).unwrap_or_default())
}

fn truncated_finish(wrapped: bool, usage_base: &JsonValue, hop_usage: &Option<JsonValue>) -> String {
    let mut resp = serde_json::json!({
        "candidates": [{ "finishReason": GEMINI_FINISH_MAX_TOKENS, "index": 0 }]
    });
    let usage = add_gemini_usage(usage_base, hop_usage.as_ref());
    if usage.as_object().map(|m| !m.is_empty()).unwrap_or(false) {
        if let Some(o) = resp.as_object_mut() {
            o.insert("usageMetadata".to_string(), usage);
        }
    }
    let out = if wrapped {
        serde_json::json!({ "response": resp })
    } else {
        resp
    };
    format!("data: {}\n\n", serde_json::to_string(&out).unwrap_or_default())
}

struct StreamState {
    next_hop: NextHop,
    upstream: Option<futures_util::stream::BoxStream<'static, Result<axum::body::Bytes, reqwest::Error>>>,
    buffer: String,
    pending_token: Option<String>,
    usage_base: JsonValue,
    hop_usage: Option<JsonValue>,
    wrapped: bool,
    hops: usize,
    done: bool,
}

/// `continueGeminiStream(firstResponse, nextHop, {log, signal})` asal:
/// pipe SSE per hop, sembunyikan CONTINUATION perantara, offset usage.
/// Abort signal asal tidak ada di Rust trait (executor membatalkan via
/// drop stream) — ponytail: tidak ada parameter signal.
pub fn continue_gemini_stream(
    first_response: reqwest::Response,
    next_hop: NextHop,
) -> reqwest::Response {
    let status = first_response.status().as_u16();
    let headers = rebuilt_headers(first_response.headers());
    let state = StreamState {
        next_hop,
        upstream: Some(Box::pin(first_response.bytes_stream())),
        buffer: String::new(),
        pending_token: None,
        usage_base: JsonValue::Object(Map::new()),
        hop_usage: None,
        wrapped: false,
        hops: 1,
        done: false,
    };
    let stream = futures_util::StreamExt::fuse(futures_util::stream::unfold(state, |mut st| async move {
        if st.done {
            return None;
        }
        loop {
            if let Some(up) = st.upstream.as_mut() {
                match up.next().await {
                    Some(Ok(bytes)) => {
                        st.buffer.push_str(&String::from_utf8_lossy(&bytes));
                        let mut lines: Vec<String> = Vec::new();
                        while let Some(idx) = st.buffer.find('\n') {
                            lines.push(st.buffer[..idx].to_string());
                            st.buffer.drain(..=idx);
                        }
                        if !lines.is_empty() {
                            let mut text = String::new();
                            for line in &lines {
                                text.push_str(&transform_line(
                                    line,
                                    &mut st.wrapped,
                                    &st.usage_base.clone(),
                                    &mut st.hop_usage,
                                    &mut st.pending_token,
                                ));
                            }
                            return Some((Ok::<_, String>(axum::body::Bytes::from(text)), st));
                        }
                        continue;
                    }
                    Some(Err(_)) => {
                        st.upstream = None;
                    }
                    None => {
                        st.upstream = None;
                    }
                }
            }
            // upstream hop habis: flush sisa buffer
            if !st.buffer.is_empty() {
                let tail = std::mem::take(&mut st.buffer);
                let text = transform_line(
                    &tail,
                    &mut st.wrapped,
                    &st.usage_base.clone(),
                    &mut st.hop_usage,
                    &mut st.pending_token,
                );
                return Some((Ok::<_, String>(axum::body::Bytes::from(text)), st));
            }
            if st.pending_token.is_none() {
                if st.hops > 1 {
                    tracing::info!(target: "LONG_DECODE", "streamed {} hops", st.hops);
                }
                return None;
            }
            let _token_for_hop = st.pending_token.take().unwrap();
            if st.hops >= MAX_HOPS {
                let text = truncated_finish(st.wrapped, &st.usage_base, &st.hop_usage);
                st.done = true;
                return Some((Ok::<_, String>(axum::body::Bytes::from(text)), st));
            }
            let next_resp = safe_next_hop(&mut st.next_hop, &_token_for_hop).await;
            match next_resp {
                Some(resp) if resp.status().is_success() => {
                    st.usage_base = add_gemini_usage(&st.usage_base, st.hop_usage.as_ref());
                    st.hop_usage = None;
                    st.upstream = Some(Box::pin(resp.bytes_stream()));
                    st.hops += 1;
                    continue;
                }
                _ => {
                    let text = truncated_finish(st.wrapped, &st.usage_base, &st.hop_usage);
                    st.done = true;
                    return Some((Ok::<_, String>(axum::body::Bytes::from(text)), st));
                }
            }
        }
    }));
    let body = reqwest::Body::wrap_stream(stream);
    let mut builder = axum::http::Response::builder().status(status);
    for (k, v) in &headers {
        builder = builder.header(k, v);
    }
    let http_response = builder.body(body).expect("valid long-decode stream response");
    reqwest::Response::from(http_response)
}

/// `withGeminiLongDecode(result, {stream, nextHop, signal, log})` asal:
/// jalankan hop sisanya atas response sukses hop-1. Mengembalikan response
/// baru (ExecuteResult lain dipertahankan pemanggil).
pub async fn with_gemini_long_decode(
    response: reqwest::Response,
    stream: bool,
    next_hop: NextHop,
) -> reqwest::Response {
    if stream {
        continue_gemini_stream(response, next_hop)
    } else {
        let mut hop = next_hop;
        continue_gemini_json(response, &mut hop).await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/utils/geminiLongDecode.js"
}
