//! Port dari 9router `src/mitm/handlers/copilot.js`.

use std::collections::HashMap;

use serde_json::Value;

use crate::stub_mitm_handlers_base::ResponseSink;
use crate::stub_mitm_logger::err_msg;

/// Copilot endpoint → 9Router path.
pub const URL_MAP: &[(&str, &str)] = &[
    ("/chat/completions", "/v1/chat/completions"),
    ("/v1/messages", "/v1/messages"),
    ("/responses", "/v1/responses"),
];

pub fn resolve_router_path(req_url: &str) -> &'static str {
    for (pattern, router_path) in URL_MAP {
        if req_url.contains(pattern) {
            return router_path;
        }
    }
    "/v1/chat/completions"
}

/// Intercept Copilot request — ganti model, forward ke endpoint 9Router cocok.
pub async fn intercept<S: ResponseSink>(
    req_url: &str,
    client_headers: &HashMap<String, String>,
    body_buffer: &[u8],
    mapped_model: &str,
    res: &mut S,
) {
    match intercept_inner(req_url, client_headers, body_buffer, mapped_model, res).await {
        Ok(()) => {}
        Err(e) => {
            err_msg(&format!("[copilot] {e}"));
            if !res.headers_sent() {
                let mut h = HashMap::new();
                h.insert("Content-Type".to_string(), "application/json".to_string());
                res.write_head(500, &h);
            }
            res.end(
                serde_json::json!({ "error": { "message": e, "type": "mitm_error" } })
                    .to_string()
                    .as_bytes(),
            );
        }
    }
}

async fn intercept_inner<S: ResponseSink>(
    req_url: &str,
    client_headers: &HashMap<String, String>,
    body_buffer: &[u8],
    mapped_model: &str,
    res: &mut S,
) -> Result<(), String> {
    let mut body: Value =
        serde_json::from_slice(body_buffer).map_err(|e| e.to_string())?;
    if let Some(obj) = body.as_object_mut() {
        obj.insert("model".to_string(), Value::String(mapped_model.to_string()));
    }
    let router_path = resolve_router_path(req_url);
    let router_res =
        crate::stub_mitm_handlers_base::fetch_router(&body, router_path, client_headers).await?;
    let status = router_res.status().as_u16();
    let ct = router_res
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/json")
        .to_string();
    crate::stub_mitm_handlers_base::pipe_sse(status, &ct, router_res, res).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_paths() {
        assert_eq!(resolve_router_path("/v1/messages"), "/v1/messages");
        assert_eq!(resolve_router_path("/responses"), "/v1/responses");
        assert_eq!(resolve_router_path("/other"), "/v1/chat/completions");
    }
}
