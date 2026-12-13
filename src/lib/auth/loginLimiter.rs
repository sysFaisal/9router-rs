//! Port dari 9router `src/lib/auth/loginLimiter.js`.
//!
//! In-memory progressive lockout for dashboard login. Resets on process restart.
//!
//! JS memakai modul-level `Map` global; di Rust bentuk yang sama adalah
//! `LoginLimiter` (Mutex<HashMap>) + `OnceLock` global supaya handler bisa
//! memakai fungsi bebas `check_lock`/`record_fail`/`record_success` seperti
//! asalnya, dan unit test bisa membuat limiter terpisah dengan waktu suntikan.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::HeaderMap;

use super::trustedPeer::{has_trusted_peer_headers, header_get};

const MAX_FAILS_BEFORE_LOCK: i64 = 5;
const LOCK_STEPS_MS: [i64; 4] = [30_000, 120_000, 600_000, 1_800_000]; // 30s, 2m, 10m, 30m
const FAIL_WINDOW_MS: i64 = 60 * 60 * 1000; // 1h since last fail → auto reset

#[derive(Debug, Clone)]
struct Attempt {
    fails: i64,
    lock_until: i64,
    lock_level: usize,
    last_fail_at: i64,
}

#[derive(Debug, Clone, Copy)]
pub struct LockStatus {
    pub locked: bool,
    /// JS: `retryAfter` (detik, ceil). 0 bila tidak terkunci.
    pub retry_after: i64,
}

#[derive(Debug, Clone, Copy)]
pub struct RecordFailResult {
    pub remaining_before_lock: i64,
}

pub struct LoginLimiter {
    attempts: Mutex<HashMap<String, Attempt>>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl LoginLimiter {
    pub fn new() -> Self {
        Self {
            attempts: Mutex::new(HashMap::new()),
        }
    }

    fn lock_map(&self) -> std::sync::MutexGuard<'_, HashMap<String, Attempt>> {
        // Fail-open: poisoned mutex → map kosong sementara (tidak pernah throw
        // keluar seperti RTK hooks); lockout berikutnya tetap jalan.
        self.attempts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn get_entry<'a>(
        map: &'a mut HashMap<String, Attempt>,
        ip: &str,
        now: i64,
    ) -> Option<&'a mut Attempt> {
        // Auto reset if window expired and not currently locked
        let expired = match map.get(ip) {
            Some(e) => {
                e.last_fail_at != 0
                    && now - e.last_fail_at > FAIL_WINDOW_MS
                    && (e.lock_until == 0 || now >= e.lock_until)
            }
            None => false,
        };
        if expired {
            map.remove(ip);
            return None;
        }
        map.get_mut(ip)
    }

    pub fn check_lock_at(&self, ip: &str, now: i64) -> LockStatus {
        let mut map = self.lock_map();
        let Some(e) = Self::get_entry(&mut map, ip, now) else {
            return LockStatus {
                locked: false,
                retry_after: 0,
            };
        };
        if e.lock_until == 0 {
            return LockStatus {
                locked: false,
                retry_after: 0,
            };
        }
        let remaining = e.lock_until - now;
        if remaining <= 0 {
            return LockStatus {
                locked: false,
                retry_after: 0,
            };
        }
        LockStatus {
            locked: true,
            retry_after: (remaining + 999) / 1000,
        }
    }

    pub fn check_lock(&self, ip: &str) -> LockStatus {
        self.check_lock_at(ip, now_ms())
    }

    pub fn record_fail_at(&self, ip: &str, now: i64) -> RecordFailResult {
        let mut map = self.lock_map();
        let existing = Self::get_entry(&mut map, ip, now).cloned();
        let mut e = existing.unwrap_or(Attempt {
            fails: 0,
            lock_until: 0,
            lock_level: 0,
            last_fail_at: 0,
        });
        e.fails += 1;
        e.last_fail_at = now;
        if e.fails >= MAX_FAILS_BEFORE_LOCK {
            let idx = e.lock_level.min(LOCK_STEPS_MS.len() - 1);
            e.lock_until = now + LOCK_STEPS_MS[idx];
            e.lock_level += 1;
            e.fails = 0;
        }
        let result = RecordFailResult {
            remaining_before_lock: (MAX_FAILS_BEFORE_LOCK - e.fails).max(0),
        };
        map.insert(ip.to_string(), e);
        result
    }

    pub fn record_fail(&self, ip: &str) -> RecordFailResult {
        self.record_fail_at(ip, now_ms())
    }

    pub fn record_success(&self, ip: &str) {
        self.lock_map().remove(ip);
    }
}

impl Default for LoginLimiter {
    fn default() -> Self {
        Self::new()
    }
}

// ── Global limiter (port dari modul-level Map JS) ──────────────────────────

static LIMITER: OnceLock<LoginLimiter> = OnceLock::new();

pub fn limiter() -> &'static LoginLimiter {
    LIMITER.get_or_init(LoginLimiter::new)
}

/// `checkLock(ip)` JS.
pub fn check_lock(ip: &str) -> LockStatus {
    limiter().check_lock(ip)
}

/// `recordFail(ip)` JS.
pub fn record_fail(ip: &str) -> RecordFailResult {
    limiter().record_fail(ip)
}

/// `recordSuccess(ip)` JS.
pub fn record_success(ip: &str) {
    limiter().record_success(ip)
}

/// `getClientIp(request)` JS — menerima HeaderMap (pengganti request.headers).
pub fn get_client_ip(headers: &HeaderMap) -> String {
    // Trusted only when custom-server.js proves it stamped the header from the TCP socket;
    // otherwise a client could rotate the value to escape its own lockout bucket.
    if has_trusted_peer_headers(headers) {
        if let Some(real_ip) = header_get(headers, "x-9r-real-ip") {
            if !real_ip.is_empty() {
                return real_ip.to_string();
            }
        }
    }
    // Behind a trusted reverse proxy that overwrites XFF with the real client IP.
    if std::env::var("TRUST_PROXY").map(|v| v == "true").unwrap_or(false) {
        if let Some(xff) = header_get(headers, "x-forwarded-for") {
            if !xff.is_empty() {
                return xff.split(',').next().unwrap_or("").trim().to_string();
            }
        }
    }
    // Direct exposure without custom-server: single bucket so spoofed XFF
    // rotation cannot escape the limiter.
    "unknown".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(*k, HeaderValue::from_str(v).unwrap());
        }
        h
    }

    #[test]
    fn five_fails_lock_with_progressive_steps() {
        let lim = LoginLimiter::new();
        let t0 = 1_000_000_000i64;
        // remainingBeforeLock JS: MAX - fails sesudah reset ke 0 saat lock
        // → 4,3,2,1 lalu 5 (fails direset 0 dan lockUntil terpasang).
        for (i, want) in [4i64, 3, 2, 1, 5].iter().enumerate() {
            let r = lim.record_fail_at("1.2.3.4", t0 + i as i64);
            assert_eq!(r.remaining_before_lock, *want);
        }
        // Step level 0 = 30s dari fail terakhir (t0+4)
        let st = lim.check_lock_at("1.2.3.4", t0 + 4);
        assert!(st.locked);
        assert_eq!(st.retry_after, 30);
        // Masih terkunci 1ms sebelum habis, retryAfter = ceil(1/1000) = 1
        let st = lim.check_lock_at("1.2.3.4", t0 + 4 + 29_999);
        assert!(st.locked);
        assert_eq!(st.retry_after, 1);
        // Lewat lockUntil → tidak terkunci
        let st = lim.check_lock_at("1.2.3.4", t0 + 4 + 30_000);
        assert!(!st.locked);

        // Siklus kedua: level 1 = 120s
        for i in 0..5 {
            lim.record_fail_at("1.2.3.4", t0 + 40_000 + i);
        }
        let st = lim.check_lock_at("1.2.3.4", t0 + 40_004);
        assert!(st.locked);
        assert_eq!(st.retry_after, 120);
    }

    #[test]
    fn window_reset_and_success_clear() {
        let lim = LoginLimiter::new();
        let t0 = 2_000_000_000i64;
        for _ in 0..3 {
            lim.record_fail_at("9.9.9.9", t0);
        }
        assert_eq!(lim.record_fail_at("9.9.9.9", t0).remaining_before_lock, 1);
        // >1h sejak fail terakhir & tidak terkunci → auto reset
        let t1 = t0 + FAIL_WINDOW_MS + 1;
        assert!(!lim.check_lock_at("9.9.9.9", t1).locked);
        assert_eq!(lim.record_fail_at("9.9.9.9", t1).remaining_before_lock, 4);
        // recordSuccess menghapus bucket
        lim.record_success("9.9.9.9");
        assert_eq!(lim.record_fail_at("9.9.9.9", t1).remaining_before_lock, 4);
    }

    #[test]
    fn client_ip_trust_rules() {
        // Satu test untuk semua kasus env agar tidak balapan dengan test lain.
        std::env::remove_var("TRUST_PROXY");
        std::env::remove_var("NINEROUTER_PEER_TOKEN");

        // Tanpa headers → single bucket "unknown"
        assert_eq!(get_client_ip(&HeaderMap::new()), "unknown");
        // XFF spoof tanpa trust → tetap "unknown" (tidak bisa rotasi bucket)
        let h = headers(&[("x-forwarded-for", "5.5.5.5")]);
        assert_eq!(get_client_ip(&h), "unknown");
        // x-9r-real-ip tanpa peer token → tidak dipercaya
        let h = headers(&[("x-9r-real-ip", "6.6.6.6")]);
        assert_eq!(get_client_ip(&h), "unknown");

        // Peer token cocok → x-9r-real-ip dipercaya
        std::env::set_var("NINEROUTER_PEER_TOKEN", "peer-secret-1");
        let h = headers(&[
            ("x-9r-peer-token", "peer-secret-1"),
            ("x-9r-real-ip", "6.6.6.6"),
        ]);
        assert_eq!(get_client_ip(&h), "6.6.6.6");
        std::env::remove_var("NINEROUTER_PEER_TOKEN");

        // TRUST_PROXY=true → entri pertama XFF
        std::env::set_var("TRUST_PROXY", "true");
        let h = headers(&[("x-forwarded-for", "7.7.7.7, 8.8.8.8")]);
        assert_eq!(get_client_ip(&h), "7.7.7.7");
        std::env::remove_var("TRUST_PROXY");
    }
}
