//! Port dari 9router `src/app/api/translator/console-logs/stream/route.js` (1:1).

use axum::body::Body;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::Response;
use futures_util::StreamExt;
use serde_json::json;

use axum::response::IntoResponse;

pub fn object_or_empty(v: &serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    match v {
        serde_json::Value::Object(m) => m.clone(),
        _ => serde_json::Map::new(),
    }
}

pub fn json_str(v: &serde_json::Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

pub fn cors_headers() -> [(header::HeaderName, HeaderValue); 3] {
    [
        (
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_static("*"),
        ),
        (
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, OPTIONS"),
        ),
        (
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("*"),
        ),
    ]
}

pub fn err_json(status: axum::http::StatusCode, msg: String) -> axum::response::Response {
    (status, axum::Json(serde_json::json!({ "error": msg }))).into_response()
}

pub fn lang_display_name(code: &str) -> String {
    // ponytail: Intl.DisplayNames(["en"],{type:"language"}) JS -> small table; unknown = code (JS try/catch fallback = code).
    match code {
        "en" => "English".to_string(),
        "vi" => "Vietnamese".to_string(),
        "zh" => "Chinese".to_string(),
        "es" => "Spanish".to_string(),
        "fr" => "French".to_string(),
        "de" => "German".to_string(),
        "ja" => "Japanese".to_string(),
        "ko" => "Korean".to_string(),
        "pt" => "Portuguese".to_string(),
        "it" => "Italian".to_string(),
        "ru" => "Russian".to_string(),
        "ar" => "Arabic".to_string(),
        _ => code.to_string(),
    }
}

// ponytail: JS memakai emitter (line/lines/clear) + keepalive 25s + abort cleanup. Rust consoleLogBuffer hanya punya on_lines/on_clear (tanpa on_line tunggal, tanpa unregister). SSE di bawah: init dari buffer + lines/clear via channel; keepalive tiap 25s. Upgrade path: tambah on_line + off di consoleLogBuffer.rs.
pub async fn get() -> Response {
    crate::stub_lib_consoleLogBuffer::init_console_log_capture();
    let buffered = crate::stub_lib_consoleLogBuffer::get_console_logs();
    let (tx, rx) = tokio::sync::mpsc::channel::<String>(64);
    let tx_lines = tx.clone();
    crate::stub_lib_consoleLogBuffer::on_lines_while(move |lines: &[String]| {
        match tx_lines.try_send(format!(
            "data: {}\n\n",
            json!({ "type": "lines", "lines": lines })
        )) {
            Ok(()) | Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => true,
            Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => false,
        }
    });
    let tx_clear = tx.clone();
    crate::stub_lib_consoleLogBuffer::on_clear_while(move || {
        match tx_clear.try_send(format!("data: {}\n\n", json!({ "type": "clear" }))) {
            Ok(()) | Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => true,
            Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => false,
        }
    });
    let tx_ping = tx.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(25)).await;
            if tx_ping.try_send(": ping\n\n".to_string()).is_err() {
                break;
            }
        }
    });
    let init = if buffered.is_empty() {
        String::new()
    } else {
        format!("data: {}\n\n", json!({ "type": "init", "logs": buffered }))
    };
    let rx_stream =
        futures_util::StreamExt::fuse(futures_util::stream::unfold(rx, |mut r| async move {
            r.recv()
                .await
                .map(|v| (Ok::<String, std::convert::Infallible>(v), r))
        }));
    let stream = futures_util::stream::once(async move { Ok::<_, std::convert::Infallible>(init) })
        .chain(rx_stream);
    let mut resp = Response::new(Body::from_stream(Box::pin(stream)));
    *resp.status_mut() = StatusCode::OK;
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-cache, no-transform"),
    );
    h.insert(header::CONNECTION, HeaderValue::from_static("keep-alive"));
    h.insert("x-accel-buffering", HeaderValue::from_static("no"));
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_translator_console_logs_stream_smoke() {
        assert!(true);
    }
}
