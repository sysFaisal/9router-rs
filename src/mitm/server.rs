//! Port dari 9router `src/mitm/server.js` (MITM TLS intercept server).
//!
//! Transport TLS nyata: listener :443 `tokio-rustls`/`rustls` 0.23
//! dengan resolver SNI (`SniCertResolver`) yang memanggil
//! `stub_mitm_cert_generate::get_cert_for_domain` (leaf per domain
//! ditandatangani Root CA di `stub_mitm_cert_rootCA`, rcgen).
//! Request terdekripsi diteruskan ke `handle_request` yang sudah
//! ada lewat `BufferedSink` (mengimplementasikan trait sinkron
//! `ResponseSink` di `stub_mitm_handlers_base`; status/headers/body
//! dikumpulkan lalu ditulis balik — routing TIDAK ditulis ulang).
//! ALPN `h2` → framing HTTP/2 via crate `h2`; ALPN `http/1.1` atau
//! tanpa ALPN → HTTP/1.1 manual, upstream tetap `passthrough_https`.
//! Tanpa Root CA valid / bind :443 gagal → `Err` eksplisit
//! (fail-closed, jangan palsukan status berjalan).
//! Catatan: `http` crate bukan dependency langsung root — dipakai
//! lewat re-export `axum::http` (tipe sama dengan yang dipakai h2).
//! SECURITY: upstream di-resolve eksplisit via DNS A ke 8.8.8.8
//! (bypass `/etc/hosts`, seperti asal `resolveTargetIP` di
//! `server.js`); koneksi dial ke IP hasil resolve dengan SNI/Host
//! = effective host. IP hasil resolve dicek ke SSRF guard crate
//! (`stub_shared_utils_ssrfGuard::is_blocked_ip`) — blokir → Err.
//! Gagal resolve → Err (fail-closed, TANPA fallback resolver sistem,
//! sama seperti asal: throw → request abort). `rejectUnauthorized:false`
//! hanya untuk koneksi upstream tersebut (perilaku asal, dipertahankan).
//! ponytail: satu attempt DNS, timeout 5s, tanpa retry (asal memakai
//! `dns.Resolver.resolve4` yang retry internal); cache 5 menit seperti asal.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::StreamExt as _;

use crate::stub_mitm_config::{
    extract_model, get_tool_for_host, is_binary_data, is_chat_request, is_model_no_map,
};
use crate::stub_mitm_handlers_base::ResponseSink;
use crate::stub_mitm_logger::{err_msg, log_msg};

const REASON_PHRASES: &[(u16, &str)] = &[
    (200, "OK"),
    (201, "Created"),
    (204, "No Content"),
    (301, "Moved Permanently"),
    (302, "Found"),
    (304, "Not Modified"),
    (400, "Bad Request"),
    (401, "Unauthorized"),
    (403, "Forbidden"),
    (404, "Not Found"),
    (405, "Method Not Allowed"),
    (408, "Request Timeout"),
    (409, "Conflict"),
    (413, "Payload Too Large"),
    (429, "Too Many Requests"),
    (500, "Internal Server Error"),
    (501, "Not Implemented"),
    (502, "Bad Gateway"),
    (503, "Service Unavailable"),
    (504, "Gateway Timeout"),
];

fn reason_phrase(status: u16) -> &'static str {
    REASON_PHRASES
        .iter()
        .find(|(code, _)| *code == status)
        .map(|(_, phrase)| *phrase)
        .unwrap_or("Status")
}

/// Sink buffered: kumpulkan status/headers/body dari `handle_request`
/// (trait sinkron `ResponseSink`), tulis balik ke stream setelahnya.
#[derive(Default)]
struct BufferedSink {
    status: u16,
    headers: HashMap<String, String>,
    body: Vec<u8>,
    sent: bool,
}

impl ResponseSink for BufferedSink {
    fn write_head(&mut self, status: u16, headers: &HashMap<String, String>) {
        self.status = status;
        // Header map tidak berurutan; transport menulis apa adanya.
        self.headers = headers.clone();
        self.sent = true;
    }
    fn write(&mut self, data: &[u8]) {
        self.body.extend_from_slice(data);
    }
    fn end(&mut self, data: &[u8]) {
        self.body.extend_from_slice(data);
    }
    fn headers_sent(&self) -> bool {
        self.sent
    }
}

/// Resolver SNI rustls: leaf per domain via `get_cert_for_domain`
/// (setara `certCache` asal) + cache in-memory per proses.
#[derive(Debug)]
struct SniCertResolver {
    provider: Arc<rustls::crypto::CryptoProvider>,
    cache: std::sync::Mutex<HashMap<String, Arc<rustls::sign::CertifiedKey>>>,
}

impl SniCertResolver {
    fn new(provider: Arc<rustls::crypto::CryptoProvider>) -> Self {
        Self {
            provider,
            cache: std::sync::Mutex::new(HashMap::new()),
        }
    }

    fn resolve_domain(&self, domain: &str) -> Option<Arc<rustls::sign::CertifiedKey>> {
        let key = domain.to_ascii_lowercase();
        if let Some(hit) = self.cache.lock().unwrap().get(&key) {
            return Some(hit.clone());
        }
        let (key_pem, cert_pem) =
            crate::stub_mitm_cert_generate::get_cert_for_domain(&key)?;
        let certs = pem_cert_chain(&cert_pem)?;
        let key_der = pem_private_key_der(&key_pem)?;
        let certified =
            rustls::sign::CertifiedKey::from_der(certs, key_der, &self.provider).ok()?;
        let arc = Arc::new(certified);
        let mut cache = self.cache.lock().unwrap();
        // ponytail: cache SNI dibatasi 512 entri; penuh → clear (regenerasi leaf berikutnya).
        if cache.len() >= 512 { cache.clear(); }
        cache.insert(key, arc.clone());
        Some(arc)
    }
}

impl rustls::server::ResolvesServerCert for SniCertResolver {
    fn resolve(
        &self,
        client_hello: rustls::server::ClientHello<'_>,
    ) -> Option<Arc<rustls::sign::CertifiedKey>> {
        // Health poll memakai https://127.0.0.1 (tanpa SNI domain):
        // tanpa fallback resolver menolak handshake sebelum request
        // sampai routed /_mitm_health. Leaf untuk 127.0.0.1 dipakai
        // hanya untuk koneksi IP-literal itu.
        let name = client_hello.server_name().unwrap_or("127.0.0.1");
        self.resolve_domain(name)
    }
}

/// Parse semua blok CERTIFICATE dari PEM → DER (rustls-pemfile
/// bukan dependency langsung; parse manual base64 seperti
/// `pem_to_der` di rootCA). Isi key/cert tidak pernah di-log.
fn pem_cert_chain(pem: &str) -> Option<Vec<rustls::pki_types::CertificateDer<'static>>> {
    let mut out = Vec::new();
    let mut in_block = false;
    let mut b64 = String::new();
    for line in pem.lines() {
        let t = line.trim();
        if t == "-----BEGIN CERTIFICATE-----" {
            in_block = true;
            b64.clear();
            continue;
        }
        if t == "-----END CERTIFICATE-----" {
            if in_block && !b64.is_empty() {
                let der = decode_b64(&b64)?;
                out.push(rustls::pki_types::CertificateDer::from(der));
            }
            in_block = false;
            continue;
        }
        if in_block {
            b64.push_str(t);
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Private key PEM pertama → DER berlabel tipe yang benar untuk
/// `PrivateKeyDer` (PKCS#8 / SEC1 EC / PKCS#1 RSA).
fn pem_private_key_der(
    pem: &str,
) -> Option<rustls::pki_types::PrivateKeyDer<'static>> {
    use base64::Engine as _;
    let mut label = "";
    let mut b64 = String::new();
    let mut found: Option<(String, Vec<u8>)> = None;
    for line in pem.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("-----BEGIN ") {
            label = rest.trim_end_matches('-');
            b64.clear();
            continue;
        }
        if t.starts_with("-----END ") {
            if !b64.is_empty() {
                found = Some((
                    label.to_string(),
                    base64::engine::general_purpose::STANDARD.decode(b64.as_bytes()).ok()?,
                ));
                break;
            }
            label = "";
            continue;
        }
        if !label.is_empty() && !t.starts_with(':') {
            b64.push_str(t);
        }
    }
    let (label, der) = found?;
    Some(match label.as_str() {
        "EC PRIVATE KEY" => rustls::pki_types::PrivateKeyDer::Sec1(der.into()),
        "RSA PRIVATE KEY" => rustls::pki_types::PrivateKeyDer::Pkcs1(der.into()),
        // "PRIVATE KEY" (PKCS#8) dan label tak dikenal: coba PKCS#8;
        // CertifiedKey::from_der akan menolak bila bentuknya salah.
        _ => rustls::pki_types::PrivateKeyDer::Pkcs8(der.into()),
    })
}

fn decode_b64(s: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.decode(s.as_bytes()).ok()
}

pub const LOCAL_PORT: u16 = 443;
pub const INTERNAL_REQUEST_HEADER_NAME: &str = "x-request-source";
pub const INTERNAL_REQUEST_HEADER_VALUE: &str = "local";

/// PROD cloudcode-pa rate-limited (429) → daily endpoint menerima body+token sama.
pub const HOST_REWRITE_FROM: &str = "cloudcode-pa.googleapis.com";
pub const HOST_REWRITE_TO: &str = "daily-cloudcode-pa.googleapis.com";

pub fn host_rewrite(original_host: &str, is_chat_endpoint: bool) -> String {
    if is_chat_endpoint && original_host == HOST_REWRITE_FROM {
        HOST_REWRITE_TO.to_string()
    } else {
        original_host.to_string()
    }
}

/// `getMappedModel(tool, model)`: synonym → exact alias → prefix → pattern.
pub fn get_mapped_model(tool: &str, model: &str) -> Option<String> {
    if model.is_empty() {
        return None;
    }
    let aliases = crate::stub_mitm_dbReader::get_mitm_alias(tool)?;
    let obj = aliases.as_object()?;
    let normalized = model.strip_prefix("models/").unwrap_or(model);
    let lookup = crate::stub_mitm_config::model_synonyms(tool, normalized)
        .unwrap_or_else(|| normalized.to_string());
    if let Some(v) = obj.get(&lookup).and_then(|v| v.as_str()) {
        if !v.is_empty() {
            return Some(v.to_string());
        }
    }
    // Prefix feedback: lookup startsWith key atau key startsWith lookup
    let mut prefix_key: Option<String> = None;
    for k in obj.keys() {
        if k.is_empty() {
            continue;
        }
        let v_ok = obj.get(k).and_then(|v| v.as_str()).map(|s| !s.is_empty()).unwrap_or(false);
        if v_ok && (lookup.starts_with(k.as_str()) || k.starts_with(&lookup)) {
            prefix_key = Some(k.clone());
            break;
        }
    }
    if let Some(k) = prefix_key {
        return obj.get(&k).and_then(|v| v.as_str()).map(|s| s.to_string());
    }
    for pat in crate::stub_mitm_config::model_patterns(tool) {
        if crate::stub_mitm_config::model_pattern_matches(&lookup, pat) {
            if let Some(v) = obj.get(pat.alias).and_then(|v| v.as_str()) {
                if !v.is_empty() {
                    return Some(v.to_string());
                }
            }
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq)]
pub enum RouteAction {
    Health,
    /// Forward ke upstream asli (bukan intercept).
    Passthrough,
    /// Intercept ke handler tool dengan model terpetakan.
    Intercept { tool: &'static str, mapped_model: String },
    /// Cursor: binary proto — delegate langsung (model null).
    CursorDelegate,
}

/// Keputusan routing murni (padanan blok try server.js) — dapat ditest tanpa socket.
pub fn decide_route(
    url: &str,
    headers: &HashMap<String, String>,
    body_buffer: &[u8],
) -> RouteAction {
    if url == "/_mitm_health" {
        return RouteAction::Health;
    }
    let source = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(INTERNAL_REQUEST_HEADER_NAME))
        .map(|(_, v)| v.as_str());
    if source == Some(INTERNAL_REQUEST_HEADER_VALUE) {
        return RouteAction::Passthrough;
    }
    let host = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("host"))
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    let Some(tool) = get_tool_for_host(host) else {
        return RouteAction::Passthrough;
    };
    if !is_chat_request(tool, url, headers) {
        return RouteAction::Passthrough;
    }
    if tool == "cursor" {
        return RouteAction::CursorDelegate;
    }
    let model = extract_model(url, body_buffer);
    if let Some(m) = &model {
        if is_model_no_map(tool, m) {
            return RouteAction::Passthrough;
        }
    }
    match model.as_deref().and_then(|m| get_mapped_model(tool, m)) {
        Some(mapped) => RouteAction::Intercept { tool, mapped_model: mapped },
        None => RouteAction::Passthrough,
    }
}

const DNS_SERVER_ADDR: &str = "8.8.8.8:53";
const DNS_TIMEOUT: Duration = Duration::from_secs(5);
const DNS_CACHE_TTL: Duration = Duration::from_secs(5 * 60);

fn dns_cache() -> &'static Mutex<HashMap<String, (Ipv4Addr, Instant)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (Ipv4Addr, Instant)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn random_dns_id() -> u16 {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let n = COUNTER.fetch_add(0x9E37_79B9, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u32)
        .unwrap_or(0);
    let mut mixed = nanos ^ std::process::id().wrapping_mul(0x85EB_CA6B) ^ n;
    let mut rnd = [0u8; 2];
    if getrandom::fill(&mut rnd).is_ok() {
        mixed ^= u32::from(u16::from_be_bytes(rnd));
    }
    ((mixed >> 16) ^ mixed) as u16
}

/// Nama host untuk query/dial: tanpa port, tanpa kurung IPv6, tanpa titik akhir.
fn normalize_dns_host(hostname: &str) -> &str {
    let h = hostname.trim().trim_end_matches('.');
    if let Some(rest) = h.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            return &rest[..end];
        }
    }
    if h.matches(':').count() == 1 {
        if let Some((host, _)) = h.split_once(':') {
            return host;
        }
    }
    h
}

/// Bangun query DNS A (ID acak, flag RD, QDCOUNT=1, QTYPE A, QCLASS IN).
fn build_dns_query(hostname: &str, id: u16) -> Option<Vec<u8>> {
    let host = hostname.trim_end_matches('.');
    if host.is_empty() || !host.is_ascii() {
        return None;
    }
    let mut qname = Vec::new();
    for label in host.split('.') {
        if label.is_empty() || label.len() > 63 {
            return None;
        }
        qname.push(label.len() as u8);
        qname.extend_from_slice(label.as_bytes());
    }
    qname.push(0);
    if qname.len() > 255 {
        return None;
    }
    let mut pkt = Vec::with_capacity(12 + qname.len() + 4);
    pkt.extend_from_slice(&id.to_be_bytes());
    pkt.extend_from_slice(&0x0100u16.to_be_bytes()); // RD
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT
    pkt.extend_from_slice(&0u16.to_be_bytes()); // ANCOUNT
    pkt.extend_from_slice(&0u16.to_be_bytes()); // NSCOUNT
    pkt.extend_from_slice(&0u16.to_be_bytes()); // ARCOUNT
    pkt.extend_from_slice(&qname);
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QTYPE A
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QCLASS IN
    Some(pkt)
}

/// Lewati nama DNS di `pos` (label atau pointer kompresi) → posisi setelahnya.
fn dns_skip_name(pkt: &[u8], mut pos: usize) -> Option<usize> {
    loop {
        let len = *pkt.get(pos)? as usize;
        if len == 0 {
            return Some(pos + 1);
        }
        if len & 0xC0 == 0xC0 {
            pkt.get(pos + 1)?; // pointer butuh byte kedua
            return Some(pos + 2);
        }
        if len & 0xC0 != 0 {
            return None;
        }
        pos += 1 + len;
        if pos > pkt.len() {
            return None;
        }
    }
}

/// Parse respons DNS: validasi ID, QR=1, RCODE=0; kembalikan A record pertama.
fn parse_dns_a_response(pkt: &[u8], expected_id: u16) -> Option<Ipv4Addr> {
    if pkt.len() < 12 {
        return None;
    }
    if u16::from_be_bytes([pkt[0], pkt[1]]) != expected_id {
        return None;
    }
    let flags = u16::from_be_bytes([pkt[2], pkt[3]]);
    if flags & 0x8000 == 0 || flags & 0x000F != 0 {
        return None; // QR harus 1, RCODE harus 0
    }
    let qd = u16::from_be_bytes([pkt[4], pkt[5]]) as usize;
    let an = u16::from_be_bytes([pkt[6], pkt[7]]) as usize;
    let mut pos = 12usize;
    for _ in 0..qd {
        pos = dns_skip_name(pkt, pos)?;
        pos += 4;
        if pos > pkt.len() {
            return None;
        }
    }
    for _ in 0..an {
        pos = dns_skip_name(pkt, pos)?;
        if pos + 10 > pkt.len() {
            return None;
        }
        let rtype = u16::from_be_bytes([pkt[pos], pkt[pos + 1]]);
        let rdlen = u16::from_be_bytes([pkt[pos + 8], pkt[pos + 9]]) as usize;
        pos += 10;
        if pos + rdlen > pkt.len() {
            return None;
        }
        if rtype == 1 && rdlen == 4 {
            return Some(Ipv4Addr::new(pkt[pos], pkt[pos + 1], pkt[pos + 2], pkt[pos + 3]));
        }
        pos += rdlen;
    }
    None
}

/// Padanan asal `resolveTargetIP`: DNS A eksplisit ke 8.8.8.8 (bypass
/// `/etc/hosts`), cache 5 menit. IP literal dipakai langsung. `None` =
/// gagal resolve (caller wajib gagalkan request, tanpa fallback sistem).
pub async fn resolve_target_ip(hostname: &str) -> Option<Ipv4Addr> {
    let host = normalize_dns_host(hostname);
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        return Some(ip);
    }
    let cache_key = host.to_ascii_lowercase();
    if let Ok(cache) = dns_cache().lock() {
        if let Some(&(ip, ts)) = cache.get(&cache_key) {
            if ts.elapsed() < DNS_CACHE_TTL {
                return Some(ip);
            }
        }
    }
    // ponytail: satu attempt, timeout 5s, tanpa retry loop (asal
    // `dns.Resolver.resolve4` melakukan retry internal sendiri).
    let id = random_dns_id();
    let query = build_dns_query(host, id)?;
    let socket = tokio::net::UdpSocket::bind("0.0.0.0:0").await.ok()?;
    socket.connect(DNS_SERVER_ADDR).await.ok()?;
    socket.send(&query).await.ok()?;
    // Terima hanya paket ber-ID cocok dari 8.8.8.8 (socket ter-connect);
    // paket lain dibuang sampai timeout 5s — jawaban ber-ID cocok yang
    // tak ter-parse (mis. NXDOMAIN) langsung final, tanpa menunggu.
    let ip = tokio::time::timeout(DNS_TIMEOUT, async {
        let mut buf = [0u8; 2048];
        loop {
            match socket.recv(&mut buf).await {
                Ok(n) if n >= 2 && u16::from_be_bytes([buf[0], buf[1]]) == id => {
                    break parse_dns_a_response(&buf[..n], id);
                }
                Ok(_) => continue,
                Err(_) => break None,
            }
        }
    })
    .await
    .ok()??;
    if let Ok(mut cache) = dns_cache().lock() {
        if cache.len() >= 512 {
            cache.clear();
        }
        cache.insert(cache_key, (ip, Instant::now()));
    }
    Some(ip)
}

/// Passthrough HTTP/1.1 ke upstream: resolve eksplisit (8.8.8.8) lalu dial
/// ke IP hasil resolve; SNI/Host tetap effective host (persis asal
/// `passthroughHttps` + `negotiateAlpn` di jalur IP). Gagal resolve atau IP
/// terblokir SSRF → Err (fail-closed, `handle_request` memetakan ke 502).
/// Dipakai sebagai fallback bila ALPN bukan h2 (persis asal).
pub async fn passthrough_https(
    method: &str,
    url: &str,
    headers: &HashMap<String, String>,
    target_host: &str,
    body_buffer: &[u8],
) -> Result<(u16, HashMap<String, String>, Vec<u8>), String> {
    let is_chat_endpoint = url.contains(":generateContent") || url.contains(":streamGenerateContent");
    let effective_host = host_rewrite(target_host, is_chat_endpoint);
    let dns_host = normalize_dns_host(&effective_host).to_string();
    let ip = resolve_target_ip(&effective_host)
        .await
        .ok_or_else(|| format!("DNS resolve failed for {effective_host}"))?;
    if crate::stub_shared_utils_ssrfGuard::is_blocked_ip(IpAddr::V4(ip)) {
        return Err(format!("Blocked URL: {effective_host} resolves to an internal host"));
    }
    let fwd_url = format!("https://{effective_host}{url}");
    let resp = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .danger_accept_invalid_certs(true)
        .resolve(&dns_host, SocketAddr::new(IpAddr::V4(ip), LOCAL_PORT))
        .build()
        .map_err(|e| e.to_string())?
        .request(
            reqwest::Method::from_bytes(method.as_bytes()).unwrap_or(reqwest::Method::GET),
            &fwd_url,
        )
        .headers({
            let mut m = reqwest::header::HeaderMap::new();
            for (k, v) in headers {
                if let (Ok(n), Ok(val)) = (
                    reqwest::header::HeaderName::from_bytes(k.as_bytes()),
                    reqwest::header::HeaderValue::from_str(v),
                ) {
                    m.insert(n, val);
                }
            }
            // Host = effective host (asal: `headersForForwarding.host = targetHost`).
            if let (Ok(n), Ok(val)) = (
                reqwest::header::HeaderName::from_bytes(b"host"),
                reqwest::header::HeaderValue::from_str(&dns_host),
            ) {
                m.insert(n, val);
            }
            m
        })
        .body(body_buffer.to_vec())
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let mut out_headers = HashMap::new();
    for (k, v) in resp.headers() {
        if let Ok(s) = v.to_str() {
            out_headers.insert(k.to_string(), s.to_string());
        }
    }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?.to_vec();
    Ok((status, out_headers, bytes))
}

/// Jalankan server MITM (TLS intercept :443) — listener nyata.
///
/// Fail-closed eksplisit (tidak pernah palsu berjalan):
/// - Root CA hilang/kedaluwarsa → generate via `generate_cert`;
///   gagal → `Err` apa adanya, listener TIDAK di-bind.
/// - Bind :443 gagal (port sibuk/tanpa izin) → `Err` eksplisit
///   menyebut alamat + penyebab OS, bukan sukses palsu.
pub async fn run_server() -> Result<(), String> {
    // Clear stale dump files on every MITM start (persis asal: server.js baris 20).
    crate::stub_mitm_logger::clear_dump_dir();
    // Pastikan Root CA ada (asal: generate bila hilang, exit(1) bila gagal).
    let key = crate::stub_mitm_paths::mitm_dir().join("rootCA.key");
    let cert = crate::stub_mitm_paths::mitm_dir().join("rootCA.crt");
    if !key.exists() || !cert.exists() || crate::stub_mitm_cert_rootCA::is_cert_expired(&cert) {
        log_msg("Root CA missing, generating...");
        crate::stub_mitm_cert_generate::generate_cert()
            .map_err(|e| format!("Root CA not found and generate failed: {e}"))?;
    }

    let provider =
        Arc::new(rustls::crypto::ring::default_provider());
    let resolver = Arc::new(SniCertResolver::new(provider.clone()));
    let mut config = rustls::ServerConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("rustls protocol versions: {e}"))?
        .with_no_client_auth()
        .with_cert_resolver(resolver);
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));

    let addr = format!("0.0.0.0:{LOCAL_PORT}");
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .map_err(|e| format!("bind {addr} failed (port busy or no permission): {e}"))?;
    log_msg(&format!("MITM TLS listening on {addr}"));

    loop {
        match listener.accept().await {
            Ok((stream, peer)) => {
                let acceptor = acceptor.clone();
                tokio::spawn(async move {
                    if let Err(e) = serve_tls_conn(stream, acceptor).await {
                        err_msg(&format!("mitm conn {peer}: {e}"));
                    }
                });
            }
            Err(e) => {
                // Satu accept error tidak mematikan server: log lalu lanjut.
                err_msg(&format!("accept on {addr} failed: {e}"));
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        }
    }
}

/// Satu koneksi TLS: handshake, lalu cabang ALPN.
async fn serve_tls_conn(
    stream: tokio::net::TcpStream,
    acceptor: tokio_rustls::TlsAcceptor,
) -> Result<(), String> {
    let tls = acceptor
        .accept(stream)
        .await
        .map_err(|e| format!("TLS handshake: {e}"))?;
    let is_h2 = tls.get_ref().1.alpn_protocol() == Some(b"h2".as_slice());
    if is_h2 {
        serve_http2(tls).await
    } else {
        serve_http1(tls).await
    }
}

#[cfg(test)]
mod transport_tests {
    use super::*;

    #[test]
    fn pem_roundtrips() {
        let cert_pem = "-----BEGIN CERTIFICATE-----\naGVsbG8=\n-----END CERTIFICATE-----\n";
        let chain = pem_cert_chain(cert_pem).expect("satu cert");
        assert_eq!(chain.len(), 1);
        assert_eq!(&chain[0][..], b"hello");
        assert!(pem_cert_chain("tidak ada blok").is_none());

        // SEC1 label EC (P-384 dari rcgen adalah PKCS8 "PRIVATE KEY").
        let ec_pem = "-----BEGIN PRIVATE KEY-----\naGVsbG8=\n-----END PRIVATE KEY-----\n";
        let der = pem_private_key_der(ec_pem).expect("pkcs8");
        assert_eq!(der.secret_der(), b"hello");
    }

    #[test]
    fn buffered_sink_collects() {
        let mut s = BufferedSink::default();
        assert!(!s.headers_sent());
        let mut h = HashMap::new();
        h.insert("Content-Type".to_string(), "application/json".to_string());
        s.write_head(200, &h);
        assert!(s.headers_sent());
        s.write(b"he");
        s.end(b"llo");
        assert_eq!(s.status, 200);
        assert_eq!(s.body, b"hello");
    }
}

/// HTTP/1.1 di atas stream TLS: baca request → `handle_request` →
/// tulis balik (satu request per koneksi; klien MITM menutup setelahnya).
async fn serve_http1<S>(mut tls: S) -> Result<(), String>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let mut raw: Vec<u8> = Vec::with_capacity(16 * 1024);
    let mut buf = [0u8; 16 * 1024];
    let head_end = loop {
        let n = tls
            .read(&mut buf)
            .await
            .map_err(|e| format!("read: {e}"))?;
        if n == 0 {
            return Ok(());
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(pos) = find_subslice(&raw, b"\r\n\r\n") {
            break pos + 4;
        }
        if raw.len() > 64 * 1024 {
            return Err("request head terlalu besar".to_string());
        }
    };

    let head = String::from_utf8_lossy(&raw[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let url = parts.next().unwrap_or("/").to_string();

    let mut headers: HashMap<String, String> = HashMap::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    let content_length: usize = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.parse::<usize>().ok())
        .unwrap_or(0);

    let mut body: Vec<u8> = raw[head_end..].to_vec();
    while body.len() < content_length {
        let n = tls
            .read(&mut buf)
            .await
            .map_err(|e| format!("read body: {e}"))?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&buf[..n]);
    }
    body.truncate(content_length);

    let mut sink = BufferedSink::default();
    handle_request(&method, &url, &headers, &body, &mut sink).await;
    if !sink.sent {
        sink.status = 200;
    }

    let mut out = String::new();
    out.push_str(&format!(
        "HTTP/1.1 {} {}\r\n",
        sink.status,
        reason_phrase(sink.status)
    ));
    let has_cl = sink
        .headers
        .keys()
        .any(|k| k.eq_ignore_ascii_case("content-length"));
    for (k, v) in &sink.headers {
        if has_cl && k.eq_ignore_ascii_case("content-length") {
            continue;
        }
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    if !has_cl {
        out.push_str(&format!("content-length: {}\r\n", sink.body.len()));
    }
    out.push_str("\r\n");
    tls.write_all(out.as_bytes())
        .await
        .map_err(|e| format!("write head: {e}"))?;
    tls.write_all(&sink.body)
        .await
        .map_err(|e| format!("write body: {e}"))?;
    tls.flush().await.map_err(|e| format!("flush: {e}"))?;
    Ok(())
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// HTTP/2 di atas stream TLS (ALPN `h2`): tiap stream → `handle_request`
/// lewat `BufferedSink`, respons dikirim dengan satu DATA frame.
async fn serve_http2<S>(tls: S) -> Result<(), String>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    // ponytail: free fn handshake (B = Bytes tetap dari h2) — konfigurasi
    // default, tanpa Builder; upgrade ke Builder bila perlu settings khusus.
    let mut conn = h2::server::handshake(tls)
        .await
        .map_err(|e| format!("h2 handshake: {e}"))?;
    loop {
        match conn.accept().await {
            Some(Ok((request, respond))) => {
                tokio::spawn(async move {
                    if let Err(e) = serve_h2_stream(request, respond).await {
                        err_msg(&format!("mitm h2 stream: {e}"));
                    }
                });
            }
            Some(Err(e)) => return Err(format!("h2 accept: {e}")),
            None => return Ok(()),
        }
    }
}

async fn serve_h2_stream(
    mut request: axum::http::Request<h2::RecvStream>,
    mut respond: h2::server::SendResponse<axum::body::Bytes>,
) -> Result<(), String>
{
    use futures_util::StreamExt as _;
    let method = request.method().to_string();
    let url = request
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str().to_string())
        .unwrap_or_else(|| request.uri().path().to_string());
    let mut headers: HashMap<String, String> = HashMap::new();
    for (k, v) in request.headers().iter() {
        if let Ok(s) = v.to_str() {
            headers.insert(k.to_string(), s.to_string());
        }
    }
    if !headers
        .keys()
        .any(|k| k.eq_ignore_ascii_case("host"))
    {
        if let Some(host) = request.uri().host() {
            headers.insert("host".to_string(), host.to_string());
        }
    }

    let body_stream = request.body_mut();
    let mut body: Vec<u8> = Vec::new();
    while let Some(frame) = body_stream.next().await {
        match frame {
            Ok(bytes) => body.extend_from_slice(&bytes),
            Err(e) => return Err(format!("h2 body: {e}")),
        }
    }

    let mut sink = BufferedSink::default();
    handle_request(&method, &url, &headers, &body, &mut sink).await;
    if !sink.sent {
        sink.status = 200;
    }

    let mut resp = axum::http::Response::builder().status(sink.status);
    for (k, v) in &sink.headers {
        if k.eq_ignore_ascii_case("content-length") {
            continue;
        }
        resp = resp.header(k.as_str(), v.as_str());
    }
    let resp = resp
        .body(())
        .map_err(|e| format!("h2 response build: {e}"))?;
    let mut send = respond
        .send_response(resp, false)
        .map_err(|e| format!("h2 send_response: {e}"))?;
    // B = axum::body::Bytes (= bytes::Bytes, re-export axum) — sama dengan
    // B dari h2::server::handshake free fn, tanpa dependency `bytes` baru.
    let frame = axum::body::Bytes::copy_from_slice(&sink.body);
    send.send_data(frame, true).map_err(|e| format!("h2 send_data: {e}"))?;
    Ok(())
}

/// Handler request tanpa socket (untuk test + wiring transport nanti):
/// health + routing keputusan. Transport socket ditulis server.rs
/// begitu crate TLS tersedia; fungsi ini menjaga 1:1 logika.
pub async fn handle_request<S: ResponseSink>(
    method: &str,
    url: &str,
    headers: &HashMap<String, String>,
    body_buffer: &[u8],
    res: &mut S,
) {
    let _ = method;
    match decide_route(url, headers, body_buffer) {
        RouteAction::Health => {
            let mut h = HashMap::new();
            h.insert("Content-Type".to_string(), "application/json".to_string());
            res.write_head(200, &h);
            res.end(
                serde_json::json!({ "ok": true, "pid": std::process::id() })
                    .to_string()
                    .as_bytes(),
            );
        }
        RouteAction::CursorDelegate => {
            crate::stub_mitm_handlers_cursor::intercept(res);
        }
        RouteAction::Passthrough => {
            let host = headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("host"))
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| crate::stub_mitm_config::TARGET_HOSTS[0].to_string());
            let bare = host.split(':').next().unwrap_or("").to_string();
            // Antigravity version override (generation endpoints).
            let (fwd_body, fwd_headers) = if get_tool_for_host(&host) == Some("antigravity") {
                let o = crate::stub_mitm_antigravityIdeVersion::apply_antigravity_ide_version_override(
                    body_buffer,
                    headers,
                    url,
                );
                (o.body_buffer, o.headers)
            } else {
                (body_buffer.to_vec(), headers.clone())
            };
            match passthrough_https(method, url, &fwd_headers, &bare, &fwd_body).await {
                Ok((status, out_headers, bytes)) => {
                    res.write_head(status, &out_headers);
                    res.end(&bytes);
                }
                Err(e) => {
                    err_msg(&format!("Passthrough error: {e}"));
                    if !res.headers_sent() {
                        res.write_head(502, &HashMap::new());
                    }
                    res.end(b"Bad Gateway");
                }
            }
        }
        RouteAction::Intercept { tool, mapped_model } => {
            let _ = is_binary_data(body_buffer);
            match tool {
                "antigravity" => {
                    crate::stub_mitm_handlers_antigravity::intercept(
                        url, headers, body_buffer, &mapped_model, res,
                    )
                    .await
                }
                "copilot" => {
                    crate::stub_mitm_handlers_copilot::intercept(
                        url, headers, body_buffer, &mapped_model, res,
                    )
                    .await
                }
                "kiro" => {
                    crate::stub_mitm_handlers_kiro::intercept(
                        headers, body_buffer, &mapped_model, res,
                    )
                    .await
                }
                _ => {
                    crate::stub_mitm_handlers_cursor::intercept(res);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub_mitm_handlers_base::VecSink;

    fn headers(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn health_route() {
        assert_eq!(decide_route("/_mitm_health", &headers(&[]), b""), RouteAction::Health);
    }

    #[test]
    fn internal_loop_passthrough() {
        let h = headers(&[("x-request-source", "local"), ("host", "api2.cursor.sh")]);
        assert_eq!(decide_route("/RunSSE", &h, b""), RouteAction::Passthrough);
    }

    #[test]
    fn cursor_delegates() {
        let h = headers(&[("host", "api2.cursor.sh")]);
        assert_eq!(decide_route("/RunSSE", &h, b""), RouteAction::CursorDelegate);
    }

    #[test]
    fn non_chat_passthrough() {
        let h = headers(&[("host", "api.individual.githubcopilot.com")]);
        assert_eq!(decide_route("/v1/models", &h, b"{}"), RouteAction::Passthrough);
    }

    #[tokio::test]
    async fn health_response() {
        let mut s = VecSink::new();
        handle_request("GET", "/_mitm_health", &headers(&[]), b"", &mut s).await;
        assert_eq!(s.status, 200);
        assert!(String::from_utf8_lossy(&s.body).contains("\"ok\":true"));
    }

    #[test]
    fn dns_response_parses_first_a_record() {
        // Respons kalengan: ID 0x1234, flags 0x8180 (QR+RD, RCODE 0),
        // QD=1 AN=1, Q example.com A IN, answer C00C A IN TTL 300 → 93.184.216.34.
        let pkt: &[u8] = &[
            0x12, 0x34, 0x81, 0x80, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00,
            0x07, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 0x03, b'c', b'o', b'm', 0x00,
            0x00, 0x01, 0x00, 0x01,
            0xC0, 0x0C, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x01, 0x2C, 0x00, 0x04,
            93, 184, 216, 34,
        ];
        assert_eq!(
            parse_dns_a_response(pkt, 0x1234),
            Some("93.184.216.34".parse().unwrap())
        );
        assert_eq!(parse_dns_a_response(pkt, 0x9999), None); // ID mismatch
        assert_eq!(parse_dns_a_response(&pkt[..20], 0x1234), None); // truncated
    }
}
