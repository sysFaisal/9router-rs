//! Port dari 9router `cli/cli.js` v0.5.123.
//!
//! Binary launcher `9router-rs`: subcommand `connect`, `show`, dan `xai video`
//! dijalankan tanpa server lokal. Tanpa subcommand, launcher mencari binary
//! server Rust `9router-rs`, meneruskan `--port`/`--host` serta `DATA_DIR`, lalu
//! menunggu HTTP siap dan membuka dashboard kecuali `--no-browser`.
//!
//! Kontrak 9router-rs: port default 20228, data dir default `~/.9router-rs`.

use std::ffi::OsString;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

#[path = "src/cli/api/client.rs"]
pub mod api_client;
#[path = "src/cli/utils/clipboard.rs"]
pub mod clipboard;
#[path = "src/cli/utils/comboModelId.rs"]
pub mod combo_model_id;
#[path = "src/cli/utils/display.rs"]
pub mod display;
#[path = "src/cli/utils/endpoint.rs"]
pub mod endpoint;
#[path = "src/cli/utils/format.rs"]
pub mod format;
#[path = "src/cli/utils/input.rs"]
pub mod input;
#[path = "src/cli/utils/launcherProcess.rs"]
pub mod launcher_process;
#[path = "src/cli/utils/menuHelper.rs"]
pub mod menu_helper;
#[path = "src/cli/utils/modelSelector.rs"]
pub mod model_selector;
#[path = "src/cli/commands/connect.rs"]
pub mod connect;
#[path = "src/cli/commands/connectTools.rs"]
pub mod connect_tools;
#[path = "src/cli/commands/show.rs"]
pub mod show;
#[path = "src/cli/commands/xaiVideo.rs"]
pub mod xai_video;
#[path = "src/cli/menus/apiKeys.rs"]
pub mod menu_api_keys;
#[path = "src/cli/menus/cliTools.rs"]
pub mod menu_cli_tools;
#[path = "src/cli/menus/combos.rs"]
pub mod menu_combos;
#[path = "src/cli/menus/providers.rs"]
pub mod menu_providers;
#[path = "src/cli/menus/settings.rs"]
pub mod menu_settings;
#[path = "src/cli/terminalUI.rs"]
pub mod terminal_ui;
#[path = "src/cli/tray/autostart.rs"]
pub mod autostart;
#[path = "src/cli/tray/tray.rs"]
pub mod tray;
#[path = "src/cli/tray/trayWin.rs"]
pub mod tray_win;
#[path = "hooks/sqliteRuntime.rs"]
pub mod sqlite_runtime;
#[path = "hooks/trayRuntime.rs"]
pub mod tray_runtime;
#[path = "hooks/postinstall.rs"]
pub mod postinstall;
#[path = "scripts/build-cli.rs"]
pub mod build_cli;
#[path = "scripts/buildMitm.rs"]
pub mod build_mitm;
#[path = "scripts/buildTrayArm64.rs"]
pub mod build_tray_arm64;

pub const APP_NAME: &str = "9router-rs";
pub const VERSION: &str = "0.5.123";
pub const DEFAULT_PORT: u16 = 20228;
pub const DEFAULT_HOST: &str = "0.0.0.0";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchArgs {
    pub port: u16,
    pub host: String,
    pub no_browser: bool,
    pub show_log: bool,
    pub skip_update: bool,
    pub tray_mode: bool,
    pub help: bool,
    pub version: bool,
}

impl Default for LaunchArgs {
    fn default() -> Self {
        Self {
            port: DEFAULT_PORT,
            host: DEFAULT_HOST.to_string(),
            no_browser: false,
            show_log: false,
            skip_update: false,
            tray_mode: false,
            help: false,
            version: false,
        }
    }
}

pub fn parse_launch_args(args: &[String]) -> LaunchArgs {
    let mut out = LaunchArgs::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--port" | "-p" => {
                out.port = args
                    .get(i + 1)
                    .and_then(|v| v.parse::<u16>().ok())
                    .filter(|v| *v != 0)
                    .unwrap_or(DEFAULT_PORT);
                i += 1;
            }
            "--host" | "-H" => {
                out.host = args.get(i + 1).cloned().unwrap_or_else(|| DEFAULT_HOST.to_string());
                i += 1;
            }
            "--no-browser" | "-n" => out.no_browser = true,
            "--log" | "-l" => out.show_log = true,
            "--skip-update" => out.skip_update = true,
            "--tray" | "-t" => out.tray_mode = true,
            "--help" | "-h" => out.help = true,
            "--version" | "-v" => out.version = true,
            _ => {}
        }
        i += 1;
    }
    out
}

pub fn help_text() -> String {
    format!(
        "Usage: {APP_NAME} [options]\n\nOptions:\n  -p, --port <port>   Port to run the server (default: {DEFAULT_PORT})\n  -H, --host <host>   Host to bind (default: {DEFAULT_HOST})\n  -n, --no-browser    Don't open browser automatically\n  -l, --log           Show server logs (default: hidden)\n  -t, --tray          Run in system tray mode (background)\n  --skip-update       Skip auto-update check\n  -h, --help          Show this help message\n  -v, --version       Show version\n\nCommands:\n  connect <server-url> Configure local CLI tools for a remote 9router-rs server\n                      (npx 9router-rs connect http://host:{DEFAULT_PORT})\n  show [tool...]       Show each CLI tool's current 9router-rs config and models\n  xai video --prompt \"...\" --output video.mp4\n                      Generate a Grok Imagine video via the running gateway\n"
    )
}

/// `dataDir.js` asal memakai `~/.9router`; kontrak 9router-rs memakai `~/.9router-rs`.
/// `DATA_DIR` selalu menang bila di-set.
pub fn app_data_dir() -> PathBuf {
    if let Ok(v) = std::env::var("DATA_DIR") {
        if !v.trim().is_empty() {
            return expand_home(Path::new(&v));
        }
    }
    default_data_dir()
}

pub fn default_data_dir() -> PathBuf {
    if cfg!(windows) {
        if let Ok(appdata) = std::env::var("APPDATA") {
            if !appdata.is_empty() {
                return PathBuf::from(appdata).join(APP_NAME);
            }
        }
        return home_dir().join("AppData").join("Roaming").join(APP_NAME);
    }
    home_dir().join(".9router-rs")
}

pub fn home_dir() -> PathBuf {
    std::env::var("HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn expand_home(path: &Path) -> PathBuf {
    if let Ok(rest) = path.strip_prefix("~") {
        return home_dir().join(rest);
    }
    path.to_path_buf()
}

fn is_executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = path.metadata() {
            return meta.permissions().mode() & 0o111 != 0;
        }
        false
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn server_candidates() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut push = |p: PathBuf| {
        if !out.contains(&p) {
            out.push(p);
        }
    };

    if let Ok(v) = std::env::var("NINEROUTER_CLI_APP_DIR") {
        if !v.trim().is_empty() {
            let dir = expand_home(Path::new(&v));
            push(dir.join("9router-rs"));
            push(dir.join("server"));
            push(dir.join("server.js"));
            push(dir.join("custom-server.js"));
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            push(dir.join("app").join("9router-rs"));
            push(dir.join("9router-rs"));
            push(dir.join("app").join("server.js"));
            push(dir.join("app").join("custom-server.js"));
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        push(cwd.join("cli").join("app").join("9router-rs"));
        push(cwd.join("app").join("9router-rs"));
        push(cwd.join("target").join("release").join("9router-rs"));
        push(cwd.join("target").join("debug").join("9router-rs"));
        push(cwd.join("cli").join("app").join("server.js"));
        push(cwd.join("app").join("server.js"));
    }
    out
}

/// Resolve server target. Binary Rust dicari lebih dulu karena build 9router-rs
/// saat ini adalah binary, bukan standalone Next.js upstream.
/// Kandidat yang sama dengan binary CLI sendiri DIKECUALIKAN — kalau lolos,
/// launcher mem-spawn dirinya sendiri (fork bomb: satu CLI memanci anak tanpa
/// henti; terjadi saat kandidat `exe_dir/9router-rs` = binary CLI itu sendiri).
pub fn find_server() -> Option<PathBuf> {
    let own_exe = std::env::current_exe().ok().map(|p| p.canonicalize().unwrap_or(p));
    for cand in server_candidates() {
        let canonical = cand.canonicalize().unwrap_or_else(|_| cand.clone());
        if Some(&canonical) == own_exe.as_ref() {
            continue;
        }
        if cand.extension().map(|e| e == "js").unwrap_or(false) {
            if cand.is_file() {
                return Some(cand);
            }
        } else if is_executable_file(&cand) {
            return Some(cand);
        }
    }
    None
}

fn is_port_in_use(port: u16) -> bool {
    TcpStream::connect(("127.0.0.1", port)).is_ok()
}

fn wait_server_ready(port: u16, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

fn lan_ip() -> Option<String> {
    let out = Command::new("hostname")
        .arg("-I")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .find(|v| v.contains('.'))
        .map(str::to_string)
}

fn open_browser(url: &str) {
    #[allow(unused_assignments)]
    let mut cmd: Option<Command> = None;
    if cfg!(target_os = "macos") {
        cmd = Some(Command::new("open"));
    } else if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/C", "start", "", url]);
        cmd = Some(c);
    } else {
        cmd = Some(Command::new("xdg-open"));
    }
    if let Some(mut c) = cmd {
        match c.arg(url).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            Ok(_) => {}
            Err(_) => println!("Open browser manually: {url}"),
        }
    }
}

fn spawn_server(server: &Path, args: &LaunchArgs) -> std::io::Result<Child> {
    let mut cmd;
    if server.extension().map(|e| e == "js").unwrap_or(false) {
        cmd = Command::new("node");
        cmd.arg("--max-old-space-size=6144").arg(server);
        if let Some(dir) = server.parent() {
            cmd.current_dir(dir);
        }
    } else {
        cmd = Command::new(server);
        // Frontend statis tidak lagi di-embed: tunjuk vue-dist di samping
        // binary bila ada (paket CLI menyalinnya), agar CWD pemanggil tidak
        // menentukan. Server tetap punya fallback `vue-dist` di CWD.
        if let Some(dir) = server.parent() {
            let assets = dir.join("vue-dist");
            if assets.join("index.html").is_file() {
                cmd.env("FRONTEND_DIR", assets);
            }
        }
    }
    cmd.env("PORT", args.port.to_string());
    cmd.env("HOSTNAME", &args.host);
    cmd.env("DATA_DIR", app_data_dir());
    if args.tray_mode {
        cmd.env("TRAY_MODE", "1");
    }
    if args.show_log {
        cmd.stdin(Stdio::inherit()).stdout(Stdio::inherit()).stderr(Stdio::inherit());
    } else {
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    }
    cmd.spawn()
}

fn stop_previous_recorded() {
    let file = launcher_process::get_pid_file_path(&app_data_dir());
    if let Some(record) = launcher_process::read_pid_record(&file) {
        let _ = launcher_process::stop_recorded_instance(&record);
    }
    let _ = std::fs::remove_file(&file);
}

fn run_launcher(args: LaunchArgs) -> i32 {
    if args.help {
        print!("{}", help_text());
        return 0;
    }
    if args.version {
        println!("{VERSION}");
        return 0;
    }

    let Some(server) = find_server() else {
        eprintln!("Error: 9router-rs server binary not found.");
        eprintln!("Build the server first, or place it at cli/app/9router-rs next to this CLI.");
        eprintln!("Candidates checked: {}", server_candidates().iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", "));
        return 1;
    };

    stop_previous_recorded();
    if is_port_in_use(args.port) {
        eprintln!("Port {} is already in use by another process. Stop it first or use --port.", args.port);
        return 1;
    }

    let display_host = if args.host == DEFAULT_HOST { "localhost" } else { args.host.as_str() };
    if args.host == DEFAULT_HOST {
        if let Some(ip) = lan_ip() {
            println!("\u{1b}[33mNetwork-exposed: reachable at http://{ip}:{} (bound 0.0.0.0). Use --host 127.0.0.1 for local-only.\u{1b}[0m", args.port);
        }
    }
    println!("Starting {APP_NAME} v{VERSION}...");
    println!("Server: http://{display_host}:{}", args.port);

    let mut child = match spawn_server(&server, &args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Failed to start server: {e}");
            return 1;
        }
    };

    let pid_file = launcher_process::get_pid_file_path(&app_data_dir());
    let _ = launcher_process::write_pid_record(
        &pid_file,
        &launcher_process::PidRecord {
            cli_pid: std::process::id(),
            server_pid: Some(child.id()),
            port: Some(args.port),
            exe: server.file_name().map(|v| v.to_string_lossy().into_owned()).unwrap_or_else(|| APP_NAME.to_string()),
        },
    );

    if !wait_server_ready(args.port, Duration::from_secs(15)) {
        eprintln!("Server did not become ready on port {} within 15s.", args.port);
        let _ = child.kill();
        let _ = std::fs::remove_file(&pid_file);
        return 1;
    }

    let url = format!("http://{display_host}:{}/dashboard", args.port);
    println!("Dashboard: {url}");
    if !args.no_browser && !args.tray_mode {
        open_browser(&url);
    }

    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let _ = std::fs::remove_file(&pid_file);
                return status.code().unwrap_or(1);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(250)),
            Err(e) => {
                eprintln!("Failed waiting for server: {e}");
                return 1;
            }
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let raw: Vec<OsString> = std::env::args_os().skip(1).collect();
    let args: Vec<String> = raw.iter().map(|v| v.to_string_lossy().into_owned()).collect();

    if args.first().map(|v| v.as_str()) == Some("xai") && args.get(1).map(|v| v.as_str()) == Some("video") {
        return ExitCode::from(xai_video::run(&args[2..]).await as u8);
    }
    if args.first().map(|v| v.as_str()) == Some("connect") {
        return ExitCode::from(connect::run(&args[1..]).await as u8);
    }
    if args.first().map(|v| v.as_str()) == Some("show") {
        return ExitCode::from(show::run(&args[1..]).await as u8);
    }

    ExitCode::from(run_launcher(parse_launch_args(&args)) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_port_is_20228() {
        assert_eq!(parse_launch_args(&[]).port, 20228);
        assert_eq!(parse_launch_args(&["--port".into(), "18080".into()]).port, 18080);
        assert_eq!(parse_launch_args(&["--port".into(), "bad".into()]).port, 20228);
    }

    #[test]
    fn help_mentions_contract() {
        let text = help_text();
        assert!(text.contains("20228"));
        assert!(text.contains("connect"));
        assert!(text.contains("show"));
        assert!(text.contains("xai video"));
    }
}
