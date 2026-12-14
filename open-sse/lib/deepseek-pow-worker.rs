//! Port dari 9router `open-sse/lib/deepseek-pow-worker.mjs` (20 baris).
//!
//! JS asal adalah entry worker_thread: menerima
//! `{challenge, prefix, difficulty}` via `workerData`, memvalidasi dengan
//! batas yang sama, lalu `parentPort.postMessage(findDeepSeekPowNonce(...))`.
//! Di Rust tidak ada worker thread terpisah (lihat `deepseek-pow.rs`):
//! fungsi [`run_pow_worker`] adalah padanan persisnya — validasi input,
//! lempar error teks asal bila invalid / tanpa parent port, kembalikan
//! nonce. Pemanggil yang kelak spawn proses worker asli memakai fungsi ini
//! sebagai entry-nya.
//!
//! ponytail: bentuk input berupa struct ter-typed (bukan `workerData`
//! bebas) — field hilang di JS menjadi `undefined` dan gagal validasi
//! dengan pesan yang sama, jadi semantiknya setara.

#![allow(dead_code)]

use crate::open_sse_lib_deepseek_pow_hash::{find_deepseek_pow_nonce, MAX_DEEPSEEK_POW_DIFFICULTY};

/// `workerData` asal: `{challenge, prefix, difficulty}`.
#[derive(Debug, Clone)]
pub struct PowWorkerData {
    pub challenge: String,
    pub prefix: String,
    /// `None` mewakili nilai non-safe-integer / hilang di JS.
    pub difficulty: Option<i64>,
}

/// Padanan entry worker asal. `has_parent_port = false` mewakili
/// `!parentPort` (dijalankan bukan sebagai worker) → error asal.
pub fn run_pow_worker(
    has_parent_port: bool,
    data: &PowWorkerData,
) -> Result<i64, String> {
    if !has_parent_port {
        return Err("DeepSeek PoW worker requires a parent port".to_string());
    }
    let valid_difficulty = data
        .difficulty
        .filter(|d| *d >= 1 && *d <= MAX_DEEPSEEK_POW_DIFFICULTY);
    if data.challenge.is_empty() || data.prefix.is_empty() || valid_difficulty.is_none() {
        return Err("DeepSeek PoW worker received invalid input".to_string());
    }
    Ok(find_deepseek_pow_nonce(
        &data.prefix,
        &data.challenge,
        valid_difficulty.unwrap(),
    ))
}

pub fn module_name() -> &'static str {
    "open-sse/lib/deepseek-pow-worker.mjs"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_requires_parent_port() {
        let data = PowWorkerData {
            challenge: "a".repeat(64),
            prefix: "p_".to_string(),
            difficulty: Some(10),
        };
        assert_eq!(
            run_pow_worker(false, &data).unwrap_err(),
            "DeepSeek PoW worker requires a parent port"
        );
    }

    #[test]
    fn worker_validates_input() {
        let bad = PowWorkerData {
            challenge: "a".repeat(64),
            prefix: "p_".to_string(),
            difficulty: Some(0),
        };
        assert_eq!(
            run_pow_worker(true, &bad).unwrap_err(),
            "DeepSeek PoW worker received invalid input"
        );
        let bad2 = PowWorkerData {
            challenge: "a".repeat(64),
            prefix: "p_".to_string(),
            difficulty: Some(MAX_DEEPSEEK_POW_DIFFICULTY + 1),
        };
        assert_eq!(
            run_pow_worker(true, &bad2).unwrap_err(),
            "DeepSeek PoW worker received invalid input"
        );
    }
}
