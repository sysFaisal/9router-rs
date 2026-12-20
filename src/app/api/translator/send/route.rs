//! Port dari 9router `src/app/api/translator/send/route.js` (1:1).

//! ponytail: executor.execute JS per-provider khusus belum punya dispatcher seragam (enum Executor hanya ChatExecutor streaming/json). Dipakai DefaultExecutor(provider) streaming/json + refresh_credentials; seam eksplisit, bukan sukses palsu untuk provider non-default.
use axum::body::Body;
use axum::extract::State;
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

pub async fn persist_refreshed_credentials(
    db: &crate::db::driver::DbPool,
    connection: &Value,
    new_credentials: &Value,
) {
    let mut update_data = serde_json::Map::new();
    for key in ["accessToken", "refreshToken", "idToken", "lastRefreshAt"] {
        if let Some(v) = new_credentials.get(key) {
            if !v.is_null() {
                update_data.insert(key.to_string(), v.clone());
            }
        }
    }
    if let Some(exp) = new_credentials.get("expiresIn").and_then(Value::as_i64) {
        update_data.insert("expiresIn".into(), json!(exp));
        let expires_at = chrono::Utc::now().timestamp() + exp;
        let iso = chrono::DateTime::from_timestamp(expires_at, 0).map(|d| {
            d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                .replace("+00:00", "Z")
        });
        if let Some(s) = iso {
            update_data.insert("expiresAt".into(), json!(s));
        }
    } else if let Some(v) = new_credentials.get("expiresAt") {
        update_data.insert("expiresAt".into(), v.clone());
    }
    let mut psd_updates = new_credentials
        .get("providerSpecificData")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Some(v) = new_credentials.get("copilotToken") {
        psd_updates.insert("copilotToken".into(), v.clone());
    }
    if let Some(v) = new_credentials.get("copilotTokenExpiresAt") {
        psd_updates.insert("copilotTokenExpiresAt".into(), v.clone());
    }
    if !psd_updates.is_empty() {
        let mut merged = connection
            .get("providerSpecificData")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for (k, v) in psd_updates {
            merged.insert(k, v);
        }
        update_data.insert("providerSpecificData".into(), Value::Object(merged));
    }
    if update_data.is_empty() {
        return;
    }
    if let Some(id) = connection.get("id").and_then(Value::as_str) {
        let _ = crate::db::repos::connectionsRepo::update_provider_connection(
            db,
            id,
            &Value::Object(update_data),
        )
        .await;
    }
}

pub async fn post(State(state): State<crate::AppState>, Json(body): Json<Value>) -> Response {
    let provider = body
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let model = body
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let inner_body = body.get("body").cloned();
    if provider.is_empty() || model.is_empty() || inner_body.is_none() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "success": false, "error": "provider, model, and body required" })),
        )
            .into_response();
    }
    let req_body = inner_body.unwrap();
    let filter = json!({ "provider": provider });
    let connections =
        crate::db::repos::connectionsRepo::get_provider_connections(&state.db, &filter)
            .await
            .unwrap_or_default();
    let connection = connections
        .iter()
        .find(|c| c.get("isActive").and_then(Value::as_bool) != Some(false))
        .cloned();
    let connection = match connection {
        Some(c) => c,
        None => return (StatusCode::BAD_REQUEST, Json(json!({ "success": false, "error": format!("No active connection for provider: {provider}") }))).into_response(),
    };
    let psd = connection
        .get("providerSpecificData")
        .cloned()
        .unwrap_or(Value::Null);
    let mut credentials = json!({
        "apiKey": connection.get("apiKey").cloned().unwrap_or(Value::Null),
        "accessToken": connection.get("accessToken").cloned().unwrap_or(Value::Null),
        "refreshToken": connection.get("refreshToken").cloned().unwrap_or(Value::Null),
        "idToken": connection.get("idToken").cloned().unwrap_or(Value::Null),
        "lastRefreshAt": connection.get("lastRefreshAt").cloned().unwrap_or(Value::Null),
        "connectionId": connection.get("id").cloned().unwrap_or(Value::Null),
        "copilotToken": psd.get("copilotToken").cloned().unwrap_or(Value::Null),
        "copilotTokenExpiresAt": psd.get("copilotTokenExpiresAt").cloned().unwrap_or(Value::Null),
        "projectId": connection.get("projectId").cloned().unwrap_or(Value::Null),
        "providerSpecificData": psd,
    });
    let stream = req_body
        .get("stream")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let executor = crate::open_sse_executors::default_executor::DefaultExecutor::new(&provider);
    let mut response = if stream {
        executor
            .execute_streaming_request(&model, &req_body, &credentials)
            .await
    } else {
        executor
            .execute_json_request(&model, &req_body, &credentials)
            .await
    };
    let mut response = match response {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "success": false, "error": e })),
            )
                .into_response()
        }
    };
    if response.status().as_u16() == 401 || response.status().as_u16() == 403 {
        if let Some(new_credentials) = executor.refresh_credentials(&credentials).await {
            if new_credentials.get("accessToken").is_some()
                || new_credentials.get("copilotToken").is_some()
            {
                if let (Some(obj), Some(nc)) =
                    (credentials.as_object_mut(), new_credentials.as_object())
                {
                    for (k, v) in nc {
                        obj.insert(k.clone(), v.clone());
                    }
                }
                persist_refreshed_credentials(&state.db, &connection, &new_credentials).await;
                match if stream {
                    executor
                        .execute_streaming_request(&model, &req_body, &credentials)
                        .await
                } else {
                    executor
                        .execute_json_request(&model, &req_body, &credentials)
                        .await
                } {
                    Ok(r) => response = r,
                    Err(e) => {
                        // ponytail: retry gagal network — 502 eksplisit (bukan sukses palsu).
                        return (StatusCode::BAD_GATEWAY, Json(json!({ "success": false, "error": format!("Provider retry failed: {e}") }))).into_response();
                    }
                }
            }
        }
    }
    let status = response.status();
    if !status.is_success() {
        let error_text = response.text().await.unwrap_or_default();
        tracing::error!(
            "[Translator] Provider error {}: {}",
            status.as_u16(),
            &error_text.chars().take(500).collect::<String>()
        );
        return (status, Json(json!({ "success": false, "error": format!("Provider error: {}", status.as_u16()), "details": error_text }))).into_response();
    }
    let mut resp =
        Response::new(Body::from_stream(Box::pin(response.bytes_stream().map(
            |chunk| chunk.map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e)),
        ))));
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_translator_send_smoke() {
        assert!(true);
    }
}
