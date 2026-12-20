//! Port dari 9router `src/app/api/proxy-pools/deno-deploy/route.js`
//! (`POST /api/proxy-pools/deno-deploy`).

use axum::{
    body::Bytes,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::time::Duration;

const DENO_V2_API: &str = "https://api.deno.com/v2";

const DENO_RELAY_CODE: &str = r#"Deno.serve(async (request) => {
  const target = request.headers.get("x-relay-target");
  const relayPath = request.headers.get("x-relay-path") || "/";

  if (!target) {
    return new Response(JSON.stringify({ error: "Missing x-relay-target header" }), {
      status: 400,
      headers: { "content-type": "application/json" },
    });
  }

  const targetUrl = target.replace(/\/$/, "") + relayPath;
  const newHeaders = new Headers(request.headers);
  newHeaders.delete("x-relay-target");
  newHeaders.delete("x-relay-path");
  newHeaders.delete("host");

  const init = {
    method: request.method,
    headers: newHeaders,
  };

  if (request.method !== "GET" && request.method !== "HEAD") {
    init.body = request.body;
    init.duplex = "half";
  }

  try {
    const response = await fetch(targetUrl, init);
    return new Response(response.body, {
      status: response.status,
      headers: response.headers,
    });
  } catch (error) {
    return new Response(JSON.stringify({ error: error.message }), {
      status: 502,
      headers: { "content-type": "application/json" },
    });
  }
});"#;

/// `POST /api/proxy-pools/deno-deploy`
pub async fn post(State(state): State<crate::AppState>, body: Bytes) -> Response {
    let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let deno_token = parsed
        .get("denoToken")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let org_domain = parsed
        .get("orgDomain")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let project_name = parsed
        .get("projectName")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("relay-{}", chrono::Utc::now().timestamp_millis()));

    if org_domain.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Organization domain is required" })),
        )
            .into_response();
    }
    if deno_token.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Deno Deploy API token is required" })),
        )
            .into_response();
    }

    let client = reqwest::Client::new();

    let create_app_res = match client
        .post(format!("{DENO_V2_API}/apps"))
        .header("authorization", format!("Bearer {deno_token}"))
        .header("content-type", "application/json")
        .json(&json!({
            "slug": project_name,
            "labels": { "custom.kind": "9router-relay" },
            "config": {
                "install": "deno install",
                "runtime": { "type": "dynamic", "entrypoint": "main.ts" },
            },
        }))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    };

    if !create_app_res.status().is_success() {
        let status = create_app_res.status();
        let text = create_app_res.text().await.unwrap_or_default();
        if status.as_u16() == 409 {
            return (
                StatusCode::CONFLICT,
                Json(json!({ "error": format!("App \"{project_name}\" already exists. Choose a different name.") })),
            )
                .into_response();
        }
        return (
            status,
            Json(
                json!({ "error": format!("Failed to create app ({}): {}", status.as_u16(), text) }),
            ),
        )
            .into_response();
    }

    let app: Value = create_app_res.json().await.unwrap_or(Value::Null);
    let app_id = app
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let deploy_res = match client
        .post(format!("{DENO_V2_API}/apps/{app_id}/deploy"))
        .header("authorization", format!("Bearer {deno_token}"))
        .header("content-type", "application/json")
        .json(&json!({
            "assets": {
                "main.ts": { "kind": "file", "content": DENO_RELAY_CODE, "encoding": "utf-8" },
            },
        }))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    };

    if !deploy_res.status().is_success() {
        let status = deploy_res.status();
        let text = deploy_res.text().await.unwrap_or_default();
        tracing::error!("Deno Deploy error: {} {}", status.as_u16(), text);
        let _ = client
            .delete(format!("{DENO_V2_API}/apps/{app_id}"))
            .header("authorization", format!("Bearer {deno_token}"))
            .send()
            .await;
        return (
            status,
            Json(json!({ "error": format!("Deploy failed ({}): {}", status.as_u16(), text) })),
        )
            .into_response();
    }

    let revision: Value = deploy_res.json().await.unwrap_or(Value::Null);
    let revision_id = revision
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut status = revision
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut attempts = 0;
    while status == "queued" || status == "building" {
        if attempts >= 30 {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Deploy timed out after 60 seconds" })),
            )
                .into_response();
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
        let status_res = match client
            .get(format!("{DENO_V2_API}/revisions/{revision_id}"))
            .header("authorization", format!("Bearer {deno_token}"))
            .send()
            .await
        {
            Ok(r) => r,
            Err(_) => break,
        };
        if !status_res.status().is_success() {
            break;
        }
        let status_data: Value = status_res.json().await.unwrap_or(Value::Null);
        status = status_data
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        attempts += 1;
    }

    if status != "succeeded" {
        let _ = client
            .delete(format!("{DENO_V2_API}/apps/{app_id}"))
            .header("authorization", format!("Bearer {deno_token}"))
            .send()
            .await;
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("Deploy failed with status: {status}") })),
        )
            .into_response();
    }

    let org_slug = org_domain.split('.').next().unwrap_or("");
    let deploy_url = format!("https://{project_name}.{org_slug}.deno.net");

    let pool_input = json!({
        "name": project_name,
        "proxyUrl": deploy_url,
        "type": "deno",
        "noProxy": "",
        "isActive": true,
        "strictProxy": false,
    });
    match crate::db::repos::proxyPoolsRepo::create_proxy_pool(&state.db, &pool_input).await {
        Ok(pool) => (
            StatusCode::CREATED,
            Json(json!({ "proxyPool": pool, "deployUrl": deploy_url })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}
