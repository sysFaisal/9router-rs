//! Handler Axum port dari 9router `src/app/api/auth/saml/metadata/route.js`.
//! GET /api/auth/saml/metadata — SP metadata XML.
//!
//! Coordinator wiring: daftarkan `get(...)` di `src/proxy.rs`.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;

use crate::auth::saml;

use super::super::{request_origin, SettingsStore};

/// GET /api/auth/saml/metadata
pub async fn get<S: SettingsStore>(
    State(store): State<S>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let settings = match store.get_settings().await {
        Ok(s) => s,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                [(axum::http::header::CONTENT_TYPE, "application/xml")],
                format!("<?xml version=\"1.0\"?><Error>{e}</Error>"),
            )
                .into_response()
        }
    };
    let origin = request_origin(&headers, "");
    let metadata_xml = saml::generate_saml_metadata(&origin, &settings);
    (
        StatusCode::OK,
        [
            (axum::http::header::CONTENT_TYPE, "application/xml"),
            (axum::http::header::CACHE_CONTROL, "no-cache"),
        ],
        metadata_xml,
    )
        .into_response()
}
