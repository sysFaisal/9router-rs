//! port dari 9router `open-sse/utils/upstreamHeaders.js` — 1:1.

#![allow(dead_code)]

use std::collections::HashMap;

/// `FORWARDED` asal (Set): nama header yang diteruskan ke client.
const FORWARDED: &[&str] = &["retry-after", "x-should-retry"];
/// `FORWARDED_PREFIX` asal.
const FORWARDED_PREFIX: &str = "anthropic-ratelimit-";

/// `upstreamResponseHeaders(headers)` asal.
///
/// Di Rust `headers` berupa daftar `(name, value)` berurutan (padanan
/// `Headers.forEach`); bentuk di luar itu (null/tanpa forEach) di JS
/// menghasilkan object kosong — diwakili `None`/daftar kosong di sini dan
/// hasilnya selalu `HashMap` dengan key lowercase persis asal.
pub fn upstream_response_headers(
    headers: Option<&[(String, String)]>,
) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Some(headers) = headers else {
        return out;
    };
    for (value, name) in headers.iter().map(|(n, v)| (v, n)) {
        let key = name.to_lowercase();
        if FORWARDED.contains(&key.as_str()) || key.starts_with(FORWARDED_PREFIX) {
            out.insert(key, value.clone());
        }
    }
    out
}

pub fn module_name() -> &'static str {
    "open-sse/utils/upstreamHeaders.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwards_retry_and_ratelimit_headers_lowercased() {
        let headers = vec![
            ("Retry-After".to_string(), "12".to_string()),
            ("Anthropic-RateLimit-Unified-Status".to_string(), "rejected".to_string()),
            ("Content-Type".to_string(), "application/json".to_string()),
        ];
        let out = upstream_response_headers(Some(&headers));
        assert_eq!(out.get("retry-after").map(String::as_str), Some("12"));
        assert_eq!(
            out.get("anthropic-ratelimit-unified-status").map(String::as_str),
            Some("rejected")
        );
        assert!(!out.contains_key("content-type"));
        assert!(upstream_response_headers(None).is_empty());
    }
}
