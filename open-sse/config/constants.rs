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

// Re-export registry ALL sebagai PROVIDERS hanya untuk verifikasi build di worktree ini.
// Koordinator akan hoist path yang sesuai di main.rs bila perlu.
pub use crate::registry::ALL as PROVIDERS;

// Fungsi bantu: alias cepat ke provider def xiaomi-tokenplan dari registry
// (digunakan oleh providers.rs dalam konteks config).
pub fn config_xiaomi_provider() -> Option<&'static crate::registry::ProviderDef> {
    crate::registry::by_id("xiaomi-tokenplan")
}

pub fn module_name() -> &'static str {
    "open-sse/config/constants.js"
}

// Verifikasi build: konstanta dan alias yang tersedia di sini.
// Catatan: barrel lengkap (`export *`) akan didaftarkan oleh koordinator di src/main.rs;
// file ini sengaja dihanyalah modul kecil yang compile bisa tanpa path luar.
