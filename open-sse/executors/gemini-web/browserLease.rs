//! Port dari 9router `open-sse/executors/gemini-web/browserLease.js` (59 baris).
//!
//! ponytail (fail-closed browser): tidak ada padanan Playwright di Rust,
//! jadi `acquire_gemini_browser` selalu menolak dengan pesan yang
//! terklasifikasi `is_missing_browser_executable` (pola muse-web.rs) —
//! executor gemini-web memetangkannya ke 503 actionable persis cabang
//! `isMissingBrowserExecutable` asal. State lease (slot/inflight/idle)
//! dipertahankan sebagai struktur data agar upgrade path jelas saat
//! browserPool diport; tidak ada sukses palsu.

#![allow(dead_code)]

use std::sync::Mutex;

/// `GEMINI_WEB_BROWSER_IDLE_MS` asal.
pub const GEMINI_WEB_BROWSER_IDLE_MS: u64 = 60000;

/// Pesan fail-closed — mengandung frasa Playwright `executable doesn't exist`
/// agar `is_missing_browser_executable` mengklasifikannya (pola muse-web.rs).
pub const BROWSER_UNAVAILABLE_MESSAGE: &str =
    "browserType.launch: Executable doesn't exist — Gemini Web needs a Chrome/Chromium binary. \
     Install Google Chrome, set NINEROUTER_BROWSER_BIN or CHROME_PATH to an existing Chrome, \
     or run `npx playwright-core install chromium`.";

/// State lease asal (`slot`, `inflight`, `idleTimer`).
#[derive(Debug, Default)]
pub struct GeminiBrowserLeaseState {
    pub slot_present: bool,
    pub inflight: u32,
    pub idle_pending: bool,
}

static LEASE_STATE: Mutex<Option<GeminiBrowserLeaseState>> = Mutex::new(None);

fn with_state<R>(f: impl FnOnce(&mut GeminiBrowserLeaseState) -> R) -> R {
    let mut guard = LEASE_STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.get_or_insert_with(GeminiBrowserLeaseState::default);
    f(state)
}

/// `acquireGeminiBrowser(launch)` asal — fail-closed di build ini.
pub async fn acquire_gemini_browser() -> Result<(), String> {
    // `clearIdle()` asal.
    with_state(|s| s.idle_pending = false);
    // ponytail: launch Playwright/Chromium belum tersedia di Rust; satu titik
    // fail-closed ini menggantikan launch + reuse slot.
    Err(BROWSER_UNAVAILABLE_MESSAGE.to_string())
}

/// `releaseGeminiBrowser(browser)` asal — jadual idle-close hanya menurunkan
/// counter; browser tidak pernah terakuisisi di build ini.
pub fn release_gemini_browser() {
    with_state(|s| {
        s.inflight = s.inflight.saturating_sub(1);
        if s.inflight == 0 && s.slot_present {
            s.idle_pending = true;
        }
    });
}

/// `resetGeminiBrowserLeaseForTests()` asal.
pub fn reset_gemini_browser_lease_for_tests() {
    with_state(|s| {
        s.slot_present = false;
        s.inflight = 0;
        s.idle_pending = false;
    });
}

/// Snapshot state untuk test.
pub fn lease_state_snapshot() -> (bool, u32, bool) {
    with_state(|s| (s.slot_present, s.inflight, s.idle_pending))
}

pub fn module_name() -> &'static str {
    "open-sse/executors/gemini-web/browserLease.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn acquire_fails_closed() {
        reset_gemini_browser_lease_for_tests();
        let err = acquire_gemini_browser().await.unwrap_err();
        assert!(err.to_lowercase().contains("executable doesn't exist"), "{err}");
        release_gemini_browser();
        let (_, inflight, _) = lease_state_snapshot();
        assert_eq!(inflight, 0);
    }
}
