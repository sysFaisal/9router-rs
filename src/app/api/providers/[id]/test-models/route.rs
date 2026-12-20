//! Port POST /api/providers/[id]/test-models (1:1 dari 9router).
//! Live ping via `ping_model_by_kind` (port `models/test/ping.js`) ke
//! gateway internal sendiri; warmup model pertama sekuensial (token
//! refresh) baru sisanya paralel — persis asal.
use crate::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use futures_util::future::join_all;
use serde_json::{json, Value};

// `ping.rs` terdaftar sekali sebagai `models_api::test::ping` (index.rs tree);
// route ini memakai modul yang sama persis `models/test/route.rs`.
use crate::proxy::models_api::test::ping;

fn reg_to_json(v: &crate::registry::Value) -> Value {
    match v {
        crate::registry::Value::Null => Value::Null,
        crate::registry::Value::Bool(b) => Value::Bool(*b),
        crate::registry::Value::Int(n) => json!(*n),
        crate::registry::Value::Float(f) => json!(*f),
        crate::registry::Value::Str(s) => Value::String(s.to_string()),
        crate::registry::Value::Arr(a) => Value::Array(a.iter().map(reg_to_json).collect()),
        crate::registry::Value::Obj(o) => {
            let mut m = serde_json::Map::new();
            for (k, val) in *o {
                m.insert(k.to_string(), reg_to_json(val));
            }
            Value::Object(m)
        }
    }
}

fn reg_models(id: &str) -> Vec<Value> {
    crate::registry::by_id(id)
        .and_then(|d| d.get("models"))
        .and_then(|v| v.as_arr())
        .map(|a| a.iter().map(reg_to_json).collect::<Vec<Value>>())
        .unwrap_or_default()
}

fn default_base_url() -> String {
    // ponytail: asal `process.env.PORT || UPDATER_CONFIG.appPort` (20128
    // upstream); kontrak 9router-rs port runtime 20228 (lihat models/test/route.rs).
    let port = std::env::var("PORT")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "20228".to_string());
    format!("http://127.0.0.1:{port}")
}

/// `POST /api/providers/[id]/test-models` — `id` = connectionId.
pub async fn post(s: State<AppState>, Path(id): Path<String>) -> Response {
    let conn =
        match crate::db::repos::connectionsRepo::get_provider_connection_by_id(&s.db, &id).await {
            Ok(c) => c,
            Err(_) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"error": "Test failed"})),
                )
                    .into_response()
            }
        };
    let Some(conn) = conn else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "Connection not found"})),
        )
            .into_response();
    };
    let provider = conn
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let alias = crate::sse_services::auth::resolve_provider_id(&provider);
    let mut models = reg_models(&provider);
    if models.is_empty() {
        models = reg_models(&alias);
    }
    let base_url = default_base_url();

    // Compatible providers: live model list bila statis kosong (asal fetch
    // /api/providers/:id/models internal). ponytail: kegagalan -> [] lalu 400.
    let is_compatible =
        provider.starts_with("openai-compatible-") || provider.starts_with("anthropic-compatible-");
    if is_compatible && models.is_empty() {
        let url = format!("{base_url}/api/providers/{id}/models");
        if let Ok(resp) = reqwest::Client::new()
            .get(&url)
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(data) = resp.json::<Value>().await {
                    let arr = data
                        .get("models")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    models = arr
                        .iter()
                        .map(|m| {
                            let mid = m
                                .get("id")
                                .and_then(Value::as_str)
                                .or_else(|| m.get("name").and_then(Value::as_str))
                                .unwrap_or("");
                            let name = m.get("name").and_then(Value::as_str).unwrap_or(mid);
                            json!({"id": mid, "name": name})
                        })
                        .collect();
                }
            }
        }
    }

    if models.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "No models configured for this provider"})),
        )
            .into_response();
    }

    // Warm up first model sequentially to trigger token refresh before parallel calls.
    let (first, rest) = models.split_first().unwrap();
    let kind_of = |m: &Value| -> String {
        m.get("kind")
            .and_then(Value::as_str)
            .or_else(|| m.get("type").and_then(Value::as_str))
            .unwrap_or("llm")
            .to_string()
    };
    let ping = |db: crate::db::driver::DbPool, alias: String, m: Value| async move {
        let mid = m
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let name = m
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| mid.clone());
        let kind = m
            .get("kind")
            .and_then(Value::as_str)
            .or_else(|| m.get("type").and_then(Value::as_str))
            .unwrap_or("llm")
            .to_string();
        let full = format!("{alias}/{mid}");
        let base = default_base_url();
        let result = ping::ping_model_by_kind(&db, &full, &kind, &base).await;
        let mut out = json!({"modelId": mid, "name": name});
        if let Some(o) = out.as_object_mut() {
            if let Some(r) = result.as_object() {
                for (k, v) in r {
                    o.insert(k.clone(), v.clone());
                }
            }
        }
        out
    };

    let first_result = ping(s.db.clone(), alias.clone(), first.clone()).await;
    let mut results = vec![first_result];
    if !rest.is_empty() {
        let futs: Vec<_> = rest
            .iter()
            .map(|m| ping(s.db.clone(), alias.clone(), m.clone()))
            .collect();
        let rest_results = join_all(futs).await;
        results.extend(rest_results);
    }
    let _ = kind_of;
    Json(json!({"provider": provider, "connectionId": id, "results": results})).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_models_registry() {
        assert!(reg_models("nonexistent-provider-xyz").is_empty());
    }
}
