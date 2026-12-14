//! Port dari 9router `open-sse/utils/webCookieAuth.js` (197 baris).
//!
//! Normalisasi input cookie untuk provider web-cookie: menerima apa pun
//! yang dipaste pengguna (bare value, `name=value`, blob DevTools penuh,
//! atau array JSON cookie-editor) dan menghasilkan string header `Cookie`.
//!
//! Mapping nama (camelCase JS -> snake_case Rust):
//! - `stripCookieInputPrefix -> strip_cookie_input_prefix`
//! - `parseJsonCookiesToHeader -> parse_json_cookies_to_header`
//! - `normalizeCookieHeaderInput -> normalize_cookie_header_input`
//! - `normalizeSessionCookieHeader -> normalize_session_cookie_header`
//! - `toPlaywrightCookies -> to_playwright_cookies` (+ struct [`PlaywrightCookie`])
//! - `extractCookieValue -> extract_cookie_value`
//! - `buildGrokCookieHeader -> build_grok_cookie_header`
//! - `normalizeSessionCookieHeaders -> normalize_session_cookie_headers`
//!
//! Kontrak error mengikuti asal:
//! - `parse_json_cookies_to_header` mengembalikan `None` padanan `null`
//!   JS (bukan JSON / parse gagal / bukan array cookie) — pass-through;
//!   `Some(Err(msg))` padanan `throw Error(msg)` dengan pesan verbatim.
//! - `normalize_cookie_header_input` melempar (Err) hanya untuk input
//!   yang mulai `[`/`{` tapi gagal parse sebagai cookie JSON.
//!
//! Regex asal direplikasi sebagai pencarian substring manual (tidak ada
//! crate regex di Cargo.toml; dependency baru dilarang):
//! - `^bearer\s+` / `^cookie:` — prefix case-insensitive manual; `\s+`
//!   diupayakan sebagai satu atau lebih whitespace (bukan hanya spasi).
//! - `(?:^|;\s*)name=([^;\s]+)` di `extractCookieValue` dan
//!   `(?:^|;\s*)name=` di `buildGrokCookieHeader` — `name` di-escape di
//!   asal sebelum masuk RegExp; di sini perbandingan literal persis.
//!
//! Keamanan: nilai cookie mentah tidak pernah masuk log/tracing/error
//! dari modul ini; pesan error hanya memuat indeks entry JSON.

#![allow(dead_code)]

use std::collections::HashSet;

use serde_json::Value as JsonValue;

/// `stripCookieInputPrefix(rawValue)` asal.
///
/// JS: `(rawValue || "").trim()`, lalu buang prefix `bearer\s+`
/// (case-insensitive), lalu prefix `cookie:` (case-insensitive), lalu
/// trim lagi. Input null/undefined menjadi `""`; di Rust pemanggil
/// mengirim `&str` (string kosong untuk absen).
pub fn strip_cookie_input_prefix(raw_value: &str) -> String {
    let trimmed = raw_value.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let without_bearer = strip_bearer_prefix(trimmed);
    strip_cookie_prefix(without_bearer).trim().to_string()
}

/// `^bearer\s+` case-insensitive: `bearer` wajib diikuti satu atau lebih
/// whitespace; tanpa itu tidak di-strip (regex butuh `\s+`).
fn strip_bearer_prefix(s: &str) -> &str {
    let bytes = s.as_bytes();
    if bytes.len() < 7 {
        return s;
    }
    if !bytes[..6].eq_ignore_ascii_case(b"bearer") {
        return s;
    }
    let mut i = 6;
    while i < bytes.len() && is_js_whitespace(bytes[i]) {
        i += 1;
    }
    if i == 6 {
        return s;
    }
    &s[i..]
}

/// `^cookie:` case-insensitive.
fn strip_cookie_prefix(s: &str) -> &str {
    if s.len() < 7 {
        return s;
    }
    let head = &s[..7];
    if head.eq_ignore_ascii_case("cookie:") {
        &s[7..]
    } else {
        s
    }
}

/// JS `\s` = whitespace (tab, LF, VT, FF, CR, space, NBSP, dan kategori
/// spasi Unicode lain). Untuk prefix header ASCII `bearer\s+` /
/// `;\s*`, subset ASCII ini setara untuk input paste cookie praktis;
/// NBSP di tengah prefix sangat tidak mungkin dan akan menghasilkan
/// hasil strip yang sama dengan asal hanya bila byte-nya ASCII.
fn is_js_whitespace(b: u8) -> bool {
    matches!(b, b'\t' | b'\n' | 0x0B | 0x0C | b'\r' | b' ')
}

/// `parseJsonCookiesToHeader(rawValue)` asal.
///
/// - `None` padanan `null`: input kosong, tidak diawali `[`/`{`, JSON
///   parse gagal, atau hasil parse bukan array cookie (termasuk objek
///   tanpa field `cookies` array) — pemanggil pass-through.
/// - `Some(Ok(header))`: header digabung `"; "`, atau `""` untuk array
///   kosong persis asal.
/// - `Some(Err(msg))`: entry bukan object / `name` hilang / `value`
///   bukan string — pesan verbatim asal, indeks entry disertakan.
pub fn parse_json_cookies_to_header(raw_value: &str) -> Option<Result<String, String>> {
    let trimmed = raw_value.trim();
    if trimmed.is_empty() || !(trimmed.starts_with('[') || trimmed.starts_with('{')) {
        return None;
    }
    let parsed: JsonValue = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(_) => return None,
    };
    let arr: Vec<JsonValue> = match &parsed {
        JsonValue::Array(a) => a.clone(),
        _ => match parsed.get("cookies") {
            Some(JsonValue::Array(a)) => a.clone(),
            _ => return None,
        },
    };
    if arr.is_empty() {
        return Some(Ok(String::new()));
    }
    let mut parts: Vec<String> = Vec::with_capacity(arr.len());
    for (i, entry) in arr.iter().enumerate() {
        let Some(obj) = entry.as_object() else {
            return Some(Err(format!(
                "Invalid cookie JSON at index {i}: expected an object"
            )));
        };
        let Some(name) = obj.get("name").and_then(JsonValue::as_str).filter(|n| !n.is_empty()) else {
            return Some(Err(format!(
                "Invalid cookie JSON at index {i}: missing required field 'name'"
            )));
        };
        let Some(value) = obj.get("value").and_then(JsonValue::as_str) else {
            return Some(Err(format!(
                "Invalid cookie JSON at index {i}: missing required field 'value'"
            )));
        };
        parts.push(format!("{name}={value}"));
    }
    Some(Ok(parts.join("; ")))
}

/// `normalizeCookieHeaderInput(rawValue)` asal.
///
/// JS: `String(rawValue ?? "")` lalu strip prefix; bila hasil JSON
/// non-null kembalikan; bila input diawali `[`/`{` tapi bukan cookie JSON
/// valid -> throw pesan verbatim; selain itu kembalikan nilai ter-strip.
pub fn normalize_cookie_header_input(raw_value: &str) -> Result<String, String> {
    let stripped = strip_cookie_input_prefix(raw_value);
    match parse_json_cookies_to_header(&stripped) {
        Some(Ok(header)) => return Ok(header),
        Some(Err(e)) => return Err(e),
        None => {}
    }
    if stripped.starts_with('[') || stripped.starts_with('{') {
        return Err(
            "Invalid cookie JSON: expected an array of cookie objects or an object with a cookies array"
                .to_string(),
        );
    }
    Ok(stripped)
}

/// `normalizeSessionCookieHeader(rawValue, defaultCookieName)` asal.
///
/// JS: strip prefix; kosong -> `""`; hasil JSON non-null dikembalikan;
/// bila memuat `=` dikembalikan apa adanya; selain itu dibungkus
/// `${defaultCookieName}=${stripped}`. Catatan: asal TIDAK melempar pada
/// JSON invalid di sini — `parseJsonCookiesToHeader` mengembalikan null
/// untuk parse gagal sehingga fallback substring berlaku (beda dengan
/// [`normalize_cookie_header_input`]).
pub fn normalize_session_cookie_header(raw_value: &str, default_cookie_name: &str) -> String {
    let stripped = strip_cookie_input_prefix(raw_value);
    if stripped.is_empty() {
        return String::new();
    }
    if let Some(Ok(header)) = parse_json_cookies_to_header(&stripped) {
        return header;
    }
    if stripped.contains('=') {
        return stripped;
    }
    format!("{default_cookie_name}={stripped}")
}

/// `COOKIE_ATTRIBUTE_NAMES` asal: atribut yang muncul di blob mentah tapi
/// bukan pasangan name=value.
const COOKIE_ATTRIBUTE_NAMES: &[&str] = &[
    "path", "domain", "expires", "max-age", "secure", "httponly", "samesite",
];

/// Satu entry `addCookies()` Playwright hasil [`to_playwright_cookies`]
/// (`{ name, value, domain, path, secure }` asal).
#[derive(Debug, Clone, PartialEq)]
pub struct PlaywrightCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
}

/// `toPlaywrightCookies(rawValue, defaultDomain)` asal.
///
/// Persis asal, termasuk inkonsistensi domainnya: `__Host-` memakai
/// domain telanjang (buang SATU titik awal `/^\./` dan DEFAULT domain
/// `defaultDomain` apa adanya — `String(defaultDomain || "")`), sedangkan
/// cookie lain mengembalikan `defaultDomain` mentah (termasuk titik).
/// `domain` disimpan string (bukan Option) persis objek JS asal, yang
/// selalu membawa field `domain` walau undefined.
pub fn to_playwright_cookies(raw_value: &str, default_domain: &str) -> Vec<PlaywrightCookie> {
    let mut entries: Vec<PlaywrightCookie> = Vec::new();
    for part in raw_value.split(';') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some(eq) = trimmed.find('=') else {
            continue;
        };
        if eq == 0 {
            continue;
        }
        let name = trimmed[..eq].trim();
        let value = trimmed[eq + 1..].trim();
        if name.is_empty() || value.is_empty() {
            continue;
        }
        if COOKIE_ATTRIBUTE_NAMES.contains(&name.to_ascii_lowercase().as_str()) {
            continue;
        }
        let bare_domain = default_domain.strip_prefix('.').unwrap_or(default_domain);
        if name.starts_with("__Host-") {
            entries.push(PlaywrightCookie {
                name: name.to_string(),
                value: value.to_string(),
                domain: bare_domain.to_string(),
                path: "/".to_string(),
                secure: true,
            });
        } else {
            entries.push(PlaywrightCookie {
                name: name.to_string(),
                value: value.to_string(),
                domain: default_domain.to_string(),
                path: "/".to_string(),
                secure: true,
            });
        }
    }
    entries
}

/// `extractCookieValue(rawValue, cookieName)` asal — manual setara regex
/// `(?:^|;\s*)<name-escaped>=([^;\s]+)` untuk cabang blob, prefix literal
/// untuk cabang tunggal, selain itu nilai itu sendiri. Regex JS akan
/// menolak loopback di grup pertama yang memenuhi syarat; pencarian ini
/// mengambil kemunculan valid pertama yang sama.
pub fn extract_cookie_value(raw_value: &str, cookie_name: &str) -> String {
    let trimmed = strip_cookie_input_prefix(raw_value);
    if trimmed.is_empty() {
        return String::new();
    }

    if trimmed.contains(';') {
        return extract_blob_value(&trimmed, cookie_name).unwrap_or_default();
    }

    let prefix = format!("{cookie_name}=");
    if let Some(rest) = trimmed.strip_prefix(&prefix) {
        return rest.to_string();
    }
    trimmed
}

/// Cari `name=` di awal string atau setelah `;` + whitespace opsional,
/// lalu ambil value `[^;\s]+` persis asal. Mengembalikan `None` bila
/// tidak ada kecocokan valid.
fn extract_blob_value(text: &str, cookie_name: &str) -> Option<String> {
    let needle = format!("{cookie_name}=");
    let bytes = text.as_bytes();
    let mut search_from = 0usize;
    while search_from < bytes.len() {
        let Some(rel) = text[search_from..].find(&needle) else {
            return None;
        };
        let pos = search_from + rel;
        // Syarat `(?:^|;\s*)`: posisi 0, atau didahului `;` yang diikuti
        // hanya whitespace sampai kemunculan ini.
        let boundary_ok = if pos == 0 {
            true
        } else {
            // mundur melewati whitespace; char sebelum run harus `;`
            let mut i = pos;
            while i > 0 && is_js_whitespace(bytes[i - 1]) {
                i -= 1;
            }
            i > 0 && bytes[i - 1] == b';'
        };
        if boundary_ok {
            let start = pos + needle.len();
            let mut end = start;
            while end < bytes.len() && bytes[end] != b';' && !is_js_whitespace(bytes[end]) {
                end += 1;
            }
            if end > start {
                return Some(text[start..end].to_string());
            }
            // `[^;\s]+` gagal (value kosong/whitespace langsung): regex
            // backtracking hanya bisa lanjut dari `;` berikutnya, bukan
            // dari kemunculan yang sama — lompat melewati needle ini.
        }
        search_from = pos + needle.len();
    }
    None
}

/// `buildGrokCookieHeader(rawValue)` asal.
///
/// Selalu emit `sso=<value>`; `sso-rw`, `cf_clearance`, `__cf_bm`
/// diteruskan hanya bila muncul sebagai pasangan cookie nyata
/// (`(?:^|;\s*)name=` di rawValue mentah persis asal — BUKAN hasil strip,
/// sehingga prefiks `Bearer `/`Cookie: ` ikut terbaca apa adanya oleh
/// regex asal; di sini pencarian manual terhadap raw persis).
/// Blob `sso` telanjang menghasilkan tepat `sso=<value>`.
pub fn build_grok_cookie_header(raw_value: &str) -> String {
    let sso = extract_cookie_value(raw_value, "sso");
    if sso.is_empty() {
        return String::new();
    }

    let mut parts: Vec<String> = vec![format!("sso={sso}")];
    for name in ["sso-rw", "cf_clearance", "__cf_bm"] {
        if has_cookie_pair(raw_value, name) {
            let value = extract_cookie_value(raw_value, name);
            if !value.is_empty() {
                parts.push(format!("{name}={value}"));
            }
        }
    }
    parts.join("; ")
}

/// `(?:^|;\s*)<name>=` test manual terhadap string mentah persis asal
/// (`new RegExp(...).test(rawValue)` — tanpa menangkap value).
fn has_cookie_pair(text: &str, cookie_name: &str) -> bool {
    let needle = format!("{cookie_name}=");
    let bytes = text.as_bytes();
    let mut search_from = 0usize;
    while search_from < bytes.len() {
        let Some(rel) = text[search_from..].find(&needle) else {
            return false;
        };
        let pos = search_from + rel;
        let boundary_ok = if pos == 0 {
            true
        } else {
            let mut i = pos;
            while i > 0 && is_js_whitespace(bytes[i - 1]) {
                i -= 1;
            }
            i > 0 && bytes[i - 1] == b';'
        };
        if boundary_ok {
            return true;
        }
        search_from = pos + needle.len();
    }
    false
}

/// `normalizeSessionCookieHeaders(rawValues, defaultCookieName)` asal:
/// lewati non-string, normalisasi tiap nilai, buang hasil kosong dan
/// duplikat (urutan pertama menang). Di Rust semua elemen `&str` secara
/// konstruksi string; "non-string" di asal tidak bisa direplikasi.
pub fn normalize_session_cookie_headers<'a>(
    raw_values: &[&'a str],
    default_cookie_name: &str,
) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut normalized_headers: Vec<String> = Vec::new();
    for raw_value in raw_values {
        let normalized = normalize_session_cookie_header(raw_value, default_cookie_name);
        if normalized.is_empty() || seen.contains(&normalized) {
            continue;
        }
        seen.insert(normalized.clone());
        normalized_headers.push(normalized);
    }
    normalized_headers
}

pub fn module_name() -> &'static str {
    "open-sse/utils/webCookieAuth.js"
}
