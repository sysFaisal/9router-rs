//! Port dari 9router `src/lib/tunnel/tailscale/config.js` (1:1).

/// Tailscale Funnel: cert provisioning + *.ts.net DNS propagation slower → longer timeouts
pub const HEALTH_CHECK_INTERVAL_MS: u64 = 2_000;
pub const HEALTH_CHECK_TIMEOUT_MS: u64 = 180_000;
/// Enable flow waits short; watchdog re-verifies afterwards
pub const HEALTH_CHECK_ENABLE_TIMEOUT_MS: u64 = 20_000;
pub const HEALTH_CHECK_FETCH_TIMEOUT_MS: u64 = 8_000;
pub const HEALTH_CHECK_DNS_TIMEOUT_MS: u64 = 3_000;
