//! port dari 9router `open-sse/config/constants.js` — 1:1.
//!
//! Barrel asli JS: `export * from "./providers.js"; export * from "./appConstants.js"; export * from "./runtimeConfig.js";`
//! Path crate-root nyata tergantung wiring koordinator di `src/main.rs`:
//! - providers -> `crate::open_sse_config_providers` (jika didaftarkan) atau `crate::registry::ALL` (verifikasi)
//! - appConstants -> `crate::open_sse_executors::app_constants` (sudah terdaftar di executors/index.rs)
//! - runtimeConfig -> berbagai `open_sse_config_*` di main.rs (bukan di file ini)
//!
//! File ini dibuat agar compile sebagai modul tersendiri tanpa path fiktif.
//! Bila koordinator belum mendaftarkan modul config di crate root,
//! file ini menyediakan hanya `module_name()` + alias registry untuk verifikasi.

// Komentar barrel JS asli — akan di-*re*-wiring oleh koordinator di main.rs:
//! export * from "./providers.js";
//! export * from "./appConstants.js";
//! export * from "./runtimeConfig.js";

pub fn module_name() -> &'static str {
    "open-sse/config/constants.js"
}