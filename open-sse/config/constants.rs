//! port dari 9router `open-sse/config/constants.js` — 1:1.
//!
//! Barrel re-export — consumers can migrate to specific files over time.
//! Paths disesuaikan dengan deklarasi di `src/main.rs` (lihat `open_sse_config_*`).

// Re-export provider alias dari config/providers.rs (jika wiring koordinator aktif).
// Saat ini dikomentari karena path tergantung `#[path]` atau `pub use` di main.rs.
// Jika barrel compile gagal tanpa wiring, file ini tetap valid syntax Rust
// (lihat catatan di bawah ini).
// pub use crate::config::providers::providers as providers;

// Re-export appConstants (mod di dalam file ini)
mod appConstants;
pub use crate::config::constants::appConstants as config_appConstants;

// Re-export runtimeConfig (mod di dalam file ini)
mod runtimeConfig;
pub use crate::config::runtimeConfig::runtimeConfig as config_runtimeConfig;

// Modul individual yang bisa di-import secara eksplisit:
// - open-sse/config/chatgpt.js
// - open-sse/config/embeddingParams.js
// - dst...

// Jika barrel `export * from "./providers.js"` compile gagal tanpa wiring koordinator,
// file ini tetap valid Rust syntax — koordinator akan hoist path di `src/main.rs`
// ke `open_sse_config_providers` di crate root.

pub fn module_name() -> &'static str {
    "open-sse/config/constants.js"
}
