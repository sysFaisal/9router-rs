//! Port 1:1 dari 9router `open-sse/handlers/systemoneCore.js` (173 baris).
//!
//! JS name mapping: `validateSystemonePayload` ->
//! [`validate_systemone_payload`], `buildSystemoneUrl` ->
//! [`build_systemone_url`], `handleSystemoneCore` ->
//! [`handle_systemone_core`].
//!
//! Perbedaan yang dipaksa port:
//! - `PROVIDER_MEDIA[provider].systemoneConfig` dibaca dari registry
//!   Rust `crate::registry::by_id(provider).get("systemoneConfig")`
//!   (bentuk `crate::registry::Value` statis); field `path`/`headers`
//!   dari config pemanggil diteruskan lewat [`SystemoneConfig`]
//!   bila registry belum menyediakannya.
//! - `getModelMeta`/`getModelUpstreamId` asal
//!   (`config/providerModels.js`) memakai `crate::open_sse_executors::
//!   provider_models` (slice grok-cli yang sudah terport, deklarasi
//!   lokal tree-root executors); meta `payloadShape` dibaca dari
//!   entry model registry yang sama.
//! - `Response`/`createErrorResult` Web Fetch -> struct hasil
//!   [`SystemoneResult`] mengikuti pola repo
//!   (`crate::open_sse_utils_error::CreateErrorResult` untuk error).
//! - `fetch` -> `reqwest` dengan `tokio::time::timeout`
//!   `FETCH_CONNECT_TIMEOUT_MS` (env-or-default 60 dtk, pola
//!   runtimeConfig asal); `AbortSignal.timeout` asal hanya opsional
//!   bila tersedia — di Rust timeout selalu diterapkan.
//! - `generateSessionId` asal dari `executors/opencode-zen.js`
//!   -> `crate::open_sse_executors::opencode_zen::generate_session_id`.

#![allow(dead_code)]

use std::time::Duration;

use serde_json::{json, Map, Value};

/// `OPENCODE_PROVIDERS` asal.
const OPENCODE_PROVIDERS: &[&str] = &["opencode", "opencode-zen"];

/// HTTP_STATUS asal (runtimeConfig.js).
const HTTP_STATUS_BAD_REQUEST: u16 = 400;
const HTTP_STATUS_BAD_GATEWAY: u16 = 502;

/// `FETCH_CONNECT_TIMEOUT_MS` asal: `envMs("FETCH_CONNECT_TIMEOUT_MS", 60*1000)`.
pub fn fetch_connect_timeout_ms() -> u64 {
    match std::env::var("FETCH_CONNECT_TIMEOUT_MS") {
        Ok(raw) if !raw.is_empty() => raw
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|n| *n > 0)
            .map(|n| n as u64)
            .unwrap_or(60 * 1000),
        _ => 60 * 1000,
    }
}

/// Bentuk `modelInfo` asal (subset yang dipakai handler ini).
#[derive(Debug, Clone, Default)]
pub struct SystemoneModelInfo {
    pub provider: String,
    pub model: String,
    pub upstream_model_id: Option<String>,
    pub payload_shape: Option<String>,
}

/// `systemoneConfig` asal bila registry belum menyediakan field
/// `path`/`headers` (diteruskan pemanggil opsional).
#[derive(Debug, Clone, Default)]
pub struct SystemoneConfig {
    pub base_url: Option<String>,
    pub path: Option<String>,
    pub headers: Vec<(String, String)>,
}

/// Hasil `handleSystemoneCore` asal.
#[derive(Debug, Clone)]
pub enum SystemoneResult {
    Ok {
        usage: Option<Value>,
        body: Value,
    },
    Err(crate::open_sse_utils_error::CreateErrorResult),
}

fn error_result(
    status: u16,
    message: &str,
) -> crate::open_sse_utils_error::CreateErrorResult {
    crate::open_sse_utils_error::create_error_result(status, message, None, None)
}

fn is_plain_object(value: Option<&Value>) -> bool {
    matches!(value, Some(v) if v.is_object())
}

/// `getModelMeta(aliasOrId, modelId)` asal: entry model registry atau
/// `None`. Lookup `alias || id` persis `providers/index.js` asal
/// (sama seperti slice `providerModels.rs` yang sudah terport).
fn get_model_meta_payload_shape(provider: &str, model: &str) -> Option<String> {
    let def = crate::registry::all().iter().find(|p| {
        p.alias().unwrap_or(p.id) == provider || p.id == provider
    })?;
    let models = def.models()?;
    let base = model
        .split('(')
        .next()
        .map(str::trim)
        .unwrap_or(model);
    let entry = models.iter().find(|m| {
        let id = m.get("id").and_then(|v| v.as_str());
        id == Some(model) || id == Some(base)
    })?;
    entry
        .get("payloadShape")
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

/// `getModelUpstreamId(provider, model)` asal.
fn get_model_upstream_id(provider: &str, model: &str) -> String {
    crate::open_sse_executors::provider_models::get_model_upstream_id(provider, model, None)
}

/// `validateSystemonePayload(body, provider, model, customPayloadShape)` asal.
pub fn validate_systemone_payload(
    body: Option<&Value>,
    provider: &str,
    model: &str,
    custom_payload_shape: Option<&str>,
) -> Option<String> {
    let body_obj = body.filter(|b| b.is_object());
    match body_obj {
        None => return Some("Missing required field: state".to_string()),
        Some(_) => {}
    }
    let body = body.unwrap();
    let state = body.get("state");
    if state.is_none() || state == Some(&Value::Null) {
        return Some("Missing required field: state".to_string());
    }
    let meta_shape: Option<String> = if !provider.is_empty() && !model.is_empty() {
        get_model_meta_payload_shape(provider, model)
    } else {
        None
    };
    let has_meta = meta_shape.is_some()
        || registry_has_model(provider, model);
    let shape: Option<String> = custom_payload_shape
        .map(str::to_string)
        .or_else(|| meta_shape.clone())
        .or_else(|| {
            if has_meta {
                Some("questions".to_string())
            } else {
                None
            }
        });
    match shape.as_deref() {
        Some("fields") => {
            if !is_plain_object(body.get("fields")) {
                return Some("Missing required field: fields".to_string());
            }
            None
        }
        Some("questions") => {
            if !is_plain_object(body.get("questions")) {
                return Some("Missing required field: questions".to_string());
            }
            None
        }
        _ => {
            if !is_plain_object(body.get("questions")) && !is_plain_object(body.get("fields")) {
                return Some("Missing required field: questions".to_string());
            }
            None
        }
    }
}

fn registry_has_model(provider: &str, model: &str) -> bool {
    let Some(def) = crate::registry::all().iter().find(|p| {
        p.alias().unwrap_or(p.id) == provider || p.id == provider
    }) else {
        return false;
    };
    let Some(models) = def.models() else {
        return false;
    };
    models.iter().any(|m| m.get("id").and_then(|v| v.as_str()) == Some(model))
}

/// `buildSystemoneUrl(override, cfg)` asal.
pub fn build_systemone_url(override_url: Option<&str>, base_url: Option<&str>, path: Option<&str>) -> Option<String> {
    let base = override_url.map(str::trim).filter(|s| !s.is_empty());
    match base {
        None => base_url.map(str::to_string),
        Some(base) => match path {
            None => Some(base.to_string()),
            Some(path) => {
                let host = base.trim_end_matches('/');
                let path = path.trim_end_matches('/');
                if host.ends_with(path) {
                    return Some(host.to_string());
                }
                let prefix_len = path.rfind('/').unwrap_or(0);
                let prefix = &path[..prefix_len];
                if !prefix.is_empty() && host.ends_with(prefix) {
                    return Some(format!("{}{}", host, &path[prefix_len..]));
                }
                Some(format!("{host}{path}"))
            }
        },
    }
}

/// Lookup `PROVIDER_MEDIA[provider].systemoneConfig` dari registry statis.
fn registry_systemone_config(provider: &str) -> Option<SystemoneConfig> {
    let def = crate::registry::by_id(provider)?;
    let cfg = def.get("systemoneConfig")?;
    let base_url = cfg.get("baseUrl").and_then(|v| v.as_str()).map(str::to_string);
    let path = cfg.get("path").and_then(|v| v.as_str()).map(str::to_string);
    let headers = cfg
        .get("headers")
        .and_then(|v| v.as_obj())
        .map(|pairs| {
            pairs
                .iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.to_string(), s.to_string())))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Some(SystemoneConfig {
        base_url,
        path,
        headers,
    })
}

/// `handleSystemoneCore({ body, modelInfo, credentials, log,
/// onRequestSuccess })` asal.
///
/// `extra_config` meneruskan `cfg.path`/`cfg.headers`/`cfg.baseUrl`
/// bila registry statis belum menyediakan field tersebut (asal
/// membacanya dari `PROVIDER_MEDIA[provider].systemoneConfig` penuh).
pub async fn handle_systemone_core<F>(
    body: &Value,
    model_info: &SystemoneModelInfo,
    credentials: &Value,
    extra_config: Option<&SystemoneConfig>,
    on_request_success: Option<F>,
) -> SystemoneResult
where
    F: std::future::Future<Output = ()>,
{
    let provider = model_info.provider.as_str();
    let model = model_info.model.as_str();
    let reg_cfg = registry_systemone_config(provider);
    let cfg_base = reg_cfg
        .as_ref()
        .and_then(|c| c.base_url.clone())
        .or_else(|| extra_config.and_then(|c| c.base_url.clone()));
    let cfg_path = reg_cfg
        .as_ref()
        .and_then(|c| c.path.clone())
        .or_else(|| extra_config.and_then(|c| c.path.clone()));
    let cfg_headers: Vec<(String, String)> = reg_cfg
        .as_ref()
        .map(|c| c.headers.clone())
        .filter(|h| !h.is_empty())
        .or_else(|| extra_config.map(|c| c.headers.clone()))
        .unwrap_or_default();

    let override_url = credentials
        .get("providerSpecificData")
        .and_then(|p| p.get("baseUrl"))
        .and_then(Value::as_str);
    let mut target_url = match build_systemone_url(override_url, cfg_base.as_deref(), cfg_path.as_deref()) {
        Some(u) => u,
        None => {
            return SystemoneResult::Err(error_result(
                HTTP_STATUS_BAD_REQUEST,
                &format!("Provider '{provider}' does not support System One."),
            ));
        }
    };

    // Cloudflare-style endpoints embed the account and model in the path.
    if target_url.contains("{accountId}") {
        let account_id = credentials
            .get("providerSpecificData")
            .and_then(|p| p.get("accountId"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        let Some(account_id) = account_id else {
            return SystemoneResult::Err(error_result(
                HTTP_STATUS_BAD_REQUEST,
                &format!("Provider '{provider}' requires accountId in providerSpecificData."),
            ));
        };
        target_url = target_url.replace("{accountId}", account_id);
    }
    if target_url.contains("{model}") {
        target_url = target_url.replace("{model}", model);
    }

    // Validate input at the trust boundary; field/question schema details are upstream's job.
    if let Some(payload_error) = validate_systemone_payload(
        Some(body),
        provider,
        model,
        model_info.payload_shape.as_deref(),
    ) {
        return SystemoneResult::Err(error_result(HTTP_STATUS_BAD_REQUEST, &payload_error));
    }

    // noAuth free lanes carry accessToken "public" from the credential stub.
    let token = credentials
        .get("apiKey")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| credentials.get("accessToken").and_then(Value::as_str));
    let mut headers: Vec<(String, String)> =
        vec![("Content-Type".to_string(), "application/json".to_string())];
    if let Some(t) = token {
        headers.push(("Authorization".to_string(), format!("Bearer {t}")));
    }
    for (k, v) in &cfg_headers {
        upsert_header(&mut headers, k, v);
    }
    // Zen lanes expect the official client session header; other providers don't need it.
    if OPENCODE_PROVIDERS.contains(&provider) {
        let session =
            crate::open_sse_executors::opencode_zen::generate_session_id(None);
        headers.push(("x-opencode-session".to_string(), session));
    }

    // Cloudflare validates the body model as a short selector (e.g. "clef",
    // "clef-omni", "clairic"), not the full id.
    let custom_selector = model_info
        .upstream_model_id
        .as_ref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let resolved_model = custom_selector
        .unwrap_or_else(|| get_model_upstream_id(provider, model));
    let mut request_body = match body.as_object() {
        Some(obj) => obj.clone(),
        None => Map::new(),
    };
    request_body.insert(
        "model".to_string(),
        Value::String(if resolved_model.is_empty() {
            model.to_string()
        } else {
            resolved_model
        }),
    );
    let request_body = Value::Object(request_body);

    tracing::debug!("SYSTEMONE {} | {}", provider.to_uppercase(), model);

    let client = reqwest::Client::new();
    let mut req = client.post(&target_url);
    for (k, v) in &headers {
        req = req.header(k.as_str(), v.as_str());
    }
    req = req.json(&request_body);

    let resp = match tokio::time::timeout(
        Duration::from_millis(fetch_connect_timeout_ms()),
        req.send(),
    )
    .await
    {
        Err(_) => {
            let err_msg = format_provider_error_for("Timeout", HTTP_STATUS_BAD_GATEWAY);
            tracing::debug!("SYSTEMONE Fetch error: {err_msg}");
            return SystemoneResult::Err(error_result(HTTP_STATUS_BAD_GATEWAY, &err_msg));
        }
        Ok(Err(e)) => {
            let err_msg = format_provider_error_for(&e.to_string(), HTTP_STATUS_BAD_GATEWAY);
            tracing::debug!("SYSTEMONE Fetch error: {err_msg}");
            return SystemoneResult::Err(error_result(HTTP_STATUS_BAD_GATEWAY, &err_msg));
        }
        Ok(Ok(r)) => r,
    };

    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        let text = resp.text().await.unwrap_or_default();
        let parsed = crate::open_sse_utils_error::parse_upstream_error::<
            fn(&str) -> Option<(Option<u16>, Option<String>, Option<i64>)>,
        >(status, &text, None);
        let (status_code, message) = (parsed.status_code, parsed.message);
        let err_msg = format_provider_error_for(&message, status_code);
        tracing::debug!("SYSTEMONE Provider error: {err_msg}");
        return SystemoneResult::Err(error_result(status_code, &err_msg));
    }

    let mut response_body: Value = match resp.json().await {
        Ok(v) => v,
        Err(_) => {
            return SystemoneResult::Err(error_result(
                HTTP_STATUS_BAD_GATEWAY,
                &format!("Invalid JSON response from {provider}"),
            ));
        }
    };

    // Cloudflare's REST API wraps the answer as { result: {...}, success, errors, messages }.
    // Callers speak System One, so hand them the inner result like any other provider's.
    let unwrap = response_body
        .get("result")
        .and_then(|r| r.get("answers"))
        .is_some()
        && response_body.get("answers").is_none();
    if unwrap {
        response_body = response_body.get("result").cloned().unwrap_or(Value::Null);
    }

    if let Some(fut) = on_request_success {
        fut.await;
    }

    let usage = response_body.get("usage").cloned();
    let usage_out = usage.as_ref().map(|u| {
        json!({
            "prompt_tokens": u.get("input_tokens").and_then(Value::as_i64).unwrap_or(0),
            "completion_tokens": u.get("output_tokens").and_then(Value::as_i64).unwrap_or(0)
        })
    });
    SystemoneResult::Ok {
        usage: usage_out,
        body: response_body,
    }
}

fn upsert_header(headers: &mut Vec<(String, String)>, key: &str, value: &str) {
    if let Some(slot) = headers.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
        slot.1 = value.to_string();
    } else {
        headers.push((key.to_string(), value.to_string()));
    }
}

/// `formatProviderError(error, provider, model, statusCode)` asal untuk
/// error fetch/upstream systemoneCore (provider/model hanya konteks di
/// asal; code = statusCode argumen).
fn format_provider_error_for(message: &str, status_code: u16) -> String {
    crate::open_sse_utils_error::format_provider_error(
        Some(message),
        None,
        None,
        None,
        None,
        None,
        Some(&status_code.to_string()),
    )
}

pub fn module_name() -> &'static str {
    "open-sse/handlers/systemoneCore.js"
}

#[cfg(test)]
mod checks {
    use super::*;

    // Self-check port 1:1: validateSystemonePayload (state/questions/fields
    // shapes + meta clairic fields), buildSystemoneUrl (tanpa path,
    // doublé /v1, prefix /v1), dan jalur error validasi handler tanpa HTTP.
    // Jalankan: cargo test --bin 9router-rs systemone
    #[test]
    fn validate_payload_checks() {
        // state kosong/hilang -> error state (state null pun ditolak asal).
        assert_eq!(
            validate_systemone_payload(Some(&json!({"questions": {}})), "v1m", "rev-latest", None),
            Some("Missing required field: state".to_string())
        );
        assert_eq!(
            validate_systemone_payload(
                Some(&json!({"state": null, "questions": {}})),
                "v1m",
                "rev-latest",
                None
            ),
            Some("Missing required field: state".to_string())
        );
        // model terdaftar tanpa payloadShape -> questions wajib object.
        assert_eq!(
            validate_systemone_payload(
                Some(&json!({"state": {}, "fields": {"a": 1}})),
                "cloudflare-ai",
                "@cf/cloudflare/clef",
                None
            ),
            Some("Missing required field: questions".to_string())
        );
        // clairic payloadShape fields (meta registry).
        assert_eq!(
            validate_systemone_payload(
                Some(&json!({"state": {}, "fields": {"a": 1}})),
                "cloudflare-ai",
                "@cf/cloudflare/clairic",
                None
            ),
            None
        );
        assert_eq!(
            validate_systemone_payload(
                Some(&json!({"state": {}, "questions": {}})),
                "cloudflare-ai",
                "@cf/cloudflare/clairic",
                None
            ),
            Some("Missing required field: fields".to_string())
        );
        // custom shape menang atas meta.
        assert_eq!(
            validate_systemone_payload(
                Some(&json!({"state": {}, "fields": {"a": 1}})),
                "cloudflare-ai",
                "@cf/cloudflare/clairic",
                Some("questions"),
            ),
            Some("Missing required field: questions".to_string())
        );
        // model tak dikenal: questions atau fields object diterima.
        assert_eq!(
            validate_systemone_payload(
                Some(&json!({"state": {}, "fields": {"a": 1}})),
                "unknown-x",
                "m",
                None
            ),
            None
        );
        assert_eq!(
            validate_systemone_payload(Some(&json!({"state": {}})), "unknown-x", "m", None),
            Some("Missing required field: questions".to_string())
        );
    }

    #[test]
    fn build_url_checks() {
        // tanpa override -> baseUrl cfg
        assert_eq!(
            build_systemone_url(None, Some("https://v1m.ir/v1/systemone"), Some("/v1/systemone")),
            Some("https://v1m.ir/v1/systemone".to_string())
        );
        // override tanpa path -> override apa adanya
        assert_eq!(
            build_systemone_url(Some("https://host.example/custom"), Some("https://cfg"), None),
            Some("https://host.example/custom".to_string())
        );
        // override sudah berakhiran path -> tidak dobel
        assert_eq!(
            build_systemone_url(
                Some("https://host.example/v1/systemone/"),
                Some("https://cfg"),
                Some("/v1/systemone")
            ),
            Some("https://host.example/v1/systemone".to_string())
        );
        // override berakhiran prefix /v1 -> sisa path ditempel
        assert_eq!(
            build_systemone_url(
                Some("https://host.example/v1"),
                Some("https://cfg"),
                Some("/v1/systemone")
            ),
            Some("https://host.example/v1/systemone".to_string())
        );
        // override host polos -> host + path
        assert_eq!(
            build_systemone_url(
                Some("https://host.example"),
                Some("https://cfg"),
                Some("/v1/systemone")
            ),
            Some("https://host.example/v1/systemone".to_string())
        );
        // override kosong (trim) -> baseUrl
        assert_eq!(
            build_systemone_url(Some("   "), Some("https://cfg/base"), Some("/v1/systemone")),
            Some("https://cfg/base".to_string())
        );
    }

    #[tokio::test]
    async fn handler_validation_error_without_http() {
        // provider tanpa systemoneConfig (registry) + tanpa override -> 400
        // "does not support System One" sebelum HTTP apa pun.
        let info = SystemoneModelInfo {
            provider: "unknown-provider-x".to_string(),
            model: "m1".to_string(),
            ..Default::default()
        };
        let out = handle_systemone_core::<std::future::Ready<()>>(
            &json!({"state": {}, "questions": {}}),
            &info,
            &json!({}),
            None,
            None,
        )
        .await;
        match out {
            SystemoneResult::Err(e) => {
                assert_eq!(e.status, 400);
                assert!(e.error.contains("does not support System One"));
            }
            SystemoneResult::Ok { .. } => panic!("expected error"),
        }
    }
}
