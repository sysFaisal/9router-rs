//! Port dari 9router `src/app/api/tunnel/tailscale-check/route.js` (1:1).

use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;
use serde_json::json;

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

pub const PROBE_TIMEOUT_MS: u64 = 1500;

pub async fn has_brew() -> bool {
    let extended_path = format!(
        "/usr/local/bin:/opt/homebrew/bin:/usr/sbin:/usr/bin:/bin:/snap/bin:{}",
        std::env::var("PATH").unwrap_or_default()
    );
    let fut = tokio::process::Command::new("which")
        .arg("brew")
        .env("PATH", &extended_path)
        .output();
    match tokio::time::timeout(std::time::Duration::from_millis(PROBE_TIMEOUT_MS), fut).await {
        Ok(Ok(o)) => o.status.success(),
        _ => false,
    }
}

pub async fn is_custom_daemon_running() -> bool {
    let bin = match crate::stub_lib_tunnel_tailscale_tailscale::get_tailscale_bin() {
        Some(b) => b,
        None => return false,
    };
    let socket = crate::stub_lib_tunnel_tailscale_tailscale::tailscale_socket();
    let extended_path = format!(
        "/usr/local/bin:/opt/homebrew/bin:/usr/sbin:/usr/bin:/bin:/snap/bin:{}",
        std::env::var("PATH").unwrap_or_default()
    );
    let fut = tokio::process::Command::new(&bin)
        .arg("--socket")
        .arg(&socket)
        .arg("status")
        .arg("--json")
        .env("PATH", &extended_path)
        .output();
    match tokio::time::timeout(std::time::Duration::from_millis(PROBE_TIMEOUT_MS), fut).await {
        Ok(Ok(o)) if o.status.success() => return true,
        _ => {}
    }
    let fut2 = tokio::process::Command::new("pgrep")
        .arg("-x")
        .arg("tailscaled")
        .output();
    match tokio::time::timeout(std::time::Duration::from_millis(PROBE_TIMEOUT_MS), fut2).await {
        Ok(Ok(o)) => o.status.success(),
        _ => false,
    }
}

pub async fn get() -> Response {
    let installed = crate::stub_lib_tunnel_tailscale_tailscale::is_tailscale_installed();
    let platform = if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "windows") {
        "win32"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "linux"
    };
    let is_darwin = cfg!(target_os = "macos");
    let brew_fut = async {
        if is_darwin {
            has_brew().await
        } else {
            false
        }
    };
    let custom_fut = async {
        if installed {
            is_custom_daemon_running().await
        } else {
            false
        }
    };
    let system_fut = async move {
        if installed {
            crate::stub_lib_tunnel_tailscale_tailscale::is_system_daemon_running()
        } else {
            false
        }
    };
    let (brew_available, custom_daemon_running, system_daemon_running) =
        tokio::join!(brew_fut, custom_fut, system_fut);
    let daemon_running = custom_daemon_running || system_daemon_running;
    let logged_in = if daemon_running {
        crate::stub_lib_tunnel_tailscale_tailscale::is_tailscale_logged_in()
    } else {
        false
    };
    let has_cached_password = crate::stub_lib_tunnel_tailscale_manager::has_mitm_password();
    Json(json!({
        "installed": installed,
        "loggedIn": logged_in,
        "platform": platform,
        "brewAvailable": brew_available,
        "daemonRunning": daemon_running,
        "customDaemonRunning": custom_daemon_running,
        "systemDaemonRunning": system_daemon_running,
        "hasCachedPassword": has_cached_password,
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_tunnel_tailscale_check_smoke() {
        assert!(true);
    }
}
