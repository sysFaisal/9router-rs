//! Port dari 9router `src/mitm/cert/rootCA.js`.
//!
//! ponytail: generate root CA + leaf cert butuh X.509 signing (asal:
//! `node-forge` RSA-2048 + SHA-256). Crate yang dibutuhkan (`rcgen` atau
//! set `x509-cert`/`pkcs1`) TIDAK ada di `Cargo.toml` dan cache lokal,
//! dan `Cargo.toml` dilarang diedit di slice ini — jadi generate/load/
//! leaf fail-closed dengan pesan persis asal/cache, TIDAK palsu sukses.
//! `is_cert_expired` diimplementasikan penuh via parse PEM/DER manual
//! (UTCTime/GeneralizedTime notAfter) — file rusak/tidak terbaca =
//! expired, sama seperti asal (`catch → true`).
//! SECURITY: private key tidak pernah di-log; fungsi di sini tidak
//! mencetak isi key/cert sama sekali.
//! Upgrade path: tambah `rcgen` ke Cargo.toml (koordinator putuskan),
//! lalu isi `generate_root_ca`/`generate_leaf_cert`/`load_root_ca`.

use std::path::{Path, PathBuf};

pub fn root_ca_key_path() -> PathBuf {
    crate::stub_mitm_paths::mitm_dir().join("rootCA.key")
}

pub fn root_ca_cert_path() -> PathBuf {
    crate::stub_mitm_paths::mitm_dir().join("rootCA.crt")
}

const SEAM_MSG: &str = "X.509 certificate generation unavailable: no rcgen/x509-cert crate in Cargo.toml (coordinator decision required)";

fn pem_to_der(pem: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    let mut b64 = String::new();
    for line in pem.lines() {
        let t = line.trim();
        if t.starts_with("-----") {
            continue;
        }
        b64.push_str(t);
    }
    base64::engine::general_purpose::STANDARD.decode(b64.as_bytes()).ok()
}

// DER minimal: cari field validity.notAfter (tag 0x17 UTCTime / 0x18
// GeneralizedTime) pada Certificate → TBSCertificate → validity.
fn find_not_after_epoch(der: &[u8]) -> Option<i64> {
    // Tampilkan semua kemunculan tag waktu; notAfter adalah yang kedua
    // dalam validity (notBefore lalu notAfter). Ambil kemunculan ke-2.
    let mut times: Vec<i64> = Vec::new();
    let mut i = 0usize;
    while i + 2 < der.len() {
        let tag = der[i];
        if tag == 0x17 || tag == 0x18 {
            let len = der[i + 1] as usize;
            if len > 0 && i + 2 + len <= der.len() {
                if let Ok(s) = std::str::from_utf8(&der[i + 2..i + 2 + len]) {
                    if let Some(epoch) = parse_der_time(tag, s) {
                        times.push(epoch);
                    }
                    i += 2 + len;
                    continue;
                }
            }
        }
        i += 1;
    }
    times.get(1).copied()
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    // Howard Hinnant days_from_civil.
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 } as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn parse_der_time(tag: u8, s: &str) -> Option<i64> {
    // UTCTime: YYMMDDHHMMSSZ (atau ±hhmm) — 2-digit year: <50 → 20xx, else 19xx.
    // GeneralizedTime: YYYYMMDDHHMMSSZ.
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    let (year, rest) = if tag == 0x17 {
        if digits.len() < 12 { return None; }
        let yy: i64 = digits[0..2].parse().ok()?;
        (if yy < 50 { 2000 + yy } else { 1900 + yy }, &digits[2..])
    } else {
        if digits.len() < 14 { return None; }
        (digits[0..4].parse().ok()?, &digits[4..])
    };
    if rest.len() < 10 { return None; }
    let month: u32 = rest[0..2].parse().ok()?;
    let day: u32 = rest[2..4].parse().ok()?;
    let hour: i64 = rest[4..6].parse().ok()?;
    let min: i64 = rest[6..8].parse().ok()?;
    let sec: i64 = rest[8..10].parse().ok()?;
    Some(days_from_civil(year, month, day) * 86400 + hour * 3600 + min * 60 + sec)
}

fn now_epoch() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Expired atau akan kedaluwarsa dalam 30 hari; unreadable → true (asal).
pub fn is_cert_expired(cert_path: &Path) -> bool {
    let Ok(pem) = std::fs::read_to_string(cert_path) else { return true };
    let Some(der) = pem_to_der(&pem) else { return true };
    let Some(not_after) = find_not_after_epoch(&der) else { return true };
    not_after < now_epoch() + 30 * 24 * 60 * 60
}

pub fn cert_not_after_epoch(cert_pem: &str) -> Option<i64> {
    pem_to_der(cert_pem).and_then(|der| find_not_after_epoch(&der))
}

/// Asal: generate atau reuse Root CA valid. ponytail seam: lihat header.
pub fn generate_root_ca() -> Result<(PathBuf, PathBuf), String> {
    let key = root_ca_key_path();
    let cert = root_ca_cert_path();
    if key.exists() && cert.exists() && !is_cert_expired(&cert) {
        crate::stub_mitm_logger::log_msg("✅ Root CA already exists");
        return Ok((key, cert));
    }
    Err(format!("{SEAM_MSG}; paths: {} / {}", key.display(), cert.display()))
}

pub struct LoadedRootCa {
    pub key_pem: String,
    pub cert_pem: String,
}

/// Asal: throw `"Root CA not found. Generate it first."` bila file hilang.
pub fn load_root_ca() -> Result<LoadedRootCa, String> {
    let key = root_ca_key_path();
    let cert = root_ca_cert_path();
    if !key.exists() || !cert.exists() {
        return Err("Root CA not found. Generate it first.".to_string());
    }
    let key_pem = std::fs::read_to_string(&key).map_err(|e| e.to_string())?;
    let cert_pem = std::fs::read_to_string(&cert).map_err(|e| e.to_string())?;
    // SECURITY: isi private key tidak di-log; hanya keberadaan yang dicek.
    Ok(LoadedRootCa { key_pem, cert_pem })
}

/// Asal: RSA-2048 leaf signed by Root CA (SAN domain + wildcard, 1 tahun).
/// ponytail seam: lihat header — fail-closed, jangan palsukan cert.
pub fn generate_leaf_cert(_domain: &str, _root_ca: &LoadedRootCa) -> Result<(String, String), String> {
    Err(SEAM_MSG.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_is_expired() {
        assert!(is_cert_expired(Path::new("/nonexistent-9road/rootCA.crt")));
    }

    #[test]
    fn der_time_parses() {
        // 2030-01-01T00:00:00Z
        let e = parse_der_time(0x18, "20300101000000Z").unwrap();
        assert_eq!(e, days_from_civil(2030, 1, 1) * 86400);
        let u = parse_der_time(0x17, "300101000000Z").unwrap();
        assert_eq!(u, e);
    }
}
