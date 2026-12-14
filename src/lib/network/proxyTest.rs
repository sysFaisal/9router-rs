//! Port 1:1 dari 9router `src/lib/network/proxyTest.js` (91 baris).
//!
//! Mapping nama: `testProxyUrl -> test_proxy_url`, `getErrorMessage ->
//! get_error_message`, `normalizeString -> normalize_string`.
//! JS memakai `undici` ProxyAgent + fetch HEAD; di Rust `reqwest`
//! (crate sudah di Cargo.toml, fitur `socks`). ponytail: reqwest
//! membungkus error proxy sebagai `reqwest::Error` tanpa `cause.code`
//! terstruktur seperti undici — `get_error_message` di sini membaca
//! `error.to_string()` (pesan dasar sama); rantai cause undici
//! (`ECONNREFUSED` dsb.) hanya tersedia bila reqwest mengeksposnya lewat
//! source chain, yang dibaca fungsi ini mengikuti `err.cause` JS sedapat
//! mungkin. Timeout: reqwest `Client::builder().timeout(...)` (AbortController
//! asal). Status/shape return persis asal.

use std::time::{Duration, Instant};

const DEFAULT_TEST_URL: &str = "https://google.com/";
const DEFAULT_TIMEOUT_MS: u64 = 8000;

fn normalize_string(value: Option<&str>) -> String {
    match value {
        None => String::new(),
        Some(s) => s.trim().to_string(),
    }
}

fn get_error_message(message: &str, code: Option<&str>, cause_message: Option<&str>) -> String {
    if message.is_empty() {
        return "Unknown error".to_string();
    }
    let base = message;
    if let Some(cm) = cause_message {
        if cm != base {
            return match code {
                Some(c) => format!("{base}: {cm} ({c})"),
                None => format!("{base}: {cm}"),
            };
        }
    }
    if let Some(c) = code {
        if !base.contains(c) {
            return format!("{base} ({c})");
        }
    }
    base.to_string()
}

pub struct ProxyTestResult {
    pub ok: bool,
    pub status: u16,
    pub status_text: String,
    pub url: String,
    pub elapsed_ms: u64,
    pub error: Option<String>,
}

/// `testProxyUrl({ proxyUrl, testUrl, timeoutMs } = {})`.
pub async fn test_proxy_url(
    proxy_url: Option<&str>,
    test_url: Option<&str>,
    timeout_ms: Option<f64>,
) -> ProxyTestResult {
    let normalized_proxy_url = normalize_string(proxy_url);
    if normalized_proxy_url.is_empty() {
        return ProxyTestResult {
            ok: false,
            status: 400,
            status_text: String::new(),
            url: String::new(),
            elapsed_ms: 0,
            error: Some("proxyUrl is required".to_string()),
        };
    }

    let normalized_test_url = {
        let t = normalize_string(test_url);
        if t.is_empty() { DEFAULT_TEST_URL.to_string() } else { t }
    };
    let normalized_timeout_ms = match timeout_ms {
        Some(v) if v.is_finite() && v > 0.0 => v.min(30000.0) as u64,
        _ => DEFAULT_TIMEOUT_MS,
    };

    let proxy = match reqwest::Proxy::all(&normalized_proxy_url) {
        Ok(p) => p,
        Err(err) => {
            return ProxyTestResult {
                ok: false,
                status: 400,
                status_text: String::new(),
                url: normalized_test_url,
                elapsed_ms: 0,
                error: Some(format!("Invalid proxy URL: {err}")),
            };
        }
    };

    let client = match reqwest::Client::builder()
        .proxy(proxy)
        .timeout(Duration::from_millis(normalized_timeout_ms))
        .build()
    {
        Ok(c) => c,
        Err(err) => {
            return ProxyTestResult {
                ok: false,
                status: 400,
                status_text: String::new(),
                url: normalized_test_url,
                elapsed_ms: 0,
                error: Some(format!("Invalid proxy URL: {err}")),
            };
        }
    };

    let started_at = Instant::now();
    match client
        .head(&normalized_test_url)
        .header("User-Agent", "9Router")
        .send()
        .await
    {
        Ok(res) => {
            let status = res.status();
            ProxyTestResult {
                ok: status.is_success(),
                status: status.as_u16(),
                status_text: status.canonical_reason().unwrap_or("").to_string(),
                url: normalized_test_url,
                elapsed_ms: started_at.elapsed().as_millis() as u64,
                error: None,
            }
        }
        Err(err) => {
            let message = if err.is_timeout() {
                "Proxy test timed out".to_string()
            } else {
                // `err.cause?.code`/`err.cause?.message` JS — reqwest tidak
                // mengekspos code terstruktur; baca source chain bila ada.
                let mut code: Option<String> = None;
                let mut cause_message: Option<String> = None;
                let mut src: Option<&(dyn std::error::Error + 'static)> = std::error::Error::source(&err);
                let mut hops = 0;
                while let Some(s) = src {
                    if hops == 0 {
                        cause_message = Some(s.to_string());
                    }
                    hops += 1;
                    if hops > 8 {
                        break;
                    }
                    src = s.source();
                }
                get_error_message(&err.to_string(), code.as_deref(), cause_message.as_deref())
            };
            ProxyTestResult {
                ok: false,
                status: 500,
                status_text: String::new(),
                url: normalized_test_url,
                elapsed_ms: started_at.elapsed().as_millis() as u64,
                error: Some(message),
            }
        }
    }
}

pub fn module_name() -> &'static str {
    "src/lib/network/proxyTest.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn missing_proxy_url_is_400() {
        let r = test_proxy_url(None, None, None).await;
        assert!(!r.ok);
        assert_eq!(r.status, 400);
        assert_eq!(r.error.as_deref(), Some("proxyUrl is required"));
        let r2 = test_proxy_url(Some("   "), None, None).await;
        assert_eq!(r2.status, 400);
    }

    #[test]
    fn error_message_composition() {
        assert_eq!(get_error_message("", None, None), "Unknown error");
        assert_eq!(get_error_message("boom", Some("ECONNREFUSED"), Some("refused")), "boom: refused (ECONNREFUSED)");
        assert_eq!(get_error_message("boom", Some("ECONNREFUSED"), None), "boom (ECONNREFUSED)");
        assert_eq!(get_error_message("boom", None, None), "boom");
    }
}
