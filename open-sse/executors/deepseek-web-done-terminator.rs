//! Port dari 9router `open-sse/executors/deepseek-web-done-terminator.js`.
//!
//! State machine drain/guard untuk menutup SSE kompatibel-OpenAI setelah
//! event `response/status=FINISHED` DeepSeek: upstream yang membiarkan body
//! HTTP tetap terbuka membuat client SDK OpenAI hang menunggu `data: [DONE]`
//! setelah `finish_reason: stop`.
//!
//! File ini helper state machine, BUKAN executor provider: tidak terdaftar
//! di `SPECIALIZED_PROVIDERS` / varian `Executor` / arm `get_executor`.
//!
//! ponytail: `setTimeout`/`clearTimeout` diganti `std::thread` sleep +
//! generation counter (pending/generation dijaga `Mutex`). Standar library
//! saja: jalan di dalam maupun di luar runtime tokio, tanpa crate baru, dan
//! `clear`/`schedule` ulang membatalkan thread lama lewat generation yang
//! tidak cocok. Upgrade path: bila executor pemakai kelak butuh task
//! ter-scope runtime, ganti body thread dengan `tokio::spawn` + sleep —
//! permukaan publik tidak berubah.
//!
//! Mapping nama: `DEEPSEEK_FINISHED_DRAIN_MS` tetap,
//! `createFinishOnceGuard -> create_finish_once_guard` (`finishOnce ->
//! finish_once`, `hasFinished -> has_finished`),
//! `createFinishedDrainScheduler -> create_finished_drain_scheduler`
//! (`scheduleFinishAfterDrain -> schedule_finish_after_drain`,
//! `clearFinishedDrain -> clear_finished_drain`,
//! `isDrainPending -> is_drain_pending`).

#![allow(dead_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// `DEEPSEEK_FINISHED_DRAIN_MS` — jeda setelah `response/status=FINISHED`
/// menunggu `search_results` terakhir sebelum SSE ditutup.
pub const DEEPSEEK_FINISHED_DRAIN_MS: u64 = 750;

/// Membungkus callback penyelesaian stream agar berjalan paling banyak
/// sekali dan tidak pernah melempar panic melewati controller yang mungkin
/// sudah dibatalkan/ditutup client (`createFinishOnceGuard`).
pub struct FinishOnceGuard<F> {
    inner: Arc<FinishOnceGuardInner<F>>,
}

struct FinishOnceGuardInner<F> {
    stream_finished: AtomicBool,
    finish: Mutex<F>,
}

impl<F> Clone for FinishOnceGuard<F> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<F: FnMut()> FinishOnceGuard<F> {
    /// `finishOnce` — logika asal persis: tandai selesai dulu, lalu panggil
    /// callback; panic callback ditelan (JS try/catch kosong).
    pub fn finish_once(&self) {
        // `if (streamFinished) return; streamFinished = true;` — swap
        // atomik menutup race antar pemanggil; panggilan ulangan (termasuk
        // reentrant dari callback itu sendiri) kembali sebelum menyentuh
        // `Mutex`, jadi tidak deadlock.
        if self.inner.stream_finished.swap(true, Ordering::AcqRel) {
            return;
        }
        let mut finish = self
            .inner
            .finish
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _ = catch_unwind(AssertUnwindSafe(|| (*finish)()));
    }

    /// `hasFinished`
    pub fn has_finished(&self) -> bool {
        self.inner.stream_finished.load(Ordering::Acquire)
    }
}

/// `createFinishOnceGuard(finish)`
pub fn create_finish_once_guard<F: FnMut()>(finish: F) -> FinishOnceGuard<F> {
    FinishOnceGuard {
        inner: Arc::new(FinishOnceGuardInner {
            stream_finished: AtomicBool::new(false),
            finish: Mutex::new(finish),
        }),
    }
}

struct DrainState {
    /// `clearTimeout` pada JS: menaikkan generation membatalkan thread
    /// timer yang sedang tidur (thread lama bangun, generation tidak cocok,
    /// callback tidak dipanggil).
    generation: u64,
    /// `finishedDrainTimer !== null`
    pending: bool,
}

/// Menjadwalkan `finish_stream` setelah jendela drain singkat mengikuti
/// `response/status=FINISHED` (`createFinishedDrainScheduler`).
pub struct FinishedDrainScheduler<F> {
    finish_stream: Arc<F>,
    drain_ms: u64,
    state: Arc<Mutex<DrainState>>,
}

impl<F: Fn() + Send + Sync + 'static> FinishedDrainScheduler<F> {
    /// `createFinishedDrainScheduler(finishStream)` dengan drain default
    /// [`DEEPSEEK_FINISHED_DRAIN_MS`].
    pub fn new(finish_stream: F) -> Self {
        Self::with_drain_ms(finish_stream, DEEPSEEK_FINISHED_DRAIN_MS)
    }

    /// `createFinishedDrainScheduler(finishStream, drainMs)`
    pub fn with_drain_ms(finish_stream: F, drain_ms: u64) -> Self {
        Self {
            finish_stream: Arc::new(finish_stream),
            drain_ms,
            state: Arc::new(Mutex::new(DrainState {
                generation: 0,
                pending: false,
            })),
        }
    }

    /// `scheduleFinishAfterDrain` — batalkan timer lama, jadwalkan callback
    /// setelah drain. Callback timer JS menyetel `finishedDrainTimer = null`
    /// sebelum memanggil `finishStream()`, jadi `pending` bersih dulu lalu
    /// callback dipanggil (panic callback ditelan, tidak keluar thread).
    pub fn schedule_finish_after_drain(&self) {
        let generation = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.generation += 1;
            state.pending = true;
            state.generation
        };

        let finish_stream = Arc::clone(&self.finish_stream);
        let state = Arc::clone(&self.state);
        let drain = Duration::from_millis(self.drain_ms);
        let spawned = std::thread::Builder::new().spawn(move || {
            std::thread::sleep(drain);
            let due = {
                let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
                if !state.pending || state.generation != generation {
                    false
                } else {
                    state.pending = false;
                    true
                }
            };
            if due {
                let _ = catch_unwind(AssertUnwindSafe(|| (*finish_stream)()));
            }
        });

        if spawned.is_err() {
            // Fail-open seperti jaminan asal ("stream selalu tertutup"):
            // gagal membuat timer, panggil callback langsung daripada
            // meninggalkan stream menggantung.
            let due = {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if state.pending && state.generation == generation {
                    state.pending = false;
                    true
                } else {
                    false
                }
            };
            if due {
                let finish_stream = &self.finish_stream;
                let _ = catch_unwind(AssertUnwindSafe(|| (*finish_stream)()));
            }
        }
    }

    /// `clearFinishedDrain`
    pub fn clear_finished_drain(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.generation += 1;
        state.pending = false;
    }

    /// `isDrainPending`
    pub fn is_drain_pending(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pending
    }
}

/// `createFinishedDrainScheduler(finishStream)`
pub fn create_finished_drain_scheduler<F>(finish_stream: F) -> FinishedDrainScheduler<F>
where
    F: Fn() + Send + Sync + 'static,
{
    FinishedDrainScheduler::new(finish_stream)
}

/// `createFinishedDrainScheduler(finishStream, drainMs)` dengan drain eksplisit.
pub fn create_finished_drain_scheduler_with_drain_ms<F>(
    finish_stream: F,
    drain_ms: u64,
) -> FinishedDrainScheduler<F>
where
    F: Fn() + Send + Sync + 'static,
{
    FinishedDrainScheduler::with_drain_ms(finish_stream, drain_ms)
}

pub fn module_name() -> &'static str {
    "open-sse/executors/deepseek-web-done-terminator.js"
}
