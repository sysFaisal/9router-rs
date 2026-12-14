//! POST /api/version/shutdown — memicu graceful shutdown proses lewat
//! channel oneshot main.rs (`trigger_graceful_shutdown`), jalur yang
//! sama dengan ctrl-c/SIGTERM. Respons 200 dikirim sebelum proses berhenti.

use axum::response::IntoResponse;
use axum::Json;
use serde_json::json;

/// POST /api/version/shutdown
pub async fn post() -> impl IntoResponse {
    crate::trigger_graceful_shutdown();
    Json(json!({ "ok": true }))
}
