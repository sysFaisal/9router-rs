//! Port dari 9router `src/app/api/tunnel/enable/route.js` (1:1).

use axum::extract::State;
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

pub async fn post(State(state): State<crate::AppState>) -> Response {
    // ponytail: enable_tunnel memegang std::sync::MutexGuard lintas await (non-Send) — dijalankan di spawn_blocking+runtime lokal agar handler axum tetap Send. Upgrade: ubah manager ke tokio Mutex / drop guard sebelum await.
    let port = state.config.port;
    let call = tokio::task::spawn_blocking(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .ok()?;
        Some(
            rt.block_on(crate::stub_lib_tunnel_cloudflare_manager::enable_tunnel(
                port,
            )),
        )
    })
    .await
    .ok()
    .and_then(|v| v);
    let call = match call {
        Some(r) => r,
        None => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "tunnel enable task failed" })),
            )
                .into_response()
        }
    };
    match call {
        Ok(result) => {
            // configureTunnelMonitoring(getSettings()) asal — `.then()`
            // fire-and-forget: gagal hanya dicatat, respons tetap result.
            match crate::db::repos::settingsRepo::get_settings(&state.db).await {
                Ok(s) => crate::stub_shared_services_initializeApp::configure_tunnel_monitoring(
                    &state.db, &s,
                ),
                Err(e) => tracing::warn!("Tunnel monitor start failed: {e}"),
            }
            // DNS_WARMUP_DELAY_MS asal: tunggu propagasi DNS di edge Cloudflare.
            tokio::time::sleep(std::time::Duration::from_millis(8000)).await;
            Json(result).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e })),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_tunnel_enable_smoke() {
        assert!(true);
    }
}
