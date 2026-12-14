//! Port dari 9router `open-sse/utils/awsSigv4.js` (172 baris).
//!
//! Hand-rolled SigV4 pada `sha2`/`hmac` (sudah di Cargo.toml) — sama
//! alasannya dengan asal: setiap request yang ditandatangani adalah satu
//! POST JSON tanpa query string, jadi kanonikalisasi query yang rapuh
//! memang tidak pernah muncul, dan asal menolaknya keras.
//!
//! Mapping nama: `escapeUri -> escape_uri`, `signAwsRequest ->
//! sign_aws_request`, `formatSigningDate -> format_signing_date`,
//! `canonicalPath -> canonical_path`, `canonicalizeHeaders ->
//! canonicalize_headers`, `sha256Hex -> sha256_hex`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `Date` JS -> `DateTime<Utc>` chrono (injeksikan lewat
//!   `SignAwsRequestOptions::date`); asal default `new Date()`.
//! - Error JS (`throw`) -> `Err(String)`.
//! - URL `new URL(url)` -> parser manual hostname/path (tanpa crate
//!   `url`); query string tetap ditolak persis asal.

#![allow(dead_code)]

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

use crate::open_sse_config_aws_constants::AWS_SIGV4;

type HmacSha256 = Hmac<Sha256>;

/// `encodeURIComponent` + escape `!'()*` per RFC 3986 (asal `escapeUri`).
///
/// JS `encodeURIComponent` meninggalkan `A-Z a-z 0-9 - _ . ! ~ * ' ( )`;
/// kecuali `! ' ( ) *` kemudian di-escape oleh replace asal. Byte UTF-8
/// di luar ASCII selalu di-escape.
pub fn escape_uri(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        let unescaped = matches!(
            byte,
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~'
        );
        if unescaped {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `sha256Hex(payload)`.
pub fn sha256_hex(payload: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(payload.as_bytes());
    hex_encode(&hasher.finalize())
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// `hmac(key, data)` — key boleh string (`"AWS4"+secret`) atau bytes
/// (signing key tahap berikutnya).
fn hmac(key: &[u8], data: &str) -> Vec<u8> {
    let mut mac =
        HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

/// `"20150830T123600Z"` dan `"20150830"` — `formatSigningDate(date)` asal.
///
/// JS: `toISOString().replace(/[-:]/g, "").replace(/\.\d{3}/, "")` —
/// milidetik dibuang. chrono `to_rfc3339_opts(SecondsFormat::Secs, true)`
/// memberi bentuk yang sama (`...Z` tanpa fraksi).
pub fn format_signing_date(date: &DateTime<Utc>) -> (String, String) {
    let amz_date = date.format("%Y%m%dT%H%M%SZ").to_string();
    let date_stamp = amz_date[..8].to_string();
    (amz_date, date_stamp)
}

/// `canonicalPath(pathname, doubleEncodePath)` — setiap service kecuali S3
/// meng-escape ulang tiap segmen; model id Bedrock `...v1%3A0` di wire
/// ditandatangani sebagai `...v1%253A0`.
pub fn canonical_path(pathname: &str, double_encode_path: bool) -> String {
    if !double_encode_path {
        return if pathname.is_empty() {
            "/".to_string()
        } else {
            pathname.to_string()
        };
    }
    let source = if pathname.is_empty() { "/" } else { pathname };
    let segments: Vec<String> = source.split('/').map(escape_uri).collect();
    let joined = segments.join("/");
    if joined.is_empty() {
        "/".to_string()
    } else {
        joined
    }
}

/// `canonicalizeHeaders(headers)` — nama lowercase, nilai di-trim dengan
/// whitespace run internal di-collapse ke satu spasi, urut nama; `None`
/// (JS `undefined`/`null`) dibuang.
pub fn canonicalize_headers(
    headers: &[(String, Option<String>)],
) -> (String, String) {
    let mut entries: Vec<(String, String)> = Vec::new();
    for (name, value) in headers {
        if let Some(value) = value {
            entries.push((
                name.to_lowercase(),
                collapse_whitespace(value.trim()),
            ));
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let canonical_headers = entries
        .iter()
        .map(|(name, value)| format!("{name}:{value}\n"))
        .collect::<String>();
    let signed_headers = entries
        .iter()
        .map(|(name, _)| name.as_str())
        .collect::<Vec<_>>()
        .join(";");
    (canonical_headers, signed_headers)
}

fn collapse_whitespace(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut in_run = false;
    for ch in value.chars() {
        if ch.is_whitespace() {
            if !in_run {
                out.push(' ');
                in_run = true;
            }
        } else {
            out.push(ch);
            in_run = false;
        }
    }
    out
}

/// Kredensial SigV4 (`{ accessKeyId, secretAccessKey, sessionToken? }`).
/// Nilai secret tidak pernah di-log di modul ini.
#[derive(Debug, Clone)]
pub struct AwsCredentials {
    pub access_key_id: String,
    pub secret_access_key: String,
    pub session_token: Option<String>,
}

/// Argumen [`sign_aws_request`] (objek opts JS asal).
pub struct SignAwsRequestOptions<'a> {
    pub method: &'a str,
    pub url: &'a str,
    /// Header yang ditandatangani di samping host/x-amz-date wajib.
    pub headers: Vec<(String, String)>,
    pub body: &'a str,
    pub region: &'a str,
    pub service: &'a str,
    pub credentials: &'a AwsCredentials,
    /// Default JS `true`; `false` hanya untuk service gaya S3.
    pub double_encode_path: bool,
    /// Default JS `new Date()`; injeksikan untuk test deterministik.
    pub date: DateTime<Utc>,
}

/// Hasil sign: header yang dikirim (urut sisip JS object) termasuk
/// `Authorization`, `x-amz-date`, dan token sesi bila ada. Duplikat nama
/// lowercase ditimpa seperti assignment object JS — nilai terakhir menang,
/// posisi pertama dipertahankan.
#[derive(Debug, Clone)]
pub struct SignedHeadersResult(pub Vec<(String, String)>);

impl SignedHeadersResult {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    pub fn set(&mut self, name: &str, value: &str) {
        if let Some((_, v)) = self.0.iter_mut().find(|(k, _)| k == name) {
            *v = value.to_string();
        } else {
            self.0.push((name.to_string(), value.to_string()));
        }
    }
}

/// Pecah URL absolut menjadi `(host, pathname, search)` meniru `new URL`
/// untuk kebutuhan signer: `host` = hostname[:port], `pathname` path
/// percent-encoded apa adanya, `search` query string mentah (tanpa `?`).
fn parse_url(url: &str) -> Result<(String, String, String), String> {
    let Some((_, rest)) = url.split_once("://") else {
        return Err(format!("invalid URL {url:?}"));
    };
    let authority_end = rest.find(|c| c == '/' || c == '?' || c == '#').unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    // Userinfo tidak dipakai caller di sini; host JS menyertakan port.
    let host = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or(authority)
        .to_string();
    let after = &rest[authority_end..];
    let (path_and_query, _fragment) = match after.find('#') {
        Some(idx) => (&after[..idx], &after[idx + 1..]),
        None => (after, ""),
    };
    let (pathname, search) = match path_and_query.find('?') {
        Some(idx) => (&path_and_query[..idx], &path_and_query[idx + 1..]),
        None => (path_and_query, ""),
    };
    Ok((host, pathname.to_string(), search.to_string()))
}

/// `signAwsRequest(opts)` — port 1:1. Melempar (Err) bila kredensial tidak
/// lengkap atau URL membawa query string, persis pesan asal.
pub fn sign_aws_request(opts: SignAwsRequestOptions<'_>) -> Result<SignedHeadersResult, String> {
    let credentials = opts.credentials;
    if credentials.access_key_id.is_empty() || credentials.secret_access_key.is_empty() {
        return Err(
            "AWS SigV4 requires both accessKeyId and secretAccessKey".to_string(),
        );
    }

    let (host, pathname, search) = parse_url(opts.url)?;

    // Kanonikalisasi query sengaja TIDAK diimplementasikan (alasan asal:
    // URLSearchParams mempertahankan urutan sisip dan meng-encode spasi
    // sebagai "+"); semua caller menandatangani POST tanpa query.
    if !search.is_empty() {
        return Err(format!(
            "AWS SigV4 signing does not support query strings (got {}). Move the parameters into the request body, or add proper query canonicalisation first.",
            js_json_string(&format!("?{search}"))
        ));
    }

    let (amz_date, date_stamp) = format_signing_date(&opts.date);
    let payload_hash = sha256_hex(opts.body);

    // Himpunan yang ditandatangani selalu berisi host dan x-amz-date; token
    // sesi harus ikut ditandatangani agar kredensial STS/SSO diterima.
    let mut headers_to_sign: Vec<(String, Option<String>)> = opts
        .headers
        .iter()
        .map(|(k, v)| (k.clone(), Some(v.clone())))
        .collect();
    headers_to_sign.push(("host".to_string(), Some(host)));
    headers_to_sign.push((
        AWS_SIGV4.date_header.to_string(),
        Some(amz_date.clone()),
    ));
    if let Some(token) = &credentials.session_token {
        if !token.is_empty() {
            headers_to_sign.push((
                AWS_SIGV4.security_token_header.to_string(),
                Some(token.clone()),
            ));
        }
    }

    let (canonical_headers, signed_headers) = canonicalize_headers(&headers_to_sign);

    let canonical_request = [
        opts.method.to_uppercase(),
        canonical_path(&pathname, opts.double_encode_path),
        String::new(),
        canonical_headers,
        signed_headers.clone(),
        payload_hash,
    ]
    .join("\n");

    let credential_scope = format!(
        "{date_stamp}/{}/{}/{}",
        opts.region, opts.service, AWS_SIGV4.terminator
    );
    let string_to_sign = [
        AWS_SIGV4.algorithm.to_string(),
        amz_date,
        credential_scope.clone(),
        sha256_hex(&canonical_request),
    ]
    .join("\n");

    let signing_key = [date_stamp.as_str(), opts.region, opts.service, AWS_SIGV4.terminator]
        .iter()
        .fold(
            format!("{}{}", AWS_SIGV4.key_prefix, credentials.secret_access_key).into_bytes(),
            |key: Vec<u8>, part: &&str| hmac(&key, part),
        );
    let signature = hex_encode(&hmac(&signing_key, &string_to_sign));

    // Rekonstruksi urutan object JS: `{...headers, host, x-amz-date, token?, Authorization}`.
    let mut result = SignedHeadersResult(Vec::new());
    for (name, _) in &headers_to_sign {
        // Nilai dari entri terakhir untuk nama itu (assignment JS menimpa).
        let value = headers_to_sign
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.clone())
            .unwrap_or_default();
        if result.get(name).is_none() {
            result.set(name, &value);
        }
    }
    result.set(
        "Authorization",
        &format!(
            "{} Credential={}/{}, SignedHeaders={}, Signature={}",
            AWS_SIGV4.algorithm,
            credentials.access_key_id,
            credential_scope,
            signed_headers,
            signature
        ),
    );
    Ok(result)
}

/// `JSON.stringify(str)` untuk pesan error (kutip + escape).
fn js_json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| format!("{value:?}"))
}

/// `Object.fromEntries` kecil untuk pemanggil yang butuh map nama->nilai
/// (urutan sisip hilang; pakai field publik bila urutan penting).
pub fn signed_to_map(result: &SignedHeadersResult) -> BTreeMap<String, String> {
    result.0.iter().cloned().collect()
}

pub fn module_name() -> &'static str {
    "open-sse/utils/awsSigv4.js"
}
