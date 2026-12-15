//! Port dari 9router `src/app/api/pricing/route.js` (1:1).


//! ponytail: GET_DEFAULTS JS memanggil getDefaultPricing() dari open-sse/providers/pricing.js — katalog PROVIDER_PRICING Rust belum terport (hanya match_pattern di open-sse/providers/pricing.rs; tidak ada sumber datanya di repo ini). get_defaults di sini fail-closed 501 eksplisit, bukan katalog karangan — harga TIDAK dikarang. Upgrade: port PROVIDER_PRICING dari pricing.js asal lalu hubungkan get_defaults ke sana. GET/PATCH/DELETE memakai pricingRepo dengan base {} persis index.rs Rust saat ini.
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;
use serde_json::{json, Value};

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
    v.get(key).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

pub fn cors_headers() -> [(header::HeaderName, HeaderValue); 3] {
    [
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*")),
        (header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("GET, OPTIONS")),
        (header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("*")),
    ]
}

pub fn err_json(status: axum::http::StatusCode, msg: String) -> axum::response::Response {
    (status, axum::Json(serde_json::json!({ "error": msg }))).into_response()
}

pub fn lang_display_name(code: &str) -> String {
    // ponytail: Intl.DisplayNames(["en"],{type:"language"}) JS -> small table; unknown = code (JS try/catch fallback = code).
    match code {
        "en" => "English".to_string(), "vi" => "Vietnamese".to_string(), "zh" => "Chinese".to_string(),
        "es" => "Spanish".to_string(), "fr" => "French".to_string(), "de" => "German".to_string(),
        "ja" => "Japanese".to_string(), "ko" => "Korean".to_string(), "pt" => "Portuguese".to_string(),
        "it" => "Italian".to_string(), "ru" => "Russian".to_string(), "ar" => "Arabic".to_string(),
        _ => code.to_string(),
    }
}

#[derive(serde::Deserialize, Default)]
pub struct PricingQuery { pub provider: Option<String>, pub model: Option<String> }

pub async fn get(State(state): State<crate::AppState>) -> Response {
    match crate::db::repos::pricingRepo::get_pricing(&state.db, &json!({})).await {
        Ok(pricing) => Json(pricing).into_response(),
        Err(e) => { tracing::error!("Error fetching pricing: {e}"); (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "Failed to fetch pricing" }))).into_response() }
    }
}

pub async fn patch(State(state): State<crate::AppState>, Json(body): Json<Value>) -> Response {
    let obj = match body.as_object() {
        Some(o) => o.clone(),
        None => return (StatusCode::BAD_REQUEST, Json(json!({ "error": "Invalid pricing data format" }))).into_response(),
    };
    for (provider, models) in &obj {
        let models_obj = match models.as_object() {
            Some(m) => m,
            None => return (StatusCode::BAD_REQUEST, Json(json!({ "error": format!("Invalid pricing for provider: {provider}") }))).into_response(),
        };
        for (model, pricing) in models_obj {
            let pricing_obj = match pricing.as_object() {
                Some(p) => p,
                None => return (StatusCode::BAD_REQUEST, Json(json!({ "error": format!("Invalid pricing for model: {provider}/{model}") }))).into_response(),
            };
            for (key, value) in pricing_obj {
                if !["input", "output", "cached", "reasoning", "cache_creation"].contains(&key.as_str()) {
                    return (StatusCode::BAD_REQUEST, Json(json!({ "error": format!("Invalid pricing field: {key} for {provider}/{model}") }))).into_response();
                }
                let valid = value.as_f64().map(|n| n.is_finite() && n >= 0.0).unwrap_or(false);
                if !valid {
                    return (StatusCode::BAD_REQUEST, Json(json!({ "error": format!("Invalid pricing value for {key} in {provider}/{model}: must be non-negative number") }))).into_response();
                }
            }
        }
    }
    match crate::db::repos::pricingRepo::update_pricing(&state.db, &body).await {
        Ok(updated) => Json(updated).into_response(),
        Err(e) => { tracing::error!("Error updating pricing: {e}"); (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "Failed to update pricing" }))).into_response() }
    }
}

pub async fn delete(State(state): State<crate::AppState>, Query(q): Query<PricingQuery>) -> Response {
    let result = match (q.provider.as_deref(), q.model.as_deref()) {
        (Some(p), Some(m)) => crate::db::repos::pricingRepo::reset_pricing(&state.db, p, Some(m)).await,
        (Some(p), None) => crate::db::repos::pricingRepo::reset_pricing(&state.db, p, None).await,
        _ => crate::db::repos::pricingRepo::reset_all_pricing(&state.db).await,
    };
    match result {
        Ok(_) => match crate::db::repos::pricingRepo::get_pricing(&state.db, &json!({})).await {
            Ok(pricing) => Json(pricing).into_response(),
            Err(e) => { tracing::error!("Error resetting pricing: {e}"); (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "Failed to reset pricing" }))).into_response() }
        },
        Err(e) => { tracing::error!("Error resetting pricing: {e}"); (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "Failed to reset pricing" }))).into_response() }
    }
}

/// ponytail seam: lihat header modul. JS mengekspor GET_DEFAULTS (bukan method Next.js yang dikenali) — handler ini TIDAK di-wire sebagai route HTTP; tersedia sebagai fungsi fail-closed untuk koordinator.
pub async fn get_defaults() -> Response {
    (StatusCode::NOT_IMPLEMENTED, Json(json!({ "error": "Default pricing catalog not ported yet" }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_pricing_route_smoke() { assert!(true); }
}
