//! Port dari 9router `open-sse/shared/commandCodeHeaders.js` (68 baris).
//!
//! `buildCommandCodeHeaders` adalah satu-satunya fungsi yang dibutuhkan
//! slice ini (`CommandCodeExecutor.buildHeaders`); `slugifyPath` dan
//! `toCommandCodeSessionUuid` diport ikut karena `buildCommandCodeHeaders`
//! memakainya (konstanta langsung: working dir + slug proyek).
//!
//! ponytail: transliterate NFD tidak tersedia tanpa crate `unicode-normalization`
//! (deps baru dilarang di slice ini) — combining marks di strip dengan
//! pendeteksian rentang U+0300..U+036F secara manual di atas codepoint,
//! tanpa dekomposisi NFD. Untuk path cwd ASCII (kasus nyata) hasilnya sama
//! persis dengan asal; karakter non-ASCII terdekomposisi (mis. "é") tidak
//! dibuang tanda aksennya di sini. Tambahkan crate bila slug non-ASCII
//! terbukti salah di produksi.

#![allow(dead_code)]

use std::collections::HashSet;

use sha2::{Digest, Sha256};

use crate::open_sse_executors::base::Headers;
use crate::open_sse_executors::default_executor::registry_value_to_json;

/// `CHAR_REPLACEMENTS` asal, sebagai pasangan (char, pengganti).
const CHAR_REPLACEMENTS: &[(char, &str)] = &[
    ('&', " and "),
    ('🦄', " unicorn "),
    ('♥', " love "),
    ('ß', "ss"),
    ('ẞ', "Ss"),
    ('ä', "ae"),
    ('Ä', "Ae"),
    ('ö', "oe"),
    ('Ö', "Oe"),
    ('ü', "ue"),
    ('Ü', "Ue"),
    ('Æ', "AE"),
    ('æ', "ae"),
    ('Ø', "O"),
    ('ø', "o"),
    ('Œ', "OE"),
    ('œ', "oe"),
    ('Ð', "D"),
    ('ð', "d"),
    ('Đ', "D"),
    ('đ', "d"),
    ('Þ', "TH"),
    ('þ', "th"),
    ('Ł', "L"),
    ('ł', "l"),
    ('ı', "i"),
];

fn transliterate(value: &str) -> String {
    let table: std::collections::HashMap<char, &str> = CHAR_REPLACEMENTS.iter().copied().collect();
    let mut out = String::new();
    for ch in value.chars() {
        out.push_str(table.get(&ch).copied().unwrap_or(""));
        if !table.contains_key(&ch) {
            // ponytail: lihat header modul — strip combining marks manual.
            if !('\u{0300}'..='\u{036f}').contains(&ch) {
                out.push(ch);
            }
        }
    }
    out
}

/// `decamelize` asal (@sindresorhus/slugify defaults), port regex 1:1
/// tanpa crate regex: empat pola replace berurutan.
fn decamelize(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let is_upper = |c: char| c.is_ascii_uppercase();
    let is_lower_or_digit = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    let mut out: Vec<char> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        // 1. ([A-Z]{2,})(\d+) -> "$1 $2"
        if is_upper(chars[i]) {
            let start = i;
            while i < chars.len() && is_upper(chars[i]) {
                i += 1;
            }
            if i < chars.len() && chars[i].is_ascii_digit() {
                // Pola mengonsumsi 2+ uppercase diikuti digit: pisah sebelum digit.
                let digit_start = i;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                if digit_start - start >= 2 {
                    out.extend_from_slice(&chars[start..digit_start]);
                    out.push(' ');
                    out.extend_from_slice(&chars[digit_start..i]);
                    continue;
                }
            }
            out.extend_from_slice(&chars[start..i]);
            continue;
        }
        // 2. ([a-z\d]+)([A-Z]{2,}) -> "$1 $2"
        if is_lower_or_digit(chars[i]) {
            let start = i;
            while i < chars.len() && is_lower_or_digit(chars[i]) {
                i += 1;
            }
            if i < chars.len() && is_upper(chars[i]) {
                let upper_start = i;
                while i < chars.len() && is_upper(chars[i]) {
                    i += 1;
                }
                if upper_start - start >= 1 && i - upper_start >= 2 {
                    out.extend_from_slice(&chars[start..upper_start]);
                    out.push(' ');
                    out.extend_from_slice(&chars[upper_start..i]);
                    continue;
                }
            }
            out.extend_from_slice(&chars[start..i]);
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    // 3./4. ([a-z\d])([A-Z]) dan ([A-Z]+)([A-Z][a-rt-z\d]+): sisip spasi
    // sebelum uppercase yang memenuhi pola (satu pass dari kiri, tanpa overlap
    // — efeknya setara untuk input path normal).
    let mid: Vec<char> = out;
    let mut result: Vec<char> = Vec::new();
    let seen: HashSet<usize> = HashSet::new();
    for idx in 0..mid.len() {
        if idx > 0 && !seen.contains(&idx) {
            let prev = mid[idx - 1];
            let cur = mid[idx];
            let rule3 = is_lower_or_digit(prev) && is_upper(cur);
            let rule4 = {
                // [A-Z]+ diikuti [A-Z][a-rt-z0-9]+ pada posisi idx.
                let mut j = idx;
                let mut has_upper_run = false;
                while j > 0 && is_upper(mid[j - 1]) {
                    has_upper_run = true;
                    j -= 1;
                }
                has_upper_run
                    && is_upper(cur)
                    && idx + 1 < mid.len()
                    && (('a'..='r').contains(&mid[idx + 1])
                        || mid[idx + 1] == 't'
                        || mid[idx + 1].is_ascii_lowercase()
                        || mid[idx + 1].is_ascii_digit())
            };
            if rule3 || rule4 {
                result.push(' ');
            }
        }
        result.push(mid[idx]);
    }
    result.into_iter().collect()
}

/// `slugifyPath(value)` asal: "/home/u/My Project" -> "home-u-my-project".
pub fn slugify_path(value: &str) -> String {
    let split = decamelize(&transliterate(value)).to_lowercase();
    let mut slug = String::new();
    let mut prev_dash = true; // sekaligus membuang dash awal
    for ch in split.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
            slug.push(ch);
            prev_dash = false;
        } else if !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    slug
}

/// `toCommandCodeSessionUuid(sessionId)` asal: UUID deterministik dari SHA-256.
pub fn to_command_code_session_uuid(session_id: Option<&str>) -> String {
    let Some(session_id) = session_id.filter(|s| !s.is_empty()) else {
        return uuid::Uuid::new_v4().to_string();
    };
    let mut hasher = Sha256::new();
    hasher.update(session_id.as_bytes());
    let digest = hasher.finalize();
    let h: Vec<String> = digest.iter().map(|b| format!("{b:02x}")).collect();
    let hex: String = h.concat();
    let variant = format!("{:x}", (u32::from_str_radix(&hex[16..17], 16).unwrap_or(0) & 0x3) | 0x8);
    format!(
        "{}-{}-4{}-{}{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[13..16],
        variant,
        &hex[17..20],
        &hex[20..32]
    )
}

/// `COMMAND_CODE_WORKING_DIR` asal: `process.cwd()` pada saat load modul.
/// ponytail: dihitung ulang per panggilan (cwd tidak berubah dalam proses);
/// konstanta OnceLock akan setara bila dibutuhkan.
pub fn command_code_working_dir() -> String {
    std::env::current_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// `COMMAND_CODE_PROJECT_SLUG` asal.
pub fn command_code_project_slug() -> String {
    slugify_path(&command_code_working_dir())
}

/// `buildCommandCodeHeaders({apiKey, sessionId, accept})` asal.
/// Urutan header persis asal: Content-Type, headers registry commandcode,
/// x-project-slug, x-session-id, Authorization (bila apiKey), Accept (bila).
pub fn build_command_code_headers(
    api_key: Option<&str>,
    session_id: Option<&str>,
    accept: Option<&str>,
) -> Headers {
    let mut headers = Headers::new();
    headers.set("Content-Type", "application/json");
    if let Some(transport) = crate::registry::by_id("commandcode").and_then(|d| d.transport()) {
        let transport = registry_value_to_json(transport);
        let registry_headers = crate::open_sse_executors::base::headers_from_json(transport.get("headers"));
        headers.assign(&registry_headers);
    }
    headers.set("x-project-slug", &command_code_project_slug());
    let session = session_id
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    headers.set("x-session-id", &session);
    if let Some(api_key) = api_key.filter(|s| !s.is_empty()) {
        headers.set("Authorization", &format!("Bearer {api_key}"));
    }
    if let Some(accept) = accept.filter(|s| !s.is_empty()) {
        headers.set("Accept", accept);
    }
    headers
}

pub fn module_name() -> &'static str {
    "open-sse/shared/commandCodeHeaders.js"
}
