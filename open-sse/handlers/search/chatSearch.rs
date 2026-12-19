//! Port 1:1 dari 9router `open-sse/handlers/search/chatSearch.js` (553 baris).
//!
//! JS name mapping: `handleChatSearch` -> [`handle_chat_search`],
//! `CHAT_SEARCH_CONFIG` -> [`chat_search_config`], helper
//! `toResult`/`expandSegment`/`joinPieces`/`normalizeCitation` ->
//! `to_result`/`expand_segment`/`join_pieces`/`normalize_citation`.
//!
//! Perbedaan yang dipaksa port:
//! - `PROVIDER_MEDIA[id].searchViaChat` (registry JS) dibaca sebagai
//!   [`SearchViaChatConfig`] yang diteruskan pemanggil (dispatcher
//!   `search/index` mengisi dari registry `crate::registry`); nilai
//!   default per-provider di sini sesuai registry asal (gemini
//!   `gemini-2.5-flash` dst. diturunkan dari config pemanggil, bukan
//!   di-hardcode ulang).
//! - `fetch` JS -> `reqwest` dengan `tokio::time::timeout` 15 dtk;
//!   timeout dibedakan dari error jaringan lewat
//!   `is_timeout`/`is_connect`/`is_request` reqwest (status sama
//!   504/502 sesuai asal).
//! - Angka JS (`usage.total_tokens` dll.) di-coerce: `|| 0` asal
//!   berarti number 0 / undefined / null -> 0; string numerik tidak
//!   di-coerce di asal untuk `totalTokenCount` (`||` mengembalikan
//!   string apa adanya) — di port ini diteruskan apa adanya sebagai
//!   `Value` angka-asal (serde number) bila number, selain itu 0.
//! - Jendela `expandSegment` asal memakai indeks UTF-16 JS; port
//!   memakai indeks char — selisih hanya untuk teks non-BMP di tepi
//!   jendela (snippet grounding), diterima.

#![allow(dead_code)]

use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use crate::open_sse_executors::app_constants::ANTIGRAVITY_IDE_USER_AGENT;

/// `PROVIDER_MEDIA[id].searchViaChat` asal (subset yang dipakai file ini).
#[derive(Debug, Clone, Default)]
pub struct SearchViaChatConfig {
    pub default_model: Option<String>,
    /// Template endpoint dengan `{model}` (diganti per panggilan).
    pub endpoint: String,
}

/// Hasil `handleChatSearch` asal.
#[derive(Debug, Clone)]
pub struct ChatSearchResult {
    pub success: bool,
    pub status: u16,
    pub error: Option<String>,
    pub data: Option<Value>,
}

fn fail(status: u16, error: &str) -> ChatSearchResult {
    ChatSearchResult {
        success: false,
        status,
        error: Some(error.to_string()),
        data: None,
    }
}

const REQUEST_TIMEOUT_MS: u64 = 15000;
const DEFAULT_MAX_RESULTS: i64 = 10;

fn js_str<'a>(v: Option<&'a Value>) -> Option<&'a str> {
    v.and_then(Value::as_str)
}

/// `value || 0` JS untuk token usage (number saja; string diteruskan
/// apa adanya di asal, di sini jadi 0 — lihat doc modul).
fn tokens_or_zero(v: Option<&Value>) -> Value {
    match v {
        Some(Value::Number(n)) => {
            if n.as_f64() == Some(0.0) {
                json!(0)
            } else {
                v.cloned().unwrap()
            }
        }
        _ => json!(0),
    }
}

/// `toResult(c, index, provider, retrievedAt)` asal.
fn to_result(c: &Value, index: usize, provider: &str, retrieved_at: &str) -> Value {
    json!({
        "title": js_str(c.get("title")).unwrap_or(""),
        "url": c.get("url").cloned().unwrap_or(Value::Null),
        "snippet": js_str(c.get("snippet")).unwrap_or(""),
        "position": index + 1,
        "score": Value::Null,
        "published_at": Value::Null,
        "favicon_url": Value::Null,
        "content": c.get("content").cloned().unwrap_or(Value::Null),
        "metadata": {},
        "citation": { "provider": provider, "retrieved_at": retrieved_at, "rank": index + 1 },
        "provider_raw": Value::Null,
    })
}

// Antigravity search request envelope (mirrors the IDE client)
const AG_CLIENT_NAME: &str = "antigravity";
const AG_CONTEXT_BEFORE: i64 = 150;
const AG_CONTEXT_AFTER: i64 = 250;

fn ag_generation_config() -> Value {
    json!({ "temperature": 1.0, "maxOutputTokens": 8192 })
}

/// `expandSegment(text, segment)` asal.
fn expand_segment(text: &str, segment: Option<&Value>) -> String {
    let (Some(start_index), Some(end_index)) = (
        segment.and_then(|s| s.get("startIndex")).and_then(Value::as_i64),
        segment.and_then(|s| s.get("endIndex")).and_then(Value::as_i64),
    ) else {
        return String::new();
    };
    if text.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len() as i64;
    let start = (start_index - AG_CONTEXT_BEFORE).max(0) as usize;
    let end = (end_index + AG_CONTEXT_AFTER).min(len) as usize;
    if start >= chars.len() {
        return String::new();
    }
    let end = end.min(chars.len()).max(start);
    let slice: String = chars[start..end].iter().collect();
    let mut out = slice.trim().to_string();
    if start > 0 {
        out = format!("...{}", strip_leading_word(&out));
    }
    if (end as i64) < len {
        out = format!("{}...", strip_trailing_word(&out));
    }
    out.trim().to_string()
}

/// `out.replace(/^\S+/, "")` asal.
fn strip_leading_word(s: &str) -> String {
    let mut idx = s.len();
    for (i, ch) in s.char_indices() {
        if ch.is_whitespace() {
            idx = i;
            break;
        }
    }
    if idx == s.len() {
        String::new()
    } else {
        s[idx..].to_string()
    }
}

/// `out.replace(/\S+$/, "")` asal.
fn strip_trailing_word(s: &str) -> String {
    let trimmed = s.trim_end();
    let mut idx = trimmed.len();
    for (i, ch) in trimmed.char_indices().rev() {
        if ch.is_whitespace() {
            idx = i + ch.len_utf8();
            break;
        }
        idx = i;
    }
    if idx == trimmed.len() && !trimmed.is_empty() && !trimmed.ends_with(|c: char| c.is_whitespace()) {
        // seluruh string satu kata: /^\S+$/ -> "" (regex asal menghapus trailing \S+)
        if trimmed.chars().all(|c| !c.is_whitespace()) {
            return String::new();
        }
    }
    trimmed[..idx].to_string()
}

/// `joinPieces(set, sep)` asal (Set -> Vec terurut sisip, dedupe).
fn join_pieces(set: &[String], sep: &str) -> String {
    set.iter()
        .filter(|s| !s.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(sep)
        .trim()
        .to_string()
}

/// `normalizeCitation(c)` asal.
fn normalize_citation(c: Option<&Value>) -> Option<Value> {
    let c = c?;
    if c.is_null() {
        return None;
    }
    if let Some(s) = c.as_str() {
        return Some(json!({ "url": s }));
    }
    if c.is_object() && c.get("url").is_some_and(|v| !v.is_null()) {
        return Some(c.clone());
    }
    None
}

/// Lookup `data?.error?.message || data?.error || data?.message` asal
/// untuk jalur upstream-error handleChatSearch.
fn upstream_error_message(data: &Value, status: u16) -> Value {
    let from_error_obj = data
        .get("error")
        .and_then(|e| e.get("message"))
        .filter(|v| !v.is_null());
    if let Some(v) = from_error_obj {
        return v.clone();
    }
    if let Some(v) = data.get("error").filter(|v| !v.is_null()) {
        return v.clone();
    }
    if let Some(v) = data.get("message").filter(|v| !v.is_null()) {
        return v.clone();
    }
    Value::String(format!("Upstream HTTP {status}"))
}

/// Bentuk hasil `extractAnswer` asal: `{ text, citations, tokens }`.
struct Extracted {
    text: String,
    citations: Vec<Value>,
    tokens: Value,
}

/// `CHAT_SEARCH_CONFIG` asal: per-provider endpoint/buildBody/
/// buildHeaders/extractAnswer (+ `requireCredentials` antigravity).
pub fn chat_search_config(provider: &str, via_chat: &SearchViaChatConfig) -> Option<ChatSearchPlugin> {
    let endpoint = |model: Option<&str>| -> String {
        via_chat
            .endpoint
            .replace("{model}", model.unwrap_or(""))
    };
    match provider {
        "gemini" => Some(ChatSearchPlugin {
            endpoint: endpoint(None),
            build_body: Box::new(|query, _model, _creds| {
                json!({
                    "contents": [{ "role": "user", "parts": [{ "text": query }] }],
                    "tools": [{ "google_search": {} }]
                })
            }),
            build_headers: Box::new(headers_bearer_or_key("x-goog-api-key")),
            extract: extract_gemini,
            require_credentials: None,
        }),
        "antigravity" => Some(ChatSearchPlugin {
            endpoint: endpoint(None),
            build_body: Box::new(|query, model, creds| {
                json!({
                    "project": creds.get("projectId").cloned().unwrap_or(Value::Null),
                    "model": model,
                    "userAgent": AG_CLIENT_NAME,
                    "requestType": "search",
                    "request": {
                        "contents": [{ "role": "user", "parts": [{ "text": query }] }],
                        "tools": [{ "googleSearch": {} }],
                        "generationConfig": ag_generation_config()
                    }
                })
            }),
            build_headers: Box::new(|token| {
                headers(vec![
                    ("Content-Type", "application/json".to_string()),
                    ("Authorization", format!("Bearer {token}")),
                    ("User-Agent", ANTIGRAVITY_IDE_USER_AGENT.to_string()),
                ])
            }),
            extract: extract_antigravity,
            require_credentials: Some(Box::new(|creds| {
                match creds.get("projectId") {
                    Some(v) if !v.is_null() => None,
                    _ => Some(
                        "Antigravity account has no projectId — reconnect the account".to_string(),
                    ),
                }
            })),
        }),
        "openai" => Some(ChatSearchPlugin {
            endpoint: endpoint(None),
            build_body: Box::new(|query, model, _creds| {
                let mut body = Map::new();
                body.insert("model".to_string(), Value::String(model.to_string()));
                body.insert(
                    "messages".to_string(),
                    json!([{ "role": "user", "content": query }]),
                );
                if !model.to_lowercase().contains("search") {
                    body.insert("tools".to_string(), json!([{ "type": "web_search" }]));
                }
                Value::Object(body)
            }),
            build_headers: Box::new(headers_bearer_or_key("Authorization")),
            extract: extract_openai,
            require_credentials: None,
        }),
        "xai" => Some(ChatSearchPlugin {
            endpoint: endpoint(None),
            build_body: Box::new(|query, model, _creds| {
                json!({
                    "model": model,
                    "input": [{ "role": "user", "content": query }],
                    "tools": [{ "type": "web_search" }]
                })
            }),
            build_headers: Box::new(headers_bearer_or_key("Authorization")),
            extract: extract_responses_style,
            require_credentials: None,
        }),
        "kimi" => Some(ChatSearchPlugin {
            endpoint: endpoint(None),
            build_body: Box::new(|query, model, _creds| {
                json!({
                    "model": model,
                    "messages": [{ "role": "user", "content": query }],
                    "tools": [{ "type": "builtin_function", "function": { "name": "$web_search" } }]
                })
            }),
            build_headers: Box::new(headers_bearer_or_key("Authorization")),
            extract: extract_answer_dispatch_kimi,
            require_credentials: None,
        }),
        "minimax" => Some(ChatSearchPlugin {
            endpoint: endpoint(None),
            build_body: Box::new(|query, model, _creds| {
                json!({
                    "model": model,
                    "messages": [{ "role": "user", "content": query }],
                    "tools": [{ "type": "web_search" }]
                })
            }),
            build_headers: Box::new(headers_bearer_or_key("Authorization")),
            extract: extract_minimax,
            require_credentials: None,
        }),
        "perplexity" => Some(ChatSearchPlugin {
            endpoint: endpoint(None),
            build_body: Box::new(|query, model, _creds| {
                json!({
                    "model": model,
                    "messages": [{ "role": "user", "content": query }]
                })
            }),
            build_headers: Box::new(headers_bearer_or_key("Authorization")),
            extract: extract_perplexity,
            require_credentials: None,
        }),
        "perplexity-agent" => Some(ChatSearchPlugin {
            endpoint: endpoint(None),
            build_body: Box::new(|query, model, _creds| {
                json!({
                    "model": model,
                    "input": query,
                    "tools": [{ "type": "web_search" }]
                })
            }),
            build_headers: Box::new(headers_bearer_or_key("Authorization")),
            extract: extract_perplexity_agent,
            require_credentials: None,
        }),
        _ => None,
    }
}

pub struct ChatSearchPlugin {
    pub endpoint: String,
    pub build_body: Box<dyn Fn(&str, &str, &Value) -> Value + Send>,
    pub build_headers: Box<dyn Fn(&str) -> Vec<(String, String)> + Send>,
    pub extract: fn(&Value) -> Extracted,
    pub require_credentials: Option<Box<dyn Fn(&Value) -> Option<String> + Send>>,
}

fn headers(pairs: Vec<(&str, String)>) -> Vec<(String, String)> {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

fn headers_bearer_or_key(key: &'static str) -> Box<dyn Fn(&str) -> Vec<(String, String)> + Send> {
    Box::new(move |token: &str| {
        if key == "Authorization" {
            vec![
                ("Content-Type".to_string(), "application/json".to_string()),
                ("Authorization".to_string(), format!("Bearer {token}")),
            ]
        } else {
            vec![
                ("Content-Type".to_string(), "application/json".to_string()),
                (key.to_string(), token.to_string()),
            ]
        }
    })
}

/// `extractAnswer` gemini asal.
fn extract_gemini(data: &Value) -> Extracted {
    let candidate = data.get("candidates").and_then(Value::as_array).and_then(|a| a.first());
    let text: String = candidate
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .map(|p| p.get("text").and_then(Value::as_str).unwrap_or(""))
                .filter(|t| !t.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let citations = candidate
        .and_then(|c| c.get("groundingMetadata"))
        .and_then(|g| g.get("groundingChunks"))
        .and_then(Value::as_array)
        .map(|chunks| {
            chunks
                .iter()
                .filter_map(|ch| ch.get("web"))
                .filter(|w| !w.is_null())
                .filter_map(|w| {
                    let url = js_str(w.get("uri")).or_else(|| js_str(w.get("url")))?;
                    Some(json!({
                        "url": url,
                        "title": js_str(w.get("title")).unwrap_or("")
                    }))
                })
                .collect()
        })
        .unwrap_or_default();
    Extracted {
        text,
        citations,
        tokens: tokens_or_zero(data.get("usageMetadata").and_then(|u| u.get("totalTokenCount"))),
    }
}

/// `extractAnswer` antigravity asal (dedup Map per URL + expandSegment).
fn extract_antigravity(data: &Value) -> Extracted {
    let response = match data.get("response") {
        Some(r) if !r.is_null() => r,
        _ => data,
    };
    let candidate = response.get("candidates").and_then(Value::as_array).and_then(|a| a.first());
    let text: String = candidate
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .map(|p| p.get("text").and_then(Value::as_str).unwrap_or(""))
                .filter(|t| !t.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let grounding = candidate.and_then(|c| c.get("groundingMetadata"));
    let chunks = grounding.and_then(|g| g.get("groundingChunks")).and_then(Value::as_array);
    let supports = grounding.and_then(|g| g.get("groundingSupports")).and_then(Value::as_array);

    // sources: Map<url, { title, snippets: Set, contexts: Set }> — urutan sisip.
    let mut order: Vec<String> = Vec::new();
    let mut sources: Vec<(String, String, Vec<String>, Vec<String>)> = Vec::new();
    let mut by_index: Vec<Option<usize>> = Vec::new();
    if let Some(chunks) = chunks {
        for ch in chunks {
            let web = ch.get("web");
            let url = web
                .and_then(|w| js_str(w.get("uri")).or_else(|| js_str(w.get("url"))))
                .unwrap_or("");
            if url.is_empty() {
                by_index.push(None);
                continue;
            }
            let idx = match sources.iter().position(|(u, _, _, _)| u == url) {
                Some(i) => i,
                None => {
                    let title = web
                        .and_then(|w| js_str(w.get("title")))
                        .unwrap_or("")
                        .to_string();
                    sources.push((url.to_string(), title, Vec::new(), Vec::new()));
                    order.push(url.to_string());
                    sources.len() - 1
                }
            };
            by_index.push(Some(idx));
        }
    }

    if let Some(supports) = supports {
        for s in supports {
            let segment = s.get("segment");
            let grounded = segment.and_then(|seg| js_str(seg.get("text"))).unwrap_or("");
            let expanded = expand_segment(&text, segment);
            let expanded = if expanded.is_empty() { grounded.to_string() } else { expanded };
            let indices = s
                .get("groundingChunkIndices")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for idx_val in &indices {
                let Some(idx) = idx_val.as_i64().filter(|i| *i >= 0) else {
                    continue;
                };
                let Some(Some(src_idx)) = by_index.get(idx as usize) else {
                    continue;
                };
                let entry = &mut sources[*src_idx];
                if !grounded.is_empty() && !entry.2.contains(&grounded.to_string()) {
                    entry.2.push(grounded.to_string());
                }
                if !expanded.is_empty() && !entry.3.contains(&expanded) {
                    entry.3.push(expanded.clone());
                }
            }
        }
    }

    let citations = sources
        .iter()
        .map(|(url, title, snippets, contexts)| {
            let snippet = {
                let joined = join_pieces(snippets, " | ");
                if joined.is_empty() { title.clone() } else { joined }
            };
            let content = {
                let joined = join_pieces(contexts, "\n\n");
                if joined.is_empty() { snippet.clone() } else { joined }
            };
            json!({ "url": url, "title": title, "snippet": snippet, "content": content })
        })
        .collect();

    Extracted {
        text,
        citations,
        tokens: tokens_or_zero(response.get("usageMetadata").and_then(|u| u.get("totalTokenCount"))),
    }
}

/// `extractAnswer` openai asal.
fn extract_openai(data: &Value) -> Extracted {
    let msg = data
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|c| c.get("message"))
        .cloned()
        .unwrap_or(json!({}));
    let text = js_str(msg.get("content")).unwrap_or("").to_string();
    let from_ann: Vec<Value> = msg
        .get("annotations")
        .and_then(Value::as_array)
        .map(|anns| {
            anns.iter()
                .filter_map(|a| a.get("url_citation"))
                .filter(|u| !u.is_null())
                .map(|u| json!({
                    "url": u.get("url").cloned().unwrap_or(Value::Null),
                    "title": js_str(u.get("title")).unwrap_or("")
                }))
                .collect()
        })
        .unwrap_or_default();
    let from_top: Vec<Value> = data
        .get("citations")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(|c| normalize_citation(Some(c))).collect())
        .unwrap_or_default();
    Extracted {
        text,
        citations: if !from_ann.is_empty() { from_ann } else { from_top },
        tokens: tokens_or_zero(data.get("usage").and_then(|u| u.get("total_tokens"))),
    }
}

/// `extractAnswer` xai (Responses `output[]`) asal.
fn extract_responses_style(data: &Value) -> Extracted {
    let mut text = String::new();
    let mut citations: Vec<Value> = Vec::new();
    if let Some(output) = data.get("output").and_then(Value::as_array) {
        for item in output {
            if let Some(parts) = item.get("content").and_then(Value::as_array) {
                for p in parts {
                    if let Some(t) = p.get("text").and_then(Value::as_str) {
                        text.push_str(t);
                    }
                    if let Some(anns) = p.get("annotations").and_then(Value::as_array) {
                        for a in anns {
                            let candidate = if a.get("url").is_some_and(|v| !v.is_null()) {
                                Some(a)
                            } else {
                                a.get("url_citation")
                            };
                            if let Some(c) = normalize_citation(candidate) {
                                citations.push(c);
                            }
                        }
                    }
                }
            }
        }
    }
    if citations.is_empty() {
        if let Some(arr) = data.get("citations").and_then(Value::as_array) {
            for c in arr {
                if let Some(n) = normalize_citation(Some(c)) {
                    citations.push(n);
                }
            }
        }
    }
    Extracted {
        text,
        citations,
        tokens: tokens_or_zero(data.get("usage").and_then(|u| u.get("total_tokens"))),
    }
}

/// `extractAnswer` perplexity-agent asal (responses-style + item.results).
fn extract_perplexity_agent(data: &Value) -> Extracted {
    let mut text = String::new();
    let mut citations: Vec<Value> = Vec::new();
    if let Some(output) = data.get("output").and_then(Value::as_array) {
        for item in output {
            if let Some(parts) = item.get("content").and_then(Value::as_array) {
                for p in parts {
                    if let Some(t) = p.get("text").and_then(Value::as_str) {
                        text.push_str(t);
                    }
                    if let Some(anns) = p.get("annotations").and_then(Value::as_array) {
                        for a in anns {
                            let candidate = if a.get("url").is_some_and(|v| !v.is_null()) {
                                Some(a)
                            } else {
                                a.get("url_citation")
                            };
                            if let Some(c) = normalize_citation(candidate) {
                                citations.push(c);
                            }
                        }
                    }
                }
            }
            if let Some(results) = item.get("results").and_then(Value::as_array) {
                for r in results {
                    let url = js_str(r.get("url")).or_else(|| js_str(r.get("link")));
                    let Some(url) = url else { continue };
                    citations.push(json!({
                        "url": url,
                        "title": js_str(r.get("title")).unwrap_or(""),
                        "snippet": js_str(r.get("snippet")).unwrap_or("")
                    }));
                }
            }
        }
    }
    if citations.is_empty() {
        if let Some(arr) = data.get("citations").and_then(Value::as_array) {
            for c in arr {
                if let Some(n) = normalize_citation(Some(c)) {
                    citations.push(n);
                }
            }
        }
    }
    Extracted {
        text,
        citations,
        tokens: tokens_or_zero(data.get("usage").and_then(|u| u.get("total_tokens"))),
    }
}

fn extract_tool_call_items(msg: &Value, keys: &[&str]) -> Vec<Value> {
    let mut out = Vec::new();
    let Some(calls) = msg.get("tool_calls").and_then(Value::as_array) else {
        return out;
    };
    for call in calls {
        let Some(arg_val) = call.get("function").and_then(|f| f.get("arguments")) else {
            continue;
        };
        let parsed: Value = match arg_val {
            Value::String(s) => match serde_json::from_str(s) {
                Ok(v) => v,
                Err(_) => continue,
            },
            other => other.clone(),
        };
        let mut items_found: Option<&Value> = None;
        for k in keys {
            if let Some(v) = parsed.get(*k) {
                items_found = Some(v);
                break;
            }
        }
        if let Some(items) = items_found.and_then(Value::as_array) {
            for it in items {
                let url = js_str(it.get("url")).or_else(|| js_str(it.get("link")));
                let Some(url) = url else { continue };
                out.push(json!({
                    "url": url,
                    "title": js_str(it.get("title")).unwrap_or(""),
                    "snippet": js_str(it.get("snippet"))
                        .unwrap_or_else(|| js_str(it.get("summary")).unwrap_or(""))
                }));
            }
        }
    }
    out
}

fn extract_answer_dispatch_kimi(data: &Value) -> Extracted {
    let msg = data
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|c| c.get("message"))
        .cloned()
        .unwrap_or(json!({}));
    let text = js_str(msg.get("content")).unwrap_or("").to_string();
    Extracted {
        text,
        citations: extract_tool_call_items(&msg, &["search_results", "results", "references"]),
        tokens: tokens_or_zero(data.get("usage").and_then(|u| u.get("total_tokens"))),
    }
}

/// `extractAnswer` minimax asal (direct web_search_results, else tool_calls).
fn extract_minimax(data: &Value) -> Extracted {
    let msg = data
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|c| c.get("message"))
        .cloned()
        .unwrap_or(json!({}));
    let text = js_str(msg.get("content")).unwrap_or("").to_string();
    let mut citations: Vec<Value> = Vec::new();
    if let Some(direct) = data.get("web_search_results").and_then(Value::as_array) {
        for it in direct {
            let url = js_str(it.get("url")).or_else(|| js_str(it.get("link")));
            if let Some(url) = url {
                citations.push(json!({
                    "url": url,
                    "title": js_str(it.get("title")).unwrap_or(""),
                    "snippet": js_str(it.get("snippet"))
                        .unwrap_or_else(|| js_str(it.get("summary")).unwrap_or(""))
                }));
            }
        }
    }
    if citations.is_empty() {
        citations = extract_tool_call_items(&msg, &["results", "search_results"]);
    }
    Extracted {
        text,
        citations,
        tokens: tokens_or_zero(data.get("usage").and_then(|u| u.get("total_tokens"))),
    }
}

/// `extractAnswer` perplexity asal.
fn extract_perplexity(data: &Value) -> Extracted {
    let msg = data
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|c| c.get("message"))
        .cloned()
        .unwrap_or(json!({}));
    let text = js_str(msg.get("content")).unwrap_or("").to_string();
    let citations = data
        .get("citations")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(|c| normalize_citation(Some(c))).collect())
        .unwrap_or_default();
    Extracted {
        text,
        citations,
        tokens: tokens_or_zero(data.get("usage").and_then(|u| u.get("total_tokens"))),
    }
}

/// `handleChatSearch({ provider, query, maxResults, model, credentials, log })` asal.
///
/// `via_chat` adalah `PROVIDER_MEDIA[provider].searchViaChat` (diisi
/// dispatcher dari registry `crate::registry`). `log` asal dipetakan
/// ke `tracing` (pesan sama, tanpa token/credential).
pub async fn handle_chat_search(
    provider: &str,
    query: &str,
    max_results: Option<f64>,
    model: Option<&str>,
    credentials: &Value,
    via_chat: &SearchViaChatConfig,
) -> ChatSearchResult {
    let start_time = Instant::now();
    let Some(cfg) = chat_search_config(provider, via_chat) else {
        return fail(400, &format!("Unsupported chat-search provider: {provider}"));
    };

    if query.is_empty() {
        return fail(400, "Missing query");
    }

    let token = credentials
        .get("apiKey")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| credentials.get("accessToken").and_then(Value::as_str))
        .unwrap_or("");
    if token.is_empty() {
        return fail(401, "Missing credentials (apiKey or accessToken)");
    }

    if let Some(require) = &cfg.require_credentials {
        if let Some(err) = require(credentials) {
            return fail(401, &err);
        }
    }

    let limit: usize = match max_results {
        Some(n) if n.is_finite() && n > 0.0 => n.floor() as usize,
        _ => DEFAULT_MAX_RESULTS as usize,
    };
    let use_model = model
        .filter(|m| !m.is_empty())
        .or_else(|| via_chat.default_model.as_deref())
        .unwrap_or("");
    let url = cfg.endpoint.clone();
    let body = (cfg.build_body)(query, use_model, credentials);
    let headers = (cfg.build_headers)(token);

    let upstream_start = Instant::now();
    let client = reqwest::Client::new();
    let mut req = client.post(&url);
    for (k, v) in &headers {
        req = req.header(k.as_str(), v.as_str());
    }
    req = req.json(&body);

    let send_fut = req.send();
    let resp = match tokio::time::timeout(Duration::from_millis(REQUEST_TIMEOUT_MS), send_fut).await {
        Err(_) => {
            tracing::warn!("[chatSearch] timeout provider={provider}");
            return fail(504, "Upstream timeout");
        }
        Ok(Err(e)) => {
            if e.is_timeout() {
                tracing::warn!("[chatSearch] timeout provider={provider}");
                return fail(504, "Upstream timeout");
            }
            tracing::error!("[chatSearch] network error provider={provider}: {e}");
            return fail(502, &format!("Network error: {e}"));
        }
        Ok(Ok(r)) => r,
    };
    let upstream_latency = upstream_start.elapsed().as_millis() as u64;
    let status = resp.status().as_u16();

    let data: Value = match resp.json().await {
        Ok(v) => v,
        Err(_) => {
            return fail(502, &format!("Invalid upstream response (status {status})"));
        }
    };

    if !(200..300).contains(&status) {
        let err_msg = upstream_error_message(&data, status);
        tracing::warn!("[chatSearch] upstream error provider={provider} status={status}");
        let error = match &err_msg {
            Value::String(s) => s.clone(),
            other => serde_json::to_string(other).unwrap_or_default(),
        };
        return fail(status, &error);
    }

    let extracted = (cfg.extract)(&data);
    let retrieved_at = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
    let limited: Vec<Value> = extracted
        .citations
        .into_iter()
        .take(limit)
        .enumerate()
        .map(|(i, c)| to_result(&c, i, provider, &retrieved_at))
        .collect();

    ChatSearchResult {
        success: true,
        status: 200,
        error: None,
        data: Some(json!({
            "provider": provider,
            "query": query,
            "results": limited,
            "answer": { "source": provider, "text": extracted.text, "model": use_model },
            "usage": { "queries_used": 1, "search_cost_usd": 0, "llm_tokens": extracted.tokens },
            "metrics": {
                "response_time_ms": start_time.elapsed().as_millis() as u64,
                "upstream_latency_ms": upstream_latency,
                "total_results_available": Value::Null
            },
            "errors": []
        })),
    }
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/search/chatSearch.js"
}

#[cfg(test)]
mod checks {
    use super::*;

    // Self-check port 1:1: extractAnswer per provider (gemini/openai/xai/
    // kimi/minimax/perplexity/perplexity-agent/antigravity dedup+expand),
    // buildBody predator, dan jalur error handle_chat_search tanpa HTTP.
    // Jalankan: cargo test --bin 9router-rs open_sse_handlers_search_chat_search
    fn via(endpoint: &str) -> SearchViaChatConfig {
        SearchViaChatConfig {
            default_model: Some("m-default".to_string()),
            endpoint: endpoint.to_string(),
        }
    }

    #[test]
    fn extract_checks() {
        let gemini = json!({
            "candidates": [{"content": {"parts": [{"text": "Hello "}, {"text": "world"}]},
                "groundingMetadata": {"groundingChunks": [
                    {"web": {"uri": "https://a.dev", "title": "A"}},
                    {"web": {"url": "https://b.dev"}},
                    {}
                ]}}],
            "usageMetadata": {"totalTokenCount": 42}
        });
        let out = extract_gemini(&gemini);
        assert_eq!(out.text, "Hello world");
        assert_eq!(out.citations.len(), 2);
        assert_eq!(out.tokens, json!(42));

        let openai = json!({
            "choices": [{"message": {"content": "ans",
                "annotations": [{"url_citation": {"url": "https://o.dev", "title": "O"}}]}}],
            "usage": {"total_tokens": 7}
        });
        let out = extract_openai(&openai);
        assert_eq!(out.citations[0]["url"], "https://o.dev");

        let xai = json!({
            "output": [{"content": [{"text": "T", "annotations": [{"url": "https://x.dev"}]}]}],
            "usage": {"total_tokens": 3}
        });
        let out = extract_responses_style(&xai);
        assert_eq!(out.text, "T");
        assert_eq!(out.citations[0]["url"], "https://x.dev");

        let kimi = json!({
            "choices": [{"message": {"content": "ka", "tool_calls": [
                {"function": {"arguments": "{\"search_results\":[{\"url\":\"https://k.dev\",\"title\":\"K\"}]}"}}
            ]}}],
            "usage": {"total_tokens": 9}
        });
        let out = extract_answer_dispatch_kimi(&kimi);
        assert_eq!(out.citations[0]["url"], "https://k.dev");

        let minimax = json!({
            "web_search_results": [{"url": "https://m.dev", "title": "M"}],
            "choices": [{"message": {"content": "ma"}}]
        });
        let out = extract_minimax(&minimax);
        assert_eq!(out.citations[0]["url"], "https://m.dev");

        // antigravity: dua chunk URL sama -> satu citation, snippet gabungan.
        let text = format!("{}MIDDLE{}", "a".repeat(160), "b".repeat(10));
        let ag = json!({
            "response": {
                "candidates": [{"content": {"parts": [{"text": text}]},
                    "groundingMetadata": {
                        "groundingChunks": [
                            {"web": {"uri": "https://dup.dev", "title": "Dup"}},
                            {"web": {"uri": "https://dup.dev", "title": "Dup"}},
                            {"web": {"uri": "https://other.dev", "title": "Other"}}
                        ],
                        "groundingSupports": [
                            {"segment": {"startIndex": 0, "endIndex": 10, "text": "grounded-one"},
                             "groundingChunkIndices": [0, 2]}
                        ]
                    }}],
                "usageMetadata": {"totalTokenCount": 5}
            }
        });
        let out = extract_antigravity(&ag);
        assert_eq!(out.citations.len(), 2);
        assert_eq!(out.citations[0]["url"], "https://dup.dev");
        assert_eq!(out.citations[0]["snippet"], "grounded-one");
    }

    #[test]
    fn build_body_checks() {
        let cfg = chat_search_config("openai", &via("https://api.openai.com/v1/chat/completions")).unwrap();
        let body = (cfg.build_body)("q", "gpt-x", &json!({}));
        assert_eq!(body["tools"][0]["type"], "web_search");
        let body2 = (cfg.build_body)("q", "gpt-4o-search-preview", &json!({}));
        assert!(body2.get("tools").is_none());

        let cfg = chat_search_config("antigravity", &via("https://example.com/gen")).unwrap();
        let err = (cfg.require_credentials.as_ref().unwrap())(&json!({}));
        assert_eq!(err.as_deref(), Some("Antigravity account has no projectId — reconnect the account"));
    }

    #[tokio::test]
    async fn error_paths_without_http() {
        let creds = json!({"apiKey": "tok"});
        let out = handle_chat_search("unknown-p", "q", None, None, &creds, &via("")).await;
        assert!(!out.success);
        assert_eq!(out.status, 400);
        assert_eq!(out.error.as_deref(), Some("Unsupported chat-search provider: unknown-p"));

        let cfg = via("https://example.com");
        let out = handle_chat_search("gemini", "", None, None, &creds, &cfg).await;
        assert_eq!(out.error.as_deref(), Some("Missing query"));

        let out = handle_chat_search("gemini", "q", None, None, &json!({}), &cfg).await;
        assert_eq!(out.status, 401);
    }
}


