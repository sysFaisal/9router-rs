//! Port 1:1 dari 9router `src/lib/cloudflare-worker-upload.js` (39 baris).
//!
//! Mapping nama: `buildCloudflareWorkerUploadRequest -> build_cloudflare_worker_upload_request`.
//! `Buffer.from(parts.join(""))` asal -> `Vec<u8>` (semua bagian ASCII/UTF-8 sama persis).
//! Boundary memakai sumber sama: `----9routerBoundary<NowMs><random hex>`.

use uuid::Uuid;

pub struct CloudflareWorkerUploadRequest {
    pub body: Vec<u8>,
    pub content_type: String,
}

pub fn build_cloudflare_worker_upload_request(
    script_name: &str,
    script_content: &str,
    bindings: &[serde_json::Value],
    metadata: &serde_json::Value,
) -> CloudflareWorkerUploadRequest {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let boundary = format!(
        "----9routerBoundary{}{}",
        now_ms,
        Uuid::new_v4().simple().to_string().chars().skip(8).take(8).collect::<String>()
    );
    let crlf = "\r\n";

    let mut meta = serde_json::Map::new();
    meta.insert("main_module".to_string(), serde_json::Value::String(script_name.to_string()));
    meta.insert(
        "bindings".to_string(),
        serde_json::Value::Array(bindings.to_vec()),
    );
    if let serde_json::Value::Object(m) = metadata {
        for (k, v) in m {
            meta.insert(k.clone(), v.clone());
        }
    }
    let meta_value = serde_json::Value::Object(meta).to_string();

    let mut parts: Vec<String> = Vec::new();
    parts.push(format!("--{boundary}{crlf}"));
    parts.push(format!("Content-Disposition: form-data; name=\"metadata\"{crlf}"));
    parts.push(format!("Content-Type: application/json{crlf}"));
    parts.push(format!("{crlf}"));
    parts.push(format!("{meta_value}{crlf}"));

    parts.push(format!("--{boundary}{crlf}"));
    parts.push(format!(
        "Content-Disposition: form-data; name=\"index.js\"; filename=\"{script_name}\"{crlf}"
    ));
    parts.push(format!("Content-Type: application/javascript+module{crlf}"));
    parts.push(format!("{crlf}"));
    parts.push(format!("{script_content}{crlf}"));

    parts.push(format!("--{boundary}--{crlf}"));

    CloudflareWorkerUploadRequest {
        body: parts.join("").into_bytes(),
        content_type: format!("multipart/form-data; boundary={boundary}"),
    }
}

pub fn module_name() -> &'static str {
    "src/lib/cloudflare-worker-upload.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_contains_parts_and_boundary_matches_content_type() {
        let r = build_cloudflare_worker_upload_request("w.js", "export default{}", &[], &serde_json::json!({}));
        let text = String::from_utf8(r.body).unwrap();
        assert!(text.contains("name=\"metadata\""));
        assert!(text.contains("name=\"index.js\"; filename=\"w.js\""));
        assert!(text.contains("export default{}"));
        let boundary = r.content_type.strip_prefix("multipart/form-data; boundary=").unwrap();
        assert!(text.starts_with(&format!("--{boundary}\r\n")));
        assert!(text.ends_with(&format!("--{boundary}--\r\n")));
    }
}
