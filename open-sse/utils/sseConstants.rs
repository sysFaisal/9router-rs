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

pub fn module_name() -> &'static str {
    "open-sse/utils/sseConstants.js"
}
