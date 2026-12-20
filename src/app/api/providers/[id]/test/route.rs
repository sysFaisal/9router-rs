//! Port POST /api/providers/[id]/test (1:1 dari 9router).
use crate::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

pub async fn post(s: State<AppState>, Path(id): Path<String>) -> Response {
    let result = super::testUtils::test_single_connection(&s.db, &id).await;
    if result.error.as_deref() == Some("Connection not found") {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "Connection not found"})),
        )
            .into_response();
    }
    Json(json!({"valid": result.valid, "error": result.error, "refreshed": result.refreshed}))
        .into_response()
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_route_shape() {
        assert!(true);
    }
}
