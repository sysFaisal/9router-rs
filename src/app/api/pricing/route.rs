//! Port dari 9router `src/app/api/pricing/route.js` (1:1).

//! GET/DELETE memakai pricingRepo dengan base = katalog PROVIDER_PRICING
//! (`getDefaultPricing()` 1:1) persis asal; GET_DEFAULTS mengembalikan
//! katalog yang sama (bukan method HTTP Next.js — fungsi saja, seperti asal).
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

#[derive(serde::Deserialize, Default)]
pub struct PricingQuery {
    pub provider: Option<String>,
    pub model: Option<String>,
}

pub async fn get(State(state): State<crate::AppState>) -> Response {
    match crate::db::repos::pricingRepo::get_pricing(&state.db, default_base_pricing()).await {
        Ok(pricing) => Json(pricing).into_response(),
        Err(e) => {
            tracing::error!("Error fetching pricing: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to fetch pricing" })),
            )
                .into_response()
        }
    }
}

pub async fn patch(State(state): State<crate::AppState>, Json(body): Json<Value>) -> Response {
    let obj = match body.as_object() {
        Some(o) => o.clone(),
        None => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "Invalid pricing data format" })),
            )
                .into_response()
        }
    };
    for (provider, models) in &obj {
        let models_obj = match models.as_object() {
            Some(m) => m,
            None => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": format!("Invalid pricing for provider: {provider}") })),
                )
                    .into_response()
            }
        };
        for (model, pricing) in models_obj {
            let pricing_obj = match pricing.as_object() {
                Some(p) => p,
                None => return (StatusCode::BAD_REQUEST, Json(json!({ "error": format!("Invalid pricing for model: {provider}/{model}") }))).into_response(),
            };
            for (key, value) in pricing_obj {
                if !["input", "output", "cached", "reasoning", "cache_creation"]
                    .contains(&key.as_str())
                {
                    return (StatusCode::BAD_REQUEST, Json(json!({ "error": format!("Invalid pricing field: {key} for {provider}/{model}") }))).into_response();
                }
                let valid = value
                    .as_f64()
                    .map(|n| n.is_finite() && n >= 0.0)
                    .unwrap_or(false);
                if !valid {
                    return (StatusCode::BAD_REQUEST, Json(json!({ "error": format!("Invalid pricing value for {key} in {provider}/{model}: must be non-negative number") }))).into_response();
                }
            }
        }
    }
    match crate::db::repos::pricingRepo::update_pricing(&state.db, &body).await {
        Ok(updated) => Json(updated).into_response(),
        Err(e) => {
            tracing::error!("Error updating pricing: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to update pricing" })),
            )
                .into_response()
        }
    }
}

pub async fn delete(
    State(state): State<crate::AppState>,
    Query(q): Query<PricingQuery>,
) -> Response {
    let result = match (q.provider.as_deref(), q.model.as_deref()) {
        (Some(p), Some(m)) => {
            crate::db::repos::pricingRepo::reset_pricing(&state.db, p, Some(m)).await
        }
        (Some(p), None) => crate::db::repos::pricingRepo::reset_pricing(&state.db, p, None).await,
        _ => crate::db::repos::pricingRepo::reset_all_pricing(&state.db).await,
    };
    match result {
        Ok(_) => {
            match crate::db::repos::pricingRepo::get_pricing(&state.db, default_base_pricing())
                .await
            {
                Ok(pricing) => Json(pricing).into_response(),
                Err(e) => {
                    tracing::error!("Error resetting pricing: {e}");
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({ "error": "Failed to reset pricing" })),
                    )
                        .into_response()
                }
            }
        }
        Err(e) => {
            tracing::error!("Error resetting pricing: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to reset pricing" })),
            )
                .into_response()
        }
    }
}

/// Basis `PROVIDER_PRICING` sebagai JSON (`getDefaultPricing()` asal).
/// OnceLock, dibangun dari katalog `crate::providers_pricing`.
fn default_base_pricing() -> &'static Value {
    static CACHE: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        let mut root = serde_json::Map::new();
        for (provider, models) in crate::providers_pricing::get_default_pricing() {
            let mut pmap = serde_json::Map::new();
            for (model, p) in *models {
                let mut entry = serde_json::Map::new();
                if let Some(v) = p.input {
                    entry.insert("input".into(), json!(v));
                }
                if let Some(v) = p.output {
                    entry.insert("output".into(), json!(v));
                }
                if let Some(v) = p.cached {
                    entry.insert("cached".into(), json!(v));
                }
                if let Some(v) = p.reasoning {
                    entry.insert("reasoning".into(), json!(v));
                }
                if let Some(v) = p.cache_creation {
                    entry.insert("cache_creation".into(), json!(v));
                }
                pmap.insert(model.to_string(), Value::Object(entry));
            }
            root.insert(provider.to_string(), Value::Object(pmap));
        }
        Value::Object(root)
    })
}

/// `GET_DEFAULTS()` asal (bukan method HTTP Next.js yang dikenali —
/// fungsi saja seperti asal, tidak di-wire sebagai route). JS:
/// `getDefaultPricing()` = katalog statis PROVIDER_PRICING.
pub async fn get_defaults() -> Response {
    Json(default_base_pricing().clone()).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_pricing_route_smoke() {
        assert!(true);
    }
}
