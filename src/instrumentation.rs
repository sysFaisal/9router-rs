//! Port dari 9router `src/instrumentation.js` (`register()`).
//! Urutan persis asal: initConsoleLogCapture -> installCatalogSource ->
//! startModelCatalogSync. Di Rust: satu panggilan sinkron `register()`.

pub fn module_name() -> &'static str {
    "src/instrumentation.js"
}

/// `register()` asal. Dipanggil sekali saat startup (koordinator wire di
/// `main.rs`: `crate::stub_instrumentation::register()` sebelum router jalan;
/// idempoten via flag internal masing-masing modul).
pub fn register() {
    crate::stub_lib_consoleLogBuffer::init_console_log_capture();
    crate::open_sse_providers_catalog_override::install_catalog_source();
    crate::stub_lib_modelCatalog_sync::start_model_catalog_sync();
}
