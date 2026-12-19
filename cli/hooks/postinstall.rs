//! Port dari 9router `cli/hooks/postinstall.js` v0.5.123.
//!
//! Hanya memastikan `~/.9router-rs/runtime` ada dan mencetak status jujur.
//! Tidak ada network, tidak ada npm install (binary Rust tidak butuh
//! `better-sqlite3`; tray systray2 tidak diunduh).

pub fn module_name() -> &'static str {
    "cli/hooks/postinstall.js"
}

/// Padanan postinstall upstream; selalu exit 0 kecuali dipanggil lewat
/// `npx 9router-rs …` (`npm_command=exec`) yang juga langsung 0 tanpa kerja.
pub fn run() -> i32 {
    // `npx 9router-rs …` (npm_command=exec) adalah one-shot — lewati warm-up,
    // sama seperti upstream.
    if std::env::var("npm_command").map(|v| v == "exec").unwrap_or(false) {
        return 0;
    }

    match crate::sqlite_runtime::ensure_sqlite_runtime() {
        Ok(status) => {
            let dir = crate::sqlite_runtime::get_runtime_dir();
            if status.better_sqlite3 || status.sql_js {
                println!("[9router-rs] runtime ready: {}", dir.display());
            } else {
                println!(
                    "[9router-rs] runtime dir ready: {} (Rust binary needs no better-sqlite3/sql.js install)",
                    dir.display()
                );
            }
        }
        Err(e) => {
            eprintln!("[9router-rs] runtime warm-up skipped: {e}");
        }
    }

    match crate::tray_runtime::ensure_tray_runtime() {
        Ok(_) => {}
        Err(e) => {
            eprintln!("[9router-rs] tray runtime skipped: {e}");
        }
    }

    0
}
