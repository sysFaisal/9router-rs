//! Port dari 9router `open-sse/handlers/videoProviders/openrouter.js` — 1:1.
//! OpenRouter video jobs. Same async shape as xAI (POST → { id, status },
//! GET → status/unsigned_urls), two differences only: creation POSTs to
//! the collection root (no `/generations` suffix) and the account headers
//! come from the registry entry. Response bodies passed through verbatim.

#![allow(dead_code)]

use crate::registry::Value as RegistryValue;

/// `SUPPORTED_ACTIONS` asal — ponytail: generations only — OpenRouter has
/// no edits/extensions endpoint today.
pub const SUPPORTED_ACTIONS: &[&str] = &["generations"];

/// `headers(config, token)` asal — `config.headers` dari registry
/// (`videoConfig.headers`) disisipkan apa adanya.
fn headers(config: &RegistryValue, token: Option<&str>) -> Vec<(String, String)> {
    let mut out = vec![("Accept".to_string(), "application/json".to_string())];
    if let Some(cfg_headers) = config.get("headers").and_then(|v| v.as_obj()) {
        for (k, v) in cfg_headers {
            if let Some(s) = v.as_str() {
                out.push((k.to_string(), s.to_string()));
            }
        }
    }
    if let Some(t) = token.filter(|s| !s.is_empty()) {
        out.push(("Authorization".to_string(), format!("Bearer {t}")));
    }
    out
}

/// Rencana request adapter (`{ method, url, headers, body? } | { error }`).
#[derive(Debug, Clone)]
pub enum VideoPlan {
    Request {
        method: String,
        url: String,
        headers: Vec<(String, String)>,
        body: Option<Vec<u8>>,
    },
    Error(String),
}

/// `buildRequest({ config, action, requestId, rawBody, contentType, token })` asal.
pub fn build_request(
    config: &RegistryValue,
    action: Option<&str>,
    request_id: Option<&str>,
    raw_body: Option<Vec<u8>>,
    content_type: Option<&str>,
    token: Option<&str>,
) -> VideoPlan {
    let base = config
        .get("baseUrl")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .trim_end_matches('/')
        .to_string();

    if let Some(id) = request_id.filter(|s| !s.is_empty()) {
        return VideoPlan::Request {
            method: "GET".to_string(),
            url: format!("{base}/{}", url_encode_component(id)),
            headers: headers(config, token),
            body: None,
        };
    }
    let action = action.unwrap_or("");
    if !SUPPORTED_ACTIONS.contains(&action) {
        return VideoPlan::Error(format!(
            "OpenRouter video supports 'generations' only (got '{action}')"
        ));
    }
    if let Some(ct) = content_type {
        if !ct.contains("application/json") {
            return VideoPlan::Error("OpenRouter video requires an application/json body".to_string());
        }
    }
    let mut hdrs = headers(config, token);
    hdrs.push(("Content-Type".to_string(), "application/json".to_string()));
    VideoPlan::Request {
        method: "POST".to_string(),
        url: base,
        headers: hdrs,
        body: raw_body,
    }
}

/// `encodeURIComponent` asal.
fn url_encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for byte in s.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/videoProviders/openrouter.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> &'static RegistryValue {
        crate::registry::by_id("openrouter")
            .and_then(|p| p.get("videoConfig"))
            .unwrap()
    }

    #[test]
    fn generations_post_to_collection_root() {
        match build_request(cfg(), Some("generations"), None, Some(b"{}".to_vec()), Some("application/json"), Some("tok")) {
            VideoPlan::Request { method, url, headers, .. } => {
                assert_eq!(method, "POST");
                assert_eq!(url, "https://openrouter.ai/api/v1/videos");
                assert!(headers.iter().any(|(k, v)| k == "Authorization" && v == "Bearer tok"));
            }
            VideoPlan::Error(e) => panic!("unexpected error: {e}"),
        }
    }

    #[test]
    fn poll_get_by_id() {
        match build_request(cfg(), None, Some("job/1"), None, None, None) {
            VideoPlan::Request { method, url, .. } => {
                assert_eq!(method, "GET");
                assert_eq!(url, "https://openrouter.ai/api/v1/videos/job%2F1");
            }
            VideoPlan::Error(e) => panic!("unexpected error: {e}"),
        }
    }

    #[test]
    fn edits_rejected() {
        match build_request(cfg(), Some("edits"), None, None, Some("application/json"), None) {
            VideoPlan::Error(e) => assert!(e.contains("generations' only")),
            _ => panic!("expected error"),
        }
    }

    #[test]
    fn non_json_content_type_rejected() {
        match build_request(cfg(), Some("generations"), None, None, Some("multipart/form-data"), None) {
            VideoPlan::Error(e) => assert_eq!(e, "OpenRouter video requires an application/json body"),
            _ => panic!("expected error"),
        }
    }
}
