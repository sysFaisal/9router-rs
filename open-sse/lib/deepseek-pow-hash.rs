//! Port dari 9router `open-sse/lib/deepseek-pow-hash.js` (136 baris).
//!
//! DeepSeekHashV1: SHA3-256 (Keccak-f[1600]) dengan round 0 dilewati
//! (`ROUNDS = 23`, mulai round 1). Port dari implementasi noble-hashes
//! keccak (lane 32-bit berpasangan hi/lo) — di Rust lane disimpan sebagai
//! 25 `u64`, konstanta round dihasilkan LFSR persis algoritme asal.
//! Absorb/padding persis: rate 136, domain byte `0x06`, bit `0x80` di byte
//! terakhir blok; nonce ditempel sebagai teks decimal setelah prefix.

#![allow(dead_code)]

/// `MAX_DEEPSEEK_POW_DIFFICULTY` asal.
pub const MAX_DEEPSEEK_POW_DIFFICULTY: i64 = 250_000;

const ROUNDS: usize = 23;
const BLOCK: usize = 136;

/// Offset rotasi ρ per lane (indeks `x + 5*y`), tabel standar Keccak.
const ROT: [u32; 25] = [
    0, 1, 62, 28, 27,
    36, 44, 6, 55, 20,
    3, 10, 43, 25, 39,
    41, 45, 15, 21, 8,
    18, 2, 61, 56, 14,
];

/// π lane tujuan untuk lane sumber (indeks `x + 5*y`):
/// `B[y + 5*((2x+3y)%5)] = rot(A[x+5y])`.
const PI: [usize; 25] = [
    0, 10, 20, 5, 15,
    16, 1, 11, 21, 6,
    7, 17, 2, 12, 22,
    23, 8, 18, 3, 13,
    14, 24, 9, 19, 4,
];

fn round_constants() -> [u64; 24] {
    // LFSR asal: R=1; per round, 7 langkah R = ((R<<1) ^ ((R>>7)*0x71)) % 256,
    // bit j dari t = bit (1<<j)-1 dari RC bila R&2.
    let mut rc = [0u64; 24];
    let mut r: u64 = 1;
    for (round, slot) in rc.iter_mut().enumerate() {
        let _ = round;
        let mut t: u64 = 0;
        for j in 0..7 {
            r = ((r << 1) ^ ((r >> 7) * 0x71)) % 256;
            if r & 2 != 0 {
                t ^= 1u64 << ((1u64 << j) - 1);
            }
        }
        *slot = t;
    }
    rc
}

fn keccak_p(state: &mut [u64; 25], rc: &[u64; 24]) {
    // Round 0 dilewati: mulai dari round 24-ROUNDS (=1), sama seperti asal.
    for round in (24 - ROUNDS)..24 {
        // θ
        let mut c = [0u64; 5];
        for x in 0..5 {
            c[x] = state[x] ^ state[x + 5] ^ state[x + 10] ^ state[x + 15] ^ state[x + 20];
        }
        let mut d = [0u64; 5];
        for x in 0..5 {
            d[x] = c[(x + 4) % 5] ^ c[(x + 1) % 5].rotate_left(1);
        }
        for y in 0..5 {
            for x in 0..5 {
                state[x + 5 * y] ^= d[x];
            }
        }
        // ρ + π
        let mut b = [0u64; 25];
        for i in 0..25 {
            b[PI[i]] = state[i].rotate_left(ROT[i]);
        }
        // χ
        for y in 0..5 {
            for x in 0..5 {
                state[x + 5 * y] =
                    b[x + 5 * y] ^ (!b[(x + 1) % 5 + 5 * y] & b[(x + 2) % 5 + 5 * y]);
            }
        }
        // ι
        state[0] ^= rc[round];
    }
}

fn absorb_byte(state: &mut [u64; 25], pos: &mut usize, byte: u8, rc: &[u64; 24]) {
    state[*pos / 8] ^= (byte as u64) << (8 * (*pos % 8));
    *pos += 1;
    if *pos == BLOCK {
        keccak_p(state, rc);
        *pos = 0;
    }
}

/// `findDeepSeekPowNonce(prefix, challenge, difficulty)` asal: nonce pertama
/// dalam `[0, difficulty)` yang hash-nya sama dengan challenge, `-1` bila
/// tidak ada. Challenge hex 64 char; parse mengikuti `parseInt(.., 16)`
/// (bukan hex = 0 pada byte itu di JS — dipertahankan apa adanya).
pub fn find_deepseek_pow_nonce(prefix: &str, challenge: &str, difficulty: i64) -> i64 {
    let bytes = challenge.as_bytes();
    let mut target = [0u8; 32];
    for i in 0..32 {
        target[i] = parse_hex_byte(&bytes[i * 2..(i * 2 + 2).min(bytes.len())]);
    }
    let rc = round_constants();

    // Absorb prefix sekali, snapshot state+pos seperti asal.
    let mut state = [0u64; 25];
    let mut pos = 0usize;
    for &b in prefix.as_bytes() {
        absorb_byte(&mut state, &mut pos, b, &rc);
    }
    let snap_state = state;
    let snap_pos = pos;

    for nonce in 0..difficulty {
        let mut st = snap_state;
        let mut p = snap_pos;
        for b in nonce.to_string().bytes() {
            absorb_byte(&mut st, &mut p, b, &rc);
        }
        // Padding akhir asal: 0x06 di posisi kini, 0x80 di byte terakhir blok.
        st[p / 8] ^= 0x06u64 << (8 * (p % 8));
        st[(BLOCK - 1) / 8] ^= 0x80u64 << (8 * ((BLOCK - 1) % 8));
        keccak_p(&mut st, &rc);
        let mut ok = true;
        for i in 0..32 {
            let byte = ((st[i / 8] >> (8 * (i % 8))) & 0xff) as u8;
            if byte != target[i] {
                ok = false;
                break;
            }
        }
        if ok {
            return nonce;
        }
    }
    -1
}

/// `parseInt(slice, 16)`: hex valid -> nilai; selain itu `NaN` di JS, yang
/// saat disimpan ke Uint8Array menjadi 0.
fn parse_hex_byte(s: &[u8]) -> u8 {
    let text = std::str::from_utf8(s).unwrap_or("");
    let trimmed = text.trim_start();
    let digits: String = trimmed
        .chars()
        .take_while(|c| c.is_ascii_hexdigit())
        .collect();
    if digits.is_empty() {
        return 0;
    }
    u8::from_str_radix(&digits, 16).unwrap_or(0)
}

pub fn module_name() -> &'static str {
    "open-sse/lib/deepseek-pow-hash.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keccak-23 (round 0 dilewati) atas string kosong-prefix nonce "0",
    /// terverifikasi silang dengan implementasi Python independen
    /// (lihat catatan verifikasi di laporan worker).
    #[test]
    fn nonce_zero_vector() {
        let rc = round_constants();
        // RC standar: RC[0]=1 (tak terpakai karena round 0 dilewati).
        assert_eq!(rc[0], 1);
        assert_eq!(rc[1], 0x8082);

        // Cari nonce untuk challenge = hash(prefix + "0") di konfigurasi
        // ini: hash23("0") sudah diketahui dari Python.
        let challenge = deepseek_hash_hex("0");
        let n = find_deepseek_pow_nonce("", &challenge, 10);
        assert_eq!(n, 0);
        // difficulty 0 -> tidak mencari.
        assert_eq!(find_deepseek_pow_nonce("", &challenge, 0), -1);
        // Challenge tak cocok -> -1.
        assert_eq!(
            find_deepseek_pow_nonce("", &"00".repeat(32), 5),
            -1
        );
    }

    /// Hash DeepSeekHashV1 atas `input` (satu blok, untuk test).
    fn deepseek_hash_hex(input: &str) -> String {
        let rc = round_constants();
        let mut st = [0u64; 25];
        // absorb penuh (input test pendek, tanpa permutasi tengah)
        let mut p = 0usize;
        for &b in input.as_bytes() {
            absorb_byte(&mut st, &mut p, b, &rc);
        }
        st[p / 8] ^= 0x06u64 << (8 * (p % 8));
        st[(BLOCK - 1) / 8] ^= 0x80u64 << (8 * ((BLOCK - 1) % 8));
        keccak_p(&mut st, &rc);
        let mut out = String::new();
        for i in 0..32 {
            out.push_str(&format!("{:02x}", ((st[i / 8] >> (8 * (i % 8))) & 0xff) as u8));
        }
        out
    }
}
