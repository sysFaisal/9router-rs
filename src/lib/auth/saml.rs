//! Port dari 9router `src/lib/auth/saml.js`.
//!
//! Bagian murni-deskriptif terporting penuh: format sertifikat X.509,
//! `isSamlConfigured`, `getSamlBaseUrl`, `pickSamlEmail`, `pickSamlDisplayName`,
//! `generateSamlMetadata`.
//!
//! `buildSamlAuthorizeUrl` / `validateSamlResponse` diport dengan parsing XML
//! minimal (tanpa crate baru): AuthnRequest HTTP-Redirect binding
//! (raw-deflate stored blocks + base64 + urlencode), InResponseTo replay,
//! expiry (NotOnOrAfter + clock skew), digest + XMLDSig RSA signature
//! verification (SHA1/SHA256, inclusive + basic exclusive C14N subset).
//!
//! SECURITY (paritas SHA-1): `rsa-sha1` + SHA-1 Reference digest diterima
//! hanya untuk paritas dengan upstream `@node-saml/node-saml` (xml-crypto)
//! yang menerimanya. SHA-1 lemah (collision/chosen-prefix praktis); pakai
//! IdP `rsa-sha256`/SHA-256 bila memungkinkan — ini paritas, bukan rekomendasi.
//! ponytail: C14N subset covers IdPs emitting inclusive/exclusive canonical
//! forms without comments/PI; exotic transforms fail closed. `quick-xml`
//! ditambahkan nanti bila perlu parse penuh.

use serde_json::Value;

const DUMMY_FALLBACK_CERT: &str =
    "-----BEGIN CERTIFICATE-----\nMIIC...DUMMY...\n-----END CERTIFICATE-----";

fn trim_trailing_slashes(s: &str) -> String {
    s.trim_end_matches('/').to_string()
}

fn settings_str(settings: &Value, key: &str) -> String {
    settings
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// `formatX509Certificate(certStr)` — strip PEM header/footer dan semua
/// karakter di luar base64, lalu bungkus ulang per 64 karakter.
pub fn format_x509_certificate(cert_str: &str) -> String {
    if cert_str.is_empty() {
        return String::new();
    }
    // JS: .replace(/-----BEGIN CERTIFICATE-----/gi, "") — header di-strip
    // case-insensitively; isi base64 TIDAK diubah casing-nya (base64 peka case).
    // Strip per-baris kasar: baris yang (setelah trim & uppercase) sama dengan
    // marker dibuang; baris lain dipertahankan apa adanya lalu difilter.
    let mut stripped = String::with_capacity(cert_str.len());
    for line in cert_str.lines() {
        let t = line.trim();
        let u = t.to_uppercase();
        if u == "-----BEGIN CERTIFICATE-----" || u == "-----END CERTIFICATE-----" {
            continue;
        }
        stripped.push_str(line);
    }
    let cleaned: String = stripped
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '+' || *c == '/' || *c == '=')
        .collect();
    if cleaned.is_empty() {
        return String::new();
    }
    let mut lines = Vec::new();
    let mut i = 0;
    while i < cleaned.len() {
        let end = (i + 64).min(cleaned.len());
        lines.push(&cleaned[i..end]);
        i = end;
    }
    format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----",
        lines.join("\n")
    )
}

/// `isSamlConfigured(settings)`.
pub fn is_saml_configured(settings: &Value) -> bool {
    !settings_str(settings, "samlEntryPoint").is_empty()
        && !settings_str(settings, "samlCert").is_empty()
}

/// `getSamlBaseUrl(request, settings)` — baseUrl settings → BASE_URL env →
/// NEXT_PUBLIC_BASE_URL env → forwarded proto/host → origin URL.
/// ponytail: fallback terakhir di JS `http://localhost:20128`; port default project 9road adalah 20228
/// memakai 20228 (lihat PLAN.md: port aktif 20228).
pub fn get_saml_base_url(
    headers: &axum::http::HeaderMap,
    request_url: &str,
    settings: &Value,
) -> String {
    let configured = {
        let s = settings_str(settings, "baseUrl");
        if !s.trim().is_empty() {
            s.trim().to_string()
        } else if let Ok(v) = std::env::var("BASE_URL") {
            if !v.trim().is_empty() {
                v
            } else {
                std::env::var("NEXT_PUBLIC_BASE_URL").unwrap_or_default()
            }
        } else {
            std::env::var("NEXT_PUBLIC_BASE_URL").unwrap_or_default()
        }
    };
    if !configured.trim().is_empty() {
        return trim_trailing_slashes(configured.trim());
    }
    let forwarded_proto = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let forwarded_host = headers
        .get("x-forwarded-host")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let host = if !forwarded_host.is_empty() {
        forwarded_host.to_string()
    } else {
        headers
            .get("host")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string()
    };
    if !host.is_empty() {
        let protocol = if !forwarded_proto.is_empty() {
            forwarded_proto.trim_end_matches(':')
        } else if let Some((proto, _)) = request_url.split_once("://") {
            proto
        } else {
            "http"
        };
        return format!("{protocol}://{host}").trim_end_matches('/').to_string();
    }
    if let Some((proto, rest)) = request_url.split_once("://") {
        let authority = rest.split('/').next().unwrap_or("");
        if !authority.is_empty() {
            return format!("{proto}://{authority}").trim_end_matches('/').to_string();
        }
    }
    "http://localhost:20228".to_string()
}

/// Konfigurasi instance SAML (port dari opsi `new SAML({...})` JS).
/// Certificate yang dipakai di sini diformat ulang seperti JS
/// (`formatX509Certificate` dengan dummy fallback bila kosong).
#[derive(Debug, Clone)]
pub struct SamlInstanceConfig {
    pub entry_point: String,
    pub issuer: String,
    pub cert_pem: String,
    pub callback_url: String,
    pub accepted_clock_skew_ms: i64,
    pub want_assertions_signed: bool,
    pub validate_in_response_to: &'static str,
    pub request_id_expiration_ms: i64,
}

/// `createSamlInstance(settings, origin)` — mengembalikan config (pengganti
/// objek SAML JS) supaya pemanggil di Rust bisa membaca entryPoint/issuer/cert.
pub fn create_saml_instance(settings: &Value, origin: &str) -> SamlInstanceConfig {
    let formatted = format_x509_certificate(&settings_str(settings, "samlCert"));
    let cert = if formatted.is_empty() {
        DUMMY_FALLBACK_CERT.to_string()
    } else {
        formatted
    };
    SamlInstanceConfig {
        entry_point: {
            let v = settings_str(settings, "samlEntryPoint");
            if v.is_empty() {
                "https://example.com/sso".to_string()
            } else {
                v
            }
        },
        issuer: {
            let v = settings_str(settings, "samlIssuer");
            if v.is_empty() {
                "urn:9router:sp".to_string()
            } else {
                v
            }
        },
        cert_pem: cert,
        callback_url: format!("{}/api/auth/saml/acs", trim_trailing_slashes(origin)),
        accepted_clock_skew_ms: 60000,
        want_assertions_signed: true,
        validate_in_response_to: "never",
        request_id_expiration_ms: 28800000, // 8 hours
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    let cleaned: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD.decode(cleaned.as_bytes()).ok()
}

fn b64_encode(data: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(data)
}

fn url_encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Raw DEFLATE (RFC 1951) stored blocks. HTTP-Redirect binding uses raw
/// deflate + base64; stored blocks are valid DEFLATE (§3.2.4) that every
/// inflater accepts — avoids pulling a compression crate for one request.
fn deflate_raw_stored(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 5 * (data.len() / 65535 + 1));
    if data.is_empty() {
        out.extend_from_slice(&[0x01, 0x00, 0x00, 0xff, 0xff]);
        return out;
    }
    let mut chunks = data.chunks(65535).peekable();
    while let Some(chunk) = chunks.next() {
        let last = chunks.peek().is_none();
        out.push(if last { 0x01 } else { 0x00 }); // BFINAL in bit0, BTYPE=00
        let len = chunk.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(chunk);
    }
    out
}

/// `buildSamlAuthorizeUrl(request, settings)` — AuthnRequest XML matching
/// `@node-saml` fields (ID, IssueInstant, ACS URL, SP entityID, relayState
/// none) + HTTP-Redirect binding. Returns (authorizeUrl, requestId).
pub async fn build_saml_authorize_url(
    headers: &axum::http::HeaderMap,
    request_url: &str,
    settings: &Value,
) -> Result<(String, String), String> {
    let origin = get_saml_base_url(headers, request_url, settings);
    let cfg = create_saml_instance(settings, &origin);
    let request_id = format!("_{}", uuid::Uuid::new_v4().simple());
    let issue_instant = format_saml_instant(now_unix_s());
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><samlp:AuthnRequest xmlns:samlp="urn:oasis:names:tc:SAML:2.0:protocol" ID="{id}" Version="2.0" IssueInstant="{instant}" Destination="{dest}" ProtocolBinding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST" AssertionConsumerServiceURL="{acs}"><saml:Issuer xmlns:saml="urn:oasis:names:tc:SAML:2.0:assertion">{issuer}</saml:Issuer><samlp:NameIDPolicy Format="urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress"/></samlp:AuthnRequest>"#,
        id = xml_escape(&request_id),
        instant = issue_instant,
        dest = xml_escape(&cfg.entry_point),
        acs = xml_escape(&cfg.callback_url),
        issuer = xml_escape(&cfg.issuer),
    );
    let compressed = deflate_raw_stored(xml.as_bytes());
    let encoded = b64_encode(&compressed);
    let sep = if cfg.entry_point.contains('?') { '&' } else { '?' };
    let authorize_url = format!(
        "{}{}SAMLRequest={}",
        cfg.entry_point,
        sep,
        url_encode_component(&encoded)
    );
    Ok((authorize_url, request_id))
}

/// Accessor used by tests / future relay-state wiring: decode the
/// HTTP-Redirect `SAMLRequest` param back into AuthnRequest XML.
pub fn decode_saml_request_param(encoded: &str) -> Option<String> {
    let raw = b64_decode(encoded)?;
    inflate_raw(&raw).and_then(|b| String::from_utf8(b).ok())
}

fn now_unix_s() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn format_saml_instant(epoch_s: i64) -> String {
    // YYYY-MM-DDTHH:MM:SSZ (UTC), no chrono format dependency needed.
    let days = epoch_s.div_euclid(86_400);
    let secs = epoch_s.rem_euclid(86_400);
    let (y, m, d) = civil_from_days_saml(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        y, m, d,
        secs / 3600, (secs % 3600) / 60, secs % 60
    )
}

fn civil_from_days_saml(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn days_from_civil_saml(y: i64, m: u32, d: u32) -> i64 {
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let doy = (153 * (i64::from(if m > 2 { m - 3 } else { m + 9 })) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parse `YYYY-MM-DDTHH:MM:SS(.fff)?(Z|±HH:MM)?` (SAML dateTime) to epoch s.
fn parse_saml_instant(s: &str) -> Option<i64> {
    let s = s.trim();
    let (date, time_part) = s.split_once('T')?;
    let mut dparts = date.split('-');
    let y: i64 = dparts.next()?.parse().ok()?;
    let mo: u32 = dparts.next()?.parse().ok()?;
    let d: u32 = dparts.next()?.parse().ok()?;
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    let (hms, offset_s) = if let Some(rest) = time_part.strip_suffix('Z') {
        (rest, 0i64)
    } else if let Some(idx) = time_part.rfind(['+', '-']) {
        let sign = if time_part.as_bytes()[idx] == b'-' { -1 } else { 1 };
        let (hms, off) = time_part.split_at(idx);
        let mut op = off[1..].split(':');
        let oh: i64 = op.next()?.parse().ok()?;
        let om: i64 = op.next().unwrap_or("0").parse().ok()?;
        (hms, sign * (oh * 3600 + om * 60))
    } else {
        (time_part, 0)
    };
    let hms_main = hms.split('.').next()?;
    let mut tp = hms_main.split(':');
    let hh: i64 = tp.next()?.parse().ok()?;
    let mm: i64 = tp.next()?.parse().ok()?;
    let ss: i64 = tp.next().unwrap_or("0").parse().ok()?;
    Some(days_from_civil_saml(y, mo, d) * 86_400 + hh * 3600 + mm * 60 + ss - offset_s)
}

/// Inflate raw DEFLATE stored blocks (inverse of `deflate_raw_stored`).
/// Compressed blocks are rejected (fail-closed; our generator never emits them).
fn inflate_raw(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut i = 0usize;
    loop {
        if i >= data.len() {
            return None;
        }
        let header = data[i];
        i += 1;
        let bfinal = header & 0x01;
        let btype = (header >> 1) & 0x03;
        if btype != 0 {
            return None;
        }
        if i + 4 > data.len() {
            return None;
        }
        let len = u16::from_le_bytes([data[i], data[i + 1]]) as usize;
        let nlen = u16::from_le_bytes([data[i + 2], data[i + 3]]) as usize;
        i += 4;
        if len != (!nlen & 0xffff) || i + len > data.len() {
            return None;
        }
        out.extend_from_slice(&data[i..i + len]);
        i += len;
        if bfinal == 1 {
            break;
        }
    }
    Some(out)
}

// ── Minimal XML document model ─────────────────────────────────────────────

#[derive(Debug, Clone)]
struct XmlElem {
    tag: String,
    attrs: Vec<(String, String)>,
    children: Vec<XmlNode>,
    /// Raw opening-tag source (for C14N attribute-order preservation checks).
    raw_open: String,
}

#[derive(Debug, Clone)]
enum XmlNode {
    Elem(XmlElem),
    Text(String),
}

impl XmlElem {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    fn local(&self) -> &str {
        self.tag.rsplit(':').next().unwrap_or(&self.tag)
    }
    fn text_content(&self) -> String {
        let mut out = String::new();
        for c in &self.children {
            match c {
                XmlNode::Text(t) => out.push_str(&xml_unescape(t)),
                XmlNode::Elem(e) => out.push_str(&e.text_content()),
            }
        }
        out
    }
    fn find_all<'a>(&'a self, local: &str, out: &mut Vec<&'a XmlElem>) {
        if self.local() == local {
            out.push(self);
        }
        for c in &self.children {
            if let XmlNode::Elem(e) = c {
                e.find_all(local, out);
            }
        }
    }
}

/// Batas keras parser XML SAML (input ACS tidak tepercaya): kedalaman dan
/// ukuran dibatasi agar nesting dalam tidak stack-overflow (DoS).
const MAX_XML_DEPTH: usize = 64;
const MAX_XML_LEN: usize = 1_000_000;

fn parse_xml(xml: &str) -> Result<XmlElem, String> {
    if xml.len() > MAX_XML_LEN {
        return Err("SAML XML: document too large".into());
    }
    let bytes = xml.as_bytes();
    let mut pos = 0usize;
    // Skip XML declaration / BOM / processing instructions / doctype.
    loop {
        let rest = &xml[pos..];
        let trimmed = rest.trim_start();
        let start = xml.len() - trimmed.len();
        if trimmed.starts_with('\u{feff}') {
            pos = start + 3;
            continue;
        }
        if trimmed.starts_with("<?") {
            match trimmed.find("?>") {
                Some(i) => {
                    pos = start + i + 2;
                    continue;
                }
                None => return Err("SAML XML: unterminated processing instruction".into()),
            }
        }
        if trimmed.starts_with("<!DOCTYPE") || trimmed.starts_with("<!doctype") {
            match trimmed.find('>') {
                Some(i) => {
                    pos = start + i + 1;
                    continue;
                }
                None => return Err("SAML XML: unterminated doctype".into()),
            }
        }
        pos = start;
        break;
    }
    let (root, consumed) = parse_element(&xml[pos..], 0)?;
    let _ = consumed;
    Ok(root)
}

fn parse_element(s: &str, depth: usize) -> Result<(XmlElem, usize), String> {
    if depth > MAX_XML_DEPTH {
        return Err("SAML XML: nesting too deep".into());
    }
    // s starts at '<' of the opening tag.
    if !s.starts_with('<') || s.starts_with("</") || s.starts_with("<!") || s.starts_with("<?") {
        return Err("SAML XML: expected element start".into());
    }
    let gt = find_tag_end(s).ok_or_else(|| "SAML XML: unterminated tag".to_string())?;
    let (raw_open, self_closing) = {
        let inner = &s[1..gt];
        let sc = inner.trim_end().ends_with('/');
        (s[..=gt].to_string(), sc)
    };
    let (tag, attrs) = parse_tag_inner(&s[1..gt])?;
    let mut elem = XmlElem { tag: tag.clone(), attrs, children: Vec::new(), raw_open };
    let mut consumed = gt + 1;
    if self_closing {
        return Ok((elem, consumed));
    }
    let mut rest = &s[consumed..];
    loop {
        if rest.is_empty() {
            return Err(format!("SAML XML: unclosed element <{tag}>"));
        }
        if rest.starts_with("</") {
            let close_end = rest.find('>').ok_or_else(|| "SAML XML: unterminated close tag".to_string())?;
            let close_tag = rest[2..close_end].trim();
            if close_tag != tag {
                return Err(format!("SAML XML: mismatched close </{close_tag}> for <{tag}>"));
            }
            consumed += close_end + 1;
            return Ok((elem, consumed));
        }
        if rest.starts_with("<!--") {
            let end = rest.find("-->").ok_or_else(|| "SAML XML: unterminated comment".to_string())?;
            consumed += end + 3;
            rest = &s[consumed..];
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            let end = rest.find("]]>").ok_or_else(|| "SAML XML: unterminated CDATA".to_string())?;
            elem.children.push(XmlNode::Text(rest[9..end].to_string()));
            consumed += end + 3;
            rest = &s[consumed..];
            continue;
        }
        if rest.starts_with('<') {
            let (child, used) = parse_element(rest, depth + 1)?;
            elem.children.push(XmlNode::Elem(child));
            consumed += used;
            rest = &s[consumed..];
            continue;
        }
        // Text node up to next '<'.
        let next = rest.find('<').unwrap_or(rest.len());
        elem.children.push(XmlNode::Text(rest[..next].to_string()));
        consumed += next;
        rest = &s[consumed..];
    }
}

fn find_tag_end(s: &str) -> Option<usize> {
    let mut in_q: Option<u8> = None;
    for (i, &b) in s.as_bytes().iter().enumerate() {
        match in_q {
            Some(q) => {
                if b == q {
                    in_q = None;
                }
            }
            None => {
                if b == b'"' || b == b'\'' {
                    in_q = Some(b);
                } else if b == b'>' {
                    return Some(i);
                }
            }
        }
    }
    None
}

fn parse_tag_inner(inner: &str) -> Result<(String, Vec<(String, String)>), String> {
    let inner = inner.trim_end_matches('/');
    let mut parts = inner.splitn(2, |c: char| c.is_whitespace());
    let tag = parts.next().unwrap_or("").trim().to_string();
    if tag.is_empty() {
        return Err("SAML XML: empty tag".into());
    }
    let mut attrs = Vec::new();
    let rest = parts.next().unwrap_or("");
    let mut chars = rest.char_indices().peekable();
    while let Some(i) = chars.next().map(|(i, _)| i) {
        // Skip whitespace between attributes.
        let slice = &rest[i..];
        let trimmed = slice.trim_start();
        if trimmed.is_empty() {
            break;
        }
        let name_end = trimmed.find(|c: char| c == '=' || c.is_whitespace()).unwrap_or(trimmed.len());
        let name = &trimmed[..name_end];
        let after = trimmed[name_end..].trim_start();
        let after = after.strip_prefix('=').map(|t| t.trim_start()).unwrap_or(after);
        if after.starts_with('"') || after.starts_with('\'') {
            let q = after.as_bytes()[0] as char;
            match after[1..].find(q) {
                Some(end) => {
                    attrs.push((name.to_string(), xml_unescape(&after[1..1 + end])));
                    // Advance outer iterator past this attribute roughly: resync
                    // by recreating the remainder scan.
                    let consumed_total = rest.len() - trimmed.len() + name_end + (after.len() - after[1 + end..].len());
                    let _ = consumed_total;
                    // Simplest correct resync: rebuild remaining string.
                    let remaining = &after[1 + end + 1..];
                    return continue_attrs(tag, attrs, remaining);
                }
                None => return Err("SAML XML: unterminated attribute value".into()),
            }
        } else {
            return Err("SAML XML: attribute without quoted value".into());
        }
    }
    Ok((tag, attrs))
}

fn continue_attrs(tag: String, mut attrs: Vec<(String, String)>, mut rest: &str) -> Result<(String, Vec<(String, String)>), String> {
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return Ok((tag, attrs));
        }
        let name_end = rest.find(|c: char| c == '=' || c.is_whitespace()).unwrap_or(rest.len());
        let name = rest[..name_end].to_string();
        let after = rest[name_end..].trim_start();
        let after = after.strip_prefix('=').map(|t| t.trim_start()).unwrap_or(after);
        if !(after.starts_with('"') || after.starts_with('\'')) {
            return Err("SAML XML: attribute without quoted value".into());
        }
        let q = after.as_bytes()[0] as char;
        let end = after[1..].find(q).ok_or_else(|| "SAML XML: unterminated attribute value".to_string())?;
        attrs.push((name, xml_unescape(&after[1..1 + end])));
        rest = &after[1 + end + 1..];
    }
}

// ── Canonicalization (subset) ──────────────────────────────────────────────

fn canonicalize(elem: &XmlElem, exclusive: bool, inherited_ns: &[(String, String)]) -> String {
    let mut out = String::new();
    canonicalize_into(elem, exclusive, inherited_ns, &mut out);
    out
}

fn elem_ns_decls(elem: &XmlElem) -> Vec<(String, String)> {
    elem.attrs
        .iter()
        .filter(|(k, _)| k == "xmlns" || k.starts_with("xmlns:"))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn prefix_of(tag: &str) -> &str {
    tag.split(':').next().unwrap_or("")
}

fn canonicalize_into(elem: &XmlElem, exclusive: bool, inherited_ns: &[(String, String)], out: &mut String) {
    // Namespaces in scope: inherited + this element's declarations.
    let mut scope: Vec<(String, String)> = inherited_ns.to_vec();
    for (k, v) in elem_ns_decls(elem) {
        scope.retain(|(ek, _)| ek != &k);
        scope.push((k, v));
    }
    // Which ns decls to render.
    let mut render_ns: Vec<(String, String)> = Vec::new();
    if exclusive {
        // Exclusive C14N: render only visibly utilized namespaces not already
        // rendered by an ancestor with the same mapping.
        let used_prefixes: Vec<&str> = {
            let mut v = vec![prefix_of(&elem.tag)];
            for (k, _) in &elem.attrs {
                if !k.starts_with("xmlns") {
                    v.push(prefix_of(k));
                }
            }
            v
        };
        for (k, v) in &scope {
            let pfx = if k == "xmlns" { "" } else { &k[6..] };
            if used_prefixes.contains(&pfx) {
                let already = inherited_ns.iter().any(|(ik, iv)| ik == k && iv == v);
                if !already {
                    render_ns.push((k.clone(), v.clone()));
                }
            }
        }
        // Default ns (xmlns="") handling: if element has no prefix and the
        // default in scope differs from inherited, exclusive renders it.
        let has_default = scope.iter().any(|(k, _)| k == "xmlns");
        if prefix_of(&elem.tag).is_empty() && has_default && !render_ns.iter().any(|(k, _)| k == "xmlns") {
            if let Some((k, v)) = scope.iter().find(|(k, _)| k == "xmlns") {
                let already = inherited_ns.iter().any(|(ik, iv)| ik == "xmlns" && iv == v);
                if !already {
                    render_ns.push((k.clone(), v.clone()));
                }
            }
        }
    } else {
        // Inclusive C14N: render all in-scope ns decls not already rendered
        // by an ancestor with identical mapping, sorted (xmlns first, then
        // by prefix).
        for (k, v) in &scope {
            let already = inherited_ns.iter().any(|(ik, iv)| ik == k && iv == v);
            if !already {
                render_ns.push((k.clone(), v.clone()));
            }
        }
    }
    render_ns.sort_by(|a, b| {
        let ord = |k: &str| if k == "xmlns" { String::new() } else { k.to_string() };
        ord(&a.0).cmp(&ord(&b.0))
    });
    out.push('<');
    out.push_str(&elem.tag);
    for (k, v) in &render_ns {
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        out.push_str(&xml_escape(v));
        out.push('"');
    }
    // Attributes sorted lexicographically by (namespace URI, local name);
    // without a resolver this is approximated by full attribute name with
    // xmlns excluded (correct for the flat prefixes IdPs emit).
    let mut attrs: Vec<&(String, String)> = elem
        .attrs
        .iter()
        .filter(|(k, _)| !(k == "xmlns" || k.starts_with("xmlns:")))
        .collect();
    attrs.sort_by(|a, b| a.0.cmp(&b.0));
    for (k, v) in &attrs {
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        out.push_str(&xml_escape(v));
        out.push('"');
    }
    if elem.children.is_empty() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    for child in &elem.children {
        match child {
            XmlNode::Text(t) => out.push_str(&xml_escape(&xml_unescape(t))),
            XmlNode::Elem(e) => canonicalize_into(e, exclusive, &scope, out),
        }
    }
    out.push_str("</");
    out.push_str(&elem.tag);
    out.push('>');
}

fn digest_for_alg(alg_uri: &str, data: &[u8]) -> Result<Vec<u8>, String> {
    use sha2::Digest;
    match alg_uri {
        "http://www.w3.org/2001/04/xmlenc#sha256" | "http://www.w3.org/2001/04/xmldsig-more#sha256" => {
            Ok(sha2::Sha256::digest(data).to_vec())
        }
        // SHA-1: paritas upstream node-saml/xml-crypto (lihat header SECURITY).
        // Lemah terhadap collision; IdP tetap harus dimigrasi ke SHA-256.
        "http://www.w3.org/2000/09/xmldsig#sha1" => Ok(sha1::Sha1::digest(data).to_vec()),
        other => Err(format!("SAML: unsupported digest algorithm {other:?}")),
    }
}

fn rsa_public_from_pem(pem: &str) -> Result<rsa::RsaPublicKey, String> {
    use rsa::pkcs1::DecodeRsaPublicKey as _;
    use rsa::pkcs8::DecodePublicKey;
    // samlCert forms: full PEM, or bare base64 DER (SPKI or PKCS1 body).
    let body: String = pem
        .lines()
        .filter(|l| !l.contains("-----"))
        .collect::<Vec<_>>()
        .join("");
    // `format_x509_certificate` (jalur validate upstream) dapat menempelkan
    // kata label PEM ("BEGINPUBLICKEY" dsb.) ke body karena strip "-----"
    // saja; buang marker tsb. agar base64 murni sebelum decode.
    let body_owned: String = body
        .replace("BEGINCERTIFICATE", "")
        .replace("ENDCERTIFICATE", "")
        .replace("BEGINPUBLICKEY", "")
        .replace("ENDPUBLICKEY", "")
        .replace("BEGINRSAPUBLICKEY", "")
        .replace("ENDRSAPUBLICKEY", "");
    let body = body_owned.trim();
    let der_body: Option<Vec<u8>> = if body.is_empty() {
        None
    } else {
        let mut padded = body.to_string();
        while padded.len() % 4 != 0 {
            padded.push('=');
        }
        b64_decode(&padded)
    };
    if !body.is_empty() {
        if let Some(der) = der_body {
            if let Ok(k) = rsa::RsaPublicKey::from_public_key_der(&der) {
                return Ok(k);
            }
            if let Ok(k) = rsa::RsaPublicKey::from_pkcs1_der(&der) {
                return Ok(k);
            }
        }
    }
    {
        use rsa::pkcs1::DecodeRsaPublicKey as _;
        use rsa::pkcs8::DecodePublicKey as _;
        if let Ok(k) = rsa::RsaPublicKey::from_public_key_pem(pem) {
            return Ok(k);
        }
        // PEM label mismatch (mis. BEGIN PUBLIC KEY yang isinya ditangani
        // jalur body di atas, atau cert SPKI tanpa label benar): coba
        // label-agnostik via body yang sudah ter-strip sebelum gagal total.
        if !body.is_empty() {
            if let Ok(k) = rsa::RsaPublicKey::from_public_key_pem(&format!(
                "-----BEGIN PUBLIC KEY-----\n{body}\n-----END PUBLIC KEY-----"
            )) {
                return Ok(k);
            }
            if let Ok(k) = rsa::RsaPublicKey::from_pkcs1_pem(&format!(
                "-----BEGIN RSA PUBLIC KEY-----\n{body}\n-----END RSA PUBLIC KEY-----"
            )) {
                return Ok(k);
            }
        }
        return rsa::RsaPublicKey::from_pkcs1_pem(pem).map_err(|e| format!("SAML: invalid IdP certificate/key: {e}"));
    }
}

fn rsa_public_from_der(der: &[u8]) -> Result<rsa::RsaPublicKey, String> {
    use rsa::pkcs1::DecodeRsaPublicKey as _;
    use rsa::pkcs8::DecodePublicKey;
    if let Ok(k) = rsa::RsaPublicKey::from_public_key_der(der) {
        return Ok(k);
    }
    rsa::RsaPublicKey::from_pkcs1_der(der).map_err(|e| format!("SAML: invalid embedded public key: {e}"))
}

/// Extract the SPKI (subjectPublicKeyInfo) DER from an X.509 Certificate DER
/// by walking the outer SEQUENCE: Certificate ::= SEQUENCE { tbsCertificate,
/// signatureAlgorithm, signatureValue }; tbsCertificate contains SPKI as its
/// 6th/7th field (after optional [0] version). Handles the overwhelmingly
/// common RSA certs; returns Err otherwise (caller falls back to settings cert).
fn spki_from_x509_cert(cert_der: &[u8]) -> Result<Vec<u8>, String> {
    fn read_len(d: &[u8], i: &mut usize) -> Result<usize, String> {
        if *i >= d.len() {
            return Err("SAML: truncated DER length".into());
        }
        let first = d[*i];
        *i += 1;
        if first < 0x80 {
            return Ok(first as usize);
        }
        let n = (first & 0x7f) as usize;
        if n == 0 || n > 4 || *i + n > d.len() {
            return Err("SAML: bad DER length".into());
        }
        let mut len = 0usize;
        for _ in 0..n {
            len = (len << 8) | d[*i] as usize;
            *i += 1;
        }
        Ok(len)
    }
    fn read_tlv_header(d: &[u8], i: &mut usize) -> Result<(u8, usize, usize), String> {
        // returns (tag, header_len, content_len); *i ends after header.
        if *i >= d.len() {
            return Err("SAML: truncated DER".into());
        }
        let tag = d[*i];
        *i += 1;
        let header_start = *i;
        let len = read_len(d, &mut *i)?;
        Ok((tag, *i - header_start + 1, len))
    }
    let mut i = 0usize;
    let (tag, _, outer_len) = read_tlv_header(cert_der, &mut i)?;
    if tag != 0x30 {
        return Err("SAML: certificate is not a SEQUENCE".into());
    }
    let _ = outer_len;
    let (tbs_tag, _, tbs_len) = read_tlv_header(cert_der, &mut i)?;
    if tbs_tag != 0x30 {
        return Err("SAML: tbsCertificate is not a SEQUENCE".into());
    }
    let tbs_end = i + tbs_len;
    // Walk tbs fields; SPKI is the SEQUENCE following serial/alg/issuer/
    // validity/subject. Optional [0] version comes first when present.
    let mut field_idx = 0usize;
    let mut has_version = false;
    if i < cert_der.len() && cert_der[i] == 0xa0 {
        has_version = true;
        let (_, hlen, clen) = read_tlv_header(cert_der, &mut i)?;
        i += clen;
        let _ = hlen;
    }
    let spki_index = if has_version { 6 } else { 5 }; // 0-based field after version
    while i < tbs_end && i < cert_der.len() {
        let field_start = i;
        let (ftag, _, flen) = read_tlv_header(cert_der, &mut i)?;
        if field_idx == spki_index {
            if ftag != 0x30 {
                return Err("SAML: SPKI field is not a SEQUENCE".into());
            }
            let end = i + flen;
            if end > cert_der.len() {
                return Err("SAML: SPKI truncated".into());
            }
            return Ok(cert_der[field_start..end].to_vec());
        }
        i += flen;
        field_idx += 1;
    }
    Err("SAML: SPKI field not found in certificate".into())
}

fn rsa_verify_pkcs1_sha256(pubkey: &rsa::RsaPublicKey, data: &[u8], sig: &[u8]) -> Result<(), String> {
    use rsa::sha2::Sha256;
    let vk = rsa::pkcs1v15::VerifyingKey::<Sha256>::new(pubkey.clone());
    let signature = rsa::pkcs1v15::Signature::try_from(sig)
        .map_err(|e| format!("SAML signature malformed: {e}"))?;
    rsa::signature::Verifier::verify(&vk, data, &signature)
        .map_err(|e| format!("SAML signature verification failed: {e}"))
}

// Sebangun rsa_verify_pkcs1_sha256: digest SHA-1 atas signed content,
// verify PKCS#1 v1.5 dengan public key IdP (dari samlCert, parser sama).
fn rsa_verify_pkcs1_sha1(pubkey: &rsa::RsaPublicKey, data: &[u8], sig: &[u8]) -> Result<(), String> {
    let vk = rsa::pkcs1v15::VerifyingKey::<sha1::Sha1>::new(pubkey.clone());
    let signature = rsa::pkcs1v15::Signature::try_from(sig)
        .map_err(|e| format!("SAML signature malformed: {e}"))?;
    rsa::signature::Verifier::verify(&vk, data, &signature)
        .map_err(|e| format!("SAML signature verification failed: {e}"))
}

fn verify_signature(
    sig_elem: &XmlElem,
    doc: &XmlElem,
    settings_cert: &str,
    allowed_ref_ids: &[String],
) -> Result<Vec<String>, String> {
    // SignedInfo canonicalization (exclusive/inclusive per SignatureMethod
    // sibling transform list on the Reference).
    let mut signed_infos: Vec<&XmlElem> = Vec::new();
    sig_elem.find_all("SignedInfo", &mut signed_infos);
    let signed_info = signed_infos.first().ok_or_else(|| "SAML: missing SignedInfo".to_string())?;
    let mut sig_values: Vec<&XmlElem> = Vec::new();
    sig_elem.find_all("SignatureValue", &mut sig_values);
    let sig_value = sig_values.first().ok_or_else(|| "SAML: missing SignatureValue".to_string())?;
    let signature = b64_decode(&sig_value.text_content())
        .ok_or_else(|| "SAML: SignatureValue is not base64".to_string())?;

    let mut methods: Vec<&XmlElem> = Vec::new();
    signed_info.find_all("SignatureMethod", &mut methods);
    let method_uri = methods
        .first()
        .and_then(|m| m.attr("Algorithm"))
        .unwrap_or("")
        .to_string();
    // Fail-fast untuk SignatureMethod tak dikenal; pesan values-free
    // (tidak merefleksikan nilai dari XML penyerang).
    match method_uri.as_str() {
        "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256"
        | "http://www.w3.org/2000/09/xmldsig#rsa-sha1" => {}
        _ => return Err("SAML: unsupported SignatureMethod".to_string()),
    }

    // 1) Verify each Reference digest against its referenced element.
    let mut references: Vec<&XmlElem> = Vec::new();
    signed_info.find_all("Reference", &mut references);
    if references.is_empty() {
        return Err("SAML: SignedInfo has no Reference".to_string());
    }
    let mut referenced_ids: Vec<String> = Vec::new();
    for reference in &references {
        let uri = reference.attr("URI").unwrap_or("");
        // Binding (anti signature-wrapping): Reference hanya boleh menunjuk
        // Response root atau Assertion yang profilnya akan dibaca; URI kosong
        // (digest seluruh dokumen) ditolak.
        let ref_id = uri.strip_prefix('#').unwrap_or("");
        if ref_id.is_empty() || !allowed_ref_ids.iter().any(|id| id == ref_id) {
            return Err(format!("SAML: Reference URI {uri:?} is not an allowed Assertion/Response id"));
        }
        referenced_ids.push(ref_id.to_string());
        let target = find_by_id(doc, uri).ok_or_else(|| format!("SAML: Reference URI {uri:?} not found"))?;
        if target.local() != "Assertion" && target.local() != "Response" {
            return Err("SAML: Reference target is not Assertion/Response".to_string());
        }
        let mut dms: Vec<&XmlElem> = Vec::new();
        reference.find_all("DigestMethod", &mut dms);
        let dalg = dms.first().and_then(|m| m.attr("Algorithm")).unwrap_or("");
        let mut dvs: Vec<&XmlElem> = Vec::new();
        reference.find_all("DigestValue", &mut dvs);
        let expected = dvs
            .first()
            .and_then(|d| b64_decode(&d.text_content()))
            .ok_or_else(|| "SAML: missing/invalid DigestValue".to_string())?;
        let exclusive = reference_transforms_exclusive(reference);
        let canonical = canonicalize(target, exclusive, &[]);
        let actual = digest_for_alg(dalg, canonical.as_bytes())?;
        if actual != expected {
            return Err("SAML: Reference digest mismatch".to_string());
        }
    }

    // 2) Verify SignatureValue over canonicalized SignedInfo.
    let exclusive_si = signed_info_transforms_exclusive(signed_info);
    let si_canonical = canonicalize(signed_info, exclusive_si, &[]);
    // Kunci verifikasi SELALU dari samlCert terkonfigurasi — JANGAN PERNAH
    // dari X509Certificate embedded di XML penyerang (bypass autentikasi).
    let pubkey = rsa_public_from_pem(settings_cert)?;
    match method_uri.as_str() {
        "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256" => {
            rsa_verify_pkcs1_sha256(&pubkey, si_canonical.as_bytes(), &signature)?;
            Ok(referenced_ids)
        }
        // Paritas SHA-1 upstream node-saml/xml-crypto (header SECURITY):
        // sama-sama PKCS#1 v1.5, hanya DigestInfo prefix SHA-1 yang beda.
        "http://www.w3.org/2000/09/xmldsig#rsa-sha1" => {
            rsa_verify_pkcs1_sha1(&pubkey, si_canonical.as_bytes(), &signature)?;
            Ok(referenced_ids)
        }
        _ => Err("SAML: unsupported SignatureMethod".to_string()),
    }
}

// ponytail: fungsi lama `pick_verify_key` (embedded certs menang atas
// settings) DIHAPUS — itu bypass autentikasi penuh. Verifikasi selalu
// memakai `samlCert` dari settings admin.
fn find_by_id<'a>(root: &'a XmlElem, uri: &str) -> Option<&'a XmlElem> {
    let id = uri.strip_prefix('#')?;
    fn walk<'a>(e: &'a XmlElem, id: &str) -> Option<&'a XmlElem> {
        if e.attr("ID") == Some(id) {
            return Some(e);
        }
        for c in &e.children {
            if let XmlNode::Elem(child) = c {
                if let Some(found) = walk(child, id) {
                    return Some(found);
                }
            }
        }
        None
    }
    walk(root, id)
}

fn reference_transforms_exclusive(reference: &XmlElem) -> bool {
    let mut trs: Vec<&XmlElem> = Vec::new();
    reference.find_all("Transform", &mut trs);
    trs.iter().any(|t| {
        t.attr("Algorithm")
            .map(|a| a.contains("exc-c14n"))
            .unwrap_or(false)
    })
}

fn signed_info_transforms_exclusive(signed_info: &XmlElem) -> bool {
    // SignedInfo is canonicalized with the method declared for it in most
    // IdPs as exclusive; detect via the first Reference transform as a
    // heuristic, defaulting to exclusive (node-saml/xml-crypto default).
    let mut refs: Vec<&XmlElem> = Vec::new();
    signed_info.find_all("Reference", &mut refs);
    refs.first().map(|r| reference_transforms_exclusive(r)).unwrap_or(true)
}

/// `validateSamlResponse(request, body, expectedRequestId, settings)`:
/// base64-decode → InResponseTo replay check → XMLDSig verification
/// (digest + signature, fail-closed) → expiry/audience → profile build
/// (NameID + Attribute map), shaped like `@node-saml` profile fields that
/// `pickSamlEmail`/`pickSamlDisplayName` consume.
pub async fn validate_saml_response(
    headers: &axum::http::HeaderMap,
    request_url: &str,
    saml_response: &str,
    expected_request_id: &str,
    settings: &Value,
) -> Result<Value, String> {
    let cert_setting = settings_str(settings, "samlCert");
    if cert_setting.trim().is_empty() {
        return Err("IdP X.509 Certificate (samlCert) is missing or not configured".to_string());
    }
    if saml_response.trim().is_empty() {
        return Err("Missing SAMLResponse parameter in assertion POST body".to_string());
    }
    let xml_bytes = b64_decode(saml_response)
        .ok_or_else(|| "SAMLResponse is not valid base64".to_string())?;
    let xml = String::from_utf8_lossy(&xml_bytes).to_string();
    if xml.trim().is_empty() {
        return Err("SAMLResponse decoded to empty XML".to_string());
    }
    if !expected_request_id.trim().is_empty() {
        let in_response_to = extract_attr_value(&xml, "InResponseTo");
        match in_response_to.as_deref() {
            Some(v) if v == expected_request_id => {}
            other => {
                return Err(format!(
                    "InResponseTo mismatch: expected {expected_request_id}, received {}",
                    other.unwrap_or("none")
                ))
            }
        }
    }
    let doc = parse_xml(&xml)?;
    if doc.local() != "Response" {
        return Err(format!("SAML: expected Response root, got <{}>", doc.tag));
    }
    // Locate Assertion(s); verify every Signature found (Response-level and
    // Assertion-level). wantAssertionsSigned=true upstream: an unsigned
    // assertion is a hard failure.
    let mut assertions: Vec<&XmlElem> = Vec::new();
    doc.find_all("Assertion", &mut assertions);
    if assertions.is_empty() {
        return Err("SAML: no Assertion in response".to_string());
    }
    let origin = get_saml_base_url(headers, request_url, settings);
    let cfg = create_saml_instance(settings, &origin);
    let cert_pem = format_x509_certificate(&cert_setting);
    let verify_cert = if cert_pem.is_empty() { cert_setting.clone() } else { cert_pem };

    let mut signatures: Vec<&XmlElem> = Vec::new();
    doc.find_all("Signature", &mut signatures);
    if signatures.is_empty() {
        return Err("SAML: no Signature found (wantAssertionsSigned)".to_string());
    }
    // Anti-wrapping: kumpulkan ID yang benar-benar di-digest oleh signature
    // sah; setiap Assertion wajib dirujuk setidaknya satu signature —
    // assertion yatim (tidak ditandatangani) ditolak.
    let mut allowed_ref_ids: Vec<String> = Vec::new();
    if let Some(id) = doc.attr("ID") {
        allowed_ref_ids.push(id.to_string());
    }
    for a in &assertions {
        if let Some(id) = a.attr("ID") {
            allowed_ref_ids.push(id.to_string());
        }
    }
    let mut covered_ids: Vec<String> = Vec::new();
    for sig in &signatures {
        for id in verify_signature(sig, &doc, &verify_cert, &allowed_ref_ids)? {
            // Signature atas Response root meng-digest seluruh dokumen,
            // termasuk semua Assertion di dalamnya: assertion tsb ter-cover.
            if doc.attr("ID") == Some(&id) {
                for a in &assertions {
                    if let Some(aid) = a.attr("ID") {
                        if !covered_ids.iter().any(|c| c == aid) {
                            covered_ids.push(aid.to_string());
                        }
                    }
                }
            }
            if !covered_ids.contains(&id) {
                covered_ids.push(id);
            }
        }
    }
    for assertion in &assertions {
        match assertion.attr("ID") {
            Some(id) if covered_ids.iter().any(|c| c == id) => {}
            other => {
                return Err(format!(
                    "SAML: Assertion {:?} is not covered by any valid signature",
                    other.unwrap_or("")
                ));
            }
        }
    }
    // Expiry + audience + issuer on every assertion (Conditions wajib).
    let now = now_unix_s();
    let skew = cfg.accepted_clock_skew_ms / 1000;
    for assertion in &assertions {
        // Issuer wajib dan harus sama dengan IdP terkonfigurasi
        // (samlIdpIssuer bila di-set, selain itu samlEntryPoint).
        let expected_issuers: Vec<String> = {
            let explicit = settings_str(settings, "samlIdpIssuer");
            if !explicit.is_empty() {
                vec![explicit]
            } else {
                // Umumnya entityID IdP == origin entryPoint (atau entryPoint
                // penuh): terima keduanya, bukan yang lain.
                let mut v = vec![cfg.entry_point.clone()];
                if let Ok(u) = url::Url::parse(&cfg.entry_point) {
                    let o = u.origin().ascii_serialization();
                    if o != "null" && !v.contains(&o) {
                        v.push(o);
                    }
                }
                v
            }
        };
        let mut issuers: Vec<&XmlElem> = Vec::new();
        assertion.find_all("Issuer", &mut issuers);
        if issuers.is_empty() {
            return Err("SAML: Assertion missing Issuer".to_string());
        }
        if !issuers.iter().any(|i| expected_issuers.iter().any(|e| i.text_content().trim() == e.as_str())) {
            return Err("SAML: Assertion Issuer does not match configured IdP".to_string());
        }
        let mut conds: Vec<&XmlElem> = Vec::new();
        assertion.find_all("Conditions", &mut conds);
        // Conditions WAJIB: tanpa itu assertion tidak pernah kedaluwarsa dan
        // tidak ada AudienceRestriction — tolak fail-closed.
        let Some(conds) = conds.first() else {
            return Err("SAML: Assertion missing Conditions".to_string());
        };
        {
            if let Some(na) = conds.attr("NotOnOrAfter") {
                let exp = parse_saml_instant(na)
                    .ok_or_else(|| "SAML: unparseable NotOnOrAfter".to_string())?;
                if now - skew > exp {
                    return Err("SAML assertion expired (NotOnOrAfter)".to_string());
                }
            }
            if let Some(nb) = conds.attr("NotBefore") {
                let start = parse_saml_instant(nb)
                    .ok_or_else(|| "SAML: unparseable NotBefore".to_string())?;
                if now + skew < start {
                    return Err("SAML assertion not yet valid (NotBefore)".to_string());
                }
            }
            let mut audiences: Vec<&XmlElem> = Vec::new();
            conds.find_all("Audience", &mut audiences);
            if audiences.is_empty()
                || !audiences.iter().any(|a| a.text_content().trim() == cfg.issuer)
            {
                return Err("SAML: AudienceRestriction does not include SP entityID".to_string());
            }
        }
        let mut subjects: Vec<&XmlElem> = Vec::new();
        assertion.find_all("SubjectConfirmationData", &mut subjects);
        if let Some(scd) = subjects.first() {
            if let Some(na) = scd.attr("NotOnOrAfter") {
                let exp = parse_saml_instant(na)
                    .ok_or_else(|| "SAML: unparseable SubjectConfirmationData NotOnOrAfter".to_string())?;
                if now - skew > exp {
                    return Err("SAML: SubjectConfirmationData expired".to_string());
                }
            }
        }
    }
    // Build profile from first assertion: NameID + attributes.
    let assertion = assertions[0];
    let mut profile = serde_json::Map::new();
    let mut name_ids: Vec<&XmlElem> = Vec::new();
    assertion.find_all("NameID", &mut name_ids);
    if let Some(nid) = name_ids.first() {
        profile.insert("nameID".to_string(), Value::String(nid.text_content().trim().to_string()));
        if let Some(fmt) = nid.attr("Format") {
            profile.insert("nameIDFormat".to_string(), Value::String(fmt.to_string()));
        }
    }
    let mut attrs_obj = serde_json::Map::new();
    let mut attr_elems: Vec<&XmlElem> = Vec::new();
    assertion.find_all("Attribute", &mut attr_elems);
    for attr in &attr_elems {
        let name = attr.attr("Name").unwrap_or("").to_string();
        if name.is_empty() {
            continue;
        }
        let mut values: Vec<&XmlElem> = Vec::new();
        attr.find_all("AttributeValue", &mut values);
        let vals: Vec<Value> = values
            .iter()
            .map(|v| Value::String(v.text_content().trim().to_string()))
            .collect();
        let val = if vals.len() == 1 { vals.into_iter().next().unwrap() } else { Value::Array(vals) };
        profile.insert(name.clone(), val.clone());
        attrs_obj.insert(name, val);
    }
    if !attrs_obj.is_empty() {
        profile.insert("attributes".to_string(), Value::Object(attrs_obj));
    }
    Ok(Value::Object(profile))
}

fn extract_attr_value(xml: &str, attr: &str) -> Option<String> {
    // Regex-free equivalent of upstream /InResponseTo=["']([^"']+)["']/i,
    // also bounded to the Response start tag when possible.
    let needle = format!("{attr}=");
    let bytes = xml.as_bytes();
    let lower = xml.to_lowercase();
    let mut search_from = 0usize;
    while let Some(rel) = lower[search_from..].find(&needle.to_lowercase()) {
        let idx = search_from + rel + needle.len();
        if idx < bytes.len() && (bytes[idx] == b'"' || bytes[idx] == b'\'') {
            let q = bytes[idx] as char;
            let rest = &xml[idx + 1..];
            if let Some(end) = rest.find(q) {
                return Some(rest[..end].to_string());
            }
        }
        search_from = search_from + rel + needle.len();
        if search_from >= lower.len() {
            break;
        }
    }
    None
}

/// `generateSamlMetadata(origin, settings)` — SP metadata XML mengikuti
/// template `@node-saml/node-saml` untuk konfigurasi kita (entityID = issuer,
/// ACS URL = `{origin}/api/auth/saml/acs`, binding HTTP-POST, signed
/// AuthnRequests/AuthnResponses bila wantAssertionsSigned).
pub fn generate_saml_metadata(origin: &str, settings: &Value) -> String {
    let cfg = create_saml_instance(settings, origin);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<md:EntityDescriptor xmlns:md="urn:oasis:names:tc:SAML:2.0:metadata" entityID="{issuer}">
  <md:SPSSODescriptor protocolSupportEnumeration="urn:oasis:names:tc:SAML:2.0:protocol" AuthnRequestsSigned="{want_signed}">
    <md:NameIDFormat>urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress</md:NameIDFormat>
    <md:SingleLogoutService Binding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-Redirect" Location="{origin}/api/auth/saml/acs"/>
    <md:AssertionConsumerService Binding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST" Location="{acs}" index="0" isDefault="true"/>
  </md:SPSSODescriptor>
</md:EntityDescriptor>"#,
        issuer = cfg.issuer,
        want_signed = cfg.want_assertions_signed,
        origin = trim_trailing_slashes(origin),
        acs = cfg.callback_url,
    )
}

fn profile_string(profile: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        match profile.get(*key) {
            Some(Value::String(s)) if !s.is_empty() => return Some(s.clone()),
            Some(Value::Array(arr)) => {
                if let Some(Value::String(s)) = arr.first() {
                    if !s.is_empty() {
                        return Some(s.clone());
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// `pickSamlEmail(profile, settings)`.
pub fn pick_saml_email(profile: &Value, settings: &Value) -> String {
    let custom = settings_str(settings, "samlAttributeEmail");
    if !custom.is_empty() {
        if let Some(v) = profile_string(profile, &[&custom]) {
            return v;
        }
    }
    const EMAIL_KEYS: &[&str] = &[
        "email",
        "emailAddress",
        "mail",
        "nameID",
        "nameId",
        "upn",
        "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/emailaddress",
        "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/nameidentifier",
        "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/upn",
    ];
    if let Some(v) = profile_string(profile, EMAIL_KEYS) {
        return v;
    }
    if let Some(attrs) = profile.get("attributes") {
        if let Some(v) = profile_string(attrs, EMAIL_KEYS) {
            return v;
        }
    }
    String::new()
}

/// `pickSamlDisplayName(profile, settings)`.
pub fn pick_saml_display_name(profile: &Value, settings: &Value) -> String {
    let custom = settings_str(settings, "samlAttributeName");
    if !custom.is_empty() {
        if let Some(v) = profile_string(profile, &[&custom]) {
            return v;
        }
    }
    const NAME_KEYS: &[&str] = &[
        "displayName",
        "name",
        "cn",
        "commonName",
        "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/name",
        "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/givenname",
    ];
    if let Some(v) = profile_string(profile, NAME_KEYS) {
        return v;
    }
    let given = profile
        .get("givenName")
        .and_then(Value::as_str)
        .unwrap_or("");
    let surname = profile
        .get("sn")
        .and_then(Value::as_str)
        .or_else(|| profile.get("surname").and_then(Value::as_str))
        .unwrap_or("");
    let combined = format!("{given} {surname}").trim().to_string();
    if !combined.is_empty() {
        return combined;
    }
    pick_saml_email(profile, settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cert_format_and_picks() {
        // Cert acak dengan header/footer + whitespace
        let raw = "-----BEGIN CERTIFICATE-----\nQUJD REVG\nR0hJ\n-----END CERTIFICATE-----";
        let out = format_x509_certificate(raw);
        // JS: strip header/footer (case-insensitive) lalu filter
        // [^A-Za-z0-9+/=] → "QUJDREVGR0hJ" utuh dalam satu baris.
        assert!(out.starts_with("-----BEGIN CERTIFICATE-----\nQUJDREVGR0hJ"), "got: {out:?}");
        assert!(out.ends_with("-----END CERTIFICATE-----"));
        assert_eq!(format_x509_certificate(""), "");
        assert_eq!(format_x509_certificate("   "), "");

        let settings = json!({ "samlAttributeEmail": "mail", "samlAttributeName": "displayName" });
        let profile = json!({ "mail": "x@y.z", "displayName": "X Y" });
        assert_eq!(pick_saml_email(&profile, &settings), "x@y.z");
        assert_eq!(pick_saml_display_name(&profile, &settings), "X Y");

        let profile2 = json!({ "givenName": "Jane", "sn": "Doe" });
        assert_eq!(pick_saml_display_name(&profile2, &json!({})), "Jane Doe");
        let profile3 = json!({ "attributes": { "email": "attr@e.mail" } });
        assert_eq!(pick_saml_email(&profile3, &json!({})), "attr@e.mail");
        assert_eq!(pick_saml_email(&json!({}), &json!({})), "");
    }

    #[test]
    fn deflate_stored_round_trip() {
        for data in [&b""[..], b"a", b"hello world", &vec![b'x'; 70000][..]] {
            let enc = deflate_raw_stored(data);
            assert_eq!(inflate_raw(&enc).unwrap(), data.to_vec());
        }
        // Compressed blocks rejected fail-closed.
        assert!(inflate_raw(&[0x63, 0x60, 0x00, 0x00]).is_none());
    }

    #[test]
    fn authn_request_shape() {
        let settings = json!({
            "samlEntryPoint": "https://idp.example.com/sso",
            "samlIssuer": "urn:9router:sp",
            "samlCert": "QUJD",
        });
        let headers = axum::http::HeaderMap::new();
        // build is async; drive the pure pieces it composes.
        let origin = get_saml_base_url(&headers, "http://localhost:20228/", &settings);
        let cfg = create_saml_instance(&settings, &origin);
        assert_eq!(cfg.callback_url, "http://localhost:20228/api/auth/saml/acs");
        let instant = format_saml_instant(1700000000);
        assert_eq!(instant, "2023-11-14T22:13:20Z");
        assert_eq!(parse_saml_instant("2023-11-14T22:13:20Z"), Some(1700000000));
        assert_eq!(parse_saml_instant("2023-11-14T23:13:20+01:00"), Some(1700000000));
        assert_eq!(parse_saml_instant("garbage"), None);
        let xml = format!(
            r#"<?xml version="1.0"?><samlp:AuthnRequest xmlns:samlp="urn:x" ID="_abc" IssueInstant="{}" AssertionConsumerServiceURL="{}"><saml:Issuer xmlns:saml="urn:y">{}</saml:Issuer></samlp:AuthnRequest>"#,
            instant, cfg.callback_url, cfg.issuer
        );
        let doc = parse_xml(&xml).unwrap();
        assert_eq!(doc.local(), "AuthnRequest");
        assert_eq!(doc.attr("ID"), Some("_abc"));
        assert_eq!(doc.attr("AssertionConsumerServiceURL"), Some("http://localhost:20228/api/auth/saml/acs"));
        let mut issuers: Vec<&XmlElem> = Vec::new();
        doc.find_all("Issuer", &mut issuers);
        assert_eq!(issuers.len(), 1);
        assert_eq!(issuers[0].text_content(), "urn:9router:sp");
        // Redirect binding round-trip: deflate+base64 decodes back.
        let enc = b64_encode(&deflate_raw_stored(xml.as_bytes()));
        assert_eq!(decode_saml_request_param(&enc).unwrap(), xml);
    }

    #[test]
    fn signed_response_validate_and_tamper() {
        use rsa::sha2::{Digest, Sha256};
        // Build a minimal signed Response fixture in-test: sign Assertion digest
        // reference + SignedInfo with a throwaway RSA key; settings cert = its
        // public SPKI. validate must accept, tampered digest must reject.
        let mut rng_bytes = [0u8; 32];
        getrandom::fill(&mut rng_bytes).unwrap();
        struct Rng;
        impl rsa::rand_core::RngCore for Rng {
            fn next_u32(&mut self) -> u32 { let mut b = [0u8; 4]; let _ = self.fill_bytes(&mut b); u32::from_le_bytes(b) }
            fn next_u64(&mut self) -> u64 { let mut b = [0u8; 8]; let _ = self.fill_bytes(&mut b); u64::from_le_bytes(b) }
            fn fill_bytes(&mut self, dest: &mut [u8]) { let _ = getrandom::fill(dest); }
            fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rsa::rand_core::Error> { getrandom::fill(dest).map_err(|_| rsa::rand_core::Error::new(std::io::Error::new(std::io::ErrorKind::Other, "getrandom failed"))) }
        }
        impl rsa::rand_core::CryptoRng for Rng {}
        let mut rng = Rng;
        let private = rsa::RsaPrivateKey::new(&mut rng, 1024).unwrap();
        let public = rsa::RsaPublicKey::from(&private);

        let assertion_xml = r#"<saml:Assertion xmlns:saml="urn:oasis:names:tc:SAML:2.0:assertion" ID="_assert1" Version="2.0" IssueInstant="2023-11-14T22:13:20Z"><saml:Issuer>https://idp.example.com</saml:Issuer><saml:Subject><saml:NameID Format="urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress">user@example.com</saml:NameID></saml:Subject><saml:Conditions NotBefore="2023-11-14T22:00:00Z" NotOnOrAfter="2100-01-01T00:00:00Z"><saml:AudienceRestriction><saml:Audience>urn:9router:sp</saml:Audience></saml:AudienceRestriction></saml:Conditions><saml:AttributeStatement><saml:Attribute Name="email"><saml:AttributeValue>user@example.com</saml:AttributeValue></saml:Attribute></saml:AttributeStatement></saml:Assertion>"#;
        let assertion_doc = parse_xml(assertion_xml).unwrap();
        let canon_assertion = canonicalize(&assertion_doc, true, &[]);
        let digest_b64 = b64_encode(&Sha256::digest(canon_assertion.as_bytes()));

        let signedinfo_xml = format!(
            r##"<ds:SignedInfo xmlns:ds="http://www.w3.org/2000/09/xmldsig#"><ds:CanonicalizationMethod Algorithm="http://www.w3.org/2001/06/xml-c14n11#WithComments"/><ds:SignatureMethod Algorithm="http://www.w3.org/2001/04/xmldsig-more#rsa-sha256"/><ds:Reference URI="#_assert1"><ds:Transforms><ds:Transform Algorithm="http://www.w3.org/2001/10/xml-exc-c14n#"/></ds:Transforms><ds:DigestMethod Algorithm="http://www.w3.org/2001/04/xmlenc#sha256"/><ds:DigestValue>{digest}</ds:DigestValue></ds:Reference></ds:SignedInfo>"##,
            digest = digest_b64
        );
        let si_doc = parse_xml(&signedinfo_xml).unwrap();
        let canon_si = canonicalize(&si_doc, true, &[]);
        // Sign with PKCS1v15-SHA256 via rsa private key sign().
        let hashed = Sha256::digest(canon_si.as_bytes());
        let sig = private.sign(rsa::Pkcs1v15Sign::new::<Sha256>(), &hashed).unwrap();
        let sig_b64 = b64_encode(&sig);

        let response_xml = format!(
            r#"<samlp:Response xmlns:samlp="urn:oasis:names:tc:SAML:2.0:protocol" ID="_resp1" InResponseTo="_req123" IssueInstant="2023-11-14T22:13:20Z"><samlp:Status><samlp:StatusCode Value="urn:oasis:names:tc:SAML:2.0:status:Success"/></samlp:Status><ds:Signature xmlns:ds="http://www.w3.org/2000/09/xmldsig#">{signedinfo}<ds:SignatureValue>{sig}</ds:SignatureValue></ds:Signature>{assertion}</samlp:Response>"#,
            signedinfo = signedinfo_xml, sig = sig_b64, assertion = assertion_xml
        );
        use rsa::pkcs8::der::Encode as _;
        let spki_pem = {
            use rsa::pkcs8::EncodePublicKey as _;
            public.to_public_key_pem(rsa::pkcs8::der::pem::LineEnding::LF).unwrap().to_string()
        };
        let settings = json!({
            "samlEntryPoint": "https://idp.example.com/sso",
            "samlIssuer": "urn:9router:sp",
            "samlCert": spki_pem,
        });
        let b64_resp = b64_encode(response_xml.as_bytes());
        let headers = axum::http::HeaderMap::new();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let profile = rt.block_on(validate_saml_response(&headers, "http://localhost:20228/", &b64_resp, "_req123", &settings)).expect("valid signed response");
        assert_eq!(profile["nameID"], "user@example.com");
        assert_eq!(profile["email"], "user@example.com");
        // InResponseTo mismatch → reject (replay protection).
        assert!(rt.block_on(validate_saml_response(&headers, "http://localhost:20228/", &b64_resp, "_other", &settings)).is_err());
        // Tampered assertion (digest mismatch) → reject.
        let tampered = response_xml.replace("user@example.com</saml:NameID>", "evil@example.com</saml:NameID>");
        let tampered_b64 = b64_encode(tampered.as_bytes());
        assert!(rt.block_on(validate_saml_response(&headers, "http://localhost:20228/", &tampered_b64, "_req123", &settings)).is_err());
        let _ = hex_placeholder();
    }

    #[test]
    fn signed_response_validate_rsa_sha1_and_tamper() {
        use sha1::Digest as _;
        // Mirror signed_response_validate_and_tamper (SHA-256) dengan SHA-1:
        // Reference digest SHA-1 + signature rsa-sha1, kunci uji sekali pakai.
        let mut rng_bytes = [0u8; 32];
        getrandom::fill(&mut rng_bytes).unwrap();
        struct Rng;
        impl rsa::rand_core::RngCore for Rng {
            fn next_u32(&mut self) -> u32 { let mut b = [0u8; 4]; let _ = self.fill_bytes(&mut b); u32::from_le_bytes(b) }
            fn next_u64(&mut self) -> u64 { let mut b = [0u8; 8]; let _ = self.fill_bytes(&mut b); u64::from_le_bytes(b) }
            fn fill_bytes(&mut self, dest: &mut [u8]) { let _ = getrandom::fill(dest); }
            fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rsa::rand_core::Error> { getrandom::fill(dest).map_err(|_| rsa::rand_core::Error::new(std::io::Error::new(std::io::ErrorKind::Other, "getrandom failed"))) }
        }
        impl rsa::rand_core::CryptoRng for Rng {}
        let mut rng = Rng;
        let private = rsa::RsaPrivateKey::new(&mut rng, 1024).unwrap();
        let public = rsa::RsaPublicKey::from(&private);

        // digest_for_alg SHA-1: vektor dikenal SHA1("abc").
        assert_eq!(
            b64_encode(&digest_for_alg("http://www.w3.org/2000/09/xmldsig#sha1", b"abc").unwrap()),
            "qZk+NkcGgWq6PiVxeFDCbJzQ2J0="
        );

        let assertion_xml = r#"<saml:Assertion xmlns:saml="urn:oasis:names:tc:SAML:2.0:assertion" ID="_assert1" Version="2.0" IssueInstant="2023-11-14T22:13:20Z"><saml:Issuer>https://idp.example.com</saml:Issuer><saml:Subject><saml:NameID Format="urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress">user@example.com</saml:NameID></saml:Subject><saml:Conditions NotBefore="2023-11-14T22:00:00Z" NotOnOrAfter="2100-01-01T00:00:00Z"><saml:AudienceRestriction><saml:Audience>urn:9router:sp</saml:Audience></saml:AudienceRestriction></saml:Conditions><saml:AttributeStatement><saml:Attribute Name="email"><saml:AttributeValue>user@example.com</saml:AttributeValue></saml:Attribute></saml:AttributeStatement></saml:Assertion>"#;
        let assertion_doc = parse_xml(assertion_xml).unwrap();
        let canon_assertion = canonicalize(&assertion_doc, true, &[]);
        let digest_b64 = b64_encode(&sha1::Sha1::digest(canon_assertion.as_bytes()));

        let signedinfo_xml = format!(
            r##"<ds:SignedInfo xmlns:ds="http://www.w3.org/2000/09/xmldsig#"><ds:CanonicalizationMethod Algorithm="http://www.w3.org/2001/06/xml-c14n11#WithComments"/><ds:SignatureMethod Algorithm="http://www.w3.org/2000/09/xmldsig#rsa-sha1"/><ds:Reference URI="#_assert1"><ds:Transforms><ds:Transform Algorithm="http://www.w3.org/2001/10/xml-exc-c14n#"/></ds:Transforms><ds:DigestMethod Algorithm="http://www.w3.org/2000/09/xmldsig#sha1"/><ds:DigestValue>{digest}</ds:DigestValue></ds:Reference></ds:SignedInfo>"##,
            digest = digest_b64
        );
        let si_doc = parse_xml(&signedinfo_xml).unwrap();
        let canon_si = canonicalize(&si_doc, true, &[]);
        let hashed = sha1::Sha1::digest(canon_si.as_bytes());
        let sig = private.sign(rsa::Pkcs1v15Sign::new::<sha1::Sha1>(), &hashed).unwrap();
        // Verifikasi langsung lewat fungsi modul; konten tamper ditolak.
        rsa_verify_pkcs1_sha1(&public, canon_si.as_bytes(), &sig).expect("rsa-sha1 verify");
        assert!(rsa_verify_pkcs1_sha1(&public, b"tampered", &sig).is_err());
        let sig_b64 = b64_encode(&sig);

        let response_xml = format!(
            r#"<samlp:Response xmlns:samlp="urn:oasis:names:tc:SAML:2.0:protocol" ID="_resp1" InResponseTo="_req123" IssueInstant="2023-11-14T22:13:20Z"><samlp:Status><samlp:StatusCode Value="urn:oasis:names:tc:SAML:2.0:status:Success"/></samlp:Status><ds:Signature xmlns:ds="http://www.w3.org/2000/09/xmldsig#">{signedinfo}<ds:SignatureValue>{sig}</ds:SignatureValue></ds:Signature>{assertion}</samlp:Response>"#,
            signedinfo = signedinfo_xml, sig = sig_b64, assertion = assertion_xml
        );
        use rsa::pkcs8::der::Encode as _;
        let spki_pem = {
            use rsa::pkcs8::EncodePublicKey as _;
            public.to_public_key_pem(rsa::pkcs8::der::pem::LineEnding::LF).unwrap().to_string()
        };
        let settings = json!({
            "samlEntryPoint": "https://idp.example.com/sso",
            "samlIssuer": "urn:9router:sp",
            "samlCert": spki_pem,
        });
        let b64_resp = b64_encode(response_xml.as_bytes());
        let headers = axum::http::HeaderMap::new();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let profile = rt.block_on(validate_saml_response(&headers, "http://localhost:20228/", &b64_resp, "_req123", &settings)).expect("valid rsa-sha1 signed response");
        assert_eq!(profile["nameID"], "user@example.com");
        assert_eq!(profile["email"], "user@example.com");
        // Tampered assertion (digest mismatch) -> reject.
        let tampered = response_xml.replace("user@example.com</saml:NameID>", "evil@example.com</saml:NameID>");
        let tampered_b64 = b64_encode(tampered.as_bytes());
        assert!(rt.block_on(validate_saml_response(&headers, "http://localhost:20228/", &tampered_b64, "_req123", &settings)).is_err());
    }

    fn hex_placeholder() {}

    #[test]
    fn config_and_metadata() {
        let settings = json!({
            "samlEntryPoint": "https://idp.example.com/sso",
            "samlIssuer": "urn:9router:sp",
            "samlCert": "QUJD",
        });
        assert!(is_saml_configured(&settings));
        assert!(!is_saml_configured(&json!({ "samlCert": "QUJD" })));

        let cfg = create_saml_instance(&settings, "http://localhost:20228/");
        assert_eq!(cfg.entry_point, "https://idp.example.com/sso");
        assert_eq!(cfg.callback_url, "http://localhost:20228/api/auth/saml/acs");
        assert_eq!(cfg.accepted_clock_skew_ms, 60000);
        assert!(cfg.want_assertions_signed);

        let md = generate_saml_metadata("http://localhost:20228", &settings);
        assert!(md.contains("urn:9router:sp"));
        assert!(md.contains("http://localhost:20228/api/auth/saml/acs"));
        assert!(md.contains("AssertionConsumerService"));
    }
}
