//! Port dari 9router `open-sse/executors/index.js` (slice Agent E Fase 4).
//!
//! Struktur map provider -> executor khusus dipertahankan mengikuti asal
//! supaya executor khusus bisa ditambah tanpa mengubah API `get_executor`.
//! Untuk slice ini semua provider jatuh ke [`default::DefaultExecutor`]
//! (sama seperti `getExecutor` asal untuk provider tanpa entri khusus);
//! map khusus masih kosong — tambahkan entri di [`SPECIALIZED_PROVIDERS`]
//! saat executor khusus (kiro, cursor, ...) diport, tanpa mengubah signature
//! publik.
//!
//! Tree root area ini adalah file ini sendiri; koordinator mendaftarkannya
//! di `src/main.rs` sebagai:
//!
//! ```ignore
//! #[path = "../open-sse/executors/index.rs"]
//! pub mod open_sse_executors;
//! ```
//!
//! Path publik hasil deklarasi: `crate::open_sse_executors::default::...`,
//! `crate::open_sse_executors::base::...`, `crate::open_sse_executors::get_executor`.
//!
//! Catatan kontrak: trait `ChatExecutor` chatCore memakai `async fn` di trait
//! sehingga tidak dyn-compatible (`Box<dyn ChatExecutor>` tidak bisa dibuat).
//! Karena itu `get_executor` mengembalikan enum konkret [`Executor`] yang
//! mengimplementasikan trait yang sama; pemanggil generik
//! (`handle_chat_core<E: ChatExecutor>(&executor, ...)`) tidak berubah.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::Mutex;

#[path = "base.rs"]
pub mod base;

#[path = "default.rs"]
pub mod default_executor;

pub use base::BaseExecutor;
pub use default_executor::DefaultExecutor;

/// Alias nama modul JS (`./default.js`) di dalam tree ini.
pub use default_executor as default;

/// Provider dengan executor khusus (map `executors` di index.js asal).
/// Slice ini kosong: semua provider memakai default, persis fallback
/// `getExecutor` asal (`if (executors[provider]) ... else DefaultExecutor`).
///
/// ponytail: isi saat executor khusus diport (kiro/cursor/dll. Fase 4+).
pub const SPECIALIZED_PROVIDERS: &[&str] = &[];

/// `hasSpecializedExecutor(provider)`.
pub fn has_specialized_executor(provider: &str) -> bool {
    SPECIALIZED_PROVIDERS.contains(&provider)
}

/// Executor konkret yang dipetakan dari provider seperti `getExecutor` asal.
/// Varian khusus ditambahkan saat executornya diport; menambah varian tidak
/// mengubah signature `get_executor`.
#[derive(Clone)]
pub enum Executor {
    Default(DefaultExecutor),
    /// Fallback untuk provider tanpa executor khusus — sama dengan
    /// `DefaultExecutor(provider)` asal (`getExecutor` fallback).
    Fallback(DefaultExecutor),
}

impl Executor {
    pub fn provider(&self) -> &str {
        match self {
            Executor::Default(e) => e.provider.as_str(),
            Executor::Fallback(e) => e.provider.as_str(),
        }
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for Executor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        match self {
            Executor::Default(e) => e.execute_streaming(req).await,
            Executor::Fallback(e) => e.execute_streaming(req).await,
        }
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        match self {
            Executor::Default(e) => e.execute_json(req).await,
            Executor::Fallback(e) => e.execute_json(req).await,
        }
    }
}

/// Cache `DefaultExecutor` per provider (`defaultCache` di index.js asal).
static DEFAULT_CACHE: Mutex<Option<HashMap<String, DefaultExecutor>>> = Mutex::new(None);

/// `getExecutor(provider)` — JS mapping: `getExecutor -> get_executor`.
pub fn get_executor(provider: &str) -> Executor {
    // ponytail: map khusus kosong di slice ini; struktur dipertahankan agar
    // penambahan executor khusus tidak mengubah API.
    if has_specialized_executor(provider) {
        // unreachable untuk SPECIALIZED_PROVIDERS kosong; jalur ini menjadi
        // dispatch khusus saat map diisi (tambah varian Executor di atas).
        return Executor::Default(DefaultExecutor::new(provider));
    }
    Executor::Fallback(get_or_create_default(provider))
}

/// Default executor ter-cache per provider (clone murah provider+config JSON).
pub fn get_or_create_default(provider: &str) -> DefaultExecutor {
    let mut guard = DEFAULT_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = guard.get_or_insert_with(HashMap::new);
    cache
        .entry(provider.to_string())
        .or_insert_with(|| DefaultExecutor::new(provider))
        .clone()
}

/// Executor default tanpa cache (untuk pemanggil yang butuh instance baru).
pub fn get_default_executor(provider: &str) -> DefaultExecutor {
    DefaultExecutor::new(provider)
}

pub fn module_name() -> &'static str {
    "open-sse/executors/index.js"
}
