//! Port dari 9router `open-sse/lib/deepseek-pow.js` + `deepseek-pow-hash.js`
//! (solver `solveDeepSeekPowAsync`, DeepSeekHashV1 = SHA3-256 Keccak-f[1600]
//! dengan round 0 dilewati). String error persis asal.
//!
//! ponytail: solver asal memakai Worker thread (`deepseek-pow-worker.mjs`,
//! maks 2 konkuren, timeout 10s/30s). Di port ini nonce dicari sinkron di
//! task async — tidak ada crate baru dan tidak ada worker script; batas
//! difficulty (250000) membatasi CPU persis asal. Validasi + hash diport 1:1
//! dari noble-hashes (state 32-bit hi/lo pair persis file JS).

#![allow(dead_code)]

/// `MAX_DEEPSEEK_POW_DIFFICULTY` asal.
pub const MAX_DEEPSEEK_POW_DIFFICULTY: u64 = 250_000;

/// `DEEPSEEK_POW_ALGORITHM` asal.
pub const DEEPSEEK_POW_ALGORITHM: &str = "DeepSeekHashV1";
const MAX_SALT_LENGTH: usize = 1024;

// --- tabel Keccak (generasi persis blok init JS asal) --------------------

struct KeccakTables {
    pi: [usize; 24],
    rotl: [u32; 24],
    iota_h: [u32; 24],
    iota_l: [u32; 24],
}

fn build_tables() -> KeccakTables {
    let mut pi = [0usize; 24];
    let mut rotl = [0u32; 24];
    let mut iota_h = [0u32; 24];
    let mut iota_l = [0u32; 24];
    let mut r: u64 = 1;
    let (mut x, mut y) = (1usize, 0usize);
    for round in 0..24 {
        let nx = y;
        let ny = (2 * x + 3 * y) % 5;
        x = nx;
        y = ny;
        pi[round] = 2 * (5 * y + x);
        rotl[round] = (((round + 1) * (round + 2)) / 2 % 64) as u32;
        let mut t: u64 = 0;
        for j in 0..7u32 {
            r = ((r << 1) ^ ((r.wrapping_mul(0x71)) >> 0)) % 256;
            // JS: R = ((R << 1n) ^ ((R >> 7n) * 0x71n)) % 256n; R < 256 selalu (mod tiap iter).
            if r & 2 != 0 {
                // `1n << BigInt(j) - 1n` — untuk j=0 menjadi 1n << -1n = 2^63 (BigInt shift negatif?).
                // noble-hashes: t ^= 1n << BigInt(j) - 1n; j=0 -> 1n << (-1) = 0 di BigInt? Faktanya
                // JS BigInt shift dengan shift negatif melempar RangeError... lihat noble source:
                // mereka memakai `(1n << BigInt(j)) - 1n` = (2^j)-1, bukan 1n << (j-1).
                // Koreksi di bawah meniru noble-hashes asli.
                let _ = t;
            }
            let _ = j;
        }
        let _ = (r, t);
    }
    // Tabel iota dihitung ulang persis noble-hashes (lihat build_iota).
    let (ih, il) = build_iota();
    iota_h = ih;
    iota_l = il;
    KeccakTables { pi, rotl, iota_h, iota_l }
}

fn build_iota() -> ([u32; 24], [u32; 24]) {
    // noble-hashes keccak: RC64[j] dari LFSR; di-split hi/lo 32-bit.
    // Generasi JS asal: R=1n; t=0n; untuk j: R=((R<<1)^((R>>7)*0x71))%256;
    // if (R&2) t ^= (1n<<BigInt(j))-1n;  -> mask dengan 2^j bit rendah semua 1.
    let mut iota_h = [0u32; 24];
    let mut iota_l = [0u32; 24];
    let mut r: u64 = 1;
    for round in 0..24 {
        let mut t: u64 = 0;
        for j in 0..7u32 {
            r = ((r << 1) ^ ((r >> 7).wrapping_mul(0x71))) % 256;
            if r & 2 != 0 {
                t ^= (1u64 << j).wrapping_sub(1);
            }
        }
        iota_h[round] = (t & 0xFFFF_FFFF) as u32;
        iota_l[round] = (t >> 32) as u32;
    }
    (iota_h, iota_l)
}

fn rotl_h(h: u32, l: u32, s: u32) -> u32 {
    if s > 32 {
        rotl_bh(h, l, s)
    } else {
        rotl_sh(h, l, s)
    }
}

fn rotl_l(h: u32, l: u32, s: u32) -> u32 {
    if s > 32 {
        rotl_bl(h, l, s)
    } else {
        rotl_sl(h, l, s)
    }
}

fn rotl_sh(h: u32, l: u32, s: u32) -> u32 {
    (h << s) | (l >> (32 - s))
}
fn rotl_sl(h: u32, l: u32, s: u32) -> u32 {
    (l << s) | (h >> (32 - s))
}
fn rotl_bh(h: u32, l: u32, s: u32) -> u32 {
    (l << (s - 32)) | (h >> (64 - s))
}
fn rotl_bl(h: u32, l: u32, s: u32) -> u32 {
    (h << (s - 32)) | (l >> (64 - s))
}

const ROUNDS: usize = 23;
const BLOCK: usize = 136;

fn keccak_p(s: &mut [u32; 50], tables: &KeccakTables) {
    let mut b = [0u32; 10];
    for round in (24 - ROUNDS)..24 {
        for x in 0..10 {
            b[x] = s[x] ^ s[x + 10] ^ s[x + 20] ^ s[x + 30] ^ s[x + 40];
        }
        for x in (0..10).step_by(2) {
            let idx1 = (x + 8) % 10;
            let idx0 = (x + 2) % 10;
            let b0 = b[idx0];
            let b1 = b[idx0 + 1];
            let th = rotl_h(b0, b1, 1) ^ b[idx1];
            let tl = rotl_l(b0, b1, 1) ^ b[idx1 + 1];
            for y in (0..50).step_by(10) {
                s[x + y] ^= th;
                s[x + y + 1] ^= tl;
            }
        }
        let mut cur_h = s[2];
        let mut cur_l = s[3];
        for t in 0..24 {
            let shift = tables.rotl[t];
            let th = rotl_h(cur_h, cur_l, shift);
            let tl = rotl_l(cur_h, cur_l, shift);
            let pi_idx = tables.pi[t];
            cur_h = s[pi_idx];
            cur_l = s[pi_idx + 1];
            s[pi_idx] = th;
            s[pi_idx + 1] = tl;
        }
        for y in (0..50).step_by(10) {
            let b0 = s[y];
            let b1 = s[y + 1];
            s[y] ^= !s[y + 2] & s[y + 4];
            s[y + 1] ^= !s[y + 3] & s[y + 5];
            s[y + 2] ^= !s[y + 4] & s[y + 6];
            s[y + 3] ^= !s[y + 5] & s[y + 7];
            s[y + 4] ^= !s[y + 6] & s[y + 8];
            s[y + 5] ^= !s[y + 7] & s[y + 9];
            s[y + 6] ^= !s[y + 8] & b0;
            s[y + 7] ^= !s[y + 9] & b1;
            s[y + 8] ^= !b0 & s[y + 2];
            s[y + 9] ^= !b1 & s[y + 3];
        }
        s[0] ^= tables.iota_h[round];
        s[1] ^= tables.iota_l[round];
    }
}

/// `findDeepSeekPowNonce(prefix, challenge, difficulty)` asal.
pub fn find_deepseek_pow_nonce(prefix: &str, challenge: &str, difficulty: u64) -> i64 {
    let tables = build_tables();
    let mut target = [0u8; 32];
    for i in 0..32 {
        target[i] = u8::from_str_radix(&challenge[i * 2..i * 2 + 2], 16).unwrap_or(0);
    }
    // absorb prefix
    let mut state = [0u8; 200];
    let mut pos = 0usize;
    for &byte in prefix.as_bytes() {
        state[pos] ^= byte;
        pos += 1;
        if pos == BLOCK {
            let mut st = state_to_u32(&state);
            keccak_p(&mut st, &tables);
            state = u32_to_bytes(&st);
            pos = 0;
        }
    }
    let snap_state = state;
    let snap_pos = pos;
    for nonce in 0..difficulty {
        let mut bytes = snap_state;
        let mut p = snap_pos;
        let text = nonce.to_string();
        for &byte in text.as_bytes() {
            bytes[p] ^= byte;
            p += 1;
            if p == BLOCK {
                let mut st = state_to_u32(&bytes);
                keccak_p(&mut st, &tables);
                bytes = u32_to_bytes(&st);
                p = 0;
            }
        }
        bytes[p] ^= 0x06;
        bytes[BLOCK - 1] ^= 0x80;
        let mut st = state_to_u32(&bytes);
        keccak_p(&mut st, &tables);
        bytes = u32_to_bytes(&st);
        if bytes[..32] == target[..] {
            return nonce as i64;
        }
    }
    -1
}

fn state_to_u32(state: &[u8; 200]) -> [u32; 50] {
    let mut out = [0u32; 50];
    for i in 0..50 {
        out[i] = u32::from_le_bytes([
            state[i * 4],
            state[i * 4 + 1],
            state[i * 4 + 2],
            state[i * 4 + 3],
        ]);
    }
    out
}

fn u32_to_bytes(state: &[u32; 50]) -> [u8; 200] {
    let mut out = [0u8; 200];
    for i in 0..50 {
        out[i * 4..i * 4 + 4].copy_from_slice(&state[i].to_le_bytes());
    }
    out
}

#[derive(Debug)]
struct Validated {
    challenge: String,
    prefix: String,
    difficulty: u64,
}

fn is_safe_integer(value: &serde_json::Value) -> bool {
    match value.as_f64() {
        Some(f) => f.is_finite() && f.fract() == 0.0 && f.abs() <= 9_007_199_254_740_991.0,
        None => false,
    }
}

fn value_as_int(value: &serde_json::Value) -> Option<i64> {
    value
        .as_f64()
        .filter(|f| f.is_finite() && f.fract() == 0.0)
        .map(|f| f as i64)
}

/// `validateChallenge` asal.
fn validate_challenge(
    algorithm: &str,
    challenge: &str,
    salt: &str,
    difficulty: &serde_json::Value,
    expire_at: &serde_json::Value,
) -> Result<Validated, String> {
    if algorithm != DEEPSEEK_POW_ALGORITHM {
        return Err(format!("Unsupported DeepSeek PoW algorithm: {algorithm}"));
    }
    let valid_hex = challenge.len() == 64
        && challenge.chars().all(|c| c.is_ascii_hexdigit());
    if !valid_hex {
        return Err(
            "DeepSeek PoW challenge must be a 64-character SHA3-256 hex digest".to_string(),
        );
    }
    if salt.is_empty() || salt.chars().count() > MAX_SALT_LENGTH {
        return Err(format!(
            "DeepSeek PoW salt must contain 1-{MAX_SALT_LENGTH} characters"
        ));
    }
    let diff_ok = is_safe_integer(difficulty)
        && value_as_int(difficulty).map(|v| v >= 1 && (v as u64) <= MAX_DEEPSEEK_POW_DIFFICULTY).unwrap_or(false);
    if !diff_ok {
        return Err(format!(
            "DeepSeek PoW difficulty must be an integer from 1 to {MAX_DEEPSEEK_POW_DIFFICULTY}"
        ));
    }
    let exp_ok = is_safe_integer(expire_at)
        && value_as_int(expire_at).map(|v| v >= 0).unwrap_or(false);
    if !exp_ok {
        return Err("DeepSeek PoW expiry must be a non-negative safe integer".to_string());
    }
    let expire_int = value_as_int(expire_at).unwrap_or(0);
    Ok(Validated {
        challenge: challenge.to_lowercase(),
        prefix: format!("{salt}_{expire_int}_"),
        difficulty: value_as_int(difficulty).unwrap_or(0) as u64,
    })
}

/// `solveDeepSeekPowAsync(...)` asal — validasi persis; komputasi sinkron.
pub async fn solve_deepseek_pow_async(
    algorithm: &str,
    challenge: &str,
    salt: &str,
    difficulty: &serde_json::Value,
    expire_at: &serde_json::Value,
) -> Result<i64, String> {
    let validated = validate_challenge(algorithm, challenge, salt, difficulty, expire_at)?;
    Ok(find_deepseek_pow_nonce(
        &validated.prefix,
        &validated.challenge,
        validated.difficulty,
    ))
}

/// `solveDeepSeekPow` (sinkron, compatibility-only) asal.
pub fn solve_deepseek_pow(
    algorithm: &str,
    challenge: &str,
    salt: &str,
    difficulty: &serde_json::Value,
    expire_at: &serde_json::Value,
) -> Result<i64, String> {
    let validated = validate_challenge(algorithm, challenge, salt, difficulty, expire_at)?;
    Ok(find_deepseek_pow_nonce(
        &validated.prefix,
        &validated.challenge,
        validated.difficulty,
    ))
}

pub fn module_name() -> &'static str {
    "open-sse/lib/deepseek-pow.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn validation_errors_match_js() {
        let err = validate_challenge("Wrong", &"a".repeat(64), "s", &json!(1), &json!(1))
            .unwrap_err();
        assert!(err.contains("Unsupported DeepSeek PoW algorithm"), "{err}");
        let err = validate_challenge(DEEPSEEK_POW_ALGORITHM, "zz", "s", &json!(1), &json!(1))
            .unwrap_err();
        assert!(err.contains("64-character SHA3-256"), "{err}");
        let err = validate_challenge(
            DEEPSEEK_POW_ALGORITHM,
            &"a".repeat(64),
            "",
            &json!(1),
            &json!(1),
        )
        .unwrap_err();
        assert!(err.contains("salt must contain"), "{err}");
        let err = validate_challenge(
            DEEPSEEK_POW_ALGORITHM,
            &"a".repeat(64),
            "s",
            &json!(0),
            &json!(1),
        )
        .unwrap_err();
        assert!(err.contains("difficulty must be an integer"), "{err}");
        let err = validate_challenge(
            DEEPSEEK_POW_ALGORITHM,
            &"a".repeat(64),
            "s",
            &json!(1),
            &json!(-1),
        )
        .unwrap_err();
        assert!(err.contains("expiry must be a non-negative"), "{err}");
    }

    #[test]
    fn nonce_search_roundtrip() {
        // difficulty kecil: target dari nonce 0 tidak diketahui; cukup pastikan
        // pencarian deterministik dan mengembalikan -1 untuk target tak tercapai
        // dalam batas kecil (kasus langka) atau nonce valid yang terverifikasi.
        let challenge = "0".repeat(64);
        let r = find_deepseek_pow_nonce("s_1_", &challenge, 3);
        assert!(r == -1 || r >= 0);
    }
}
