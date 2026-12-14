//! Port dari 9router `open-sse/translator/concerns/image.js`.
//! Mapping nama JS->Rust: `encodeDataUri` -> `encode_data_uri`,
//! `parseDataUri` -> `parse_data_uri`, `detectImageMime` -> `detect_image_mime`,
//! `isPrivateIp` -> `is_private_ip`, `resolvePinnedIps` -> `resolve_pinned_ips`,
//! `fetchImageAsBase64(imageUrl, options{signal,timeoutMs,maxBytes})` ->
//! `fetch_image_as_base64` dengan [`FetchImageOptions`].
//! `IMAGE_SIGNATURES` lokal adalah re-eksport persis dari
//! `config/mediaConfig.rs` (`open_sse_config_media_config::IMAGE_SIGNATURES`,
//! urutan/nilai diverifikasi sama dengan asal); import config memakai
//! deklarasi crate-root tunggal `open_sse_config_media_config` di
//! `src/main.rs` (deklarasi translator-tree dihapus koordinator agar file
//! tidak terkompilasi dua kali). Parameter `Option<&str>` mewakili
//! `undefined`/non-string JS.
//!
//! Fetch remote gambar DNS-pinned (anti-TOCTOU):
//! - `resolve_pinned_ips(hostname)`: hostname kosong / huruf-kecil termasuk
//!   [`BLOCKED_HOSTS`] -> `None`; resolve sekali lewat
//!   `tokio::net::lookup_host((hostname, 0))`; `None`/error/kosong -> `None`;
//!   bila ADA record yang `is_private_ip` true -> seluruh hasil `None`
//!   (menolak multi-A rebinding seperti asal). Semua record diperiksa sebelum
//!   pemilih; hasil hanya IP pertama yang tervalidasi.
//! - `fetch_image_as_base64(image_url, options)`: hanya `http://`/`https://`;
//!   URL parse gagal -> `None`; wajib `resolve_pinned_ips` sebelum fetch; host
//!   literal IP privat/blocked ditolak (lewat resolver + pemeriksaan literal).
//!   Koneksi dipin via `reqwest::Client::builder().resolve(host, socket_addr)`
//!   (hostname/port dari URL) agar SNI/cert host tetap nama asli; tidak fetch
//!   ke IP literal sebagai URL dan tidak ada DNS resolve kedua.
//!   `redirect(Policy::none())` (= `redirect:"manual"` asal); status
//!   redirect/3xx/4xx/5xx/tanpa body -> `None`; timeout gabungan
//!   `options.signal`/`timeout_ms` dan `max_bytes` default 10MiB; stream-read
//!   dengan hard cap (total > max -> batalkan, `None`; tidak `bytes()` penuh
//!   tanpa cap); `detect_image_mime` wajib cocok; sukses ->
//!   `Some(FetchedImage)` dengan url = `encode_data_uri(mime, base64)`.
//!   HTTPS cert validation tetap aktif (tanpa `danger_accept_invalid_certs`);
//!   proxy env/URL client dimatikan (`no_proxy()`) agar fetch ini tidak
//!   dialihkan. Semua kegagalan fail-closed `None`, tanpa panic.
//!
//! Upgrade/fallback status: `signal` memakai
//! `Option<std::sync::Arc<std::sync::atomic::AtomicBool>>` (tidak ada pola
//! CancellationToken di tree dan slice ini tidak menambah dependency); flag
//! diperiksa sebelum / selama stream-read dan dikombinasikan dengan timeout
//! keseluruhan. Wiring caller chatCore di luar scope slice ini — caller lama
//! tidak diubah.
//! `ponytail:` signal-AtomicBool — naikkan ke token bersama bila tree sudah
//! punya abstraction pembatalan; jangan longgarkan guard demi itu.

use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use futures_util::StreamExt;

use crate::open_sse_config_media_config::{BLOCKED_HOSTS, FETCH_TIMEOUT_MS, MAX_IMAGE_BYTES};

/// Satu entri `IMAGE_SIGNATURES` (`config/mediaConfig.js` asal).
pub use crate::open_sse_config_media_config::ImageSignature;

/// `IMAGE_SIGNATURES` — re-eksport persis dari `config/mediaConfig.rs`
/// (nilai diverifikasi sama dengan asal; lihat header file).
pub use crate::open_sse_config_media_config::IMAGE_SIGNATURES;

/// `encodeDataUri(mimeType, base64)` — template persis asal:
/// `` `data:${mimeType};base64,${base64}` ``.
pub fn encode_data_uri(mime_type: &str, base64: &str) -> String {
    format!("data:{mime_type};base64,{base64}")
}

/// `parseDataUri(url)` — `None` bila bukan data URI base64. Mengikuti regex asal
/// `/^data:([^;]+);base64,([\s\S]+)$/`: mime tidak boleh mengandung `;`, payload
/// minimal 1 char dan toleran newline; non-string/`null` -> `None`.
pub fn parse_data_uri(url: Option<&str>) -> Option<(String, String)> {
    let url = url?;
    let rest = url.strip_prefix("data:")?;
    let sep = rest.find(";base64,")?;
    let mime = &rest[..sep];
    if mime.is_empty() || mime.contains(';') {
        return None;
    }
    let base64 = &rest[sep + ";base64,".len()..];
    if base64.is_empty() {
        return None;
    }
    Some((mime.to_string(), base64.to_string()))
}

/// `parseInt(n, 10)` JS — skip whitespace awal, sign opsional, lalu run digit
/// decimal; berhenti di char non-digit pertama. `None` mewakili `NaN` (tidak ada
/// digit). Overflow jenuh ke i64::MAX/MIN (ekuivalen untuk perbandingan range
/// kecil di `is_private_ip`).
fn js_parse_int_10(s: &str) -> Option<i64> {
    let t = s.trim_start_matches(|c: char| c.is_whitespace());
    let (neg, digits) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let run_len = digits.bytes().take_while(|b| b.is_ascii_digit()).count();
    if run_len == 0 {
        return None;
    }
    let magnitude: i64 = digits[..run_len].parse().unwrap_or(i64::MAX);
    Some(if neg { magnitude.saturating_neg() } else { magnitude })
}

/// `isPrivateIp(ip)` — True bila IPv4/IPv6 ini privat/reserved (target SSRF).
/// Port murni logika JS apa adanya: IPv6 `::1`/`fc*`/`fd*`/`fe80*` langsung
/// true; IPv4-mapped diekstrak tail-nya; parts != 4 atau NaN ->
/// `ip.includes(":") ? false : true`; range 10/127/0, 172.16-31, 192.168,
/// 169.254, 100.64-127 (CGNAT). `None`/kosong mewakili `!ip` JS -> true.
pub fn is_private_ip(ip: Option<&str>) -> bool {
    let Some(ip) = ip.filter(|s| !s.is_empty()) else {
        return true;
    };
    if ip == "::1" || ip.starts_with("fc") || ip.starts_with("fd") || ip.starts_with("fe80") {
        return true;
    }
    let v4 = if ip.contains('.') {
        ip.rsplit(':').next().unwrap_or(ip)
    } else {
        ip
    };
    let parts: Vec<Option<i64>> = v4.split('.').map(js_parse_int_10).collect();
    if parts.len() != 4 || parts.iter().any(|p| p.is_none()) {
        return !ip.contains(':');
    }
    let (a, b) = (parts[0].unwrap(), parts[1].unwrap());
    if a == 10 || a == 127 || a == 0 {
        return true;
    }
    if a == 172 && (16..=31).contains(&b) {
        return true;
    }
    if a == 192 && b == 168 {
        return true;
    }
    if a == 169 && b == 254 {
        return true; // link-local + cloud metadata
    }
    if a == 100 && (64..=127).contains(&b) {
        return true; // CGNAT
    }
    false
}

/// Pilih IP tervalidasi atau `None`: semua record diperiksa; bila ADA yang
/// privat/reserved -> `None` (menolak multi-A rebinding). Helper murni untuk
/// seam test deterministik; `resolve_pinned_ips` memakainya setelah lookup.
fn select_validated_ip(addrs: &[SocketAddr]) -> Option<IpAddr> {
    if addrs.is_empty() || addrs.iter().any(|a| is_private_ip(Some(&a.ip().to_string()))) {
        return None;
    }
    addrs.first().map(|a| a.ip())
}

/// `resolvePinnedIps(hostname)` — resolve sekali, verifikasi semua record,
/// kembalikan hanya IP pertama yang tervalidasi (host kosong/blocked -> `None`).
pub async fn resolve_pinned_ips(hostname: &str) -> Option<IpAddr> {
    if hostname.is_empty() {
        return None;
    }
    let lower = hostname.to_ascii_lowercase();
    if BLOCKED_HOSTS.contains(&lower.as_str()) {
        return None;
    }
    let host: &str = if lower.starts_with('[') && lower.ends_with(']') {
        lower.trim_start_matches('[').trim_end_matches(']')
    } else {
        &lower
    };
    if host.is_empty() || BLOCKED_HOSTS.contains(&host) {
        return None;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_private_ip(Some(&ip.to_string())) {
            return None;
        }
        return select_validated_ip(&[SocketAddr::new(ip, 0)]);
    }
    let mut addrs = match tokio::net::lookup_host((host, 0)).await {
        Ok(a) => a,
        Err(_) => return None,
    };
    let list: Vec<SocketAddr> = std::iter::from_fn(|| addrs.next()).collect();
    select_validated_ip(&list)
}

#[cfg(test)]
pub(crate) fn select_validated_ip_for_test(addrs: &[SocketAddr]) -> Option<IpAddr> {
    select_validated_ip(addrs)
}

#[cfg(test)]
pub(crate) async fn fetch_image_with_pinned_override_for_test(
    image_url: &str,
    options: FetchImageOptions,
    pinned: IpAddr,
) -> Option<FetchedImage> {
    fetch_image_as_base64_inner(image_url, options, Some(pinned)).await
}

/// Options `fetchImageAsBase64(imageUrl, options)` asal
/// (`{ signal, timeoutMs, maxBytes }`). Bentuk Rust minimal slice ini:
/// `signal` = `Option<Arc<AtomicBool>>` (true = batal; tidak ada pola
/// CancellationToken di tree — lihat header), `timeout_ms` default
/// [`FETCH_TIMEOUT_MS`], `max_bytes` default [`MAX_IMAGE_BYTES`].
#[derive(Clone, Default)]
pub struct FetchImageOptions {
    /// `signal` asal — flag pembatalan bersama; JS AbortSignal tidak dipport.
    /// `ponytail:` naikkan ke token bersama bila tree sudah memilikinya.
    pub signal: Option<Arc<AtomicBool>>,
    /// `timeoutMs` asal (default JS: `FETCH_TIMEOUT_MS`).
    pub timeout_ms: Option<u64>,
    /// `maxBytes` asal (default JS: `MAX_IMAGE_BYTES`).
    pub max_bytes: Option<usize>,
}

/// Hasil sukses `fetchImageAsBase64` asal `{ url, mimeType }`.
#[derive(Debug, Clone)]
pub struct FetchedImage {
    /// `url` asal — data URI `data:{mime};base64,{base64}`.
    pub url: String,
    /// `mimeType` asal.
    pub mime_type: &'static str,
}

/// `fetchImageAsBase64(imageUrl, options)` — fetch gambar remote dengan DNS
/// pinning (lihat header modul). Fail-closed: semua kegagalan -> `None`.
pub async fn fetch_image_as_base64(image_url: &str, options: FetchImageOptions) -> Option<FetchedImage> {
    fetch_image_as_base64_inner(image_url, options, None).await
}

async fn fetch_image_as_base64_inner(
    image_url: &str,
    options: FetchImageOptions,
    pinned_override: Option<IpAddr>,
) -> Option<FetchedImage> {
    if image_url.is_empty()
        || !(image_url.starts_with("http://") || image_url.starts_with("https://"))
    {
        return None;
    }
    let url = reqwest::Url::parse(image_url).ok()?;
    let host_str = url.host_str()?;
    if host_str.is_empty() {
        return None;
    }
    let scheme = url.scheme();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let port = url
        .port_or_known_default()
        .or_else(|| if scheme == "https" { Some(443) } else { Some(80) })?;
    if options
        .signal
        .as_ref()
        .is_some_and(|s| s.load(Ordering::Relaxed))
    {
        return None;
    }
    let timeout_ms = options.timeout_ms.unwrap_or(FETCH_TIMEOUT_MS);
    let max_bytes = options.max_bytes.unwrap_or(MAX_IMAGE_BYTES);
    let pinned = match pinned_override {
        Some(p) => p,
        None => resolve_pinned_ips(host_str).await?,
    };
    let sock = SocketAddr::new(pinned, port);
    let host_for_resolve = if host_str.contains(':') {
        format!("[{host_str}]")
    } else {
        host_str.to_string()
    };
    let client = reqwest::Client::builder()
        .resolve(&host_for_resolve, sock)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(Duration::from_millis(timeout_ms))
        .build()
        .ok()?;
    let resp = match client.get(url.clone()).send().await {
        Ok(r) => r,
        Err(_) => return None,
    };
    if !resp.status().is_success() {
        return None;
    }
    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    let mut total: usize = 0;
    while let Some(item) = stream.next().await {
        if options
            .signal
            .as_ref()
            .is_some_and(|s| s.load(Ordering::Relaxed))
        {
            return None;
        }
        let chunk = match item {
            Ok(c) => c,
            Err(_) => return None,
        };
        total = total.checked_add(chunk.len())?;
        if total > max_bytes {
            return None;
        }
        buf.extend_from_slice(&chunk);
    }
    let mime_type = detect_image_mime(&buf)?;
    let b64 = STANDARD.encode(&buf);
    Some(FetchedImage {
        url: encode_data_uri(mime_type, &b64),
        mime_type,
    })
}

/// `detectImageMime(buf)` — Verifikasi magic bytes terhadap `IMAGE_SIGNATURES`;
/// kembalikan mime-nya atau `None`. WEBP butuh byte 8..11 == "WEBP" persis asal.
pub fn detect_image_mime(buf: &[u8]) -> Option<&'static str> {
    for entry in IMAGE_SIGNATURES {
        if buf.len() < entry.offset + entry.sig.len() {
            continue;
        }
        if buf[entry.offset..entry.offset + entry.sig.len()] != *entry.sig {
            continue;
        }
        // WEBP: RIFF....WEBP — bytes 8..11 must be "WEBP".
        if entry.verify_webp
            && !(buf.len() >= 12 && buf[8] == 0x57 && buf[9] == 0x45 && buf[10] == 0x42 && buf[11] == 0x50)
        {
            continue;
        }
        return Some(entry.mime);
    }
    None
}
