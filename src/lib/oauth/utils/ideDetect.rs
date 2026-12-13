//! Port dari 9router `src/lib/oauth/utils/ideDetect.js`.
//! JS: fs.access per path IDE + `which`/`where` binary di PATH.
//! Rust: Path::exists + which manual (std::process::Command), tanpa crate which.

use std::path::PathBuf;

/// detectIdeInstalled(providerId) → { installed, path }
#[derive(Debug, Clone)]
pub struct IdeInstalled {
    pub installed: bool,
    pub path: Option<String>,
}

/// IDE_PATHS (ideDetect.js:13) — path instalasi per provider per platform.
pub fn ide_paths(provider_id: &str) -> Vec<PathBuf> {
    let os = std::env::consts::OS;
    let home = std::env::var("HOME").unwrap_or_default();
    match (provider_id, os) {
        ("trae", "macos") => vec![PathBuf::from("/Applications/Trae.app")],
        ("trae", "windows") => vec![
            PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Programs").join("Trae").join("Trae.exe"),
            PathBuf::from(std::env::var("ProgramFiles").unwrap_or_default()).join("Trae").join("Trae.exe"),
        ],
        ("trae", _) => vec![
            PathBuf::from("/usr/bin/trae"), PathBuf::from("/usr/local/bin/trae"),
            PathBuf::from("/opt/trae"), PathBuf::from("/opt/Trae"),
        ],
        ("windsurf", "macos") => vec![PathBuf::from("/Applications/Windsurf.app")],
        ("windsurf", "windows") => vec![
            PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Programs").join("Windsurf").join("Windsurf.exe"),
            PathBuf::from(std::env::var("ProgramFiles").unwrap_or_default()).join("Windsurf").join("Windsurf.exe"),
        ],
        ("windsurf", _) => vec![
            PathBuf::from("/usr/bin/windsurf"), PathBuf::from("/usr/local/bin/windsurf"),
            PathBuf::from("/opt/windsurf"), PathBuf::from("/opt/Windsurf"),
        ],
        _ => {
            let _ = home;
            vec![]
        }
    }
}

/// IDE_BINARIES (ideDetect.js:30)
pub fn ide_binary(provider_id: &str) -> Option<&'static str> {
    match provider_id {
        "trae" => Some("trae"),
        "windsurf" => Some("windsurf"),
        _ => None,
    }
}

fn path_exists(p: &str) -> bool { std::path::Path::new(p).exists() }

/// checkBinary(bin) — `where` (win32) / `which` (lainnya).
pub async fn check_binary(bin: &str) -> bool {
    let cmd = if std::env::consts::OS == "windows" { "where" } else { "which" };
    tokio::process::Command::new(cmd)
        .arg(bin)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await
        .map(|s| s.success())
        .unwrap_or(false)
}

/// detectIdeInstalled(providerId) — path dulu, lalu binary di PATH.
pub async fn detect_ide_installed(provider_id: &str) -> IdeInstalled {
    let paths = ide_paths(provider_id);
    if paths.is_empty() && ide_binary(provider_id).is_none() {
        return IdeInstalled { installed: false, path: None };
    }
    for p in &paths {
        if path_exists(&p.to_string_lossy()) {
            return IdeInstalled { installed: true, path: Some(p.to_string_lossy().into_owned()) };
        }
    }
    if let Some(bin) = ide_binary(provider_id) {
        if check_binary(bin).await {
            return IdeInstalled { installed: true, path: Some(bin.to_string()) };
        }
    }
    IdeInstalled { installed: false, path: None }
}
