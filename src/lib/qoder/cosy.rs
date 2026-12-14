//! Port 1:1 dari 9router `src/lib/qoder/cosy.js` (2 baris).
//!
//! Re-export: qoder cosy helpers moved to open-sse/shared/qoder (docs 00 §1b).
//! Implementasi Rust sudah terport penuh di `open-sse/shared/qoder/cosy.rs`
//! (modul crate-root `open_sse_shared_qoder_cosy`, terdaftar di main.rs) —
//! file ini meneruskan nama yang sama persis seperti `export *` asal.

pub use crate::open_sse_shared_qoder_cosy::*;

pub fn module_name() -> &'static str {
    "src/lib/qoder/cosy.js"
}
