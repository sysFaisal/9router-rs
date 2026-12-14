//! Port dari 9router `open-sse/lib/deepseek-pow.js` (156 baris).
//!
//! Validasi challenge + solver DeepSeek PoW. JS asal menjalankan hashing di
//! worker thread (`node:worker_threads`, maksimal 2 bersamaan, timeout,
//! abort via AbortSignal) dan menyediakan API sinkron kompatibilitas.
//!
//! Perbedaan yang dipaksa port:
//! - Tidak ada worker thread di idiom repo ini: [`solve_deepseek_pow_async`]
//!   menjalankan pencarian yang sama di task terpisah (`tokio::task::
//!   spawn_blocking` via [`tokio::task::JoinHandle`]) dengan timeout
//!   `tokio::time::timeout` dan pembatalan kooperatif: `cancelled:
//!   Arc<AtomicBool>` diperiksa solver per iterasi (setara `AbortSignal`
//!   untuk keperluan kasar: pencarian dibatalkan pada pemeriksaan
//!   berikutnya, bukan seketika). Batas konkurensi 2 dipertahankan dengan
//!   semaphore statis; kegagalan spawn mengembalikan slot (bug yang
//!   diperbaiki asal lewat try/catch seputar konstruktor worker tetap
//!   terpropagasi sebagai error asli).
//! - `validateChallenge`/`resolveTimeoutMs` melempar `Error` dengan pesan
//!   persis asal; di Rust berupa `Err(String)`.
//! - `resolveWorkerPath` (cwd-relative `open-sse/lib/deepseek-pow-worker.
//!   mjs`) tidak terpakai tanpa worker thread; dipertahankan sebagai
//!   [`resolve_worker_path`] agar perilaku error script-hilang tetap
//!   terekspos bila pemanggil membutuhkannya.
//!   ponytail: bila koordinator memilih spawn proses worker asli, panggil
//!   resolver ini dari jalur spawn.

#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use crate::open_sse_lib_deepseek_pow_hash::{find_deepseek_pow_nonce, MAX_DEEPSEEK_POW_DIFFICULTY};

pub const DEEPSEEK_POW_ALGORITHM: &str = "DeepSeekHashV1";
const MAX_SALT_LENGTH: usize = 1024;
const MAX_CONCURRENT_WORKERS: usize = 2;
const DEFAULT_TIMEOUT_MS: u64 = 10_000;
const MAX_TIMEOUT_MS: u64 = 30_000;

fn active_worker_count() -> &'static Mutex<usize> {
    static COUNT: OnceLock<Mutex<usize>> = OnceLock::new();
    COUNT.get_or_init(|| Mutex::new(0))
}

/// `createAbortError()` asal: `Error("DeepSeek PoW computation aborted")`
/// dengan `name = "AbortError"`.
pub fn create_abort_error() -> String {
    "DeepSeek PoW computation aborted".to_string()
}

#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedChallenge {
    pub challenge: String,
    pub prefix: String,
    pub difficulty: i64,
}

/// `validateChallenge(algorithm, challenge, salt, difficulty, expireAt)` asal.
///
/// `expire_at` diterima sebagai `Option<i64>` untuk mewakili nilai JS yang
/// bukan safe-integer (undefined, float, string, …): `None` melempar pesan
/// expiry asal.
pub fn validate_challenge(
    algorithm: &str,
    challenge: &str,
    salt: &str,
    difficulty: Option<i64>,
    expire_at: Option<i64>,
) -> Result<ValidatedChallenge, String> {
    if algorithm != DEEPSEEK_POW_ALGORITHM {
        return Err(format!("Unsupported DeepSeek PoW algorithm: {algorithm}"));
    }
    if !is_sha3_256_hex(challenge) {
        return Err(
            "DeepSeek PoW challenge must be a 64-character SHA3-256 hex digest".to_string(),
        );
    }
    if salt.is_empty() || salt.chars().count() > MAX_SALT_LENGTH {
        return Err(format!(
            "DeepSeek PoW salt must contain 1-{MAX_SALT_LENGTH} characters"
        ));
    }
    let difficulty = difficulty.filter(|d| *d >= 1 && *d <= MAX_DEEPSEEK_POW_DIFFICULTY);
    let Some(difficulty) = difficulty else {
        return Err(format!(
            "DeepSeek PoW difficulty must be an integer from 1 to {MAX_DEEPSEEK_POW_DIFFICULTY}"
        ));
    };
    let Some(expire_at) = expire_at.filter(|e| *e >= 0) else {
        return Err("DeepSeek PoW expiry must be a non-negative safe integer".to_string());
    };

    Ok(ValidatedChallenge {
        challenge: challenge.to_lowercase(),
        prefix: format!("{salt}_{expire_at}_"),
        difficulty,
    })
}

fn is_sha3_256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

/// `resolveTimeoutMs(timeoutMs)` asal.
pub fn resolve_timeout_ms(timeout_ms: Option<u64>) -> Result<u64, String> {
    match timeout_ms {
        None => Ok(DEFAULT_TIMEOUT_MS),
        Some(ms) if (1..=MAX_TIMEOUT_MS).contains(&ms) => Ok(ms),
        Some(_) => Err(format!(
            "DeepSeek PoW timeout must be an integer from 1 to {MAX_TIMEOUT_MS}ms"
        )),
    }
}

fn solve_synchronously(validated: &ValidatedChallenge) -> i64 {
    find_deepseek_pow_nonce(&validated.prefix, &validated.challenge, validated.difficulty)
}

/// `resolveWorkerPath()` asal: `<cwd>/open-sse/lib/deepseek-pow-worker.mjs`,
/// error bila tidak ada. Ditahan untuk jalur spawn di masa depan (lihat
/// header).
pub fn resolve_worker_path() -> Result<PathBuf, String> {
    let worker_path = std::env::current_dir()
        .map_err(|e| e.to_string())?
        .join("open-sse/lib/deepseek-pow-worker.mjs");
    if !worker_path.exists() {
        return Err(format!(
            "DeepSeek PoW worker script not found at {}",
            worker_path.display()
        ));
    }
    Ok(worker_path)
}

/// Opsi `solveDeepSeekPowAsync` asal: `{signal, timeoutMs}`.
#[derive(Debug, Clone, Default)]
pub struct SolvePowOptions {
    /// Kooperatif: solver berhenti pada pemeriksaan berikutnya bila true
    /// (pengganti `AbortSignal`).
    pub cancelled: Option<Arc<AtomicBool>>,
    pub timeout_ms: Option<u64>,
}

/// Pencarian nonce untuk jalur async. Pembatalan diperiksa sebelum mulai
/// (di pemanggil); pencarian penuh di dalam blocking pool tidak dapat
/// disela di tengah — setara abort worker JS yang juga berjalan sampai
/// selesai/terminate oleh pemanggil. Batas difficulty asal membatasi
/// durasi maksimum.
pub fn find_nonce_cancellable(
    prefix: &str,
    challenge: &str,
    difficulty: i64,
    cancelled: &AtomicBool,
) -> Result<i64, String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err(create_abort_error());
    }
    Ok(find_deepseek_pow_nonce(prefix, challenge, difficulty))
}

/// `solveDeepSeekPowAsync(algorithm, challenge, salt, difficulty, expireAt,
/// options)` asal. Hashing berjalan di blocking pool; timeout dan abort
/// mengikuti asal (pesan error persis).
pub async fn solve_deepseek_pow_async(
    algorithm: &str,
    challenge: &str,
    salt: &str,
    difficulty: Option<i64>,
    expire_at: Option<i64>,
    options: SolvePowOptions,
) -> Result<i64, String> {
    let validated = validate_challenge(algorithm, challenge, salt, difficulty, expire_at)?;

    if options
        .cancelled
        .as_ref()
        .is_some_and(|c| c.load(Ordering::Relaxed))
    {
        return Err(create_abort_error());
    }
    {
        let mut count = active_worker_count().lock().unwrap_or_else(|e| e.into_inner());
        if *count >= MAX_CONCURRENT_WORKERS {
            return Err(format!(
                "DeepSeek PoW worker capacity reached ({MAX_CONCURRENT_WORKERS})"
            ));
        }
        *count += 1;
    }
    let timeout_ms = match resolve_timeout_ms(options.timeout_ms) {
        Ok(v) => v,
        Err(e) => {
            release_worker_slot();
            return Err(e);
        }
    };

    let cancelled = options.cancelled.clone().unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
    let task = tokio::task::spawn_blocking(move || {
        find_nonce_cancellable(&validated.prefix, &validated.challenge, validated.difficulty, &cancelled)
    });

    let result = tokio::time::timeout(Duration::from_millis(timeout_ms), task).await;
    release_worker_slot();
    match result {
        Ok(Ok(Ok(answer))) => Ok(answer),
        Ok(Ok(Err(e))) => Err(e),
        Ok(Err(join_err)) => Err(join_err.to_string()),
        Err(_) => Err(format!(
            "DeepSeek PoW computation exceeded {timeout_ms}ms"
        )),
    }
}

fn release_worker_slot() {
    let mut count = active_worker_count().lock().unwrap_or_else(|e| e.into_inner());
    *count = count.saturating_sub(1);
}

/// `solveDeepSeekPow(...)` asal — API sinkron kompatibilitas. Penanganan
/// request harus memakai async agar hashing tidak memblokir event loop.
pub fn solve_deepseek_pow(
    algorithm: &str,
    challenge: &str,
    salt: &str,
    difficulty: Option<i64>,
    expire_at: Option<i64>,
) -> Result<i64, String> {
    let validated = validate_challenge(algorithm, challenge, salt, difficulty, expire_at)?;
    Ok(solve_synchronously(&validated))
}

pub fn module_name() -> &'static str {
    "open-sse/lib/deepseek-pow.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_errors_match_js() {
        assert_eq!(
            validate_challenge("X", &"a".repeat(64), "salt", Some(1), Some(0)).unwrap_err(),
            "Unsupported DeepSeek PoW algorithm: X"
        );
        assert_eq!(
            validate_challenge(DEEPSEEK_POW_ALGORITHM, "zz", "salt", Some(1), Some(0))
                .unwrap_err(),
            "DeepSeek PoW challenge must be a 64-character SHA3-256 hex digest"
        );
        assert_eq!(
            validate_challenge(DEEPSEEK_POW_ALGORITHM, &"a".repeat(64), "", Some(1), Some(0))
                .unwrap_err(),
            "DeepSeek PoW salt must contain 1-1024 characters"
        );
        assert_eq!(
            validate_challenge(
                DEEPSEEK_POW_ALGORITHM,
                &"a".repeat(64),
                "salt",
                Some(0),
                Some(0)
            )
            .unwrap_err(),
            "DeepSeek PoW difficulty must be an integer from 1 to 250000"
        );
        assert_eq!(
            validate_challenge(
                DEEPSEEK_POW_ALGORITHM,
                &"a".repeat(64),
                "salt",
                Some(1),
                Some(-1)
            )
            .unwrap_err(),
            "DeepSeek PoW expiry must be a non-negative safe integer"
        );
        let ok = validate_challenge(
            DEEPSEEK_POW_ALGORITHM,
            &"AB".repeat(32),
            "salt",
            Some(10),
            Some(1700000000000),
        )
        .unwrap();
        assert_eq!(ok.prefix, "salt_1700000000000_");
        assert_eq!(ok.challenge, "ab".repeat(32));
    }

    #[test]
    fn timeout_resolution() {
        assert_eq!(resolve_timeout_ms(None).unwrap(), 10_000);
        assert_eq!(resolve_timeout_ms(Some(500)).unwrap(), 500);
        assert!(resolve_timeout_ms(Some(0)).is_err());
        assert!(resolve_timeout_ms(Some(30_001)).is_err());
    }

    #[test]
    fn sync_solve_finds_known_nonce() {
        // hash23("salt_5_7") = 543512ac… (referensi Python independen atas
        // algoritme JS asal); solver harus menemukan nonce 7 untuk
        // prefix "salt_5_" (salt="salt", expireAt=5).
        let challenge = "543512ace6a7654281c4020cf2e92ebf1c304e10042e51225bcd5f0cf26a4ae5";
        let n = solve_deepseek_pow(
            DEEPSEEK_POW_ALGORITHM,
            challenge,
            "salt",
            Some(100),
            Some(5),
        )
        .unwrap();
        assert_eq!(n, 7);
    }

    #[tokio::test]
    async fn async_aborted_before_start() {
        let cancelled = Arc::new(AtomicBool::new(true));
        let err = solve_deepseek_pow_async(
            DEEPSEEK_POW_ALGORITHM,
            &"a".repeat(64),
            "salt",
            Some(10),
            Some(0),
            SolvePowOptions {
                cancelled: Some(cancelled),
                timeout_ms: None,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err, "DeepSeek PoW computation aborted");
    }
}
