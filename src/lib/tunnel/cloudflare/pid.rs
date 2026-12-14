//! Port dari 9router `src/lib/tunnel/cloudflare/pid.js` (1:1).

use crate::stub_lib_tunnel_shared_state::{ensure_tunnel_dir, tunnel_dir_path};

fn pid_file() -> std::path::PathBuf {
    tunnel_dir_path().join("cloudflared.pid")
}

pub fn save_pid(pid: u32) {
    ensure_tunnel_dir();
    let _ = std::fs::write(pid_file(), pid.to_string());
}

pub fn load_pid() -> Option<u32> {
    let file = pid_file();
    if file.exists() {
        if let Ok(content) = std::fs::read_to_string(&file) {
            return content.trim().parse::<i64>().ok().filter(|&n| n >= 0).map(|n| n as u32);
        }
    }
    None
}

pub fn clear_pid(expected_pid: Option<u32>) -> bool {
    let file = pid_file();
    if !file.exists() {
        return false;
    }
    if let Some(expected) = expected_pid {
        if load_pid() != Some(expected) {
            return false;
        }
    }
    std::fs::remove_file(&file).is_ok()
}

/// JS `process.kill(pid, 0)` probe (dipakai isCloudflaredRunning).
pub fn pid_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        // Signal 0: existence/permission probe tanpa mengirim sinyal nyata.
        // ponytail: shell-out ke `kill -0` menghindari FFI libc (tidak ada
        // crate libc di Cargo.toml); semantik sama untuk pid lokal.
        use std::process::Command;
        Command::new("kill")
            .arg("-0")
            .arg(pid.to_string())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pid_file_roundtrip() {
        save_pid(424242);
        assert_eq!(load_pid(), Some(424242));
        assert!(!clear_pid(Some(111)));
        assert!(clear_pid(Some(424242)));
        assert!(load_pid().is_none());
        assert!(!clear_pid(None));
    }

    #[test]
    fn pid_alive_self() {
        assert!(pid_alive(std::process::id()));
    }
}
