//! Port dari 9router `src/app/api/proxy-pools/netlify-deploy/route.js`
//! (`POST /api/proxy-pools/netlify-deploy`).
//!
//! ponytail: SHA-1/SHA-256 dan zip relay memakai helper Rust yang sudah ada
//! (`crate::stub_lib_network_netlifyRelay`, SHA-1 lokal FIPS 180-1 di sana) —
//! tidak ada crate baru.

use axum::{
    body::Bytes,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashSet;

fn sanitize_site_name(raw: Option<&Value>) -> String {
    let fallback = || format!("relay-{}", chrono::Utc::now().timestamp_millis());
    let Some(s) = raw.and_then(Value::as_str) else {
        return fallback();
    };
    let lowered = s.trim().to_lowercase();
    if lowered.is_empty() {
        return fallback();
    }
    // Netlify site names become subdomains: lowercase alphanumerics + hyphens.
    let mut cleaned: String = String::new();
    let mut prev_dash = true; // strip leading dashes (regex ^-)
    for c in lowered.chars() {
        let ch = if c.is_ascii_alphanumeric() || c == '-' {
            c
        } else {
            '-'
        };
        if ch == '-' && prev_dash {
            continue;
        }
        prev_dash = ch == '-';
        cleaned.push(ch);
    }
    while cleaned.ends_with('-') {
        cleaned.pop();
    }
    if cleaned.is_empty() {
        fallback()
    } else {
        cleaned
    }
}

fn parse_error_body(data: &Value, fallback: &str) -> String {
    let msg = data.get("message").and_then(Value::as_str).unwrap_or("");
    if !msg.is_empty() {
        return msg.to_string();
    }
    let err = data.get("error").and_then(Value::as_str).unwrap_or("");
    if !err.is_empty() {
        return err.to_string();
    }
    fallback.to_string()
}

/// `POST /api/proxy-pools/netlify-deploy`
pub async fn post(State(state): State<crate::AppState>, body: Bytes) -> Response {
    let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let netlify_token = parsed
        .get("netlifyToken")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let site_name =
        sanitize_site_name(parsed.get("projectName").or_else(|| parsed.get("siteName")));

    if netlify_token.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Netlify API token is required" })),
        )
            .into_response();
    }

    use crate::stub_lib_network_netlifyRelay::{NETLIFY_API, NETLIFY_FUNCTION_NAME};
    let client = reqwest::Client::new();
    let base_headers = crate::stub_lib_network_netlifyRelay::netlify_headers(&netlify_token);

    // 1. Create site
    let mut site_req = client.post(format!("{NETLIFY_API}/sites"));
    for (k, v) in &base_headers {
        site_req = site_req.header(k.as_str(), v.as_str());
    }
    site_req = site_req
        .header("content-type", "application/json")
        .json(&json!({ "name": site_name }));

    let site_res = match site_req.send().await {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    };

    if !site_res.status().is_success() {
        let status = site_res.status();
        let data: Value = site_res.json().await.unwrap_or(json!({}));
        let message = parse_error_body(&data, "Failed to create Netlify site");
        let (out_status, hint) = if status.as_u16() == 422 {
            (
                StatusCode::CONFLICT,
                format!(" Site name \"{site_name}\" is taken — choose a different name."),
            )
        } else {
            (status, String::new())
        };
        return (
            out_status,
            Json(json!({ "error": format!("{message}.{hint}") })),
        )
            .into_response();
    }

    let site: Value = site_res.json().await.unwrap_or(Value::Null);
    let site_id = site
        .get("id")
        .or_else(|| site.get("site_id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let site_url = site
        .get("ssl_url")
        .or_else(|| site.get("url"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if site_id.is_empty() || site_url.is_empty() {
        return (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": "Netlify site created but no site URL returned" })),
        )
            .into_response();
    }

    // 2. Digest deploy: index.html (SHA1) + relay function bundle (SHA256).
    let relay = crate::stub_lib_network_netlifyRelay::build_relay_function_zip();
    let index = crate::stub_lib_network_netlifyRelay::build_index_file();

    let mut deploy_req = client.post(format!("{NETLIFY_API}/sites/{site_id}/deploys"));
    for (k, v) in &base_headers {
        deploy_req = deploy_req.header(k.as_str(), v.as_str());
    }
    deploy_req = deploy_req
        .header("content-type", "application/json")
        .json(&json!({
            "files": { "/index.html": index.sha1 },
            "functions": { NETLIFY_FUNCTION_NAME: relay.sha256 },
        }));

    let deploy_res = match deploy_req.send().await {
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
        let data: Value = deploy_res.json().await.unwrap_or(json!({}));
        let message = parse_error_body(&data, "Failed to create Netlify deploy");
        return (status, Json(json!({ "error": message }))).into_response();
    }

    let deploy: Value = deploy_res.json().await.unwrap_or(Value::Null);
    let deploy_id = deploy
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if deploy_id.is_empty() {
        return (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": "Netlify deploy created but no deploy ID returned" })),
        )
            .into_response();
    }

    // 3. Upload only what Netlify asks for.
    let required_files: HashSet<String> = deploy
        .get("required")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let required_functions: HashSet<String> = deploy
        .get("required_functions")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    if required_files.contains(&index.sha1) {
        let mut req = client.put(format!(
            "{NETLIFY_API}/deploys/{deploy_id}/files/index.html"
        ));
        for (k, v) in &base_headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let file_res = req
            .header("content-type", "application/octet-stream")
            .body(index.content.clone())
            .send()
            .await;
        match file_res {
            Ok(r) if r.status().is_success() => {}
            Ok(r) => {
                let status = r.status();
                let data: Value = r.json().await.unwrap_or(json!({}));
                let message = parse_error_body(&data, "Failed to upload site file to Netlify");
                return (status, Json(json!({ "error": message }))).into_response();
            }
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": e.to_string() })),
                )
                    .into_response()
            }
        }
    }

    if required_functions.contains(&relay.sha256) {
        let mut req = client.put(format!(
            "{NETLIFY_API}/deploys/{deploy_id}/functions/{NETLIFY_FUNCTION_NAME}?runtime=js"
        ));
        for (k, v) in &base_headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let fn_res = req
            .header("content-type", "application/octet-stream")
            .body(relay.zip.clone())
            .send()
            .await;
        match fn_res {
            Ok(r) if r.status().is_success() => {}
            Ok(r) => {
                let status = r.status();
                let data: Value = r.json().await.unwrap_or(json!({}));
                let message = parse_error_body(&data, "Failed to upload relay function to Netlify");
                return (status, Json(json!({ "error": message }))).into_response();
            }
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": e.to_string() })),
                )
                    .into_response()
            }
        }
    }

    // 4. Poll until the deploy is live.
    if let Err(msg) = crate::stub_lib_network_netlifyRelay::poll_deploy_ready(
        &deploy_id,
        &netlify_token,
        120_000,
        3_000,
    )
    .await
    {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": msg })),
        )
            .into_response();
    }
    let relay_url = crate::stub_lib_network_netlifyRelay::build_relay_url(Some(&site_url));

    let pool_input = json!({
        "name": site_name,
        "proxyUrl": relay_url,
        "type": "netlify",
        "noProxy": "",
        "isActive": true,
        "strictProxy": false,
    });
    match crate::db::repos::proxyPoolsRepo::create_proxy_pool(&state.db, &pool_input).await {
        Ok(pool) => (
            StatusCode::CREATED,
            Json(json!({ "proxyPool": pool, "deployUrl": relay_url })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_site_name_matches_js_regex() {
        assert_eq!(sanitize_site_name(Some(&json!("My Site!!"))), "my-site");
        assert_eq!(sanitize_site_name(Some(&json!("--a--b--"))), "a-b");
        assert!(!sanitize_site_name(Some(&json!(""))).is_empty());
        assert!(!sanitize_site_name(None).is_empty());
    }
}
