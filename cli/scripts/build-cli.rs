//! Port dari 9router `cli/scripts/build-cli.js` v0.5.123, diadaptasi untuk
//! build Rust 9router-rs.
//!
//! Langkah upstream men-build Next.js (`npm run build`) lalu menyalin
//! output standalone + MITM ke `cli/app/`. Build 9router-rs Rust tidak melakukan
//! itu: ia hanya mencari binary server `target/release/9router-rs` dan
//! `vue-dist`, lalu menyalin yang ditemukan ke `cli/app/` dengan pesan
//! eksplisit untuk yang tidak ditemukan. Tidak ada npm/next build.
//!
//! ponytail: tidak ada penyalinan standalone Next.js / vendor-chunks /
//! DeepSeek PoW; tambahkan bila paket CLI kembali membundel server JS.

use std::path::{Path, PathBuf};

pub fn module_name() -> &'static str {
    "cli/scripts/build-cli.js"
}

fn expand_home(path: &Path) -> PathBuf {
    if let Ok(rest) = path.strip_prefix("~") {
        let home = std::env::var("HOME")
            .ok()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        return home.join(rest);
    }
    path.to_path_buf()
}

/// Direktori paket `cli/` (manifest Cargo crate ini).
fn cli_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn cli_app_dir() -> PathBuf {
    if let Ok(v) = std::env::var("NINEROUTER_CLI_APP_DIR") {
        if !v.trim().is_empty() {
            return expand_home(Path::new(&v));
        }
    }
    cli_dir().join("app")
}

fn server_binary_name() -> &'static str {
    if cfg!(windows) {
        "9router-rs.exe"
    } else {
        "9router-rs"
    }
}

/// Salin isi `src` ke `dest` secara rekursif. Symlink dilewati (build
/// artifact hasil cargo/vue tidak bergantung padanya).
fn copy_recursive(src: &Path, dest: &Path) -> Result<usize, String> {
    let mut copied = 0usize;
    let entries = std::fs::read_dir(src)
        .map_err(|e| format!("read {}: {e}", src.display()))?;
    std::fs::create_dir_all(dest)
        .map_err(|e| format!("create {}: {e}", dest.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("read {}: {e}", src.display()))?;
        let file_type = entry
            .file_type()
            .map_err(|e| format!("stat {}: {e}", entry.path().display()))?;
        if file_type.is_symlink() {
            continue;
        }
        let from = entry.path();
        let to = dest.join(entry.file_name());
        if file_type.is_dir() {
            copied += copy_recursive(&from, &to)?;
        } else if file_type.is_file() {
            std::fs::copy(&from, &to)
                .map_err(|e| format!("copy {} -> {}: {e}", from.display(), to.display()))?;
            copied += 1;
        }
    }
    Ok(copied)
}

fn make_executable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

/// Padanan build-cli upstream untuk Rust: salin binary server dan
/// `vue-dist` yang sudah ada ke `cli/app/`. Mengembalikan 1 bila binary
/// server tidak ditemukan (artifact utama), 0 bila binary tersalin
/// (`vue-dist` yang hilang hanya peringatan eksplisit).
pub fn run() -> i32 {
    let cli = cli_dir();
    let root = cli
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let app_dir = cli_app_dir();
    let binary_name = server_binary_name();

    println!("Building 9router-rs CLI package (Rust artifacts)...\n");
    println!(
        "ponytail: upstream build-cli.js ran `npm run build` and copied the Next.js standalone output; skipped here — only Rust artifacts are copied.\n"
    );

    // Binary server: target/release lebih dulu, lalu target/debug.
    let binary_candidates = [
        root.join("target").join("release").join(binary_name),
        root.join("target").join("debug").join(binary_name),
    ];
    let binary_src = binary_candidates.iter().find(|p| p.is_file());
    let mut binary_copied = false;
    match binary_src {
        Some(src) => {
            if let Err(e) = std::fs::create_dir_all(&app_dir) {
                eprintln!("Failed to create {}: {e}", app_dir.display());
                return 1;
            }
            let dest = app_dir.join(binary_name);
            match std::fs::copy(src, &dest) {
                Ok(_) => {
                    make_executable(&dest);
                    println!("Copied server binary: {} -> {}", src.display(), dest.display());
                    binary_copied = true;
                }
                Err(e) => {
                    eprintln!("Failed to copy {}: {e}", src.display());
                    return 1;
                }
            }
        }
        None => {
            eprintln!("Server binary not found; nothing copied for the binary:");
            for cand in &binary_candidates {
                eprintln!("  checked: {}", cand.display());
            }
            eprintln!("Build the server first, e.g. `cargo build --release`.");
        }
    }

    // Dashboard assets: vue-dist di root repo atau di cli/.
    let vue_candidates = [root.join("vue-dist"), cli.join("vue-dist")];
    let vue_src = vue_candidates.iter().find(|p| p.is_dir());
    match vue_src {
        Some(src) => {
            let dest = app_dir.join("vue-dist");
            match copy_recursive(src, &dest) {
                Ok(count) => {
                    println!("Copied vue-dist ({count} files): {} -> {}", src.display(), dest.display());
                }
                Err(e) => {
                    eprintln!("Failed to copy vue-dist: {e}");
                    return 1;
                }
            }
        }
        None => {
            eprintln!("vue-dist not found; dashboard assets are NOT bundled:");
            for cand in &vue_candidates {
                eprintln!("  checked: {}", cand.display());
            }
        }
    }

    if binary_copied {
        println!("\nCLI package staging completed!");
        println!("Output: {}", app_dir.display());
        0
    } else {
        eprintln!("\nCLI package build incomplete: server binary missing (see above).");
        1
    }
}
