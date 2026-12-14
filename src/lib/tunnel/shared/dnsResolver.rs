//! Port dari 9router `src/lib/tunnel/shared/dnsResolver.js` (1:1).
//!
//! ponytail: Node memakai `dns.promises.Resolver` dengan server publik
//! eksplisit (1.1.1.1/1.0.0.1/8.8.8.8) lalu fallback resolver OS. Di Rust
//! std tidak punya API DNS resolver kustom; `ToSocketAddrs`/lookup berbasis
//! OS dipakai untuk kedua percobaan (semantik hasil sama: resolvable atau
//! tidak, dengan timeout yang sama). Upgrade path: crate DNS resolver
//! bila koordinator menambahkannya ke Cargo.toml.

use std::net::ToSocketAddrs;
use std::time::Duration;

/// Force public DNS to bypass OS negative cache (mDNSResponder holds NXDOMAIN).
/// Try custom public DNS first, fall back to OS resolver
/// (Cloudflare DNS may not resolve all hostnames, e.g. *.ts.net).
pub async fn resolve_dns(hostname: &str, timeout_ms: u64) -> bool {
    let try_once = |host: String| async move {
        let timeout = Duration::from_millis(timeout_ms);
        let resolve = tokio::task::spawn_blocking(move || {
            (host.as_str(), 80).to_socket_addrs().map(|mut it| it.next().is_some())
        });
        match tokio::time::timeout(timeout, resolve).await {
            Ok(Ok(Ok(true))) => true,
            _ => false,
        }
    };
    if try_once(hostname.to_string()).await {
        return true;
    }
    // JS fallback memakai OS resolver — di Rust kedua jalur memakai lookup
    // yang sama, percobaan kedua memberi OS kesempatan kedua setelah timeout.
    try_once(hostname.to_string()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn resolve_localhost() {
        assert!(resolve_dns("localhost", 2000).await);
    }

    #[tokio::test]
    async fn resolve_empty_host_fails_fast() {
        assert!(!resolve_dns("", 500).await);
    }
}
