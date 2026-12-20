//! Port dari 9router `src/app/api/models/catalog-sync/route.js`
//! (`GET/POST /api/models/catalog-sync`).

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

fn catalog_file_path() -> std::path::PathBuf {
    crate::stub_lib_modelCatalog_sync::catalog_file()
}

/// `GET /api/models/catalog-sync`
pub async fn get(State(_state): State<crate::AppState>) -> Response {
    let state = crate::stub_lib_modelCatalog_sync::get_sync_state();
    let mut catalog: Value = Value::Null;
    let path = catalog_file_path();
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(parsed) = serde_json::from_str::<Value>(&text) {
            let models_count = parsed
                .get("models")
                .and_then(Value::as_object)
                .map(|m| m.len())
                .unwrap_or(0);
            let providers_count = parsed
                .get("providers")
                .and_then(Value::as_object)
                .map(|m| m.len())
                .unwrap_or(0);
            let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            catalog = json!({
                "syncedAt": parsed.get("syncedAt").cloned().unwrap_or(Value::Null),
                "models": models_count,
                "providers": providers_count,
                "bytes": bytes,
            });
        }
    }
    let mut out = state.as_object().cloned().unwrap_or_default();
    out.insert("catalog".into(), catalog);
    Json(Value::Object(out)).into_response()
}

/// `POST /api/models/catalog-sync`
pub async fn post(State(_state): State<crate::AppState>) -> Response {
    match crate::stub_lib_modelCatalog_sync::sync_model_catalog().await {
        Some(result) => Json(json!({ "success": true, "result": result })).into_response(),
        None => {
            let last_error = crate::stub_lib_modelCatalog_sync::get_sync_state()
                .get("lastError")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| "sync in progress".to_string());
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "error": last_error })),
            )
                .into_response()
        }
    }
}
