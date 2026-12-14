//! Port parsial dari 9router `open-sse/config/runtimeConfig.js` — hanya
//! field `MEMORY_CONFIG` yang dipakai `executors/opencode.rs` asal
//! (`sessionTtlMs`, `sessionCleanupIntervalMs`).
//!
//! ponytail: port seluruh runtimeConfig saat konsumen lain masuk; sampai
//! saat itu konstanta lokal ini dipakai lewat deklarasi `#[path]` lokal di
//! `executors/opencode.rs` (SATU tempat). Koordinator hoist ke
//! deklarasi crate root di `src/main.rs` bila pemakai lain muncul.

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
fn env_ms(name: &str, def: u64) -> u64 {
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

pub fn module_name() -> &'static str {
    "open-sse/config/runtimeConfig.js"
}
