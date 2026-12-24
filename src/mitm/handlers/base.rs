//! Port dari 9router `src/mitm/handlers/base.js`.
//!
//! ponytail: di Rust, `res` server MITM JS dipetakan ke
//! `(status, headers, body_sink)` — handler menulis lewat `ResponseSink`
//! trait (diimplementasikan server.rs terhadap stream HTTP/1.1, atau
//! buffer di test). Transform SSE/EventStream ditulis sebagai fungsi
//! murni atas `Vec<Value>` chunk + state, lalu di-`pipe` oleh server.
//! SECURITY: header klien `authorization` selalu di-strip sebelum
//! forward (persis asal); pesan error tidak meng-echo kredensial.

use std::collections::HashMap;

use serde_json::Value;

pub fn router_base() -> String {
    let raw = std::env::var("MITM_ROUTER_BASE")
        .unwrap_or_else(|_| "http://localhost:20228".to_string());
    let trimmed = raw.trim().trim_end_matches('/').to_string();
    if trimmed.is_empty() {
        "http://localhost:20228".to_string()
    } else {
        trimmed
    }
}

pub fn router_api_key() -> Option<String> {
    std::env::var("ROUTER_API_KEY").ok().filter(|v| !v.is_empty())
}

const STRIP_HEADERS: &[&str] = &[
    "host", "content-length", "connection", "transfer-encoding",
    "content-type", "authorization",
];

/// Header yang boleh diteruskan (strip hop-by-hop + yang di-override).
pub fn strip_forward_headers(client_headers: &HashMap<String, String>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for (k, v) in client_headers {
        if !STRIP_HEADERS.contains(&k.to_ascii_lowercase().as_str()) {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

/// Forward body ke 9Router; kembalikan Response (status, headers, body bytes
/// untuk non-stream; streaming ditangani caller lewat `bytes_stream`).
pub async fn fetch_router(
    openai_body: &Value,
    path: &str,
    client_headers: &HashMap<String, String>,
) -> Result<reqwest::Response, String> {
    let mut forwarded = strip_forward_headers(client_headers);
    forwarded.insert("Content-Type".to_string(), "application/json".to_string());
    if let Some(key) = router_api_key() {
        forwarded.insert("Authorization".to_string(), format!("Bearer {key}"));
    }
    let url = format!("{}{}", router_base(), path);
    crate::open_sse_executors::base::shared_http_client()
        .post(&url)
        .headers({
            let mut m = reqwest::header::HeaderMap::new();
            for (k, v) in &forwarded {
                if let (Ok(name), Ok(val)) = (
                    reqwest::header::HeaderName::from_bytes(k.as_bytes()),
                    reqwest::header::HeaderValue::from_str(v),
                ) {
                    m.insert(name, val);
                }
            }
            m
        })
        .json(openai_body)
        .send()
        .await
        .map_err(|e| e.to_string())
}

/// Sink respons ke klien (padanan `http.ServerResponse` JS).
pub trait ResponseSink {
    fn write_head(&mut self, status: u16, headers: &HashMap<String, String>);
    fn write(&mut self, data: &[u8]);
    fn end(&mut self, data: &[u8]);
    fn headers_sent(&self) -> bool;
}

/// Vec sink untuk test / buffer path.
#[derive(Default)]
pub struct VecSink {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
    sent: bool,
    ended: bool,
}

impl VecSink {
    pub fn new() -> Self { Self::default() }
}

impl ResponseSink for VecSink {
    fn write_head(&mut self, status: u16, headers: &HashMap<String, String>) {
        self.status = status;
        self.headers = headers.clone();
        self.sent = true;
    }
    fn write(&mut self, data: &[u8]) {
        self.body.extend_from_slice(data);
    }
    fn end(&mut self, data: &[u8]) {
        self.body.extend_from_slice(data);
        self.ended = true;
    }
    fn headers_sent(&self) -> bool { self.sent }
}

pub trait EndedState {
    fn is_ended(&self) -> bool;
}

impl EndedState for VecSink {
    fn is_ended(&self) -> bool { self.ended }
}

/// Parse teks SSE menjadi daftar `chunk` JSON (abaikan `[DONE]`/baris tak parse).
/// Dipakai pipeTransformedSSE/EventStream: caller memanggil transformFn
/// per chunk lalu flush dengan `None`.
pub fn parse_sse_chunks(text: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("data:") {
            continue;
        }
        let data = trimmed[5..].trim();
        if data == "[DONE]" {
            continue;
        }
        if std::env::var("DEBUG_MITM").is_ok() {
            crate::mitm_logger::log_msg(&format!("[SSE in] {}", &data[..data.len().min(200)]));
        }
        if let Ok(v) = serde_json::from_str::<Value>(data) {
            out.push(v);
        }
    }
    out
}

/// Padanan `pipeSSE`: teruskan stream apa adanya dengan status router.
pub async fn pipe_sse<S: ResponseSink>(
    status: u16,
    content_type: &str,
    router_res: reqwest::Response,
    res: &mut S,
) {
    let mut headers = HashMap::new();
    headers.insert("Content-Type".to_string(), content_type.to_string());
    headers.insert("Cache-Control".to_string(), "no-cache".to_string());
    headers.insert("Connection".to_string(), "keep-alive".to_string());
    if content_type.contains("text/event-stream") {
        headers.insert("X-Accel-Buffering".to_string(), "no".to_string());
    }
    res.write_head(status, &headers);
    use futures_util::StreamExt;
    let mut stream = router_res.bytes_stream();
    while let Some(item) = stream.next().await {
        match item {
            Ok(bytes) => res.write(&bytes),
            Err(_) => break,
        }
    }
    res.end(b"");
}

/// Versi stateful (dipakai kiro): chunk → outputs string|bytes, flush None.
pub async fn pipe_transformed_sse_state<S, St, F>(
    content_type: &str,
    router_res: reqwest::Response,
    res: &mut S,
    state: &mut St,
    mut transform: F,
) where
    S: ResponseSink,
    F: FnMut(Option<&Value>, &mut St) -> Option<Vec<Vec<u8>>>,
{
    let mut headers = HashMap::new();
    headers.insert("Content-Type".to_string(), content_type.to_string());
    headers.insert("Cache-Control".to_string(), "no-cache".to_string());
    headers.insert("Connection".to_string(), "keep-alive".to_string());
    if content_type.contains("text/event-stream") {
        headers.insert("X-Accel-Buffering".to_string(), "no".to_string());
    }
    res.write_head(200, &headers);

    use futures_util::StreamExt;
    let mut stream = router_res.bytes_stream();
    let mut buffer = String::new();
    while let Some(item) = stream.next().await {
        let Ok(bytes) = item else { break };
        buffer.push_str(&String::from_utf8_lossy(&bytes));
        let mut owned_lines: Vec<String> = buffer.split('\n').map(|s| s.to_string()).collect();
        let last = owned_lines.pop().unwrap_or_default();
        buffer = last;
        for line in &owned_lines {
            let trimmed = line.trim();
            if !trimmed.starts_with("data:") { continue; }
            let data = trimmed[5..].trim();
            if data == "[DONE]" { continue; }
            if std::env::var("DEBUG_MITM").is_ok() {
                crate::mitm_logger::log_msg(&format!("[SSE in] {}", &data[..data.len().min(200)]));
            }
            if let Ok(parsed) = serde_json::from_str::<Value>(data) {
                if let Some(outputs) = transform(Some(&parsed), state) {
                    for o in outputs {
                        res.write(&o);
                    }
                }
            }
        }
    }
    if let Some(outputs) = transform(None, state) {
        for o in outputs {
            res.write(&o);
        }
    }
    res.end(b"");
}

/// Padanan `pipeTransformedEventStream`: header EventStream, transform binary.
pub async fn pipe_transformed_event_stream<S, St, F>(
    router_res: reqwest::Response,
    res: &mut S,
    state: &mut St,
    transform: F,
) where
    S: ResponseSink,
    F: FnMut(Option<&Value>, &mut St) -> Option<Vec<Vec<u8>>>,
{
    pipe_transformed_sse_eventstream_inner(router_res, res, state, transform).await
}

async fn pipe_transformed_sse_eventstream_inner<S, St, F>(
    router_res: reqwest::Response,
    res: &mut S,
    state: &mut St,
    mut transform: F,
) where
    S: ResponseSink,
    F: FnMut(Option<&Value>, &mut St) -> Option<Vec<Vec<u8>>>,
{
    let mut headers = HashMap::new();
    headers.insert("Content-Type".to_string(), "application/vnd.amazon.eventstream".to_string());
    headers.insert("Cache-Control".to_string(), "no-cache".to_string());
    headers.insert("Connection".to_string(), "keep-alive".to_string());
    res.write_head(200, &headers);

    use futures_util::StreamExt;
    let mut stream = router_res.bytes_stream();
    let mut buffer = String::new();
    while let Some(item) = stream.next().await {
        let Ok(bytes) = item else { break };
        buffer.push_str(&String::from_utf8_lossy(&bytes));
        let mut owned_lines: Vec<String> = buffer.split('\n').map(|s| s.to_string()).collect();
        let last = owned_lines.pop().unwrap_or_default();
        buffer = last;
        for line in &owned_lines {
            let trimmed = line.trim();
            if !trimmed.starts_with("data:") { continue; }
            let data = trimmed[5..].trim();
            if data == "[DONE]" { continue; }
            if std::env::var("DEBUG_MITM").is_ok() {
                crate::mitm_logger::log_msg(&format!("[SSE in] {}", &data[..data.len().min(200)]));
            }
            if let Ok(parsed) = serde_json::from_str::<Value>(data) {
                if let Some(outputs) = transform(Some(&parsed), state) {
                    for o in outputs {
                        res.write(&o);
                    }
                }
            }
        }
    }
    if let Some(outputs) = transform(None, state) {
        for o in outputs {
            res.write(&o);
        }
    }
    res.end(b"");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_auth_and_host() {
        let mut h = HashMap::new();
        h.insert("Authorization".to_string(), "Bearer secret".to_string());
        h.insert("Host".to_string(), "api2.cursor.sh".to_string());
        h.insert("x-custom".to_string(), "1".to_string());
        let out = strip_forward_headers(&h);
        assert!(!out.contains_key("Authorization"));
        assert!(!out.contains_key("Host"));
        assert_eq!(out.get("x-custom").map(|s| s.as_str()), Some("1"));
    }

    #[test]
    fn parses_sse_skipping_done() {
        let v = parse_sse_chunks("data: {\"a\":1}\n\ndata: [DONE]\n");
        assert_eq!(v.len(), 1);
    }
}
