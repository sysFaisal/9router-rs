//! Port dari 9router `src/lib/auth/trustedPeer.js`.
//!
//! x-9r-real-ip is only trustworthy when custom-server.js stamped it from the TCP socket.
//! It proves that by echoing the per-process secret it generated at boot, which a client
//! cannot guess. Without the proof the header is just attacker-supplied input.
//!
//! Coordinator wiring note: the per-process `NINEROUTER_PEER_TOKEN` is stamped by
//! the server wrapper (port dari custom-server.js — pemesanan `x-9r-peer-token` +
//! `x-9r-real-ip` dari socket TCP, strip header attacker). Di Rust header itu
//! masuk sebagai request header biasa; fungsi di bawah menerima `&HeaderMap`.

use axum::http::HeaderMap;

/// `hasTrustedPeerHeaders(request)` — JS membaca `process.env.NINEROUTER_PEER_TOKEN`
/// dan membandingkan dengan header `x-9r-peer-token`. Env dibaca per-call (cost
/// kecil, sama dengan JS yang membaca env per-call) supaya token yang di-stamp
/// wrapper saat boot langsung terbaca tanpa cache.
pub fn has_trusted_peer_headers(headers: &HeaderMap) -> bool {
    let Ok(token) = std::env::var("NINEROUTER_PEER_TOKEN") else {
        return false;
    };
    if token.is_empty() {
        return false;
    }
    match headers.get("x-9r-peer-token") {
        Some(v) => v.to_str().map(|s| s == token).unwrap_or(false),
        None => false,
    }
}

/// Header accessor sama seperti JS (`request.headers.get(name)`), untuk dipakai
/// loginLimiter (`x-9r-real-ip`, `x-forwarded-for`).
pub fn header_get<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderMap, HeaderValue};

    #[test]
    fn trusted_peer_requires_matching_token() {
        // Tanpa env token → tidak pernah trusted (attacker header tidak berguna).
        let mut h = HeaderMap::new();
        h.insert("x-9r-peer-token", HeaderValue::from_static("anything"));
        assert!(!has_trusted_peer_headers(&h));

        std::env::set_var("NINEROUTER_PEER_TOKEN", "test-peer-secret");
        assert!(has_trusted_peer_headers(&h) == false); // nilai beda
        h.insert("x-9r-peer-token", HeaderValue::from_static("test-peer-secret"));
        assert!(has_trusted_peer_headers(&h));
        std::env::remove_var("NINEROUTER_PEER_TOKEN");
    }
}
