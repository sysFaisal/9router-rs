//! Port POST /api/providers/test-batch (1:1 dari 9router).
//! `testSingleConnection` terport penuh (testUtils.rs); auth-grouping identik asal memakai
//! registry crate-root sebagai sumber tabel FREE/OAUTH/APIKEY.
use crate::AppState;
use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

fn cat(id: &str) -> Option<&'static str> {
    crate::registry::by_id(id).and_then(|d| d.category())
}

fn auth_group(provider: &str, conn: Option<&Value>) -> String {
    if let Some(at) = conn.and_then(|c| c.get("authType")).and_then(Value::as_str) {
        if at == "oauth" {
            if cat(provider) == Some("freeTier") {
                return "free".into();
            }
            return "oauth".into();
        }
        return at.to_string();
    }
    match cat(provider) {
        Some("freeTier") => "free".into(),
        Some("oauth") => "oauth".into(),
        Some("apikey") => "apikey".into(),
        _ => {
            if provider.starts_with("openai-compatible-")
                || provider.starts_with("anthropic-compatible-")
            {
                "compatible".into()
            } else {
                "apikey".into()
            }
        }
    }
}

pub async fn post(s: State<AppState>, Json(b): Json<Value>) -> Response {
    let mode = b.get("mode").and_then(Value::as_str).unwrap_or("");
    if mode.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "mode is required"})),
        )
            .into_response();
    }
    let provider_id = b
        .get("providerId")
        .and_then(Value::as_str)
        .map(str::to_string);
    let all = match crate::db::repos::connectionsRepo::get_provider_connections(
        &s.db,
        &json!({"isActive": true}),
    )
    .await
    {
        Ok(c) => c,
        Err(_) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": "Batch test failed"})),
            )
                .into_response()
        }
    };
    let to_test: Vec<Value> = match mode {
        "provider" => match &provider_id {
            Some(pid) => all
                .iter()
                .filter(|c| c.get("provider").and_then(Value::as_str) == Some(pid.as_str()))
                .cloned()
                .collect(),
            None => vec![],
        },
        "oauth" | "free" | "apikey" => all
            .iter()
            .filter(|c| {
                auth_group(
                    c.get("provider").and_then(Value::as_str).unwrap_or(""),
                    Some(c),
                ) == mode
            })
            .cloned()
            .collect(),
        "compatible" => all
            .iter()
            .filter(|c| {
                let p = c.get("provider").and_then(Value::as_str).unwrap_or("");
                p.starts_with("openai-compatible-") || p.starts_with("anthropic-compatible-")
            })
            .cloned()
            .collect(),
        "all" => all.clone(),
        _ => {
            return (StatusCode::BAD_REQUEST, Json(json!({"error": "Invalid mode. Use: provider, oauth, free, apikey, compatible, all"}))).into_response();
        }
    };
    let tested_at = iso_now();
    if to_test.is_empty() {
        return Json(json!({"mode": mode, "providerId": provider_id, "results": [], "summary": {"total": 0, "passed": 0, "failed": 0}, "testedAt": tested_at})).into_response();
    }
    let mut results = Vec::new();
    for conn in &to_test {
        let cid = conn
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let provider = conn
            .get("provider")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let r = crate::proxy::providers_api::by_id::test::testUtils::test_single_connection(
            &s.db, &cid,
        )
        .await;
        let name = conn
            .get("name")
            .or_else(|| conn.get("email"))
            .or_else(|| conn.get("provider"))
            .cloned()
            .unwrap_or(Value::Null);
        let auth_type = conn
            .get("authType")
            .cloned()
            .unwrap_or(json!(auth_group(&provider, Some(conn))));
        results.push(json!({
            "provider": provider,
            "connectionId": cid,
            "connectionName": name,
            "authType": auth_type,
            "valid": r.valid,
            "latencyMs": r.latency_ms,
            "error": r.error,
            "diagnosis": r.diagnosis,
            "statusCode": r.status_code,
            "testedAt": r.tested_at.clone().unwrap_or_else(|| iso_now()),
        }));
    }
    let passed = results.iter().filter(|r| r["valid"] == json!(true)).count();
    let failed = results.len() - passed;
    Json(json!({
        "mode": mode,
        "providerId": provider_id,
        "results": results,
        "testedAt": tested_at,
        "summary": {"total": results.len(), "passed": passed, "failed": failed},
    }))
    .into_response()
}

fn iso_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_batch_grouping() {
        assert_eq!(auth_group("openai-compatible-x", None), "compatible");
        assert_eq!(
            auth_group("openai", Some(&json!({"authType": "apikey"}))),
            "apikey"
        );
    }
}
