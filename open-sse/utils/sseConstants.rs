//! Port dari 9router `open-sse/utils/sseConstants.js` (23 baris).
//!
//! Konstanta persis asal; urutan key header dipertahankan sebagai slice
//! berurutan (`&[(&str, &str)]`).

/// `SSE_DONE` asal: frame penutup stream.
pub const SSE_DONE: &str = "data: [DONE]\n\n";

/// `SSE_HEADERS` asal.
pub const SSE_HEADERS: &[(&str, &str)] = &[
    ("Content-Type", "text/event-stream"),
    ("Cache-Control", "no-cache"),
    ("Connection", "keep-alive"),
];

/// `SSE_HEADERS_NO_BUFFER` asal (variant anti-proxy-buffering, misalnya
/// executor web-cookie di belakang nginx).
pub const SSE_HEADERS_NO_BUFFER: &[(&str, &str)] = &[
    ("Content-Type", "text/event-stream"),
    ("Cache-Control", "no-cache"),
    ("X-Accel-Buffering", "no"),
];

/// `SSE_HEADERS_CORS` asal (variant ber-CORS untuk response client-facing).
pub const SSE_HEADERS_CORS: &[(&str, &str)] = &[
    ("Content-Type", "text/event-stream"),
    ("Cache-Control", "no-cache"),
    ("Connection", "keep-alive"),
    ("Access-Control-Allow-Origin", "*"),
];

/// Frame heartbeat: komentar SSE (`: ...`), aman untuk semua klien karena
/// decoder mengabaikan baris field yang tidak dikenal. Dikirim saat upstream
/// idle (mis. model "thinking") agar proxy/tunnel di antaranya (Cloudflare,
/// nginx, cloudflared) tidak menganggap stream mati dan memutus koneksi.
pub const SSE_KEEPALIVE_FRAME: &str = ": keepalive\n\n";

/// `SSE_KEEPALIVE_INTERVAL_MS` — env-or-default 15s. Jauh di bawah idle
/// timeout Cloudflare/nginx (60–100s), cukup pendek untuk stream panjang.
pub fn sse_keepalive_interval_ms() -> u64 {
    match std::env::var("SSE_KEEPALIVE_INTERVAL_MS") {
        Ok(raw) if !raw.is_empty() => raw
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|n| *n > 0)
            .unwrap_or(15_000),
        _ => 15_000,
    }
}

pub fn module_name() -> &'static str {
    "open-sse/utils/sseConstants.js"
}
