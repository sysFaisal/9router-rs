//! Port dari 9router `open-sse/services/tokenRefresh/dedup.js` (31 baris).
//!
//! Semantik `dedupRefresh` persis asal:
//! - `oldToken` kosong -> `fn()` langsung (tanpa cache).
//! - Ada entri in-flight (promise belum selesai) -> kembalikan promise yang
//!   sama (semua pemanggil berbagi hasil/reject leader).
//! - Ada entri selesai dan `expiresAt > now` -> kembalikan result tersimpan
//!   (hasil `null` ikut ter-cache seperti asal).
//! - Kedaluwarsa -> hapus, jalankan `fn` baru.
//! - `fn` throw -> entri dihapus, error diteruskan ke semua waiter.
//!
//! Di Rust: promise JS dipetakan ke sel bersama [`InflightCell`] (Arc +
//! `tokio::sync::Notify`, pola yang sama dengan `shared/mimoAccount.rs`).
//! Leader menulis hasil final (atau error) ke sel lalu `notify_waiters`;
//! waiter membaca state, bukan permit, sehingga tidak ada missed-wakeup.
//! Refresh token tidak pernah masuk log — hanya provider yang di-log,
//! persis teks log asal.
//!
//! ponytail: tidak ada crate dedup baru; `futures-util`/`tokio` yang sudah
//! ada cukup. Cache adalah in-memory murni seperti asal (Map global).

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::sync::Notify;

/// `REFRESH_RESULT_TTL_MS` asal.
pub const REFRESH_RESULT_TTL_MS: u64 = 10_000;

/// Sel bersama satu refresh in-flight (promise JS).
struct InflightCell {
    state: Mutex<InflightState>,
    notify: Notify,
}

struct InflightState {
    done: bool,
    result: Option<serde_json::Value>,
    error: Option<String>,
}

impl InflightCell {
    fn new() -> Self {
        InflightCell {
            state: Mutex::new(InflightState {
                done: false,
                result: None,
                error: None,
            }),
            notify: Notify::new(),
        }
    }

    async fn wait_result(&self) -> Result<Option<serde_json::Value>, String> {
        loop {
            {
                let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if guard.done {
                    return match &guard.error {
                        Some(e) => Err(e.clone()),
                        None => Ok(guard.result.clone()),
                    };
                }
            }
            self.notify.notified().await;
        }
    }

    fn finish(&self, outcome: Result<Option<serde_json::Value>, String>) {
        {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.done = true;
            match outcome {
                Ok(result) => {
                    guard.result = result;
                    guard.error = None;
                }
                Err(error) => {
                    guard.result = None;
                    guard.error = Some(error);
                }
            }
        }
        self.notify.notify_waiters();
    }
}

/// Entri cache asal: `{ promise }` saat in-flight, `{ result, expiresAt }`
/// setelah selesai.
enum CacheEntry {
    Inflight(Arc<InflightCell>),
    Done {
        result: Option<serde_json::Value>,
        expires_at_ms: u128,
    },
}

fn cache() -> &'static Mutex<HashMap<String, CacheEntry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, CacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `dedupRefresh(provider, oldToken, fn)` asal (log JS diganti tracing target
/// `"TOKEN_REFRESH"` persis teks asal; token tidak pernah di-log).
///
/// Mengembalikan hasil `fn` (atau hasil bersama leader/cache) sebagai
/// `Result<Option<Value>, String>`: `Ok(None)` = asal `null`,
/// `Err` = asal throw.
pub async fn dedup_refresh<F, Fut>(
    provider: &str,
    old_token: &str,
    f: F,
) -> Result<Option<serde_json::Value>, String>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<Option<serde_json::Value>, String>>,
{
    if old_token.is_empty() {
        return f().await;
    }
    let key = format!("{provider}:{old_token}");
    // Keputusan diambil di scope terpisah agar std MutexGuard tidak pernah
    // terbawa lintas .await (future handler harus Send untuk axum).
    enum Decision {
        Wait(Arc<InflightCell>),
        Cached(Option<serde_json::Value>),
        Run,
    }
    let decision = {
        let now = now_ms();
        let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
        match guard.get(&key) {
            Some(CacheEntry::Inflight(cell)) => Decision::Wait(cell.clone()),
            Some(CacheEntry::Done { result, expires_at_ms }) if *expires_at_ms > now => {
                Decision::Cached(result.clone())
            }
            Some(_) => {
                guard.remove(&key);
                Decision::Run
            }
            None => Decision::Run,
        }
    };
    match decision {
        Decision::Wait(cell) => {
            tracing::info!(target: "TOKEN_REFRESH", "Reusing in-flight refresh for {provider}");
            return cell.wait_result().await;
        }
        Decision::Cached(result) => {
            tracing::info!(target: "TOKEN_REFRESH", "Reusing recent refresh result for {provider}");
            return Ok(result);
        }
        Decision::Run => {}
    }

    let cell = Arc::new(InflightCell::new());
    {
        let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(key.clone(), CacheEntry::Inflight(cell.clone()));
    }
    let outcome = f().await;
    match &outcome {
        Ok(result) => {
            let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
            guard.insert(
                key,
                CacheEntry::Done {
                    result: result.clone(),
                    expires_at_ms: now_ms() + REFRESH_RESULT_TTL_MS as u128,
                },
            );
        }
        Err(_) => {
            let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
            guard.remove(&key);
        }
    }
    cell.finish(outcome.clone());
    outcome
}

pub fn module_name() -> &'static str {
    "open-sse/services/tokenRefresh/dedup.js"
}
