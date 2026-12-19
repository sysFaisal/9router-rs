//! Port 1:1 dari 9router `open-sse/handlers/fetch/index.js` (352 baris).
//!
//! JS name mapping: `handleFetchCore` -> [`handle_fetch_core`],
//! `tryFetch` -> `try_fetch`, `truncate` -> [`truncate`],
//! `parseJinaTitle` -> [`parse_jina_title`], `buildData` -> [`build_data`],
//! `readJsonOrText` -> `read_json_or_text`, `run*` -> `run_*`.
//!
//! Perbedaan yang dipaksa port:
//! - `fetch` JS -> `reqwest` dengan `tokio::time::timeout`; timeout
//!   dibedakan via `is_timeout()` (AbortError asal).
//! - Header sanitasi non-ASCII persis asal (`sanitizeHeaders`).
//! - `firecrawl.fetchConfig` asal dibaca dari registry Rust
//!   `crate::registry::by_id("firecrawl").get("fetchConfig")`
//!   (baseUrl/formats), bukan konstanta lokal.
//! - Panjang `.length`/`.slice` JS (UTF-16) -> char slice via
//!   `js_slice_prefix`; beda hanya untuk teks non-BMP di tepi batas.
//! - `providerConfig` asal adalah `provider.fetchConfig` registry;
//!   di sini [`FetchProviderConfig`] diteruskan pemanggil.
//! - URL `url` dari klien diteruskan ke provider fetch tepercaya
//!   (asal sama); SSRF terhadap URL target adalah tanggung jawab
//!   provider upstream — port tidak membuat jalur fetch baru selain
//!   endpoint provider tetap asal.

#![allow(dead_code)]

use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

/// `DEFAULT_TIMEOUT_MS` asal.
const DEFAULT_TIMEOUT_MS: u64 = 15000;
/// `DEFAULT_FORMAT` asal.
const DEFAULT_FORMAT: &str = "markdown";
// HTTP_STATUS.BAD_REQUEST asal (runtimeConfig.js).
const HTTP_STATUS_BAD_REQUEST: u16 = 400;

/// `FetchResult` asal (JSDoc): `{ success, status?, error?, data? }`.
#[derive(Debug, Clone)]
pub struct FetchResult {
    pub success: bool,
    pub status: Option<u16>,
    pub error: Option<String>,
    pub data: Option<Value>,
}

fn fail(status: u16, error: &str) -> FetchResult {
    FetchResult {
        success: false,
        status: Some(status),
        error: Some(error.to_string()),
        data: None,
    }
}

/// `provider.fetchConfig` asal (subset yang dipakai handler ini).
#[derive(Debug, Clone, Default)]
pub struct FetchProviderConfig {
    pub formats: Option<Vec<String>>,
    pub timeout_ms: Option<u64>,
    pub cost_per_query: Option<Value>,
    pub base_url: Option<String>,
}

/// Hasil `tryFetch` asal.
enum TryFetch {
    Ok {
        status: u16,
        content_type: String,
        body_text: String,
    },
    Err {
        timeout: bool,
        error: String,
    },
}

/// Pemotong 0..max dalam unit UTF-16 (padanan `.slice` JS).
fn js_slice_prefix(s: &str, max: usize) -> String {
    let mut out = String::new();
    let mut units = 0usize;
    for ch in s.chars() {
        let w = ch.len_utf16();
        if units + w > max {
            break;
        }
        units += w;
        out.push(ch);
    }
    out
}

/// `truncate(text, max)` asal.
pub fn truncate<'a>(text: Option<&'a str>, max: Option<i64>) -> String {
    let Some(text) = text else {
        return String::new();
    };
    match max {
        Some(m) if m > 0 => {
            let max = m as usize;
            if text.encode_utf16().count() > max {
                js_slice_prefix(text, max)
            } else {
                text.to_string()
            }
        }
        _ => text.to_string(),
    }
}

/// `parseJinaTitle(text)` asal.
pub fn parse_jina_title(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = strip_title_prefix(trimmed) {
            return Some(rest.trim().to_string());
        }
    }
    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix('#') {
            let rest = rest.trim_start();
            if !rest.is_empty() {
                return Some(rest.trim().to_string());
            }
        }
    }
    None
}

fn strip_title_prefix(line: &str) -> Option<&str> {
    // /^\s*Title:\s*(.+)$/mi — pemanggil sudah trim_start.
    let rest = line.strip_prefix("Title:")?;
    let rest = rest.trim_start();
    if rest.is_empty() {
        None
    } else {
        Some(rest)
    }
}

/// `buildData({ provider, url, title, format, text, links, costUsd,
/// responseMs, upstreamMs })` asal.
pub fn build_data(
    provider: &str,
    url: &str,
    title: Option<&str>,
    format: &str,
    text: &str,
    links: Option<&Value>,
    cost_usd: Option<&Value>,
    response_ms: u64,
    upstream_ms: u64,
) -> Value {
    let mut data = Map::new();
    data.insert("provider".to_string(), Value::String(provider.to_string()));
    data.insert("url".to_string(), Value::String(url.to_string()));
    data.insert(
        "title".to_string(),
        title.map(Value::from).unwrap_or(Value::Null),
    );
    data.insert(
        "content".to_string(),
        json!({
            "format": format,
            "text": text,
            "length": text.encode_utf16().count()
        }),
    );
    data.insert(
        "metadata".to_string(),
        json!({ "author": Value::Null, "published_at": Value::Null, "language": Value::Null }),
    );
    data.insert(
        "usage".to_string(),
        json!({ "fetch_cost_usd": cost_usd.cloned().unwrap_or(Value::Null) }),
    );
    data.insert(
        "metrics".to_string(),
        json!({ "response_time_ms": response_ms, "upstream_latency_ms": upstream_ms }),
    );
    if let Some(links) = links {
        data.insert("links".to_string(), links.clone());
    }
    Value::Object(data)
}

/// `readJsonOrText(res)` asal: content-type json -> parse (gagal -> text
/// kosong), selain itu text.
fn read_json_or_text(content_type: &str, body_text: &str) -> (Option<Value>, String) {
    if content_type.contains("application/json") {
        match serde_json::from_str::<Value>(body_text) {
            Ok(v) => (Some(v), String::new()),
            Err(_) => (None, String::new()),
        }
    } else {
        (None, body_text.to_string())
    }
}

/// `tryFetch(url, init, timeoutMs)` asal.
async fn try_fetch(
    url: &str,
    method: &str,
    headers: &[(String, String)],
    body: Option<&str>,
    timeout_ms: u64,
) -> TryFetch {
    let clean: Vec<(String, String)> = headers
        .iter()
        .map(|(k, v)| {
            let cleaned: String = v.chars().filter(|c| (*c as u32) <= 0xFF).collect();
            (k.clone(), cleaned.trim().to_string())
        })
        .collect();
    let client = reqwest::Client::new();
    let mut req = match method {
        "POST" => client.post(url),
        _ => client.get(url),
    };
    for (k, v) in &clean {
        req = req.header(k.as_str(), v.as_str());
    }
    if let Some(b) = body {
        req = req.body(b.to_string());
    }
    match tokio::time::timeout(Duration::from_millis(timeout_ms), req.send()).await {
        Err(_) => TryFetch::Err {
            timeout: true,
            error: "Aborted".to_string(),
        },
        Ok(Err(e)) => TryFetch::Err {
            timeout: e.is_timeout(),
            error: e.to_string(),
        },
        Ok(Ok(resp)) => {
            let status = resp.status().as_u16();
            let content_type = resp
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            let body_text = resp.text().await.unwrap_or_default();
            TryFetch::Ok {
                status,
                content_type,
                body_text,
            }
        }
    }
}

fn ok_or_fail(r: &TryFetch) -> Option<FetchResult> {
    match r {
        TryFetch::Ok { .. } => None,
        TryFetch::Err { timeout, error } => Some(fail(if *timeout { 504 } else { 502 }, error)),
    }
}

/// `handleFetchCore({ url, format, maxCharacters, provider,
/// providerConfig, credentials, log })` asal.
pub async fn handle_fetch_core(
    url: Option<&str>,
    format: Option<&str>,
    max_characters: Option<i64>,
    provider: Option<&str>,
    provider_config: Option<&FetchProviderConfig>,
    credentials: &Value,
) -> FetchResult {
    let Some(url) = url.filter(|u| !u.is_empty()) else {
        return fail(400, "url is required");
    };
    let Some(provider) = provider.filter(|p| !p.is_empty()) else {
        return fail(400, "provider is required");
    };

    let fmt = format.unwrap_or(DEFAULT_FORMAT);
    let firecrawl_cfg = if provider == "firecrawl" {
        crate::registry::by_id("firecrawl").and_then(|def| def.get("fetchConfig"))
    } else {
        None
    };
    let formats: Option<Vec<String>> = if provider == "firecrawl" {
        firecrawl_cfg
            .and_then(|c| c.get("formats"))
            .and_then(|f| f.as_arr())
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
    } else {
        provider_config.and_then(|c| c.formats.clone())
    };
    if let Some(formats) = &formats {
        if !formats.is_empty() && !formats.iter().any(|f| f == fmt) {
            return fail(
                HTTP_STATUS_BAD_REQUEST,
                &format!("Unsupported format for {provider}. Supported: {}", formats.join(", ")),
            );
        }
    }
    let timeout_ms = provider_config
        .and_then(|c| c.timeout_ms)
        .unwrap_or(DEFAULT_TIMEOUT_MS);
    let api_key = credentials
        .get("apiKey")
        .or_else(|| credentials.get("key"))
        .or_else(|| credentials.get("token"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let cost_per_query = provider_config
        .and_then(|c| c.cost_per_query.clone())
        .unwrap_or(Value::Null);
    let started_at = Instant::now();

    let result = match provider {
        "firecrawl" => run_firecrawl(url, fmt, timeout_ms, api_key, max_characters, &cost_per_query, started_at).await,
        "jina-reader" => run_jina(url, fmt, timeout_ms, api_key, max_characters, &cost_per_query, started_at).await,
        "tavily" => run_tavily(url, fmt, timeout_ms, api_key, max_characters, &cost_per_query, started_at).await,
        "exa" => run_exa(url, fmt, timeout_ms, api_key, max_characters, &cost_per_query, started_at).await,
        "ollama" => {
            let base = provider_config.and_then(|c| c.base_url.clone()).unwrap_or_default();
            run_ollama(url, fmt, timeout_ms, api_key, max_characters, &cost_per_query, started_at, &base).await
        }
        "tinyfish" => {
            let base = provider_config.and_then(|c| c.base_url.clone()).unwrap_or_default();
            run_tinyfish(url, fmt, timeout_ms, api_key, max_characters, &cost_per_query, started_at, &base).await
        }
        other => fail(400, &format!("Unsupported provider: {other}")),
    };
    result
}

#[allow(clippy::too_many_arguments)]
async fn run_tinyfish(
    url: &str,
    fmt: &str,
    timeout_ms: u64,
    api_key: &str,
    max_characters: Option<i64>,
    cost_per_query: &Value,
    started_at: Instant,
    base_url: &str,
) -> FetchResult {
    if !["markdown", "html"].contains(&fmt) {
        return fail(400, &format!("Unsupported TinyFish format: {fmt}"));
    }
    let upstream_start = Instant::now();
    let body = json!({ "urls": [url], "format": fmt }).to_string();
    let r = try_fetch(
        base_url,
        "POST",
        &[
            ("content-type".to_string(), "application/json".to_string()),
            ("X-API-Key".to_string(), api_key.to_string()),
        ],
        Some(&body),
        timeout_ms,
    )
    .await;
    if let Some(f) = ok_or_fail(&r) {
        return f;
    }
    let TryFetch::Ok { status, content_type, body_text } = r else {
        return fail(502, "TinyFish fetch failed")
    };
    let upstream_ms = upstream_start.elapsed().as_millis() as u64;
    let (json_val, _) = read_json_or_text(&content_type, &body_text);
    if !(200..300).contains(&status) {
        let msg = json_val
            .as_ref()
            .and_then(|j| j.get("error"))
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("TinyFish error: {status}"));
        return fail(status, &msg);
    }
    let json_ref = json_val.as_ref().cloned().unwrap_or(Value::Null);
    if let Some(failure) = json_ref.get("errors").and_then(Value::as_array).and_then(|a| a.first()) {
        let st = failure.get("status").and_then(Value::as_u64).unwrap_or(502) as u16;
        let msg = failure
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        return fail(st, &format!("TinyFish fetch failed: {msg}"));
    }
    let page = json_ref.get("results").and_then(Value::as_array).and_then(|a| a.first()).cloned();
    let Some(page) = page else {
        return fail(502, "TinyFish returned no extractable content");
    };
    let Some(page_text) = page.get("text").and_then(Value::as_str) else {
        return fail(502, "TinyFish returned no extractable content");
    };
    let text = truncate(Some(page_text), max_characters);
    let mut data = build_data(
        "tinyfish",
        url,
        page.get("title").and_then(Value::as_str),
        fmt,
        &text,
        page.get("links"),
        Some(cost_per_query),
        started_at.elapsed().as_millis() as u64,
        upstream_ms,
    );
    if let Some(obj) = data.as_object_mut() {
        obj.insert(
            "metadata".to_string(),
            json!({
                "author": page.get("author").cloned().unwrap_or(Value::Null),
                "published_at": page.get("published_date").cloned().unwrap_or(Value::Null),
                "language": page.get("language").cloned().unwrap_or(Value::Null)
            }),
        );
    }
    FetchResult {
        success: true,
        status: None,
        error: None,
        data: Some(data),
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_firecrawl(
    url: &str,
    fmt: &str,
    timeout_ms: u64,
    api_key: &str,
    max_characters: Option<i64>,
    cost_per_query: &Value,
    started_at: Instant,
) -> FetchResult {
    let base_url = crate::registry::by_id("firecrawl")
        .and_then(|def| def.jget(&["fetchConfig", "baseUrl"]))
        .and_then(|v| v.as_str())
        .unwrap_or("https://api.firecrawl.dev/v2/scrape")
        .to_string();
    let upstream_start = Instant::now();
    let mut hdrs = vec![("content-type".to_string(), "application/json".to_string())];
    if !api_key.is_empty() {
        hdrs.push(("authorization".to_string(), format!("Bearer {api_key}")));
    }
    let body = json!({ "url": url, "formats": [fmt] }).to_string();
    let r = try_fetch(&base_url, "POST", &hdrs, Some(&body), timeout_ms).await;
    if let Some(f) = ok_or_fail(&r) {
        return f;
    }
    let TryFetch::Ok { status, content_type, body_text } = r else { return fail(502, "Firecrawl fetch failed") };
    let upstream_ms = upstream_start.elapsed().as_millis() as u64;
    let (json_val, _) = read_json_or_text(&content_type, &body_text);
    if !(200..300).contains(&status) {
        let msg = json_val
            .as_ref()
            .and_then(|j| j.get("error"))
            .map(|e| match e {
                Value::String(s) => s.clone(),
                other => serde_json::to_string(other).unwrap_or_default(),
            })
            .unwrap_or_else(|| format!("Firecrawl error: {status}"));
        return fail(status, &msg);
    }
    let d = json_val
        .as_ref()
        .and_then(|j| j.get("data"))
        .cloned()
        .unwrap_or(json!({}));
    let text = truncate(d.get(fmt).and_then(Value::as_str), max_characters);
    let title = d.get("metadata").and_then(|m| m.get("title")).and_then(Value::as_str);
    FetchResult {
        success: true,
        status: None,
        error: None,
        data: Some(build_data(
            "firecrawl",
            url,
            title,
            fmt,
            &text,
            None,
            Some(cost_per_query),
            started_at.elapsed().as_millis() as u64,
            upstream_ms,
        )),
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_jina(
    url: &str,
    fmt: &str,
    timeout_ms: u64,
    api_key: &str,
    max_characters: Option<i64>,
    cost_per_query: &Value,
    started_at: Instant,
) -> FetchResult {
    let upstream_start = Instant::now();
    let mut hdrs = vec![
        ("content-type".to_string(), "application/json".to_string()),
        ("x-respond-with".to_string(), fmt.to_string()),
    ];
    if !api_key.is_empty() {
        hdrs.push(("authorization".to_string(), format!("Bearer {api_key}")));
    }
    let body = json!({ "url": url }).to_string();
    let r = try_fetch("https://r.jina.ai/", "POST", &hdrs, Some(&body), timeout_ms).await;
    if let Some(f) = ok_or_fail(&r) {
        return f;
    }
    let TryFetch::Ok { status, body_text, .. } = r else { return fail(502, "Jina fetch failed") };
    let upstream_ms = upstream_start.elapsed().as_millis() as u64;
    if !(200..300).contains(&status) {
        let sliced = js_slice_prefix(&body_text, 500);
        let msg = if !sliced.is_empty() && sliced != body_text || !body_text.is_empty() {
            if body_text.is_empty() {
                format!("Jina error: {status}")
            } else {
                sliced
            }
        } else {
            format!("Jina error: {status}")
        };
        return fail(status, &msg);
    }
    let text = truncate(Some(&body_text), max_characters);
    let title = parse_jina_title(&body_text);
    FetchResult {
        success: true,
        status: None,
        error: None,
        data: Some(build_data(
            "jina-reader",
            url,
            title.as_deref(),
            fmt,
            &text,
            None,
            Some(cost_per_query),
            started_at.elapsed().as_millis() as u64,
            upstream_ms,
        )),
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_tavily(
    url: &str,
    fmt: &str,
    timeout_ms: u64,
    api_key: &str,
    max_characters: Option<i64>,
    cost_per_query: &Value,
    started_at: Instant,
) -> FetchResult {
    let upstream_start = Instant::now();
    let mut hdrs = vec![("content-type".to_string(), "application/json".to_string())];
    if !api_key.is_empty() {
        hdrs.push(("authorization".to_string(), format!("Bearer {api_key}")));
    }
    let body = json!({ "urls": [url], "extract_depth": "basic", "format": fmt }).to_string();
    let r = try_fetch("https://api.tavily.com/extract", "POST", &hdrs, Some(&body), timeout_ms).await;
    if let Some(f) = ok_or_fail(&r) {
        return f;
    }
    let TryFetch::Ok { status, content_type, body_text } = r else { return fail(502, "Tavily fetch failed") };
    let upstream_ms = upstream_start.elapsed().as_millis() as u64;
    let (json_val, _) = read_json_or_text(&content_type, &body_text);
    if !(200..300).contains(&status) {
        let msg = json_val
            .as_ref()
            .and_then(|j| j.get("error"))
            .map(|e| match e {
                Value::String(s) => s.clone(),
                other => serde_json::to_string(other).unwrap_or_default(),
            })
            .unwrap_or_else(|| format!("Tavily error: {status}"));
        return fail(status, &msg);
    }
    let first = json_val
        .as_ref()
        .and_then(|j| j.get("results"))
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .cloned()
        .unwrap_or(json!({}));
    let text = truncate(first.get("raw_content").and_then(Value::as_str).or(Some("")), max_characters);
    FetchResult {
        success: true,
        status: None,
        error: None,
        data: Some(build_data(
            "tavily",
            url,
            None,
            fmt,
            &text,
            None,
            Some(cost_per_query),
            started_at.elapsed().as_millis() as u64,
            upstream_ms,
        )),
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_exa(
    url: &str,
    fmt: &str,
    timeout_ms: u64,
    api_key: &str,
    max_characters: Option<i64>,
    cost_per_query: &Value,
    started_at: Instant,
) -> FetchResult {
    let upstream_start = Instant::now();
    let mut hdrs = vec![("content-type".to_string(), "application/json".to_string())];
    if !api_key.is_empty() {
        hdrs.push(("x-api-key".to_string(), api_key.to_string()));
    }
    let body = json!({ "ids": [url], "text": true }).to_string();
    let r = try_fetch("https://api.exa.ai/contents", "POST", &hdrs, Some(&body), timeout_ms).await;
    if let Some(f) = ok_or_fail(&r) {
        return f;
    }
    let TryFetch::Ok { status, content_type, body_text } = r else { return fail(502, "Exa fetch failed") };
    let upstream_ms = upstream_start.elapsed().as_millis() as u64;
    let (json_val, _) = read_json_or_text(&content_type, &body_text);
    if !(200..300).contains(&status) {
        let msg = json_val
            .as_ref()
            .and_then(|j| j.get("error"))
            .map(|e| match e {
                Value::String(s) => s.clone(),
                other => serde_json::to_string(other).unwrap_or_default(),
            })
            .unwrap_or_else(|| format!("Exa error: {status}"));
        return fail(status, &msg);
    }
    let first = json_val
        .as_ref()
        .and_then(|j| j.get("results"))
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .cloned()
        .unwrap_or(json!({}));
    let text = truncate(first.get("text").and_then(Value::as_str).or(Some("")), max_characters);
    FetchResult {
        success: true,
        status: None,
        error: None,
        data: Some(build_data(
            "exa",
            url,
            first.get("title").and_then(Value::as_str).filter(|s| !s.is_empty()),
            fmt,
            &text,
            None,
            Some(cost_per_query),
            started_at.elapsed().as_millis() as u64,
            upstream_ms,
        )),
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_ollama(
    url: &str,
    fmt: &str,
    timeout_ms: u64,
    api_key: &str,
    max_characters: Option<i64>,
    cost_per_query: &Value,
    started_at: Instant,
    base_url: &str,
) -> FetchResult {
    let upstream_start = Instant::now();
    let mut hdrs = vec![("content-type".to_string(), "application/json".to_string())];
    if !api_key.is_empty() {
        hdrs.push(("authorization".to_string(), format!("Bearer {api_key}")));
    }
    let body = json!({ "url": url }).to_string();
    let r = try_fetch(base_url, "POST", &hdrs, Some(&body), timeout_ms).await;
    if let Some(f) = ok_or_fail(&r) {
        return f;
    }
    let TryFetch::Ok { status, content_type, body_text } = r else { return fail(502, "Ollama fetch failed") };
    let upstream_ms = upstream_start.elapsed().as_millis() as u64;
    let (json_val, response_text) = read_json_or_text(&content_type, &body_text);
    if !(200..300).contains(&status) {
        let error = json_val
            .as_ref()
            .and_then(|j| j.get("error").or_else(|| j.get("message")))
            .map(|e| match e {
                Value::String(s) => s.clone(),
                other => serde_json::to_string(other).unwrap_or_default(),
            })
            .or_else(|| {
                let sliced = js_slice_prefix(&response_text, 500);
                if sliced.is_empty() { None } else { Some(sliced) }
            })
            .unwrap_or_else(|| format!("Ollama error: {status}"));
        return fail(status, &error);
    }
    let Some(json_ref) = json_val.as_ref() else {
        return fail(502, "Ollama returned an empty or invalid web fetch response");
    };
    let Some(content) = json_ref.get("content").and_then(Value::as_str) else {
        return fail(502, "Ollama returned an empty or invalid web fetch response");
    };
    let text = truncate(Some(content), max_characters);
    FetchResult {
        success: true,
        status: None,
        error: None,
        data: Some(build_data(
            "ollama",
            url,
            json_ref.get("title").and_then(Value::as_str),
            fmt,
            &text,
            json_ref.get("links"),
            Some(cost_per_query),
            started_at.elapsed().as_millis() as u64,
            upstream_ms,
        )),
    }
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/fetch/index.js"
}

#[cfg(test)]
mod checks {
    use super::*;

    // Self-check port 1:1: truncate/parseJinaTitle/buildData murni,
    // validasi handle_fetch_core tanpa HTTP (url/provider wajib,
    // format tak didukung, provider tak dikenal).
    // Jalankan: cargo test --bin 9router-rs open_sse_handlers_fetch_index
    #[test]
    fn helpers_checks() {
        assert_eq!(truncate(Some("hello"), None), "hello");
        assert_eq!(truncate(Some("hello world"), Some(5)), "hello");
        assert_eq!(truncate(None, Some(5)), "");
        assert_eq!(truncate(Some("ab"), Some(0)), "ab");

        assert_eq!(parse_jina_title("Title: My Page\nbody"), Some("My Page".to_string()));
        assert_eq!(parse_jina_title("# Heading\nbody"), Some("Heading".to_string()));
        assert_eq!(parse_jina_title("no title here"), None);

        let data = build_data("exa", "https://x.dev", Some("T"), "markdown", "abc", None, None, 10, 5);
        assert_eq!(data["provider"], "exa");
        assert_eq!(data["content"]["length"], 3);
        assert_eq!(data["usage"]["fetch_cost_usd"], Value::Null);
        assert!(data.get("links").is_none());
    }

    #[tokio::test]
    async fn validation_checks() {
        let out = handle_fetch_core(None, None, None, Some("exa"), None, &json!({})).await;
        assert_eq!(out.status, Some(400));
        assert_eq!(out.error.as_deref(), Some("url is required"));

        let out = handle_fetch_core(Some("https://x.dev"), None, None, None, None, &json!({})).await;
        assert_eq!(out.error.as_deref(), Some("provider is required"));

        let cfg = FetchProviderConfig {
            formats: Some(vec!["text".to_string()]),
            ..Default::default()
        };
        let out = handle_fetch_core(
            Some("https://x.dev"),
            Some("html"),
            None,
            Some("exa"),
            Some(&cfg),
            &json!({}),
        )
        .await;
        assert_eq!(out.status, Some(400));
        assert!(out.error.unwrap().starts_with("Unsupported format for exa"));

        let out = handle_fetch_core(Some("https://x.dev"), None, None, Some("nope"), None, &json!({})).await;
        assert_eq!(out.error.as_deref(), Some("Unsupported provider: nope"));
    }
}
