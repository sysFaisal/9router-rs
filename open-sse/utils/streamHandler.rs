//! port dari 9router `open-sse/utils/streamHandler.js` — 1:1.
//!
//! ponytail: Web Streams (`TransformStream`/`ReadableStream`/`AbortSignal`)
//! JS tidak punya padanan 1:1 di Rust tanpa runtime stream khusus. Di sini
//! logika yang teramati dipertahankan sebagai state machine sinkron:
//! - [`StreamController`] = objek `createStreamController` asal: flag
//!   `disconnected`, `start_time`, abort tertunda 500ms di thread terpisah
//!   (aborted flag, bukan `AbortSignal`), callback `on_disconnect`/
//!   `on_error`, dan baris log persis asal (termasuk emoji dan format `·`).
//! - [`terminate_action`] = keputusan `createDisconnectAwareStream.pull`
//!   pada path error: close-vs-error dan terminal disintesis sekali.
//! - [`PipeState`] = tap watchdog `pipeWithDisconnect` asal: hitung chunk/
//!   byte, arm/clear stall timer lewat flag + timestamp (pemanggil terjadwal
//!   memeriksa [`PipeState::stall_expired`]), debug chunk persis asal.
//! Upgrade path: bila pipeline transform SSE Rust memakai `futures_util`
//! Stream, bungkus state machine ini di `Stream` tanpa mengubah keputusan.

#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::open_sse_utils_debug_log::dbg;

/// `STREAM_STALL_TIMEOUT_MS` asal (`config/runtimeConfig.js`: env-or-default
/// 360s). runtimeConfig Rust saat ini belum mengekspornya, jadi nilai asal
/// diulang di sini dengan env yang sama persis.
pub fn stream_stall_timeout_ms() -> u64 {
    match std::env::var("STREAM_STALL_TIMEOUT_MS") {
        Ok(raw) if !raw.is_empty() => raw
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|n| *n > 0)
            .map(|n| n as u64)
            .unwrap_or(360 * 1000),
        _ => 360 * 1000,
    }
}

/// Get HH:MM:SS timestamp — `getTimeString` asal (UTC; lihat `debugLog.rs`).
fn get_time_string() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let day = secs.rem_euclid(86_400);
    format!("{:02}:{:02}:{:02}", day / 3600, (day % 3600) / 60, day % 60)
}

/// Logger trait minimal untuk `log?.errorLine` / `log?.line` asal.
pub trait StreamLog {
    fn line(&self, tag: &str, symbol: &str, msg: &str);
    fn error_line(&self, tag: &str, symbol: &str, msg: &str);
}

/// Opsi `createStreamController({ onDisconnect, onError, log, provider, model, reqTag })` asal.
#[derive(Clone)]
pub struct StreamControllerOptions {
    pub on_disconnect: Option<Arc<dyn Fn(&str, u64) + Send + Sync>>,
    pub on_error: Option<Arc<dyn Fn(&str) + Send + Sync>>,
    pub log: Option<Arc<dyn StreamLog + Send + Sync>>,
    pub provider: String,
    pub model: String,
    pub req_tag: String,
}

impl Default for StreamControllerOptions {
    fn default() -> Self {
        StreamControllerOptions {
            on_disconnect: None,
            on_error: None,
            log: None,
            provider: String::new(),
            model: String::new(),
            req_tag: String::new(),
        }
    }
}

// Create stream controller with abort and disconnect detection
pub struct StreamController {
    options: StreamControllerOptions,
    start_time: Instant,
    start_ms: u128,
    disconnected: Arc<AtomicBool>,
    aborted: Arc<AtomicBool>,
    abort_timer: Arc<Mutex<Option<std::thread::JoinHandle<()>>>>,
}

impl Clone for StreamController {
    fn clone(&self) -> Self {
        StreamController {
            options: self.options.clone(),
            start_time: self.start_time,
            start_ms: self.start_ms,
            disconnected: self.disconnected.clone(),
            aborted: self.aborted.clone(),
            abort_timer: self.abort_timer.clone(),
        }
    }
}

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `createStreamController({ onDisconnect, onError, log, provider, model, reqTag = "" } = {})` asal.
pub fn create_stream_controller(options: StreamControllerOptions) -> StreamController {
    StreamController {
        options,
        start_time: Instant::now(),
        start_ms: now_ms(),
        disconnected: Arc::new(AtomicBool::new(false)),
        aborted: Arc::new(AtomicBool::new(false)),
        abort_timer: Arc::new(Mutex::new(None)),
    }
}

impl StreamController {
    /// `startTime` asal (ms epoch).
    pub fn start_time_ms(&self) -> u128 {
        self.start_ms
    }

    fn duration_ms(&self) -> u64 {
        self.start_time.elapsed().as_millis() as u64
    }

    // Only abnormal terminations are logged; normal completion is covered by "📊 done".
    // isError uses errorLine (always shown, ignores LOG_LEVEL) so failures survive quiet levels.
    fn log_stream(&self, symbol: &str, status: &str, is_error: bool) {
        let duration = self.duration_ms();
        let provider = &self.options.provider;
        let model = &self.options.model;
        let message = format!("{status} · {provider}/{model} · {duration}ms");
        match (&self.options.log, is_error) {
            (Some(log), true) => log.error_line(&self.options.req_tag, symbol, &message),
            (Some(log), false) => log.line(&self.options.req_tag, symbol, &message),
            (None, _) => {
                println!(
                    "[{}] {} {}/{} · {} · {}ms",
                    get_time_string(),
                    symbol,
                    provider,
                    model,
                    status,
                    duration
                );
            }
        }
    }

    /// `isConnected: () => !disconnected` asal.
    pub fn is_connected(&self) -> bool {
        !self.disconnected.load(Ordering::SeqCst)
    }

    /// `signal` asal (AbortSignal) — di Rust flag aborted yang bisa dibaca.
    pub fn is_aborted(&self) -> bool {
        self.aborted.load(Ordering::SeqCst)
    }

    /// Call when client disconnects — `handleDisconnect(reason = "client_closed")` asal.
    pub fn handle_disconnect(&self, reason: &str) {
        if self.disconnected.swap(true, Ordering::SeqCst) {
            return;
        }

        // Debug-only: Responses API has no [DONE] sentinel, so codex/droid close the
        // socket on every completed request. "📊 done" is the authoritative outcome line.
        dbg(
            "CTRL",
            &format!(
                "{}/{} | disconnect={} | dur={}ms",
                self.options.provider,
                self.options.model,
                reason,
                self.duration_ms()
            ),
        );

        // Delay abort to allow cleanup
        let aborted = self.aborted.clone();
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            aborted.store(true, Ordering::SeqCst);
        });
        if let Ok(mut guard) = self.abort_timer.lock() {
            *guard = Some(handle);
        }

        if let Some(on_disconnect) = &self.options.on_disconnect {
            on_disconnect(reason, self.duration_ms());
        }
    }

    /// Call when stream completes normally (no line here — "📊 done" is authoritative) — `handleComplete` asal.
    pub fn handle_complete(&self) {
        if self.disconnected.swap(true, Ordering::SeqCst) {
            return;
        }
        self.clear_abort_timer();
    }

    fn clear_abort_timer(&self) {
        if let Ok(mut guard) = self.abort_timer.lock() {
            *guard = None;
        }
    }

    /// Call on error — `handleError(error)` asal. `error_name` =
    /// `error.name`, `error_message` = `error.message`, `error_stack` =
    /// `error.stack`.
    pub fn handle_error(&self, error_name: &str, error_message: &str, error_stack: Option<&str>) {
        if self.disconnected.swap(true, Ordering::SeqCst) {
            return;
        }
        self.clear_abort_timer();

        if error_name == "AbortError" {
            self.log_stream("⚡", "ABORTED", false);
            return;
        }

        let detail = match error_stack {
            Some(stack) if !stack.is_empty() => format!("ERROR: {error_message}\n    {stack}"),
            _ => format!("ERROR: {error_message}"),
        };
        self.log_stream("✗", &detail, true);
        if let Some(on_error) = &self.options.on_error {
            on_error(error_message);
        }
    }

    /// `abort: () => abortController.abort()` asal.
    pub fn abort(&self) {
        self.aborted.store(true, Ordering::SeqCst);
    }
}

// ---------------------------------------------------------------------------
// createDisconnectAwareStream — keputusan pull/cancel
// ---------------------------------------------------------------------------

/// Hasil keputusan di catch `createDisconnectAwareStream.pull` asal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminateAction {
    /// `controller.close()` (setelah emit terminal bila ada).
    Close,
    /// `controller.error(error)`.
    Error,
}

/// Padanan `createDisconnectAwareStream(transformStream, streamController, onAbortTerminal)`:
/// memegang flag `terminalEmitted` agar terminal disintesis tepat sekali.
#[derive(Debug, Default)]
pub struct DisconnectAwareStream {
    terminal_emitted: bool,
}

impl DisconnectAwareStream {
    pub fn new() -> Self {
        DisconnectAwareStream { terminal_emitted: false }
    }

    /// Emit a synthesized terminal payload once — `emitTerminal(controller)` asal.
    /// Mengembalikan bytes terminal bila belum pernah dan `on_abort_terminal` ada.
    pub fn emit_terminal(&mut self, on_abort_terminal: Option<&dyn Fn() -> Option<Vec<u8>>>) -> Option<Vec<u8>> {
        if self.terminal_emitted {
            return None;
        }
        let Some(make) = on_abort_terminal else {
            return None;
        };
        self.terminal_emitted = true;
        // best-effort terminal: panic pada callback ditelan seperti catch asal.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(make));
        match result {
            Ok(Some(bytes)) if !bytes.is_empty() => Some(bytes),
            _ => None,
        }
    }

    /// Keputusan catch pada pull asal — diberikan pesan/kode error dan
    /// keberadaan `onAbortTerminal`.
    #[allow(clippy::too_many_arguments)]
    pub fn on_pull_error(
        &mut self,
        was_connected: bool,
        error_name: &str,
        error_message: &str,
        error_code: &str,
        cause_code: &str,
        has_on_abort_terminal: bool,
    ) -> TerminateAction {
        // Controller already closed = downstream ended; not an upstream error, skip noisy log.
        let is_controller_closed = error_message.contains("already closed") || error_message.contains("Invalid state");
        let _: bool = is_controller_closed; // pemanggil memanggil handleError hanya bila !isControllerClosed (persis asal).

        // Treat network resets / socket hang up / abort as graceful close
        let code = if !error_code.is_empty() { error_code } else { cause_code };
        let is_network_close = error_name == "AbortError"
            || error_message.contains("aborted")
            || error_message.contains("socket hang up")
            || error_message.contains("ECONNRESET")
            || error_message.contains("ETIMEDOUT")
            || error_message.contains("EPIPE")
            || code == "ECONNRESET"
            || code == "ETIMEDOUT"
            || code == "EPIPE"
            || code == "UND_ERR_SOCKET";

        // Graceful close on network/abort, or when a structured terminal is available
        // (Responses passthrough prefers response.failed + [DONE] over a raw transport error)
        if !was_connected || is_network_close || has_on_abort_terminal {
            TerminateAction::Close
        } else {
            TerminateAction::Error
        }
    }

    /// `cancel(reason)` asal: disconnect + cancel reader/abort writer.
    pub fn cancel(&mut self, controller: &StreamController, reason: Option<&str>) {
        controller.handle_disconnect(reason.unwrap_or("cancelled"));
    }
}

// ---------------------------------------------------------------------------
// pipeWithDisconnect — tap watchdog byte upstream
// ---------------------------------------------------------------------------

/// State tap `pipeWithDisconnect` asal: `chunkCount`, `totalBytes`,
/// `lastChunkAt`, `abortMessage`, stall timer sebagai deadline.
pub struct PipeState {
    pub chunk_count: u64,
    pub total_bytes: u64,
    pub last_chunk_at: Instant,
    pub abort_message: String,
    pub t0: Instant,
    stall_timeout_ms: u64,
    stall_deadline: Option<Instant>,
    tag: &'static str,
}

impl PipeState {
    /// `pipeWithDisconnect(..., stallTimeoutMs = STREAM_STALL_TIMEOUT_MS)` asal:
    /// stall timer langsung dipersenjatai (`armStall(); dbg(tag, "pipe start ...")`).
    pub fn new(stall_timeout_ms: Option<u64>) -> Self {
        let timeout = stall_timeout_ms.unwrap_or_else(stream_stall_timeout_ms);
        let now = Instant::now();
        let mut state = PipeState {
            chunk_count: 0,
            total_bytes: 0,
            last_chunk_at: now,
            abort_message: "upstream connection lost".to_string(),
            t0: now,
            stall_timeout_ms: timeout,
            stall_deadline: None,
            tag: "STREAM",
        };
        state.arm_stall();
        dbg(state.tag, &format!("pipe start | stallTimeout={}ms", state.stall_timeout_ms));
        state
    }

    /// `clearStall` asal.
    pub fn clear_stall(&mut self) {
        self.stall_deadline = None;
    }

    /// `armStall` asal: pasang ulang timer dari sekarang.
    pub fn arm_stall(&mut self) {
        self.stall_deadline = Some(Instant::now() + Duration::from_millis(self.stall_timeout_ms));
    }

    /// Timer stall jatuh tempo? Pemanggil terjadwal memanggil ini lalu
    /// [`PipeState::on_stall_timeout`] persis callback `setTimeout` asal.
    pub fn stall_expired(&self) -> bool {
        match self.stall_deadline {
            Some(deadline) => Instant::now() >= deadline,
            None => false,
        }
    }

    /// Callback timeout asal: set abortMessage, debug, handleError + abort.
    /// Mengembalikan true bila timeout benar-benar ditangani di sini.
    pub fn on_stall_timeout(&mut self, controller: &StreamController) -> bool {
        if !self.stall_expired() {
            return false;
        }
        self.stall_deadline = None;
        self.abort_message = "stream stall timeout".to_string();
        dbg(
            self.tag,
            &format!(
                "STALL TIMEOUT {}ms | chunks={} | bytes={} | sinceLast={}ms",
                self.stall_timeout_ms,
                self.chunk_count,
                self.total_bytes,
                self.last_chunk_at.elapsed().as_millis()
            ),
        );
        controller.handle_error("Error", "stream stall timeout", None);
        controller.abort();
        true
    }

    /// `upstreamTap.transform(chunk, controller)` asal.
    pub fn on_chunk(&mut self, byte_len: usize) {
        self.chunk_count += 1;
        let sz = byte_len;
        self.total_bytes += sz as u64;
        let now = Instant::now();
        let gap = now.duration_since(self.last_chunk_at).as_millis();
        self.last_chunk_at = now;
        let debug_enabled = crate::open_sse_utils_debug_log::is_debug_enabled();
        if debug_enabled && (self.chunk_count <= 5 || self.chunk_count % 20 == 0 || gap > 5000) {
            dbg(
                self.tag,
                &format!(
                    "chunk #{} | size={}B | gap={}ms | total={}B",
                    self.chunk_count, sz, gap, self.total_bytes
                ),
            );
        }
        self.arm_stall();
    }

    /// `upstreamTap.flush()` asal.
    pub fn on_upstream_eof(&mut self) {
        dbg(
            self.tag,
            &format!(
                "upstream EOF | chunks={} | bytes={} | dur={}ms",
                self.chunk_count,
                self.total_bytes,
                self.t0.elapsed().as_millis()
            ),
        );
        self.clear_stall();
    }

    /// `wrappedController.handleComplete` asal (debug + clearStall + delegasi).
    pub fn wrapped_complete(&mut self, controller: &StreamController) {
        dbg(
            self.tag,
            &format!(
                "complete | chunks={} | bytes={} | dur={}ms",
                self.chunk_count,
                self.total_bytes,
                self.t0.elapsed().as_millis()
            ),
        );
        self.clear_stall();
        controller.handle_complete();
    }

    /// `wrappedController.handleError` asal.
    pub fn wrapped_error(&mut self, controller: &StreamController, error_name: &str, error_message: &str, error_stack: Option<&str>) {
        dbg(
            self.tag,
            &format!(
                "error: {} | chunks={} | bytes={} | dur={}ms",
                error_message,
                self.chunk_count,
                self.total_bytes,
                self.t0.elapsed().as_millis()
            ),
        );
        self.clear_stall();
        controller.handle_error(error_name, error_message, error_stack);
    }

    /// `wrappedController.handleDisconnect` asal.
    pub fn wrapped_disconnect(&mut self, controller: &StreamController, reason: &str) {
        dbg(
            self.tag,
            &format!(
                "disconnect: {} | chunks={} | bytes={} | dur={}ms",
                reason,
                self.chunk_count,
                self.total_bytes,
                self.t0.elapsed().as_millis()
            ),
        );
        self.clear_stall();
        controller.handle_disconnect(reason);
    }

    /// `wrappedController.abort` asal.
    pub fn wrapped_abort(&mut self, controller: &StreamController) {
        self.clear_stall();
        controller.abort();
    }
}

pub fn module_name() -> &'static str {
    "open-sse/utils/streamHandler.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_disconnect_idempotent_and_abort_delayed() {
        let controller = create_stream_controller(StreamControllerOptions::default());
        assert!(controller.is_connected());
        assert!(!controller.is_aborted());
        controller.handle_disconnect("client_closed");
        assert!(!controller.is_connected());
        controller.handle_complete(); // no-op: sudah disconnected
        assert!(!controller.is_connected());
        assert!(!controller.is_aborted()); // abort tertunda 500ms
    }

    #[test]
    fn controller_error_abort_error_name_logs_aborted_branch() {
        let controller = create_stream_controller(StreamControllerOptions::default());
        controller.handle_error("AbortError", "aborted", None);
        assert!(!controller.is_connected());
    }

    #[test]
    fn network_close_and_terminal_rules() {
        let mut stream = DisconnectAwareStream::new();
        assert_eq!(
            stream.on_pull_error(true, "Error", "socket hang up", "", "", false),
            TerminateAction::Close
        );
        assert_eq!(
            stream.on_pull_error(true, "Error", "boom", "", "", false),
            TerminateAction::Error
        );
        assert_eq!(
            stream.on_pull_error(true, "Error", "boom", "", "", true),
            TerminateAction::Close
        );
        let bytes = stream.emit_terminal(Some(&|| Some(b"data: [DONE]\n\n".to_vec())));
        assert!(bytes.is_some());
        assert!(stream.emit_terminal(Some(&|| Some(b"x".to_vec()))).is_none());
    }

    #[test]
    fn pipe_state_counts_and_stall() {
        let mut pipe = PipeState::new(Some(60_000));
        pipe.on_chunk(10);
        pipe.on_chunk(5);
        assert_eq!(pipe.chunk_count, 2);
        assert_eq!(pipe.total_bytes, 15);
        assert_eq!(pipe.abort_message, "upstream connection lost");
        pipe.wrapped_abort(&create_stream_controller(StreamControllerOptions::default()));
        assert!(!pipe.stall_expired());
    }
}
