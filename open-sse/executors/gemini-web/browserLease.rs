//! Port dari 9router `open-sse/executors/gemini-web/browserLease.js` (59 baris).
//!
//! Satu browser bersama via `browserPool` (kunci `gemini-web:lease`):
//! `acquire_gemini_browser` me-reuse slot yang masih hidup
//! (`inflight += 1`), menutup slot mati lalu launch baru
//! `{headless: true}`; `release_gemini_browser` menurunkan inflight dan
//! pada 0 menandai idle — timer nyata menutup slot sesudah
//! `GEMINI_WEB_BROWSER_IDLE_MS`. Validasi binary dari
//! `launch_chromium_with_fallback`: absen -> pesan missing-binary
//! terklasifikasi `is_missing_browser_executable`; error launch lain
//! generik `"Gemini Web browser launch failed"` (values-free: tanpa
//! cookie/path/prompt).
//!
//! ponytail: asal memakai satu proses dengan context baru per request;
//! pool per-proses di sini mengembalikan satu target yang sama, jadi
//! cookie di-seed ulang tiap turn pada context yang sama (nama cookie
//! yang sama menimpa). Upgrade path: context/target CDP terpisah per
//! request di atas satu proses bersama (lihat browserPool.rs).
//! ponytail: dua acquire konkuren yang sama-sama miss bisa sama-sama
//! masuk launch; browserPool dedup pembuatan per key dan pemenang kedua
//! di sini menggabungkan inflight ke slot yang sudah ada.

#![allow(dead_code)]

use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::open_sse_executors::browser_executable_check::launch_chromium_with_fallback;
use crate::open_sse_services_browser_pool::{
    acquire_browser_context, default_browser_launcher, open_page_for_key, release_browser_context,
    BrowserContextHandle, BrowserContextOptions, CdpContextHandle,
};

/// `GEMINI_WEB_BROWSER_IDLE_MS` asal.
pub const GEMINI_WEB_BROWSER_IDLE_MS: u64 = 60000;

/// Kunci pool browser lease ini.
pub const LEASE_KEY: &str = "gemini-web:lease";

/// Pesan missing-binary — mengandung frasa `Executable doesn't exist`
/// agar `is_missing_browser_executable` mengklasifikasinya (pola
/// muse-web.rs); dipakai executor gemini-web untuk 503 actionable.
pub const BROWSER_UNAVAILABLE_MESSAGE: &str =
    "browserType.launch: Executable doesn't exist — Gemini Web needs a Chrome/Chromium binary. \
     Install Google Chrome, set NINEROUTER_BROWSER_BIN or CHROME_PATH to an existing Chrome, \
     or run `npx playwright-core install chromium`.";

/// Error launch generik (values-free).
const GENERIC_LAUNCH_ERROR: &str = "Gemini Web browser launch failed";

/// Slot lease asal (`slot = { launch, browser }` + counter module-level).
pub struct GeminiBrowserSlot {
    pub handle: Arc<CdpContextHandle>,
    pub inflight: u32,
    pub idle_pending: bool,
}

static SLOT: Mutex<Option<GeminiBrowserSlot>> = Mutex::new(None);
static IDLE_TIMER_ACTIVE: AtomicBool = AtomicBool::new(false);
static IDLE_SEQ: AtomicU64 = AtomicU64::new(0);

fn lock_slot() -> std::sync::MutexGuard<'static, Option<GeminiBrowserSlot>> {
    SLOT.lock().unwrap_or_else(|e| e.into_inner())
}

fn slot_alive(handle: &Arc<CdpContextHandle>) -> bool {
    <CdpContextHandle as BrowserContextHandle>::is_connected(handle)
}

/// `clearIdle()` asal.
fn clear_idle() {
    if let Some(slot) = lock_slot().as_mut() {
        slot.idle_pending = false;
    }
}

fn still_idle() -> bool {
    matches!(lock_slot().as_ref(), Some(slot) if slot.inflight == 0 && slot.idle_pending)
}

/// Tutup slot + context pool (handle di-drop di luar lock).
fn close_slot() {
    let old = lock_slot().take();
    release_browser_context(LEASE_KEY);
    drop(old);
}

/// Idle timer nyata: satu task `tokio::spawn` (guard `AtomicBool`) yang
/// tidur `GEMINI_WEB_BROWSER_IDLE_MS`; bila masih idle saat bangun,
/// slot ditutup. Aktivitas di tengah tidur (seq berubah) mengulang
/// jendela penuh bila kembali idle.
fn schedule_idle_close() {
    IDLE_SEQ.fetch_add(1, Ordering::SeqCst);
    if IDLE_TIMER_ACTIVE.swap(true, Ordering::SeqCst) {
        return;
    }
    if tokio::runtime::Handle::try_current().is_err() {
        IDLE_TIMER_ACTIVE.store(false, Ordering::SeqCst);
        return;
    }
    tokio::spawn(async {
        loop {
            let seq = IDLE_SEQ.load(Ordering::SeqCst);
            tokio::time::sleep(std::time::Duration::from_millis(GEMINI_WEB_BROWSER_IDLE_MS)).await;
            if IDLE_SEQ.load(Ordering::SeqCst) != seq {
                if still_idle() {
                    continue;
                }
                break;
            }
            if still_idle() {
                close_slot();
            }
            break;
        }
        IDLE_TIMER_ACTIVE.store(false, Ordering::SeqCst);
        // Bangun ulang bila release terjadi di celah sesudah keputusan
        // berhenti tetapi sebelum flag dibersihkan (lost wakeup).
        if still_idle() {
            schedule_idle_close();
        }
    });
}

fn map_launch_error(err: String) -> String {
    if crate::open_sse_executors::browser_executable_check::is_missing_browser_executable(Some(
        &err,
    )) {
        err
    } else {
        GENERIC_LAUNCH_ERROR.to_string()
    }
}

/// Launch nyata: validasi binary -> pool acquire -> handle page.
async fn launch_real_gemini_browser() -> Result<Arc<CdpContextHandle>, String> {
    let launch_options = launch_chromium_with_fallback(true)?;
    let options = BrowserContextOptions {
        headless: Some(true),
        executable_path: launch_options.executable_path,
        ..Default::default()
    };
    let launcher = default_browser_launcher();
    acquire_browser_context(LEASE_KEY, &options, &launcher)
        .await
        .map_err(map_launch_error)?;
    open_page_for_key(LEASE_KEY, true)
        .await
        .map_err(|_| GENERIC_LAUNCH_ERROR.to_string())
}

/// Inti `acquireGeminiBrowser(launch)` asal dengan produser handle yang
/// dapat diinjeksi (test memakai handle palsu + counter launch).
pub(crate) async fn acquire_gemini_browser_with<Fut>(
    launch: impl FnOnce() -> Fut,
) -> Result<Arc<CdpContextHandle>, String>
where
    Fut: Future<Output = Result<Arc<CdpContextHandle>, String>>,
{
    clear_idle();
    {
        let mut guard = lock_slot();
        if let Some(slot) = guard.as_mut() {
            if slot_alive(&slot.handle) {
                slot.inflight += 1;
                slot.idle_pending = false;
                return Ok(slot.handle.clone());
            }
        }
    }
    // Slot ada tetapi mati (atau absen): tutup lama, lalu launch baru.
    close_slot();
    let handle = launch().await?;
    let mut guard = lock_slot();
    if let Some(slot) = guard.as_mut() {
        if slot_alive(&slot.handle) {
            // Acquire konkuren lain memenangkan launch: gabung inflight.
            slot.inflight += 1;
            slot.idle_pending = false;
            return Ok(slot.handle.clone());
        }
    }
    *guard = Some(GeminiBrowserSlot {
        handle: handle.clone(),
        inflight: 1,
        idle_pending: false,
    });
    Ok(handle)
}

/// `acquireGeminiBrowser(launch)` asal dengan launcher nyata browserPool.
pub async fn acquire_gemini_browser() -> Result<Arc<CdpContextHandle>, String> {
    acquire_gemini_browser_with(launch_real_gemini_browser).await
}

/// Lock turn global: lease hanya menyimpan SATU page bersama
/// (browserPool fase 1, satu proses per konteks) sehingga dua turn
/// konkuren akan saling menimpa cookie/prompt di page yang sama
/// (cross-account bleed). Turn diserialkan di sini; upgrade path
/// adalah target CDP per-request di browserPool.
///
/// ponytail: RAII guard [`BrowserLeaseGuard`] memegang lock ini dan
/// melepaskan lease saat drop, sehingga future turn yang dibatalkan
/// (client disconnect) tidak meninggalkan inflight macet.
static TURN_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Guard turn gemini-web: acquire slot + pegang turn-lock; drop
/// melepaskan keduanya (release + unlock). Akuisisi lock SEBELUM
/// acquire slot agar antrean yang menunggu lock tidak menaikkan
/// inflight lalu mati saat menunggu.
pub struct BrowserLeaseGuard {
    _turn: tokio::sync::MutexGuard<'static, ()>,
}

impl BrowserLeaseGuard {
    /// Ambil satu turn ter-serialisasi. Err = error akuisisi lease
    /// (klasifikasi missing-binary/generic sama seperti sebelumnya).
    pub async fn acquire() -> Result<(Self, Arc<CdpContextHandle>), String> {
        let turn = TURN_LOCK.lock().await;
        match acquire_gemini_browser().await {
            Ok(handle) => Ok((
                BrowserLeaseGuard { _turn: turn },
                handle,
            )),
            Err(message) => Err(message),
        }
    }
}

impl Drop for BrowserLeaseGuard {
    fn drop(&mut self) {
        release_gemini_browser();
    }
}

/// `releaseGeminiBrowser()` asal (tanpa argumen browser — kompat):
/// turunkan inflight; pada 0 tandai idle dan jadwalkan idle-close.
pub fn release_gemini_browser() {
    let schedule = {
        let mut guard = lock_slot();
        match guard.as_mut() {
            Some(slot) => {
                slot.inflight = slot.inflight.saturating_sub(1);
                if slot.inflight == 0 {
                    slot.idle_pending = true;
                    true
                } else {
                    false
                }
            }
            None => false,
        }
    };
    if schedule {
        schedule_idle_close();
    }
}

/// `resetGeminiBrowserLeaseForTests()` asal: batalkan timer (seq bump),
/// inflight kembali 0 lewat penutupan slot, tutup slot + context pool.
pub async fn reset_gemini_browser_lease_for_tests() {
    IDLE_TIMER_ACTIVE.store(false, Ordering::SeqCst);
    IDLE_SEQ.fetch_add(1, Ordering::SeqCst);
    close_slot();
}

/// Snapshot state untuk test: `(slot_present, inflight, idle_pending)`.
pub fn lease_state_snapshot() -> (bool, u32, bool) {
    match lock_slot().as_ref() {
        Some(slot) => (true, slot.inflight, slot.idle_pending),
        None => (false, 0, false),
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/gemini-web/browserLease.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open_sse_services_browser_pool::{
        BrowserLaunchOptions, BrowserLauncher, FailClosedBrowserLauncher,
    };
    use std::sync::atomic::AtomicU32;

    #[cfg(unix)]
    async fn fake_handle() -> Arc<CdpContextHandle> {
        use crate::open_sse_services_web_login::CdpConn;
        use std::process::Stdio;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        tokio::spawn(async move {
            if let Ok((stream, _)) = listener.accept().await {
                if let Ok(_ws) = tokio_tungstenite::accept_async(stream).await {
                    std::future::pending::<()>().await;
                }
            }
        });
        let conn = CdpConn::connect(&format!("ws://{addr}/devtools/browser"))
            .await
            .expect("loopback ws connect");
        let child = tokio::process::Command::new("sleep")
            .arg("60")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .expect("spawn sleep");
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let profile_dir = std::env::temp_dir().join(format!(
            "9router-rs-gemini-lease-test-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&profile_dir).expect("profile dir");
        Arc::new(CdpContextHandle {
            conn: Arc::new(tokio::sync::Mutex::new(conn)),
            session_id: "fake-session".to_string(),
            target_id: "fake-target".to_string(),
            browser_context_id: None,
            child: Arc::new(Mutex::new(Some(child))),
            profile_dir,
            closed: Arc::new(AtomicBool::new(false)),
        })
    }

    #[cfg(unix)]
    async fn acquire_fake(
        launches: &Arc<AtomicU32>,
        handle: Arc<CdpContextHandle>,
    ) -> Arc<CdpContextHandle> {
        let launches = launches.clone();
        acquire_gemini_browser_with(move || async move {
            launches.fetch_add(1, Ordering::SeqCst);
            Ok(handle)
        })
        .await
        .expect("fake acquire")
    }

    // Satu test sekuensial: state lease global tidak aman antar-test paralel.
    #[cfg(unix)]
    #[tokio::test]
    async fn lease_lifecycle_mapping_and_missing_binary() {
        // Error mapping: launcher fail-closed -> generik; pesan
        // missing-binary diteruskan apa adanya (terklasifikasi).
        let launcher = FailClosedBrowserLauncher;
        let opts = BrowserLaunchOptions {
            headless: true,
            executable_path: None,
            args: vec![],
        };
        let err = launcher
            .launch(&opts, true)
            .await
            .err()
            .expect("FailClosedBrowserLauncher must fail");
        assert_eq!(map_launch_error(err), GENERIC_LAUNCH_ERROR);
        let missing =
            map_launch_error("chromium.launch: Executable doesn't exist at /x".to_string());
        assert!(missing.contains("Executable doesn't exist"), "{missing}");

        reset_gemini_browser_lease_for_tests().await;
        assert_eq!(lease_state_snapshot(), (false, 0, false));

        // Acquire dua kali -> satu launch, handle sama, inflight 2.
        let launches = Arc::new(AtomicU32::new(0));
        let first = acquire_fake(&launches, fake_handle().await).await;
        assert_eq!(launches.load(Ordering::SeqCst), 1);
        assert_eq!(lease_state_snapshot(), (true, 1, false));
        let second = acquire_fake(&launches, fake_handle().await).await;
        assert_eq!(
            launches.load(Ordering::SeqCst),
            1,
            "slot hidup dipakai ulang"
        );
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(lease_state_snapshot(), (true, 2, false));

        // Release menurunkan inflight; pada 0 menandai idle.
        release_gemini_browser();
        assert_eq!(lease_state_snapshot(), (true, 1, false));
        release_gemini_browser();
        assert_eq!(lease_state_snapshot(), (true, 0, true));

        // Reset membersihkan slot/inflight/idle.
        drop(first);
        drop(second);
        reset_gemini_browser_lease_for_tests().await;
        assert_eq!(lease_state_snapshot(), (false, 0, false));

        // Sesudah reset, acquire meluncurkan lagi.
        let third = acquire_fake(&launches, fake_handle().await).await;
        assert_eq!(launches.load(Ordering::SeqCst), 2);
        assert_eq!(lease_state_snapshot(), (true, 1, false));
        drop(third);
        reset_gemini_browser_lease_for_tests().await;

        // Binary absen (env eksplisit invalid) -> Err missing-binary
        // terklasifikasi, tanpa launch nyata.
        let previous = std::env::var_os("NINEROUTER_BROWSER_BIN");
        std::env::set_var(
            "NINEROUTER_BROWSER_BIN",
            "/nonexistent-9router-rs/no-chrome-here",
        );
        let result = acquire_gemini_browser().await;
        match previous {
            Some(v) => std::env::set_var("NINEROUTER_BROWSER_BIN", v),
            None => std::env::remove_var("NINEROUTER_BROWSER_BIN"),
        }
        let err = result
            .err()
            .expect("acquire with missing binary must fail");
        assert!(
            err.to_lowercase().contains("executable doesn't exist"),
            "{err}"
        );
        assert_eq!(lease_state_snapshot(), (false, 0, false));
    }
}
