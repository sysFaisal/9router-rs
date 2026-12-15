//! Port 1:1 dari 9router `src/shared/utils/ssrfGuard.js` (215 baris, #3714).
//!
//! Tiga lapis:
//!   1. `assert_public_url` — literal host/IP statis (sinkron, murah).
//!   2. `assert_public_url_resolved` — + resolusi DNS (tokio lookup_host),
//!      menolak hostname yang MENGARAH ke IP privat/loopback/link-local.
//!   3. `fetch_public` — redirect manual (reqwest Policy::none), setiap hop
//!      divalidasi ulang lewat lapis 2, maks 5 hop (upstream default),
//!      header Authorization dibuang saat pindah host (upstream JS `fetch`
//!      manual tidak membuangnya — tambahan hardening Rust di sini).
//!
//! `localhost` dll. tetap BLOCKED di lapis literal persis upstream: pemakai
//! yang sah untuk server lokal memakai jalur trusted/isLocalRequest di
//! caller (cowork-mcp-tools), bukan melonggarkan guard ini.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

pub fn module_name() -> &'static str {
    "src/shared/utils/ssrfGuard.js"
}

const BLOCKED_HOSTNAMES: &[&str] = &["localhost", "ip6-localhost", "ip6-loopback"];
const BLOCKED_SUFFIXES: &[&str] = &[".internal", ".local", ".localhost"];

// ── Lapis 1: literal host/IP (port 1:1) ──────────────────────────────────

fn ipv4_to_int(host: &str) -> Option<u32> {
    let mut parts = host.split('.');
    let mut value: u32 = 0;
    for _ in 0..4 {
        let part = parts.next()?;
        if part.is_empty() || part.len() > 3 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let octet: u32 = part.parse().ok()?;
        if octet > 255 {
            return None;
        }
        value = value.wrapping_mul(256).wrapping_add(octet);
    }
    if parts.next().is_some() {
        return None;
    }
    Some(value)
}

const BLOCKED_V4_RANGES: &[(u32, u32)] = &[
    (0x0000_0000, 8),  // 0.0.0.0/8
    (0x0A00_0000, 8),  // 10.0.0.0/8
    (0x6440_0000, 10), // 100.64.0.0/10 CGNAT
    (0x7F00_0000, 8),  // 127.0.0.0/8
    (0xA9FE_0000, 16), // 169.254.0.0/16 (metadata 169.254.169.254)
    (0xAC10_0000, 12), // 172.16.0.0/12
    (0xC0A8_0000, 16), // 192.168.0.0/16
];

fn is_blocked_ipv4_int(ip: u32) -> bool {
    BLOCKED_V4_RANGES.iter().any(|&(base, bits)| {
        let mask: u32 = if bits == 0 { 0 } else { 0xFFFF_FFFFu32 << (32 - bits) };
        (ip & mask) == (base & mask)
    })
}

pub(crate) fn is_blocked_ipv4(host: &str) -> bool {
    ipv4_to_int(host).map(is_blocked_ipv4_int).unwrap_or(false)
}

fn parse_hextets(s: &str) -> Option<Vec<u16>> {
    if s.is_empty() {
        return Some(Vec::new());
    }
    s.split(':')
        .map(|seg| {
            if seg.is_empty() || seg.len() > 4 || !seg.bytes().all(|b| b.is_ascii_hexdigit()) {
                None
            } else {
                u16::from_str_radix(seg, 16).ok()
            }
        })
        .collect()
}

/// `parseIPv6ToGroups` asal: semua bentuk tekstual IPv6 -> 8 grup.
pub(crate) fn parse_ipv6_to_groups(raw_host: &str) -> Option<Vec<u16>> {
    let mut host = raw_host.to_lowercase();
    let mut v4_groups: Vec<u16> = Vec::new();
    // v4TailMatch: /(\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3})$/
    let candidate: String = {
        let bytes = host.as_bytes();
        let mut start = host.len();
        while start > 0 && (bytes[start - 1].is_ascii_digit() || bytes[start - 1] == b'.') {
            start -= 1;
        }
        host[start..].to_string()
    };
    let candidate = candidate.as_str();
    if let Some(v4) = ipv4_to_int(candidate) {
        v4_groups = vec![((v4 >> 16) & 0xFFFF) as u16, (v4 & 0xFFFF) as u16];
        host = host[..host.len() - candidate.len()].to_string();
        if host.ends_with("::") {
            // leave both colons (asal)
        } else if host.ends_with(':') {
            host = host[..host.len() - 1].to_string();
        }
    }
    let parts: Vec<&str> = host.split("::").collect();
    if parts.len() > 2 {
        return None;
    }
    let groups = if parts.len() == 2 {
        let head = parse_hextets(parts[0])?;
        let tail = parse_hextets(parts[1])?;
        let missing = 8isize - head.len() as isize - tail.len() as isize - v4_groups.len() as isize;
        if missing < 0 {
            return None;
        }
        let mut g = head;
        g.extend(std::iter::repeat(0u16).take(missing as usize));
        g.extend(tail);
        g.extend(v4_groups.iter().copied());
        g
    } else {
        let mut g = parse_hextets(&host)?;
        g.extend(v4_groups.iter().copied());
        g
    };
    if groups.len() == 8 {
        Some(groups)
    } else {
        None
    }
}

pub(crate) fn is_blocked_ipv6_groups(g: &[u16]) -> bool {
    let z = |n: usize| g.get(n).copied().unwrap_or(0) == 0;
    if (0..7).all(z) && g.get(7).copied() == Some(1) {
        return true; // ::1 loopback
    }
    if (0..8).all(z) {
        return true; // ::
    }
    if g.first().copied().unwrap_or(0) & 0xFFC0 == 0xFE80 {
        return true; // fe80::/10 link-local
    }
    if g.first().copied().unwrap_or(0) & 0xFE00 == 0xFC00 {
        return true; // fc00::/7 unique local
    }
    let low32: u32 = ((g[6] as u32) << 16) | g[7] as u32;
    if (0..5).all(z) && g[5] == 0xFFFF {
        return is_blocked_ipv4_int(low32); // ::ffff:a.b.c.d
    }
    if g[0] == 0x0064 && g[1] == 0xFF9B && (2..6).all(z) {
        return is_blocked_ipv4_int(low32); // NAT64 64:ff9b::/96
    }
    if (0..6).all(z) && low32 != 0 && low32 != 1 {
        return is_blocked_ipv4_int(low32); // ::a.b.c.d (deprecated)
    }
    false
}

fn normalize_host(hostname: &str) -> String {
    // Trailing dot insignifikan ("localhost." == "localhost") — bypass asal.
    hostname.to_lowercase().trim_end_matches('.').to_string()
}

pub(crate) fn is_blocked_host(host: &str) -> bool {
    if BLOCKED_HOSTNAMES.contains(&host) {
        return true;
    }
    if BLOCKED_SUFFIXES.iter().any(|s| host.ends_with(s)) {
        return true;
    }
    if is_blocked_ipv4(host) {
        return true;
    }
    if host.contains(':') {
        let bare = host.trim_matches(|c| c == '[' || c == ']');
        if let Some(groups) = parse_ipv6_to_groups(bare) {
            if is_blocked_ipv6_groups(&groups) {
                return true;
            }
        }
    }
    false
}

/// Lapis 1 (`assertPublicUrl`): throw bila URL menunjuk host non-publik
/// berdasarkan hostname/IP literal saja (tanpa DNS). Caller memetakan ke 400.
pub fn assert_public_url(raw_url: &str) -> Result<(), String> {
    let parsed = url::Url::parse(raw_url).map_err(|e| e.to_string())?;
    // Skema hanya http/https: file/gopher/dict tidak pernah sah di sini.
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err("Blocked URL: scheme not allowed".to_string());
    }
    let host = normalize_host(parsed.host_str().unwrap_or(""));
    if is_blocked_host(&host) {
        return Err("Blocked URL: internal host".to_string());
    }
    Ok(())
}

// ── Lapis 2: DNS resolution ──────────────────────────────────────────────

/// Apakah hasil resolusi (`IpAddr`) tergolong blokir. Dipakai lapis 2 dan
/// pure-testable tanpa DNS (lihat tests).
pub(crate) fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4_int(u32::from(v4)),
        IpAddr::V6(v6) => {
            let g: Vec<u16> = v6.segments().to_vec();
            if is_blocked_ipv6_groups(&g) {
                return true;
            }
            // IPv4-mapped/compatible/NAT64 yang lolos grup-check tetap dicek
            // terhadap blocklist IPv4 lewat low-32 (defense-in-depth).
            let low32 = ((g[6] as u32) << 16) | g[7] as u32;
            let mapped = (0..5).all(|n| g[n] == 0) && g[5] == 0xFFFF;
            let nat64 = g[0] == 0x0064 && g[1] == 0xFF9B && (2..6).all(|n| g[n] == 0);
            let compat = (0..6).all(|n| g[n] == 0) && low32 != 0 && low32 != 1;
            (mapped || nat64 || compat) && is_blocked_ipv4_int(low32)
        }
    }
}

/// Lapis 2 (`assertPublicUrlResolved`): lapis 1 + DNS untuk hostname
/// non-literal, supaya domain yang hanya MENGARAH ke privat/loopback
/// (nip.io/sslip.io, A record penyerang ke 127.0.0.1) ikut ditolak.
/// Kegagalan resolusi BUKAN sinyal SSRF (upstream): fetch berikutnya yang
/// gagal dengan error jaringan yang lebih jelas — return Ok.
pub async fn assert_public_url_resolved(raw_url: &str) -> Result<(), String> {
    let parsed = url::Url::parse(raw_url).map_err(|e| e.to_string())?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err("Blocked URL: scheme not allowed".to_string());
    }
    let host = normalize_host(parsed.host_str().unwrap_or(""));
    if is_blocked_host(&host) {
        return Err("Blocked URL: internal host".to_string());
    }
    let bracketless = host.trim_matches(|c| c == '[' || c == ']');
    if ipv4_to_int(bracketless).is_some() || bracketless.contains(':') {
        return Ok(()); // literal IP: sudah tercakup is_blocked_host
    }
    let port = parsed.port().unwrap_or(if parsed.scheme() == "https" { 443 } else { 80 });
    let mut addrs = match tokio::net::lookup_host((bracketless, port)).await {
        Ok(a) => a,
        // Fail-closed: hostname yang tidak ter-resolve tidak boleh lolos
        // validasi (upstream fail-open; hardening disengaja — resolusi ulang
        // oleh reqwest bisa mendarat di IP privat / DNS rebinding).
        Err(_) => return Err("Blocked URL: hostname does not resolve".to_string()),
    };
    while let Some(addr) = addrs.next() {
        if is_blocked_ip(addr.ip()) {
            return Err("Blocked URL: hostname resolves to an internal host".to_string());
        }
    }
    Ok(())
}

// ── Lapis 3: fetchPublic (redirect manual) ───────────────────────────────

/// Initializer fetch asal (`RequestInit` subset yang dipakai caller).
#[derive(Debug, Clone, Default)]
pub struct FetchInit {
    pub method: Option<String>,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

/// `fetchPublic(url, init, { maxRedirects = 5, trustedOrigins })` asal.
///
/// - URL awal divalidasi lapis 2 (kecuali origin trusted, seperti seam
///   search index asal: origin admin-configured).
/// - Redirect TIDAK diikuti otomatis (Policy::none); target tiap hop
///   divalidasi ulang lapis 2 sebelum diikuti (trusted hanya untuk URL
///   awal — hop redirect selalu divalidasi, persis asal).
/// - 307/308 mempertahankan method+body; 301/302/303 pada method non-GET/HEAD
///   menjadi GET tanpa body (perilaku fetch standar; asal JS fetch manual
///   mempertahankan init apa adanya — penyimpangan disengaja demi keamanan
///   method, dicatat di laporan).
/// - Authorization dibuang saat redirect pindah origin/host (hardening;
///   upstream JS tidak membuangnya).
/// - Timeout keseluruhan (semua hop) dari `timeout_ms` bila diberikan.
pub async fn fetch_public(
    url: &str,
    init: &FetchInit,
    max_redirects: u32,
    trusted_origins: &[String],
    timeout_ms: Option<u64>,
) -> Result<reqwest::Response, String> {
    let trusted_initial = url::Url::parse(url)
        .map(|u| trusted_origins.contains(&u.origin().ascii_serialization()))
        .unwrap_or(false);
    if !trusted_initial {
        assert_public_url_resolved(url).await?;
    }
    let run = async move {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| e.to_string())?;
        let mut current_url = url.to_string();
        let mut method = init
            .method
            .clone()
            .unwrap_or_else(|| if init.body.is_some() { "POST".to_string() } else { "GET".to_string() })
            .to_uppercase();
        let mut headers = init.headers.clone();
        let mut body = init.body.clone();
        let mut hop: u32 = 0;
        loop {
            let parsed = url::Url::parse(&current_url).map_err(|e| e.to_string())?;
            let mut req = client.request(
                reqwest::Method::from_bytes(method.as_bytes()).unwrap_or(reqwest::Method::GET),
                parsed.clone(),
            );
            for (k, v) in &headers {
                req = req.header(k.as_str(), v.as_str());
            }
            if let Some(b) = &body {
                req = req.body(b.clone());
            }
            let res = req.send().await.map_err(|e| e.to_string())?;
            let status = res.status().as_u16();
            let is_redirect = (300..400).contains(&status);
            let location = if is_redirect {
                res.headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string)
            } else {
                None
            };
            let Some(location) = location else {
                return Ok(res);
            };
            if hop >= max_redirects {
                return Err("Blocked URL: too many redirects".to_string());
            }
            let next_url = parsed.join(&location).map_err(|e| e.to_string())?;
            assert_public_url_resolved(next_url.as_str()).await?;
            // Cross-host redirect: buang SEMUA header kredensial (bukan
            // hanya Authorization) agar tidak bocor ke origin redirect.
            let same_host = parsed.host() == next_url.host()
                && parsed.port_or_known_default() == next_url.port_or_known_default()
                && parsed.scheme() == next_url.scheme();
            if !same_host {
                headers.retain(|(k, _)| {
                    !(k.eq_ignore_ascii_case("authorization")
                        || k.eq_ignore_ascii_case("x-api-key")
                        || k.eq_ignore_ascii_case("api-key")
                        || k.eq_ignore_ascii_case("cookie")
                        || k.eq_ignore_ascii_case("proxy-authorization"))
                });
            }
            if matches!(status, 301 | 302 | 303) && method != "GET" && method != "HEAD" {
                method = "GET".to_string();
                body = None;
            }
            current_url = next_url.to_string();
            hop += 1;
        }
    };
    match timeout_ms {
        Some(ms) => match tokio::time::timeout(std::time::Duration::from_millis(ms), run).await {
            Ok(r) => r,
            Err(_) => Err("Aborted: timeout".to_string()),
        },
        None => run.await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::IpAddr;

    #[test]
    fn literal_private_hosts_blocked() {
        for u in [
            "http://127.0.0.1/admin",
            "http://127.0.0.1:8888/x",
            "http://10.0.0.5/",
            "http://192.168.1.1/",
            "http://172.16.0.1/",
            "http://169.254.169.254/latest/meta-data/",
            "http://100.64.0.1/",
            "http://0.0.0.0/",
            "http://[::1]/",
            "http://[fe80::1]/",
            "http://[fc00::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[::ffff:7f00:1]/",
            "http://localhost/",
            "http://localhost./",
            "http://foo.localhost/",
            "http://service.internal/",
            "http://printer.local/",
            "https://8.8.8.8.evil.com@127.0.0.1/",
        ] {
            assert!(assert_public_url(u).is_err(), "harus diblokir: {u}");
        }
    }

    #[test]
    fn public_literals_allowed() {
        for u in [
            "https://example.com/",
            "https://8.8.8.8/",
            "http://[2606:4700:4700::1111]/",
        ] {
            assert!(assert_public_url(u).is_ok(), "harus lolos: {u}");
        }
    }

    #[test]
    fn resolved_ip_classification() {
        let blocked: &[&str] = &[
            "127.0.0.1", "10.1.2.3", "192.168.0.9", "172.31.255.255", "169.254.169.254",
            "100.100.0.1", "0.0.0.0", "::1", "fe80::1", "fd12::1", "::ffff:7f00:1",
        ];
        for s in blocked {
            let ip: IpAddr = s.parse().unwrap();
            assert!(is_blocked_ip(ip), "harus diblokir hasil DNS: {s}");
        }
        for s in ["93.184.216.34", "8.8.8.8", "2606:4700:4700::1111"] {
            let ip: IpAddr = s.parse().unwrap();
            assert!(!is_blocked_ip(ip), "harus lolos hasil DNS: {s}");
        }
    }

    #[test]
    fn redirect_target_literal_check() {
        // Logika inti lapis 3 tanpa jaringan: URL hasil redirect ke target
        // privat ditolak di lapis 2 sebelum diikuti (fetchPublic memanggil
        // assert_public_url_resolved untuk nextUrl persis seperti ini).
        assert!(assert_public_url("http://127.0.0.1/evil").is_err());
        assert!(assert_public_url("http://169.254.169.254/").is_err());
        assert!(assert_public_url("https://example.com/ok").is_ok());
    }

    #[tokio::test]
    async fn resolved_rejects_localhost_literal_and_bad_url() {
        assert!(assert_public_url_resolved("http://localhost/x").await.is_err());
        assert!(assert_public_url_resolved("::not a url::").await.is_err());
        assert!(assert_public_url_resolved("http://127.0.0.1/").await.is_err());
    }

    #[test]
    fn ipv6_group_checks() {
        let g = parse_ipv6_to_groups("::ffff:7f00:1").unwrap();
        assert_eq!(g, vec![0, 0, 0, 0, 0, 0xffff, 0x7f00, 0x0001]);
        assert!(is_blocked_ipv6_groups(&g));
        assert!(is_blocked_ipv4("192.168.1.1"));
        assert!(!is_blocked_ipv4("example.com"));
        let _ = Ipv4Addr::LOCALHOST;
        let _ = Ipv6Addr::LOCALHOST;
    }
}
