//! Port dari 9router `open-sse/translator/concerns/image.js` — fungsi murni saja.
//! Mapping nama JS->Rust: `encodeDataUri` -> `encode_data_uri`,
//! `parseDataUri` -> `parse_data_uri`, `detectImageMime` -> `detect_image_mime`,
//! `isPrivateIp` -> `is_private_ip`. Konstanta `IMAGE_SIGNATURES` disalin inline
//! dari `open-sse/config/mediaConfig.js` asal (PNG/JPEG/GIF/WEBP+verify RIFF..WEBP/BMP)
//! — jangan port `mediaConfig.rs` utuh; pindahkan ke import config saat file itu
//! diport. Parameter `Option<&str>` mewakili `undefined`/non-string JS.
//!
//! ponytail: `fetchImageAsBase64` + `resolvePinnedIps` SENGAJA tidak diport di slice
//! ini. Ketiganya butuh (a) `mediaConfig` (`MAX_IMAGE_BYTES` 10MB,
//! `FETCH_TIMEOUT_MS` 10000, `BLOCKED_HOSTS` — daftar host yang tidak boleh
//! di-fetch), (b) DNS pinning anti-TOCTOU (`resolvePinnedIps`: resolve sekali,
//! tolak bila ADA record privat/reserved, lalu pin koneksi ke IP tervalidasi
//! lewat undici Agent `lookup` override — lookup kedua bisa rebind ke IP
//! privat), dan (c) stream-read dengan hard byte cap. Membuat versi fetch
//! tanpa DNS pinning adalah lubang SSRF baru, jadi fetch diskip total sampai
//! ada pemilik `open-sse/utils/proxyFetch` atau `mediaConfig`. Upgrade path:
//! port kedua file itu lalu port dua fungsi ini di atasnya (panic-free,
//! fail-closed: gagal resolve / redirect manual / payload bukan gambar -> None).

/// Satu entri `IMAGE_SIGNATURES` (`config/mediaConfig.js` asal).
#[derive(Debug, Clone, Copy)]
pub struct ImageSignature {
    /// `sig` — magic bytes yang dicocokkan.
    pub sig: &'static [u8],
    /// `offset` — posisi sig di buffer (0 kecuali container).
    pub offset: usize,
    /// `mime` — mime type hasil deteksi.
    pub mime: &'static str,
    /// `verifyWebp` — true hanya untuk WEBP (RIFF....WEBP, byte 8..11).
    pub verify_webp: bool,
}

/// `IMAGE_SIGNATURES` (`config/mediaConfig.js` asal) — disalin inline di slice
/// ini; mediaConfig.rs belum diport (lihat header).
pub const IMAGE_SIGNATURES: &[ImageSignature] = &[
    ImageSignature { sig: &[0x89, 0x50, 0x4e, 0x47], offset: 0, mime: "image/png", verify_webp: false },
    ImageSignature { sig: &[0xff, 0xd8, 0xff], offset: 0, mime: "image/jpeg", verify_webp: false },
    ImageSignature { sig: &[0x47, 0x49, 0x46, 0x38], offset: 0, mime: "image/gif", verify_webp: false },
    ImageSignature { sig: &[0x52, 0x49, 0x46, 0x46], offset: 0, mime: "image/webp", verify_webp: true },
    ImageSignature { sig: &[0x42, 0x4d], offset: 0, mime: "image/bmp", verify_webp: false },
];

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
