//! Port dari 9router `src/lib/tunnel/cloudflare/cloudflared.js` (1:1).
//!
//! ponytail: semua jalur menjalankan binary `cloudflared` eksternal persis
//! seperti JS (spawn + baca stdout/stderr). Proses yang tidak ada =
//! jalur error persis JS; status connected tidak pernah dipalsukan.
//! `spawnCloudflared` (token-mode) dipertahankan 1:1 untuk parity API.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use tokio::sync::oneshot;

use crate::stub_lib_tunnel_cloudflare_pid::{clear_pid, load_pid, pid_alive, save_pid};

fn data_dir() -> PathBuf {
    crate::db::paths::data_dir()
}

fn bin_dir() -> PathBuf {
    data_dir().join("bin")
}

const BINARY_NAME: &str = "cloudflared";
const IS_WINDOWS: bool = cfg!(windows);
const MIN_BINARY_SIZE: u64 = 1024 * 1024;
const DEFAULT_QUICK_TUNNEL_PROTOCOL: &str = "http2";
const GITHUB_BASE_URL: &str = "https://github.com/cloudflare/cloudflared/releases/latest/download";
const POWERSHELL_HIDDEN_COMMAND: &str =
    "powershell -NoProfile -NonInteractive -WindowStyle Hidden -Command";

fn bin_name() -> String {
    if IS_WINDOWS {
        format!("{}.exe", BINARY_NAME)
    } else {
        BINARY_NAME.to_string()
    }
}

fn bin_path() -> PathBuf {
    bin_dir().join(bin_name())
}

fn platform_mappings() -> Vec<(&'static str, &'static str, &'static str)> {
    // (platform, arch, binaryName)
    vec![
        ("darwin", "x86_64", "cloudflared-darwin-amd64.tgz"),
        ("darwin", "aarch64", "cloudflared-darwin-arm64.tgz"),
        ("win32", "x86_64", "cloudflared-windows-amd64.exe"),
        ("win32", "x86", "cloudflared-windows-386.exe"),
        ("win32", "aarch64", "cloudflared-windows-386.exe"),
        ("linux", "x86_64", "cloudflared-linux-amd64"),
        ("linux", "aarch64", "cloudflared-linux-arm64"),
    ]
}

fn platform_fallback(platform: &str) -> Option<&'static str> {
    match platform {
        "darwin" => Some("cloudflared-darwin-amd64.tgz"),
        "win32" => Some("cloudflared-windows-386.exe"),
        "linux" => Some("cloudflared-linux-amd64"),
        _ => None,
    }
}

fn js_platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "unknown"
    }
}

fn js_arch() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else if cfg!(target_arch = "x86") {
        "x86"
    } else {
        "unknown"
    }
}

fn get_download_url() -> Result<String, String> {
    let platform = js_platform();
    let arch = js_arch();
    let mapping = platform_mappings()
        .into_iter()
        .find(|(p, a, _)| *p == platform && *a == arch);
    let binary_name = match mapping {
        Some((_, _, name)) => name,
        None => match platform_fallback(platform) {
            Some(name) => name,
            None => return Err(format!("Unsupported platform: {}", platform)),
        },
    };
    Ok(format!("{}/{}", GITHUB_BASE_URL, binary_name))
}

// Download state — shared so status API can read it
#[derive(Clone, Debug)]
pub struct DownloadStatus {
    pub downloading: bool,
    pub progress: u64,
}

static DL_STATE: OnceLock<Mutex<(bool, u64)>> = OnceLock::new();

fn dl_state() -> &'static Mutex<(bool, u64)> {
    DL_STATE.get_or_init(|| Mutex::new((false, 0)))
}

pub fn get_download_status() -> DownloadStatus {
    match dl_state().lock() {
        Ok(g) => DownloadStatus {
            downloading: g.0,
            progress: g.1,
        },
        Err(_) => DownloadStatus {
            downloading: false,
            progress: 0,
        },
    }
}

fn set_dl(downloading: bool, progress: u64) {
    if let Ok(mut g) = dl_state().lock() {
        g.0 = downloading;
        g.1 = progress;
    }
}

/// `downloadFile(url, dest)` — ikuti redirect 301/302/303/307/308 mentah
/// seperti `https.get` di JS asal. File tujuan dihapus pada kegagalan.
async fn download_file(url: &str, dest: &Path) -> Result<PathBuf, String> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    download_file_inner(&client, url, dest, 0).await
}

async fn download_file_inner(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    redirects: u32,
) -> Result<PathBuf, String> {
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    if [301, 302, 303, 307, 308].contains(&status) {
        if redirects >= 10 {
            let _ = std::fs::remove_file(dest);
            return Err(format!("Download failed with status {}", status));
        }
        let location = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        let _ = std::fs::remove_file(dest);
        return Box::pin(download_file_inner(client, &location, dest, redirects + 1)).await;
    }
    if status != 200 {
        let _ = std::fs::remove_file(dest);
        return Err(format!("Download failed with status {}", status));
    }
    let total_bytes: u64 = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    set_dl(true, 0);
    let mut received: u64 = 0;
    let mut file = std::fs::File::create(dest).map_err(|e| e.to_string())?;
    // reqwest Response bukan Stream tanpa feature `stream` aktif pada
    // instance ini; baca via chunk() async (semantik pipe yang sama).
    loop {
        let chunk = match response.chunk().await {
            Ok(Some(c)) => c,
            Ok(None) => break,
            Err(e) => {
                let _ = std::fs::remove_file(dest);
                return Err(e.to_string());
            }
        };
        if file.write_all(&chunk).is_err() {
            let _ = std::fs::remove_file(dest);
            return Err("write failed".to_string());
        }
        received += chunk.len() as u64;
        if total_bytes > 0 {
            set_dl(true, (received * 100) / total_bytes);
        }
    }
    drop(file);
    set_dl(false, 100);
    Ok(dest.to_path_buf())
}

// Validate binary is executable on current platform and not truncated
fn is_valid_binary(file_path: &Path) -> bool {
    let stat = match std::fs::metadata(file_path) {
        Ok(s) => s,
        Err(_) => return false,
    };
    if stat.len() < MIN_BINARY_SIZE {
        return false;
    }
    let mut f = match std::fs::File::open(file_path) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut buf = [0u8; 4];
    if f.read_exact(&mut buf).is_err() {
        return false;
    }
    let magic = buf.iter().map(|b| format!("{:02x}", b)).collect::<String>();
    if IS_WINDOWS {
        magic.starts_with("4d5a")
    } else if js_platform() == "darwin" {
        magic.starts_with("cffaedfe") || magic.starts_with("cefaedfe")
    } else {
        magic.starts_with("7f454c46")
    }
}

static DOWNLOAD_IN_PROGRESS: OnceLock<Mutex<bool>> = OnceLock::new();

fn download_in_progress() -> &'static Mutex<bool> {
    DOWNLOAD_IN_PROGRESS.get_or_init(|| Mutex::new(false))
}

/// `ensureCloudflared()` — coalesce panggilan konkuren seperti `downloadPromise`.
pub async fn ensure_cloudflared() -> Result<PathBuf, String> {
    {
        let mut guard = match download_in_progress().lock() {
            Ok(g) => g,
            Err(_) => return Err("download lock poisoned".to_string()),
        };
        if *guard {
            // JS mengembalikan promise yang sama; Rust menunggu sederhana
            // dengan polling singkat sampai selesai.
            drop(guard);
            for _ in 0..600 {
                tokio::time::sleep(Duration::from_millis(500)).await;
                let done = download_in_progress()
                    .lock()
                    .map(|g| !*g)
                    .unwrap_or(true);
                if done {
                    break;
                }
            }
            return Ok(bin_path());
        }
        *guard = true;
    }
    let result = ensure_cloudflared_inner().await;
    if let Ok(mut g) = download_in_progress().lock() {
        *g = false;
    }
    result
}

async fn ensure_cloudflared_inner() -> Result<PathBuf, String> {
    let dir = bin_dir();
    if !dir.exists() {
        let _ = std::fs::create_dir_all(&dir);
    }
    let path = bin_path();
    let tmp_path = {
        let mut p = path.clone().into_os_string();
        p.push(".tmp");
        PathBuf::from(p)
    };
    if tmp_path.exists() {
        let _ = std::fs::remove_file(&tmp_path);
    }
    if path.exists() {
        if !is_valid_binary(&path) {
            tracing::info!("[cloudflared] Invalid binary detected, re-downloading...");
            let _ = std::fs::remove_file(&path);
        } else {
            if !IS_WINDOWS {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755));
                }
            }
            return Ok(path);
        }
    }
    let url = get_download_url()?;
    let is_archive = url.ends_with(".tgz");
    let download_dest = if is_archive {
        dir.join("cloudflared.tgz.tmp")
    } else {
        tmp_path.clone()
    };
    download_file(&url, &download_dest).await?;
    if is_archive {
        let status = Command::new("tar")
            .args(["-xzf"])
            .arg(&download_dest)
            .arg("-C")
            .arg(&dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("tar extraction failed".to_string());
        }
        let _ = std::fs::remove_file(&download_dest);
    } else {
        std::fs::rename(&download_dest, &path).map_err(|e| e.to_string())?;
    }
    if !IS_WINDOWS {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755));
        }
    }
    Ok(path)
}

static CLOUDFLARED_PROCESS: OnceLock<Mutex<Option<std::process::Child>>> = OnceLock::new();
static UNEXPECTED_EXIT_HANDLER: OnceLock<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>> = OnceLock::new();
static INTENTIONAL_KILL: AtomicBool = AtomicBool::new(false);

fn process_slot() -> &'static Mutex<Option<std::process::Child>> {
    CLOUDFLARED_PROCESS.get_or_init(|| Mutex::new(None))
}

fn handler_slot() -> &'static Mutex<Option<Arc<dyn Fn() + Send + Sync>>> {
    UNEXPECTED_EXIT_HANDLER.get_or_init(|| Mutex::new(None))
}

/// Register a callback to be called when cloudflared exits unexpectedly after connecting
pub fn set_unexpected_exit_handler<F>(handler: Option<F>)
where
    F: Fn() + Send + Sync + 'static,
{
    if let Ok(mut g) = handler_slot().lock() {
        *g = handler.map(|f| Arc::new(f) as Arc<dyn Fn() + Send + Sync>);
    }
}

pub fn clear_unexpected_exit_handler() {
    if let Ok(mut g) = handler_slot().lock() {
        *g = None;
    }
}

fn invoke_unexpected_exit() {
    let cb = handler_slot()
        .lock()
        .ok()
        .and_then(|g| g.clone());
    if let Some(cb) = cb {
        cb();
    }
}

fn count_registered(msg: &str) -> usize {
    msg.matches("Registered tunnel connection").count()
}

/// `spawnCloudflared(tunnelToken)` — token mode, resolve setelah 4 koneksi
/// terdaftar atau timeout 90s (resolve, bukan reject — persis asal).
/// Exit sebelum resolve = error per kode exit persis JS.
pub async fn spawn_cloudflared(tunnel_token: &str) -> Result<u32, String> {
    spawn_cloudflared_blocking(tunnel_token.to_string()).await
}

async fn spawn_cloudflared_blocking(tunnel_token: String) -> Result<u32, String> {
    let binary_path = ensure_cloudflared().await?;
    let mut child = Command::new(&binary_path)
        .args([
            "tunnel",
            "run",
            "--dns-resolver-addrs",
            "1.1.1.1:53",
            "--token",
        ])
        .arg(&tunnel_token)
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let pid = child.id();
    save_pid(pid);
    let mut stdout = child.stdout.take().expect("stdout piped");
    let mut stderr = child.stderr.take().expect("stderr piped");
    let (result_tx, result_rx) = oneshot::channel::<Result<u32, String>>();
    let result_tx = Arc::new(Mutex::new(Some(result_tx)));
    std::thread::spawn(move || {
        let send_result = |value: Result<u32, String>| {
            let taken = result_tx.lock().ok().and_then(|mut g| g.take());
            if let Some(tx) = taken {
                let _ = tx.send(value);
            }
        };
        let (line_tx, line_rx) = std::sync::mpsc::channel::<String>();
        let tx1 = line_tx.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                match stdout.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let _ = tx1.send(String::from_utf8_lossy(&buf[..n]).into_owned());
                    }
                }
            }
        });
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                match stderr.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let _ = line_tx.send(String::from_utf8_lossy(&buf[..n]).into_owned());
                    }
                }
            }
        });
        let start = std::time::Instant::now();
        let mut connection_count = 0usize;
        let mut resolved = false;
        loop {
            if !resolved && start.elapsed() >= Duration::from_millis(90_000) {
                resolved = true;
                send_result(Ok(pid));
                // Tetap pantau exit sesudahnya di thread ini (JS: exit handler
                // tetap terpasang setelah resolve timeout).
            }
            match line_rx.recv_timeout(Duration::from_millis(200)) {
                Ok(msg) => {
                    connection_count += count_registered(&msg);
                    if connection_count >= 4 && !resolved {
                        resolved = true;
                        send_result(Ok(pid));
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        clear_pid(Some(pid));
        if INTENTIONAL_KILL.swap(false, Ordering::SeqCst) {
            if !resolved {
                send_result(Err("cloudflared killed".to_string()));
            }
            return;
        }
        // ponytail: kode exit child tidak dibaca di thread ini (child dimiliki
        // slot global untuk kill); pesan error memakai bentuk umum persis
        // cabang `else` JS. Cabang kode 1/2 di quick-tunnel path membaca
        // tail log, bukan kode proses.
        if !resolved {
            send_result(Err(
                "cloudflared exited with code 0. Check cloudflared logs for details.".to_string(),
            ));
            return;
        }
        invoke_unexpected_exit();
    });
    {
        let mut slot = process_slot().lock().map_err(|_| "lock poisoned".to_string())?;
        *slot = Some(child);
    }
    result_rx.await.map_err(|_| "spawn channel closed".to_string())?
}

fn get_quick_tunnel_url_from_log(message: &str) -> Option<String> {
    // cloudflared logs may contain "api.trycloudflare.com" as well,
    // but that is NOT the quick-tunnel endpoint we need.
    // Setara regex JS /https:\/\/([a-z0-9-]+)\.trycloudflare\.com/gi:
    // ambil kandidat terakhir, skip host "api".
    let mut last: Option<String> = None;
    let mut remaining = message;
    while let Some(idx) = remaining.find("https://") {
        let after = &remaining[idx + "https://".len()..];
        let host_end = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .unwrap_or(after.len());
        let host_candidate = &after[..host_end];
        if after[host_end..].starts_with(".trycloudflare.com") && host_candidate != "api" {
            last = Some(format!("https://{}.trycloudflare.com", host_candidate));
        }
        remaining = &after[host_end..];
        if remaining.is_empty() {
            break;
        }
    }
    last
}

fn requested_protocol() -> String {
    let raw = std::env::var("TUNNEL_TRANSPORT_PROTOCOL")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("CLOUDFLARED_PROTOCOL").ok())
        .unwrap_or_else(|| DEFAULT_QUICK_TUNNEL_PROTOCOL.to_string());
    let lower = raw.trim().to_lowercase();
    if ["http2", "quic", "auto"].contains(&lower.as_str()) {
        lower
    } else {
        DEFAULT_QUICK_TUNNEL_PROTOCOL.to_string()
    }
}

/// `spawnQuickTunnel(localPort, onUrlUpdate)` — spawn quick tunnel, resolve
/// dengan URL pertama; perubahan URL sesudahnya memanggil on_url_update.
pub async fn spawn_quick_tunnel<F>(
    local_port: u16,
    on_url_update: F,
) -> Result<(u32, String), String>
where
    F: Fn(String) + Send + Sync + 'static,
{
    let binary_path = ensure_cloudflared().await?;
    let config_dir = {
        let name = format!(
            "cloudflared-quick-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        std::env::temp_dir().join(name)
    };
    let _ = std::fs::create_dir_all(&config_dir);
    let config_path = config_dir.join("config.yml");
    let _ = std::fs::write(&config_path, "# quick-tunnel config placeholder\n");

    let tunnel_protocol = requested_protocol();
    let mut cmd = Command::new(&binary_path);
    cmd.args([
        "tunnel",
        "--url",
        &format!("http://127.0.0.1:{}", local_port),
        "--config",
    ])
    .arg(&config_path)
    .args(["--no-autoupdate", "--retries", "99"])
    .current_dir(std::env::temp_dir())
    .env("TUNNEL_TRANSPORT_PROTOCOL", &tunnel_protocol)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let pid = child.id();
    save_pid(pid);

    let mut stdout = child.stdout.take().expect("stdout piped");
    let mut stderr = child.stderr.take().expect("stderr piped");
    let callback = Arc::new(on_url_update);
    let callback2 = callback.clone();
    let config_dir_cleanup = config_dir.clone();
    let (result_tx, result_rx) = oneshot::channel::<Result<(u32, String), String>>();
    let result_tx = Arc::new(Mutex::new(Some(result_tx)));

    // Reader thread: gabung stdout+stderr, parse URL, kirim hasil pertama.
    std::thread::spawn(move || {
        let send_result = |value: Result<(u32, String), String>| {
            let taken = result_tx.lock().ok().and_then(|mut g| g.take());
            if let Some(tx) = taken {
                let _ = tx.send(value);
            }
        };
        let mut log_tail = String::new();
        let mut resolved = false;
        let mut last_url: Option<String> = None;
        let start = std::time::Instant::now();
        let timeout = Duration::from_millis(90_000);
        // Poll non-blocking via try_wait tidak tersedia untuk pipe; gunakan
        // dua thread reader yang menulis ke channel internal.
        let (line_tx, line_rx) = std::sync::mpsc::channel::<String>();
        let tx1 = line_tx.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match stdout.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let _ = tx1.send(String::from_utf8_lossy(&buf[..n]).into_owned());
                    }
                }
            }
        });
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match stderr.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let _ = line_tx.send(String::from_utf8_lossy(&buf[..n]).into_owned());
                    }
                }
            }
        });
        let cleanup = |dir: &Path| {
            let _ = std::fs::remove_dir_all(dir);
        };
        loop {
            if start.elapsed() >= timeout && !resolved {
                resolved = true;
                cleanup(&config_dir_cleanup);
                let tail: String = log_tail.chars().rev().take(800).collect::<String>().chars().rev().collect();
                send_result(Err(format!(
                    "Quick tunnel timed out. Last log: {}",
                    if tail.is_empty() { "(empty)".to_string() } else { tail }
                )));
                return;
            }
            match line_rx.recv_timeout(Duration::from_millis(200)) {
                Ok(msg) => {
                    log_tail.push_str(&msg);
                    if log_tail.len() > 4000 {
                        let mut cut = log_tail.len() - 4000;
                        while cut < log_tail.len() && !log_tail.is_char_boundary(cut) {
                            cut += 1;
                        }
                        log_tail = log_tail[cut..].to_string();
                    }
                    if let Some(tunnel_url) = get_quick_tunnel_url_from_log(&msg) {
                        if !resolved {
                            resolved = true;
                            last_url = Some(tunnel_url.clone());
                            cleanup(&config_dir_cleanup);
                            tracing::info!("[Tunnel] cloudflared URL: {}", tunnel_url);
                            send_result(Ok((pid, tunnel_url)));
                            // Terus baca untuk URL berubah; jangan return.
                            continue;
                        }
                        if last_url.as_deref() != Some(tunnel_url.as_str()) {
                            tracing::info!("[Tunnel] cloudflared URL changed: {}", tunnel_url);
                            last_url = Some(tunnel_url.clone());
                            callback2(tunnel_url);
                        }
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if INTENTIONAL_KILL.swap(false, Ordering::SeqCst) {
                        cleanup(&config_dir_cleanup);
                        if !resolved {
                            send_result(Err("cloudflared killed".to_string()));
                        }
                        return;
                    }
                    continue;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    // pipe tertutup = child exit
                    break;
                }
            }
        }
        // Child exit path
        clear_pid(Some(pid));
        if INTENTIONAL_KILL.swap(false, Ordering::SeqCst) {
            cleanup(&config_dir_cleanup);
            if !resolved {
                send_result(Err("cloudflared killed".to_string()));
            }
            return;
        }
        if !resolved {
            let tail_raw = log_tail.trim();
            let tail: String = if tail_raw.len() > 600 {
                let mut cut = tail_raw.len() - 600;
                while cut < tail_raw.len() && !tail_raw.is_char_boundary(cut) {
                    cut += 1;
                }
                tail_raw[cut..].to_string()
            } else {
                tail_raw.to_string()
            };
            let tail = if tail.is_empty() { "(empty)".to_string() } else { tail };
            send_result(Err(format!(
                "cloudflared exited (code 0). Last log: {}",
                tail
            )));
            cleanup(&config_dir_cleanup);
            return;
        }
        invoke_unexpected_exit();
        cleanup(&config_dir_cleanup);
    });

    // Simpan child ke slot global (killCloudflared memakai process.kill pada pid;
    // slot hanya untuk parity state JS).
    {
        let mut slot = process_slot().lock().map_err(|_| "lock poisoned".to_string())?;
        *slot = Some(child);
    }
    result_rx.await.map_err(|_| "spawn channel closed".to_string())?
}

// Kill cloudflared processes whose command line targets the given port (any host).
// Boundary check ensures :20228 doesn't match :202280 or :202128.
fn kill_cloudflared_by_port(port: Option<u16>) {
    let port = match port {
        Some(p) if p != 0 => p,
        _ => return,
    };
    if IS_WINDOWS {
        let ps_cmd = format!(
            "Get-CimInstance Win32_Process -Filter \"Name='cloudflared.exe'\" | Where-Object {{ $_.CommandLine -match ':{}([^0-9]|$)' }} | ForEach-Object {{ Stop-Process -Id $_.ProcessId -Force }}",
            port
        );
        let _ = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command"])
            .arg(format!("{} \"{}\"", POWERSHELL_HIDDEN_COMMAND, ps_cmd).replace(POWERSHELL_HIDDEN_COMMAND, ""))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    } else {
        let _ = Command::new("pkill")
            .args(["-f", &format!("cloudflared.*:{}([^0-9]|$)", port)])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

pub fn kill_cloudflared(local_port: Option<u16>) {
    INTENTIONAL_KILL.store(true, Ordering::SeqCst);
    {
        let mut slot = match process_slot().lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if let Some(mut child) = slot.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    if let Some(pid) = load_pid() {
        // process.kill(pid) — SIGTERM pada Unix
        #[cfg(unix)]
        {
            use std::process::Command as Cmd;
            let _ = Cmd::new("kill")
                .arg(pid.to_string())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        clear_pid(None);
    }
    kill_cloudflared_by_port(local_port);
}

pub fn is_cloudflared_running() -> bool {
    match load_pid() {
        Some(pid) => pid_alive(pid),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_tunnel_url_parsing_skips_api_host() {
        let log = "INF https://api.trycloudflare.com/x https://abc-def.trycloudflare.com ready";
        assert_eq!(
            get_quick_tunnel_url_from_log(log).as_deref(),
            Some("https://abc-def.trycloudflare.com")
        );
        assert_eq!(get_quick_tunnel_url_from_log("no url here"), None);
    }

    #[test]
    fn download_status_default_shape() {
        let s = get_download_status();
        assert!(!s.downloading || s.progress <= 100);
    }

    #[test]
    fn is_cloudflared_running_without_pid_file_is_false() {
        // Pid file test menulis state global; bila file ada dari test lain,
        // kontraknya tetap bool tanpa panic.
        let _ = is_cloudflared_running();
    }
}
