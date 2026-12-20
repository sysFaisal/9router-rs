//! Port dari 9router `src/app/api/proxy-pools/cloudflare-deploy/route.js`
//! (`POST /api/proxy-pools/cloudflare-deploy`).

use axum::{
    body::Bytes,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

// Relay worker source code deployed to Cloudflare — persis asal.
const RELAY_WORKER_CODE: &str = r#"
export default {
  async fetch(request, env, ctx) {
    const target = request.headers.get("x-relay-target");
    const relayPath = request.headers.get("x-relay-path") || "/";
    
    if (!target) {
      return new Response(JSON.stringify({ error: "Missing x-relay-target header" }), {
        status: 400,
        headers: { "content-type": "application/json" },
      });
    }

    const targetUrl = target.replace(/\/$/, "") + relayPath;
    const newRequestInit = {
      method: request.method,
      headers: new Headers(request.headers),
    };

    if (request.method !== "GET" && request.method !== "HEAD") {
      newRequestInit.body = request.body;
      newRequestInit.duplex = "half";
    }

    newRequestInit.headers.delete("x-relay-target");
    newRequestInit.headers.delete("x-relay-path");
    newRequestInit.headers.delete("host");

    try {
      const response = await fetch(targetUrl, newRequestInit);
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
  },
};
"#;

/// `POST /api/proxy-pools/cloudflare-deploy`
pub async fn post(State(state): State<crate::AppState>, body: Bytes) -> Response {
    let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let account_id = parsed
        .get("accountId")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let api_token = parsed
        .get("apiToken")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let project_name = parsed
        .get("projectName")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("relay-{}", chrono::Utc::now().timestamp_millis()));

    if account_id.is_empty() || api_token.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Cloudflare Account ID and API Token are required" })),
        )
            .into_response();
    }

    let worker_script_url = format!(
        "https://api.cloudflare.com/client/v4/accounts/{account_id}/workers/scripts/{project_name}"
    );

    let upload = crate::stub_lib_cloudflare_worker_upload::build_cloudflare_worker_upload_request(
        "index.js",
        RELAY_WORKER_CODE,
        &[],
        &json!({
            "compatibility_date": "2024-03-20",
            "observability": { "enabled": true },
        }),
    );

    let client = reqwest::Client::new();
    let upload_res = match client
        .put(&worker_script_url)
        .header("authorization", format!("Bearer {api_token}"))
        .header("content-type", &upload.content_type)
        .body(upload.body)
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

    if !upload_res.status().is_success() {
        let status = upload_res.status();
        let err: Value = upload_res.json().await.unwrap_or(json!({}));
        tracing::error!("Cloudflare upload error: {err}");
        let message = err
            .get("errors")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("Failed to upload Worker to Cloudflare")
            .to_string();
        return (status, Json(json!({ "error": message }))).into_response();
    }

    let enable_res = client
        .post(format!("{worker_script_url}/subdomain"))
        .header("authorization", format!("Bearer {api_token}"))
        .header("content-type", "application/json")
        .json(&json!({ "enabled": true }))
        .send()
        .await;
    if let Ok(resp) = enable_res {
        if !resp.status().is_success() {
            let err: Value = resp.json().await.unwrap_or(json!({}));
            tracing::error!("Cloudflare subdomain enable error: {err}");
            // We don't fail completely here, just continue — persis asal.
        }
    }

    let mut deploy_url = String::new();
    if let Ok(subdomain_res) = client
        .get(format!(
            "https://api.cloudflare.com/client/v4/accounts/{account_id}/workers/subdomain"
        ))
        .header("authorization", format!("Bearer {api_token}"))
        .header("content-type", "application/json")
        .send()
        .await
    {
        if subdomain_res.status().is_success() {
            let data: Value = subdomain_res.json().await.unwrap_or(Value::Null);
            if let Some(sub) = data
                .get("result")
                .and_then(|r| r.get("subdomain"))
                .and_then(Value::as_str)
            {
                deploy_url = format!("https://{project_name}.{sub}.workers.dev");
            }
        }
    }

    if deploy_url.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": "Worker deployed but failed to retrieve workers.dev subdomain. Make sure you have setup a workers.dev subdomain in Cloudflare Dashboard."
            })),
        )
            .into_response();
    }

    let pool_input = json!({
        "name": project_name,
        "proxyUrl": deploy_url,
        "type": "cloudflare",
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
