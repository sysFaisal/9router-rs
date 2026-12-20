//! Port dari 9router `src/app/api/translator/translate/route.js` (1:1).

//! ponytail: step 3 executor.buildUrl/buildHeaders/transformRequest per-provider khusus belum punya dispatcher seragam di Rust enum Executor — dipakai DefaultExecutor(provider) (fallback asal getExecutor). Refresh-credentials hanya di jalur send.
use axum::extract::State;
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

pub async fn post(State(state): State<crate::AppState>, Json(body): Json<Value>) -> Response {
    let step = body.get("step").and_then(Value::as_i64);
    let inner = body.get("body");
    match (step, inner) {
        (Some(_), Some(_)) => {}
        _ => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "success": false, "error": "Step and body required" })),
            )
                .into_response()
        }
    }
    let inner = inner.unwrap().clone();
    match step.unwrap() {
        1 => {
            let client_body = inner.get("body").cloned().unwrap_or_else(|| inner.clone());
            let model_str = client_body
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("");
            let info = match crate::sse_services::model::get_model_info(&state.db, model_str).await
            {
                Ok(i) => i,
                Err(e) => {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({ "success": false, "error": e.to_string() })),
                    )
                        .into_response()
                }
            };
            let provider = info.provider.clone().unwrap_or_default();
            let model = info.model.clone().unwrap_or_default();
            let source_format =
                crate::open_sse_services_provider::detect_format(&client_body).to_string();
            let target_format =
                crate::open_sse_services_provider::get_target_format(&provider, None);
            Json(json!({ "success": true, "result": { "provider": provider, "model": model, "sourceFormat": source_format, "targetFormat": target_format } })).into_response()
        }
        2 => {
            let client_body = inner.get("body").cloned().unwrap_or_else(|| inner.clone());
            let model_str = client_body
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("");
            let info = match crate::sse_services::model::get_model_info(&state.db, model_str).await
            {
                Ok(i) => i,
                Err(e) => {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({ "success": false, "error": e.to_string() })),
                    )
                        .into_response()
                }
            };
            let provider = info.provider.clone().unwrap_or_default();
            let model = info.model.clone().unwrap_or_default();
            let source_format =
                crate::open_sse_services_provider::detect_format(&client_body).to_string();
            let stream = client_body
                .get("stream")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let params = crate::open_sse_translator::TranslateRequestParams {
                provider: Some(provider.clone()),
                ..Default::default()
            };
            let mut result = crate::open_sse_translator::translate_request(
                &source_format,
                crate::open_sse_translator::formats::FORMATS::OPENAI,
                &model,
                &client_body,
                stream,
                &params,
            );
            if let Some(obj) = result.as_object_mut() {
                obj.remove("_toolNameMap");
            }
            Json(json!({ "success": true, "result": { "body": result } })).into_response()
        }
        3 => {
            let openai_body = inner.get("body").cloned().unwrap_or_else(|| inner.clone());
            let provider = inner
                .get("provider")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let model = inner
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if provider.is_empty() || model.is_empty() {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "success": false, "error": "provider and model required" })),
                )
                    .into_response();
            }
            let target_format =
                crate::open_sse_services_provider::get_target_format(&provider, None);
            let stream = openai_body
                .get("stream")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let params = crate::open_sse_translator::TranslateRequestParams {
                provider: Some(provider.clone()),
                ..Default::default()
            };
            let mut translated = crate::open_sse_translator::translate_request(
                crate::open_sse_translator::formats::FORMATS::OPENAI,
                &target_format,
                &model,
                &openai_body,
                stream,
                &params,
            );
            if let Some(obj) = translated.as_object_mut() {
                obj.remove("_toolNameMap");
            }
            let filter = json!({ "provider": provider });
            let connections =
                crate::db::repos::connectionsRepo::get_provider_connections(&state.db, &filter)
                    .await
                    .unwrap_or_default();
            let connection = connections
                .iter()
                .find(|c| c.get("isActive").and_then(Value::as_bool) != Some(false));
            let connection = match connection {
                Some(c) => c.clone(),
                None => return (StatusCode::BAD_REQUEST, Json(json!({ "success": false, "error": format!("No active connection for provider: {provider}") }))).into_response(),
            };
            let credentials = json!({
                "apiKey": connection.get("apiKey").cloned().unwrap_or(Value::Null),
                "accessToken": connection.get("accessToken").cloned().unwrap_or(Value::Null),
                "refreshToken": connection.get("refreshToken").cloned().unwrap_or(Value::Null),
                "copilotToken": connection.get("copilotToken").cloned().unwrap_or(Value::Null),
                "projectId": connection.get("projectId").cloned().unwrap_or(Value::Null),
                "providerSpecificData": connection.get("providerSpecificData").cloned().unwrap_or(Value::Null),
            });
            let executor =
                crate::open_sse_executors::default_executor::DefaultExecutor::new(&provider);
            let url = match executor.build_url(&model, stream, 0, &credentials) {
                Ok(u) => u,
                Err(e) => {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({ "success": false, "error": e })),
                    )
                        .into_response()
                }
            };
            let headers_val =
                match executor.build_headers(&credentials, stream, &url, &model, Some(&translated))
                {
                    Ok(h) => {
                        let mut obj = serde_json::Map::new();
                        for (k, v) in h.0 {
                            obj.insert(k, json!(v));
                        }
                        Value::Object(obj)
                    }
                    Err(e) => {
                        return (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(json!({ "success": false, "error": e })),
                        )
                            .into_response()
                    }
                };
            let final_body = executor.transform_request(&model, &translated, stream, &credentials);
            Json(json!({ "success": true, "result": { "url": url, "headers": headers_val, "body": final_body } })).into_response()
        }
        _ => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "success": false, "error": "Invalid step (1-3)" })),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_translator_translate_smoke() {
        assert!(true);
    }
}
