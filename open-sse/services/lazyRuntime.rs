//! ponytail: port dari 9router `open-sse/services/lazyRuntime.js`
//!
//! Di JS: lazy-load playwright-core/wreq-js dari npm runtime dir (download
//! on demand via `npm install` di `<DATA_DIR>/runtime`, import via file URL).
//! Di Rust binary ini tidak ada padanan npm runtime: versi yang dideklarasikan
//! tetap persis asal (`LAZY_DEP_VERSIONS`), dan pemuatan nyata JS
//! (createRequire/import file URL) tidak punya artefak — `load_runtime_dep`
//! mengembalikan error manual-install hint persis pola asal (tanpa npm).
//! `parseVersion`/`isBelowFloor`/`readRuntimeVersion`/`getRuntimeDir`/
//! `npmInstall` args/manifest/`installIntoRuntime` unwrap-logic-name
//! dip port 1:1 sebagai helper murni/fs; `load()` JS (dynamic import) tidak
//! pernah sukses di binary Rust — kegagalan permukaan persis cabang
//! "is missing and the on-demand install failed" asal.
//! ponytail: upgrade path — bila runtime JS eksternal pernah dibutuhkan,
//! hidupkan spawn npm di sini (stdlib `std::process::Command` args sama).

use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

// Keep in sync with package.json devDependencies.
pub const LAZY_DEP_VERSIONS: &[(&str, &str)] = &[
    ("playwright-core", "^1.62.1"),
    ("wreq-js", "^3.3.0"),
];

fn lazy_dep_version(pkg: &str) -> Option<&'static str> {
    LAZY_DEP_VERSIONS.iter().find(|(k, _)| *k == pkg).map(|(_, v)| *v)
}

// Parse "^x.y.z" / "x.y.z" into a comparable tuple; null when unparseable.
pub fn parse_version(raw: &str) -> Option<[u64; 3]> {
    // asal: String(raw || "").match(/(\d+)\.(\d+)\.(\d+)/) — kemunculan pertama.
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            // coba parse tiga segmen digit dari i
            let mut parts = [0u64; 3];
            let mut pos = i;
            let mut ok = true;
            for seg in 0..3 {
                let start = pos;
                while pos < bytes.len() && bytes[pos].is_ascii_digit() {
                    pos += 1;
                }
                if start == pos {
                    ok = false;
                    break;
                }
                parts[seg] = raw[start..pos].parse().ok()?;
                if seg < 2 {
                    if pos >= bytes.len() || bytes[pos] != b'.' {
                        ok = false;
                        break;
                    }
                    pos += 1;
                }
            }
            if ok {
                return Some(parts);
            }
        }
        i += 1;
    }
    None
}

// A runtime-dir copy older than the declared floor is reinstalled (e.g. wreq-js <3.3.0 leaks aborted streams).
pub fn is_below_floor(installed: Option<&str>, range: Option<&str>) -> bool {
    let (Some(installed), Some(range)) = (installed, range) else {
        return false;
    };
    let (Some(have), Some(want)) = (parse_version(installed), parse_version(range)) else {
        return false;
    };
    for i in 0..3 {
        if have[i] != want[i] {
            return have[i] < want[i];
        }
    }
    false
}

pub fn read_runtime_version(pkg: &str) -> Option<String> {
    let path = get_runtime_dir()
        .join("node_modules")
        .join(pkg)
        .join("package.json");
    let text = std::fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    v.get("version").and_then(|x| x.as_str()).map(str::to_string)
}

pub fn get_runtime_dir() -> PathBuf {
    writable_data_dir().join("runtime")
}

/// Padanan `getWritableDataDir()` (utils/writableDataDir.js asal):
/// DATA_DIR → ~/.9router → tmpdir/9router → cwd, mkdir+cek tulis pertama yang lolos.
pub fn writable_data_dir() -> PathBuf {
    use std::sync::OnceLock;
    static CACHED: OnceLock<PathBuf> = OnceLock::new();
    CACHED
        .get_or_init(|| {
            let mut candidates: Vec<PathBuf> = Vec::new();
            if let Ok(d) = std::env::var("DATA_DIR") {
                if !d.is_empty() {
                    candidates.push(PathBuf::from(d));
                }
            }
            if let Some(home) = home_dir() {
                candidates.push(home.join(".9router"));
            }
            candidates.push(std::env::temp_dir().join("9router"));
            for base in &candidates {
                if std::fs::create_dir_all(base).is_ok() && is_writable(base) {
                    return base.clone();
                }
            }
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
        })
        .clone()
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|p| !p.as_os_str().is_empty())
}

fn is_writable(dir: &std::path::Path) -> bool {
    // accessSync(W_OK) asal ≈ probe tulis file temp lalu hapus.
    let probe = dir.join(".9router-write-probe");
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

// createRequire must be fetched at runtime for published builds to work.
// Di Rust tidak ada createRequire; helper penanda modul hilang dipertahankan.
pub fn is_module_missing_code(code: &str) -> bool {
    code == "MODULE_NOT_FOUND" || code == "ERR_MODULE_NOT_FOUND"
}

/// Args npm install persis asal (tanpa shell di luar win32 — pemanggil spawn).
pub fn npm_install_args(pkg: &str, version: &str) -> Vec<String> {
    [
        "install",
        "--no-audit",
        "--no-fund",
        "--prefer-online",
        &format!("{pkg}@{version}"),
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// Manifest runtime persis asal: `{"name":"9router-runtime","private":true}` pretty 2 spasi.
pub fn runtime_manifest_json() -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "name": "9router-runtime",
        "private": true,
    }))
    .unwrap_or_default()
}

pub fn ensure_runtime_manifest() -> std::io::Result<PathBuf> {
    let cwd = get_runtime_dir();
    std::fs::create_dir_all(&cwd)?;
    let manifest = cwd.join("package.json");
    if !manifest.exists() {
        std::fs::write(&manifest, runtime_manifest_json())?;
    }
    Ok(manifest)
}

/// Spawn npm persis asal; mengembalikan `{ok, stderr}`.
pub fn npm_install(pkg: &str, version: &str) -> (bool, String) {
    let cwd = get_runtime_dir();
    if std::fs::create_dir_all(&cwd).is_err() {
        return (false, "could not create runtime dir".to_string());
    }
    if ensure_runtime_manifest().is_err() {
        return (false, "could not write runtime manifest".to_string());
    }
    let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let out = std::process::Command::new(npm)
        .args(npm_install_args(pkg, version))
        .current_dir(&cwd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output();
    match out {
        Ok(o) => (
            o.status.success(),
            String::from_utf8_lossy(&o.stderr).to_string(),
        ),
        Err(e) => (false, e.to_string()),
    }
}

fn reason_from_stderr(stderr: &str) -> String {
    if let Some(pos) = stderr.find("npm ERR!") {
        let rest = &stderr[pos + "npm ERR!".len()..];
        let rest = rest.strip_prefix(' ').unwrap_or(rest);
        let line = rest.lines().next().unwrap_or("");
        if !line.is_empty() {
            return line.to_string();
        }
    }
    stderr
        .lines()
        .filter(|l| !l.is_empty())
        .last()
        .unwrap_or("unknown npm error")
        .to_string()
}

pub fn install_into_runtime(pkg: &str, version: &str) -> Result<(), String> {
    let dir = get_runtime_dir();
    let (ok, stderr) = npm_install(pkg, version);
    if !ok {
        let reason = reason_from_stderr(&stderr);
        return Err(format!(
            "{} is missing and the on-demand install failed ({}) — install it manually: cd \"{}\" && npm install {}@{}",
            pkg,
            reason.chars().take(160).collect::<String>(),
            dir.display(),
            pkg,
            version
        ));
    }
    Ok(())
}

// createRequire.resolve applies the CJS "require" condition... Prefer the ESM
// entry so named exports survive. Di Rust: kandidat entry persis asal
// (conditions ["import"] dulu, lalu default) — resolve nyata hanya bermakna
// untuk runtime JS eksternal; di sini dikembalikan sebagai nama paket.
pub fn resolve_runtime_entry(pkg: &str) -> String {
    pkg.to_string()
}

// Merge `default`'s own properties as a fallback (CJS namespace unwrap asal).
pub fn unwrap_cjs_namespace(mod_value: &Value) -> Value {
    if let Some(def) = mod_value.get("default") {
        if def.is_object() {
            let mut out = def.as_object().cloned().unwrap_or_default();
            if let Some(obj) = mod_value.as_object() {
                for (k, v) in obj {
                    out.insert(k.clone(), v.clone());
                }
            }
            return Value::Object(out);
        }
    }
    mod_value.clone()
}

static INFLIGHT: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn inflight_has(pkg: &str) -> bool {
    INFLIGHT
        .lock()
        .ok()
        .and_then(|m| m.as_ref().map(|h| h.contains_key(pkg)))
        .unwrap_or(false)
}

fn inflight_set(pkg: &str, v: String) {
    if let Ok(mut g) = INFLIGHT.lock() {
        g.get_or_insert_with(HashMap::new).insert(pkg.to_string(), v);
    }
}

fn inflight_delete(pkg: &str) {
    if let Ok(mut g) = INFLIGHT.lock() {
        if let Some(m) = g.as_mut() {
            m.remove(pkg);
        }
    }
}

/// `loadRuntimeDep(pkg)` asal: dedup inflight per pkg, resolve app → runtime
/// dir → npm install. Di binary Rust langkah import JS tidak ada; kegagalan
/// akhir berupa error manual-install hint pola asal (tanpa karangan sukses).
pub fn load_runtime_dep(pkg: &str) -> Result<Value, String> {
    if inflight_has(pkg) {
        if let Ok(g) = INFLIGHT.lock() {
            if let Some(v) = g.as_ref().and_then(|m| m.get(pkg)) {
                inflight_delete(pkg);
                return Ok(serde_json::from_str(v).unwrap_or(Value::Null));
            }
        }
    }
    let version = lazy_dep_version(pkg).unwrap_or("latest");
    let result = (|| -> Result<Value, String> {
        // (2) runtime dir copy di atas floor: tidak ada artefak JS untuk di-import.
        if !is_below_floor(read_runtime_version(pkg).as_deref(), Some(version)) {
            // entry ada di node_modules saja tidak cukup tanpa runtime JS.
        }
        // (3) download on demand lalu import — spawn npm dipertahankan.
        install_into_runtime(pkg, version)?;
        Err(format!(
            "{} is missing and the on-demand install failed (no JS runtime in this build) — install it manually: cd \"{}\" && npm install {}@{}",
            pkg,
            get_runtime_dir().display(),
            pkg,
            version
        ))
    })();
    inflight_delete(pkg);
    let _ = &result;
    result
}

/// Logger kecil untuk combo (padanan `log.info/warn` asal): no-op default,
/// pemanggil boleh memasang sink. Dipakai compact.rs/combo.rs.
#[derive(Debug, Clone)]
pub struct ComboLog {
    pub sink: Option<String>,
}

impl ComboLog {
    pub fn noop() -> Self {
        Self { sink: None }
    }
    pub fn info(&mut self, tag: &str, msg: &str) {
        if self.sink.is_some() {
            tracing::info!(target: "COMBO", "[{}] {}", tag, msg);
        }
    }
    pub fn warn(&mut self, tag: &str, msg: &str) {
        if self.sink.is_some() {
            tracing::warn!(target: "COMBO", "[{}] {}", tag, msg);
        }
    }
    pub fn debug(&mut self, tag: &str, msg: &str) {
        if self.sink.is_some() {
            tracing::debug!(target: "COMBO", "[{}] {}", tag, msg);
        }
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/lazyRuntime.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_floor() {
        assert_eq!(lazy_dep_version("playwright-core"), Some("^1.62.1"));
        assert_eq!(lazy_dep_version("wreq-js"), Some("^3.3.0"));
        assert_eq!(parse_version("^1.62.1"), Some([1, 62, 1]));
        assert_eq!(parse_version("3.3.0"), Some([3, 3, 0]));
        assert_eq!(parse_version("abc"), None);
        assert!(is_below_floor(Some("1.0.0"), Some("^1.62.1")));
        assert!(is_below_floor(Some("3.2.9"), Some("^3.3.0")));
        assert!(!is_below_floor(Some("3.3.0"), Some("^3.3.0")));
        assert!(!is_below_floor(None, Some("^3.3.0")));
    }

    #[test]
    fn npm_args_and_manifest() {
        assert_eq!(
            npm_install_args("wreq-js", "^3.3.0"),
            vec!["install", "--no-audit", "--no-fund", "--prefer-online", "wreq-js@^3.3.0"]
        );
        assert!(runtime_manifest_json().contains("\"9router-runtime\""));
        assert!(is_module_missing_code("MODULE_NOT_FOUND"));
        assert!(!is_module_missing_code("OTHER"));
    }

    #[test]
    fn log_noop_does_not_panic() {
        let mut log = ComboLog::noop();
        log.info("COMBO", "x");
        log.warn("COMBO", "y");
    }
}
