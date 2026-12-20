//! Port dari 9router `src/app/api/proxy-pools/[id]/test/route.js`
//! (`POST /api/proxy-pools/{id}/test`).
//!
//! ponytail: `testVercelRelay` asal memakai undici fetch langsung; di Rust
//! memakai reqwest dengan header relay yang sama dan timeout 10s.

use axum::{
    extract::{Path as AxumPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::time::Duration;

struct RelayTestResult {
    ok: bool,
    status: u16,
    status_text: Option<String>,
    error: Option<String>,
    elapsed_ms: u64,
}

async fn test_vercel_relay(relay_url: &str) -> RelayTestResult {
    let started = std::time::Instant::now();
    let result = reqwest::Client::new()
        .get(relay_url)
        .header("x-relay-target", "https://httpbin.org")
        .header("x-relay-path", "/get")
        .timeout(Duration::from_secs(10))
        .send()
        .await;
    match result {
        Ok(resp) => RelayTestResult {
            ok: resp.status().is_success(),
            status: resp.status().as_u16(),
            status_text: Some(resp.status().canonical_reason().unwrap_or("").to_string()),
            error: None,
            elapsed_ms: started.elapsed().as_millis() as u64,
        },
        Err(e) => RelayTestResult {
            ok: false,
            status: 500,
            status_text: None,
            error: Some(if e.is_timeout() {
                "Relay test timed out".to_string()
            } else {
                e.to_string()
            }),
            elapsed_ms: started.elapsed().as_millis() as u64,
        },
    }
}

/// `POST /api/proxy-pools/{id}/test`
pub async fn post(
    State(state): State<crate::AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let pool = match crate::db::repos::proxyPoolsRepo::get_proxy_pool_by_id(&state.db, &id).await {
        Ok(Some(p)) => p,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "Proxy pool not found" })),
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!("Error testing proxy pool: {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to test proxy pool" })),
            )
                .into_response();
        }
    };

    let proxy_url = pool
        .get("proxyUrl")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let pool_type = pool
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("http")
        .to_string();

    let (ok, status, status_text, error, elapsed_ms) = if matches!(
        pool_type.as_str(),
        "vercel" | "cloudflare" | "deno" | "netlify"
    ) {
        let r = test_vercel_relay(&proxy_url).await;
        (r.ok, r.status, r.status_text, r.error, r.elapsed_ms)
    } else {
        let r =
            crate::stub_lib_network_proxyTest::test_proxy_url(Some(&proxy_url), None, None).await;
        (r.ok, r.status, Some(r.status_text), r.error, r.elapsed_ms)
    };

    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let last_error = if ok {
        Value::Null
    } else {
        json!(error
            .clone()
            .unwrap_or_else(|| format!("Proxy test failed with status {status}")))
    };
    let _ = crate::db::repos::proxyPoolsRepo::update_proxy_pool(
        &state.db,
        &id,
        &json!({
            "testStatus": if ok { "active" } else { "error" },
            "lastTestedAt": now,
            "lastError": last_error,
            "isActive": ok,
        }),
    )
    .await;

    Json(json!({
        "ok": ok,
        "status": status,
        "statusText": status_text.filter(|s| !s.is_empty()),
        "error": error,
        "elapsedMs": elapsed_ms,
        "testedAt": now,
    }))
    .into_response()
}
