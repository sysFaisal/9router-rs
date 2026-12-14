//! Port 1:1 dari 9router `src/lib/qoder/constants.js` (2 baris).
//!
//! Re-export: qoder constants moved to open-sse/shared/qoder
//! (open-sse self-contained, docs 00 §1b). Implementasi Rust sudah terport
//! penuh di `open-sse/shared/qoder/constants.rs` (modul crate-root
//! `open_sse_shared_qoder_constants`, terdaftar di main.rs) — file ini
//! meneruskan nama yang sama persis seperti `export *` asal.

pub use crate::open_sse_shared_qoder_constants::*;

pub fn module_name() -> &'static str {
    "src/lib/qoder/constants.js"
}
