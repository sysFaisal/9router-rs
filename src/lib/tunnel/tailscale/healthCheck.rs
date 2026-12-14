//! Port dari 9router `src/lib/tunnel/tailscale/healthCheck.js` (1:1).

use std::time::Duration;

use url::Url;

use crate::stub_lib_tunnel_shared_dnsResolver::resolve_dns;
use crate::stub_lib_tunnel_tailscale_config::{
    HEALTH_CHECK_DNS_TIMEOUT_MS, HEALTH_CHECK_FETCH_TIMEOUT_MS, HEALTH_CHECK_INTERVAL_MS,
    HEALTH_CHECK_TIMEOUT_MS,
};

/// `probeUrlAlive(url)`: hostname parse → DNS resolve → GET {url}/api/health.
pub async fn probe_url_alive(url: &str) -> bool {
    if url.is_empty() {
        return false;
    }
    let hostname = match Url::parse(url) {
        Ok(u) => match u.host_str() {
            Some(h) => h.to_string(),
            None => return false,
        },
        Err(_) => return false,
    };
    if !resolve_dns(&hostname, HEALTH_CHECK_DNS_TIMEOUT_MS).await {
        return false;
    }
    let health_url = format!("{}/api/health", url.trim_end_matches('/'));
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_millis(HEALTH_CHECK_FETCH_TIMEOUT_MS))
        .build()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    match client.get(&health_url).send().await {
        Ok(res) => res.status().is_success(),
        Err(_) => false,
    }
}

/// `waitForHealth(url, cancelToken, { timeoutMs })`.
pub async fn wait_for_health(
    url: &str,
    cancelled: &std::sync::atomic::AtomicBool,
    timeout_ms: u64,
) -> Result<bool, String> {
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_millis(timeout_ms) {
        if cancelled.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("cancelled".to_string());
        }
        if probe_url_alive(url).await {
            return Ok(true);
        }
        tokio::time::sleep(Duration::from_millis(HEALTH_CHECK_INTERVAL_MS)).await;
    }
    Err(format!("Health check timeout after {}ms", timeout_ms))
}

/// Default timeout = HEALTH_CHECK_TIMEOUT_MS (180000) seperti asal.
pub async fn wait_for_health_default(
    url: &str,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<bool, String> {
    wait_for_health(url, cancelled, HEALTH_CHECK_TIMEOUT_MS).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn probe_empty_url_is_false() {
        assert!(!probe_url_alive("").await);
        assert!(!probe_url_alive("not-a-url").await);
    }

    #[tokio::test]
    async fn wait_for_health_cancelled_throws() {
        let cancelled = std::sync::atomic::AtomicBool::new(true);
        let err = wait_for_health("http://127.0.0.1:9", &cancelled, 5000)
            .await
            .unwrap_err();
        assert_eq!(err, "cancelled");
    }
}
