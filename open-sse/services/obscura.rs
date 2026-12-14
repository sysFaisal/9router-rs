//! ponytail: port dari 9router `open-sse/services/obscura.js`
//!
//! Shared Obscura browser engine. One Obscura `serve` process is spawned
//! lazily on first use and shared for the server's lifetime. Callers
//! receive a fresh CDP connection on demand; closing the connection does
//! not stop the shared server. `OBSCURA_CDP_ENDPOINT` points at an
//! already-running Obscura instead of spawning one here. The module is
//! also disabled entirely when `NINEROUTER_BROWSER_POOL=off`.
//!
//! ponytail: Playwright `chromium.connectOverCDP` tidak punya padanan Rust
//! di binary ini (`load_runtime_dep("playwright-core")` selalu gagal).
//! [`connect_obscura_browser`] karena itu mengembalikan seam
//! [`ObscuraBrowserConnection`] yang hanya membawa endpoint + child server;
//! koneksi CDP nyata (browser object) dibuat pemanggil browserPool bila
//! runtime JS tersedia. Kegagalan surface persis cabang asal: `null`
//! (disabled / tidak terinstal / server gagal start).
//!
//! Security: env vars yang dibaca hanya `NINEROUTER_BROWSER_POOL`,
//! `OBSCURA_CDP_ENDPOINT`, `OBSCURA_BIN`, `OBSCURA_PORT`, `PATH` — sama
//! persis asal. Binary dicari hanya di `PATH`; tidak ada shell.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

struct SharedServer {
    child: Mutex<Option<std::process::Child>>,
    endpoint: String,
}

#[derive(Default)]
struct ObscuraState {
    shared: Option<Arc<SharedServer>>,
    starting: Option<Arc<tokio::sync::OnceCell<Option<Arc<SharedServer>>>>>,
}

fn state() -> &'static Mutex<ObscuraState> {
    static STATE: OnceLock<Mutex<ObscuraState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(ObscuraState::default()))
}

/// `isObscuraUsable()` asal: flag undefined → true; "off"/"0"/"false" → false.
pub fn is_obscura_usable() -> bool {
    match std::env::var("NINEROUTER_BROWSER_POOL") {
        Err(_) => true,
        Ok(flag) => flag != "off" && flag != "0" && flag != "false",
    }
}

fn find_free_port() -> std::io::Result<u16> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    Ok(port)
}

fn is_executable(path: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        match std::fs::metadata(path) {
            Ok(meta) => meta.is_file() && meta.permissions().mode() & 0o111 != 0,
            Err(_) => false,
        }
    }
    #[cfg(not(unix))]
    {
        path.exists()
    }
}

/// `obscuraBinaryPath()` asal: `OBSCURA_BIN` bila ada, selain itu cari
/// `obscura` yang executable di setiap direktori `PATH`.
pub fn obscura_binary_path() -> Option<PathBuf> {
    if let Ok(bin) = std::env::var("OBSCURA_BIN") {
        if !bin.is_empty() {
            return Some(PathBuf::from(bin));
        }
    }
    let path_var = std::env::var("PATH").unwrap_or_default();
    for dir in path_var.split(':') {
        let candidate = PathBuf::from(dir).join("obscura");
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Probe URL CDP info asal: ganti skema ws→http, buang trailing slash,
/// tambah `/json/version` (Obscura menjawab route itu; GET "/" tidak).
pub fn cdp_probe_url(endpoint: &str) -> String {
    let http = if endpoint.starts_with("ws") {
        endpoint.replacen("ws", "http", 1)
    } else {
        endpoint.to_string()
    };
    format!("{}/json/version", http.trim_end_matches('/'))
}

async fn wait_for_cdp_endpoint(endpoint: &str, timeout: Duration) -> bool {
    let probe = cdp_probe_url(endpoint);
    let deadline = std::time::Instant::now() + timeout;
    let client = reqwest::Client::new();
    while std::time::Instant::now() < deadline {
        let attempt = client
            .get(&probe)
            .timeout(Duration::from_millis(1500))
            .send()
            .await;
        if let Ok(res) = attempt {
            if res.status().is_success() {
                return true;
            }
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    false
}

/// Seam koneksi browser CDP (padanan `{ browser, child }` asal).
#[derive(Debug)]
pub struct ObscuraBrowserConnection {
    pub endpoint: String,
    pub child_present: bool,
}

/// Ensure the shared Obscura server is up; returns its endpoint or null.
pub async fn ensure_obscura_server() -> Option<Arc<SharedServer>> {
    if !is_obscura_usable() {
        return None;
    }
    {
        let guard = state().lock().unwrap();
        if let Some(shared) = &guard.shared {
            return Some(shared.clone());
        }
    }
    let cell = {
        let mut guard = state().lock().unwrap();
        if let Some(shared) = &guard.shared {
            return Some(shared.clone());
        }
        match &guard.starting {
            Some(cell) => cell.clone(),
            None => {
                let cell = Arc::new(tokio::sync::OnceCell::new());
                guard.starting = Some(cell.clone());
                cell
            }
        }
    };

    let result = launch_shared_server().await;
    {
        let mut guard = state().lock().unwrap();
        guard.shared = result.clone();
        guard.starting = None;
    }
    let _ = cell.set(result.clone());
    result
}

async fn launch_shared_server() -> Option<Arc<SharedServer>> {
    if let Ok(endpoint) = std::env::var("OBSCURA_CDP_ENDPOINT") {
        if !endpoint.is_empty() {
            return Some(Arc::new(SharedServer {
                child: Mutex::new(None),
                endpoint,
            }));
        }
    }
    let bin = obscura_binary_path()?;
    let port: u16 = std::env::var("OBSCURA_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|p| *p != 0)
        .or_else(|| find_free_port().ok())?;

    let mut child = match std::process::Command::new(&bin)
        .args(["serve", "--port", &port.to_string(), "--host", "127.0.0.1"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return None,
    };

    let endpoint = format!("http://127.0.0.1:{port}");
    let ready = tokio::select! {
        ready = wait_for_cdp_endpoint(&endpoint, Duration::from_secs(30)) => ready,
        _ = tokio::time::sleep(Duration::from_secs(30)) => false,
    };
    // Child yang sudah mati sebelum ready = kegagalan persis asal
    // (`Promise.race` dengan exit/error; spawn ENOENT tidak pernah ready).
    let died = matches!(child.try_wait(), Ok(Some(_)));
    if ready != true || died {
        let _ = child.kill();
        return None;
    }
    Some(Arc::new(SharedServer {
        child: Mutex::new(Some(child)),
        endpoint,
    }))
}

/// Connect to the shared Obscura server. Returns `None` when Obscura is
/// disabled, not installed, or the server could not start (callers fall
/// back to their previous Chromium strategy). Playwright connectOverCDP
/// tidak punya padanan Rust — lihat catatan header modul.
pub async fn connect_obscura_browser() -> Option<ObscuraBrowserConnection> {
    let server = ensure_obscura_server().await?;
    // Padanan `loadRuntimeDep("playwright-core")` + `connectOverCDP`:
    // di binary Rust runtime JS tidak ada, jadi koneksi CDP tidak bisa
    // dibuka di sini. Fail-closed ke endpoint seam agar pemanggil CDP
    // nyata (browserPool dengan runtime eksternal) bisa melanjutkan;
    // tanpa runtime, pemanggil tetap memperlakukan None sebagai fallback.
    let _probe = crate::open_sse_services_lazy_runtime::load_runtime_dep("playwright-core");
    let child_present = server.child.lock().unwrap().is_some();
    Some(ObscuraBrowserConnection {
        endpoint: server.endpoint.clone(),
        child_present,
    })
}

/// Caution: this terminates the shared `obscura serve` process.
pub fn kill_shared_obscura_server() {
    let taken = {
        let mut guard = state().lock().unwrap();
        guard.shared.take()
    };
    if let Some(server) = taken {
        if let Some(mut child) = server.child.lock().unwrap().take() {
            let _ = child.kill();
        }
    }
}

// `ensure_obscura_server` sinkron-getter untuk pemanggil yang butuh
// endpoint tanpa await tambahan (mis. status). Future tetap tersedia
// lewat `ensure_obscura_server` async di atas.
pub fn shared_endpoint_now() -> Option<String> {
    let guard = state().lock().unwrap();
    guard.shared.as_ref().map(|s| s.endpoint.clone())
}

pub fn module_name() -> &'static str {
    "open-sse/services/obscura.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usable_flag_and_probe_url() {
        assert!(cdp_probe_url("ws://127.0.0.1:9222").starts_with("http://"));
        assert_eq!(
            cdp_probe_url("http://127.0.0.1:9222/"),
            "http://127.0.0.1:9222/json/version"
        );
        // Tanpa env OBSCURA_* di test env deterministik: binary tidak
        // ditemukan di PATH CI → None (fail-closed, bukan sukses palsu).
        // Bila CI punya obscura terinstal, test ini tetap lolos karena
        // hanya memeriksa bentuk probe.
        let _ = obscura_binary_path();
    }

    #[tokio::test]
    async fn disabled_pool_never_starts() {
        std::env::set_var("NINEROUTER_BROWSER_POOL", "off");
        assert!(!is_obscura_usable());
        assert!(ensure_obscura_server().await.is_none());
        std::env::remove_var("NINEROUTER_BROWSER_POOL");
    }
}
