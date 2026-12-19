//! Port dari 9router `cli/hooks/sqliteRuntime.js` v0.5.123.
//!
//! Adaptasi 9router-rs yang jujur: fungsi ini hanya memastikan direktori runtime
//! `~/.9router-rs/runtime` (Windows `%APPDATA%/9router-rs/runtime`) ada. **Tidak ada**
//! npm install apa pun.
//!
//! ponytail: upstream menginstall `better-sqlite3` dan `sql.js` via npm ke
//! runtime dir karena server upstream adalah Node. Binary Rust 9router-rs tidak
//! membutuhkan keduanya, jadi install sengaja dilewati; status yang
//! dilaporkan adalah keberadaan file apa adanya, bukan hasil install.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub fn module_name() -> &'static str {
    "cli/hooks/sqliteRuntime.js"
}

/// Status runtime SQLite (informatif; bukan hasil install).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SqliteRuntimeStatus {
    /// `better-sqlite3` package + binary `.node` ada di runtime dir.
    pub better_sqlite3: bool,
    /// `sql-wasm.wasm` ada di bundle app atau runtime dir.
    pub sql_js: bool,
}

fn home_dir() -> PathBuf {
    if let Ok(v) = std::env::var("HOME") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    if let Ok(v) = std::env::var("USERPROFILE") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    PathBuf::from(".")
}

fn expand_home(path: &Path) -> PathBuf {
    if let Ok(rest) = path.strip_prefix("~") {
        return home_dir().join(rest);
    }
    path.to_path_buf()
}

/// Data dir 9router-rs: `DATA_DIR` menang, else `~/.9router-rs`
/// (Windows `%APPDATA%/9router-rs`).
pub fn get_data_dir() -> PathBuf {
    if let Ok(v) = std::env::var("DATA_DIR") {
        if !v.trim().is_empty() {
            return expand_home(Path::new(&v));
        }
    }
    if cfg!(windows) {
        if let Ok(appdata) = std::env::var("APPDATA") {
            if !appdata.is_empty() {
                return PathBuf::from(appdata).join("9router-rs");
            }
        }
        return home_dir()
            .join("AppData")
            .join("Roaming")
            .join("9router-rs");
    }
    home_dir().join(".9router-rs")
}

pub fn get_runtime_dir() -> PathBuf {
    get_data_dir().join("runtime")
}

pub fn get_runtime_node_modules() -> PathBuf {
    get_runtime_dir().join("node_modules")
}

/// Pastikan runtime dir ada + `package.json` minimal (upstream
/// `ensureRuntimeDir`). Mengembalikan runtime dir.
pub fn ensure_runtime_dir() -> Result<PathBuf, String> {
    let dir = get_runtime_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("create {}: {e}", dir.display()))?;

    let pkg_path = dir.join("package.json");
    if !pkg_path.is_file() {
        let pkg = serde_json::json!({
            "name": "9router-rs-runtime",
            "version": "1.0.0",
            "private": true,
            "description": "User-writable runtime dir for 9router-rs",
        });
        let text = serde_json::to_string_pretty(&pkg)
            .map_err(|e| format!("serialize runtime package.json: {e}"))?;
        std::fs::write(&pkg_path, text)
            .map_err(|e| format!("write {}: {e}", pkg_path.display()))?;
    }
    Ok(dir)
}

fn has_module(name: &str) -> bool {
    get_runtime_node_modules()
        .join(name)
        .join("package.json")
        .is_file()
}

/// Direktori `app/node_modules` bundle bila ada (exe dir atau cwd).
fn bundled_node_modules() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("app").join("node_modules"));
            candidates.push(dir.join("node_modules"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("app").join("node_modules"));
        candidates.push(cwd.join("cli").join("app").join("node_modules"));
        candidates.push(cwd.join("node_modules"));
    }
    candidates.into_iter().find(|p| p.is_dir())
}

fn is_sql_js_wasm_valid() -> bool {
    if let Some(bundled) = bundled_node_modules() {
        if bundled
            .join("sql.js")
            .join("dist")
            .join("sql-wasm.wasm")
            .is_file()
        {
            return true;
        }
    }
    get_runtime_node_modules()
        .join("sql.js")
        .join("dist")
        .join("sql-wasm.wasm")
        .is_file()
}

fn has_better_sqlite_binary() -> bool {
    let root = get_runtime_node_modules().join("better-sqlite3");
    if root
        .join("build")
        .join("Release")
        .join("better_sqlite3.node")
        .is_file()
    {
        return true;
    }
    // 13.x (N-API) ships prebuilds/<platform>-<arch>.node
    if let Ok(entries) = std::fs::read_dir(root.join("prebuilds")) {
        for entry in entries.flatten() {
            if entry
                .path()
                .extension()
                .map(|e| e == "node")
                .unwrap_or(false)
            {
                return true;
            }
        }
    }
    false
}

/// Pastikan runtime dir ada dan laporkan status file apa adanya.
/// TIDAK menginstall apa pun (lihat doc modul).
pub fn ensure_sqlite_runtime() -> Result<SqliteRuntimeStatus, String> {
    ensure_runtime_dir()?;
    Ok(SqliteRuntimeStatus {
        better_sqlite3: has_module("better-sqlite3") && has_better_sqlite_binary(),
        sql_js: is_sql_js_wasm_valid(),
    })
}

/// Suntikkan runtime/bundled `node_modules` ke `NODE_PATH`
/// (padanan `buildEnvWithRuntime`). Runtime dir hanya disertakan bila
/// benar-benar ada di disk; nilai `NODE_PATH` lama dipertahankan.
pub fn build_env_with_runtime(
    base_env: &HashMap<String, String>,
) -> HashMap<String, String> {
    let mut out = base_env.clone();
    let mut parts: Vec<String> = Vec::new();

    let runtime_nm = get_runtime_node_modules();
    if runtime_nm.is_dir() {
        parts.push(runtime_nm.display().to_string());
    }
    if let Some(bundled) = bundled_node_modules() {
        parts.push(bundled.display().to_string());
    }
    if let Some(existing) = base_env.get("NODE_PATH") {
        if !existing.is_empty() {
            parts.push(existing.clone());
        }
    }
    if !parts.is_empty() {
        out.insert(
            "NODE_PATH".to_string(),
            parts.join(if cfg!(windows) { ";" } else { ":" }),
        );
    }
    out
}
