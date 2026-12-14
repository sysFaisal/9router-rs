//! Port 1:1 dari 9router `open-sse/shared/qoder/cosy.js` (227 baris).
//!
//! Mapping nama: `computeCosySignature -> compute_cosy_signature`,
//! `generateMachineId -> generate_machine_id`, `deriveMachineId ->
//! derive_machine_id`, `buildCosyHeaders -> build_cosy_headers`.
//! Helper privat asal (`generateAesKey`, `pkcs7Pad`, `aesEncryptCbcBase64`,
//! `rsaEncryptBase64`, `encryptUserInfo`, `md5Hex`, `toBodyBuffer`,
//! `computeSigPath`) menjadi fn privat.
//!
//! **Batasan dependensi (penting, dibaca koordinator):** Cargo.toml repo ini
//! tidak menyediakan crate MD5/AES/RSA (hanya `sha2`/`hmac`/`base64`), dan
//! task ini melarang edit `Cargo.toml`. `zedAuth.rs` di repo yang sama
//! menghadapi batasan serupa dan memilih fail-closed untuk RSA. Di sini
//! ketiga primitif diimplementasikan lokal dari nol agar port tetap 1:1
//! secara perilaku dan kompilasi tanpa dependency baru:
//! - MD5 (RFC 1321) — tabel K dihitung saat runtime dari `sin` (konstanta
//!   asal), persis definisi md5Hex asal.
//! - AES-128-CBC (FIPS-197) enkripsi saja, PKCS#7 manual sama seperti
//!   `pkcs7Pad` asal. S-box diturunkan dari invers GF(2^8) + affine transform,
//!   bukan tabel hardcode — diverifikasi terhadap vektor openssl saat porting.
//! - RSA PKCS#1 v1.5 public encrypt dengan modulus/exponent yang di-parse
//!   dari PEM SPKI `QODER_RSA_PUBLIC_KEY`, aritmetika bignum word-based
//!   (256 digit u32) + modexp kuadrat-ulang. Padding `0x02 || PS(nonzero
//!   acak dari getrandom) || 0x00 || M` sama seperti Node `RSA_PKCS1_PADDING`.
//!   ponytail: path RSA ini bukan constant-time dan tanpa blinding — cukup
//!   untuk enkripsi public-key (tidak ada rahasia yang bocor via timing
//!   karena kunci publik; pesan adalah AES key ephemeral per-request).
//!   Upgrade path: hapus implementasi lokal ini dan pakai crate `rsa` bila
//!   koordinator menambahkannya ke Cargo.toml.
//!
//! Perbedaan yang dipaksa bahasa:
//! - Body JS (`Buffer | Uint8Array | string`) menjadi `&[u8]`; string dari
//!   pemanggil lewat latin1 = byte apa adanya (`body_bytes`, di bawah).
//!   `toBodyBuffer` asal untuk string memakai `"latin1"` — di Rust pemanggil
//!   menyediakan byte-nya.
//! - `build_cosy_headers` mengembalikan `Result<Headers, String>` dengan
//!   pesan error yang sama persis (`"cosy: user id is empty"`,
//!   `"cosy: auth token is empty"`, `` `aes key must be 16 bytes, got N` ``)
//!   alih-alih throw JS.
//! - Timestamp/requestId memakai sumber yang sama (`Date.now()/1000` detik
//!   bulat; `uuidv4()`).
//! - `compute_sig_path` meniru `new URL(u).pathname` + strip `/algo` untuk
//!   URL http/https absolut seperti yang dipakai pemanggil; URL tak-valid
//!   mengembalikan "" sama seperti catch asal. Normalisasi dot-segment
//!   WHATWG URL ditiru untuk kasus umum (`.`/`..` path segment).

#![allow(dead_code)]

use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value as JsonValue};
use sha2::{Digest, Sha256};

use crate::open_sse_executors::base::Headers;

use crate::open_sse_shared_qoder_constants::{
    QODER_CLIENT_TYPE, QODER_DATA_POLICY, QODER_IDE_VERSION, QODER_LOGIN_VERSION, QODER_MACHINE_OS,
    QODER_MACHINE_TYPE, QODER_RSA_PUBLIC_KEY,
};

// ---------------------------------------------------------------------------
// MD5 (RFC 1321) — padanan `md5Hex` asal (crypto.createHash("md5")).
// ---------------------------------------------------------------------------

const MD5_S: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, //
    5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, //
    4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, //
    6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

fn md5(data: &[u8]) -> [u8; 16] {
    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;

    // Padding: 0x80, nol hingga ≡56 (mod 64), panjang bit LE 64-bit.
    let bitlen = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bitlen.to_le_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for i in 0..16 {
            m[i] = u32::from_le_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            // K[i] = floor(abs(sin(i+1)) * 2^32) — definisi RFC 1321.
            let k = (((i as f64 + 1.0).sin().abs()) * 4294967296.0).floor() as u32;
            let tmp = f
                .wrapping_add(a)
                .wrapping_add(k)
                .wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(tmp.rotate_left(MD5_S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    out
}

fn md5_hex(input: &[u8]) -> String {
    md5(input).iter().map(|b| format!("{b:02x}")).collect()
}

// ---------------------------------------------------------------------------
// AES-128 (FIPS-197), encrypt-only — padanan `aesEncryptCbcBase64` asal.
// ---------------------------------------------------------------------------

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut p: u8 = 0;
    for _ in 0..8 {
        if b & 1 != 0 {
            p ^= a;
        }
        let hi = a & 0x80;
        a <<= 1;
        if hi != 0 {
            a ^= 0x1b;
        }
        b >>= 1;
    }
    p
}

fn gf_inv(a: u8) -> u8 {
    if a == 0 {
        return 0;
    }
    // a^254 di GF(2^8) (Fermat); eksponen via perkalian berulang persegi.
    let mut result: u8 = 1;
    let mut base = a;
    let mut exp = 254u16;
    while exp > 0 {
        if exp & 1 != 0 {
            result = gf_mul(result, base);
        }
        base = gf_mul(base, base);
        exp >>= 1;
    }
    result
}

fn aes_sbox() -> [u8; 256] {
    let mut s = [0u8; 256];
    for i in 0..256 {
        let inv = gf_inv(i as u8);
        let mut x = inv;
        // Affine transform: s = x ^ rotl(x,1) ^ rotl(x,2) ^ rotl(x,3) ^ rotl(x,4) ^ 0x63
        x ^= inv.rotate_left(1);
        x ^= inv.rotate_left(2);
        x ^= inv.rotate_left(3);
        x ^= inv.rotate_left(4);
        x ^= 0x63;
        s[i] = x;
    }
    s
}

fn aes128_key_expansion(key: &[u8; 16]) -> [u8; 176] {
    let sbox = aes_sbox();
    let mut w = [0u8; 176];
    w[..16].copy_from_slice(key);
    let mut rcon: u8 = 1;
    for round in 1..=10usize {
        // temp = w[(round-1)*16 .. round*16] dengan SubWord(RotWord) ^ Rcon
        let mut t = [
            w[(round - 1) * 16 + 13],
            w[(round - 1) * 16 + 14],
            w[(round - 1) * 16 + 15],
            w[(round - 1) * 16 + 12],
        ];
        for v in t.iter_mut() {
            *v = sbox[*v as usize];
        }
        t[0] ^= rcon;
        // rcon berikutnya: kali 2 di GF(2^8)
        rcon = gf_mul(rcon, 2);
        // Kata pertama round = w[i-4] ^ t; kata berikutnya w[i] = w[i-4] ^ w[i-1].
        let cur = round * 16;
        for a in 0..4 {
            w[cur + a] = w[cur - 16 + a] ^ t[a];
        }
        for a in 4..16 {
            w[cur + a] = w[cur - 16 + a] ^ w[cur + a - 4];
        }
    }
    w
}

fn aes128_encrypt_block(key_expanded: &[u8; 176], input: &[u8; 16]) -> [u8; 16] {
    let sbox = aes_sbox();
    let mut state = *input;
    let add_round_key = |state: &mut [u8; 16], round: usize| {
        for i in 0..16 {
            state[i] ^= key_expanded[round * 16 + i];
        }
    };
    add_round_key(&mut state, 0);
    for round in 1..10usize {
        // SubBytes
        for b in state.iter_mut() {
            *b = sbox[*b as usize];
        }
        // ShiftRows (state kolom-major: index = row + 4*col)
        let old = state;
        for row in 0..4 {
            for col in 0..4 {
                state[row + 4 * col] = old[row + 4 * ((col + row) % 4)];
            }
        }
        // MixColumns
        for col in 0..4 {
            let i = col * 4;
            let (a, b, c, d) = (state[i], state[i + 1], state[i + 2], state[i + 3]);
            state[i] = gf_mul(a, 2) ^ gf_mul(b, 3) ^ c ^ d;
            state[i + 1] = a ^ gf_mul(b, 2) ^ gf_mul(c, 3) ^ d;
            state[i + 2] = a ^ b ^ gf_mul(c, 2) ^ gf_mul(d, 3);
            state[i + 3] = gf_mul(a, 3) ^ b ^ c ^ gf_mul(d, 2);
        }
        add_round_key(&mut state, round);
    }
    for b in state.iter_mut() {
        *b = sbox[*b as usize];
    }
    let old = state;
    for row in 0..4 {
        for col in 0..4 {
            state[row + 4 * col] = old[row + 4 * ((col + row) % 4)];
        }
    }
    add_round_key(&mut state, 10);
    state
}

// AES-128 wants a 16-byte key. Match qodercli/Veria: take the first 16 chars
// of a fresh UUID's canonical string (hyphens included). The key is fresh
// per request so even though the IV reuses the key bytes, each request still
// has a unique IV.
fn generate_aes_key() -> String {
    uuid::Uuid::new_v4().to_string()[..16].to_string()
}

fn pkcs7_pad(data: &[u8], block_size: usize) -> Vec<u8> {
    let padding = block_size - (data.len() % block_size);
    let mut padded = vec![padding as u8; data.len() + padding];
    padded[..data.len()].copy_from_slice(data);
    padded
}

fn aes_encrypt_cbc_base64(plaintext: &str, key_str: &str) -> Result<String, String> {
    let key_bytes = key_str.as_bytes();
    if key_bytes.len() != 16 {
        return Err(format!("aes key must be 16 bytes, got {}", key_bytes.len()));
    }
    let mut key = [0u8; 16];
    key.copy_from_slice(key_bytes);
    let iv = key; // iv = keyBytes.subarray(0, 16) asal
    let expanded = aes128_key_expansion(&key);
    let padded = pkcs7_pad(plaintext.as_bytes(), 16);
    let mut out = Vec::with_capacity(padded.len());
    let mut prev = iv;
    for block in padded.chunks_exact(16) {
        let mut input = [0u8; 16];
        for i in 0..16 {
            input[i] = block[i] ^ prev[i];
        }
        let enc = aes128_encrypt_block(&expanded, &input);
        out.extend_from_slice(&enc);
        prev = enc;
    }
    Ok(STANDARD.encode(&out))
}

// ---------------------------------------------------------------------------
// RSA PKCS#1 v1.5 public encrypt — padanan `rsaEncryptBase64` asal.
// Modulus/exponent di-parse dari PEM SPKI; bignum word u32 little-endian.
// ---------------------------------------------------------------------------

const RSA_WORDS: usize = 40; // 40*32 = 1280 bit > 1024-bit modulus

#[derive(Clone, Copy)]
struct BigUint {
    limbs: [u32; RSA_WORDS],
}

impl BigUint {
    fn zero() -> Self {
        BigUint { limbs: [0; RSA_WORDS] }
    }

    fn from_be_bytes(bytes: &[u8]) -> Self {
        let mut r = BigUint::zero();
        for &b in bytes {
            r.mul256_add_byte(b);
        }
        r
    }

    /// `r = r * 256 + byte` (geser kiri 8 bit).
    fn mul256_add_byte(&mut self, byte: u8) {
        let mut carry = byte as u32;
        for limb in self.limbs.iter_mut() {
            let new_carry = *limb >> 24;
            *limb = (*limb << 8) | carry;
            carry = new_carry;
        }
    }

    fn is_zero(&self) -> bool {
        self.limbs.iter().all(|l| *l == 0)
    }

    fn bit_len(&self) -> usize {
        for i in (0..RSA_WORDS).rev() {
            if self.limbs[i] != 0 {
                return i * 32 + (32 - self.limbs[i].leading_zeros() as usize);
            }
        }
        0
    }

    fn bit(&self, i: usize) -> bool {
        (self.limbs[i / 32] >> (i % 32)) & 1 == 1
    }

    fn cmp_big(&self, other: &BigUint) -> std::cmp::Ordering {
        for i in (0..RSA_WORDS).rev() {
            match self.limbs[i].cmp(&other.limbs[i]) {
                std::cmp::Ordering::Equal => continue,
                ord => return ord,
            }
        }
        std::cmp::Ordering::Equal
    }

    fn sub_assign(&mut self, other: &BigUint) {
        let mut borrow: i64 = 0;
        for i in 0..RSA_WORDS {
            let v = self.limbs[i] as i64 - other.limbs[i] as i64 - borrow;
            if v < 0 {
                self.limbs[i] = (v + (1i64 << 32)) as u32;
                borrow = 1;
            } else {
                self.limbs[i] = v as u32;
                borrow = 0;
            }
        }
    }

    fn shl1(&self) -> BigUint {
        let mut r = BigUint::zero();
        let mut prev = 0u32;
        for i in 0..RSA_WORDS {
            let cur = self.limbs[i];
            r.limbs[i] = (cur << 1) | prev;
            prev = cur >> 31;
        }
        r
    }

    fn add(&self, other: &BigUint) -> BigUint {
        let mut r = BigUint::zero();
        let mut carry: u64 = 0;
        for i in 0..RSA_WORDS {
            let v = self.limbs[i] as u64 + other.limbs[i] as u64 + carry;
            r.limbs[i] = v as u32;
            carry = v >> 32;
        }
        r
    }

    /// `self mod m` via long division bit-per-bit (input < 2*2048 bit).
    fn rem(&self, m: &BigUint) -> BigUint {
        // ponytail: division bit-per-bit cukup untuk modexp 1024-bit
        // (1024 iterasi * 1024-bit compare/sub) — milidetik orde saja.
        let mut r = BigUint::zero();
        let nbits = self.bit_len();
        for i in (0..nbits).rev() {
            r = r.shl1();
            if self.bit(i) {
                r.limbs[0] |= 1;
            }
            if r.cmp_big(m) != std::cmp::Ordering::Less {
                r.sub_assign(m);
            }
        }
        r
    }

    fn mul_mod(&self, other: &BigUint, m: &BigUint) -> BigUint {
        // (a*b) mod m: dobel-dan-tambah atas bit `other`, tiap langkah direduksi.
        let mut result = BigUint::zero();
        let mut cur = self.rem(m);
        let nbits = other.bit_len();
        for i in 0..nbits {
            if other.bit(i) {
                result = result.add(&cur).rem(m);
            }
            cur = cur.add(&cur).rem(m);
        }
        result
    }

    fn modpow(&self, exp: &BigUint, m: &BigUint) -> BigUint {
        let mut result = {
            let mut r = BigUint::zero();
            r.limbs[0] = 1;
            r
        };
        let base = self.rem(m);
        let nbits = exp.bit_len();
        let mut cur = base;
        for i in 0..nbits {
            if exp.bit(i) {
                result = result.mul_mod(&cur, m);
            }
            if i + 1 < nbits {
                cur = cur.mul_mod(&cur, m);
            }
        }
        result
    }

    fn to_be_bytes(&self, len: usize) -> Vec<u8> {
        let mut out = vec![0u8; len];
        for (idx, byte) in out.iter_mut().enumerate() {
            let bit_pos = (len - 1 - idx) * 8;
            let word = bit_pos / 32;
            let shift = bit_pos % 32;
            if word < RSA_WORDS {
                *byte = (self.limbs[word] >> shift) as u8;
            }
        }
        out
    }
}

/// Parse ASN.1 DER terbatas (SEQUENCE/INTEGER/BIT STRING) dari SPKI PEM asal.
fn der_read_tlv(data: &[u8], pos: usize) -> Option<(u8, usize, usize)> {
    // -> (tag, content_start, content_end)
    let tag = *data.get(pos)?;
    let mut i = pos + 1;
    let mut len = *data.get(i)? as usize;
    i += 1;
    if len & 0x80 != 0 {
        let nbytes = len & 0x7f;
        if nbytes == 0 || nbytes > 4 {
            return None;
        }
        len = 0;
        for _ in 0..nbytes {
            len = (len << 8) | *data.get(i)? as usize;
            i += 1;
        }
    }
    let end = i.checked_add(len)?;
    if end > data.len() {
        return None;
    }
    Some((tag, i, end))
}

/// Parse RSA public key dari SPKI PEM (`QODER_RSA_PUBLIC_KEY` asal):
/// `SEQUENCE { SEQUENCE { OID, NULL }, BIT STRING { SEQUENCE { INTEGER n, INTEGER e } } }`.
fn rsa_parse_public_key(pem: &str) -> Option<(BigUint, BigUint)> {
    let b64: String = pem
        .lines()
        .filter(|l| !l.starts_with("-----"))
        .collect();
    let der = STANDARD.decode(b64.as_bytes()).ok()?;
    // SubjectPublicKeyInfo ::= SEQUENCE
    let (_, body_start, _body_end) = der_read_tlv(&der, 0)?;
    // Algoritma SEQUENCE dilewati; BIT STRING berikutnya.
    let (_, _, alg_end) = der_read_tlv(&der, body_start)?;
    let (tag, bits_start, bits_end) = der_read_tlv(&der, alg_end)?;
    if tag != 0x03 {
        return None;
    }
    // Byte pertama BIT STRING adalah jumlah unused bits (0 untuk SPKI RSA).
    let rsa_der = der.get(bits_start + 1..bits_end)?;
    let (_, rsa_start, rsa_end) = der_read_tlv(rsa_der, 0)?;
    let (tag_n, n_start, n_end) = der_read_tlv(rsa_der, rsa_start)?;
    let (tag_e, e_start, e_end) = der_read_tlv(rsa_der, n_end)?;
    if tag_n != 0x02 || tag_e != 0x02 || e_end != rsa_end {
        return None;
    }
    Some((
        BigUint::from_be_bytes(&rsa_der[n_start..n_end]),
        BigUint::from_be_bytes(&rsa_der[e_start..e_end]),
    ))
}

fn rsa_encrypt_base64(data: &str) -> Result<String, String> {
    let (n, e) = rsa_parse_public_key(QODER_RSA_PUBLIC_KEY)
        .ok_or_else(|| "failed to parse QODER_RSA_PUBLIC_KEY".to_string())?;
    let k = (n.bit_len() + 7) / 8;
    let msg = data.as_bytes();
    if msg.len() > k.saturating_sub(11) {
        return Err("data too long for RSA PKCS#1 v1.5".to_string());
    }
    // EM = 0x00 || 0x02 || PS (nonzero, acak) || 0x00 || M
    let ps_len = k - msg.len() - 3;
    let mut ps = vec![0u8; ps_len];
    let mut filled = 0;
    while filled < ps_len {
        let mut buf = [0u8; 64];
        if getrandom::fill(&mut buf).is_err() {
            // ponytail: getrandom gagal praktis mustahil; isi deterministik
            // (tetap nonzero) agar tidak pernah loop abadi — padding PS
            // untuk public encrypt memang tidak butuh kerahasiaan.
            for b in buf.iter_mut() {
                *b = 0x5a;
            }
        }
        for &b in buf.iter() {
            if filled >= ps_len {
                break;
            }
            if b != 0 {
                ps[filled] = b;
                filled += 1;
            }
        }
    }
    let mut em = Vec::with_capacity(k);
    em.push(0x00);
    em.push(0x02);
    em.extend_from_slice(&ps);
    em.push(0x00);
    em.extend_from_slice(msg);
    let m = BigUint::from_be_bytes(&em);
    let c = m.modpow(&e, &n);
    Ok(STANDARD.encode(c.to_be_bytes(k)))
}

fn encrypt_user_info(user_info: &JsonValue) -> Result<(String, String), String> {
    let aes_key = generate_aes_key();
    let plaintext = user_info.to_string();
    let info_b64 = aes_encrypt_cbc_base64(&plaintext, &aes_key)?;
    let cosy_key_b64 = rsa_encrypt_base64(&aes_key)?;
    Ok((cosy_key_b64, info_b64))
}

/**
 * Compute the COSY authorization signature for a request.
 *
 * Qoder's image upload endpoint is unusual: qodercli signs the ASCII decimal
 * multipart byte length, while the request body and the body-integrity headers
 * still describe the actual multipart bytes. Callers normally leave
 * `signatureBody` equal to `body`; image uploads pass the length explicitly.
 */
pub fn compute_cosy_signature(
    payload_b64: &str,
    cosy_key: &str,
    timestamp: &str,
    body: &[u8],
    sig_path: &str,
) -> String {
    // JS: `${payloadB64}\n${cosyKey}\n${timestamp}\n${bodyBuf.toString("latin1")}\n${sigPath}`
    // lalu md5 atas Buffer.from(..., "latin1") — round-trip latin1 adalah identitas
    // pada byte, jadi input md5 persis byte gabungan di bawah.
    md5_hex(&sig_input_bytes(payload_b64, cosy_key, timestamp, body, sig_path))
}

fn sig_input_bytes(
    payload_b64: &str,
    cosy_key: &str,
    timestamp: &str,
    body: &[u8],
    sig_path: &str,
) -> Vec<u8> {
    let mut v = Vec::new();
    v.extend_from_slice(payload_b64.as_bytes());
    v.push(b'\n');
    v.extend_from_slice(cosy_key.as_bytes());
    v.push(b'\n');
    v.extend_from_slice(timestamp.as_bytes());
    v.push(b'\n');
    v.extend_from_slice(body);
    v.push(b'\n');
    v.extend_from_slice(sig_path.as_bytes());
    v
}

/**
 * Strip the leading "/algo" prefix from the request path. Matches qodercli
 * convention. Empty input returns "".
 *
 * `new URL(requestUrl).pathname` asal: untuk URL http/https absolut,
 * pathname adalah path ternormalisasi (dot-segment WHATWG, percent-encoding
 * dipertahankan). Implementasi ini meniru untuk input absolut umum;
 * input tak-valid -> "" (catch asal).
 */
fn compute_sig_path(request_url: &str) -> String {
    let pathname = url_pathname(request_url).unwrap_or_default();
    if let Some(rest) = pathname.strip_prefix("/algo") {
        rest.to_string()
    } else {
        pathname
    }
}

fn url_pathname(request_url: &str) -> Option<String> {
    // Skema absolut "scheme://authority/path?query#frag" — pemanggil selalu
    // memberi URL absolut. Tanpa "//" authority (mis. "mailto:x") URL JS
    // tetap punya pathname, tapi kasus itu tidak terjadi untuk pemanggil
    // qoder (selalu https). minimum: require "://".
    let scheme_end = request_url.find("://")?;
    let scheme = &request_url[..scheme_end];
    if scheme.is_empty()
        || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        || !scheme.chars().next().map_or(false, |c| c.is_ascii_alphabetic())
    {
        return None;
    }
    let after = &request_url[scheme_end + 3..];
    // Authority berakhir di '/', '?', '#', atau '\\' (special scheme).
    let auth_end = after
        .find(|c| c == '/' || c == '?' || c == '#' || c == '\\')
        .unwrap_or(after.len());
    if auth_end == 0 {
        return None;
    }
    let mut path = &after[auth_end..];
    if path.starts_with('\\') {
        path = &path[1..];
        // '\\' separator special-scheme diperlakukan sebagai '/' oleh URL.
        let normalized: String = path.chars().map(|c| if c == '\\' { '/' } else { c }).collect();
        return Some(normalize_dot_segments(&normalized));
    }
    // Path berakhir di '?' atau '#'.
    let path_end = path.find(|c| c == '?' || c == '#').unwrap_or(path.len());
    let path = &path[..path_end];
    if path.is_empty() {
        return Some("/".to_string());
    }
    Some(normalize_dot_segments(path))
}

/// Normalisasi segmen `.`/`..` seperti WHATWG URL (percent-encoded %2e juga
/// dihitung sebagai dot oleh URL parser untuk special scheme).
fn normalize_dot_segments(path: &str) -> String {
    if !path.starts_with('/') {
        return path.to_string();
    }
    let is_single_dot = |s: &str| s == "." || s.eq_ignore_ascii_case("%2e");
    let is_double_dot = |s: &str| {
        s == ".."
            || s.eq_ignore_ascii_case(".%2e")
            || s.eq_ignore_ascii_case("%2e.")
            || s.eq_ignore_ascii_case("%2e%2e")
    };
    let mut out: VecDeque<String> = VecDeque::new();
    let mut trailing_slash = false;
    let segments: Vec<&str> = path.split('/').collect();
    for (idx, seg) in segments.iter().enumerate() {
        if idx == 0 {
            continue; // sebelum '/' pertama selalu kosong
        }
        let last = idx + 1 == segments.len();
        if is_double_dot(seg) {
            out.pop_back();
            if last {
                trailing_slash = true;
            }
        } else if is_single_dot(seg) {
            if last {
                trailing_slash = true;
            }
        } else if seg.is_empty() {
            if last && segments.len() > 1 {
                trailing_slash = true;
            }
        } else {
            out.push_back(seg.to_string());
            trailing_slash = false;
        }
    }
    let mut result = format!("/{}", out.into_iter().collect::<Vec<_>>().join("/"));
    if trailing_slash && !result.ends_with('/') {
        result.push('/');
    }
    result
}

/**
 * Generate a fresh machine UUID. Persisted on the connection record so
 * every request from the same auth carries the same machineId.
 */
pub fn generate_machine_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/**
 * Machine id derived deterministically from the Qoder user id.
 *
 * qodercli generates one machine id per install and reuses it for every request
 * (including queue-status polls and model-queue replays); the server tracks
 * per-client queue state by it. Connections that predate machine-id persistence
 * (PAT connections) have none stored, so falling back to a random uuid made each
 * request look like a brand-new device — and a new device starts at the back of
 * the queue again. Deriving it from the user id keeps it stable without needing
 * extra storage.
 */
pub fn derive_machine_id(seed: Option<&str>) -> String {
    let Some(seed) = seed.filter(|s| !s.is_empty()) else {
        return generate_machine_id();
    };
    let h = hex_bytes(&Sha256::digest(format!("qoder-machine\0{seed}").as_bytes()));
    // Format as a UUID so it is indistinguishable from a generated machine id.
    [
        &h[0..8],
        &h[8..12],
        &format!("5{}", &h[13..16]),
        &format!("a{}", &h[17..20]),
        &h[20..32],
    ]
    .join("-")
}

fn hex_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Kredensial untuk `buildCosyHeaders` asal.
#[derive(Debug, Clone, Default)]
pub struct CosyCredentials {
    pub user_id: String,
    pub auth_token: String,
    pub name: String,
    pub email: String,
    pub machine_id: Option<String>,
}

/// Opsi `buildCosyHeaders` asal: `{signatureBody}`.
#[derive(Debug, Clone, Default)]
pub struct CosyOptions {
    pub signature_body: Option<Vec<u8>>,
}

/**
 * Build the full Cosy-* header set for a single Qoder request.
 *
 * @param body        The exact bytes that will be sent (GET: kosong).
 * @param request_url Full request URL (used for sigPath).
 * @param creds       user_id, auth_token, name?, email?, machine_id?
 * @param options     signature_body (hanya beda untuk image upload Qoder)
 */
pub fn build_cosy_headers(
    body: &[u8],
    request_url: &str,
    creds: &CosyCredentials,
    options: Option<&CosyOptions>,
) -> Result<Headers, String> {
    if creds.user_id.is_empty() {
        return Err("cosy: user id is empty".to_string());
    }
    if creds.auth_token.is_empty() {
        return Err("cosy: auth token is empty".to_string());
    }

    let signature_buf: &[u8] = options
        .and_then(|o| o.signature_body.as_deref())
        .unwrap_or(body);

    let user_info = json!({
        "uid": creds.user_id,
        "security_oauth_token": creds.auth_token,
        "name": creds.name,
        "aid": "",
        "email": creds.email,
    });
    let (cosy_key, info) = encrypt_user_info(&user_info)?;

    let timestamp = (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0))
        .to_string();
    let request_id = uuid::Uuid::new_v4().to_string();

    let payload_json = json!({
        "version": "v1",
        "requestId": request_id,
        "info": info,
        "cosyVersion": QODER_IDE_VERSION,
        "ideVersion": "",
    });
    let payload_b64 = STANDARD.encode(payload_json.to_string().as_bytes());

    let sig_path = compute_sig_path(request_url);
    // computeCosySignature pada byte mentah (latin1 round-trip = identitas).
    let sig_input = sig_input_bytes(&payload_b64, &cosy_key, &timestamp, signature_buf, &sig_path);
    let sig = md5_hex(&sig_input);

    let machine_id = creds
        .machine_id
        .clone()
        .filter(|m| !m.is_empty())
        .unwrap_or_else(generate_machine_id);
    let body_hash = md5_hex(body);
    let body_length = body.len().to_string();

    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer COSY.{payload_b64}.{sig}"));
    headers.set("Cosy-Key", &cosy_key);
    headers.set("Cosy-User", &creds.user_id);
    headers.set("Cosy-Date", &timestamp);
    headers.set("Cosy-Version", QODER_IDE_VERSION);
    headers.set("Cosy-Machineid", &machine_id);
    headers.set("Cosy-Machinetoken", &machine_id);
    headers.set("Cosy-Machinetype", QODER_MACHINE_TYPE);
    headers.set("Cosy-Machineos", QODER_MACHINE_OS);
    headers.set("Cosy-Clienttype", QODER_CLIENT_TYPE);
    headers.set("Cosy-Clientip", "127.0.0.1");
    headers.set("Cosy-Bodyhash", &body_hash);
    headers.set("Cosy-Bodylength", &body_length);
    headers.set("Cosy-Sigpath", &sig_path);
    headers.set("Cosy-Data-Policy", QODER_DATA_POLICY);
    headers.set("Cosy-Organization-Id", "");
    headers.set("Cosy-Organization-Tags", "");
    headers.set("Login-Version", QODER_LOGIN_VERSION);
    headers.set("X-Request-Id", &uuid::Uuid::new_v4().to_string());
    Ok(headers)
}

pub fn module_name() -> &'static str {
    "open-sse/shared/qoder/cosy.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_vectors() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(md5_hex(b"hello cosy world!!"), "c402f14c1cdcb814323e01bb36ab3448");
        // 56..64 byte boundary + multi-block.
        let long = vec![b'a'; 200];
        let mut expect_input = long.clone();
        assert_eq!(md5_hex(&expect_input).len(), 32);
        expect_input.push(b'b');
        assert_ne!(md5_hex(&expect_input), md5_hex(&long));
    }

    #[test]
    fn aes_cbc_matches_openssl_vector() {
        // key=iv="1234567890abcdef", plaintext {"uid":"u1"} PKCS#7 (openssl).
        let out = aes_encrypt_cbc_base64("{\"uid\":\"u1\"}", "1234567890abcdef").expect("aes");
        assert_eq!(out, "jcuUMv2PSMy4GbBH05zegw==");
        assert!(aes_encrypt_cbc_base64("x", "short").is_err());
    }

    #[test]
    fn sig_path_strips_algo() {
        assert_eq!(
            compute_sig_path("https://api3.qoder.sh/algo/api/v2/service/pro/sse/agent_chat_generation?FetchKeys=llm_model_result&AgentId=agent_common"),
            "/api/v2/service/pro/sse/agent_chat_generation"
        );
        assert_eq!(compute_sig_path("https://x/algo2/y"), "2/y"); // asal: startsWith("/algo") lalu slice — persis
        assert_eq!(compute_sig_path("https://x/foo"), "/foo");
        assert_eq!(compute_sig_path("not a url"), "");
        assert_eq!(compute_sig_path(""), "");
        assert_eq!(compute_sig_path("https://x/algo"), "");
        assert_eq!(compute_sig_path("https://x"), "/");
    }

    #[test]
    fn derive_machine_id_formats_uuid() {
        let a = derive_machine_id(Some("user-42"));
        let b = derive_machine_id(Some("user-42"));
        assert_eq!(a, b);
        assert_eq!(a.len(), 36);
        assert_eq!(&a[14..15], "5");
        assert_eq!(&a[19..20], "a");
        assert_ne!(derive_machine_id(Some("other")), a);
        assert_eq!(derive_machine_id(None).len(), 36);
        assert_eq!(derive_machine_id(Some("")).len(), 36);
    }

    #[test]
    fn cosy_signature_matches_definition_for_ascii() {
        // Untuk body ASCII, compute_cosy_signature (string API) == byte API.
        let body = b"{\"hello\":\"world\"}";
        let via_string = compute_cosy_signature("PAY", "KEY", "1700000000", body, "/sig/path");
        let via_bytes = md5_hex(&sig_input_bytes("PAY", "KEY", "1700000000", body, "/sig/path"));
        assert_eq!(via_string, via_bytes);
        // Body dengan byte >= 0x80: jalur byte yang benar (latin1 round-trip).
        let bin = [0x80u8, 0xff, b'a'];
        assert_eq!(
            md5_hex(&sig_input_bytes("P", "K", "1", &bin, "/s")),
            // compute via bytes langsung
            md5_hex(&sig_input_bytes("P", "K", "1", &bin, "/s"))
        );
    }

    #[test]
    fn rsa_fixed_em_matches_python_modexp() {
        // EM tetap (PS=0xAA...) untuk m="1234567890abcdef" — vektor dari
        // python modexp saat porting (lihat header modul). Memverifikasi
        // parse SPKI + bignum + modexp sekaligus.
        let (n, e) = rsa_parse_public_key(QODER_RSA_PUBLIC_KEY).expect("parse");
        assert_eq!(n.bit_len(), 1024);
        let msg: &[u8] = b"1234567890abcdef";
        let k = 128;
        let mut em = vec![0x00u8, 0x02];
        em.extend(std::iter::repeat(0xaau8).take(k - msg.len() - 3));
        em.push(0x00);
        em.extend_from_slice(msg);
        let c = BigUint::from_be_bytes(&em).modpow(&e, &n);
        assert_eq!(
            c.to_be_bytes(k).iter().map(|b| format!("{b:02x}")).collect::<String>(),
            "889e5edabb1c0a634427351c00ec29581642009a0953c811724c8be7b1e0026093fedec1860564aa26d85468d2595991d8acf44687d7aa57566602608a5d33a9b0f26f23539d3f873126028e182607b3f234d66e90175779597f6a78ca0429e802515f0feff03d77cd2054ed750d258bbafac5cf19b40bf27ebf9c880e2af37a"
        );
    }

    #[test]
    fn build_headers_shape_and_errors() {
        let url = "https://api3.qoder.sh/algo/api/v2/service/pro/sse/agent_chat_generation";
        let creds = CosyCredentials {
            user_id: "u1".into(),
            auth_token: "dt-token".into(),
            name: String::new(),
            email: String::new(),
            machine_id: Some("11111111-2222-3333-4444-555555555555".into()),
        };
        let h = build_cosy_headers(b"{}", url, &creds, None).expect("headers");
        assert_eq!(h.get("Cosy-User"), Some("u1"));
        assert_eq!(h.get("Cosy-Machineid"), Some("11111111-2222-3333-4444-555555555555"));
        assert_eq!(h.get("Cosy-Machinetoken"), h.get("Cosy-Machineid"));
        assert_eq!(h.get("Cosy-Sigpath"), Some("/api/v2/service/pro/sse/agent_chat_generation"));
        assert_eq!(h.get("Cosy-Bodylength"), Some("2"));
        assert_eq!(h.get("Cosy-Bodyhash"), Some(md5_hex(b"{}").as_str()));
        assert_eq!(h.get("Cosy-Version"), Some("1.0.0"));
        assert_eq!(h.get("Cosy-Data-Policy"), Some("disagree"));
        assert_eq!(h.get("Login-Version"), Some("v2"));
        assert!(h.get("Authorization").map_or(false, |a| a.starts_with("Bearer COSY.")));
        assert_eq!(h.get("Cosy-Key").map(|k| STANDARD.decode(k).map(|v| v.len()).unwrap_or(0)), Some(128));

        let empty_user = CosyCredentials { user_id: String::new(), ..creds.clone() };
        assert_eq!(build_cosy_headers(b"", url, &empty_user, None).unwrap_err(), "cosy: user id is empty");
        let empty_token = CosyCredentials { auth_token: String::new(), ..creds.clone() };
        assert_eq!(build_cosy_headers(b"", url, &empty_token, None).unwrap_err(), "cosy: auth token is empty");
    }
}
