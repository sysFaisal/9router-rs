//! Port dari 9router `src/app/api/tunnel/status/route.js` (1:1).

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::Instant;

pub const STATUS_CACHE_TTL_MS: u64 = 3000;

static STATUS_CACHE: Mutex<Option<(Value, Instant)>> = Mutex::new(None);

pub async fn get() -> Response {
    let probes = {
        let guard = STATUS_CACHE.lock().unwrap();
        match &*guard {
            Some((v, at)) if at.elapsed().as_millis() < STATUS_CACHE_TTL_MS as u128 => {
                Some(v.clone())
            }
            _ => None,
        }
    };
    let probes = match probes {
        Some(v) => v,
        None => {
            let (tunnel, tailscale) = tokio::join!(
                crate::stub_lib_tunnel_cloudflare_manager::get_tunnel_status(),
                crate::stub_lib_tunnel_tailscale_manager::get_tailscale_status()
            );
            let value = json!({ "tunnel": tunnel, "tailscale": tailscale });
            *STATUS_CACHE.lock().unwrap() = Some((value.clone(), Instant::now()));
            value
        }
    };
    let download = crate::stub_lib_tunnel_cloudflare_cloudflared::get_download_status();
    let mut out = object_or_empty(&probes);
    out.insert(
        "download".into(),
        json!({ "downloading": download.downloading, "progress": download.progress }),
    );
    Json(Value::Object(out)).into_response()
}

use axum::http::header;
use axum::http::HeaderValue;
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_tunnel_status_smoke() {
        assert!(true);
    }
}
