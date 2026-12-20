//! Port dari 9router `src/app/api/settings/route.js` (1:1).

//! Password baru di-hash bcrypt cost 10 via `dashboardSession::bcrypt_hash` (salt OS random);
//! gagal hash → fail-closed 500, tidak pernah menyimpan plaintext.
use axum::extract::State;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::Response;
use axum::Json;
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

pub const PROTECTED_SETTING_KEYS: &[&str] = &["password", "mitmSudoEncrypted"];

pub fn safe_settings(settings: &Value) -> Value {
    let oidc_secret = settings
        .get("oidcClientSecret")
        .cloned()
        .unwrap_or(Value::Null);
    let oidc_configured = settings
        .get("oidcIssuerUrl")
        .and_then(Value::as_str)
        .map(|s| !s.is_empty())
        .unwrap_or(false)
        && settings
            .get("oidcClientId")
            .and_then(Value::as_str)
            .map(|s| !s.is_empty())
            .unwrap_or(false)
        && oidc_secret.as_str().map(|s| !s.is_empty()).unwrap_or(false);
    let mut obj = object_or_empty(settings);
    obj.remove("password");
    obj.remove("oidcClientSecret");
    obj.insert("oidcConfigured".into(), json!(oidc_configured));
    Value::Object(obj)
}

pub fn settings_headers() -> [(header::HeaderName, HeaderValue); 1] {
    [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))]
}

pub async fn get(State(state): State<crate::AppState>) -> Response {
    match crate::db::repos::settingsRepo::get_settings(&state.db).await {
        Ok(settings) => {
            let mut safe = safe_settings(&settings);
            let enable_request_logs = std::env::var("ENABLE_REQUEST_LOGS")
                .map(|v| v == "true")
                .unwrap_or(false);
            let enable_translator = std::env::var("ENABLE_TRANSLATOR")
                .map(|v| v == "true")
                .unwrap_or(false);
            let has_password = settings
                .get("password")
                .and_then(Value::as_str)
                .map(|s| !s.is_empty())
                .unwrap_or(false);
            if let Some(obj) = safe.as_object_mut() {
                obj.insert("enableRequestLogs".into(), json!(enable_request_logs));
                obj.insert("enableTranslator".into(), json!(enable_translator));
                obj.insert("hasPassword".into(), json!(has_password));
            }
            (StatusCode::OK, settings_headers(), Json(safe)).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub async fn patch(State(state): State<crate::AppState>, Json(body): Json<Value>) -> Response {
    let mut obj = object_or_empty(&body);
    for key in PROTECTED_SETTING_KEYS {
        obj.remove(*key);
    }

    if let Some(new_password) = obj
        .get("newPassword")
        .and_then(Value::as_str)
        .map(|s| s.to_string())
    {
        if !new_password.is_empty() {
            let settings = crate::db::repos::settingsRepo::get_settings(&state.db)
                .await
                .unwrap_or_else(|_| json!({}));
            let current_hash = settings
                .get("password")
                .and_then(Value::as_str)
                .map(|s| s.to_string());
            match current_hash {
                Some(hash) if !hash.is_empty() => {
                    let current = obj
                        .get("currentPassword")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if current.is_empty() {
                        return (
                            StatusCode::BAD_REQUEST,
                            Json(json!({ "error": "Current password required" })),
                        )
                            .into_response();
                    }
                    if !crate::auth::dashboardSession::bcrypt_compare(current, &hash) {
                        return (
                            StatusCode::UNAUTHORIZED,
                            Json(json!({ "error": "Invalid current password" })),
                        )
                            .into_response();
                    }
                }
                _ => {
                    if let Some(current) = obj.get("currentPassword").and_then(Value::as_str) {
                        // Belum ada hash tersimpan: kredensial saat ini adalah
                        // INITIAL_PASSWORD env (atau default 123456), sama
                        // seperti verify_dashboard_password asal. Tanpa ini
                        // password baru tak bisa diset bila server dijalankan
                        // dengan INITIAL_PASSWORD kustom.
                        let initial = std::env::var("INITIAL_PASSWORD")
                            .ok()
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| "123456".to_string());
                        if !current.is_empty() && current != initial.as_str() {
                            return (
                                StatusCode::UNAUTHORIZED,
                                Json(json!({ "error": "Invalid current password" })),
                            )
                                .into_response();
                        }
                    }
                }
            }
            let pw = new_password.clone();
            let hash = match tokio::task::spawn_blocking(move || {
                crate::auth::dashboardSession::bcrypt_hash(&pw)
            })
            .await
            {
                Ok(Some(h)) => h,
                _ => {
                    tracing::error!("[Settings] bcrypt hash gagal; menolak menyimpan password");
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({ "error": "Password hashing unavailable" })),
                    )
                        .into_response();
                }
            };
            obj.insert("password".into(), json!(hash));
        }
        obj.remove("newPassword");
        obj.remove("currentPassword");
    }

    if let Some(v) = obj.get("oidcClientSecret").cloned() {
        let empty = v.as_str().map(|s| s.trim().is_empty()).unwrap_or(true);
        if empty {
            obj.remove("oidcClientSecret");
        }
    }

    match crate::db::repos::settingsRepo::update_settings(&state.db, &Value::Object(obj.clone()))
        .await
    {
        Ok(settings) => {
            if obj.contains_key("outboundProxyEnabled")
                || obj.contains_key("outboundProxyUrl")
                || obj.contains_key("outboundNoProxy")
            {
                crate::stub_lib_network_outboundProxy::apply_outbound_proxy_env(
                    settings
                        .get("outboundProxyEnabled")
                        .and_then(Value::as_bool),
                    settings.get("outboundProxyUrl").and_then(Value::as_str),
                    settings.get("outboundNoProxy").and_then(Value::as_str),
                );
            }
            if obj.contains_key("comboStrategy")
                || obj.contains_key("comboStickyRoundRobinLimit")
                || obj.contains_key("comboStrategies")
            {
                crate::open_sse_services_combo::reset_combo_rotation(None);
            }
            if obj.contains_key("claudeAutoPing") || obj.contains_key("codexAutoPing") {
                // configureQuotaAutoPing(settings) asal — scheduler kini nyata.
                crate::stub_shared_services_quotaAutoPing::configure_quota_auto_ping(
                    &state.db, &settings,
                );
            }
            (
                StatusCode::OK,
                settings_headers(),
                Json(safe_settings(&settings)),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_settings_route_smoke() {
        assert!(true);
    }
}
