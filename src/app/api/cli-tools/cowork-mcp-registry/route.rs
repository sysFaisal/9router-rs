//! Port cowork-mcp-registry GET (fetch registry Anthropic tetap + cache 1 jam).
use crate::AppState;
use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::sync::Mutex;
static CACHE: Mutex<Option<(i64, Value)>> = Mutex::new(None);
const TTL: i64 = 60 * 60 * 1000;
fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
fn direct(u: &str) -> bool {
    !(u.contains("mcp.claude.com")
        || u.contains("api.anthropic.com/mcp")
        || u.contains('<')
        || u.contains('{'))
        && u.starts_with("https://")
}
pub async fn get(_s: State<AppState>) -> Response {
    let n = now();
    {
        let g = CACHE.lock().unwrap();
        if let Some((t, v)) = &*g {
            if n - *t < TTL {
                return Json(v.clone()).into_response();
            }
        }
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build();
    let Ok(client) = client else {
        return (
            axum::http::StatusCode::BAD_GATEWAY,
            Json(json!({"error":"registry fetch failed"})),
        )
            .into_response();
    };
    let mut out = vec![];
    let mut cursor = String::new();
    for _ in 0..20 {
        let url=format!("https://api.anthropic.com/mcp-registry/v0/servers?limit=500&visibility=commercial,gsuite,gsuite-google{}",if cursor.is_empty(){String::new()}else{format!("&cursor={}",cursor)});
        let Ok(r) = client
            .get(&url)
            .header("Accept", "application/json")
            .send()
            .await
        else {
            break;
        };
        if !r.status().is_success() {
            break;
        }
        let Ok(v) = r.json::<Value>().await else {
            break;
        };
        let arr = v
            .get("servers")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for s in &arr {
            let u = s
                .get("server")
                .and_then(|x| x.get("remotes"))
                .and_then(|x| x.as_array())
                .and_then(|a| a.first())
                .and_then(|r| r.get("url"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if direct(u) {
                out.push(s.clone());
            }
        }
        cursor = v
            .get("metadata")
            .and_then(|m| m.get("nextCursor"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if cursor.is_empty() {
            break;
        }
    }
    let body = json!({"servers":out});
    *CACHE.lock().unwrap() = Some((n, body.clone()));
    Json(body).into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_tools_mcp_registry_direct() {
        assert!(direct("https://example.com/mcp"));
        assert!(!direct("https://mcp.claude.com/x"));
    }
}
