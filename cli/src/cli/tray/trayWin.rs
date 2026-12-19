//! Port dari 9router `cli/src/cli/tray/trayWin.js` v0.5.123.
//!
//! Windows tray via PowerShell NotifyIcon (`tray.ps1`, IPC JSON per baris di
//! stdin/stdout), sama seperti upstream. Di platform lain semua fungsi
//! mengembalikan error eksplisit "not available" — bukan sukses palsu.
//!
//! ponytail: upstream membiarkan proses PowerShell yatim saat handle
//! ditimpa; versi Rust menyimpan satu `WinTrayHandle` yang harus di-`kill`
//! eksplisit oleh pemanggil (lihat `tray::kill_tray`).

use std::path::Path;

pub fn module_name() -> &'static str {
    "cli/src/cli/tray/trayWin.js"
}

/// Satu item menu tray (padanan `{ title, enabled }` upstream).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayItem {
    pub title: String,
    pub enabled: bool,
}

impl TrayItem {
    pub fn new(title: impl Into<String>, enabled: bool) -> Self {
        Self {
            title: title.into(),
            enabled,
        }
    }
}

#[cfg(windows)]
pub struct WinTrayHandle {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
}

#[cfg(not(windows))]
pub struct WinTrayHandle;

#[cfg(windows)]
fn send_command(
    stdin: &mut std::process::ChildStdin,
    cmd: &serde_json::Value,
) -> Result<(), String> {
    use std::io::Write;
    writeln!(stdin, "{cmd}").map_err(|e| format!("tray stdin write: {e}"))?;
    stdin.flush().map_err(|e| format!("tray stdin flush: {e}"))
}

#[cfg(windows)]
impl WinTrayHandle {
    pub fn update_item(
        &mut self,
        index: usize,
        title: &str,
        enabled: bool,
    ) -> Result<(), String> {
        send_command(
            &mut self.stdin,
            &serde_json::json!({
                "action": "update-item",
                "index": index,
                "title": title,
                "enabled": enabled,
            }),
        )
    }

    pub fn set_tooltip(&mut self, text: &str) -> Result<(), String> {
        send_command(
            &mut self.stdin,
            &serde_json::json!({"action": "set-tooltip", "text": text}),
        )
    }

    /// Kirim `kill` ke PS1 (lepas NotifyIcon), tunggu singkat, lalu paksa
    /// mati bila masih hidup — padanan `kill()` upstream.
    pub fn kill(&mut self) {
        let _ = send_command(
            &mut self.stdin,
            &serde_json::json!({"action": "kill"}),
        );
        for _ in 0..30 {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(10)),
                Err(_) => break,
            }
        }
        let _ = self.child.kill();
    }
}

#[cfg(not(windows))]
impl WinTrayHandle {
    pub fn update_item(
        &mut self,
        _index: usize,
        _title: &str,
        _enabled: bool,
    ) -> Result<(), String> {
        Err("Windows tray not available on this platform".to_string())
    }

    pub fn set_tooltip(&mut self, _text: &str) -> Result<(), String> {
        Err("Windows tray not available on this platform".to_string())
    }

    pub fn kill(&mut self) {}
}

/// Cari `tray.ps1`: di sebelah binary, atau di layout repo saat development.
#[cfg(windows)]
fn tray_script_path() -> Result<std::path::PathBuf, String> {
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("tray.ps1"));
            candidates.push(dir.join("app").join("tray.ps1"));
            candidates.push(
                dir.join("../..")
                    .join("cli")
                    .join("src")
                    .join("cli")
                    .join("tray")
                    .join("tray.ps1"),
            );
            candidates.push(
                dir.join("..")
                    .join("src")
                    .join("cli")
                    .join("tray")
                    .join("tray.ps1"),
            );
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(
            cwd.join("src").join("cli").join("tray").join("tray.ps1"),
        );
        candidates.push(
            cwd.join("cli")
                .join("src")
                .join("cli")
                .join("tray")
                .join("tray.ps1"),
        );
    }
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| {
            "tray.ps1 not found next to the 9router-rs binary or in cli/src/cli/tray; Windows tray not started"
                .to_string()
        })
}

/// Initialize Windows tray using PowerShell NotifyIcon (padanan
/// `initWinTray({ iconPath, tooltip, items, onClick })`).
///
/// Di luar Windows selalu `Err("... not available ...")`.
pub fn init_win_tray(
    icon_path: &Path,
    tooltip: &str,
    items: &[TrayItem],
    on_click: impl Fn(usize) + Send + Sync + 'static,
) -> Result<WinTrayHandle, String> {
    #[cfg(windows)]
    {
        return init_win_tray_windows(icon_path, tooltip, items, on_click);
    }
    #[cfg(not(windows))]
    {
        let _ = (icon_path, tooltip, items, &on_click);
        Err("Windows tray not available on this platform".to_string())
    }
}

#[cfg(windows)]
fn init_win_tray_windows(
    icon_path: &Path,
    tooltip: &str,
    items: &[TrayItem],
    on_click: impl Fn(usize) + Send + Sync + 'static,
) -> Result<WinTrayHandle, String> {
    use std::io::{BufRead, BufReader};
    use std::os::windows::process::CommandExt;

    if !icon_path.is_file() {
        return Err(format!("tray icon not found: {}", icon_path.display()));
    }
    let script_path = tray_script_path()?;

    let mut command = std::process::Command::new("powershell.exe");
    command
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-InputFormat",
            "Text",
            "-OutputFormat",
            "Text",
            "-File",
        ])
        .arg(&script_path)
        .arg("-IconPath")
        .arg(icon_path)
        .arg("-Tooltip")
        .arg(tooltip)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = command
        .spawn()
        .map_err(|e| format!("spawn powershell.exe: {e}"))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "powershell stdin unavailable".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "powershell stdout unavailable".to_string())?;

    // Reader thread: baris JSON {type:"click", index} dari PS1 -> callback.
    let on_click = std::sync::Arc::new(on_click);
    std::thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            let Ok(line) = line else { break };
            let Ok(evt) = serde_json::from_str::<serde_json::Value>(&line) else {
                continue;
            };
            if evt.get("type").and_then(|v| v.as_str()) == Some("click") {
                if let Some(index) = evt.get("index").and_then(|v| v.as_u64()) {
                    on_click(index as usize);
                }
            }
        }
    });

    // Kirim menu items awal (upstream: add-item per item setelah spawn).
    for (index, item) in items.iter().enumerate() {
        send_command(
            &mut stdin,
            &serde_json::json!({
                "action": "add-item",
                "index": index,
                "title": item.title,
                "enabled": item.enabled,
            }),
        )?;
    }

    Ok(WinTrayHandle { child, stdin })
}
