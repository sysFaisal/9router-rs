//! Port dari 9router `cli/src/cli/utils/launcherProcess.js` (master terbaru,
//! reliability untuk launcher) v0.5.123+.
//!
//! Launcher mencatat PID sendiri + PID server di `<dataDir>/launcher.pid`.
//! Launch berikutnya menghentikan tepat proses-proses itu (dengan guard
//! nama-exe melawan PID reuse) alih-alih scan semua proses; fallback scan
//! hanya bila port masih dipakai (di luar modul ini).
//!
//! Penyimpangan sadar dari JS:
//! - Versi sinkron `std` (JS async poll) dengan `std::thread::sleep` + deadline.
//! - `is_pid_alive` memakai `kill(pid, 0)` via perintah `kill` (Unix) /
//!   `tasklist` (Windows), juga sebagai fallback bila `kill` absen.
//! - `poll_until` generik dipertahankan sebagai helper privat.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

pub fn module_name() -> &'static str {
    "cli/src/cli/utils/launcherProcess.js"
}

pub const PID_FILE_NAME: &str = "launcher.pid";
pub const PORT_PROBE_TIMEOUT_MS: u64 = 500;
pub const DEFAULT_WAIT_TIMEOUT_MS: u64 = 3000;
pub const DEFAULT_POLL_INTERVAL_MS: u64 = 50;
pub const EXE_LOOKUP_TIMEOUT_MS: u64 = 2000;

/// Catatan record JS: `{ cliPid, serverPid, port, exe }`.
/// Jackson JSON di disk memakai key camelCase sama seperti upstream,
/// agar file `launcher.pid` bisa dibaca/ditulis lintas versi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PidRecord {
    pub cli_pid: u32,
    pub server_pid: Option<u32>,
    pub port: Option<u16>,
    pub exe: String,
}

pub fn get_pid_file_path(data_dir: &Path) -> PathBuf {
    data_dir.join(PID_FILE_NAME)
}

fn to_pid(value: Option<i64>) -> Option<u32> {
    match value {
        Some(v) if v > 0 && v <= u32::MAX as i64 => Some(v as u32),
        _ => None,
    }
}

/// Port `writePidRecord(file, record)`: mkdir parent, tulis tmp per-PID,
/// lalu rename atomik. Mengembalikan error I/O apa adanya.
pub fn write_pid_record(file: &Path, record: &PidRecord) -> std::io::Result<()> {
    if let Some(parent) = file.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let value = serde_json::json!({
        "cliPid": record.cli_pid,
        "serverPid": record.server_pid,
        "port": record.port,
        "exe": record.exe,
    });
    let json = value.to_string();
    let mut tmp_os = file.as_os_str().to_owned();
    tmp_os.push(format!(".{}.tmp", std::process::id()));
    let tmp = PathBuf::from(tmp_os);
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(json.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, file)
}

/// Port `readPidRecord(file)`. File rusak/tidak valid -> `None`.
pub fn read_pid_record(file: &Path) -> Option<PidRecord> {
    let mut content = String::new();
    std::fs::File::open(file).ok()?.read_to_string(&mut content).ok()?;
    let parsed: serde_json::Value = serde_json::from_str(&content).ok()?;
    let obj = parsed.as_object()?;
    let cli_pid = to_pid(obj.get("cliPid").and_then(|v| v.as_i64()))?;
    let exe = obj.get("exe").and_then(|v| v.as_str())?;
    if exe.is_empty() {
        return None;
    }
    Some(PidRecord {
        cli_pid,
        server_pid: to_pid(obj.get("serverPid").and_then(|v| v.as_i64())),
        port: obj
            .get("port")
            .and_then(|v| v.as_i64())
            .filter(|p| *p >= 0 && *p <= 65535)
            .map(|p| p as u16),
        exe: exe.to_string(),
    })
}

/// Port `removePidRecordIfOwner(file, ownerPid)`: hapus hanya bila pemilik sama.
pub fn remove_pid_record_if_owner(file: &Path, owner_pid: u32) {
    if let Some(record) = read_pid_record(file) {
        if record.cli_pid == owner_pid {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// Port `isPidAlive(pid)`: `kill(pid, 0)`. `EPERM` = hidup tapi tak milik kita.
pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    if cfg!(windows) {
        // tasklist /FI "PID eq N" /NH: baris ada bila proses hidup.
        let out = run_command_capture(
            "tasklist",
            &["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"],
            Duration::from_millis(EXE_LOOKUP_TIMEOUT_MS),
        );
        return match out {
            Some(text) => {
                let lower = text.to_lowercase();
                lower.contains(&pid.to_string()) && !lower.contains("no tasks")
            }
            None => false,
        };
    }
    // Linux: /proc/<pid> ada dan state bukan zombie (Z) — presisi setara kill(pid,0).
    #[cfg(target_os = "linux")]
    {
        let proc_dir = format!("/proc/{pid}");
        if Path::new(&proc_dir).exists() {
            if let Ok(stat) = std::fs::read_to_string(format!("{proc_dir}/stat")) {
                // Format: "<pid> (<comm>) <state> ..." — comm bisa berisi
                // spasi/kurung, jadi state adalah token pertama setelah ") ".
                if let Some(close) = stat.rfind(") ") {
                    let state = stat[close + 2..].split_whitespace().next().unwrap_or("");
                    return state != "Z" && state != "X";
                }
            }
            return true;
        }
        return false;
    }
    // Unix lain: `kill -0 <pid>`; exit sukses = hidup, pesan EPERM tetap hidup.
    #[allow(unreachable_code)]
    match Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .output()
    {
        Ok(out) => {
            if out.status.success() {
                true
            } else {
                let err_text = String::from_utf8_lossy(&out.stderr).to_lowercase();
                err_text.contains("not permitted") || err_text.contains("eperm")
            }
        }
        Err(_) => false,
    }
}

fn normalize_exe_name(name: &str) -> String {
    let trimmed = name.trim().to_lowercase();
    trimmed.strip_suffix(".exe").unwrap_or(&trimmed).to_string()
}

fn lookup_exe_name(pid: u32) -> Option<String> {
    if cfg!(windows) {
        let out = run_command_capture(
            "tasklist",
            &["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"],
            Duration::from_millis(EXE_LOOKUP_TIMEOUT_MS),
        )?;
        // Baris CSV: `"9router-rs.exe","1234",...`
        for line in out.lines() {
            let mut parts = line.split(',');
            if let Some(first) = parts.next() {
                let name = first.trim().trim_matches('"');
                if let Some(pid_part) = parts.next() {
                    if pid_part.trim().trim_matches('"').parse::<u32>().ok() == Some(pid) {
                        return Some(name.to_string());
                    }
                }
            }
        }
        return None;
    }
    // /proc/<pid>/exe lebih akurat daripada `comm` (process.title menimpanya).
    if let Ok(target) = std::fs::read_link(format!("/proc/{pid}/exe")) {
        let s = target.to_string_lossy().into_owned();
        // Target bisa berupa "/path/to/exe (deleted)".
        let s = s.strip_suffix(" (deleted)").unwrap_or(&s).to_string();
        if !s.is_empty() {
            return Some(s);
        }
    }
    run_command_capture("ps", &["-p", &pid.to_string(), "-o", "comm="], Duration::from_millis(EXE_LOOKUP_TIMEOUT_MS))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Port `processMatchesExe(pid, exe)`: guard PID-reuse.
pub fn process_matches_exe(pid: u32, exe: &str) -> bool {
    let expected = normalize_exe_name(exe);
    if expected.is_empty() || pid == 0 {
        return false;
    }
    match lookup_exe_name(pid) {
        Some(actual) => {
            let base = Path::new(&actual)
                .file_name()
                .map(|v| v.to_string_lossy().into_owned())
                .unwrap_or(actual);
            normalize_exe_name(&base) == expected
        }
        None => false,
    }
}

fn default_kill_pid(pid: u32) -> std::io::Result<()> {
    if cfg!(windows) {
        let status = Command::new("taskkill")
            .args(["/F", "/T", "/PID", &pid.to_string()])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(std::io::Error::new(std::io::ErrorKind::Other, "taskkill failed"))
        }
    } else {
        let status = Command::new("kill")
            .args(["-9", &pid.to_string()])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(std::io::Error::new(std::io::ErrorKind::Other, "kill failed"))
        }
    }
}

/// Port `stopRecordedInstance(record)`:
/// kandidat `[serverPid, cliPid]` (server dulu agar port lepas),
/// lewati diri sendiri, pid mati, dan yang namanya tidak cocok (PID reuse).
/// Mengembalikan PID yang berhasil di-kill.
pub fn stop_recorded_instance(record: &PidRecord) -> Vec<u32> {
    stop_recorded_instance_with(record, std::process::id(), is_pid_alive, process_matches_exe, default_kill_pid)
}

/// Versi dengan dependensi ter-injeksi (untuk test, sama seperti opsi JS).
pub fn stop_recorded_instance_with<FAlive, FMatch, FKill>(
    record: &PidRecord,
    self_pid: u32,
    is_alive: FAlive,
    matches_exe: FMatch,
    kill_pid: FKill,
) -> Vec<u32>
where
    FAlive: Fn(u32) -> bool,
    FMatch: Fn(u32, &str) -> bool,
    FKill: Fn(u32) -> std::io::Result<()>,
{
    let mut candidates: Vec<u32> = Vec::new();
    if let Some(pid) = record.server_pid {
        if pid != 0 && pid != self_pid {
            candidates.push(pid);
        }
    }
    if record.cli_pid != 0 && record.cli_pid != self_pid {
        candidates.push(record.cli_pid);
    }

    let mut killed = Vec::new();
    for pid in candidates {
        if !is_alive(pid) || !matches_exe(pid, &record.exe) {
            continue;
        }
        if kill_pid(pid).is_ok() {
            killed.push(pid);
        }
    }
    killed
}

fn run_command_capture(program: &str, args: &[&str], _timeout: Duration) -> Option<String> {
    // ponytail: timeout ditegakkan secara best-effort (Command::output tanpa
    // timeout portabel di std); program eksternal di sini cepat dan lokal.
    let out = Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    // Untuk `kill -0`: sukses tanpa output. Kegagalan exit-status tetap
    // menghasilkan output gabungan agar pemanggil bisa membedakan dari
    // "program tidak ditemukan" (None).
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    Some(text)
}

/// Port `isPortInUse(port, host = "127.0.0.1", timeoutMs = 500)`.
pub fn is_port_in_use(port: u16) -> bool {
    is_port_in_use_with_host(port, "127.0.0.1", Duration::from_millis(PORT_PROBE_TIMEOUT_MS))
}

pub fn is_port_in_use_with_host(port: u16, host: &str, timeout: Duration) -> bool {
    use std::net::ToSocketAddrs;
    let addr = match (host, port).to_socket_addrs() {
        Ok(mut it) => match it.next() {
            Some(a) => a,
            None => return false,
        },
        Err(_) => return false,
    };
    TcpStream::connect_timeout(&addr, timeout).is_ok()
}

fn poll_until<F: FnMut() -> bool>(mut check: F, timeout_ms: u64, interval_ms: u64) -> bool {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        if check() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(interval_ms));
    }
}

/// Port `waitForPortFree(port, opts)`: sinkron, default 3000ms/50ms.
pub fn wait_for_port_free(port: u16) -> bool {
    wait_for_port_free_with(port, DEFAULT_WAIT_TIMEOUT_MS, DEFAULT_POLL_INTERVAL_MS)
}

pub fn wait_for_port_free_with(port: u16, timeout_ms: u64, interval_ms: u64) -> bool {
    poll_until(|| !is_port_in_use(port), timeout_ms, interval_ms)
}

/// Port `waitForPidsExit(pids, opts)`: sinkron, default 3000ms/50ms.
pub fn wait_for_pids_exit(pids: &[u32]) -> bool {
    wait_for_pids_exit_with(pids, DEFAULT_WAIT_TIMEOUT_MS, DEFAULT_POLL_INTERVAL_MS)
}

pub fn wait_for_pids_exit_with(pids: &[u32], timeout_ms: u64, interval_ms: u64) -> bool {
    poll_until(|| pids.iter().all(|pid| !is_pid_alive(*pid)), timeout_ms, interval_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("9router-rs-launcher-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir.join(name)
    }

    fn record(cli_pid: u32, server_pid: Option<u32>) -> PidRecord {
        PidRecord { cli_pid, server_pid, port: Some(20228), exe: "9router-rs".to_string() }
    }

    #[test]
    fn write_read_roundtrip() {
        let file = tmp_file("launcher.pid");
        let rec = record(111, Some(222));
        write_pid_record(&file, &rec).unwrap();
        let back = read_pid_record(&file).unwrap();
        assert_eq!(back, rec);
        // JSON di disk memakai key camelCase upstream.
        let raw = std::fs::read_to_string(&file).unwrap();
        assert!(raw.contains("\"cliPid\":111"));
        assert!(raw.contains("\"serverPid\":222"));
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn read_rejects_garbage_and_missing_exe() {
        let file = tmp_file("launcher-bad.pid");
        std::fs::write(&file, "bukan json").unwrap();
        assert_eq!(read_pid_record(&file), None);
        std::fs::write(&file, r#"{"cliPid":5}"#).unwrap();
        assert_eq!(read_pid_record(&file), None);
        std::fs::write(&file, r#"{"cliPid":0,"exe":"9router-rs"}"#).unwrap();
        assert_eq!(read_pid_record(&file), None);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn remove_only_if_owner() {
        let file = tmp_file("launcher-owner.pid");
        write_pid_record(&file, &record(42, None)).unwrap();
        remove_pid_record_if_owner(&file, 43);
        assert!(file.exists());
        remove_pid_record_if_owner(&file, 42);
        assert!(!file.exists());
    }

    #[test]
    fn stop_recorded_skips_self_dead_and_mismatch() {
        let rec = PidRecord { cli_pid: 100, server_pid: Some(200), port: Some(20228), exe: "9router-rs".to_string() };
        let killed = stop_recorded_instance_with(
            &rec,
            100, // selfPid == cli_pid -> cli dilewati
            |pid| pid == 200,
            |pid, exe| pid == 200 && exe == "9router-rs",
            |pid| {
                assert_eq!(pid, 200);
                Ok(())
            },
        );
        assert_eq!(killed, vec![200]);

        let rec2 = PidRecord { cli_pid: 300, server_pid: Some(400), port: None, exe: "9router-rs".to_string() };
        let killed2 = stop_recorded_instance_with(
            &rec2,
            999,
            |_| true,
            |pid, _| pid == 300, // server mismatch -> hanya cli yang di-kill
            |_| Ok(()),
        );
        assert_eq!(killed2, vec![300]);
    }

    #[test]
    fn pid_file_path_joins_name() {
        assert_eq!(get_pid_file_path(Path::new("/tmp/data")), PathBuf::from("/tmp/data/launcher.pid"));
    }

    #[test]
    fn normalize_strips_exe_suffix() {
        assert_eq!(normalize_exe_name("9ROAD.EXE"), "9router-rs");
        assert_eq!(normalize_exe_name("  node "), "node");
    }
}
