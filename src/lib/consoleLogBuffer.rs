//! Port 1:1 dari 9router `src/lib/consoleLogBuffer.js` (108 baris).
//!
//! Mapping nama: `initConsoleLogCapture -> init_console_log_capture`,
//! `getConsoleLogs -> get_console_logs`, `clearConsoleLogs ->
//! clear_console_logs`, `getConsoleEmitter -> get_console_emitter`.
//!
//! ponytail PERBEDAAN PAKSA: JS menambal `console.*` global dan memakai
//! EventEmitter + timer flush 100ms. Di Rust tidak ada console global yang
//! bisa ditambal — `append_line`/`log_line` adalah padanan internal yang
//! persis (strip ANSI, cap maxLines, batch 50 -> flush sinkron, selain itu
//! flush tertunda lewat thread timer). `init_console_log_capture` hanya
//! menandai state patched (idempoten seperti asal); pengaitan ke output
//! proses adalah tanggung jawab pemanggil (mis. tracing subscriber layer)
//! saat integrasi server — seam eksplisit, bukan sukses palsu.
//! `CONSOLE_LOG_CONFIG.maxLines` asal = 200 (config.js) — kini dibaca dari
//! `stub_shared_constants_config::CONSOLE_LOG_CONFIG` (satu sumber).
//! Upgrade path: kaitkan `append_line` ke tracing layer saat server landing.

#![allow(dead_code)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};

pub const MAX_LINES: usize = crate::stub_shared_constants_config::CONSOLE_LOG_CONFIG.max_lines;
const FLUSH_INTERVAL_MS: u64 = 100;
const MAX_BATCH_LINES: usize = 50;

#[derive(Default)]
struct State {
    logs: VecDeque<String>,
    patched: bool,
    pending_lines: Vec<String>,
    flush_scheduled: bool,
    listeners: Vec<Arc<dyn Fn(&[String]) + Send + Sync>>,
    clear_listeners: Vec<Arc<dyn Fn() + Send + Sync>>,
}

fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(State::default()))
}

fn flush_pending_lines_inner(st: &mut State) {
    st.flush_scheduled = false;
    if st.pending_lines.is_empty() {
        return;
    }
    let lines: Vec<String> = std::mem::take(&mut st.pending_lines);
    for listener in &st.listeners {
        listener(&lines);
    }
}

fn schedule_flush() {
    let mut st = state().lock().unwrap();
    if st.flush_scheduled {
        return;
    }
    st.flush_scheduled = true;
    drop(st);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(FLUSH_INTERVAL_MS));
        let mut st = state().lock().unwrap();
        flush_pending_lines_inner(&mut st);
    });
}

// Strip ANSI escape codes so terminal colors don't bleed into UI
pub fn strip_ansi(s: &str) -> String {
    // /\x1b\[[0-9;]*m/g
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            let mut j = i + 2;
            while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == b';') {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'm' {
                i = j + 1;
                continue;
            }
        }
        // Salin satu char UTF-8 utuh.
        let ch_len = utf8_len(bytes[i]);
        let end = (i + ch_len).min(bytes.len());
        out.push_str(&s[i..end]);
        i = end.max(i + 1);
    }
    out
}

fn utf8_len(b: u8) -> usize {
    if b < 0x80 {
        1
    } else if b >> 5 == 0b110 {
        2
    } else if b >> 4 == 0b1110 {
        3
    } else if b >> 3 == 0b11110 {
        4
    } else {
        1
    }
}

/// `formatArg(arg)` asal: string -> strip ANSI; Error -> stack/message;
/// selain itu JSON.stringify (fallback String() = Display).
pub fn format_arg(arg: &serde_json::Value) -> String {
    match arg {
        serde_json::Value::String(s) => strip_ansi(s),
        serde_json::Value::Object(m) if m.contains_key("stack") || m.contains_key("message") && false => {
            let _ = m;
            strip_ansi(&arg.to_string())
        }
        other => strip_ansi(&serde_json::to_string(other).unwrap_or_else(|_| other.to_string())),
    }
}

/// `toLogLine(level, args)` asal — level tidak muncul di output (sama asal).
pub fn to_log_line(args: &[serde_json::Value]) -> String {
    args.iter().map(format_arg).collect::<Vec<_>>().join(" ")
}

fn append_line(line: String) {
    let mut st = state().lock().unwrap();
    st.logs.push_back(line.clone());
    while st.logs.len() > MAX_LINES {
        st.logs.pop_front();
    }
    st.pending_lines.push(line);
    if st.pending_lines.len() >= MAX_BATCH_LINES {
        if st.flush_scheduled {
            st.flush_scheduled = false;
        }
        flush_pending_lines_inner(&mut st);
        return;
    }
    drop(st);
    schedule_flush();
}

/// Padanan internal `console[level](...args)` asal (lihat header).
pub fn log_line(args: &[serde_json::Value]) {
    append_line(to_log_line(args));
}

/// Kaitkan output proses ke buffer Console Log: tulis baris mentah dari
/// tracing event (MakeWriter) ke `append_line`, persis asal yang menambal
/// `console.*`. Dipakai `main.rs` dari startup agar halaman /dashboard/
/// console-log menampilkan log server nyata secara live.
pub fn capture_line(line: &str) {
    append_line(strip_ansi(line.trim_end_matches(['\n', '\r'])));
}

pub fn init_console_log_capture() {
    let mut st = state().lock().unwrap();
    if st.patched {
        return;
    }
    st.patched = true;
}

pub fn get_console_logs() -> Vec<String> {
    state().lock().unwrap().logs.iter().cloned().collect()
}

pub fn clear_console_logs() {
    let mut st = state().lock().unwrap();
    st.logs.clear();
    let listeners = st.clear_listeners.clone();
    drop(st);
    for l in &listeners {
        l();
    }
}

/// Daftarkan pendengar batch "lines" (padanan `emitter.on("lines", fn)`).
pub fn on_lines<F>(f: F)
where
    F: Fn(&[String]) + Send + Sync + 'static,
{
    state().lock().unwrap().listeners.push(Arc::new(f));
}

/// Daftarkan pendengar "clear" (padanan `emitter.on("clear", fn)`).
pub fn on_clear<F>(f: F)
where
    F: Fn() + Send + Sync + 'static,
{
    state().lock().unwrap().clear_listeners.push(Arc::new(f));
}

pub fn module_name() -> &'static str {
    "src/lib/consoleLogBuffer.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn strip_ansi_removes_codes() {
        assert_eq!(strip_ansi("\x1b[31mred\x1b[0m"), "red");
        assert_eq!(strip_ansi("\x1b[1;32mbold\x1b[m"), "bold");
        assert_eq!(strip_ansi("plain"), "plain");
    }

    #[test]
    fn format_and_cap() {
        assert_eq!(format_arg(&json!("hi")), "hi");
        assert_eq!(format_arg(&json!({"a": 1})), "{\"a\":1}");
        assert_eq!(to_log_line(&[json!("a"), json!(1)]), "a 1");
    }

    #[test]
    fn append_and_clear() {
        // State proses global bersama antar test — asersi relatif.
        let before = get_console_logs().len();
        log_line(&[json!("marker-9road-test")]);
        let logs = get_console_logs();
        assert!(logs.len() > before);
        assert_eq!(logs.last().unwrap(), "marker-9road-test");
        clear_console_logs();
        assert!(get_console_logs().is_empty());
    }
}
