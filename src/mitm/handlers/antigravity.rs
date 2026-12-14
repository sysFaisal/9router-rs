//! Port dari 9router `src/mitm/handlers/antigravity.js`.

use std::collections::HashMap;

use serde_json::Value;

use crate::stub_mitm_handlers_base::ResponseSink;
use crate::stub_mitm_logger::{err_msg, ResponseDumper};

/// Intercept Antigravity — forward body Gemini apa adanya ke `/v1/chat/completions`.
pub async fn intercept<S: ResponseSink>(
    req_url: &str,
    client_headers: &HashMap<String, String>,
    body_buffer: &[u8],
    mapped_model: &str,
    res: &mut S,
) {
    let is_stream = req_url.contains(":streamGenerateContent");
    let mut dumper: Option<ResponseDumper> = if crate::stub_mitm_config::is_dev() {
        crate::stub_mitm_logger::create_response_dumper(req_url, client_headers, "intercept-antigravity")
    } else {
        None
    };

    let run = async {
        let mut body: Value =
            serde_json::from_slice(body_buffer).map_err(|e| e.to_string())?;
        if body.get("model").is_some() {
            if let Some(obj) = body.as_object_mut() {
                obj.insert("model".to_string(), Value::String(mapped_model.to_string()));
            }
        }
        let router_res = crate::stub_mitm_handlers_base::fetch_router(
            &body,
            "/v1/chat/completions",
            client_headers,
        )
        .await?;
        let status = router_res.status().as_u16();
        let ct = router_res
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/json")
            .to_string();
        if let Some(d) = &mut dumper {
            let hdrs: HashMap<String, String> = router_res
                .headers()
                .iter()
                .filter_map(|(k, v)| v.to_str().ok().map(|s| (k.to_string(), s.to_string())))
                .collect();
            d.write_header(status, hdrs);
        }
        crate::stub_mitm_handlers_base::pipe_sse(status, &ct, router_res, res).await;
        Ok::<(), String>(())
    };

    if let Err(e) = run.await {
        err_msg(&format!("[antigravity] {e}"));
        if let Some(d) = &mut dumper {
            d.write_chunk(format!("\n[ERROR] {e}\n").as_bytes());
            d.end();
        }
        if is_stream {
            // SSE error chunk agar SDK tidak hang menunggu stream.
            if !res.headers_sent() {
                let mut h = HashMap::new();
                h.insert("Content-Type".to_string(), "text/event-stream".to_string());
                res.write_head(200, &h);
            }
            let payload = format!(
                "data: {}\r\n\r\n",
                serde_json::json!({ "error": { "message": e } })
            );
            res.end(payload.as_bytes());
        } else {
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
