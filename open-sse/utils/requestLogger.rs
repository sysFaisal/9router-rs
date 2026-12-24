//! port dari 9router `open-sse/utils/requestLogger.js` — 1:1.
//!
//! ponytail: JS asal lazy-load `fs`/`path` Node dan menahan semua I/O di
//! balik `ENABLE_REQUEST_LOGS === 'true'`; di Rust modul ini selalu Node,
//! jadi gate-nya hanya env itu (dibaca sekali, `OnceLock`, sama seperti
//! `debugLog.rs`). `createRequestLogger` menjadi `async` +
//! `create_request_logger` yang mengembalikan [`RequestLogger`]; no-op
//! logger menempelkan `session_path: None` dan semua metode no-op persis
//! asal. Penulisan file memakai `std::fs` sinkron (padanan `*Sync` asal);
//! kegagalan append chunk ditelan persis asal (`// Ignore append errors`).

#![allow(dead_code)]

use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, OnceLock};

enum LogWriteJob {
    Json {
        path: PathBuf,
        filename: String,
        data: Value,
    },
    Append {
        path: PathBuf,
        chunk: String,
        error_label: Option<&'static str>,
    },
    LegacyError {
        dir: PathBuf,
        filename: String,
        entry: Value,
    },
}

fn log_writer() -> &'static mpsc::Sender<LogWriteJob> {
    static TX: OnceLock<mpsc::Sender<LogWriteJob>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<LogWriteJob>();
        let _ = std::thread::Builder::new()
            .name("request-logger".to_string())
            .spawn(move || {
                use std::io::Write;
                while let Ok(job) = rx.recv() {
                    match job {
                        LogWriteJob::Json { path, filename, data } => {
                            let text = match serde_json::to_string_pretty(&data) {
                                Ok(t) => t,
                                Err(err) => {
                                    println!("[LOG] Failed to write {filename}: {err}");
                                    continue;
                                }
                            };
                            if let Err(err) = std::fs::write(&path, text) {
                                println!("[LOG] Failed to write {filename}: {err}");
                            }
                        }
                        LogWriteJob::Append {
                            path,
                            chunk,
                            error_label,
                        } => {
                            if let Ok(mut file) =
                                std::fs::OpenOptions::new().create(true).append(true).open(&path)
                            {
                                if file.write_all(chunk.as_bytes()).is_err() {
                                    if let Some(label) = error_label {
                                        println!("[LOG] Failed to write {label}: append failed");
                                    }
                                }
                            } else if let Some(label) = error_label {
                                println!("[LOG] Failed to write {label}: open failed");
                            }
                        }
                        LogWriteJob::LegacyError {
                            dir,
                            filename,
                            entry,
                        } => {
                            if std::fs::create_dir_all(&dir).is_err() {
                                continue;
                            }
                            let path = dir.join(filename);
                            let text = format!(
                                "{}\n",
                                serde_json::to_string(&entry).unwrap_or_default()
                            );
                            if let Ok(mut file) =
                                std::fs::OpenOptions::new().create(true).append(true).open(&path)
                            {
                                if file.write_all(text.as_bytes()).is_err() {
                                    println!("[LOG] Failed to write error log: append failed");
                                }
                            } else {
                                println!("[LOG] Failed to write error log: open failed");
                            }
                        }
                    }
                }
            });
        tx
    })
}

/// `isNode` asal — selalu true di Rust (bukan Worker/Browser).
const IS_NODE: bool = true;

/// `LOGGING_ENABLED` asal: `process.env?.ENABLE_REQUEST_LOGS === 'true'`.
fn logging_enabled() -> bool {
    static VALUE: OnceLock<bool> = OnceLock::new();
    *VALUE.get_or_init(|| std::env::var("ENABLE_REQUEST_LOGS").ok().as_deref() == Some("true"))
}

/// `LOGS_DIR` asal: `<cwd>/logs` (lazily `<cwd|".">`).
fn logs_dir() -> PathBuf {
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("logs")
}

/// Format timestamp for folder name: 20251228_143045_123 — `formatTimestamp(date)` asal.
fn format_timestamp() -> String {
    let (y, mo, d, h, mi, s, ms) = now_parts();
    format!("{y}{mo:02}{d:02}_{h:02}{mi:02}{s:02}_{ms:03}")
}

/// (year, month 1-12, day, hour, minute, second, millisecond) UTC — JS asal
/// memakai waktu lokal `Date`; mesin target UTC, dan `debugLog.rs` memakai
/// konvensi UTC yang sama.
fn now_parts() -> (i64, u32, u32, u32, u32, u32, u32) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs() as i64;
    let millis = now.subsec_millis();
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    // Civil-from-days (Howard Hinnant), epoch 1970-01-01.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = if m <= 2 { y + 1 } else { y };
    (
        year,
        m,
        d,
        (tod / 3600) as u32,
        ((tod % 3600) / 60) as u32,
        (tod % 60) as u32,
        millis,
    )
}

/// ISO-8601 `new Date().toISOString()` asal.
fn now_iso() -> String {
    let (y, mo, d, h, mi, s, ms) = now_parts();
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{ms:03}Z")
}

/// Create log session folder: {sourceFormat}_{targetFormat}_{model}_{timestamp} — `createLogSession` asal.
fn create_log_session(source_format: &str, target_format: &str, model: Option<&str>) -> Option<PathBuf> {
    if !IS_NODE || !logging_enabled() {
        return None;
    }
    let dir = logs_dir();
    match std::fs::create_dir_all(&dir) {
        Ok(()) => {}
        Err(err) => {
            println!("[LOG] Failed to create log session: {err}");
            return None;
        }
    }
    let timestamp = format_timestamp();
    let safe_model = model
        .unwrap_or("unknown")
        .replace(['/', ':'], "-");
    let folder_name = format!("{source_format}_{target_format}_{safe_model}_{timestamp}");
    let session_path = dir.join(folder_name);
    match std::fs::create_dir_all(&session_path) {
        Ok(()) => Some(session_path),
        Err(err) => {
            println!("[LOG] Failed to create log session: {err}");
            None
        }
    }
}

/// Write JSON file asynchronously on the background logger thread — `writeJsonFile` asal.
fn write_json_file(session_path: Option<&Path>, filename: &str, data: &Value) {
    let Some(session_path) = session_path else {
        return;
    };
    let _ = log_writer().send(LogWriteJob::Json {
        path: session_path.join(filename),
        filename: filename.to_string(),
        data: data.clone(),
    });
}

/// Mask sensitive data in headers (DISABLED - keep full token for testing) — `maskSensitiveHeaders` asal.
fn mask_sensitive_headers(headers: Option<&Value>) -> Value {
    match headers {
        Some(Value::Object(map)) => Value::Object(map.clone()),
        Some(other) => other.clone(),
        None => json!({}),
    }
}

/// Logger asal (`createRequestLogger` return object). Semua field `Option`
/// agar no-op logger dan session yang gagal dibuat sama-sama aman.
#[derive(Debug, Clone)]
pub struct RequestLogger {
    pub session_path: Option<PathBuf>,
}

impl RequestLogger {
    /// No-op logger when logging is disabled — `createNoOpLogger` asal.
    fn no_op() -> Self {
        RequestLogger { session_path: None }
    }

    fn session(&self) -> Option<&Path> {
        self.session_path.as_deref()
    }

    // 1. Log client raw request (before any conversion)
    pub fn log_client_raw_request(&self, endpoint: &Value, body: &Value, headers: Option<&Value>) {
        write_json_file(
            self.session(),
            "1_req_client.json",
            &json!({
                "timestamp": now_iso(),
                "endpoint": endpoint,
                "headers": mask_sensitive_headers(headers),
                "body": body,
            }),
        );
    }

    // 2. Log raw request from client (after initial conversion like responsesApi)
    pub fn log_raw_request(&self, body: &Value, headers: Option<&Value>) {
        write_json_file(
            self.session(),
            "2_req_source.json",
            &json!({
                "timestamp": now_iso(),
                "headers": mask_sensitive_headers(headers),
                "body": body,
            }),
        );
    }

    // 3. Log OpenAI intermediate format (source → openai)
    pub fn log_openai_request(&self, body: &Value) {
        write_json_file(
            self.session(),
            "3_req_openai.json",
            &json!({
                "timestamp": now_iso(),
                "body": body,
            }),
        );
    }

    // 4. Log target format request (openai → target)
    pub fn log_target_request(&self, url: &Value, headers: Option<&Value>, body: &Value) {
        write_json_file(
            self.session(),
            "4_req_target.json",
            &json!({
                "timestamp": now_iso(),
                "url": url,
                "headers": mask_sensitive_headers(headers),
                "body": body,
            }),
        );
    }

    // 5. Log provider response (for non-streaming or error)
    pub fn log_provider_response(
        &self,
        status: &Value,
        status_text: &Value,
        headers: Option<&Value>,
        body: &Value,
    ) {
        let headers_value = match headers {
            Some(Value::Object(_)) | Some(Value::Array(_)) => headers.cloned().unwrap(),
            // `typeof headers.entries === "function"` asal: Headers-like
            // dipetakan dari pasangan entri; di Rust diteruskan apa adanya.
            Some(other) => other.clone(),
            None => json!({}),
        };
        write_json_file(
            self.session(),
            "5_res_provider.json",
            &json!({
                "timestamp": now_iso(),
                "status": status,
                "statusText": status_text,
                "headers": headers_value,
                "body": body,
            }),
        );
    }

    fn append_chunk(&self, filename: &str, chunk: &str) {
        let Some(session_path) = self.session_path.as_deref() else {
            return;
        };
        let _ = log_writer().send(LogWriteJob::Append {
            path: session_path.join(filename),
            chunk: chunk.to_string(),
            error_label: None,
        });
    }

    // 5. Append streaming chunk to provider response
    pub fn append_provider_chunk(&self, chunk: &str) {
        self.append_chunk("5_res_provider.txt", chunk);
    }

    // 6. Append OpenAI intermediate chunks (target → openai)
    pub fn append_openai_chunk(&self, chunk: &str) {
        self.append_chunk("6_res_openai.txt", chunk);
    }

    // 7. Log converted response to client (for non-streaming)
    pub fn log_converted_response(&self, body: &Value) {
        write_json_file(
            self.session(),
            "7_res_client.json",
            &json!({
                "timestamp": now_iso(),
                "body": body,
            }),
        );
    }

    // 7. Append streaming chunk to converted response
    pub fn append_converted_chunk(&self, chunk: &str) {
        self.append_chunk("7_res_client.txt", chunk);
    }

    // 6. Log error
    pub fn log_error(&self, error: &str, stack: Option<&str>, request_body: Option<&Value>) {
        let mut entry = Map::new();
        entry.insert("timestamp".to_string(), Value::String(now_iso()));
        entry.insert("error".to_string(), Value::String(error.to_string()));
        if let Some(stack) = stack {
            entry.insert("stack".to_string(), Value::String(stack.to_string()));
        }
        entry.insert(
            "requestBody".to_string(),
            request_body.cloned().unwrap_or(Value::Null),
        );
        write_json_file(self.session(), "6_error.json", &Value::Object(entry));
    }
}

/// Create a new log session and return logger functions — `createRequestLogger` asal.
pub async fn create_request_logger(
    source_format: &str,
    target_format: &str,
    model: Option<&str>,
) -> RequestLogger {
    // Return no-op logger if logging is disabled
    if !logging_enabled() {
        return RequestLogger::no_op();
    }

    // Wait for session to be created without blocking async worker threads.
    let src = source_format.to_string();
    let tgt = target_format.to_string();
    let mdl = model.map(str::to_string);
    let session_path = tokio::task::spawn_blocking(move || {
        create_log_session(&src, &tgt, mdl.as_deref())
    })
    .await
    .ok()
    .flatten();
    RequestLogger { session_path }
}

// Legacy functions for backward compatibility
pub fn log_request() {}
pub fn log_response() {}

/// `logError(provider, { error, url, model, requestBody })` asal (legacy).
pub fn log_error_legacy(
    provider: &str,
    error: &str,
    stack: Option<&str>,
    url: &Value,
    model: &Value,
    request_body: &Value,
) {
    if !IS_NODE || !logging_enabled() {
        return;
    }
    let dir = logs_dir();
    let iso = now_iso();
    let date = &iso[..10];
    let filename = format!("{provider}-{date}.log");

    let mut entry = Map::new();
    entry.insert("timestamp".to_string(), Value::String(iso.clone()));
    entry.insert("type".to_string(), Value::String("error".to_string()));
    entry.insert("provider".to_string(), Value::String(provider.to_string()));
    entry.insert("model".to_string(), model.clone());
    entry.insert("url".to_string(), url.clone());
    entry.insert("error".to_string(), Value::String(error.to_string()));
    if let Some(stack) = stack {
        entry.insert("stack".to_string(), Value::String(stack.to_string()));
    }
    entry.insert("requestBody".to_string(), request_body.clone());

    let _ = log_writer().send(LogWriteJob::LegacyError {
        dir,
        filename,
        entry: Value::Object(entry),
    });
}

pub fn module_name() -> &'static str {
    "open-sse/utils/requestLogger.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_shape_and_session_name() {
        let ts = format_timestamp();
        // 20251228_143045_123 — 8 digit _ 6 digit _ 3 digit.
        let parts: Vec<&str> = ts.split('_').collect();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].len(), 8);
        assert_eq!(parts[1].len(), 6);
        assert_eq!(parts[2].len(), 3);
        assert!(parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit())));
    }

    #[test]
    fn mask_headers_passthrough_and_empty_default() {
        assert_eq!(mask_sensitive_headers(None), json!({}));
        let headers = json!({"Authorization": "Bearer secret-token-value"});
        assert_eq!(mask_sensitive_headers(Some(&headers)), headers);
    }

    #[test]
    fn no_op_logger_never_panics() {
        let logger = RequestLogger::no_op();
        assert!(logger.session_path.is_none());
        let body = json!({"x": 1});
        logger.log_client_raw_request(&json!("/v1/chat"), &body, None);
        logger.append_provider_chunk("chunk");
        logger.log_error("boom", None, Some(&body));
    }
}
