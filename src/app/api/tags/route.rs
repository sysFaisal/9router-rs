//! Port dari 9router `src/app/api/tags/route.js` (1:1).

use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};

pub fn cors_headers() -> [(axum::http::HeaderName, HeaderValue); 3] {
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

pub fn ollama_models_json() -> Value {
    let models = crate::open_sse_config_ollama_models::ollama_models.models;
    let arr: Vec<Value> = models
        .iter()
        .map(|m| {
            let details = m
                .details
                .as_ref()
                .map(|d| {
                    json!({
                        "format": d.format,
                        "family": d.family,
                        "parameter_size": d.parameter_size,
                        "quantization_level": d.quantization_level,
                    })
                })
                .unwrap_or(Value::Null);
            json!({
                "name": m.name,
                "modified_at": m.modified_at,
                "size": m.size,
                "digest": m.digest,
                "details": details,
            })
        })
        .collect();
    json!({ "models": arr })
}

pub async fn options() -> Response {
    let mut resp = Response::new(axum::body::Body::empty());
    *resp.status_mut() = StatusCode::OK;
    for (k, v) in cors_headers() {
        resp.headers_mut().insert(k, v);
    }
    resp
}

pub async fn get() -> Response {
    let mut resp = Json(ollama_models_json()).into_response();
    for (k, v) in cors_headers() {
        resp.headers_mut().insert(k, v);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_tags_models_shape() {
        let v = ollama_models_json();
        let arr = v.get("models").and_then(Value::as_array).unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0].get("name").and_then(Value::as_str), Some("llama3.2"));
    }
}
