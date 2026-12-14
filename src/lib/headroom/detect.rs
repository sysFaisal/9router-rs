//! Port 1:1 dari 9router `src/lib/headroom/detect.js` (202 baris).
//!
//! Mapping nama: `findHeadroomBinary -> find_headroom_binary`,
//! `findPython310 -> find_python310`, `probeProxyRunning ->
//! probe_proxy_running`, `isLoopbackHeadroomUrl -> is_loopback_headroom_url`,
//! `getHeadroomStatus -> get_headroom_status`,
//! `getInstalledHeadroomExtras -> get_installed_headroom_extras`.
//! Privat asal: `pythonCandidates -> python_candidates`.
//! Konstanta: `HEADROOM_COMPRESSION_EXTRAS`, `EXTRA_MARKERS`,
//! `DEFAULT_HEADROOM_URL` sama persis (env `HEADROOM_URL` dibaca saat
//! pemanggilan, bukan const compile-time — di Rust `default_headroom_url()`).

#![allow(dead_code)]

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;

pub const HEADROOM_COMPRESSION_EXTRAS: &[&str] = &["code", "ml"];

/// Marker packages that each extra pulls in.
pub fn extra_markers(extra: &str) -> &'static [&'static str] {
    match extra {
        "code" => &["tree-sitter", "tree-sitter-language-pack"],
        "ml" => &["torch", "huggingface-hub"],
        _ => &[],
    }
}

const HEADROOM_PIP_TIMEOUT_MS: u64 = 8000;
const HEADROOM_HEALTH_TIMEOUT_MS: u64 = 1500;
const PYTHON_CANDIDATES: &[&str] = &["python3.13", "python3.12", "python3.11", "python3.10", "python3", "python"];
const MIN_VERSION: (i64, i64) = (3, 10);
const LOOPBACK_HOSTS: &[&str] = &["localhost", "127.0.0.1", "::1", "[::1]", "0.0.0.0"];

pub fn default_headroom_url() -> String {
    std::env::var("HEADROOM_URL")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "http://localhost:8787".to_string())
}

fn is_windows() -> bool {
    cfg!(windows)
}

fn extra_bins() -> Vec<String> {
    if is_windows() {
        vec![
            format!("{}\\Programs\\Python\\Python313\\Scripts", std::env::var("LOCALAPPDATA").unwrap_or_default()),
            format!("{}\\Programs\\Python\\Python312\\Scripts", std::env::var("LOCALAPPDATA").unwrap_or_default()),
            format!("{}\\Programs\\Python\\Python311\\Scripts", std::env::var("LOCALAPPDATA").unwrap_or_default()),
            format!("{}\\Programs\\Python\\Python310\\Scripts", std::env::var("LOCALAPPDATA").unwrap_or_default()),
            format!("{}\\Python\\Python313\\Scripts", std::env::var("APPDATA").unwrap_or_default()),
        ]
    } else {
        vec![
            "/usr/local/bin".to_string(),
            "/opt/homebrew/bin".to_string(),
            "/Library/Frameworks/Python.framework/Versions/3.13/bin".to_string(),
            "/Library/Frameworks/Python.framework/Versions/3.12/bin".to_string(),
            "/Library/Frameworks/Python.framework/Versions/3.11/bin".to_string(),
            "/Library/Frameworks/Python.framework/Versions/3.10/bin".to_string(),
            format!("{}/.local/bin", std::env::var("HOME").unwrap_or_default()),
            "/usr/bin".to_string(),
            "/bin".to_string(),
        ]
    }
}

fn extended_path() -> String {
    let mut parts: Vec<String> = extra_bins().into_iter().filter(|s| !s.ends_with("Python313\\Scripts") || s.contains('\\')).collect();
    // JS: [...EXTRA_BINS, PATH].filter(Boolean) — entri kosong dibuang.
    parts.retain(|s| !s.is_empty() && s != "/.local/bin");
    if let Ok(p) = std::env::var("PATH") {
        if !p.is_empty() {
            parts.push(p);
        }
    }
    parts.join(if is_windows() { ";" } else { ":" })
}

fn run_capture(program: &str, args: &[&str], timeout_ms: u64) -> Option<String> {
    let mut cmd = std::process::Command::new(program);
    cmd.args(args)
        .env("PATH", extended_path())
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    let mut child = cmd.spawn().ok()?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                use std::io::Read;
                let mut out = String::new();
                if let Some(mut so) = child.stdout.take() {
                    let _ = so.read_to_string(&mut out);
                }
                if status.success() {
                    return Some(out);
                }
                return None;
            }
            Ok(None) => {
                if start.elapsed().as_millis() as u64 > timeout_ms {
                    let _ = child.kill();
                    return None;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(_) => return None,
        }
    }
}

// Detect whether the headroom CLI is installed and where its binary lives.
pub fn find_headroom_binary() -> Option<String> {
    let which = if is_windows() { "where" } else { "which" };
    let out = run_capture(which, &["headroom"], HEADROOM_PIP_TIMEOUT_MS)?;
    let trimmed = out.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Windows `where` may return multiple lines — take the first.
    let first = trimmed.lines().next().unwrap_or("").trim();
    if first.is_empty() {
        None
    } else {
        Some(first.to_string())
    }
}

// Start next to the real executable (pipx exposes it through a symlink),
// then check the launcher directory, EXTRA_BINS, and PATH.
fn python_candidates() -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    if let Some(bin) = find_headroom_binary() {
        let bin_path = PathBuf::from(&bin);
        let launcher_dir = bin_path.parent().map(|p| p.to_path_buf());
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Some(d) = launcher_dir.clone() {
            dirs.push(d);
        }
        if let Ok(real) = std::fs::canonicalize(&bin_path) {
            if let Some(exec_dir) = real.parent() {
                if Some(exec_dir.to_path_buf()) != dirs.first().cloned() {
                    dirs.insert(0, exec_dir.to_path_buf());
                }
            }
        }
        let names: &[&str] = if is_windows() {
            &["python.exe", "python3.exe"]
        } else {
            &["python3", "python3.13", "python"]
        };
        for dir in &dirs {
            for name in names {
                list.push(dir.join(name).to_string_lossy().to_string());
            }
        }
    }
    for dir in extra_bins() {
        if dir.is_empty() {
            continue;
        }
        for n in PYTHON_CANDIDATES {
            let name = if is_windows() { format!("{n}.exe") } else { n.to_string() };
            list.push(Path::new(&dir).join(name).to_string_lossy().to_string());
        }
    }
    for c in PYTHON_CANDIDATES {
        list.push(c.to_string());
    }
    list
}

/// Find a Python interpreter >= 3.10 (headroom-ai requires it). Returns null if none.
pub fn find_python310() -> Option<String> {
    let mut fallback: Option<String> = None;
    for candidate in python_candidates() {
        let Some(ver) = run_capture(&candidate, &["--version"], HEADROOM_PIP_TIMEOUT_MS) else {
            continue;
        };
        let ver = ver.trim();
        let parsed = parse_version_pair(ver);
        let Some((major, minor)) = parsed else { continue };
        if !(major > MIN_VERSION.0 || (major == MIN_VERSION.0 && minor >= MIN_VERSION.1)) {
            continue;
        }
        if fallback.is_none() {
            fallback = Some(candidate.clone());
        }
        if run_capture(&candidate, &["-m", "pip", "show", "headroom-ai"], HEADROOM_PIP_TIMEOUT_MS).is_some() {
            return Some(candidate);
        }
        // Keep scanning until an interpreter that sees headroom-ai is found.
    }
    fallback
}

fn parse_version_pair(s: &str) -> Option<(i64, i64)> {
    // /(\d+)\.(\d+)/
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'.' {
                let major: i64 = s[start..i].parse().ok()?;
                let mut j = i + 1;
                let mstart = j;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                if j == mstart {
                    return None;
                }
                let minor: i64 = s[mstart..j].parse().ok()?;
                return Some((major, minor));
            }
        } else {
            i += 1;
        }
    }
    None
}

// Probe whether a Headroom proxy is reachable at the given URL by hitting /health.
pub async fn probe_proxy_running(url: Option<&str>) -> bool {
    let Some(url) = url.filter(|s| !s.is_empty()) else { return false };
    let base = url.trim_end_matches('/');
    let health_url = format!("{base}/health");
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(HEADROOM_HEALTH_TIMEOUT_MS))
        .build()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    match client.get(&health_url).send().await {
        Ok(res) => res.status().is_success(),
        Err(_) => false,
    }
}

pub fn is_loopback_headroom_url(url: Option<&str>) -> bool {
    let Some(url) = url else { return false };
    match url::Url::parse(url) {
        Ok(parsed) => {
            let host = parsed.host_str().unwrap_or("");
            // JS URL hostname untuk IPv6 adalah "[::1]" — crate url host_str
            // mengembalikan "::1" tanpa kurung; terima keduanya.
            LOOPBACK_HOSTS.contains(&host)
                || LOOPBACK_HOSTS.iter().any(|h| *h == format!("[{host}]"))
        }
        Err(_) => false,
    }
}

#[derive(Debug, Clone)]
pub struct ExtrasStatus {
    pub installed: bool,
    pub version: Option<String>,
    pub code: bool,
    pub ml: bool,
}

impl ExtrasStatus {
    fn not_installed() -> Self {
        ExtrasStatus { installed: false, version: None, code: false, ml: false }
    }
}

/// Parse installed headroom-ai version + which compression extras are
/// actually installed (detected via marker package presence).
pub fn get_installed_headroom_extras(python: Option<&str>) -> ExtrasStatus {
    let py = match python {
        Some(p) if !p.is_empty() => p.to_string(),
        _ => match find_python310() {
            Some(p) => p,
            None => return ExtrasStatus::not_installed(),
        },
    };
    let Some(out) = run_capture(
        &py,
        &["-m", "pip", "list", "--format=json", "--disable-pip-version-check"],
        HEADROOM_PIP_TIMEOUT_MS,
    ) else {
        return ExtrasStatus::not_installed();
    };
    let packages: Vec<serde_json::Value> = match serde_json::from_str(&out) {
        Ok(p) => p,
        Err(_) => return ExtrasStatus::not_installed(),
    };
    let names: HashSet<String> = packages
        .iter()
        .filter_map(|p| p.get("name").and_then(|v| v.as_str()).map(|s| s.to_lowercase()))
        .collect();
    if !names.contains("headroom-ai") {
        return ExtrasStatus::not_installed();
    }
    let version = packages
        .iter()
        .find(|p| {
            p.get("name")
                .and_then(|v| v.as_str())
                .map(|n| n.to_lowercase())
                == Some("headroom-ai".to_string())
        })
        .and_then(|p| p.get("version"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let has_extra = |extra: &str| extra_markers(extra).iter().any(|m| names.contains(*m));
    ExtrasStatus {
        installed: true,
        version,
        code: has_extra("code"),
        ml: has_extra("ml"),
    }
}

#[derive(Debug)]
pub struct HeadroomStatus {
    pub installed: bool,
    pub path: Option<String>,
    pub running: bool,
    pub python: Option<String>,
    pub local_url: bool,
    pub can_start: bool,
    pub version: Option<String>,
    pub code_extra: bool,
    pub ml_extra: bool,
}

// Aggregate status for the dashboard: installed, running, python interpreter.
pub async fn get_headroom_status(url: Option<&str>) -> HeadroomStatus {
    let path = find_headroom_binary();
    let python = find_python310();
    let installed = path.is_some();
    let running = probe_proxy_running(url).await;
    let local_url = is_loopback_headroom_url(url);
    let extras_status = if installed {
        get_installed_headroom_extras(python.as_deref())
    } else {
        ExtrasStatus::not_installed()
    };
    HeadroomStatus {
        installed,
        path,
        running,
        python,
        local_url,
        can_start: installed && local_url,
        version: extras_status.version,
        code_extra: extras_status.code,
        ml_extra: extras_status.ml,
    }
}

pub fn module_name() -> &'static str {
    "src/lib/headroom/detect.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_detection() {
        assert!(is_loopback_headroom_url(Some("http://localhost:8787")));
        assert!(is_loopback_headroom_url(Some("http://127.0.0.1:8787")));
        assert!(is_loopback_headroom_url(Some("http://[::1]:8787")));
        assert!(!is_loopback_headroom_url(Some("http://example.com:8787")));
        assert!(!is_loopback_headroom_url(Some("bukan url")));
        assert!(!is_loopback_headroom_url(None));
    }

    #[test]
    fn version_pair_parse() {
        assert_eq!(parse_version_pair("Python 3.13.2"), Some((3, 13)));
        assert_eq!(parse_version_pair("Python 3.9.1"), Some((3, 9)));
        assert_eq!(parse_version_pair("no version"), None);
    }

    #[tokio::test]
    async fn probe_empty_url_false() {
        assert!(!probe_proxy_running(None).await);
        assert!(!probe_proxy_running(Some("")).await);
        assert_eq!(default_headroom_url().is_empty(), false);
    }
}
