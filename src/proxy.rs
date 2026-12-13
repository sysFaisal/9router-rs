//! Fase 0 scaffold router. Later phases register real /api and /v1 handlers here.
//! ponytail: skeleton only -- no auth/gateway/OAuth; unimplemented routes return 501 JSON.

use std::path::Path;

use axum::{
    extract::Path as AxumPath,
    http::StatusCode,
    response::{IntoResponse, Json},
    routing::{any, get},
    Router,
};
use serde_json::json;
use tower_http::{
    cors::CorsLayer,
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};

use crate::AppState;

fn not_implemented(kind: &str, path: &str) -> impl IntoResponse {
    (
        StatusCode::NOT_IMPLEMENTED,
        Json(json!({
            "error": "not_implemented",
            "message": format!("{kind} endpoint '{path}' is not implemented yet (Fase 0 scaffold)"),
        })),
    )
}

async fn health() -> impl IntoResponse {
    Json(json!({ "status": "ok" }))
}

async fn spa_not_built() -> impl IntoResponse {
    (StatusCode::OK, "frontend belum di-build")
}

pub fn router(state: AppState) -> Router {
    // ponytail: static dir checked at startup; restart after `vite build` to serve dist/.
    let frontend: Router<AppState> = if Path::new("dist/index.html").exists() {
        Router::new().fallback_service(
            ServeDir::new("dist").fallback(ServeFile::new("dist/index.html")),
        )
    } else {
        Router::new().fallback(spa_not_built)
    };

    Router::new()
        .route("/api/health", get(health))
        .route(
            "/api/v1/{*path}",
            any(|AxumPath(path): AxumPath<String>| async move {
                not_implemented("api", &format!("/api/v1/{path}"))
            }),
        )
        .route(
            "/api/{*path}",
            any(|AxumPath(path): AxumPath<String>| async move {
                not_implemented("api", &format!("/api/{path}"))
            }),
        )
        .route(
            "/v1/{*path}",
            any(|AxumPath(path): AxumPath<String>| async move {
                not_implemented("gateway", &format!("/v1/{path}"))
            }),
        )
        .route("/v1", any(|| async { not_implemented("gateway", "/v1") }))
        // ponytail: permissive CORS is for local dev only in this scaffold.
        // Tighten origins before any non-local deployment.
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .merge(frontend)
        .with_state(state)
}
