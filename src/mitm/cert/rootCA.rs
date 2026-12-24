//! Port dari 9router `src/mitm/cert/rootCA.js`.
//!
//! Generate memakai `rcgen` 0.14 dengan backend `ring` (RSA fallback ke ECDSA P-256 via `KeyPair::generate`).
//! RSA-2048/sha256WithRSAEncryption setara asal `node-forge`); fallback
//! ECDSA P-384/SHA-384 (`KeyPair::generate`) hanya bila keygen RSA gagal.
//! Leaf ditandatangani issuer yang dibangun dari Root CA ter-parse
//! (`x509-cert`) agar DN issuer persis subject CA.
//! `is_cert_expired` tetap parse DER manual (UTCTime/GeneralizedTime
//! notAfter) — file rusak/tidak terbaca = expired, sama seperti asal
//! (`catch → true`).
//! SECURITY: private key hanya ditulis ke path yang ada; isi key/cert
//! tidak pernah di-log atau dimasukkan ke pesan error.

use std::path::{Path, PathBuf};

use rcgen::{
    date_time_ymd, BasicConstraints, CertificateParams, DistinguishedName, DnType, DnValue,
    ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair, KeyUsagePurpose, PKCS_RSA_SHA256,
};

/// CN Root CA asal (dicari install ke system trust store).
const ROOT_CA_CN: &str = "9Router MITM Root CA";
const ROOT_CA_ORG: &str = "9Router";
/// Validity Root CA asal tidak tercantum di kode ini: pakai 3650 hari (10 tahun).
const ROOT_CA_VALIDITY_DAYS: i64 = 3650;
/// Leaf asal: 1 tahun.
const LEAF_VALIDITY_DAYS: i64 = 365;

pub fn root_ca_key_path() -> PathBuf {
    crate::mitm_paths::mitm_dir().join("rootCA.key")
}

pub fn root_ca_cert_path() -> PathBuf {
    crate::mitm_paths::mitm_dir().join("rootCA.crt")
}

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

fn civil_from_days(z_in: i64) -> (i64, u32, u32) {
    // Howard Hinnant civil_from_days (inverse days_from_civil di atas).
    let z = z_in + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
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

// ---- konfigurasi cert (murni, tanpa filesystem) ----

fn date_from_epoch(epoch: i64) -> (i32, u8, u8) {
    let (y, m, d) = civil_from_days(epoch.div_euclid(86400));
    (y as i32, m as u8, d as u8)
}

/// Set not_before/not_after; backdate 1 hari untuk toleransi jam client.
/// Tipe waktu rcgen (`time::OffsetDateTime`) tidak di-re-export crate dan
/// `time` bukan dependency langsung — jangan dinamai, pakai inferensi.
fn apply_validity(params: &mut CertificateParams, now: i64, days: i64) {
    let (y, m, d) = date_from_epoch(now - 86400);
    params.not_before = date_time_ymd(y, m, d);
    let (y, m, d) = date_from_epoch(now + days * 86400);
    params.not_after = date_time_ymd(y, m, d);
}

fn root_ca_dn() -> DistinguishedName {
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, ROOT_CA_CN);
    dn.push(DnType::OrganizationName, ROOT_CA_ORG);
    dn
}

fn root_ca_params() -> CertificateParams {
    let mut params = CertificateParams::default();
    params.distinguished_name = root_ca_dn();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![
        KeyUsagePurpose::DigitalSignature,
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
    ];
    apply_validity(&mut params, now_epoch(), ROOT_CA_VALIDITY_DAYS);
    params
}

fn labels_valid(d: &str) -> bool {
    // Label pertama boleh "*" (wildcard); label lain alnum+'-' saja.
    if d.is_empty() || d.len() > 253 {
        return false;
    }
    for (i, label) in d.split('.').enumerate() {
        if label.is_empty() || label.len() > 63 {
            return false;
        }
        if label == "*" {
            if i != 0 {
                return false;
            }
            continue;
        }
        let b = label.as_bytes();
        let alnum = |c: u8| c.is_ascii_alphanumeric();
        if !alnum(b[0]) || !alnum(b[b.len() - 1]) {
            return false;
        }
        if !label.bytes().all(|c| alnum(c) || c == b'-') {
            return false;
        }
    }
    true
}

/// SAN leaf setara asal: domain itu sendiri + wildcard satu label kiri
/// ("api.example.com" → "*.example.com"; apex/wildcard tunggal tanpa tambahan).
fn leaf_sans(domain: &str) -> Result<Vec<String>, String> {
    let d = domain
        .trim()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if d.is_empty() {
        return Err("domain kosong".to_string());
    }
    // IP literal: tanpa wildcard (rcgen memetakannya ke SanType::IpAddress).
    if d.parse::<std::net::IpAddr>().is_ok() {
        return Ok(vec![d]);
    }
    if !labels_valid(&d) {
        return Err(format!("domain tidak valid: {d}"));
    }
    if d.starts_with("*.") {
        return Ok(vec![d]);
    }
    let labels: Vec<&str> = d.split('.').collect();
    if labels.len() < 2 {
        return Err(format!("domain harus berisi minimal satu titik: {d}"));
    }
    if labels.len() == 2 {
        return Ok(vec![d]);
    }
    let base = labels[1..].join(".");
    Ok(vec![d, format!("*.{base}")])
}

fn leaf_params(domain: &str) -> Result<CertificateParams, String> {
    let sans = leaf_sans(domain)?;
    let mut params = CertificateParams::new(sans)
        .map_err(|e| format!("parameter SAN tidak valid untuk {domain}: {e}"))?;
    let cn = domain
        .trim()
        .trim_end_matches('.')
        .strip_prefix("*.")
        .unwrap_or_else(|| domain.trim().trim_end_matches('.'))
        .to_string();
    params.distinguished_name = DistinguishedName::new();
    params
        .distinguished_name
        .push(DnType::CommonName, cn);
    params.key_usages = vec![
        KeyUsagePurpose::DigitalSignature,
        KeyUsagePurpose::KeyEncipherment,
    ];
    params
        .extended_key_usages
        .push(ExtendedKeyUsagePurpose::ServerAuth);
    params.use_authority_key_identifier_extension = true;
    apply_validity(&mut params, now_epoch(), LEAF_VALIDITY_DAYS);
    Ok(params)
}

// ---- parse Root CA ter-load menjadi rcgen Issuer ----

fn dn_type_for_oid(oid: &[u8]) -> Option<DnType> {
    // Byte DER OID atribut DN umum (2.5.4.x): a-encoding pendek, match persis.
    match oid {
        [0x55, 0x04, 0x03] => Some(DnType::CommonName),
        [0x55, 0x04, 0x06] => Some(DnType::CountryName),
        [0x55, 0x04, 0x07] => Some(DnType::LocalityName),
        [0x55, 0x04, 0x08] => Some(DnType::StateOrProvinceName),
        [0x55, 0x04, 0x0A] => Some(DnType::OrganizationName),
        [0x55, 0x04, 0x0B] => Some(DnType::OrganizationalUnitName),
        _ => None,
    }
}

fn dn_value_from_any(value: &x509_cert::der::Any) -> Result<DnValue, String> {
    use x509_cert::der::Tagged as _;
    // BMPString/UniversalString dinormalisasi UTF-8 best-effort: byte non-UTF8
    // (mis. UTF-16BE) menghasilkan Err eksplisit di from_utf8 bawah, bukan
    // nilai salah diam-diam. CA buatan modul ini selalu Utf8String → eksak.
    let s = String::from_utf8(value.value().to_vec())
        .map_err(|_| format!("nilai DN bukan UTF-8 (tag {:?})", value.tag()))?;
    Ok(match value.tag() {
        x509_cert::der::Tag::Utf8String => DnValue::Utf8String(s),
        x509_cert::der::Tag::PrintableString => DnValue::PrintableString(
            s.as_str()
                .try_into()
                .map_err(|e: rcgen::Error| format!("nilai DN PrintableString tidak valid: {e}"))?,
        ),
        x509_cert::der::Tag::Ia5String => DnValue::Ia5String(
            s.as_str()
                .try_into()
                .map_err(|e: rcgen::Error| format!("nilai DN IA5String tidak valid: {e}"))?,
        ),
        x509_cert::der::Tag::TeletexString => DnValue::TeletexString(
            s.as_str()
                .try_into()
                .map_err(|e: rcgen::Error| format!("nilai DN TeletexString tidak valid: {e}"))?,
        ),
        other => return Err(format!("tag nilai DN tidak didukung: {other:?}")),
    })
}

fn make_issuer(root_ca: &LoadedRootCa) -> Result<Issuer<'static, KeyPair>, String> {
    use x509_cert::der::DecodePem as _;
    // Issuer::from_ca_cert_pem butuh feature x509-parser rcgen (non-default),
    // jadi parse cert di sini via x509-cert lalu bangun Issuer::new manual
    // dengan DN subject persis cert CA.
    let cert = x509_cert::Certificate::from_pem(root_ca.cert_pem.as_bytes())
        .map_err(|e| format!("Root CA cert tidak bisa diparse: {e}"))?;
    let mut dn = DistinguishedName::new();
    for rdn in &cert.tbs_certificate.subject.0 {
        for atv in rdn.0.iter() {
            let ty = dn_type_for_oid(atv.oid.as_bytes()).ok_or_else(|| {
                format!(
                    "atribut DN OID {:02x?} tidak didukung rcgen",
                    atv.oid.as_bytes()
                )
            })?;
            dn.push(ty, dn_value_from_any(&atv.value)?);
        }
    }
    let key_pair = KeyPair::from_pem(&root_ca.key_pem)
        .map_err(|e| format!("Root CA key tidak bisa diparse: {e}"))?;
    let mut params = CertificateParams::default();
    params.distinguished_name = dn;
    Ok(Issuer::new(params, key_pair))
}

// ---- generate + tulis ----

/// Keypair CA: coba RSA-2048/SHA-256 setara asal; backend `ring` menolak
/// keygen RSA → fallback ECDSA P-384. Label kedua hanya untuk log non-sensitif.
fn generate_ca_keypair() -> Result<(KeyPair, &'static str), String> {
    match KeyPair::generate_for(&PKCS_RSA_SHA256) {
        Ok(kp) => Ok((kp, "RSA-2048/SHA-256")),
        Err(rsa_err) => {
            let kp = KeyPair::generate().map_err(|ec_err| {
                format!("generate CA keypair gagal (RSA: {rsa_err}; EC: {ec_err})")
            })?;
            Ok((kp, "ECDSA P-384/SHA-384 (fallback; RSA tak tersedia di backend ring)"))
        }
    }
}

fn write_pem_files(
    key_path: &Path,
    cert_path: &Path,
    key_pem: &str,
    cert_pem: &str,
) -> Result<(), String> {
    for p in [key_path, cert_path] {
        if let Some(parent) = p.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    format!("buat direktori {} gagal: {e}", parent.display())
                })?;
            }
        }
    }
    // SECURITY: isi PEM tidak pernah dimasukkan ke pesan error/log.
    // ponytail: key dibuat 0600 di unix setelah tulis berhasil; ACL/Windows ACL upgrade path bila diperlukan.
    std::fs::write(key_path, key_pem)
        .map_err(|e| format!("tulis {} gagal: {e}", key_path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(key_path, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::write(cert_path, cert_pem)
        .map_err(|e| format!("tulis {} gagal: {e}", cert_path.display()))?;
    Ok(())
}

/// Asal: generate atau reuse Root CA valid.
pub fn generate_root_ca() -> Result<(PathBuf, PathBuf), String> {
    let key = root_ca_key_path();
    let cert = root_ca_cert_path();
    if key.exists() && cert.exists() && !is_cert_expired(&cert) {
        crate::mitm_logger::log_msg("✅ Root CA already exists");
        return Ok((key, cert));
    }
    let (key_pair, algo) = generate_ca_keypair()?;
    let params = root_ca_params();
    let cert_obj = params
        .self_signed(&key_pair)
        .map_err(|e| format!("sign Root CA gagal: {e}"))?;
    write_pem_files(&key, &cert, &key_pair.serialize_pem(), &cert_obj.pem())?;
    crate::mitm_logger::log_msg(&format!("Root CA generated ({algo})"));
    Ok((key, cert))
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
/// Key leaf mengikuti backend tersedia (ECDSA P-384 di backend `ring`);
/// tanda tangan mengikuti algoritma key Root CA yang ter-load.
pub fn generate_leaf_cert(domain: &str, root_ca: &LoadedRootCa) -> Result<(String, String), String> {
    let params = leaf_params(domain)?;
    let issuer = make_issuer(root_ca)?;
    let leaf_key = KeyPair::generate()
        .map_err(|e| format!("generate leaf keypair untuk {domain} gagal: {e}"))?;
    let cert = params
        .signed_by(&leaf_key, &issuer)
        .map_err(|e| format!("sign leaf cert untuk {domain} gagal: {e}"))?;
    Ok((leaf_key.serialize_pem(), cert.pem()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_is_expired() {
        assert!(is_cert_expired(Path::new("/nonexistent-9router-rs/rootCA.crt")));
    }

    #[test]
    fn der_time_parses() {
        // 2030-01-01T00:00:00Z
        let e = parse_der_time(0x18, "20300101000000Z").unwrap();
        assert_eq!(e, days_from_civil(2030, 1, 1) * 86400);
        let u = parse_der_time(0x17, "300101000000Z").unwrap();
        assert_eq!(u, e);
    }

    #[test]
    fn civil_roundtrip() {
        for (y, m, d) in [(2026, 12, 13u32), (2028, 2, 29), (2036, 12, 10), (1975, 1, 1)] {
            assert_eq!(civil_from_days(days_from_civil(y, m, d)), (y, m, d));
        }
    }

    #[test]
    fn leaf_sans_variants() {
        assert_eq!(
            leaf_sans("api.example.com").unwrap(),
            vec!["api.example.com", "*.example.com"]
        );
        assert_eq!(leaf_sans("example.com").unwrap(), vec!["example.com"]);
        assert_eq!(leaf_sans("*.example.com").unwrap(), vec!["*.example.com"]);
        assert_eq!(
            leaf_sans("a.b.example.com").unwrap(),
            vec!["a.b.example.com", "*.b.example.com"]
        );
        assert_eq!(leaf_sans("127.0.0.1").unwrap(), vec!["127.0.0.1"]);
        assert!(leaf_sans("localhost").is_err());
        assert!(leaf_sans("bad..com").is_err());
        assert!(leaf_sans("").is_err());
        assert!(leaf_sans("a.*.example.com").is_err());
    }

    #[test]
    fn validity_dates_span_exact_days() {
        // Diuji lewat epoch helper (bukan unix_timestamp time crate) dan
        // lewat notAfter leaf nyata di leaf_roundtrip_in_memory.
        let now = days_from_civil(2026, 12, 13) * 86400;
        let (y, m, d) = date_from_epoch(now - 86400);
        assert_eq!(days_from_civil(y as i64, m as u32, d as u32) * 86400, now - 86400);
        let (y, m, d) = date_from_epoch(now + LEAF_VALIDITY_DAYS * 86400);
        assert_eq!(
            days_from_civil(y as i64, m as u32, d as u32) * 86400,
            now + LEAF_VALIDITY_DAYS * 86400
        );
        let (y, m, d) = date_from_epoch(now + ROOT_CA_VALIDITY_DAYS * 86400);
        assert_eq!(
            days_from_civil(y as i64, m as u32, d as u32) * 86400,
            now + ROOT_CA_VALIDITY_DAYS * 86400
        );
    }

    #[test]
    fn root_and_leaf_params_shape() {
        let root = root_ca_params();
        assert!(matches!(root.is_ca, IsCa::Ca(_)));
        assert_eq!(
            root.distinguished_name.get(&DnType::CommonName),
            Some(&DnValue::Utf8String(ROOT_CA_CN.to_string()))
        );
        let leaf = leaf_params("api.example.com").unwrap();
        assert!(matches!(leaf.is_ca, IsCa::NoCa));
        assert_eq!(leaf.subject_alt_names.len(), 2);
        assert_eq!(
            leaf.distinguished_name.get(&DnType::CommonName),
            Some(&DnValue::Utf8String("api.example.com".to_string()))
        );
    }

    #[cfg(unix)]
    #[test]
    fn write_pem_files_restricts_key_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("9router-rs-rootca-test-{}", std::process::id()));
        let key = dir.join("rootCA.key");
        let cert = dir.join("rootCA.crt");
        write_pem_files(&key, &cert, "KEY_FIXTURE", "CERT_FIXTURE").unwrap();
        assert_eq!(std::fs::metadata(&key).unwrap().permissions().mode() & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn leaf_roundtrip_in_memory() {
        // Tanpa filesystem/mitm_dir: CA in-memory lalu leaf ditandatangani.
        let (kp, _algo) = generate_ca_keypair().unwrap();
        let ca = root_ca_params().self_signed(&kp).unwrap();
        let root = LoadedRootCa {
            key_pem: kp.serialize_pem(),
            cert_pem: ca.pem(),
        };
        let (key_pem, cert_pem) = generate_leaf_cert("api.example.com", &root).unwrap();
        assert!(key_pem.starts_with("-----BEGIN PRIVATE KEY-----"));
        assert!(cert_pem.starts_with("-----BEGIN CERTIFICATE-----"));
        let der = pem_to_der(&cert_pem).unwrap();
        assert!(der.windows(15).any(|w| w == b"api.example.com"));
        assert!(der.windows(13).any(|w| w == b"*.example.com"));
        let na = cert_not_after_epoch(&cert_pem).expect("notAfter leaf");
        assert!(na > now_epoch());
        assert!(na < now_epoch() + (LEAF_VALIDITY_DAYS + 1) * 86400);
        assert!(generate_leaf_cert("localhost", &root).is_err());
    }
}
