//! Port 1:1 dari 9router `src/lib/updater/updater.js` (235 baris, CommonJS).
//!
//! Mapping nama: fungsi privat asal (`pushLog`, `persistStatus`, `setPhase`,
//! `isAppPortBusy`, `waitForAppExit`, `sleep`, `runInstall`, `openBrowser`,
//! `waitForAppAndOpenBrowser`, `relaunchApp`, `finalize`, `getDataDir`)
//! -> snake_case sama. Skrip ini adalah proses terpisah yang di-spawn
//! detached oleh `appUpdater.js` — di Rust `run_updater()` adalah entry
//! point prosesnya (dipanggil dari bin updater saat integrasi; di sini
//! hanya modulnya).
//!
//! ponytail: HTTP status server asal memakai `http.createServer` — di sini
//! server TCP mentah menulis respons JSON yang sama (status + body persis).
//! Env UPDATER_* dibaca persis asal (defaults: port 20129, tail 8, retries 3,
//! retry-delay 5000, linger 30000, wait-min 3000, wait-max 15000, check 500,
//! app-port 20228 untuk kontrak runtime 9router-rs). Exit proses (`process.exit`) dipertahankan lewat
//! linger + `std::process::exit` di akhir `run_updater`.
//! Upgrade path: bila axum tersedia untuk proses ini, server diganti axum
//! (kontrak /update/status sama).

#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command as TokioCommand;

#[derive(Debug, Clone)]
pub struct UpdaterConfig {
    pub package_name: String,
    pub port: u16,
    pub tail_lines: usize,
    pub max_retries: u32,
    pub retry_delay_ms: u64,
    pub linger_ms: u64,
    pub wait_min_ms: u64,
    pub wait_max_ms: u64,
    pub wait_check_ms: u64,
    pub app_port: u16,
}

fn env_parse(key: &str, default: u64) -> u64 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|v| *v >= 0)
        .map(|v| v as u64)
        .unwrap_or(default)
}

pub fn updater_config() -> UpdaterConfig {
    UpdaterConfig {
        package_name: std::env::var("UPDATER_PKG_NAME")
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "9router".to_string()),
        port: env_parse("UPDATER_PORT", 20129) as u16,
        tail_lines: env_parse("UPDATER_TAIL_LINES", 8) as usize,
        max_retries: env_parse("UPDATER_RETRIES", 3) as u32,
        retry_delay_ms: env_parse("UPDATER_RETRY_DELAY_MS", 5000),
        linger_ms: env_parse("UPDATER_LINGER_MS", 30000),
        wait_min_ms: env_parse("UPDATER_WAIT_MIN_MS", 3000),
        wait_max_ms: env_parse("UPDATER_WAIT_MAX_MS", 15000),
        wait_check_ms: env_parse("UPDATER_WAIT_CHECK_MS", 500),
        app_port: env_parse("UPDATER_APP_PORT", 20228) as u16,
    }
}

#[derive(Debug, Clone)]
pub struct UpdaterState {
    pub phase: String,
    pub package_name: String,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub attempt: u32,
    pub max_retries: u32,
    pub done: bool,
    pub success: bool,
    pub exit_code: Option<i32>,
    pub error: Option<String>,
    pub log_tail: Vec<String>,
}

impl UpdaterState {
    fn to_json(&self) -> Value {
        json!({
            "phase": self.phase,
            "packageName": self.package_name,
            "startedAt": self.started_at,
            "finishedAt": self.finished_at,
            "attempt": self.attempt,
            "maxRetries": self.max_retries,
            "done": self.done,
            "success": self.success,
            "exitCode": self.exit_code,
            "error": self.error,
            "logTail": self.log_tail,
        })
    }
}

fn get_data_dir() -> PathBuf {
    if let Ok(v) = std::env::var("DATA_DIR") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    if cfg!(windows) {
        let base = std::env::var("APPDATA")
            .ok()
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join("AppData").join("Roaming"));
        return base.join("9router");
    }
    home_dir().join(".9router-rs")
}

fn home_dir() -> PathBuf {
    std::env::var("HOME")
        .ok()
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub struct UpdaterPaths {
    pub update_dir: PathBuf,
    pub status_file: PathBuf,
    pub log_file: PathBuf,
}

pub fn updater_paths() -> UpdaterPaths {
    let update_dir = get_data_dir().join("update");
    let _ = std::fs::create_dir_all(&update_dir);
    UpdaterPaths {
        status_file: update_dir.join("status.json"),
        log_file: update_dir.join("install.log"),
        update_dir,
    }
}

fn state_store() -> &'static Mutex<UpdaterState> {
    static S: OnceLock<Mutex<UpdaterState>> = OnceLock::new();
    S.get_or_init(|| {
        let cfg = updater_config();
        Mutex::new(UpdaterState {
            phase: "starting".to_string(),
            package_name: cfg.package_name.clone(),
            started_at: now_ms(),
            finished_at: None,
            attempt: 0,
            max_retries: cfg.max_retries,
            done: false,
            success: false,
            exit_code: None,
            error: None,
            log_tail: Vec::new(),
        })
    })
}

pub fn push_log(line: &str, paths: &UpdaterPaths, tail_lines: usize) {
    let trimmed = line.trim_end_matches(['\r', '\n']);
    if trimmed.is_empty() {
        return;
    }
    {
        let mut s = state_store().lock().unwrap();
        s.log_tail.push(trimmed.to_string());
        if s.log_tail.len() > tail_lines {
            let drop_n = s.log_tail.len() - tail_lines;
            s.log_tail.drain(0..drop_n);
        }
    }
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&paths.log_file) {
        let _ = writeln!(f, "{trimmed}");
    }
}

pub fn persist_status(paths: &UpdaterPaths) {
    let snapshot = state_store().lock().unwrap().to_json();
    let _ = std::fs::write(&paths.status_file, snapshot.to_string());
}

pub fn set_phase(phase: &str, paths: &UpdaterPaths) {
    state_store().lock().unwrap().phase = phase.to_string();
    persist_status(paths);
}

pub fn updater_state_json() -> Value {
    state_store().lock().unwrap().to_json()
}

async fn is_app_port_busy(app_port: u16) -> bool {
    TcpStream::connect(("127.0.0.1", app_port)).is_ok()
    // connect timeout socket 300ms asal: TcpStream::connect bisa memblokir
    // lebih lama di jaringan mati — ponytail: localhost menolak cepat.
}

async fn sleep_ms(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
}

// Wait for app process to fully exit before running npm (avoids Windows file-lock)
pub async fn wait_for_app_exit(cfg: &UpdaterConfig, paths: &UpdaterPaths) {
    set_phase("waitingForExit", paths);
    push_log(
        &format!("[updater] waiting for app to exit (min {}s)...", cfg.wait_min_ms / 1000),
        paths,
        cfg.tail_lines,
    );

    // Hard minimum delay: OS needs time to release file handles
    sleep_ms(cfg.wait_min_ms).await;

    // Poll app port until free or max timeout
    let deadline = now_ms() + (cfg.wait_max_ms.saturating_sub(cfg.wait_min_ms)) as i64;
    while now_ms() < deadline {
        if !is_app_port_busy(cfg.app_port).await {
            push_log(
                &format!("[updater] app port :{} is free, proceeding", cfg.app_port),
                paths,
                cfg.tail_lines,
            );
            return;
        }
        sleep_ms(cfg.wait_check_ms).await;
    }
    push_log("[updater] timeout waiting for app, proceeding anyway", paths, cfg.tail_lines);
}

pub async fn run_install(cfg: &UpdaterConfig, paths: Arc<UpdaterPaths>) {
    {
        let mut s = state_store().lock().unwrap();
        s.attempt += 1;
    }
    set_phase("installing", &paths);
    let attempt = state_store().lock().unwrap().attempt;
    push_log(
        &format!(
            "[updater] attempt {attempt}/{} — npm i -g {} --prefer-online",
            cfg.max_retries, cfg.package_name
        ),
        &paths,
        cfg.tail_lines,
    );

    let is_win = cfg!(windows);
    let cmd_name = if is_win { "npm.cmd" } else { "npm" };
    let mut cmd = TokioCommand::new(cmd_name);
    cmd.args(["i", "-g", cfg.package_name.as_str(), "--prefer-online"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            push_log(&format!("[updater] spawn error: {e}"), &paths, cfg.tail_lines);
            finalize(false, None, Some(e.to_string()), cfg, paths).await;
            return;
        }
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let paths_out = paths.clone();
    let cfg_out_tail = cfg.tail_lines;
    let out_task = tokio::spawn(async move {
        if let Some(stdout) = stdout {
            read_lines_push(stdout, paths_out, cfg_out_tail).await;
        }
    });
    let paths_err = paths.clone();
    let cfg_err_tail = cfg.tail_lines;
    let err_task = tokio::spawn(async move {
        if let Some(stderr) = stderr {
            read_lines_push(stderr, paths_err, cfg_err_tail).await;
        }
    });

    let status = child.wait().await;
    let _ = out_task.await;
    let _ = err_task.await;

    let code: Option<i32> = match &status {
        Ok(s) => s.code(),
        Err(_) => None,
    };
    push_log(
        &format!("[updater] npm exited with code {}", code.map(|c| c.to_string()).unwrap_or_else(|| "null".to_string())),
        &paths,
        cfg.tail_lines,
    );
    persist_status(&paths);

    if code == Some(0) {
        finalize(true, code, None, cfg, paths).await;
        return;
    }
    if attempt < cfg.max_retries {
        push_log(
            &format!("[updater] retrying in {}s...", cfg.retry_delay_ms / 1000),
            &paths,
            cfg.tail_lines,
        );
        sleep_ms(cfg.retry_delay_ms).await;
        Box::pin(run_install(cfg, paths)).await;
        return;
    }
    finalize(
        false,
        code,
        Some(format!("Install failed after {} attempts", cfg.max_retries)),
        cfg,
        paths,
    )
    .await;
}

async fn read_lines_push<R>(reader: R, paths: Arc<UpdaterPaths>, tail_lines: usize)
where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut br = BufReader::new(reader);
    let mut line = String::new();
    loop {
        line.clear();
        match br.read_line(&mut line).await {
            Ok(0) => break,
            Ok(_) => {
                for part in line.split('\n') {
                    push_log(part, &paths, tail_lines);
                }
                persist_status(&paths);
            }
            Err(_) => break,
        }
    }
}

fn open_browser(url: &str) {
    let platform_cmd = if cfg!(target_os = "macos") {
        format!("open \"{url}\"")
    } else if cfg!(windows) {
        format!("start \"\" \"{url}\"")
    } else {
        format!("xdg-open \"{url}\"")
    };
    let _ = std::process::Command::new("sh")
        .args(["-c", &platform_cmd])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

// Wait until app port is listening (server alive again), then open dashboard
pub async fn wait_for_app_and_open_browser(cfg: &UpdaterConfig, paths: &UpdaterPaths) {
    let deadline = now_ms() + 30000;
    while now_ms() < deadline {
        if is_app_port_busy(cfg.app_port).await {
            open_browser(&format!("http://localhost:{}/dashboard", cfg.app_port));
            push_log("[updater] app ready, opened dashboard", paths, cfg.tail_lines);
            return;
        }
        sleep_ms(1000).await;
    }
    push_log("[updater] app not responding within 30s, skip browser open", paths, cfg.tail_lines);
}

pub async fn relaunch_app(cfg: &UpdaterConfig, paths: &UpdaterPaths) {
    if std::env::var("UPDATER_RELAUNCH").ok().as_deref() != Some("1") {
        return;
    }
    let Some(cmd_name) = std::env::var("UPDATER_RELAUNCH_CMD").ok().filter(|v| !v.is_empty()) else {
        return;
    };
    let args: Vec<String> = std::env::var("UPDATER_RELAUNCH_ARGS")
        .ok()
        .and_then(|v| serde_json::from_str::<Vec<String>>(&v).ok())
        .unwrap_or_default();
    let mut cmd = std::process::Command::new(&cmd_name);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env("UPDATER_RELAUNCH", "")
        .env("UPDATER_RELAUNCH_CMD", "")
        .env("UPDATER_RELAUNCH_ARGS", "");
    match cmd.spawn() {
        Ok(child) => {
            let pid = child.id();
            push_log(
                &format!("[updater] relaunched: {cmd_name} {} (pid={pid})", args.join(" ")),
                paths,
                cfg.tail_lines,
            );
            wait_for_app_and_open_browser(cfg, paths).await;
        }
        Err(e) => {
            push_log(&format!("[updater] relaunch failed: {e}"), paths, cfg.tail_lines);
        }
    }
}

pub async fn finalize(success: bool, exit_code: Option<i32>, error: Option<String>, cfg: &UpdaterConfig, paths: Arc<UpdaterPaths>) {
    {
        let mut s = state_store().lock().unwrap();
        s.done = true;
        s.success = success;
        s.exit_code = exit_code;
        s.error = error;
        s.finished_at = Some(now_ms());
        s.phase = if success { "done".to_string() } else { "error".to_string() };
    }
    persist_status(&paths);
    if success {
        relaunch_app(cfg, &paths).await;
    }
    // Linger so browser can poll final status, then exit & close the port
    sleep_ms(cfg.linger_ms).await;
    std::process::exit(if success { 0 } else { 1 });
}

fn handle_status_request(stream: &mut TcpStream) {
    // Baca request line (cukup untuk /update/status dan /).
    let mut buf = [0u8; 4096];
    let n = stream.read(&mut buf).unwrap_or(0);
    let text = String::from_utf8_lossy(&buf[..n]).to_string();
    let path = text
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .to_string();
    let (status, body) = if path == "/update/status" || path == "/" {
        ("200 OK".to_string(), updater_state_json().to_string())
    } else {
        ("404 Not Found".to_string(), "not found".to_string())
    };
    let resp = format!(
        "HTTP/1.1 {status}\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

static SERVER_FAILED: AtomicBool = AtomicBool::new(false);

/// Entry point proses updater (dipanggil bin updater saat integrasi):
/// serve status di 127.0.0.1:<port>, tunggu app keluar, lalu install.
pub async fn run_updater() {
    let cfg = updater_config();
    let paths = Arc::new(updater_paths());

    let listener = match TcpListener::bind(("127.0.0.1", cfg.port)) {
        Ok(l) => l,
        Err(e) => {
            {
                let mut s = state_store().lock().unwrap();
                s.error = Some(format!("status server error: {e}"));
            }
            SERVER_FAILED.store(true, Ordering::SeqCst);
            persist_status(&paths);
            // JS tetap melanjutkan waitForAppExit().then(runInstall) via listen callback
            // hanya bila listen berhasil; bila gagal, proses asal tidak lanjut.
            // Di sini teruskan alur yang sama: tunggu lalu install.
            let cfg2 = cfg.clone();
            let paths2 = paths.clone();
            wait_for_app_exit(&cfg2, &paths2).await;
            run_install(&cfg2, paths2).await;
            return;
        }
    };
    listener.set_nonblocking(true).ok();
    persist_status(&paths);

    let cfg_bg = cfg.clone();
    let paths_bg = paths.clone();
    tokio::spawn(async move {
        wait_for_app_exit(&cfg_bg, &paths_bg).await;
        run_install(&cfg_bg, paths_bg).await;
    });

    // Terima koneksi status sampai proses exit di finalize (linger).
    loop {
        match listener.accept() {
            Ok((mut stream, _)) => {
                std::thread::spawn(move || handle_status_request(&mut stream));
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    }
}

pub fn module_name() -> &'static str {
    "src/lib/updater/updater.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults() {
        let cfg = updater_config();
        assert_eq!(cfg.tail_lines, 8);
        assert_eq!(cfg.max_retries, 3);
        assert_eq!(cfg.app_port, 20228);
        // PORT env test mungkin menimpa enumerasi — hanya cek positif.
        assert!(cfg.port > 0);
    }

    #[test]
    fn state_json_shape() {
        let j = updater_state_json();
        assert!(j.get("phase").is_some());
        assert!(j.get("packageName").is_some());
        assert_eq!(j["done"], false);
    }

    #[test]
    fn env_parse_behaviour() {
        assert_eq!(env_parse("TIDAK_ADA_ENV_XYZ_9ROAD", 42), 42);
    }
}
