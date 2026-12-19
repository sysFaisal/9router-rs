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
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

pub const MAX_LINES: usize = crate::stub_shared_constants_config::CONSOLE_LOG_CONFIG.max_lines;
const FLUSH_INTERVAL_MS: u64 = 100;
const MAX_BATCH_LINES: usize = 50;

type LinesListener = (u64, Arc<dyn Fn(&[String]) -> bool + Send + Sync>);
type ClearListener = (u64, Arc<dyn Fn() -> bool + Send + Sync>);

static NEXT_LISTENER_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
struct State {
    logs: VecDeque<String>,
    patched: bool,
    pending_lines: Vec<String>,
    flush_scheduled: bool,
    listeners: Vec<LinesListener>,
    clear_listeners: Vec<ClearListener>,
}

fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(State::default()))
}

fn flush_signal() -> &'static (Mutex<bool>, Condvar) {
    static FLUSH_SIG: OnceLock<(Mutex<bool>, Condvar)> = OnceLock::new();
    FLUSH_SIG.get_or_init(|| (Mutex::new(false), Condvar::new()))
}

fn ensure_flusher_thread() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let _ = std::thread::Builder::new()
            .name("console-log-flush".to_string())
            .stack_size(2 * 1024 * 1024)
            .spawn(|| {
                let (lock, cvar) = flush_signal();
                loop {
                    {
                        let mut pending = lock.lock().unwrap_or_else(|e| e.into_inner());
                        while !*pending {
                            pending = cvar.wait(pending).unwrap_or_else(|e| e.into_inner());
                        }
                        *pending = false;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(FLUSH_INTERVAL_MS));
                    flush_pending_lines();
                }
            });
    });
}

fn flush_pending_lines() {
    let (lines, listeners) = {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        st.flush_scheduled = false;
        if st.pending_lines.is_empty() {
            return;
        }
        (std::mem::take(&mut st.pending_lines), st.listeners.clone())
    };
    invoke_lines_listeners(&listeners, &lines);
}

fn invoke_lines_listeners(listeners: &[LinesListener], lines: &[String]) {
    if listeners.is_empty() {
        return;
    }
    let mut dead_ids = Vec::new();
    for (id, listener) in listeners {
        if !listener(lines) {
            dead_ids.push(*id);
        }
    }
    if !dead_ids.is_empty() {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        st.listeners.retain(|(id, _)| !dead_ids.contains(id));
    }
}

fn schedule_flush() {
    {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        if st.flush_scheduled {
            return;
        }
        st.flush_scheduled = true;
    }
    ensure_flusher_thread();
    let (lock, cvar) = flush_signal();
    let mut pending = lock.lock().unwrap_or_else(|e| e.into_inner());
    *pending = true;
    cvar.notify_one();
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
    let batch_flush = {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        st.logs.push_back(line.clone());
        while st.logs.len() > MAX_LINES {
            st.logs.pop_front();
        }
        st.pending_lines.push(line);
        if st.pending_lines.len() >= MAX_BATCH_LINES {
            st.flush_scheduled = false;
            Some((std::mem::take(&mut st.pending_lines), st.listeners.clone()))
        } else {
            None
        }
    };
    if let Some((lines, listeners)) = batch_flush {
        invoke_lines_listeners(&listeners, &lines);
        return;
    }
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
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if st.patched {
        return;
    }
    st.patched = true;
}

pub fn get_console_logs() -> Vec<String> {
    state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .logs
        .iter()
        .cloned()
        .collect()
}

pub fn clear_console_logs() {
    let listeners = {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        st.logs.clear();
        st.clear_listeners.clone()
    };
    let mut dead_ids = Vec::new();
    for (id, l) in &listeners {
        if !l() {
            dead_ids.push(*id);
        }
    }
    if !dead_ids.is_empty() {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        st.clear_listeners.retain(|(id, _)| !dead_ids.contains(id));
    }
}

/// Daftarkan pendengar batch "lines" (padanan `emitter.on("lines", fn)`).
pub fn on_lines<F>(f: F)
where
    F: Fn(&[String]) + Send + Sync + 'static,
{
    on_lines_while(move |lines| {
        f(lines);
        true
    });
}

/// Daftarkan pendengar batch "lines" yang otomatis di-unregister saat return `false`.
pub fn on_lines_while<F>(f: F)
where
    F: Fn(&[String]) -> bool + Send + Sync + 'static,
{
    let id = NEXT_LISTENER_ID.fetch_add(1, Ordering::Relaxed);
    state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .listeners
        .push((id, Arc::new(f)));
}

/// Daftarkan pendengar "clear" (padanan `emitter.on("clear", fn)`).
pub fn on_clear<F>(f: F)
where
    F: Fn() + Send + Sync + 'static,
{
    on_clear_while(move || {
        f();
        true
    });
}

/// Daftarkan pendengar "clear" yang otomatis di-unregister saat return `false`.
pub fn on_clear_while<F>(f: F)
where
    F: Fn() -> bool + Send + Sync + 'static,
{
    let id = NEXT_LISTENER_ID.fetch_add(1, Ordering::Relaxed);
    state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear_listeners
        .push((id, Arc::new(f)));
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
        log_line(&[json!("marker-9router-rs-test")]);
        let logs = get_console_logs();
        assert!(logs.len() > before);
        assert_eq!(logs.last().unwrap(), "marker-9router-rs-test");
        clear_console_logs();
        assert!(get_console_logs().is_empty());
    }
}
