//! Port 1:1 dari 9router `src/lib/usageDb.js` (7 baris).
//!
//! Shim kompatibilitas: re-export persis daftar nama dari
//! `src/lib/db/index.js` asal — di Rust `src/lib/db/index.rs` (modul
//! `crate::db`, sudah terport penuh). Perilaku shim 1:1, tanpa DB engine baru.
//!
//! Catatan: `statsEmitter` asal adalah EventEmitter; di modul db Rust
//! padanannya `stats_emitter()` (singleton `Arc<StatsEmitter>`). Fungsi yang
//! butuh `&DbPool` mengikuti konvensi port-db (argumen pertama).

pub use crate::db::{
    append_request_log, get_active_requests, get_chart_data, get_recent_logs,
    get_request_detail_by_id, get_request_details, get_usage_history, get_usage_stats,
    save_request_detail, save_request_usage, stats_emitter, track_pending_request,
};

pub fn module_name() -> &'static str {
    "src/lib/usageDb.js"
}
