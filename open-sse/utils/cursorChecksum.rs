//! port dari 9router `open-sse/utils/cursorChecksum.js` — 1:1.
//!
//! ponytail: `crypto.createHash("sha256")` -> `sha2` (sudah di Cargo.toml);
//! UUID v5 (DNS namespace) diimplementasikan manual di atas SHA-1 yang
//! ada di tree (`awsSigv4.rs`) — tanpa crate `uuid` v5. `Intl` timezone ->
//! env `TZ` bila ter-parse, selain itu `UTC` (sama seperti `debugLog.rs`).

#![allow(dead_code)]

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::open_sse_utils_cursor_session::is_encrypted_cursor_secret;

/// `generateHashed64Hex(input, salt = "")` asal.
pub fn generate_hashed64_hex(input: &str, salt: Option<&str>) -> String {
    let salt = salt.unwrap_or("");
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hasher.update(salt.as_bytes());
    hex_encode(&hasher.finalize())
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

/// Namespace DNS UUID v5 (`uuidv5.DNS` asal).
const DNS_NAMESPACE: [u8; 16] = [
    0x6b, 0xa7, 0xb8, 0x10, 0x9d, 0xad, 0x11, 0xd1, 0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8,
];

fn format_uuid(bytes: &[u8]) -> String {
    let hex = hex_encode(bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// `generateSessionId(authToken)` asal: uuidv5(token, DNS).
pub fn generate_session_id(auth_token: &str) -> String {
    let digest = sha1_digest(&[&DNS_NAMESPACE[..], auth_token.as_bytes()].concat());
    let mut bytes = digest[..16].to_vec();
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format_uuid(&bytes)
}

/// SHA-1 murni (tanpa crate baru) — sama dengan implementasi di
/// `awsSigv4.rs` untuk v5 namespace hashing.
fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for block in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[i * 4], block[i * 4 + 1], block[i * 4 + 2], block[i * 4 + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for i in 0..80 {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(w[i]);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

fn random_uuid() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        let fallback = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        bytes = fallback.to_le_bytes();
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format_uuid(&bytes)
}

/// `generateCursorChecksum(machineId)` asal (Jyh cipher).
pub fn generate_cursor_checksum(machine_id: &str) -> String {
    let timestamp = (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
        / 1_000_000) as u64;
    let mut byte_array = [
        ((timestamp >> 40) & 0xFF) as u8,
        ((timestamp >> 32) & 0xFF) as u8,
        ((timestamp >> 24) & 0xFF) as u8,
        ((timestamp >> 16) & 0xFF) as u8,
        ((timestamp >> 8) & 0xFF) as u8,
        (timestamp & 0xFF) as u8,
    ];
    let mut t: u8 = 165;
    for i in 0..byte_array.len() {
        byte_array[i] = ((byte_array[i] ^ t).wrapping_add((i % 256) as u8)) & 0xFF;
        t = byte_array[i];
    }
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut encoded = String::new();
    let mut i = 0;
    while i < byte_array.len() {
        let a = byte_array[i];
        let b = if i + 1 < byte_array.len() { byte_array[i + 1] } else { 0 };
        let c = if i + 2 < byte_array.len() { byte_array[i + 2] } else { 0 };
        encoded.push(ALPHABET[(a >> 2) as usize] as char);
        encoded.push(ALPHABET[(((a & 3) << 4) | (b >> 4)) as usize] as char);
        if i + 1 < byte_array.len() {
            encoded.push(ALPHABET[(((b & 15) << 2) | (c >> 6)) as usize] as char);
        }
        if i + 2 < byte_array.len() {
            encoded.push(ALPHABET[(c & 63) as usize] as char);
        }
        i += 3;
    }
    format!("{}{}", encoded, machine_id)
}

/// `buildCursorHeaders(accessToken, machineId = null, ghostMode = true)` asal.
pub fn build_cursor_headers(
    access_token: &str,
    machine_id: Option<&str>,
    ghost_mode: bool,
) -> Result<Vec<(String, String)>, String> {
    if is_encrypted_cursor_secret(Some(access_token)) {
        return Err(
            "Cursor access token is still encrypted at rest (cursor-safe-storage). Import the decrypted session."
                .to_string(),
        );
    }
    let clean_token = match access_token.split("::").collect::<Vec<_>>().as_slice() {
        parts if parts.len() > 1 => parts[1].to_string(),
        _ => access_token.to_string(),
    };
    let effective_machine_id = machine_id
        .filter(|m| !m.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| generate_hashed64_hex(&clean_token, Some("machineId")));
    let session_id = generate_session_id(&clean_token);
    let client_key = generate_hashed64_hex(&clean_token, None);
    let checksum = generate_cursor_checksum(&effective_machine_id);
    let os = match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "macos",
        _ => "linux",
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "aarch64",
        _ => "x64",
    };
    let timezone = std::env::var("TZ").ok().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| "UTC".to_string());
    let headers: Vec<(String, String)> = vec![
        ("authorization".into(), format!("Bearer {}", clean_token)),
        ("connect-accept-encoding".into(), "gzip".into()),
        ("connect-protocol-version".into(), "1".into()),
        ("content-type".into(), "application/connect+proto".into()),
        ("user-agent".into(), "connect-es/1.6.1".into()),
        ("x-amzn-trace-id".into(), format!("Root={}", random_uuid())),
        ("x-client-key".into(), client_key),
        ("x-cursor-checksum".into(), checksum),
        ("x-cursor-client-version".into(), "3.12.17".into()),
        (
            "x-cursor-client-commit".into(),
            "0fb762053c34788bb7760d5673f8a6d4c8589d50".into(),
        ),
        ("x-cursor-client-type".into(), "ide".into()),
        ("x-cursor-client-os".into(), os.to_string()),
        ("x-cursor-client-arch".into(), arch.to_string()),
        ("x-cursor-client-device-type".into(), "desktop".into()),
        ("x-cursor-config-version".into(), random_uuid()),
        ("x-cursor-timezone".into(), timezone),
        ("x-ghost-mode".into(), if ghost_mode { "true" } else { "false" }.into()),
        ("x-request-id".into(), random_uuid()),
        ("x-session-id".into(), session_id),
    ];
    Ok(headers)
}

pub fn headers_to_map(headers: &[(String, String)]) -> HashMap<String, String> {
    headers.iter().cloned().collect()
}

pub fn module_name() -> &'static str {
    "open-sse/utils/cursorChecksum.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashed_hex_and_checksum_shape() {
        // SHA-256("abc") vektor standar.
        assert_eq!(
            generate_hashed64_hex("abc", None),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let checksum = generate_cursor_checksum("machine-1");
        assert!(checksum.ends_with("machine-1"));
        assert_eq!(checksum.len(), "machine-1".len() + 8);
        let headers = build_cursor_headers("tok", Some("mid"), true).unwrap();
        assert!(headers.iter().any(|(k, v)| k == "authorization" && v == "Bearer tok"));
        assert!(headers.iter().any(|(k, v)| k == "x-cursor-checksum" && v.ends_with("mid")));
    }
}
