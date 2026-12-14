//! Port seam dari 9router `providers/[id]/test/testUtils.js` (1.099 baris).
//!
//! ponytail: probe lengkap per-provider (51 cabang upstream, proxy-aware fetch,
//! Kiro identity headers, Bedrock SigV4, token-refresh-on-401 `refreshCredentials`
//! lewat `TokenRefresher` yang belum ada implementasi crate) terlalu besar untuk
//! slice ini — seam fail-closed: koneksi tidak ditemukan → `Connection not found`;
//! selain itu `testSingleConnection` melaporkan kegagalan eksplisit agar UI tidak
//! menandai koneksi sehat sebagai valid palsu. Registry-based generic probe
//! (OpenAI-compatible `/models`, Anthropic `/messages`) tetap dijalankan di sini.
//! Upgrade path: port `testSingleConnection` penuh memakai
//! `crate::open_sse_utils_proxy_fetch` + `crate::stub_lib_network_connectionProxy`
//! dan implementasikan `TokenRefresher`.
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct TestResult {
    pub valid: bool,
    pub error: Option<String>,
    pub refreshed: bool,
    pub latency_ms: i64,
    pub diagnosis: Option<Value>,
    pub status_code: Option<u16>,
    pub tested_at: Option<String>,
}

impl Default for TestResult {
    fn default() -> Self {
        TestResult {
            valid: false,
            error: None,
            refreshed: false,
            latency_ms: 0,
            diagnosis: None,
            status_code: None,
            tested_at: None,
        }
    }
}

fn reg_str(id: &str, key: &str) -> Option<String> {
    crate::registry::by_id(id)
        .and_then(|d| d.get(key))
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

async fn probe_generic(conn: &Value) -> TestResult {
    let provider = conn.get("provider").and_then(Value::as_str).unwrap_or("").to_string();
    let api_key = conn.get("apiKey").and_then(Value::as_str).unwrap_or("").to_string();
    let psd = conn.get("providerSpecificData").cloned().unwrap_or(json!({}));
    let is_openai_compat = provider.starts_with("openai-compatible-");
    let is_anthropic_compat = provider.starts_with("anthropic-compatible-");
    if is_openai_compat || is_anthropic_compat {
        let base = psd.get("baseUrl").and_then(Value::as_str).unwrap_or("").trim_end_matches('/').to_string();
        if base.is_empty() {
            let mut r = TestResult::default();
            r.error = Some("No base URL configured".into());
            return r;
        }
        let client = match reqwest::Client::builder().timeout(std::time::Duration::from_secs(10)).build() {
            Ok(c) => c,
            Err(e) => {
                let mut r = TestResult::default();
                r.error = Some(e.to_string());
                return r;
            }
        };
        let mut req = client.get(format!("{base}/models"));
        if is_anthropic_compat {
            req = req.header("x-api-key", &api_key).header("anthropic-version", "2023-06-01").header("Authorization", format!("Bearer {api_key}"));
        } else {
            req = req.header("Authorization", format!("Bearer {api_key}"));
        }
        return match req.send().await {
            Ok(resp) => {
                let status = resp.status().as_u16();
                let mut r = TestResult::default();
                r.status_code = Some(status);
                r.valid = (200..300).contains(&status);
                if !r.valid {
                    r.error = Some(format!("Upstream returned {status}"));
                }
                r
            }
            Err(e) => {
                let mut r = TestResult::default();
                r.error = Some(e.to_string());
                r.diagnosis = Some(json!({"type": "network_error", "source": "local", "code": null, "message": e.to_string()}));
                r
            }
        };
    }
    if let Some(base) = reg_str(&provider, "baseUrl") {
        let client = match reqwest::Client::builder().timeout(std::time::Duration::from_secs(10)).build() {
            Ok(c) => c,
            Err(e) => {
                let mut r = TestResult::default();
                r.error = Some(e.to_string());
                return r;
            }
        };
        let req = client.get(format!("{}/models", base.trim_end_matches('/'))).header("Authorization", format!("Bearer {api_key}"));
        return match req.send().await {
            Ok(resp) => {
                let status = resp.status().as_u16();
                let mut r = TestResult::default();
                r.status_code = Some(status);
                r.valid = (200..300).contains(&status);
                if !r.valid { r.error = Some(format!("Upstream returned {status}")); }
                r
            }
            Err(e) => {
                let mut r = TestResult::default();
                r.error = Some(e.to_string());
                r
            }
        };
    }
    // ponytail: probe spesifik provider (51 cabang asal) belum terport — fail-closed.
    let mut r = TestResult::default();
    r.error = Some("Provider test not fully supported".into());
    r
}

pub async fn test_single_connection(db: &crate::db::driver::DbPool, id: &str) -> TestResult {
    let start = std::time::Instant::now();
    let tested_at = chrono_now_iso();
    let conn = match crate::db::repos::connectionsRepo::get_provider_connection_by_id(db, id).await {
        Ok(c) => c,
        Err(e) => {
            let mut r = TestResult::default();
            r.error = Some(e.to_string());
            return r;
        }
    };
    let Some(conn) = conn else {
        let mut r = TestResult::default();
        r.error = Some("Connection not found".into());
        return r;
    };
    let mut result = probe_generic(&conn).await;
    result.latency_ms = start.elapsed().as_millis() as i64;
    result.tested_at = Some(tested_at);
    result
}

pub fn result_to_json(r: &TestResult) -> Value {
    json!({
        "valid": r.valid,
        "error": r.error,
        "refreshed": r.refreshed,
        "latencyMs": r.latency_ms,
        "diagnosis": r.diagnosis,
        "statusCode": r.status_code,
        "testedAt": r.tested_at,
    })
}

pub fn test_connection_response(r: &TestResult) -> Response {
    Json(json!({"valid": r.valid, "error": r.error, "refreshed": r.refreshed})).into_response()
}

fn chrono_now_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_utils_seam_default_invalid() {
        assert!(!TestResult::default().valid);
        assert_eq!(result_to_json(&TestResult::default())["valid"], json!(false));
    }
}
