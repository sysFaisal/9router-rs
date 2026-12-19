//! Port dari 9router `open-sse/config/runtimeConfig.js` (subset yang
//! terpakai: `MEMORY_CONFIG`, `HTTP_STATUS`, `STREAM_FIRST_CHUNK_TIMEOUT_MS`,
//! `RESPONSES_JSON_IDLE_TIMEOUT_MS`). Terdaftar sekali di crate root
//! `src/main.rs` sebagai `open_sse_config_runtime_config`; konsumen import
//! dari sana. Ponytail: field lain terport saat konsumennya masuk.
//! [`MAX_BUFFER_BODY_BYTES`] adalah tambahan hardening 9router-rs (tidak ada di
//! runtimeConfig.js asal) — batas buffer body request/response.

#![allow(dead_code)]

/// `MEMORY_CONFIG` (runtimeConfig.js asal) — hanya field yang dipakai
/// executor opencode.
pub struct MemoryConfig {
    pub session_ttl_ms: u64,
    pub session_cleanup_interval_ms: u64,
}

pub const MEMORY_CONFIG: MemoryConfig = MemoryConfig {
    session_ttl_ms: 2 * 60 * 60 * 1000,
    session_cleanup_interval_ms: 30 * 60 * 1000,
};

/// `HTTP_STATUS` (runtimeConfig.js asal) — hanya nilai yang dipakai
/// `executors/antigravity.rs` (`RATE_LIMITED`, `BAD_REQUEST`,
/// `SERVER_ERROR`, `BAD_GATEWAY`, `SERVICE_UNAVAILABLE`,
/// `GATEWAY_TIMEOUT`), persis asal.
pub mod http_status {
    pub const RATE_LIMITED: u16 = 429;
    pub const BAD_REQUEST: u16 = 400;
    pub const SERVER_ERROR: u16 = 500;
    pub const BAD_GATEWAY: u16 = 502;
    pub const SERVICE_UNAVAILABLE: u16 = 503;
    pub const GATEWAY_TIMEOUT: u16 = 504;
}

/// `envMs(name, def)` (runtimeConfig.js asal): parse positif; selain itu default.
pub fn env_ms(name: &str, def: u64) -> u64 {
    match std::env::var(name) {
        Ok(raw) if !raw.is_empty() => raw
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|n| *n > 0)
            .map(|n| n as u64)
            .unwrap_or(def),
        _ => def,
    }
}

/// `STREAM_FIRST_CHUNK_TIMEOUT_MS` (runtimeConfig.js asal, env-or-default 200s).
pub fn stream_first_chunk_timeout_ms() -> u64 {
    env_ms("STREAM_FIRST_CHUNK_TIMEOUT_MS", 200 * 1000)
}

/// Default `SEARXNG_URL` (`runtimeConfig.js` asal / registry searxng).
pub const SEARXNG_DEFAULT_URL: &str = "http://localhost:8888/search";

/// `envUrl(name, def)` asal (`runtimeConfig.js:42-45`): nilai trimmed
/// non-kosong apa pun menang — tanpa syarat scheme; selain itu default.
fn searxng_url_from(raw: Option<&str>) -> String {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => s.to_string(),
        None => SEARXNG_DEFAULT_URL.to_string(),
    }
}

/// `SEARXNG_URL` env-or-default (`envUrl` asal). Siap dipakai di
/// titik build katalog/pencarian — registry `searxng.rs` sendiri tetap
/// const statis (`Value::Str(&'static str)`), jadi override env diterapkan
/// di `build_providers_catalog`, bukan di file registry.
pub fn searxng_url() -> String {
    searxng_url_from(std::env::var("SEARXNG_URL").ok().as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searxng_url_honors_scheme_less_value() {
        assert_eq!(
            searxng_url_from(Some("searxng.internal:8888/search")),
            "searxng.internal:8888/search"
        );
        assert_eq!(
            searxng_url_from(Some("  http://localhost:9999/search  ")),
            "http://localhost:9999/search"
        );
        assert_eq!(searxng_url_from(Some("   ")), SEARXNG_DEFAULT_URL);
        assert_eq!(searxng_url_from(None), SEARXNG_DEFAULT_URL);
    }
}

/// Batas buffer body (`axum::body::to_bytes`) untuk request klien dan
/// response upstream. Deviasi hardening dari asal (Node.js read buffer
/// unbounded): 256MB — cukup besar agar traffic normal tidak berubah,
/// tapi menutup OOM dari satu body raksasa. Bukan konstanta asal.
pub const MAX_BUFFER_BODY_BYTES: usize = 256 * 1024 * 1024;

/// `RESPONSES_JSON_IDLE_TIMEOUT_MS` (runtimeConfig.js asal, env-or-default 120s).
pub fn responses_json_idle_timeout_ms() -> u64 {
    env_ms("RESPONSES_JSON_IDLE_TIMEOUT_MS", 120 * 1000)
}

pub fn module_name() -> &'static str {
    "open-sse/config/runtimeConfig.js"
}
