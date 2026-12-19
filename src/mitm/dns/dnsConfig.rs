//! Port dari 9router `src/mitm/dns/dnsConfig.js` + `src/shared/constants/mitmToolHosts.js`.
//!
//! ponytail: `TOOL_HOSTS` diport inline dari `mitmToolHosts.js` asal
//! (modul shared di luar folder owner slice ini). Upgrade path: ganti
//! dengan import modul shared begitu terport.

use std::collections::HashMap;
use std::io::Write;
use std::process::{Command, Stdio};

use crate::stub_mitm_logger::{err_msg, log_msg};

/// Per-tool DNS hosts (asal: `src/shared/constants/mitmToolHosts.js`).
pub fn tool_hosts() -> &'static [(&'static str, &'static [&'static str])] {
    &[
        ("antigravity", &["daily-cloudcode-pa.googleapis.com", "cloudcode-pa.googleapis.com"]),
        ("copilot", &["api.individual.githubcopilot.com"]),
        ("kiro", &["runtime.us-east-1.kiro.dev", "q.us-east-1.amazonaws.com", "codewhisperer.us-east-1.amazonaws.com"]),
        ("cursor", &["api2.cursor.sh"]),
    ]
}

pub fn hosts_for_tool(tool: &str) -> Option<&'static [&'static str]> {
    tool_hosts().iter().find(|(t, _)| *t == tool).map(|(_, h)| *h)
}

fn is_win() -> bool { cfg!(windows) }
fn is_mac() -> bool { cfg!(target_os = "macos") }

pub fn hosts_file() -> std::path::PathBuf {
    if cfg!(windows) {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
        std::path::PathBuf::from(root)
            .join("System32").join("drivers").join("etc").join("hosts")
    } else {
        std::path::PathBuf::from("/etc/hosts")
    }
}

/// Atomic write Windows hosts dengan rollback (`.new` → `.bak` → target).
pub fn atomic_write_hosts_win(target: &std::path::Path, original: &str, next: &str) -> Result<(), String> {
    let tmp_new = format!("{}.9router-rs.new", target.display());
    let tmp_bak = format!("{}.9router-rs.bak", target.display());
    let run = || -> Result<(), String> {
        std::fs::write(&tmp_new, next).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&tmp_bak);
        std::fs::rename(target, &tmp_bak).map_err(|e| e.to_string())?;
        match std::fs::rename(&tmp_new, target) {
            Ok(()) => Ok(()),
            Err(e) => {
                if std::fs::rename(&tmp_bak, target).is_err() {
                    let _ = std::fs::write(target, original);
                }
                Err(e.to_string())
            }
        }
    };
    let r = run();
    let _ = std::fs::remove_file(&tmp_bak);
    let _ = std::fs::remove_file(&tmp_new);
    r
}

fn command_exists(prog: &str) -> bool {
    Command::new("sh").args(["-c", &format!("command -v {prog}")])
        .stdout(Stdio::null()).stderr(Stdio::null())
        .status().map(|s| s.success()).unwrap_or(false)
}

/// True bila `sudo` ada di PATH (hilang di image minimal seperti Alpine).
pub fn is_sudo_available() -> bool {
    if is_win() { return false; }
    command_exists("sudo")
}

pub fn can_run_sudo_without_password() -> bool {
    if is_win() || !is_sudo_available() { return true; }
    Command::new("sudo").args(["-n", "true"])
        .stdout(Stdio::null()).stderr(Stdio::null())
        .status().map(|s| s.success()).unwrap_or(false)
}

pub fn is_sudo_password_required() -> bool {
    !is_win() && is_sudo_available() && !can_run_sudo_without_password()
}

/// Execute via sudo password di stdin (`sudo -S sh -c`), atau `sh -c` polos
/// bila sudo tak ada (container: user sama, tanpa elevasi).
/// SECURITY: password hanya ke stdin child, tidak pernah di-log/echo.
pub async fn exec_with_password(command: &str, password: &str) -> Result<String, String> {
    let use_sudo = is_sudo_available();
    let mut cmd = if use_sudo {
        let mut c = Command::new("sudo");
        c.args(["-S", "sh", "-c", command]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", command]);
        c
    };
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    if use_sudo {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(format!("{password}\n").as_bytes());
        }
    }
    let out = tokio::task::spawn_blocking(move || child.wait_with_output())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    if out.status.success() {
        Ok(stdout)
    } else {
        Err(if !stderr.trim().is_empty() { stderr } else { format!("Exit code {}", out.status.code().unwrap_or(-1)) })
    }
}

pub fn normalize_hosts_content(content: &str) -> String {
    let eol = if is_win() { "\r\n" } else { "\n" };
    format!("{}{eol}", content.trim_end())
}

async fn flush_dns(sudo_password: &str) -> Result<(), String> {
    if is_win() { return Ok(()); }
    if is_mac() {
        exec_with_password("dscacheutil -flushcache && killall -HUP mDNSResponder", sudo_password).await?;
    } else {
        exec_with_password("resolvectl flush-caches 2>/dev/null || true", sudo_password).await?;
    }
    Ok(())
}

pub fn check_dns_entry(host: Option<&str>) -> bool {
    let Ok(content) = std::fs::read_to_string(hosts_file()) else { return false };
    match host {
        Some(h) => content.contains(h),
        None => hosts_for_tool("antigravity")
            .map(|hs| hs.iter().all(|h| content.contains(h)))
            .unwrap_or(false),
    }
}

/// `{ [tool]: boolean }`.
pub fn check_all_dns_status() -> HashMap<String, bool> {
    let content = std::fs::read_to_string(hosts_file()).unwrap_or_default();
    let mut out = HashMap::new();
    for (tool, hosts) in tool_hosts() {
        out.insert(tool.to_string(), hosts.iter().all(|h| content.contains(h)));
    }
    out
}

fn map_dns_err(e: String) -> String {
    if e.contains("incorrect password") {
        "Wrong sudo password".to_string()
    } else {
        format!("Failed to add DNS entry: {e}")
    }
}

fn map_remove_err(e: String) -> String {
    if e.contains("incorrect password") {
        "Wrong sudo password".to_string()
    } else {
        format!("Failed to remove DNS entry: {e}")
    }
}

fn shell_sq(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Add DNS entries for a tool.
pub async fn add_dns_entry(tool: &str, sudo_password: &str) -> Result<(), String> {
    let hosts = hosts_for_tool(tool).ok_or_else(|| format!("Unknown tool: {tool}"))?;
    let to_add: Vec<&str> = hosts.iter().copied().filter(|h| !check_dns_entry(Some(h))).collect();
    if to_add.is_empty() {
        log_msg(&format!("🌐 DNS {tool}: already active"));
        return Ok(());
    }
    let do_add = async {
        if is_win() {
            let current = std::fs::read_to_string(hosts_file()).map_err(|e| e.to_string())?;
            let trimmed = current.trim_end().to_string();
            let to_append = to_add.iter().map(|h| format!("127.0.0.1 {h}")).collect::<Vec<_>>().join("\r\n");
            let next = format!("{trimmed}\r\n{to_append}\r\n");
            atomic_write_hosts_win(&hosts_file(), &current, &next)?;
            crate::stub_mitm_winElevated::run_elevated_powershell("ipconfig /flushdns | Out-Null").await?;
        } else {
            let current = std::fs::read_to_string(hosts_file()).map_err(|e| e.to_string())?;
            let trimmed = current.trim_end().to_string();
            let to_append = to_add.iter().map(|h| format!("127.0.0.1 {h}")).collect::<Vec<_>>().join("\n");
            let next = format!("{trimmed}\n{to_append}\n");
            exec_with_password(
                &format!("printf '%s' {} | tee {} > /dev/null", shell_sq(&next), hosts_file().display()),
                sudo_password,
            ).await?;
            flush_dns(sudo_password).await?;
        }
        Ok::<(), String>(())
    };
    do_add.await.map_err(map_dns_err)?;
    log_msg(&format!("🌐 DNS {tool}: ✅ added {}", to_add.join(", ")));
    Ok(())
}

/// Remove DNS entries for a tool.
pub async fn remove_dns_entry(tool: &str, sudo_password: &str) -> Result<(), String> {
    let hosts = hosts_for_tool(tool).ok_or_else(|| format!("Unknown tool: {tool}"))?;
    let to_remove: Vec<&str> = hosts.iter().copied().filter(|h| check_dns_entry(Some(h))).collect();
    if to_remove.is_empty() {
        log_msg(&format!("🌐 DNS {tool}: already inactive"));
        return Ok(());
    }
    let do_remove = async {
        if is_win() {
            let current = std::fs::read_to_string(hosts_file()).map_err(|e| e.to_string())?;
            let filtered = current
                .split("\r\n").flat_map(|s| s.split('\n'))
                .filter(|l| !to_remove.iter().any(|h| l.contains(h)))
                .collect::<Vec<_>>().join("\r\n");
            let next = format!("{}\r\n", filtered.trim_end());
            atomic_write_hosts_win(&hosts_file(), &current, &next)?;
            crate::stub_mitm_winElevated::run_elevated_powershell("ipconfig /flushdns | Out-Null").await?;
        } else {
            let current = std::fs::read_to_string(hosts_file()).map_err(|e| e.to_string())?;
            let filtered = current
                .split("\r\n").flat_map(|s| s.split('\n'))
                .filter(|l| !to_remove.iter().any(|h| l.contains(h)))
                .collect::<Vec<_>>().join("\n");
            let next = format!("{}\n", filtered.trim_end());
            exec_with_password(
                &format!("printf '%s' {} | tee {} > /dev/null", shell_sq(&next), hosts_file().display()),
                sudo_password,
            ).await?;
            flush_dns(sudo_password).await?;
        }
        Ok::<(), String>(())
    };
    do_remove.await.map_err(map_remove_err)?;
    log_msg(&format!("🌐 DNS {tool}: ✅ removed {}", to_remove.join(", ")));
    Ok(())
}

/// Remove ALL tool DNS entries (saat stop server); per-tool gagal hanya di-log.
pub async fn remove_all_dns_entries(sudo_password: &str) {
    for (tool, _) in tool_hosts() {
        if let Err(e) = remove_dns_entry(tool, sudo_password).await {
            err_msg(&format!("DNS {tool}: failed to remove — {e}"));
        }
    }
}

/// Sync removal untuk shutdown proses. Caller diasumsikan sudah root/admin.
pub fn remove_all_dns_entries_sync() {
    let f = hosts_file();
    if !f.exists() { return; }
    let Ok(content) = std::fs::read_to_string(&f) else { return };
    let all: Vec<&str> = tool_hosts().iter().flat_map(|(_, hs)| hs.iter().copied()).collect();
    let eol = if is_win() { "\r\n" } else { "\n" };
    let filtered = content
        .split("\r\n").flat_map(|s| s.split('\n'))
        .filter(|l| !all.iter().any(|h| l.contains(h)))
        .collect::<Vec<_>>().join(eol);
    let next = format!("{}{eol}", filtered.trim_end());
    if next == content { return; }
    if std::fs::write(&f, &next).is_err() { return; }
    if is_win() {
        let _ = Command::new("ipconfig").arg("/flushdns").stdout(Stdio::null()).stderr(Stdio::null()).status();
    } else if is_mac() {
        let _ = Command::new("sh").args(["-c", "dscacheutil -flushcache && killall -HUP mDNSResponder"]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    } else {
        let _ = Command::new("sh").args(["-c", "resolvectl flush-caches 2>/dev/null || true"]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_hosts_shape() {
        assert_eq!(hosts_for_tool("cursor"), Some(&["api2.cursor.sh"][..]));
        assert!(hosts_for_tool("nope").is_none());
    }

    #[test]
    fn normalize_one_newline() {
        assert_eq!(normalize_hosts_content("a\n\n"), if cfg!(windows) { "a\r\n".to_string() } else { "a\n".to_string() });
    }
}
