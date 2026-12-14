//! Port 1:1 dari 9router `open-sse/handlers/search/callers.js` (512 baris).
//!
//! JS name mapping: `parseDomainFilter` -> [`parse_domain_filter`],
//! `getProviderSetting` -> [`get_provider_setting`],
//! `resolveBaseUrl` -> [`resolve_base_url`],
//! `toPageNumber` -> [`to_page_number`],
//! `build*Request` -> `build_*_request`, `buildSearchRequest` ->
//! [`build_search_request`].
//!
//! Perbedaan yang dipaksa port:
//! - `SearchProviderConfig`/`SearchRequestParams`/`ContentOptions` asal
//!   (JSDoc) menjadi struct serde di bawah; field opsional `undefined`
//!   -> `Option` (`null` di JSON dianggap tidak ada, sama seperti asal
//!   yang membaca `providerOptions?.[key]`).
//! - `new URL(...)`/`URLSearchParams` -> [`url::Url`] +
//!   `url::form_urlencoded::Serializer` (butuh crate `url = "2"` di
//!   `Cargo.toml`; sudah ada di cache lokal `~/.cargo/registry` —
//!   koordinator menambahkannya, lihat worker_done).
//! - `JSON.stringify(body)` -> `serde_json::to_string`; urutan key
//!   object JS dipertahankan lewat `serde_json::Map` (preserve_order
//!   aktif di tree ini karena serde_json dipakai di mana-mana dengan
//!   `Map` berurutan).
//! - SSRF `assertPublicUrl` asal (`src/shared/utils/ssrfGuard.js`)
//!   belum terport penuh di tree Rust (stub `stub_shared_utils_ssrfGuard`).
//!   Seam lokal [`assert_public_url`] di bawah mengimplementasikan
//!   layer 1 asal 1:1 (literal host/IP check) supaya override
//!   `baseUrl` dari klien tetap fail-closed; koordinator menggantinya
//!   dengan `fetchPublic` penuh saat ssrfGuard terport.

#![allow(dead_code)]

use serde_json::{json, Map, Value};

/// `ContentOptions` asal (JSDoc callers.js).
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ContentOptions {
    pub snippet: Option<bool>,
    pub full_page: Option<bool>,
    pub format: Option<String>,
    pub max_characters: Option<f64>,
}

/// `SearchRequestParams` asal (JSDoc callers.js).
#[derive(Debug, Clone, Default)]
pub struct SearchRequestParams {
    pub query: String,
    pub search_type: String,
    pub max_results: i64,
    pub token: Option<String>,
    pub country: Option<String>,
    pub language: Option<String>,
    pub time_range: Option<String>,
    pub offset: Option<i64>,
    pub domain_filter: Option<Vec<String>>,
    pub content_options: Option<ContentOptions>,
    pub provider_options: Option<Map<String, Value>>,
    pub provider_specific_data: Option<Map<String, Value>>,
}

/// `SearchProviderConfig` asal (JSDoc callers.js).
#[derive(Debug, Clone, Default)]
pub struct SearchProviderConfig {
    pub id: String,
    pub base_url: String,
    pub method: Option<String>,
}

/// `{ url, init }` asal (`RequestInit`: hanya field yang dipakai builder).
#[derive(Debug, Clone, PartialEq)]
pub struct SearchRequestInit {
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

/// `{ url, init }` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct BuiltSearchRequest {
    pub url: String,
    pub init: SearchRequestInit,
}

// ── SSRF layer 1 (port 1:1 `assertPublicUrl` dari ssrfGuard.js) ──────────

const BLOCKED_HOSTNAMES: &[&str] = &["localhost", "ip6-localhost", "ip6-loopback"];
const BLOCKED_SUFFIXES: &[&str] = &[".internal", ".local", ".localhost"];

fn ipv4_to_int(host: &str) -> Option<u32> {
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    let mut value: u32 = 0;
    for part in parts {
        if part.is_empty() || part.len() > 3 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let octet: u32 = part.parse().ok()?;
        if octet > 255 {
            return None;
        }
        value = value * 256 + octet;
    }
    Some(value)
}

fn is_blocked_ipv4_int(ip: u32) -> bool {
    // [base, bits] persis asal.
    const RANGES: &[(u32, u32)] = &[
        (0x0000_0000, 8),  // 0.0.0.0/8
        (0x0A00_0000, 8),  // 10.0.0.0/8
        (0x6440_0000, 10), // 100.64.0.0/10
        (0x7F00_0000, 8),  // 127.0.0.0/8
        (0xA9FE_0000, 16), // 169.254.0.0/16
        (0xAC10_0000, 12), // 172.16.0.0/12
        (0xC0A8_0000, 16), // 192.168.0.0/16
    ];
    RANGES.iter().any(|(base, bits)| {
        let mask: u32 = if *bits == 0 { 0 } else { 0xFFFF_FFFFu32 << (32 - bits) };
        (ip & mask) == (base & mask)
    })
}

fn is_blocked_ipv4(host: &str) -> bool {
    ipv4_to_int(host).map(is_blocked_ipv4_int).unwrap_or(false)
}

fn parse_hextets(s: &str) -> Option<Vec<u16>> {
    if s.is_empty() {
        return Some(Vec::new());
    }
    s.split(':')
        .map(|seg| {
            if seg.is_empty() || seg.len() > 4 || !seg.bytes().all(|b| b.is_ascii_hexdigit()) {
                None
            } else {
                u16::from_str_radix(seg, 16).ok()
            }
        })
        .collect()
}

/// `parseIPv6ToGroups` asal (semua bentuk tekstual IPv6 -> 8 grup).
fn parse_ipv6_to_groups(raw_host: &str) -> Option<Vec<u16>> {
    let mut host = raw_host.to_lowercase();
    let mut v4_groups: Vec<u16> = Vec::new();
    // v4TailMatch: /(\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3})$/
    let tail_start = host.rfind(|c: char| c == ':' || c == '.').map(|i| i + 1).unwrap_or(0);
    // cari awalan dotted-quad di akhir: ambil kandidat dari titik-titik terakhir
    let candidate = {
        let bytes = host.as_bytes();
        let mut start = host.len();
        while start > 0 && (bytes[start - 1].is_ascii_digit() || bytes[start - 1] == b'.') {
            start -= 1;
        }
        &host[start..]
    };
    let _ = tail_start;
    if let Some(v4) = ipv4_to_int(candidate) {
        let hi = ((v4 >> 16) & 0xFFFF) as u16;
        let lo = (v4 & 0xFFFF) as u16;
        v4_groups = vec![hi, lo];
        host = host[..host.len() - candidate.len()].to_string();
        if host.ends_with("::") {
            // leave both colons (asal)
        } else if host.ends_with(':') {
            host = host[..host.len() - 1].to_string();
        }
    }
    let double_colon_parts: Vec<&str> = host.split("::").collect();
    if double_colon_parts.len() > 2 {
        return None;
    }
    let groups: Vec<u16>;
    if double_colon_parts.len() == 2 {
        let head = parse_hextets(double_colon_parts[0])?;
        let tail = parse_hextets(double_colon_parts[1])?;
        let v4_len = v4_groups.len();
        let missing = 8isize - head.len() as isize - tail.len() as isize - v4_len as isize;
        if missing < 0 {
            return None;
        }
        let mut g = head;
        g.extend(std::iter::repeat(0u16).take(missing as usize));
        g.extend(tail);
        g.extend(v4_groups.iter().copied());
        groups = g;
    } else {
        let mut g = parse_hextets(&host)?;
        g.extend(v4_groups.iter().copied());
        groups = g;
    }
    if groups.len() == 8 {
        Some(groups)
    } else {
        None
    }
}

fn is_blocked_ipv6_groups(g: &[u16]) -> bool {
    let is_zero = |n: usize| g.get(n).copied().unwrap_or(0) == 0;
    // loopback ::1
    if (0..7).all(is_zero) && g.get(7).copied() == Some(1) {
        return true;
    }
    // unspecified ::
    if (0..8).all(is_zero) {
        return true;
    }
    // link-local fe80::/10
    if g.first().copied().unwrap_or(0) & 0xFFC0 == 0xFE80 {
        return true;
    }
    // unique local fc00::/7
    if g.first().copied().unwrap_or(0) & 0xFE00 == 0xFC00 {
        return true;
    }
    let low32: u32 = (((g[6] as u32) << 16) | g[7] as u32) as u32;
    // IPv4-mapped ::ffff:a.b.c.d
    if (0..5).all(is_zero) && g[5] == 0xFFFF {
        return is_blocked_ipv4_int(low32);
    }
    // NAT64 well-known 64:ff9b::/96
    if g[0] == 0x0064 && g[1] == 0xFF9B && (2..6).all(is_zero) {
        return is_blocked_ipv4_int(low32);
    }
    // IPv4-compatible ::a.b.c.d (deprecated)
    if (0..6).all(is_zero) && low32 != 0 {
        return is_blocked_ipv4_int(low32);
    }
    false
}

fn normalize_host(hostname: &str) -> String {
    hostname.to_lowercase().trim_end_matches('.').to_string()
}

fn is_blocked_host(host: &str) -> bool {
    if BLOCKED_HOSTNAMES.contains(&host) {
        return true;
    }
    if BLOCKED_SUFFIXES.iter().any(|s| host.ends_with(s)) {
        return true;
    }
    if is_blocked_ipv4(host) {
        return true;
    }
    if host.contains(':') {
        let bare = host.trim_matches(|c| c == '[' || c == ']');
        if let Some(groups) = parse_ipv6_to_groups(bare) {
            if is_blocked_ipv6_groups(&groups) {
                return true;
            }
        }
    }
    false
}

/// `assertPublicUrl(rawUrl)` asal — layer 1 saja (tanpa DNS).
/// ponytail: `assertPublicUrlResolved` (layer 2, DNS) + `fetchPublic`
/// (layer 3, redirect manual) adalah `stub_shared_utils_ssrfGuard`
/// yang belum terport; seam ini fail-closed untuk literal host/IP.
/// Upgrade path: ganti isi dengan ssrfGuard penuh saat terport.
pub fn assert_public_url(raw_url: &str) -> Result<(), String> {
    let parsed = url::Url::parse(raw_url).map_err(|e| e.to_string())?;
    let hostname = parsed.host_str().unwrap_or("");
    let host = normalize_host(hostname);
    if is_blocked_host(&host) {
        return Err("Blocked URL: internal host".to_string());
    }
    Ok(())
}

// ── Helpers ─────────────────────────────────────────────────────────────

/// `parseDomainFilter(domainFilter)` asal.
pub fn parse_domain_filter(domain_filter: Option<&[String]>) -> (Vec<String>, Vec<String>) {
    let Some(domain_filter) = domain_filter else {
        return (Vec::new(), Vec::new());
    };
    if domain_filter.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let includes: Vec<String> = domain_filter
        .iter()
        .filter(|d| !d.starts_with('-'))
        .cloned()
        .collect();
    let excludes: Vec<String> = domain_filter
        .iter()
        .filter(|d| d.starts_with('-'))
        .map(|d| d[1..].to_string())
        .collect();
    (includes, excludes)
}

/// `getProviderSetting(params, key)` asal.
pub fn get_provider_setting(params: &SearchRequestParams, key: &str) -> Option<String> {
    let pick = |map: &Option<Map<String, Value>>| -> Option<String> {
        map.as_ref()
            .and_then(|m| m.get(key))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string())
    };
    pick(&params.provider_options).or_else(|| pick(&params.provider_specific_data))
}

/// `resolveBaseUrl(config, params)` asal.
pub fn resolve_base_url(
    config: &SearchProviderConfig,
    params: &SearchRequestParams,
) -> Result<String, String> {
    if let Some(override_url) = get_provider_setting(params, "baseUrl") {
        let parsed = url::Url::parse(&override_url)
            .map_err(|_| format!("Invalid baseUrl: {override_url}"))?;
        if parsed.scheme() != "http" && parsed.scheme() != "https" {
            // JS: `Invalid baseUrl protocol: ${parsed.protocol}` — protocol termasuk ':'.
            return Err(format!("Invalid baseUrl protocol: {}:", parsed.scheme()));
        }
        assert_public_url(&override_url)?;
        return Ok(override_url.trim_end_matches('/').to_string());
    }
    Ok(config.base_url.trim_end_matches('/').to_string())
}

/// `toPageNumber(offset, maxResults)` asal.
pub fn to_page_number(offset: Option<i64>, max_results: i64) -> Option<i64> {
    match offset {
        Some(o) if o > 0 && max_results > 0 => Some(o / max_results + 1),
        _ => None,
    }
}

// ── Provider Request Builders ───────────────────────────────────────────

fn headers(pairs: Vec<(&str, String)>) -> Vec<(String, String)> {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

fn body_json(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn qp_string(pairs: &[(String, String)]) -> String {
    let mut ser = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        ser.append_pair(k, v);
    }
    ser.finish()
}

fn token_or(params: &SearchRequestParams) -> String {
    // JS `${params.token}` dengan token undefined -> "undefined"; di Rust
    // dispatcher index.js sudah menolak token kosong untuk authType != none
    // sebelum build, jadi fallback kosong hanya tercapai untuk authType none.
    params.token.clone().unwrap_or_default()
}

fn build_serper_request(
    config: &SearchProviderConfig,
    params: &SearchRequestParams,
) -> Result<BuiltSearchRequest, String> {
    let endpoint = if params.search_type == "news" { "/news" } else { "/search" };
    let mut body = Map::new();
    body.insert("q".to_string(), Value::String(params.query.clone()));
    body.insert("num".to_string(), json!(params.max_results));
    if let Some(country) = &params.country {
        body.insert("gl".to_string(), Value::String(country.to_lowercase()));
    }
    if let Some(language) = &params.language {
        body.insert("hl".to_string(), Value::String(language.clone()));
    }
    Ok(BuiltSearchRequest {
        url: format!("{}{endpoint}", resolve_base_url(config, params)?),
        init: SearchRequestInit {
            method: "POST".to_string(),
            headers: headers(vec![
                ("Content-Type", "application/json".to_string()),
                ("X-API-Key", token_or(params)),
            ]),
            body: Some(body_json(&Value::Object(body))),
        },
    })
}

fn build_brave_request(
    config: &SearchProviderConfig,
    params: &SearchRequestParams,
) -> Result<BuiltSearchRequest, String> {
    let endpoint = if params.search_type == "news" { "/news/search" } else { "/web/search" };
    let mut qp: Vec<(String, String)> = vec![
        ("q".to_string(), params.query.clone()),
        ("count".to_string(), params.max_results.to_string()),
    ];
    if let Some(country) = &params.country {
        qp.push(("country".to_string(), country.clone()));
    }
    if let Some(language) = &params.language {
        qp.push(("search_lang".to_string(), language.clone()));
    }
    Ok(BuiltSearchRequest {
        url: format!(
            "{}{endpoint}?{}",
            resolve_base_url(config, params)?,
            qp_string(&qp)
        ),
        init: SearchRequestInit {
            method: "GET".to_string(),
            headers: headers(vec![
                ("Accept", "application/json".to_string()),
                ("X-Subscription-Token", token_or(params)),
            ]),
            body: None,
        },
    })
}

fn build_perplexity_request(
    config: &SearchProviderConfig,
    params: &SearchRequestParams,
) -> Result<BuiltSearchRequest, String> {
    let mut body = Map::new();
    body.insert("query".to_string(), Value::String(params.query.clone()));
    body.insert("max_results".to_string(), json!(params.max_results));
    if let Some(country) = &params.country {
        body.insert("country".to_string(), Value::String(country.clone()));
    }
    if let Some(language) = &params.language {
        body.insert(
            "search_language_filter".to_string(),
            Value::Array(vec![Value::String(language.clone())]),
        );
    }
    if let Some(df) = &params.domain_filter {
        if !df.is_empty() {
            body.insert(
                "search_domain_filter".to_string(),
                Value::Array(df.iter().map(|d| Value::String(d.clone())).collect()),
            );
        }
    }
    Ok(BuiltSearchRequest {
        url: resolve_base_url(config, params)?,
        init: SearchRequestInit {
            method: "POST".to_string(),
            headers: headers(vec![
                ("Content-Type", "application/json".to_string()),
                ("Authorization", format!("Bearer {}", token_or(params))),
            ]),
            body: Some(body_json(&Value::Object(body))),
        },
    })
}

fn build_desearch_request(
    config: &SearchProviderConfig,
    params: &SearchRequestParams,
) -> Result<BuiltSearchRequest, String> {
    let mut url = url::Url::parse(&config.base_url)
        .map_err(|e| e.to_string())?;
    url.query_pairs_mut().append_pair("query", &params.query);
    if let Some(offset) = params.offset {
        if !(0..=100).contains(&offset) {
            return Err("Desearch search offset must be an integer between 0 and 100".to_string());
        }
        url.query_pairs_mut().append_pair("start", &offset.to_string());
    }
    Ok(BuiltSearchRequest {
        url: url.to_string(),
        init: SearchRequestInit {
            method: config.method.clone().unwrap_or_default(),
            headers: headers(vec![
                ("Accept", "application/json".to_string()),
                ("Authorization", token_or(params)),
            ]),
            body: None,
        },
    })
}

fn build_exa_request(
    config: &SearchProviderConfig,
    params: &SearchRequestParams,
) -> Result<BuiltSearchRequest, String> {
    let (includes, excludes) = parse_domain_filter(params.domain_filter.as_deref());
    let mut body = Map::new();
    body.insert("query".to_string(), Value::String(params.query.clone()));
    body.insert("numResults".to_string(), json!(params.max_results));
    body.insert("type".to_string(), Value::String("auto".to_string()));
    body.insert("text".to_string(), Value::Bool(true));
    body.insert("highlights".to_string(), Value::Bool(true));
    if !includes.is_empty() {
        body.insert(
            "includeDomains".to_string(),
            Value::Array(includes.iter().map(|d| Value::String(d.clone())).collect()),
        );
    }
    if !excludes.is_empty() {
        body.insert(
            "excludeDomains".to_string(),
            Value::Array(excludes.iter().map(|d| Value::String(d.clone())).collect()),
        );
    }
    if params.search_type == "news" {
        body.insert("category".to_string(), Value::String("news".to_string()));
    }
    Ok(BuiltSearchRequest {
        url: resolve_base_url(config, params)?,
        init: SearchRequestInit {
            method: "POST".to_string(),
            headers: headers(vec![
                ("Content-Type", "application/json".to_string()),
                ("x-api-key", token_or(params)),
            ]),
            body: Some(body_json(&Value::Object(body))),
        },
    })
}

fn build_tavily_request(
    config: &SearchProviderConfig,
    params: &SearchRequestParams,
) -> Result<BuiltSearchRequest, String> {
    let (includes, excludes) = parse_domain_filter(params.domain_filter.as_deref());
    let mut body = Map::new();
    body.insert("query".to_string(), Value::String(params.query.clone()));
    body.insert("max_results".to_string(), json!(params.max_results));
    body.insert(
        "topic".to_string(),
        Value::String(if params.search_type == "news" { "news" } else { "general" }.to_string()),
    );
    if !includes.is_empty() {
        body.insert(
            "include_domains".to_string(),
            Value::Array(includes.iter().map(|d| Value::String(d.clone())).collect()),
        );
    }
    if !excludes.is_empty() {
        body.insert(
            "exclude_domains".to_string(),
            Value::Array(excludes.iter().map(|d| Value::String(d.clone())).collect()),
        );
    }
    if let Some(country) = &params.country {
        body.insert("country".to_string(), Value::String(country.clone()));
    }
    Ok(BuiltSearchRequest {
        url: resolve_base_url(config, params)?,
        init: SearchRequestInit {
            method: "POST".to_string(),
            headers: headers(vec![
                ("Content-Type", "application/json".to_string()),
                ("Authorization", format!("Bearer {}", token_or(params))),
            ]),
            body: Some(body_json(&Value::Object(body))),
        },
    })
}

fn build_google_pse_request(
    config: &SearchProviderConfig,
    params: &SearchRequestParams,
) -> Result<BuiltSearchRequest, String> {
    let api_key = params.token.clone().unwrap_or_default();
    let cx = get_provider_setting(params, "cx");
    if api_key.is_empty() || cx.is_none() {
        return Err("Google Programmable Search requires both apiKey and cx".to_string());
    }
    let cx = cx.unwrap();
    let mut qp: Vec<(String, String)> = vec![
        ("key".to_string(), api_key),
        ("cx".to_string(), cx),
        ("q".to_string(), params.query.clone()),
        ("num".to_string(), params.max_results.min(10).to_string()),
    ];
    if let Some(country) = &params.country {
        qp.push(("gl".to_string(), country.to_lowercase()));
    }
    if let Some(language) = &params.language {
        qp.push(("hl".to_string(), language.clone()));
    }
    if let Some(time_range) = &params.time_range {
        if time_range != "any" {
            let date_restrict = match time_range.as_str() {
                "day" => Some("d1"),
                "week" => Some("w1"),
                "month" => Some("m1"),
                "year" => Some("y1"),
                _ => None,
            };
            if let Some(dr) = date_restrict {
                qp.push(("dateRestrict".to_string(), dr.to_string()));
            }
        }
    }
    if let Some(offset) = params.offset {
        if offset > 0 {
            qp.push(("start".to_string(), (offset + 1).min(91).to_string()));
        }
    }
    Ok(BuiltSearchRequest {
        url: format!("{}?{}", resolve_base_url(config, params)?, qp_string(&qp)),
        init: SearchRequestInit {
            method: "GET".to_string(),
            headers: headers(vec![("Accept", "application/json".to_string())]),
            body: None,
        },
    })
}

fn build_linkup_request(
    config: &SearchProviderConfig,
    params: &SearchRequestParams,
) -> Result<BuiltSearchRequest, String> {
    let api_key = params.token.clone().unwrap_or_default();
    if api_key.is_empty() {
        return Err("Linkup Search requires an API key".to_string());
    }
    let (includes, excludes) = parse_domain_filter(params.domain_filter.as_deref());
    let requested_depth = get_provider_setting(params, "depth");
    let depth = match requested_depth.as_deref() {
        Some(d) if ["fast", "standard", "deep"].contains(&d) => d.to_string(),
        _ => "standard".to_string(),
    };
    let mut body = Map::new();
    body.insert("q".to_string(), Value::String(params.query.clone()));
    body.insert("depth".to_string(), Value::String(depth));
    body.insert("outputType".to_string(), Value::String("searchResults".to_string()));
    body.insert("maxResults".to_string(), json!(params.max_results));
    if !includes.is_empty() {
        body.insert(
            "includeDomains".to_string(),
            Value::Array(includes.iter().map(|d| Value::String(d.clone())).collect()),
        );
    }
    if !excludes.is_empty() {
        body.insert(
            "excludeDomains".to_string(),
            Value::Array(excludes.iter().map(|d| Value::String(d.clone())).collect()),
        );
    }
    if let Some(time_range) = &params.time_range {
        if time_range != "any" {
            let today = chrono::Utc::now().date_naive();
            let to_date = today.to_string();
            let from = match time_range.as_str() {
                "day" => today - chrono::Duration::days(1),
                "week" => today - chrono::Duration::days(7),
                "month" => {
                    let (y, m) = if today.month() == 1 {
                        (today.year() - 1, 12)
                    } else {
                        (today.year(), today.month() - 1)
                    };
                    let day = today.day().min(days_in_month(y, m));
                    chrono::NaiveDate::from_ymd_opt(y, m, day).unwrap_or(today)
                }
                "year" => {
                    chrono::NaiveDate::from_ymd_opt(today.year() - 1, today.month(), today.day())
                        .unwrap_or(today)
                }
                _ => today,
            };
            body.insert("fromDate".to_string(), Value::String(from.to_string()));
            body.insert("toDate".to_string(), Value::String(to_date));
        }
    }
    Ok(BuiltSearchRequest {
        url: resolve_base_url(config, params)?,
        init: SearchRequestInit {
            method: "POST".to_string(),
            headers: headers(vec![
                ("Content-Type", "application/json".to_string()),
                ("Authorization", format!("Bearer {api_key}")),
            ]),
            body: Some(body_json(&Value::Object(body))),
        },
    })
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
    }
}

use chrono::Datelike;

fn build_search_api_request(
    config: &SearchProviderConfig,
    params: &SearchRequestParams,
) -> Result<BuiltSearchRequest, String> {
    let api_key = params.token.clone().unwrap_or_default();
    if api_key.is_empty() {
        return Err("SearchAPI requires an API key".to_string());
    }
    let mut qp: Vec<(String, String)> = vec![
        (
            "engine".to_string(),
            if params.search_type == "news" { "google_news".to_string() } else { "google".to_string() },
        ),
        ("q".to_string(), params.query.clone()),
        ("api_key".to_string(), api_key),
    ];
    if let Some(country) = &params.country {
        qp.push(("gl".to_string(), country.to_lowercase()));
    }
    if let Some(language) = &params.language {
        qp.push(("hl".to_string(), language.clone()));
    }
    if let Some(page) = to_page_number(params.offset, params.max_results) {
        qp.push(("page".to_string(), page.to_string()));
    }
    Ok(BuiltSearchRequest {
        url: format!("{}?{}", resolve_base_url(config, params)?, qp_string(&qp)),
        init: SearchRequestInit {
            method: "GET".to_string(),
            headers: headers(vec![("Accept", "application/json".to_string())]),
            body: None,
        },
    })
}

fn build_youcom_request(
    config: &SearchProviderConfig,
    params: &SearchRequestParams,
) -> Result<BuiltSearchRequest, String> {
    let api_key = params.token.clone().unwrap_or_default();
    if api_key.is_empty() {
        return Err("You.com Search requires an API key".to_string());
    }
    let (includes, excludes) = parse_domain_filter(params.domain_filter.as_deref());
    let mut qp: Vec<(String, String)> = vec![
        ("query".to_string(), params.query.clone()),
        ("count".to_string(), params.max_results.min(100).to_string()),
    ];
    if let Some(time_range) = &params.time_range {
        if time_range != "any" {
            qp.push(("freshness".to_string(), time_range.clone()));
        }
    }
    if let Some(offset) = params.offset {
        if offset > 0 && params.max_results > 0 {
            qp.push(("offset".to_string(), (offset / params.max_results).min(9).to_string()));
        }
    }
    if let Some(country) = &params.country {
        qp.push(("country".to_string(), country.clone()));
    }
    if let Some(language) = &params.language {
        qp.push(("language".to_string(), language.clone()));
    }
    if !includes.is_empty() {
        qp.push(("include_domains".to_string(), includes.join(",")));
    }
    if !excludes.is_empty() {
        qp.push(("exclude_domains".to_string(), excludes.join(",")));
    }
    if let Some(co) = &params.content_options {
        if co.full_page.unwrap_or(false) {
            qp.push((
                "livecrawl".to_string(),
                if params.search_type == "news" { "news".to_string() } else { "web".to_string() },
            ));
            qp.push((
                "livecrawl_formats".to_string(),
                if co.format.as_deref() == Some("markdown") { "markdown".to_string() } else { "html".to_string() },
            ));
        }
    }
    Ok(BuiltSearchRequest {
        url: format!("{}?{}", resolve_base_url(config, params)?, qp_string(&qp)),
        init: SearchRequestInit {
            method: "GET".to_string(),
            headers: headers(vec![
                ("Accept", "application/json".to_string()),
                ("X-API-Key", api_key),
            ]),
            body: None,
        },
    })
}

fn build_searxng_request(
    config: &SearchProviderConfig,
    params: &SearchRequestParams,
) -> Result<BuiltSearchRequest, String> {
    let base_url = resolve_base_url(config, params)?;
    let url = if base_url.ends_with("/search") {
        base_url.clone()
    } else {
        format!("{base_url}/search")
    };
    let mut qp: Vec<(String, String)> = vec![
        ("q".to_string(), params.query.clone()),
        ("format".to_string(), "json".to_string()),
        (
            "categories".to_string(),
            if params.search_type == "news" { "news".to_string() } else { "general".to_string() },
        ),
    ];
    if let Some(language) = &params.language {
        qp.push(("language".to_string(), language.clone()));
    }
    if let Some(time_range) = &params.time_range {
        if time_range != "any" {
            qp.push(("time_range".to_string(), time_range.clone()));
        }
    }
    if let Some(page) = to_page_number(params.offset, params.max_results) {
        qp.push(("pageno".to_string(), page.to_string()));
    }
    Ok(BuiltSearchRequest {
        url: format!("{url}?{}", qp_string(&qp)),
        init: SearchRequestInit {
            method: "GET".to_string(),
            headers: headers(vec![("Accept", "application/json".to_string())]),
            body: None,
        },
    })
}

fn build_xquik_request(
    config: &SearchProviderConfig,
    params: &SearchRequestParams,
) -> Result<BuiltSearchRequest, String> {
    let api_key = params.token.clone().unwrap_or_default();
    if api_key.is_empty() {
        return Err("Xquik requires an API key".to_string());
    }
    let query_type = get_provider_setting(params, "queryType");
    if let Some(qt) = &query_type {
        if !["Latest", "Top"].contains(&qt.as_str()) {
            return Err("Xquik queryType must be Latest or Top".to_string());
        }
    }
    let mut qp: Vec<(String, String)> = vec![
        ("q".to_string(), params.query.clone()),
        ("limit".to_string(), params.max_results.to_string()),
    ];
    if let Some(cursor) = get_provider_setting(params, "cursor") {
        qp.push(("cursor".to_string(), cursor));
    }
    if let Some(qt) = query_type {
        qp.push(("queryType".to_string(), qt));
    }
    if let Some(language) = &params.language {
        qp.push(("language".to_string(), language.clone()));
    }
    Ok(BuiltSearchRequest {
        url: format!("{}?{}", resolve_base_url(config, params)?, qp_string(&qp)),
        init: SearchRequestInit {
            method: "GET".to_string(),
            headers: headers(vec![
                ("Accept", "application/json".to_string()),
                ("x-api-key", api_key),
            ]),
            body: None,
        },
    })
}

fn build_tinyfish_request(
    config: &SearchProviderConfig,
    params: &SearchRequestParams,
) -> Result<BuiltSearchRequest, String> {
    if !params.search_type.is_empty()
        && !["web", "news", "research_paper"].contains(&params.search_type.as_str())
    {
        return Err("Unsupported TinyFish search type".to_string());
    }
    let mut qp: Vec<(String, String)> = vec![("query".to_string(), params.query.clone())];
    if !params.search_type.is_empty() && params.search_type != "web" {
        qp.push(("domain_type".to_string(), params.search_type.clone()));
    }
    if let Some(country) = &params.country {
        qp.push(("location".to_string(), country.clone()));
    }
    if let Some(language) = &params.language {
        qp.push(("language".to_string(), language.clone()));
    }
    let (includes, excludes) = parse_domain_filter(params.domain_filter.as_deref());
    if !includes.is_empty() {
        qp.push(("include_domains".to_string(), includes.join(",")));
    }
    if !excludes.is_empty() {
        qp.push(("exclude_domains".to_string(), excludes.join(",")));
    }
    if let Some(offset) = params.offset {
        if offset > 0 {
            if offset >= 110 {
                return Err("TinyFish search offset exceeds available pages".to_string());
            }
            if offset % 10 + params.max_results > 10 {
                return Err(
                    "TinyFish search offset and max_results must fit within one page".to_string(),
                );
            }
            qp.push(("page".to_string(), (offset / 10).to_string()));
        }
    }
    Ok(BuiltSearchRequest {
        // Keep API-key endpoint fixed; client baseUrl overrides must not receive the key.
        url: format!("{}?{}", config.base_url, qp_string(&qp)),
        init: SearchRequestInit {
            method: "GET".to_string(),
            headers: headers(vec![
                ("Accept", "application/json".to_string()),
                ("X-API-Key", token_or(params)),
            ]),
            body: None,
        },
    })
}

// ── Ollama Cloud web_search ──────────────────────────────────────────────

fn build_ollama_search_request(
    config: &SearchProviderConfig,
    params: &SearchRequestParams,
) -> Result<BuiltSearchRequest, String> {
    let mut body = Map::new();
    body.insert("query".to_string(), Value::String(params.query.clone()));
    body.insert("max_results".to_string(), json!(params.max_results));
    if let Some(country) = &params.country {
        body.insert("country".to_string(), Value::String(country.clone()));
    }
    if let Some(language) = &params.language {
        body.insert("language".to_string(), Value::String(language.clone()));
    }
    let mut hdrs = vec![("Content-Type", "application/json".to_string())];
    if let Some(token) = &params.token {
        hdrs.push(("Authorization", format!("Bearer {token}")));
    }
    Ok(BuiltSearchRequest {
        url: resolve_base_url(config, params)?,
        init: SearchRequestInit {
            method: "POST".to_string(),
            headers: headers(hdrs),
            body: Some(body_json(&Value::Object(body))),
        },
    })
}

// ── GLM Coding plan MCP web_search_prime ──────────────────────────────────

fn build_glm_search_request(
    config: &SearchProviderConfig,
    params: &SearchRequestParams,
) -> Result<BuiltSearchRequest, String> {
    let id = format!(
        "9r-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );
    let mut arguments = Map::new();
    arguments.insert("search_query".to_string(), Value::String(params.query.clone()));
    arguments.insert("count".to_string(), json!(params.max_results));
    let mut inner_params = Map::new();
    inner_params.insert("name".to_string(), Value::String("web_search_prime".to_string()));
    inner_params.insert("arguments".to_string(), Value::Object(arguments));
    let mut body = Map::new();
    body.insert("jsonrpc".to_string(), Value::String("2.0".to_string()));
    body.insert("id".to_string(), Value::String(id));
    body.insert("method".to_string(), Value::String("tools/call".to_string()));
    body.insert("params".to_string(), Value::Object(inner_params));
    let mut hdrs = vec![("Content-Type", "application/json".to_string())];
    if let Some(token) = &params.token {
        hdrs.push(("Authorization", format!("Bearer {token}")));
    }
    Ok(BuiltSearchRequest {
        url: resolve_base_url(config, params)?,
        init: SearchRequestInit {
            method: "POST".to_string(),
            headers: headers(hdrs),
            body: Some(body_json(&Value::Object(body))),
        },
    })
}

// ── Dispatcher ──────────────────────────────────────────────────────────

/// Dispatch ke builder yang tepat berdasarkan `provider.id` asal:
/// `buildSearchRequest(provider, params)`. Fallback generic POST + bearer
/// untuk provider tak dikenal. Error builder JS menjadi `Err(String)`
/// (dispatcher index.js memetakannya ke status 400).
pub fn build_search_request(
    provider: &SearchProviderConfig,
    params: &SearchRequestParams,
) -> Result<BuiltSearchRequest, String> {
    match provider.id.as_str() {
        "serper" => build_serper_request(provider, params),
        "brave-search" => build_brave_request(provider, params),
        "desearch" => build_desearch_request(provider, params),
        "perplexity" => build_perplexity_request(provider, params),
        "exa" => build_exa_request(provider, params),
        "tavily" => build_tavily_request(provider, params),
        "google-pse" => build_google_pse_request(provider, params),
        "linkup" => build_linkup_request(provider, params),
        "searchapi" => build_search_api_request(provider, params),
        "youcom" => build_youcom_request(provider, params),
        "searxng" => build_searxng_request(provider, params),
        "xquik" => build_xquik_request(provider, params),
        "tinyfish" => build_tinyfish_request(provider, params),
        "ollama-search" => build_ollama_search_request(provider, params),
        "glm" => build_glm_search_request(provider, params),
        _ => {
            let mut body = Map::new();
            body.insert("query".to_string(), Value::String(params.query.clone()));
            body.insert("max_results".to_string(), json!(params.max_results));
            body.insert("search_type".to_string(), Value::String(params.search_type.clone()));
            let mut hdrs = vec![("Content-Type", "application/json".to_string())];
            if let Some(token) = &params.token {
                hdrs.push(("Authorization", format!("Bearer {token}")));
            }
            Ok(BuiltSearchRequest {
                url: resolve_base_url(provider, params)?,
                init: SearchRequestInit {
                    method: provider.method.clone().unwrap_or_else(|| "POST".to_string()),
                    headers: headers(hdrs),
                    body: Some(body_json(&Value::Object(body))),
                },
            })
        }
    }
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/search/callers.js"
}

#[cfg(test)]
mod checks {
    use super::*;

    // Self-check port 1:1: helper domain/setting/page, builder serper/brave/
    // google-pse/linkup/xquik/tinyfish, SSRF override klien fail-closed.
    // Jalankan: cargo test --bin 9road open_sse_handlers_search_callers
    fn cfg(id: &str, base: &str) -> SearchProviderConfig {
        SearchProviderConfig {
            id: id.to_string(),
            base_url: base.to_string(),
            method: None,
        }
    }

    fn params(query: &str) -> SearchRequestParams {
        SearchRequestParams {
            query: query.to_string(),
            search_type: "web".to_string(),
            max_results: 5,
            ..Default::default()
        }
    }

    #[test]
    fn helpers_checks() {
        let (inc, exc) = parse_domain_filter(Some(&[
            "a.com".to_string(),
            "-b.com".to_string(),
            "c.com".to_string(),
        ]));
        assert_eq!(inc, vec!["a.com".to_string(), "c.com".to_string()]);
        assert_eq!(exc, vec!["b.com".to_string()]);
        assert_eq!(parse_domain_filter(None), (vec![], vec![]));

        let mut p = params("q");
        p.provider_options = Some(
            serde_json::from_value(json!({ "cx": "  cx1  ", "baseUrl": "https://example.com" })).unwrap(),
        );
        assert_eq!(get_provider_setting(&p, "cx"), Some("cx1".to_string()));
        assert_eq!(to_page_number(Some(10), 5), Some(3));
        assert_eq!(to_page_number(Some(0), 5), None);
        assert_eq!(to_page_number(None, 5), None);
    }

    #[test]
    fn builders_checks() {
        // serper news + country lowercase
        let mut p = params("hello world");
        p.search_type = "news".to_string();
        p.token = Some("tok".to_string());
        p.country = Some("US".to_string());
        let built = build_search_request(&cfg("serper", "https://google.serper.dev/"), &p).unwrap();
        assert_eq!(built.url, "https://google.serper.dev/news");
        assert!(built.init.body.unwrap().contains("\"gl\":\"us\""));

        // brave GET qp
        let mut p = params("q x");
        p.token = Some("tok".to_string());
        let built = build_search_request(&cfg("brave-search", "https://api.search.brave.com/res/v1"), &p).unwrap();
        assert!(built.url.starts_with("https://api.search.brave.com/res/v1/web/search?q=q+x&count=5"));

        // google-pse butuh cx
        let mut p = params("q");
        p.token = Some("k".to_string());
        let err = build_search_request(&cfg("google-pse", "https://www.googleapis.com/customsearch/v1"), &p).unwrap_err();
        assert_eq!(err, "Google Programmable Search requires both apiKey and cx");

        // linkup depth invalid -> standard; fromDate/toDate terisi
        let mut p = params("q");
        p.token = Some("k".to_string());
        p.time_range = Some("week".to_string());
        let built = build_search_request(&cfg("linkup", "https://api.linkup.so/v1/search"), &p).unwrap();
        let body: Value = serde_json::from_str(&built.init.body.unwrap()).unwrap();
        assert_eq!(body["depth"], "standard");
        assert!(body["fromDate"].as_str().unwrap() < body["toDate"].as_str().unwrap());

        // xquik queryType invalid
        let mut p = params("q");
        p.token = Some("k".to_string());
        p.provider_options = Some(serde_json::from_value(json!({"queryType": "Bad"})).unwrap());
        let err = build_search_request(&cfg("xquik", "https://xquik.com/api/v1/x/tweets/search"), &p).unwrap_err();
        assert_eq!(err, "Xquik queryType must be Latest or Top");

        // tinyfish offset berlebih
        let mut p = params("q");
        p.token = Some("k".to_string());
        p.offset = Some(115);
        let err = build_search_request(&cfg("tinyfish", "https://api.search.tinyfish.ai"), &p).unwrap_err();
        assert_eq!(err, "TinyFish search offset exceeds available pages");

        // unknown provider -> generic POST
        let mut p = params("q");
        p.token = Some("t".to_string());
        let built = build_search_request(&cfg("unknown-x", "https://example.com/s"), &p).unwrap();
        assert_eq!(built.init.method, "POST");
        assert!(built.init.body.unwrap().contains("\"search_type\":\"web\""));
    }

    #[test]
    fn ssrf_override_checks() {
        // Override klien ke host internal ditolak fail-closed.
        let mut p = params("q");
        p.provider_options = Some(
            serde_json::from_value(json!({"baseUrl": "http://127.0.0.1:8888"})).unwrap(),
        );
        let err = resolve_base_url(&cfg("searxng", "http://localhost:8888/search"), &p).unwrap_err();
        assert_eq!(err, "Blocked URL: internal host");

        // Override publik diterima, trailing slash dibuang.
        let mut p = params("q");
        p.provider_options = Some(
            serde_json::from_value(json!({"baseUrl": "https://example.com/"})).unwrap(),
        );
        let ok = resolve_base_url(&cfg("searxng", "http://localhost:8888/search"), &p).unwrap();
        assert_eq!(ok, "https://example.com");

        // baseUrl klien non-http(s) ditolak.
        let mut p = params("q");
        p.provider_options = Some(
            serde_json::from_value(json!({"baseUrl": "ftp://example.com"})).unwrap(),
        );
        assert!(resolve_base_url(&cfg("searxng", "http://localhost:8888/search"), &p).is_err());
    }
}
