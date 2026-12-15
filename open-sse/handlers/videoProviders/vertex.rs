//! Port dari 9router `open-sse/handlers/videoProviders/vertex.js` — 1:1.
//! Vertex AI (Veo) video jobs.
//!
//! Vertex does NOT speak the OpenAI-ish /v1/videos shape, so unlike
//! OpenRouter this adapter translates both directions:
//!   create → POST {model}:predictLongRunning  { instances[], parameters{} } → { name }
//!   poll   → POST {model}:fetchPredictOperation { operationName } → { done, response }
//! The operation name is a resource path (contains "/"), so it is
//! base64url-encoded into the job id returned to the client —
//! GET /v1/videos/{id} stays a flat path.
//!
//! ponytail (auth minting): `refreshVertexToken` asal butuh JWT RS256
//! signing; port tokenRefresh Rust untuk slice vertex sudah fail-closed
//! (selalu `None`) — lihat header `services/tokenRefresh.rs`. Di sini
//! cabang SA JSON tetap persis asal: mint gagal -> error
//! `"Vertex video: failed to mint access token from service account JSON"`.
//! OAuth access token langsung tetap bekerja persis asal.

#![allow(dead_code)]

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde_json::{json, Value as JsonValue};

use crate::registry::Value as RegistryValue;

/// `DEFAULT_LOCATION` asal.
pub const DEFAULT_LOCATION: &str = "us-central1";

/// `encodeJobId = (name) => Buffer.from(name, "utf8").toString("base64url")` asal.
pub fn encode_job_id(name: &str) -> String {
    URL_SAFE_NO_PAD.encode(name.as_bytes())
}

/// `OPERATION_NAME_RE` asal (anchored, single-segment-per-field).
fn operation_name_valid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('/').collect();
    // projects/{p}/locations/{l}/publishers/{pub}/models/{m}/operations/{op}
    parts.len() == 10
        && parts[0] == "projects"
        && parts[2] == "locations"
        && parts[4] == "publishers"
        && parts[6] == "models"
        && parts[8] == "operations"
        && [1, 3, 5, 7, 9].iter().all(|&i| !parts[i].is_empty())
}

/// `modelPathOf(operationName)` asal.
fn model_path_of(operation_name: &str) -> &str {
    match operation_name.find("/operations/") {
        Some(idx) => &operation_name[..idx],
        None => operation_name,
    }
}

/// `decodeJobId(id)` asal — hanya id yang re-encode byte-for-byte yang
/// diterima (Buffer.from base64url JS diam-diam membuang karakter invalid).
pub fn decode_job_id(id: &str) -> Option<String> {
    if id.is_empty() || id.len() > 1024 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    let decoded_bytes = URL_SAFE_NO_PAD.decode(id).ok()?;
    let decoded = String::from_utf8(decoded_bytes).ok()?;
    if URL_SAFE_NO_PAD.encode(decoded.as_bytes()) != id {
        return None;
    }
    if operation_name_valid(&decoded) {
        Some(decoded)
    } else {
        None
    }
}

/// Hasil `resolveAuth` asal.
struct ResolvedAuth {
    token: String,
    project_id: String,
    location: String,
}

/// `resolveAuth(credentials, log)` asal.
async fn resolve_auth(credentials: &JsonValue) -> Result<ResolvedAuth, String> {
    let api_key = credentials.get("apiKey").and_then(JsonValue::as_str).unwrap_or_default();
    let sa_json = crate::open_sse_services_token_refresh::parse_vertex_sa_json(api_key);
    let project_id = sa_json
        .as_ref()
        .and_then(|s| s.get("project_id"))
        .and_then(JsonValue::as_str)
        .map(str::to_string)
        .or_else(|| credentials.get("projectId").and_then(JsonValue::as_str).map(str::to_string))
        .or_else(|| {
            credentials
                .get("providerSpecificData")
                .and_then(|d| d.get("projectId"))
                .and_then(JsonValue::as_str)
                .map(str::to_string)
        });
    let location = credentials
        .get("providerSpecificData")
        .and_then(|d| d.get("location"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_LOCATION)
        .to_string();

    let Some(project_id) = project_id.filter(|s| !s.is_empty()) else {
        return Err(
            "Vertex video requires a project_id — use Service Account JSON or set providerSpecificData.projectId"
                .to_string(),
        );
    };

    let mut token = credentials
        .get("accessToken")
        .and_then(JsonValue::as_str)
        .unwrap_or_default()
        .to_string();
    if let Some(sa) = &sa_json {
        // ponytail: refreshVertexToken fail-closed di port tokenRefresh
        // (butuh RS256 signing) — mint selalu gagal di build ini, dan
        // cabang errornya persis asal.
        let proxy_options =
            crate::open_sse_services_token_refresh::proxy_options_from_credentials(Some(&credentials));
        let minted = crate::open_sse_services_token_refresh::refresh_vertex_token(sa, proxy_options.as_ref()).await;
        let Some((minted_token, _expires)) = minted else {
            return Err("Vertex video: failed to mint access token from service account JSON".to_string());
        };
        token = minted_token;
    }
    if token.is_empty() {
        return Err(
            "Vertex video requires Service Account JSON or an OAuth access token (raw API keys are not supported)"
                .to_string(),
        );
    }
    Ok(ResolvedAuth { token, project_id, location })
}

/// `toVertexBody(body)` asal — OpenAI-ish video body → Vertex body.
pub fn to_vertex_body(body: &JsonValue) -> JsonValue {
    let mut instance = serde_json::Map::new();
    instance.insert(
        "prompt".to_string(),
        body.get("prompt").cloned().unwrap_or(JsonValue::Null),
    );
    let image = body.get("image").filter(|v| !v.is_null()).or_else(|| body.get("image_url").filter(|v| !v.is_null()));
    match image {
        Some(JsonValue::Object(_)) => {
            instance.insert("image".to_string(), image.unwrap().clone());
        }
        Some(JsonValue::String(s)) => {
            if let Some(rest) = s.strip_prefix("data:") {
                if let Some((mime, data)) = rest.split_once(";base64,") {
                    instance.insert(
                        "image".to_string(),
                        json!({"bytesBase64Encoded": data, "mimeType": mime}),
                    );
                } else {
                    instance.insert("image".to_string(), json!({"gcsUri": s}));
                }
            } else {
                instance.insert("image".to_string(), json!({"gcsUri": s}));
            }
        }
        _ => {}
    }
    if let Some(video) = body.get("video").filter(|v| v.is_object()) {
        instance.insert("video".to_string(), video.clone());
    }

    let mut parameters = serde_json::Map::new();
    let num = |v: &JsonValue| -> Option<f64> { v.as_f64() };
    if let Some(n) = body.get("n").filter(|v| !v.is_null()).and_then(num) {
        parameters.insert("sampleCount".to_string(), json!(n as i64));
    }
    if let Some(d) = body.get("duration").filter(|v| !v.is_null()).and_then(num) {
        parameters.insert("durationSeconds".to_string(), json!(d as i64));
    }
    if let Some(ar) = body.get("aspect_ratio").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
        parameters.insert("aspectRatio".to_string(), JsonValue::String(ar.to_string()));
    }
    if let Some(res) = body.get("resolution").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
        parameters.insert("resolution".to_string(), JsonValue::String(res.to_string()));
    }
    if let Some(seed) = body.get("seed").filter(|v| !v.is_null()) {
        parameters.insert("seed".to_string(), seed.clone());
    }
    if let Some(np) = body.get("negative_prompt").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
        parameters.insert("negativePrompt".to_string(), JsonValue::String(np.to_string()));
    }
    if let Some(uri) = body.get("storage_uri").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
        parameters.insert("storageUri".to_string(), JsonValue::String(uri.to_string()));
    }
    if let Some(ga) = body.get("generate_audio").filter(|v| !v.is_null()) {
        let falsy = matches!(ga, JsonValue::Bool(false)) || ga.as_i64() == Some(0);
        parameters.insert("generateAudio".to_string(), JsonValue::Bool(!falsy));
    }

    let mut out = serde_json::Map::new();
    out.insert("instances".to_string(), JsonValue::Array(vec![JsonValue::Object(instance)]));
    if !parameters.is_empty() {
        out.insert("parameters".to_string(), JsonValue::Object(parameters));
    }
    JsonValue::Object(out)
}

/// `fromVertexOperation(json)` asal (`transformResponse`).
pub fn from_vertex_operation(operation: &JsonValue) -> JsonValue {
    let Some(name) = operation.get("name").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) else {
        return operation.clone();
    };
    let id = encode_job_id(name);
    if let Some(error) = operation.get("error").filter(|v| !v.is_null()) {
        return json!({"id": id, "request_id": id, "status": "failed", "error": error});
    }
    if operation.get("done").and_then(JsonValue::as_bool) != Some(true) {
        return json!({"id": id, "request_id": id, "status": "pending"});
    }
    let samples: Vec<JsonValue> = operation
        .get("response")
        .and_then(|r| r.get("videos"))
        .and_then(JsonValue::as_array)
        .cloned()
        .or_else(|| {
            operation
                .get("response")
                .and_then(|r| r.get("generateVideoResponse"))
                .and_then(|g| g.get("generatedSamples"))
                .and_then(JsonValue::as_array)
                .cloned()
        })
        .unwrap_or_default();
    let videos: Vec<JsonValue> = samples
        .iter()
        .map(|s| {
            let url = s
                .get("gcsUri")
                .and_then(JsonValue::as_str)
                .or_else(|| s.get("video").and_then(|v| v.get("uri")).and_then(JsonValue::as_str))
                .or_else(|| s.get("uri").and_then(JsonValue::as_str))
                .map(str::to_string);
            let b64 = s
                .get("bytesBase64Encoded")
                .and_then(JsonValue::as_str)
                .or_else(|| s.get("video").and_then(|v| v.get("bytesBase64Encoded")).and_then(JsonValue::as_str))
                .map(str::to_string);
            let mime = s
                .get("mimeType")
                .and_then(JsonValue::as_str)
                .or_else(|| s.get("video").and_then(|v| v.get("mimeType")).and_then(JsonValue::as_str))
                .unwrap_or("video/mp4")
                .to_string();
            json!({
                "url": url,
                "b64_json": b64,
                "mime_type": mime,
            })
        })
        .collect();
    json!({
        "id": id,
        "request_id": id,
        "status": "completed",
        "video": videos.first().cloned().unwrap_or(JsonValue::Null),
        "videos": videos,
    })
}

/// Rencana request adapter (setara bentuk JS).
#[derive(Debug, Clone)]
pub enum VideoPlan {
    Request {
        method: String,
        url: String,
        headers: Vec<(String, String)>,
        body: Option<Vec<u8>>,
    },
    Error(String),
}

/// `buildRequest({ config, action, requestId, rawBody, contentType, credentials, log })` asal.
pub async fn build_request(
    config: &RegistryValue,
    action: Option<&str>,
    request_id: Option<&str>,
    raw_body: Option<&[u8]>,
    content_type: Option<&str>,
    credentials: &JsonValue,
) -> VideoPlan {
    if let Some(ct) = content_type {
        if !ct.contains("application/json") {
            return VideoPlan::Error("Vertex video requires an application/json body".to_string());
        }
    }
    let auth = match resolve_auth(credentials).await {
        Ok(a) => a,
        Err(e) => return VideoPlan::Error(e),
    };
    let base = config
        .get("baseUrl")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("https://aiplatform.googleapis.com")
        .trim_end_matches('/')
        .to_string();
    let headers = vec![
        ("Accept".to_string(), "application/json".to_string()),
        ("Content-Type".to_string(), "application/json".to_string()),
        ("Authorization".to_string(), format!("Bearer {}", auth.token)),
    ];

    if let Some(id) = request_id.filter(|s| !s.is_empty()) {
        let Some(operation_name) = decode_job_id(id) else {
            return VideoPlan::Error("Invalid Vertex video job id".to_string());
        };
        return VideoPlan::Request {
            method: "POST".to_string(),
            url: format!("{base}/v1/{}:fetchPredictOperation", model_path_of(&operation_name)),
            headers,
            body: Some(serde_json::to_vec(&json!({"operationName": operation_name})).unwrap_or_default()),
        };
    }

    if action != Some("generations") {
        // ponytail: Veo extend/edit go through generations with `video`/`image` in the body.
        return VideoPlan::Error(format!(
            "Vertex video supports 'generations' only (got '{}')",
            action.unwrap_or("")
        ));
    }

    let body: JsonValue = match raw_body.and_then(|b| std::str::from_utf8(b).ok()).and_then(|s| serde_json::from_str(s).ok()) {
        Some(b) => b,
        None => return VideoPlan::Error("Invalid JSON body".to_string()),
    };
    let Some(model) = body.get("model").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) else {
        return VideoPlan::Error("Vertex video requires a model (e.g. vertex/veo-3.1-generate-preview)".to_string());
    };
    if !model.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) {
        return VideoPlan::Error("Invalid Vertex video model id".to_string());
    }
    let has_prompt_or_image = body.get("prompt").map(|v| !v.is_null())
        .unwrap_or(false)
        || body.get("image").map(|v| !v.is_null()).unwrap_or(false)
        || body.get("image_url").map(|v| !v.is_null()).unwrap_or(false);
    if !has_prompt_or_image {
        return VideoPlan::Error("Vertex video requires a prompt or an image".to_string());
    }

    VideoPlan::Request {
        method: "POST".to_string(),
        url: format!(
            "{base}/v1/projects/{}/locations/{}/publishers/google/models/{model}:predictLongRunning",
            auth.project_id, auth.location
        ),
        headers,
        body: Some(serde_json::to_vec(&to_vertex_body(&body)).unwrap_or_default()),
    }
}

/// `transformResponse: fromVertexOperation` asal.
pub fn transform_response(operation: &JsonValue) -> JsonValue {
    from_vertex_operation(operation)
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/videoProviders/vertex.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    const OP: &str = "projects/p/locations/us-central1/publishers/google/models/veo-3.0/operations/abc123";

    #[test]
    fn job_id_roundtrip_and_rejects() {
        let encoded = encode_job_id(OP);
        assert_eq!(decode_job_id(&encoded).as_deref(), Some(OP));
        assert!(decode_job_id("!!!").is_none());
        assert!(decode_job_id(&encode_job_id("../../etc/passwd")).is_none());
        assert!(decode_job_id("").is_none());
    }

    #[test]
    fn to_vertex_body_mapping() {
        let body = json!({
            "prompt": "a wave",
            "image": "data:image/png;base64,QUJD",
            "n": 2, "duration": 8, "aspect_ratio": "16:9",
            "resolution": "720p", "seed": 42, "negative_prompt": "no text",
            "generate_audio": true
        });
        let out = to_vertex_body(&body);
        let inst = &out["instances"][0];
        assert_eq!(inst["prompt"], "a wave");
        assert_eq!(inst["image"]["bytesBase64Encoded"], "QUJD");
        assert_eq!(inst["image"]["mimeType"], "image/png");
        let params = &out["parameters"];
        assert_eq!(params["sampleCount"], 2);
        assert_eq!(params["durationSeconds"], 8);
        assert_eq!(params["aspectRatio"], "16:9");
        assert_eq!(params["generateAudio"], true);
    }

    #[test]
    fn to_vertex_body_gcs_uri_for_plain_string() {
        let out = to_vertex_body(&json!({"prompt": "p", "image_url": "gs://bucket/x.png"}));
        assert_eq!(out["instances"][0]["image"]["gcsUri"], "gs://bucket/x.png");
        assert!(out.get("parameters").is_none());
    }

    #[test]
    fn from_operation_states() {
        let pending = from_vertex_operation(&json!({"name": OP}));
        assert_eq!(pending["status"], "pending");
        let done = from_vertex_operation(&json!({
            "name": OP, "done": true,
            "response": {"videos": [{"gcsUri": "gs://b/v.mp4"}]}
        }));
        assert_eq!(done["status"], "completed");
        assert_eq!(done["videos"][0]["url"], "gs://b/v.mp4");
        assert_eq!(done["videos"][0]["mime_type"], "video/mp4");
        assert_eq!(done["video"]["url"], "gs://b/v.mp4");
        let failed = from_vertex_operation(&json!({"name": OP, "error": {"message": "x"}}));
        assert_eq!(failed["status"], "failed");
    }
}
