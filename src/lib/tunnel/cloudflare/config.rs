//! Port dari 9router `src/lib/tunnel/cloudflare/config.js` (1:1).

/// Cloudflare quick tunnel: DNS propagates fast, short timeouts OK
pub const HEALTH_CHECK_INTERVAL_MS: u64 = 2_000;
pub const HEALTH_CHECK_TIMEOUT_MS: u64 = 60_000;
pub const HEALTH_CHECK_FETCH_TIMEOUT_MS: u64 = 5_000;
pub const HEALTH_CHECK_DNS_TIMEOUT_MS: u64 = 2_000;

pub fn worker_url() -> String {
    match std::env::var("TUNNEL_WORKER_URL") {
        Ok(v) if !v.is_empty() => v,
        _ => "https://abc-tunnel.us".to_string(),
    }
}
