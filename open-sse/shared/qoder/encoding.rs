//! Port 1:1 dari 9router `open-sse/shared/qoder/encoding.js` (55 baris).
//!
//! Mapping nama: `qoderEncodeBody -> qoder_encode_body`.
//! Algoritme: base64 standar → putar sepertiga `[tail][mid][head]` →
//! substitusi alfabet kustom (tabel S2C). Hasil adalah string latin1 dari
//! byte hasil substitusi (semua byte < 128 karena kedua alfabet ASCII).

#![allow(dead_code)]

use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::sync::OnceLock;

const QODER_STD_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const QODER_CUSTOM_ALPHABET: &[u8; 64] =
    b"_doRTgHZBKcGVjlvpC,@aFSx#DPuNJme&i*MzLOEn)sUrthbf%Y^w.(kIQyXqWA!";

/// Tabel `QODER_S2C` asal: std char code -> custom char code (-1 = tak terpetakan).
fn s2c_table() -> &'static [i16; 128] {
    static TABLE: OnceLock<[i16; 128]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [-1i16; 128];
        for i in 0..64 {
            table[QODER_STD_ALPHABET[i] as usize] = QODER_CUSTOM_ALPHABET[i] as i16;
        }
        table[b'=' as usize] = b'$' as i16;
        table
    })
}

/**
 * Encode plaintext bytes/string using Qoder's WAF-bypass scheme.
 * Dipakai dengan `&Encode=1` pada URL agar server mendekode sebaliknya.
 */
pub fn qoder_encode_body(plaintext: &[u8]) -> String {
    let std = STANDARD.encode(plaintext);
    let n = std.len();
    let a = n / 3;
    // [tail][mid][head]
    let rearranged = format!(
        "{}{}{}",
        &std[n - a..],
        &std[a..n - a],
        &std[..a]
    );
    let table = s2c_table();
    let bytes: Vec<u8> = rearranged
        .bytes()
        .map(|c| {
            let idx = c as usize;
            if idx < 128 && table[idx] >= 0 {
                table[idx] as u8
            } else {
                c
            }
        })
        .collect();
    // `out.toString("latin1")` asal — semua byte < 128, jadi String valid.
    String::from_utf8_lossy(&bytes).into_owned()
}

pub fn module_name() -> &'static str {
    "open-sse/shared/qoder/encoding.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_for_test(encoded: &str) -> Vec<u8> {
        // Balikan: substitusi C2S lalu putar balik [tail][mid][head] -> [head][mid][tail].
        let mut c2s = [-1i32; 128];
        for i in 0..64 {
            c2s[QODER_CUSTOM_ALPHABET[i] as usize] = QODER_STD_ALPHABET[i] as i32;
        }
        c2s[b'$' as usize] = b'=' as i32;
        let std: Vec<u8> = encoded
            .bytes()
            .map(|c| {
                let idx = c as usize;
                if idx < 128 && c2s[idx] >= 0 { c2s[idx] as u8 } else { c }
            })
            .collect();
        let n = std.len();
        let a = n / 3;
        // [tail(a)][mid(n-2a)][head(a)] -> [head][mid][tail]
        let mut out = Vec::with_capacity(n);
        out.extend_from_slice(&std[n - a..]);
        out.extend_from_slice(&std[a..n - a]);
        out.extend_from_slice(&std[..a]);
        STANDARD.decode(&out).expect("decode balik")
    }

    #[test]
    fn round_trips_varied_lengths() {
        for plaintext in [
            &b""[..],
            b"a",
            b"ab",
            b"abc",
            b"abcd",
            b"hello qoder world",
            &[0u8, 1, 2, 250, 251, 252, 253, 254, 255],
            &[b'x'; 100],
        ] {
            assert_eq!(decode_for_test(&qoder_encode_body(plaintext)), plaintext);
        }
    }

    #[test]
    fn matches_js_reference_vectors() {
        // Diverifikasi terhadap asal JS (node) saat porting.
        assert_eq!(qoder_encode_body(b""), "");
        assert_eq!(qoder_encode_body(b"a"), "$p$#");
        assert_eq!(qoder_encode_body(b"hello qoder"), "zDxB$Hq&NSWPHFru");
    }
}
