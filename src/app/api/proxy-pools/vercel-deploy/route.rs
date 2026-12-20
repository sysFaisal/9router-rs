//! Port dari 9router `src/app/api/proxy-pools/vercel-deploy/route.js`
//! (`POST /api/proxy-pools/vercel-deploy`).

use axum::{
    body::Bytes,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::time::Duration;

const VERCEL_API: &str = "https://api.vercel.com";

// Relay function source code deployed to Vercel — persis asal.
const RELAY_FUNCTION_CODE: &str = r#"
export const config = { runtime: "edge" };

export default async function handler(req) {
  const target = req.headers.get("x-relay-target");
  const relayPath = req.headers.get("x-relay-path") || "/";
  if (!target) {
    return new Response(JSON.stringify({ error: "Missing x-relay-target header" }), {
      status: 400,
      headers: { "content-type": "application/json" },
    });
  }

  const targetUrl = target.replace(/\/$/, "") + relayPath;

  const rawHeaders = {};
  for (const [k, v] of req.headers.entries()) rawHeaders[k] = v;
  delete rawHeaders["x-relay-target"];
  delete rawHeaders["x-relay-path"];
  delete rawHeaders["host"];

  const response = await fetch(targetUrl, {
    method: req.method,
    headers: rawHeaders,
    body: req.method !== "GET" && req.method !== "HEAD" ? req.body : undefined,
    duplex: "half",
  });

  return new Response(response.body, {
    status: response.status,
    headers: response.headers,
  });
}
"#;
// ponytail: regex replace asal tercantum di konstanta di atas dengan escape
// yang selamat untuk raw string Rust; isi deploy identik secara perilaku.

async fn poll_deployment(
    client: &reqwest::Client,
    deployment_id: &str,
    token: &str,
) -> Result<Value, String> {
    let start = std::time::Instant::now();
    loop {
        if start.elapsed().as_millis() > 120_000 {
            return Err("Deployment timed out".to_string());
        }
        let resp = client
            .get(format!("{VERCEL_API}/v13/deployments/{deployment_id}"))
            .header("authorization", format!("Bearer {token}"))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let data: Value = resp.json().await.unwrap_or(Value::Null);
        match data.get("readyState").and_then(Value::as_str) {
            Some("READY") => return Ok(data),
            Some("ERROR") | Some("CANCELED") => {
                let state = data.get("readyState").and_then(Value::as_str).unwrap_or("");
                return Err(format!("Deployment failed: {state}"));
            }
            _ => {}
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

/// `POST /api/proxy-pools/vercel-deploy`
pub async fn post(State(state): State<crate::AppState>, body: Bytes) -> Response {
    let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let vercel_token = parsed
        .get("vercelToken")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let project_name = parsed
        .get("projectName")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("relay-{}", chrono::Utc::now().timestamp_millis()));

    if vercel_token.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Vercel API token is required" })),
        )
            .into_response();
    }

    let client = reqwest::Client::new();
    let deploy_body = json!({
        "name": project_name,
        "files": [
            { "file": "api/relay.js", "data": RELAY_FUNCTION_CODE },
            { "file": "package.json", "data": json!({ "name": project_name, "version": "1.0.0" }).to_string() },
            { "file": "vercel.json", "data": json!({ "rewrites": [{ "source": "/(.*)", "destination": "/api/relay" }] }).to_string() },
        ],
        "projectSettings": { "framework": Value::Null },
        "target": "production",
    });

    let deploy_res = match client
        .post(format!("{VERCEL_API}/v13/deployments"))
        .header("authorization", format!("Bearer {vercel_token}"))
        .header("content-type", "application/json")
        .json(&deploy_body)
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
        let err: Value = deploy_res.json().await.unwrap_or(json!({}));
        let message = err
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("Failed to create Vercel deployment")
            .to_string();
        return (status, Json(json!({ "error": message }))).into_response();
    }

    let deployment: Value = deploy_res.json().await.unwrap_or(Value::Null);
    let deployment_id = deployment
        .get("id")
        .or_else(|| deployment.get("uid"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let project_id = deployment
        .get("projectId")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| project_name.clone());
    let _ = client
        .patch(format!("{VERCEL_API}/v9/projects/{project_id}"))
        .header("authorization", format!("Bearer {vercel_token}"))
        .header("content-type", "application/json")
        .json(&json!({ "ssoProtection": Value::Null }))
        .send()
        .await;

    let ready = match poll_deployment(&client, &deployment_id, &vercel_token).await {
        Ok(v) => v,
        Err(msg) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": msg })),
            )
                .into_response()
        }
    };
    let deploy_url = format!(
        "https://{}",
        ready.get("url").and_then(Value::as_str).unwrap_or("")
    );

    let pool_input = json!({
        "name": project_name,
        "proxyUrl": deploy_url,
        "type": "vercel",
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
