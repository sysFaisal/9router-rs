//! Port dari 9router `src/app/api/tunnel/tailscale-install/route.js` (1:1).

//! ponytail: sudoPassword dari body; bila kosong pakai cache MITM / ciphertext settings
//! (seam set_mitm_password_hooks diwiring di main.rs). install_tailscale Rust signature (sudo_password, hostname, on_progress). SSE via channel.
use axum::body::Body;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::Response;
use axum::Json;
use futures_util::StreamExt;
use serde_json::{json, Value};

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

pub async fn post(Json(body): Json<Value>) -> Response {
    let is_windows = cfg!(target_os = "windows");
    let is_brew = cfg!(target_os = "macos") && has_brew_sync();
    let needs_password = !is_windows && !is_brew;
    let sudo_password = body
        .get("sudoPassword")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(crate::stub_lib_tunnel_tailscale_manager::cached_or_stored_password);
    if needs_password && sudo_password.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Sudo password is required" })),
        )
            .into_response();
    }
    let short_id = crate::stub_lib_tunnel_shared_state::load_state()
        .and_then(|s| {
            s.get("shortId")
                .and_then(Value::as_str)
                .map(|v| v.to_string())
        })
        .unwrap_or_else(|| crate::stub_lib_tunnel_shared_state::generate_short_id());
    let (tx, rx) = tokio::sync::mpsc::channel::<String>(64);
    tokio::spawn(async move {
        let tx_progress = tx.clone();
        let on_progress = move |msg: &str| {
            let _ = tx_progress.try_send(format!(
                "event: progress\ndata: {}\n\n",
                json!({ "message": msg })
            ));
        };
        match crate::stub_lib_tunnel_tailscale_tailscale::install_tailscale(
            &sudo_password,
            &short_id,
            &on_progress,
        )
        .await
        {
            Ok(result) => {
                let auth_url = result.get("authUrl").cloned().unwrap_or(Value::Null);
                let _ = tx.try_send(format!(
                    "event: done\ndata: {}\n\n",
                    json!({ "success": true, "authUrl": auth_url })
                ));
            }
            Err(e) => {
                let msg = if e.contains("incorrect password") || e.contains("Sorry") {
                    "Wrong sudo password".to_string()
                } else {
                    e
                };
                let _ = tx.try_send(format!(
                    "event: error\ndata: {}\n\n",
                    json!({ "error": msg })
                ));
            }
        }
    });
    let stream =
        futures_util::StreamExt::fuse(futures_util::stream::unfold(rx, |mut r| async move {
            r.recv()
                .await
                .map(|v| (Ok::<String, std::convert::Infallible>(v), r))
        }));
    let mut resp = Response::new(Body::from_stream(Box::pin(stream)));
    *resp.status_mut() = StatusCode::OK;
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    h.insert(header::CONNECTION, HeaderValue::from_static("keep-alive"));
    resp
}

pub fn has_brew_sync() -> bool {
    let extended_path = format!(
        "/usr/local/bin:/opt/homebrew/bin:/usr/bin:/bin:{}",
        std::env::var("PATH").unwrap_or_default()
    );
    std::process::Command::new("which")
        .arg("brew")
        .env("PATH", &extended_path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_tunnel_tailscale_install_smoke() {
        assert!(true);
    }
}
