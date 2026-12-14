//! port dari 9router `open-sse/utils/error.js` — 1:1.
//!
//! ponytail: `Response`/`writer` Web Fetch tidak ada padanan langsung di
//! Rust tree ini; bentuk yang dipakai mengikuti pola repo
//! (`crate::open_sse_handlers::chat_core`): nilai kembalian berupa struct
//! (`UpstreamResponse`/`ErrorResponseData`/`CreateErrorResult`) berisi
//! status/header/body yang sama persis, dan `writeStreamError` menjadi
//! `write_stream_error_bytes` (bytes `data: ...\n\n` siap enqueue).
//! `parseUpstreamError(response, executor)`: `response` di Rust adalah
//! `(status, body_text)` (executor override diteruskan sebagai closure
//! opsional) — urutan parsing persis asal.
//! `ERROR_TYPES`/`DEFAULT_ERROR_MESSAGES` diambil dari
//! `config/errorConfig.rs` yang sudah terport (terdaftar di `src/main.rs`
//! sebagai `open_sse_config_error_config`); nilai tidak dihardcode ulang.

#![allow(dead_code)]

use serde_json::{json, Value};

use crate::open_sse_config_error_config::{DEFAULT_ERROR_MESSAGES, ERROR_TYPES};

fn error_info(status_code: u16) -> (&'static str, &'static str) {
    for (code, ty, err_code) in ERROR_TYPES {
        if *code == status_code {
            return (ty, err_code);
        }
    }
    if status_code >= 500 {
        ("server_error", "internal_server_error")
    } else {
        ("invalid_request_error", "")
    }
}

fn default_message(status_code: u16) -> Option<&'static str> {
    DEFAULT_ERROR_MESSAGES
        .iter()
        .find(|(code, _)| *code == status_code)
        .map(|(_, msg)| *msg)
}

/// `buildErrorBody(statusCode, message)` asal.
pub fn build_error_body(status_code: u16, message: Option<&str>) -> Value {
    let (ty, code) = error_info(status_code);
    let msg = message
        .filter(|m| !m.is_empty())
        .map(str::to_string)
        .or_else(|| default_message(status_code).map(str::to_string))
        .unwrap_or_else(|| "An error occurred".to_string());
    json!({
        "error": {
            "message": msg,
            "type": ty,
            "code": code,
        }
    })
}

/// Padanan `errorResponse(...)` asal: status + header + body JSON.
#[derive(Debug, Clone)]
pub struct ErrorResponseData {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Value,
}

/// `errorResponse(statusCode, message, extraHeaders)` asal.
pub fn error_response(
    status_code: u16,
    message: Option<&str>,
    extra_headers: Option<&[(String, String)]>,
) -> ErrorResponseData {
    let mut headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        (
            "Access-Control-Allow-Origin".to_string(),
            "*".to_string(),
        ),
    ];
    if let Some(extra) = extra_headers {
        headers.extend(extra.iter().cloned());
    }
    ErrorResponseData {
        status: status_code,
        headers,
        body: build_error_body(status_code, message),
    }
}

/// `writeStreamError(writer, statusCode, message)` asal sebagai bytes.
pub fn write_stream_error_bytes(status_code: u16, message: Option<&str>) -> Vec<u8> {
    let body = build_error_body(status_code, message);
    format!("data: {}\n\n", serde_json::to_string(&body).unwrap_or_default()).into_bytes()
}

/// Hasil `parseUpstreamError` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedUpstreamError {
    pub status_code: u16,
    pub message: String,
    pub resets_at_ms: Option<i64>,
}

/// `parseUpstreamError(response, executor)` asal.
///
/// `response` = `(status, body_text)`; `executor_parser` adalah
/// `executor.parseError(response, bodyText)` asal (closure opsional yang
/// mengembalikan `(status, message, resets_at_ms)` opsional).
pub fn parse_upstream_error<F>(
    status: u16,
    body_text: &str,
    executor_parser: Option<F>,
) -> ParsedUpstreamError
where
    F: FnOnce(&str) -> Option<(Option<u16>, Option<String>, Option<i64>)>,
{
    if let Some(parser) = executor_parser {
        if let Some((parsed_status, parsed_message, resets_at_ms)) = parser(body_text) {
            let msg = parsed_message
                .filter(|m| !m.is_empty())
                .or_else(|| default_message(status).map(str::to_string))
                .unwrap_or_else(|| format!("Upstream error: {}", status));
            return ParsedUpstreamError {
                status_code: parsed_status.unwrap_or(status),
                message: msg,
                resets_at_ms,
            };
        }
    }

    let message_value: Value = match serde_json::from_str::<Value>(body_text) {
        Ok(json) => json
            .get("error")
            .and_then(|e| e.get("message"))
            .cloned()
            .or_else(|| json.get("message").cloned())
            .or_else(|| json.get("error").cloned())
            .unwrap_or_else(|| Value::String(body_text.to_string())),
        Err(_) => Value::String(body_text.to_string()),
    };
    let message_str = match &message_value {
        Value::String(s) => s.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    };
    let final_message = if !message_str.is_empty() {
        message_str
    } else {
        default_message(status)
            .map(str::to_string)
            .unwrap_or_else(|| format!("Upstream error: {}", status))
    };
    ParsedUpstreamError {
        status_code: status,
        message: final_message,
        resets_at_ms: None,
    }
}

/// Hasil `createErrorResult` asal.
#[derive(Debug, Clone)]
pub struct CreateErrorResult {
    pub success: bool,
    pub status: u16,
    pub error: String,
    pub resets_at_ms: Option<i64>,
    pub response: ErrorResponseData,
}

/// `createErrorResult(statusCode, message, resetsAtMs, extraHeaders)` asal.
pub fn create_error_result(
    status_code: u16,
    message: &str,
    resets_at_ms: Option<i64>,
    extra_headers: Option<&[(String, String)]>,
) -> CreateErrorResult {
    CreateErrorResult {
        success: false,
        status: status_code,
        error: message.to_string(),
        resets_at_ms,
        response: error_response(status_code, Some(message), extra_headers),
    }
}

/// Padanan `unavailableResponse(...)` asal.
#[derive(Debug, Clone)]
pub struct UnavailableResponseData {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Value,
}

/// `unavailableResponse` asal: `retry-after` mis-cased disengaja.
pub fn unavailable_response(
    status_code: u16,
    message: &str,
    retry_after_iso: &str,
    retry_after_human: &str,
    extra_headers: Option<&[(String, String)]>,
) -> UnavailableResponseData {
    let retry_after_ms = parse_iso_ms(retry_after_iso).unwrap_or(0);
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let retry_after_sec = (((retry_after_ms - now_ms as i64) as f64) / 1000.0)
        .ceil()
        .max(1.0) as i64;
    let msg = format!("{} ({})", message, retry_after_human);
    let mut headers: Vec<(String, String)> = Vec::new();
    if let Some(extra) = extra_headers {
        headers.extend(extra.iter().cloned());
    }
    headers.push(("Content-Type".to_string(), "application/json".to_string()));
    // Intentionally mis-cased to prevent duplicate headers (asal).
    headers.push(("retry-after".to_string(), retry_after_sec.to_string()));
    UnavailableResponseData {
        status: status_code,
        headers,
        body: json!({ "error": { "message": msg } }),
    }
}

/// Parse ISO-8601 `2024-01-02T03:04:05.000Z` ke milidetik epoch UTC
/// (padanan `new Date(retryAfter).getTime()` untuk bentuk yang dipakai
/// pemanggil asal); bentuk tak dikenal -> `None` (JS: NaN).
pub(crate) fn parse_iso_ms(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    let (date, time) = raw.split_once('T')?;
    let mut d = date.split('-');
    let year: i64 = d.next()?.parse().ok()?;
    let month: i64 = d.next()?.parse().ok()?;
    let day: i64 = d.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let time = time.trim_end_matches('Z');
    let (time, frac_ms) = match time.split_once('.') {
        Some((t, f)) => {
            let digits: String = f.chars().take_while(|c| c.is_ascii_digit()).collect();
            let mut ms: i64 = 0;
            let mut scale = 100i64;
            for ch in digits.chars().take(3) {
                ms += (ch as i64 - '0' as i64) * scale;
                scale /= 10;
            }
            (t, ms)
        }
        None => (time, 0),
    };
    let mut t = time.split(':');
    let hour: i64 = t.next()?.parse().ok()?;
    let minute: i64 = t.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let second: i64 = t.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let days = days_from_civil(year, month as u32, day as u32);
    Some(((days * 86_400 + hour * 3600 + minute * 60 + second) * 1000) + frac_ms)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = (y_adj - era * 400) as i64;
    let mp = ((m + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + (d as i64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `formatProviderError(error, provider, model, statusCode)` asal.
///
/// Di Rust `error` berupa `(message, code, cause_code, cause_message)`;
/// `provider`/`model` tidak dipakai asal selain konteks (signature sama).
pub fn format_provider_error(
    error_message: Option<&str>,
    error_code: Option<&str>,
    cause_code: Option<&str>,
    cause_message: Option<&str>,
    _provider: Option<&str>,
    _model: Option<&str>,
    status_code: Option<&str>,
) -> String {
    let code = status_code
        .filter(|s| !s.is_empty())
        .or(error_code)
        .unwrap_or("FETCH_FAILED");
    let message = error_message
        .filter(|m| !m.is_empty())
        .unwrap_or("Unknown error");
    let parts: Vec<&str> = [cause_code, cause_message]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect();
    let cause_str = if parts.is_empty() {
        String::new()
    } else {
        format!(" (cause: {})", parts.join(": "))
    };
    format!("[{}]: {}{}", code, message, cause_str)
}

pub fn module_name() -> &'static str {
    "open-sse/utils/error.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_error_body_uses_config_defaults() {
        let body = build_error_body(429, None);
        assert_eq!(body["error"]["type"], "rate_limit_error");
        assert_eq!(body["error"]["code"], "rate_limit_exceeded");
        assert_eq!(body["error"]["message"], "Rate limit exceeded");
        let custom = build_error_body(500, Some("boom"));
        assert_eq!(custom["error"]["message"], "boom");
        assert_eq!(custom["error"]["type"], "server_error");
    }

    #[test]
    fn parse_upstream_error_reads_nested_message() {
        let out = parse_upstream_error(502, r#"{"error":{"message":"bad gw"}}"#, None::<fn(&str) -> Option<(Option<u16>, Option<String>, Option<i64>)>>);
        assert_eq!(out.message, "bad gw");
        assert_eq!(out.status_code, 502);
    }

    #[test]
    fn format_provider_error_includes_cause() {
        let out = format_provider_error(
            Some("fetch failed"),
            None,
            Some("UND_ERR_SOCKET"),
            Some("socket hang up"),
            Some("openai"),
            Some("gpt-x"),
            None,
        );
        assert_eq!(out, "[FETCH_FAILED]: fetch failed (cause: UND_ERR_SOCKET: socket hang up)");
    }

    #[test]
    fn parse_iso_ms_epoch() {
        assert_eq!(parse_iso_ms("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(parse_iso_ms("1970-01-01T00:00:01.500Z"), Some(1500));
    }
}
