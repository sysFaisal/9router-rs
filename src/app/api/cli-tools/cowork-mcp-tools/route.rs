//! Port 1:1 dari 9router `cli-tools/cowork-mcp-tools/route.js`:
//! probe MCP server (initialize + notifications/initialized + tools/list).
//!
//! SSRF: caller non-lokal wajib lolos `assert_public_url` (lapis 1
//! ssrfGuard terport penuh); caller lokal (`is_local_request` dashboardGuard
//! terport) boleh menjangkau MCP server self-hosted — persis asal.
//! ponytail: asal memakai lapis 1 di sini (bukan Resolved/fetchPublic);
//! probe fetch di bawah redirect Policy::none-polos via reqwest — upgrade
//! ke `fetch_public` bila koordinator menghendaki lapis 3 di probe ini.
use crate::AppState;
use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};

const TIMEOUT_MS: u64 = 8000;

fn probe_headers() -> Vec<(String, String)> {
    vec![
        ("Content-Type".into(), "application/json".into()),
        (
            "Accept".into(),
            "application/json, text/event-stream".into(),
        ),
        ("MCP-Protocol-Version".into(), "2025-06-18".into()),
    ]
}

async fn mcp_post(
    client: &reqwest::Client,
    url: &str,
    headers: &[(String, String)],
    body: &Value,
) -> Result<reqwest::Response, String> {
    let mut req = client.post(url);
    for (k, v) in headers {
        req = req.header(k.as_str(), v.as_str());
    }
    req.body(serde_json::to_string(body).unwrap_or_default())
        .send()
        .await
        .map_err(|e| e.to_string())
}

fn parse_tools_list(text: &str, content_type: &str) -> Vec<Value> {
    let parsed: Option<Value> = if content_type.contains("text/event-stream") {
        let mut found = None;
        for line in text.split('\n') {
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            if let Ok(v) = serde_json::from_str::<Value>(data.trim()) {
                if v.get("result").is_some() {
                    found = Some(v);
                    break;
                }
            }
        }
        found
    } else {
        serde_json::from_str::<Value>(text).ok()
    };
    parsed
        .and_then(|p| {
            p.get("result")
                .and_then(|r| r.get("tools"))
                .and_then(Value::as_array)
                .cloned()
        })
        .unwrap_or_default()
}

async fn probe_mcp(url: &str) -> Value {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap_or_default();
    let headers = probe_headers();
    let init_body = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": { "name": "9router", "version": "1" }
        }
    });
    let init_res = match tokio::time::timeout(
        std::time::Duration::from_millis(TIMEOUT_MS),
        mcp_post(&client, url, &headers, &init_body),
    )
    .await
    {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => return json!({ "error": e, "tools": [] }),
        Err(_) => return json!({ "error": "timeout", "tools": [] }),
    };
    let status = init_res.status().as_u16();
    if status == 401 || status == 403 {
        return json!({ "requiresAuth": true, "tools": [] });
    }
    if !(200..300).contains(&status) {
        return json!({ "error": format!("init {status}"), "tools": [] });
    }
    let mut list_headers = headers.clone();
    if let Some(sid) = init_res
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
    {
        if !sid.is_empty() {
            list_headers.push(("Mcp-Session-Id".into(), sid.to_string()));
        }
    }
    let _ = init_res.text().await;
    let notif = json!({ "jsonrpc": "2.0", "method": "notifications/initialized", "params": {} });
    let _ = tokio::time::timeout(
        std::time::Duration::from_millis(TIMEOUT_MS),
        mcp_post(&client, url, &list_headers, &notif),
    )
    .await;
    let list_body = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} });
    let list_res = match tokio::time::timeout(
        std::time::Duration::from_millis(TIMEOUT_MS),
        mcp_post(&client, url, &list_headers, &list_body),
    )
    .await
    {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => return json!({ "error": e, "tools": [] }),
        Err(_) => return json!({ "error": "timeout", "tools": [] }),
    };
    let lstatus = list_res.status().as_u16();
    if lstatus == 401 || lstatus == 403 {
        return json!({ "requiresAuth": true, "tools": [] });
    }
    let ct = list_res
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let text = list_res.text().await.unwrap_or_default();
    let tools = parse_tools_list(&text, &ct)
        .iter()
        .map(|t| {
            json!({
                "name": t.get("name").and_then(Value::as_str).unwrap_or(""),
                "description": t.get("description").and_then(Value::as_str).unwrap_or("")
            })
        })
        .collect::<Vec<Value>>();
    json!({ "tools": tools })
}

pub async fn post(
    _s: State<AppState>,
    headers: axum::http::HeaderMap,
    Json(b): Json<Value>,
) -> Response {
    let url = b.get("url").and_then(Value::as_str).unwrap_or("");
    if url.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "url required" })),
        )
            .into_response();
    }
    // SSRF guard untuk caller remote; host lokal tetap boleh MCP self-hosted.
    if !crate::stub_dashboardGuard::is_local_request(&headers)
        && crate::stub_shared_utils_ssrfGuard::assert_public_url(url).is_err()
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "URL not allowed" })),
        )
            .into_response();
    }
    Json(probe_mcp(url).await).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_tools_and_sse() {
        let tools = parse_tools_list(r#"{"result":{"tools":[{"name":"a"}]}}"#, "application/json");
        assert_eq!(tools.len(), 1);
        let sse = parse_tools_list(
            "data: {\"result\":{\"tools\":[{\"name\":\"b\"}]}}\n",
            "text/event-stream",
        );
        assert_eq!(sse.len(), 1);
        assert_eq!(probe_headers().len(), 3);
    }
}
