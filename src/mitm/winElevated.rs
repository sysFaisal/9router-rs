//! Port dari 9router `src/mitm/winElevated.js`.
//!
//! ponytail: jalur PowerShell/UAC hanya aktif di Windows (`cfg(windows)`);
//! di Linux/macOS `run_elevated_powershell` fail-closed dengan pesan asal
//! persis `"Windows-only"`. Upgrade path: tidak ada (perilaku asal memang
//! Windows-only).

use std::process::{Command, Stdio};

pub fn is_admin() -> bool {
    #[cfg(windows)]
    {
        // `net session >nul 2>&1` hanya sukses bila elevated.
        Command::new("net").arg("session")
            .stdout(Stdio::null()).stderr(Stdio::null())
            .status().map(|s| s.success()).unwrap_or(false)
    }
    #[cfg(unix)]
    {
        // process.getuid() === 0
        unsafe { libc_geteuid() == 0 }
    }
    #[cfg(not(any(windows, unix)))]
    {
        false
    }
}

#[cfg(unix)]
unsafe fn libc_geteuid() -> u32 {
    extern "C" { fn geteuid() -> u32; }
    geteuid()
}

/// Quote string untuk PowerShell single-quoted literal: `'` → `''`.
pub fn quote_ps(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn utf16le_base64(script: &str) -> String {
    // JS: Buffer.from(script,"utf16le").toString("base64")
    use base64::Engine;
    let units: Vec<u16> = script.encode_utf16().collect();
    let mut bytes = Vec::with_capacity(units.len() * 2);
    for u in units {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    base64::engine::general_purpose::STANDARD.encode(&bytes)
}

/// Run PowerShell script — escalated via UAC bila belum admin.
/// Resolve pada exit 0; reject selain itu. Satu call = satu popup UAC.
pub async fn run_elevated_powershell(script: &str) -> Result<String, String> {
    #[cfg(not(windows))]
    {
        let _ = script;
        return Err("Windows-only".to_string());
    }
    #[cfg(windows)]
    {
        let encoded = utf16le_base64(script);
        if is_admin() {
            // run directly — zero popup
            let out = Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
                       "-EncodedCommand", &encoded])
                .stdout(Stdio::piped()).stderr(Stdio::piped())
                .output().map_err(|e| e.to_string())?;
            if out.status.success() {
                return Ok(String::from_utf8_lossy(&out.stdout).to_string());
            }
            let stderr = String::from_utf8_lossy(&out.stderr).to_string();
            return Err(if stderr.trim().is_empty() {
                format!("powershell exited with {}", out.status)
            } else { stderr });
        }
        // Not admin — wrap dengan Start-Process -Verb RunAs (UAC popup)
        let wrapper = format!(
            "\n    $proc = Start-Process powershell -ArgumentList @(\n      '-NoProfile','-NonInteractive','-ExecutionPolicy','Bypass',\n      '-WindowStyle','Hidden','-EncodedCommand','{encoded}'\n    ) -Verb RunAs -Wait -PassThru -WindowStyle Hidden;\n    if ($proc.ExitCode -ne 0) {{ throw \"Elevated command exited with code $($proc.ExitCode)\" }}\n  "
        );
        let out = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
                   "-Command", &quote_ps(&wrapper)])
            .stdout(Stdio::piped()).stderr(Stdio::piped())
            .output().map_err(|e| e.to_string())?;
        if out.status.success() {
            return Ok(String::from_utf8_lossy(&out.stdout).to_string());
        }
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        let msg = if stderr.trim().is_empty() { format!("powershell exited with {}", out.status) } else { stderr };
        if msg.contains("canceled by the user") || msg.contains("operation was canceled") {
            return Err("User canceled UAC prompt".to_string());
        }
        Err(msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_doubles_single() {
        assert_eq!(quote_ps("a'b"), "'a''b'");
    }

    #[tokio::test]
    async fn non_windows_rejects_windows_only() {
        if !cfg!(windows) {
            assert_eq!(run_elevated_powershell("x").await.unwrap_err(), "Windows-only");
        }
    }
}
