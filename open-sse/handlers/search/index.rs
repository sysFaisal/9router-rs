//! Port 1:1 dari 9router `open-sse/handlers/search/index.js` (231 baris).
//!
//! JS name mapping: `handleSearchCore` -> [`handle_search_core`],
//! `tryDedicatedProvider` -> `try_dedicated_provider`,
//! `sanitizeQuery`/`sanitizeHeaders`/`jsonResponse`/`errorResult`/
//! `successResult`/`configuredOrigin` -> snake_case sama.
//!
//! Perbedaan yang dipaksa port:
//! - `fetchPublic` asal (`src/shared/utils/ssrfGuard.js`: validasi
//!   resolusi DNS + redirect manual) belum terport penuh (stub
//!   `stub_shared_utils_ssrfGuard`). Seam [`fetch_public`] di bawah
//!   menerapkan layer 1 statis (`assert_public_url` dari
//!   `callers.rs`, 1:1) untuk URL non-trusted dan meneruskan origin
//!   admin-configured apa adanya — fail-closed untuk literal
//!   host/IP internal, tanpa resolusi DNS/redirect guard.
//!   ponytail: ganti dengan ssrfGuard penuh saat terport (DNS layer 2
//!   + redirect layer 3); sampai saat itu redirect reqwest default
//!   mengikuti — JANGAN dipakai streaming ke origin tak tepercaya.
//! - `AbortController`+timeout JS -> `tokio::time::timeout`; error
//!   timeout dibedakan (AbortError dikenal dari `is_timeout()`).
//! - `provider`/`providerConfig` asal adalah object registry JS;
//!   di sini [`SearchProvider`]/[`SearchConfig`] diteruskan pemanggil
//!   (koordinator mengisi dari `crate::registry` milik provider).
//! - `handleChatSearch` dipanggil lewat
//!   [`crate::open_sse_handlers_search_chat_search::handle_chat_search`]
//!   (file saudara di scope ini, terport penuh).
//!   Wiring koordinator: modul datar crate root
//!   `open_sse_handlers_search_{index,callers,chat_search,normalizers}`.

#![allow(dead_code)]

use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use crate::open_sse_handlers_search_callers::{
    build_search_request, ContentOptions, SearchProviderConfig, SearchRequestParams,
};
use crate::open_sse_handlers_search_chat_search::{handle_chat_search, SearchViaChatConfig};
use crate::open_sse_handlers_search_normalizers::normalize_search_response;

/// `GLOBAL_TIMEOUT_MS` asal.
pub const GLOBAL_TIMEOUT_MS: u64 = 15000;
/// `NON_RETRIABLE` asal.
const NON_RETRIABLE: &[u16] = &[400, 401, 403, 404];

/// Bentuk `provider` asal (subset yang dipakai dispatcher).
#[derive(Debug, Clone, Default)]
pub struct SearchProvider {
    pub id: String,
    pub search_via_chat: Option<SearchViaChatConfig>,
}

/// Bentuk `providerConfig` (`provider.searchConfig`) asal.
#[derive(Debug, Clone, Default)]
pub struct SearchConfig {
    pub auth_type: Option<String>,
    pub timeout_ms: Option<u64>,
    pub default_max_results: Option<i64>,
    pub max_max_results: Option<i64>,
    pub search_types: Vec<String>,
    pub cost_per_query: Option<Value>,
    pub credits_per_result: Option<f64>,
    pub base_url: String,
    pub method: Option<String>,
    pub max_redirects: Option<u32>,
}

/// Hasil dispatcher asal: `{ success, status?, error?, data?, response }`.
#[derive(Debug, Clone)]
pub struct SearchCoreResult {
    pub success: bool,
    pub status: u16,
    pub error: Option<String>,
    pub data: Option<Value>,
    /// Body JSON + status untuk `new Response(...)` asal.
    pub response_body: Value,
}

/// `sanitizeQuery(query)` asal.
fn sanitize_query(query: &str) -> Result<String, String> {
    if query.chars().any(|c| {
        let u = c as u32;
        (0x00..=0x08).contains(&u) || u == 0x0B || u == 0x0C || (0x0E..=0x1F).contains(&u) || u == 0x7F
    }) {
        return Err("Query contains invalid control characters".to_string());
    }
    // JS normalize("NFKC") butuh unicode-normalization (belum di Cargo.toml);
    // ponytail: trim + collapse whitespace saja sampai crate ditambah
    // koordinator (gap dilaporkan di worker_done). Perilaku NFKC hanya
    // berbeda untuk ligatur/kompatibilitas penuh — tidak mengubah
    // penolakan/kolom kosong dalam praktik query pencarian.
    let clean: String = query.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() {
        return Err("Query is empty after normalization".to_string());
    }
    Ok(clean)
}

/// `sanitizeHeaders(headers)` asal.
fn sanitize_headers(headers: &[(String, String)]) -> Vec<(String, String)> {
    headers
        .iter()
        .map(|(k, v)| {
            let cleaned: String = v.chars().filter(|c| (*c as u32) <= 0xFF).collect();
            (k.clone(), cleaned.trim().to_string())
        })
        .collect()
}

/// `jsonResponse(payload, status)` asal (disimpan sebagai Value di Rust).
fn json_response(payload: &Value) -> Value {
    payload.clone()
}

/// `errorResult(status, error)` asal.
fn error_result(status: u16, error: &str) -> SearchCoreResult {
    let body = json!({ "error": { "message": error, "code": status } });
    SearchCoreResult {
        success: false,
        status,
        error: Some(error.to_string()),
        data: None,
        response_body: json_response(&body),
    }
}

/// `successResult(data)` asal.
fn success_result(data: Value) -> SearchCoreResult {
    SearchCoreResult {
        success: true,
        status: 200,
        error: None,
        response_body: json_response(&data),
        data: Some(data),
    }
}

/// `configuredOrigin(providerConfig)` asal: `[new URL(baseUrl).origin]` atau `[]`.
fn configured_origin(base_url: &str) -> Option<String> {
    let parsed = url::Url::parse(base_url).ok()?;
    Some(parsed.origin().ascii_serialization())
}

/// `fetchPublic(url, init, { trustedOrigins, maxRedirects })` seam —
/// lihat doc modul (layer 1 saja, fail-closed untuk literal internal).
async fn fetch_public(
    url: &str,
    method: &str,
    headers: &[(String, String)],
    body: Option<&str>,
    timeout_ms: u64,
    trusted_origins: &[String],
) -> Result<reqwest::Response, String> {
    let origin = url::Url::parse(url)
        .ok()
        .map(|u| u.origin().ascii_serialization());
    let trusted = origin
        .as_ref()
        .map(|o| trusted_origins.contains(o))
        .unwrap_or(false);
    if !trusted {
        crate::open_sse_handlers_search_callers::assert_public_url(url)?;
    }
    let client = reqwest::Client::new();
    let mut req = match method {
        "POST" => client.post(url),
        "GET" => client.get(url),
        other => client.request(
            reqwest::Method::from_bytes(other.as_bytes()).unwrap_or(reqwest::Method::GET),
            url,
        ),
    };
    for (k, v) in headers {
        req = req.header(k.as_str(), v.as_str());
    }
    if let Some(b) = body {
        req = req.body(b.to_string());
    }
    match tokio::time::timeout(Duration::from_millis(timeout_ms), req.send()).await {
        Err(_) => Err("Aborted: timeout".to_string()),
        Ok(Ok(r)) => Ok(r),
        Ok(Err(e)) => Err(e.to_string()),
    }
}

fn redact_token(text: &str, token: Option<&str>) -> String {
    match token {
        Some(t) if !t.is_empty() => text.replace(t, "[redacted]"),
        _ => text.to_string(),
    }
}

/// `tryDedicatedProvider({ provider, providerConfig, body, credentials,
/// log, globalStartTime })` asal.
#[allow(clippy::too_many_arguments)]
async fn try_dedicated_provider(
    provider: &SearchProvider,
    provider_config: &SearchConfig,
    body: &Value,
    credentials: &Value,
    global_start_time: Instant,
) -> SearchCoreResult {
    let start_time = Instant::now();
    let token = credentials
        .get("apiKey")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| credentials.get("accessToken").and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if provider_config.auth_type.as_deref() != Some("none") && token.is_none() {
        return SearchCoreResult {
            success: false,
            status: 401,
            error: Some(format!("No credentials for provider: {}", provider.id)),
            data: None,
            response_body: Value::Null,
        };
    }

    let search_type = body
        .get("search_type")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| provider_config.search_types.first().cloned())
        .unwrap_or_else(|| "web".to_string());
    let max_results_raw = body
        .get("max_results")
        .and_then(Value::as_i64)
        .filter(|n| *n != 0)
        .unwrap_or(provider_config.default_max_results.unwrap_or(5));
    let max_results = max_results_raw.min(provider_config.max_max_results.unwrap_or(100));
    let params = SearchRequestParams {
        query: body.get("query").and_then(Value::as_str).unwrap_or("").to_string(),
        search_type: search_type.clone(),
        max_results,
        token: token.clone(),
        country: body.get("country").and_then(Value::as_str).map(str::to_string),
        language: body.get("language").and_then(Value::as_str).map(str::to_string),
        time_range: body.get("time_range").and_then(Value::as_str).map(str::to_string),
        offset: body.get("offset").and_then(Value::as_i64),
        domain_filter: body
            .get("domain_filter")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()),
        content_options: body
            .get("content_options")
            .cloned()
            .and_then(|v| serde_json::from_value::<ContentOptions>(v).ok()),
        provider_options: body.get("provider_options").and_then(Value::as_object).cloned(),
        provider_specific_data: credentials
            .get("providerSpecificData")
            .and_then(Value::as_object)
            .cloned(),
    };

    let cfg = SearchProviderConfig {
        id: provider.id.clone(),
        base_url: provider_config.base_url.clone(),
        method: provider_config.method.clone(),
    };
    let built = match build_search_request(&cfg, &params) {
        Ok(b) => b,
        Err(msg) => {
            return SearchCoreResult {
                success: false,
                status: 400,
                error: Some(msg),
                data: None,
                response_body: Value::Null,
            };
        }
    };

    // Timeout = min(provider timeout, remaining global)
    let elapsed = global_start_time.elapsed().as_millis() as i64;
    let remaining = GLOBAL_TIMEOUT_MS as i64 - elapsed;
    let timeout = (provider_config.timeout_ms.unwrap_or(10000) as i64)
        .min(remaining.max(1000)) as u64;

    tracing::info!(
        "SEARCH {} | {:?} | type={}",
        provider.id,
        params.query.chars().take(80).collect::<String>(),
        params.search_type
    );

    let trusted = configured_origin(&provider_config.base_url)
        .map(|o| vec![o])
        .unwrap_or_default();
    let clean_headers = sanitize_headers(&built.init.headers);
    let resp_result = fetch_public(
        &built.url,
        &built.init.method,
        &clean_headers,
        built.init.body.as_deref(),
        timeout,
        &trusted,
    )
    .await;

    let resp = match resp_result {
        Ok(r) => r,
        Err(err_msg) => {
            let is_timeout = err_msg.starts_with("Aborted");
            let status = if is_timeout { 504 } else { 502 };
            let detail = redact_token(&err_msg, token.as_deref());
            let error = format!(
                "{} {}: {}",
                provider.id,
                if is_timeout { "timeout" } else { "error" },
                detail
            );
            tracing::error!("SEARCH {error}");
            return SearchCoreResult {
                success: false,
                status,
                error: Some(error),
                data: None,
                response_body: Value::Null,
            };
        }
    };

    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        let err_text = resp.text().await.unwrap_or_default();
        let detail: String = redact_token(&err_text, token.as_deref())
            .chars()
            .take(200)
            .collect();
        tracing::error!("SEARCH {} {}: {}", provider.id, status, detail);
        return SearchCoreResult {
            success: false,
            status,
            error: Some(format!("{} returned {}: {}", provider.id, status, detail)),
            data: None,
            response_body: Value::Null,
        };
    }

    let data: Value = match resp.json().await {
        Ok(v) => v,
        Err(e) => {
            let is_timeout = e.is_timeout();
            let st = if is_timeout { 504 } else { 502 };
            let detail = redact_token(&e.to_string(), token.as_deref());
            let error = format!(
                "{} {}: {}",
                provider.id,
                if is_timeout { "timeout" } else { "error" },
                detail
            );
            return SearchCoreResult {
                success: false,
                status: st,
                error: Some(error),
                data: None,
                response_body: Value::Null,
            };
        }
    };

    let normalized = normalize_search_response(&provider.id, &data, &params.query, &params.search_type);
    // TinyFish uses fixed 10-result pages; offset within a page is applied locally.
    let page_offset = if provider.id == "tinyfish" {
        match params.offset {
            Some(o) if o > 0 => (o % 10) as usize,
            _ => 0,
        }
    } else {
        0
    };
    let end = (page_offset + params.max_results.max(0) as usize).min(normalized.results.len());
    let results: Vec<Value> = normalized
        .results
        .iter()
        .skip(page_offset)
        .take(end - page_offset)
        .cloned()
        .collect();
    let duration = start_time.elapsed().as_millis() as u64;
    let mut usage = Map::new();
    usage.insert("queries_used".to_string(), json!(1));
    usage.insert(
        "search_cost_usd".to_string(),
        provider_config.cost_per_query.clone().unwrap_or(Value::Null),
    );
    if let Some(credits) = provider_config.credits_per_result {
        usage.insert(
            "provider_credits_used".to_string(),
            json!(results.len() as f64 * credits),
        );
    }

    let mut out_data = Map::new();
    out_data.insert("provider".to_string(), Value::String(provider.id.clone()));
    out_data.insert("query".to_string(), Value::String(params.query.clone()));
    out_data.insert("results".to_string(), Value::Array(results));
    out_data.insert("answer".to_string(), Value::Null);
    out_data.insert("usage".to_string(), Value::Object(usage));
    if let Some(pagination) = &normalized.pagination {
        out_data.insert("pagination".to_string(), pagination.clone());
    }
    out_data.insert(
        "metrics".to_string(),
        json!({
            "response_time_ms": duration,
            "upstream_latency_ms": duration,
            "total_results_available": normalized.total_results
        }),
    );
    out_data.insert("errors".to_string(), Value::Array(Vec::new()));

    SearchCoreResult {
        success: true,
        status: 200,
        error: None,
        data: Some(Value::Object(out_data)),
        response_body: Value::Null,
    }
}

/// `handleSearchCore({ body, provider, providerConfig, credentials, log })` asal.
pub async fn handle_search_core(
    body: &Value,
    provider: &SearchProvider,
    provider_config: Option<&SearchConfig>,
    credentials: &Value,
) -> SearchCoreResult {
    let global_start_time = Instant::now();

    // 1. Sanitize query
    let raw_query = body.get("query").and_then(Value::as_str).unwrap_or("");
    let clean = match sanitize_query(raw_query) {
        Ok(c) => c,
        Err(e) => return error_result(400, &e),
    };

    // 2. Route: dedicated search API takes priority over chat-based
    let result: SearchCoreResult = if let Some(cfg) = provider_config {
        try_dedicated_provider(provider, cfg, body, credentials, global_start_time).await
    } else if let Some(via) = &provider.search_via_chat {
        let max_results = body.get("max_results").and_then(Value::as_f64);
        let chat = handle_chat_search(
            &provider.id,
            &clean,
            max_results,
            via.default_model.as_deref(),
            credentials,
            via,
        )
        .await;
        SearchCoreResult {
            success: chat.success,
            status: chat.status,
            error: chat.error,
            data: chat.data,
            response_body: Value::Null,
        }
    } else {
        return error_result(400, &format!("Provider {} does not support web search", provider.id));
    };

    if result.success {
        return success_result(result.data.clone().unwrap_or(Value::Null));
    }

    // 3. Failover within global timeout for retriable errors
    let within_global = global_start_time.elapsed().as_millis() < GLOBAL_TIMEOUT_MS as u128;
    if !NON_RETRIABLE.contains(&result.status)
        && within_global
        && provider.search_via_chat.is_some()
        && provider_config.is_some()
    {
        let via = provider.search_via_chat.as_ref().unwrap();
        tracing::warn!(
            "SEARCH {} dedicated failed ({}), falling back to chat-based search",
            provider.id,
            result.status
        );
        let max_results = body.get("max_results").and_then(Value::as_f64);
        let fallback = handle_chat_search(
            &provider.id,
            &clean,
            max_results,
            via.default_model.as_deref(),
            credentials,
            via,
        )
        .await;
        if fallback.success {
            return success_result(fallback.data.clone().unwrap_or(Value::Null));
        }
    }

    error_result(
        if result.status == 0 { 502 } else { result.status },
        result.error.as_deref().unwrap_or("Search failed"),
    )
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/search/index.js"
}

#[cfg(test)]
mod checks {
    use super::*;

    // Self-check port 1:1: sanitizeQuery (kontrol/kosong), origin config,
    // dan jalur error handle_search_core tanpa HTTP (provider tak didukung,
    // kredensial kosong untuk dedicated, query kosong).
    // Jalankan: cargo test --bin 9road open_sse_handlers_search_index
    #[test]
    fn sanitize_and_origin_checks() {
        assert_eq!(sanitize_query("  hello   world "), Ok("hello world".to_string()));
        assert_eq!(
            sanitize_query("bad\u{0001}query"),
            Err("Query contains invalid control characters".to_string())
        );
        assert_eq!(
            sanitize_query("   "),
            Err("Query is empty after normalization".to_string())
        );
        assert_eq!(
            configured_origin("https://api.search.brave.com/res/v1"),
            Some("https://api.search.brave.com".to_string())
        );
        assert_eq!(configured_origin("not a url"), None);
    }

    #[tokio::test]
    async fn routing_error_checks() {
        let provider = SearchProvider {
            id: "nope".to_string(),
            search_via_chat: None,
        };
        let out = handle_search_core(&json!({"query": "q"}), &provider, None, &json!({})).await;
        assert!(!out.success);
        assert_eq!(out.status, 400);
        assert_eq!(out.error.as_deref(), Some("Provider nope does not support web search"));

        // dedicated tanpa kredensial -> 401 (tanpa HTTP)
        let provider = SearchProvider {
            id: "serper".to_string(),
            search_via_chat: None,
        };
        let cfg = SearchConfig {
            auth_type: Some("apikey".to_string()),
            base_url: "https://google.serper.dev".to_string(),
            ..Default::default()
        };
        let out = handle_search_core(
            &json!({"query": "q"}),
            &provider,
            Some(&cfg),
            &json!({}),
        )
        .await;
        assert_eq!(out.status, 401);
        assert_eq!(out.error.as_deref(), Some("No credentials for provider: serper"));

        // query kosong -> 400 sanitize
        let out = handle_search_core(&json!({"query": "  "}), &provider, Some(&cfg), &json!({})).await;
        assert_eq!(out.status, 400);
    }
}
