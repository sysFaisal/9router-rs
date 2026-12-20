//! Port penuh dari 9router `providers/[id]/test/testUtils.js` (1.049 baris).
//!
//! Urutan logika, URL/header/body probe, klasifikasi OAuth, refresh-on-401,
//! dan update DB (`testStatus`/`lastError`) dipertahankan 1:1 dari JS asal.
//! Pemetaan upcall:
//! - `proxyAwareFetch` -> `crate::open_sse_utils_proxy_fetch::proxy_aware_fetch`.
//! - `fetchWithConnectionProxy` JS (timeout 15s + cabang vercel/connection)
//!   -> [`fetch_conn_proxy`]: vercelRelayUrl/connectionProxy hidup lewat
//!   proxy_aware_fetch; tanpa proxy -> reqwest langsung dengan timeout 15s.
//!   ponytail: `AbortSignal.timeout(15000)` JS -> timeout reqwest per
//!   request `Duration::from_secs(15)` pada jalur langsung; jalur proxy
//!   memakai timeout internal proxy_aware_fetch (sama seperti pemanggil
//!   Rust lain di repo ini).
//! - `refreshProviderCredentials` -> merge manager
//!   (`crate::open_sse_services_oauth_credential_manager`) di atas
//!   `refresh_token_by_provider` nyata (`crate::sse_services::token_refresh`).
//! - `probeBedrockCredentials` -> `crate::open_sse_executors::bedrock`
//!   (fetch closure milik pemanggil, sama seperti asal).
//! - `fetchWebIdentity` -> `fetch_web_identity_default`.
//! - `getDefaultModel` -> `crate::open_sse_index::get_default_model`.
//! - `resolveOllamaLocalHost` -> `crate::open_sse_executors::ollama_local`.
//! - Konstanta registry (`userUrl`, `validateUrl`, `baseUrl`, headers
//!   grok-cli) dibaca dari `crate::registry` (sumber data sama dengan
//!   `PROVIDERS[...]` asal), bukan hardcode baru.
//! - `updateProviderConnection` -> `connectionsRepo::update_provider_connection`.
//! - `testedAt` JS ISO string -> epoch detik sebagai string (format lama
//!   seam ini; pemanggil membaca `testedAt` apa adanya). ponytail: bentuk
//!   ISO diperbaiki bila dashboard menuntut; nilai tidak pernah kosong
//!   kecuali `Connection not found` (latency 0) persis asal.
//! - `result_to_json`/`test_connection_response` seam lama dipertahankan
//!   (route lama memakainya); `test_single_connection` kini port penuh.
use std::time::Instant;

use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{SecondsFormat, Utc};
use serde_json::{json, Value as JsonValue};

use crate::open_sse_executors::base::Headers;
use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions, ProxyOptions};

#[derive(Debug, Clone)]
pub struct TestResult {
    pub valid: bool,
    pub error: Option<String>,
    pub refreshed: bool,
    pub latency_ms: i64,
    pub diagnosis: Option<JsonValue>,
    pub status_code: Option<u16>,
    pub tested_at: Option<String>,
    /// `warning` soft-success JS (402 grok-cli) — menempel ke dashboard
    /// sebagai `lastError` tanpa menandai koneksi rusak.
    pub warning: Option<String>,
    /// Token hasil refresh (`newTokens` JS asal).
    pub new_tokens: Option<JsonValue>,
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
            warning: None,
            new_tokens: None,
        }
    }
}

fn conn_str<'a>(conn: &'a JsonValue, key: &str) -> &'a str {
    conn.get(key).and_then(JsonValue::as_str).unwrap_or("")
}

fn conn_str_opt<'a>(conn: &'a JsonValue, key: &str) -> Option<&'a str> {
    conn.get(key)
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
}

fn psd_str<'a>(conn: &'a JsonValue, key: &str) -> &'a str {
    conn.get("providerSpecificData")
        .and_then(|d| d.get(key))
        .and_then(JsonValue::as_str)
        .unwrap_or("")
}

/// Baca nilai `PROVIDERS[id][key]` / transport registry sebagai string.
fn reg_field(id: &str, key: &str) -> Option<String> {
    let def = crate::registry::by_id(id)?;
    def.get(key)
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .or_else(|| {
            def.transport()
                .and_then(|t| t.get(key))
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
}

fn reg_obj_field(id: &str, key: &str) -> Option<JsonValue> {
    let def = crate::registry::by_id(id)?;
    def.get(key)
        .map(crate::open_sse_executors::default_executor::registry_value_to_json)
        .or_else(|| {
            def.transport()
                .and_then(|t| t.get(key))
                .map(crate::open_sse_executors::default_executor::registry_value_to_json)
        })
}

/// `oauth` registry sebagai JSON terurai (`PROVIDER_OAUTH[id]` asal).
fn reg_oauth(id: &str) -> JsonValue {
    crate::registry::by_id(id)
        .and_then(|d| d.oauth())
        .map(crate::open_sse_executors::default_executor::registry_value_to_json)
        .unwrap_or(JsonValue::Null)
}

fn oauth_str(id: &str, key: &str) -> String {
    reg_oauth(id)
        .get(key)
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string()
}

fn reg_transport_str(id: &str, key: &str) -> String {
    crate::registry::by_id(id)
        .and_then(|d| d.transport())
        .and_then(|t| t.get(key))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// Konversi `Value` object headers JS -> `Headers` Rust.
fn headers_from_json(obj: Option<&JsonValue>) -> Headers {
    let mut headers = Headers::new();
    if let Some(map) = obj.and_then(JsonValue::as_object) {
        for (k, v) in map {
            if let Some(s) = v.as_str() {
                headers.set(k, s);
            }
        }
    }
    headers
}

fn headers_pairs(headers: &Headers) -> Vec<(String, String)> {
    headers.0.clone()
}

/// `fetchWithConnectionProxy(url, options, effectiveProxy)` asal.
async fn fetch_conn_proxy(
    url: &str,
    method: &str,
    headers: &Headers,
    body: Option<JsonValue>,
    timeout_ms: u64,
    proxy: Option<&JsonValue>,
) -> Result<(u16, String), String> {
    let proxy_obj = proxy.cloned().unwrap_or(JsonValue::Null);
    let vercel = proxy_obj
        .get("vercelRelayUrl")
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    let conn_enabled = proxy_obj
        .get("connectionProxyEnabled")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    let conn_url = proxy_obj
        .get("connectionProxyUrl")
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    if !vercel.is_empty() {
        let p = ProxyOptions::from_json(Some(&proxy_obj));
        let opts = ProxyAwareFetchOptions {
            method: Some(method.to_string()),
            headers: headers.clone(),
            body: body.as_ref().map(|b| match b {
                JsonValue::String(s) => s.clone().into_bytes(),
                other => other.to_string().into_bytes(),
            }),
            ..Default::default()
        };
        let resp = tokio::time::timeout(
            std::time::Duration::from_millis(timeout_ms),
            proxy_aware_fetch(url, &opts, Some(&p)),
        )
        .await
        .map_err(|_| "timed out".to_string())??;
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        return Ok((status, text));
    }
    if conn_enabled && !conn_url.is_empty() {
        let no_proxy = proxy_obj
            .get("connectionNoProxy")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        let p = ProxyOptions {
            connection_proxy_enabled: true,
            connection_proxy_url: Some(conn_url.to_string()),
            connection_no_proxy: Some(no_proxy),
            vercel_relay_url: None,
            strict_proxy: true,
            ..Default::default()
        };
        let opts = ProxyAwareFetchOptions {
            method: Some(method.to_string()),
            headers: headers.clone(),
            body: body.as_ref().map(|b| match b {
                JsonValue::String(s) => s.clone().into_bytes(),
                other => other.to_string().into_bytes(),
            }),
            ..Default::default()
        };
        let resp = tokio::time::timeout(
            std::time::Duration::from_millis(timeout_ms),
            proxy_aware_fetch(url, &opts, Some(&p)),
        )
        .await
        .map_err(|_| "timed out".to_string())??;
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        return Ok((status, text));
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(timeout_ms))
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = match method {
        "POST" => client.post(url),
        "PUT" => client.put(url),
        "DELETE" => client.delete(url),
        "PATCH" => client.patch(url),
        _ => client.get(url),
    };
    for (k, v) in &headers.0 {
        req = req.header(k.as_str(), v.as_str());
    }
    if let Some(b) = &body {
        req = match b {
            JsonValue::String(s) => req.body(s.clone()),
            other => req.body(other.to_string()),
        };
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();
    Ok((status, text))
}

fn err_result(valid: bool, error: &str) -> TestResult {
    let mut r = TestResult::default();
    r.valid = valid;
    r.error = if error.is_empty() {
        None
    } else {
        Some(error.to_string())
    };
    r
}

/// `classifyOAuthProbeResult(res, config, bodyText)` asal.
/// Mengembalikan (valid, error, soft).
pub fn classify_oauth_probe_result(
    status: u16,
    ok: bool,
    accept: &[u16],
    soft_fail: &[(u16, &str)],
) -> (bool, Option<String>, bool) {
    let accepted = ok || accept.contains(&status);
    if !accepted {
        if status == 401 {
            return (false, Some("Token invalid or revoked".into()), false);
        }
        if status == 403 {
            return (false, Some("Access denied".into()), false);
        }
        return (false, Some(format!("API returned {status}")), false);
    }
    if !ok && accept.contains(&status) {
        if let Some((_, msg)) = soft_fail.iter().find(|(s, _)| *s == status) {
            return (true, Some((*msg).to_string()), true);
        }
        return (true, None, false);
    }
    (true, None, false)
}

/// `parseProviderErrorMessage(bodyText, fallback)` asal.
fn parse_provider_error_message(body_text: &str, fallback: &str) -> String {
    if body_text.trim().is_empty() {
        return fallback.to_string();
    }
    if let Ok(parsed) = serde_json::from_str::<JsonValue>(body_text) {
        let message = parsed
            .pointer("/error/message")
            .or_else(|| parsed.get("message"))
            .or_else(|| parsed.get("error"));
        if let Some(m) = message {
            if let Some(s) = m.as_str() {
                if !s.trim().is_empty() {
                    return s.trim().to_string();
                }
            } else if !m.is_null() {
                return m.to_string();
            }
        }
    }
    let trimmed = body_text.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

const CLOUD_CODE_ASSIST_TEST_URL: &str =
    "https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist";
const CLOUD_CODE_ASSIST_TEST_BODY: &str = r#"{"metadata":{"ideType":"IDE_UNSPECIFIED","platform":"PLATFORM_UNSPECIFIED","pluginType":"GEMINI"}}"#;

/// `probeCloudCodeAssistAccess(connection, accessToken, effectiveProxy)` asal.
/// Mengembalikan (valid, error, status).
async fn probe_cloud_code_assist_access(
    conn: &JsonValue,
    access_token: &str,
    proxy: Option<&JsonValue>,
) -> (bool, Option<String>, u16) {
    let user_agent = if conn_str(conn, "provider") == "antigravity" {
        let ua = oauth_str("antigravity", "loadCodeAssistUserAgent");
        if ua.is_empty() {
            "antigravity/hub/2.33.0 darwin/arm64".to_string()
        } else {
            ua
        }
    } else {
        "google-api-nodejs-client/9.15.1 gemini-cli/0.34.0".to_string()
    };
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {access_token}"));
    headers.set("Content-Type", "application/json");
    headers.set("User-Agent", &user_agent);
    match fetch_conn_proxy(
        CLOUD_CODE_ASSIST_TEST_URL,
        "POST",
        &headers,
        Some(JsonValue::String(CLOUD_CODE_ASSIST_TEST_BODY.to_string())),
        15000,
        proxy,
    )
    .await
    {
        Ok((status, text)) => {
            if (200..300).contains(&status) {
                (true, None, status)
            } else {
                (
                    false,
                    Some(parse_provider_error_message(
                        &text,
                        &format!("API returned {status}"),
                    )),
                    status,
                )
            }
        }
        Err(e) => (false, Some(e), 0),
    }
}

/// `probeClineAccessToken(accessToken)` asal -> (status, ok).
async fn probe_cline_access_token(access_token: &str) -> Result<(u16, bool), String> {
    let mut headers =
        crate::open_sse_shared_cline_auth::build_cline_headers(Some(access_token), None);
    headers.set("Accept", "application/json");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = client.get("https://api.cline.bot/api/v1/users/me");
    for (k, v) in &headers.0 {
        req = req.header(k.as_str(), v.as_str());
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    Ok((status, (200..300).contains(&status)))
}

/// `refreshOAuthToken(connection)` asal -> newTokens object.
async fn refresh_oauth_token(conn: &JsonValue) -> Option<JsonValue> {
    let provider = conn_str(conn, "provider").to_string();
    let refresh_token = conn_str(conn, "refreshToken");
    if refresh_token.is_empty() {
        return None;
    }
    let tokens_from = |data: &JsonValue, prefix: &str| -> Option<JsonValue> {
        let at = data
            .get("access_token")
            .or_else(|| data.get("accessToken"))
            .and_then(JsonValue::as_str)?;
        let expires = data
            .get("expires_in")
            .or_else(|| data.get("expiresIn"))
            .cloned()
            .unwrap_or(json!(3600));
        let rt = data
            .get("refresh_token")
            .or_else(|| data.get("refreshToken"))
            .and_then(JsonValue::as_str)
            .unwrap_or(refresh_token)
            .to_string();
        let mut out = json!({
            "accessToken": at,
            "expiresIn": expires,
            "refreshToken": rt,
        });
        if prefix == "apiKey" {
            out["apiKey"] = json!(at);
        }
        Some(out)
    };

    match provider.as_str() {
        "gemini-cli" | "antigravity" => {
            // google token refresh (form POST) — nilai client dari registry.
            let client_id = if provider == "gemini-cli" {
                oauth_str("gemini-cli", "clientId")
            } else {
                oauth_str("antigravity", "clientId")
            };
            let client_secret = if provider == "gemini-cli" {
                oauth_str("gemini-cli", "clientSecret")
            } else {
                oauth_str("antigravity", "clientSecret")
            };
            let refreshed = crate::sse_services::token_refresh::refresh_google_token(
                refresh_token,
                &client_id,
                &client_secret,
            )
            .await?;
            tokens_from(&refreshed, "")
        }
        "codex" | "grok-cli" | "xai" | "nous" => {
            let refreshed =
                crate::sse_services::token_refresh::refresh_token_by_provider(&provider, conn)
                    .await?;
            crate::open_sse_services_oauth_credential_manager::merge_refreshed_credentials(
                &provider,
                Some(conn),
                Some(&refreshed),
                None,
            )
        }
        "claude" => {
            let client_id = oauth_str("claude", "clientId");
            let token_url = oauth_str("claude", "tokenUrl");
            let url = if token_url.is_empty() {
                "https://console.anthropic.com/v1/oauth/token".to_string()
            } else {
                token_url
            };
            let mut headers = Headers::new();
            headers.set("Content-Type", "application/json");
            headers.set("Accept", "application/json");
            let body = json!({
                "grant_type": "refresh_token",
                "refresh_token": refresh_token,
                "client_id": client_id,
            });
            let (status, text) = fetch_conn_proxy(&url, "POST", &headers, Some(body), 15000, None)
                .await
                .ok()?;
            if !(200..300).contains(&status) {
                return None;
            }
            let data: JsonValue = serde_json::from_str(&text).ok()?;
            tokens_from(&data, "")
        }
        "kiro" => {
            let client_id_psd = psd_str(conn, "clientId");
            let client_id_conn = conn_str(conn, "clientId");
            let client_id = if !client_id_psd.is_empty() {
                client_id_psd
            } else {
                client_id_conn
            }
            .to_string();
            let client_secret = {
                let s = psd_str(conn, "clientSecret");
                if s.is_empty() {
                    conn_str(conn, "clientSecret")
                } else {
                    s
                }
            };
            let mut out: JsonValue;
            if !client_id.is_empty() && !client_secret.is_empty() {
                let region_raw = psd_str(conn, "region");
                let region = if region_raw.is_empty() {
                    let r = conn_str(conn, "region");
                    if r.is_empty() {
                        "us-east-1"
                    } else {
                        r
                    }
                } else {
                    region_raw
                };
                let url = format!("https://oidc.{region}.amazonaws.com/token");
                let mut headers = Headers::new();
                headers.set("Content-Type", "application/json");
                let body = json!({
                    "clientId": client_id,
                    "clientSecret": client_secret,
                    "refreshToken": refresh_token,
                    "grantType": "refresh_token",
                });
                let (status, text) =
                    fetch_conn_proxy(&url, "POST", &headers, Some(body), 15000, None)
                        .await
                        .ok()?;
                if !(200..300).contains(&status) {
                    return None;
                }
                let data: JsonValue = serde_json::from_str(&text).ok()?;
                out = tokens_from(&data, "")?;
            } else {
                let social_url = oauth_str("kiro", "socialRefreshUrl");
                let url = if social_url.is_empty() {
                    "https://prod.us-east-1.auth.desktop.kiro.dev/refreshToken".to_string()
                } else {
                    social_url
                };
                let mut headers = Headers::new();
                headers.set("Content-Type", "application/json");
                for (k, v) in crate::open_sse_shared_kiro_identity::build_kiro_identity_headers(
                    Some(conn),
                    None,
                ) {
                    headers.set(&k, &v);
                }
                let body = json!({ "refreshToken": refresh_token });
                let (status, text) =
                    fetch_conn_proxy(&url, "POST", &headers, Some(body), 15000, None)
                        .await
                        .ok()?;
                if !(200..300).contains(&status) {
                    return None;
                }
                let data: JsonValue = serde_json::from_str(&text).ok()?;
                out = tokens_from(&data, "")?;
            }
            out.as_object_mut()?.insert("expiresIn".into(), json!(3600));
            Some(out)
        }
        "cline" => {
            let refresh_url = oauth_str("cline", "refreshUrl");
            let url = if refresh_url.is_empty() {
                "https://api.cline.bot/api/v1/auth/refresh".to_string()
            } else {
                refresh_url
            };
            let mut headers = Headers::new();
            headers.set("Content-Type", "application/json");
            headers.set("Accept", "application/json");
            let body = json!({
                "refreshToken": refresh_token,
                "grantType": "refresh_token",
                "clientType": "extension",
            });
            let (status, text) = fetch_conn_proxy(&url, "POST", &headers, Some(body), 15000, None)
                .await
                .ok()?;
            if !(200..300).contains(&status) {
                return None;
            }
            let payload: JsonValue = serde_json::from_str(&text).ok()?;
            let data = payload.get("data").cloned().unwrap_or(payload);
            let mut out = tokens_from(&data, "")?;
            // expiresAt -> expiresIn detik (asal).
            if let Some(exp) = data.get("expiresAt").and_then(JsonValue::as_str) {
                if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(exp) {
                    let secs = (dt.timestamp() - Utc::now().timestamp()).max(1);
                    out["expiresIn"] = json!(secs);
                }
            }
            Some(out)
        }
        _ => None,
    }
}

/// `OAUTH_TEST_CONFIG` asal sebagai data (bukan hardcode URL baru —
/// nilai persis asal; endpoint grok-cli/kilocode/kimchi dari registry).
struct OauthTestCfg {
    url: Option<String>,
    method: &'static str,
    auth_header: &'static str,
    auth_prefix: &'static str,
    extra: Vec<(&'static str, String)>,
    body: Option<String>,
    accept: &'static [u16],
    soft_fail: &'static [(u16, &'static str)],
    refreshable: bool,
    check_expiry: bool,
    token_exists: bool,
    no_auth: bool,
    use_api_key: bool,
    build_url_iflow: bool,
}

fn oauth_test_config(provider: &str) -> Option<OauthTestCfg> {
    let base = |url: &str| OauthTestCfg {
        url: Some(url.to_string()),
        method: "GET",
        auth_header: "Authorization",
        auth_prefix: "Bearer ",
        extra: Vec::new(),
        body: None,
        accept: &[],
        soft_fail: &[],
        refreshable: false,
        check_expiry: false,
        token_exists: false,
        no_auth: false,
        use_api_key: false,
        build_url_iflow: false,
    };
    match provider {
        "claude" => Some(OauthTestCfg {
            check_expiry: true,
            refreshable: true,
            ..base("")
        }),
        "codex" => {
            let version = reg_field("codex", "cliVersion").unwrap_or_default();
            Some(OauthTestCfg {
                url: Some("https://chatgpt.com/backend-api/codex/responses".into()),
                method: "POST",
                extra: vec![
                    ("Content-Type", "application/json".into()),
                    ("originator", "codex_cli_rs".into()),
                    ("User-Agent", format!("codex_cli_rs/{version}")),
                ],
                body: Some(
                    r#"{"model":"gpt-5.3-codex","input":[],"stream":false,"store":false}"#
                        .to_string(),
                ),
                accept: &[400],
                refreshable: true,
                ..base("")
            })
        }
        "gemini-cli" | "antigravity" => Some(OauthTestCfg {
            url: Some("https://www.googleapis.com/oauth2/v1/userinfo?alt=json".into()),
            refreshable: true,
            ..base("")
        }),
        "github" => Some(OauthTestCfg {
            url: Some("https://api.github.com/user".into()),
            extra: vec![
                ("User-Agent", "9Router".into()),
                ("Accept", "application/vnd.github+json".into()),
            ],
            ..base("")
        }),
        "iflow" => Some(OauthTestCfg {
            method: "GET",
            no_auth: true,
            build_url_iflow: true,
            url: None,
            ..base("")
        }),
        "kiro" => Some(OauthTestCfg {
            check_expiry: true,
            refreshable: true,
            ..base("")
        }),
        "qoder" => Some(OauthTestCfg {
            url: Some("https://openapi.qoder.sh/api/v1/userinfo".into()),
            ..base("")
        }),
        "qoder-cn" => Some(OauthTestCfg {
            url: Some("https://openapi.qoder.com.cn/api/v1/userinfo".into()),
            ..base("")
        }),
        "kimi" | "kimi-coding" => Some(OauthTestCfg {
            check_expiry: true,
            refreshable: true,
            ..base("")
        }),
        "cursor" => Some(OauthTestCfg {
            token_exists: true,
            ..base("")
        }),
        "kilocode" => {
            let api_base = crate::registry::by_id("kilocode")
                .and_then(|d| d.oauth())
                .and_then(|o| o.get("apiBaseUrl"))
                .and_then(crate::registry::Value::as_str)
                .unwrap_or("")
                .to_string();
            Some(OauthTestCfg {
                url: Some(format!("{api_base}/api/profile")),
                ..base("")
            })
        }
        "cline" => Some(OauthTestCfg {
            refreshable: true,
            ..base("")
        }),
        "gitlab" => Some(OauthTestCfg {
            url: Some("https://gitlab.com/api/v4/user".into()),
            ..base("")
        }),
        "codebuddy-cn" | "codebuddy-intl" => Some(OauthTestCfg {
            token_exists: true,
            ..base("")
        }),
        "kimchi" => {
            let url = {
                let u = crate::registry::by_id("kimchi")
                    .and_then(|d| d.oauth())
                    .and_then(|o| o.get("validationUrl"))
                    .and_then(crate::registry::Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if u.is_empty() {
                    "https://api.cast.ai/v1/llm/openai/supported-providers".to_string()
                } else {
                    u
                }
            };
            Some(OauthTestCfg {
                url: Some(url),
                extra: vec![
                    ("Accept", "application/json".into()),
                    ("User-Agent", "kimchi/0.1.40".into()),
                ],
                ..base("")
            })
        }
        "grok-cli" => {
            let user_url = reg_field("grok-cli", "userUrl")
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| reg_transport_str("grok-cli", "userUrl"));
            let url = if user_url.is_empty() {
                "https://cli-chat-proxy.grok.com/v1/user".to_string()
            } else {
                user_url
            };
            let mut extra: Vec<(&'static str, String)> =
                vec![("Accept", "application/json".into())];
            if let Some(h) = reg_obj_field("grok-cli", "headers") {
                if let Some(map) = h.as_object() {
                    // ponytail: kunci statis mengikuti nama header registry grok-cli.
                    for (k, v) in map {
                        if let Some(s) = v.as_str() {
                            extra.push((
                                match k.as_str() {
                                    "User-Agent" => "User-Agent",
                                    "x-grok-client-identifier" => "x-grok-client-identifier",
                                    "x-grok-client-version" => "x-grok-client-version",
                                    "x-xai-token-auth" => "x-xai-token-auth",
                                    _ => continue,
                                },
                                s.to_string(),
                            ));
                        }
                    }
                }
            }
            if extra.len() == 1 {
                extra.push((
                    "User-Agent",
                    crate::open_sse_executors::grok_cli_config::grok_cli_pager_user_agent(),
                ));
                extra.push(("x-xai-token-auth", "xai-grok-cli".into()));
                extra.push(("x-grok-client-identifier", "grok-pager".into()));
                extra.push((
                    "x-grok-client-version",
                    crate::open_sse_executors::grok_cli_config::GROK_CLI_VERSION.to_string(),
                ));
            }
            Some(OauthTestCfg {
                url: Some(url),
                extra,
                refreshable: true,
                accept: &[402],
                soft_fail: &[(
                    402,
                    "Connected, but Grok Build credits are exhausted (spending limit). Add credits or upgrade SuperGrok.",
                )],
                ..base("")
            })
        }
        "muse" => Some(OauthTestCfg {
            url: Some("https://api.meta.ai/v1/models".into()),
            extra: vec![("x-api-version", "1.0.0".into())],
            ..base("")
        }),
        "nous" => Some(OauthTestCfg {
            url: Some(crate::open_sse_services_nous::NOUS_CHAT_COMPLETIONS_URL.to_string()),
            method: "POST",
            extra: vec![("Content-Type", "application/json".into())],
            body: Some(
                json!({
                    "model": crate::open_sse_services_nous::NOUS_VALIDATION_MODEL,
                    "messages": [{"role": "user", "content": "ping"}],
                    "max_tokens": 1,
                    "stream": false,
                })
                .to_string(),
            ),
            refreshable: true,
            use_api_key: true,
            ..base("")
        }),
        _ => None,
    }
}

/// `testOAuthConnection(connection, effectiveProxy)` asal.
async fn test_oauth_connection(conn: &JsonValue, proxy: Option<&JsonValue>) -> TestResult {
    let provider = conn_str(conn, "provider").to_string();
    let Some(config) = oauth_test_config(&provider) else {
        return err_result(false, "Provider test not supported");
    };
    let access_token0 = conn_str(conn, "accessToken");
    if access_token0.is_empty() {
        return err_result(false, "No access token");
    }
    if config.token_exists {
        let mut r = TestResult::default();
        r.valid = true;
        return r;
    }
    let mut access_token = if config.use_api_key {
        let k = conn_str(conn, "apiKey");
        if k.is_empty() {
            access_token0
        } else {
            k
        }
    } else {
        access_token0
    }
    .to_string();
    let mut refreshed = false;
    let mut new_tokens: Option<JsonValue> = None;
    let token_expired =
        crate::open_sse_services_oauth_credential_manager::should_refresh_credentials(
            &provider,
            Some(conn),
            None,
        );
    let has_refresh = !conn_str(conn, "refreshToken").is_empty();
    if config.refreshable && token_expired && has_refresh {
        match refresh_oauth_token(conn).await {
            Some(tokens) => {
                access_token = if config.use_api_key {
                    tokens
                        .get("apiKey")
                        .and_then(JsonValue::as_str)
                        .unwrap_or_else(|| {
                            tokens
                                .get("accessToken")
                                .and_then(JsonValue::as_str)
                                .unwrap_or("")
                        })
                        .to_string()
                } else {
                    tokens
                        .get("accessToken")
                        .and_then(JsonValue::as_str)
                        .unwrap_or("")
                        .to_string()
                };
                refreshed = true;
                new_tokens = Some(tokens);
            }
            None => return err_result(false, "Token expired and refresh failed"),
        }
    }
    if config.check_expiry {
        if refreshed {
            let mut r = TestResult::default();
            r.valid = true;
            r.refreshed = true;
            r.new_tokens = new_tokens;
            return r;
        }
        if token_expired {
            return err_result(false, "Token expired");
        }
        let mut r = TestResult::default();
        r.valid = true;
        return r;
    }
    if provider == "gemini-cli" || provider == "antigravity" {
        let (valid, error, status) =
            probe_cloud_code_assist_access(conn, &access_token, proxy).await;
        if valid {
            let mut r = TestResult::default();
            r.valid = true;
            r.refreshed = refreshed;
            r.new_tokens = new_tokens;
            return r;
        }
        if status == 401 && config.refreshable && !refreshed && has_refresh {
            if let Some(tokens) = refresh_oauth_token(conn).await {
                let tok = tokens
                    .get("accessToken")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("");
                if !tok.is_empty() {
                    let (v2, e2, _) = probe_cloud_code_assist_access(conn, tok, proxy).await;
                    let mut r = TestResult::default();
                    r.valid = v2;
                    r.error = e2;
                    r.refreshed = true;
                    r.new_tokens = Some(tokens);
                    return r;
                }
            }
            return err_result(false, "Token invalid or revoked");
        }
        let mut r = TestResult::default();
        r.valid = false;
        r.error = error;
        r.refreshed = refreshed;
        r.new_tokens = new_tokens;
        return r;
    }
    if provider == "cline" {
        let try_probe = |tok: String| async move {
            match probe_cline_access_token(&tok).await {
                Ok((status, ok)) => {
                    if ok {
                        (true, None::<String>)
                    } else if status == 401 {
                        (false, Some("Token invalid or revoked".to_string()))
                    } else if status == 403 {
                        (false, Some("Access denied".to_string()))
                    } else {
                        (false, Some(format!("API returned {status}")))
                    }
                }
                Err(e) => (false, Some(e)),
            }
        };
        let (v, e) = try_probe(access_token.clone()).await;
        if v || e.as_deref() != Some("Token invalid or revoked") || !has_refresh {
            let mut r = TestResult::default();
            r.valid = v;
            r.error = e;
            r.refreshed = refreshed;
            r.new_tokens = new_tokens;
            return r;
        }
        match refresh_oauth_token(conn).await {
            Some(tokens) => {
                let tok = tokens
                    .get("accessToken")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .to_string();
                if tok.is_empty() {
                    return err_result(false, "Token invalid or revoked");
                }
                let (v2, e2) = try_probe(tok.clone()).await;
                let mut r = TestResult::default();
                r.valid = v2;
                r.error = e2;
                r.refreshed = true;
                r.new_tokens = Some(tokens);
                r
            }
            None => err_result(false, "Token invalid or revoked"),
        }
    } else {
        let build_url = |tok: &str| -> String {
            if config.build_url_iflow {
                format!("https://iflow.cn/api/oauth/getUserInfo?accessToken={tok}")
            } else {
                config.url.clone().unwrap_or_default()
            }
        };
        let mk_headers = |tok: &str| -> Headers {
            let mut h = Headers::new();
            if !config.no_auth {
                h.set(config.auth_header, &format!("{}{tok}", config.auth_prefix));
            }
            for (k, v) in &config.extra {
                h.set(k, v);
            }
            h
        };
        let body_val = config.body.as_ref().map(|s| JsonValue::String(s.clone()));
        let test_url = build_url(&access_token);
        match fetch_conn_proxy(
            &test_url,
            config.method,
            &mk_headers(&access_token),
            body_val.clone(),
            15000,
            proxy,
        )
        .await
        {
            Ok((status, text)) => {
                let ok = (200..300).contains(&status);
                let (valid, error, soft) =
                    classify_oauth_probe_result(status, ok, config.accept, config.soft_fail);
                if valid {
                    let mut r = TestResult::default();
                    r.valid = true;
                    if soft {
                        r.error = error.clone();
                        r.warning = error;
                    }
                    r.refreshed = refreshed;
                    r.new_tokens = new_tokens;
                    return r;
                }
                if status == 401 && config.refreshable && !refreshed && has_refresh {
                    if let Some(tokens) = refresh_oauth_token(conn).await {
                        let retry_token = if config.use_api_key {
                            tokens
                                .get("apiKey")
                                .and_then(JsonValue::as_str)
                                .unwrap_or_else(|| {
                                    tokens
                                        .get("accessToken")
                                        .and_then(JsonValue::as_str)
                                        .unwrap_or("")
                                })
                                .to_string()
                        } else {
                            tokens
                                .get("accessToken")
                                .and_then(JsonValue::as_str)
                                .unwrap_or("")
                                .to_string()
                        };
                        let retry_url = build_url(&retry_token);
                        if let Ok((s2, t2)) = fetch_conn_proxy(
                            &retry_url,
                            config.method,
                            &mk_headers(&retry_token),
                            body_val,
                            15000,
                            proxy,
                        )
                        .await
                        .map(|(s, t)| (s, t))
                        {
                            let ok2 = (200..300).contains(&s2);
                            let _ = t2;
                            let (v2, e2, soft2) = classify_oauth_probe_result(
                                s2,
                                ok2,
                                config.accept,
                                config.soft_fail,
                            );
                            if v2 {
                                let mut r = TestResult::default();
                                r.valid = true;
                                if soft2 {
                                    r.error = e2.clone();
                                    r.warning = e2;
                                }
                                r.refreshed = true;
                                r.new_tokens = Some(tokens);
                                return r;
                            }
                        }
                    }
                    return err_result(false, "Token invalid or revoked");
                }
                let mut r = TestResult::default();
                r.valid = false;
                r.error = error;
                r.refreshed = refreshed;
                r.new_tokens = new_tokens;
                r
            }
            Err(e) => {
                let mut r = TestResult::default();
                r.error = Some(e);
                r.refreshed = refreshed;
                r.new_tokens = new_tokens;
                r
            }
        }
    }
}

/// Probe GET Bearer -> res.ok ? valid : "Invalid API key" (bentuk switch asal).
async fn probe_res_ok(url: &str, api_key: &str, proxy: Option<&JsonValue>) -> TestResult {
    let mut h = Headers::new();
    h.set("Authorization", &format!("Bearer {api_key}"));
    let proxy_owned = proxy.cloned();
    match fetch_conn_proxy(url, "GET", &h, None, 15000, proxy_owned.as_ref()).await {
        Ok((status, _)) => {
            let ok = (200..300).contains(&status);
            TestResult {
                valid: ok,
                error: if ok {
                    None
                } else {
                    Some("Invalid API key".into())
                },
                ..Default::default()
            }
        }
        Err(e) => err_result(false, &e),
    }
}

/// Probe POST Bearer -> status!=401&&!=403 ? valid : err (bentuk switch asal).
async fn probe_res_not401403(
    url: &str,
    method: &str,
    body: Option<JsonValue>,
    err: &'static str,
    api_key: &str,
    proxy: Option<&JsonValue>,
) -> TestResult {
    let mut h = Headers::new();
    h.set("Authorization", &format!("Bearer {api_key}"));
    h.set("content-type", "application/json");
    let proxy_owned = proxy.cloned();
    match fetch_conn_proxy(url, method, &h, body, 15000, proxy_owned.as_ref()).await {
        Ok((status, _)) => {
            let valid = status != 401 && status != 403;
            TestResult {
                valid,
                error: if valid { None } else { Some(err.into()) },
                ..Default::default()
            }
        }
        Err(e) => err_result(false, &e),
    }
}

/// Bedrock credential probe (fetch milik pemanggil persis asal).
async fn probe_bedrock_with_proxy(conn: &JsonValue, proxy: Option<&JsonValue>) -> TestResult {
    let proxy_owned = proxy.cloned().unwrap_or(JsonValue::Null);
    let fetch_fn = |url: String, pairs: Vec<(String, String)>| {
        let proxy_owned = proxy_owned.clone();
        async move {
            let mut headers = Headers::new();
            for (k, v) in &pairs {
                headers.set(k, v);
            }
            fetch_conn_proxy(&url, "GET", &headers, None, 15000, Some(&proxy_owned))
                .await
                .map(
                    |(status, _)| crate::open_sse_executors::bedrock::ProbeOutcome {
                        ok: (200..300).contains(&status),
                        status,
                        error_type_header: String::new(),
                        message: None,
                    },
                )
        }
    };
    match crate::open_sse_executors::bedrock::probe_bedrock_credentials(conn, fetch_fn).await {
        Ok((valid, error)) => {
            let mut r = TestResult::default();
            r.valid = valid;
            r.error = error;
            r
        }
        Err(e) => err_result(false, &e),
    }
}

/// `testApiKeyConnection(connection, effectiveProxy)` asal (switch penuh).
async fn test_apikey_connection(conn: &JsonValue, proxy: Option<&JsonValue>) -> TestResult {
    let provider = conn_str(conn, "provider").to_string();
    let api_key = conn_str(conn, "apiKey").to_string();

    if provider.starts_with("openai-compatible-") {
        let base = psd_str(conn, "baseUrl");
        if base.is_empty() {
            return err_result(false, "Missing base URL");
        }
        let url = format!("{}/models", base.trim_end_matches('/'));
        let mut h = Headers::new();
        h.set("Authorization", &format!("Bearer {api_key}"));
        return match fetch_conn_proxy(&url, "GET", &h, None, 15000, proxy).await {
            Ok((status, _)) => {
                let ok = (200..300).contains(&status);
                TestResult {
                    valid: ok,
                    error: if ok {
                        None
                    } else {
                        Some("Invalid API key or base URL".into())
                    },
                    ..Default::default()
                }
            }
            Err(e) => err_result(false, &e),
        };
    }
    if provider.starts_with("anthropic-compatible-") {
        let base0 = psd_str(conn, "baseUrl");
        if base0.is_empty() {
            return err_result(false, "Missing base URL");
        }
        let mut base = base0.trim_end_matches('/').to_string();
        if base.ends_with("/messages") {
            base.truncate(base.len() - 9);
        }
        let url = format!("{base}/v1/messages");
        let model = conn_str_opt(conn, "defaultModel").unwrap_or("claude-3-haiku-20240307");
        let mut h = Headers::new();
        h.set("x-api-key", &api_key);
        h.set("anthropic-version", "2023-06-01");
        h.set("content-type", "application/json");
        h.set("Authorization", &format!("Bearer {api_key}"));
        let body = json!({
            "model": model, "max_tokens": 1,
            "messages": [{"role": "user", "content": "test"}],
        });
        return match fetch_conn_proxy(&url, "POST", &h, Some(body), 15000, proxy).await {
            Ok((status, _)) => {
                let valid = status != 401 && status != 403;
                TestResult {
                    valid,
                    error: if valid {
                        None
                    } else {
                        Some("Invalid API key or base URL".into())
                    },
                    ..Default::default()
                }
            }
            Err(e) => err_result(false, &e),
        };
    }
    // AWS-signed providers (Bedrock).
    let is_aws = crate::registry::by_id(&provider)
        .and_then(|d| {
            d.get("credentialForm")
                .and_then(crate::registry::Value::as_str)
                .map(str::to_string)
        })
        .as_deref()
        == Some("aws");
    if is_aws {
        return probe_bedrock_with_proxy(conn, proxy).await;
    }
    // Web-cookie providers.
    if crate::open_sse_services_web_identity::has_web_identity_probe(&provider) {
        let identity =
            crate::open_sse_services_web_identity::fetch_web_identity_default(&provider, &api_key)
                .await;
        return match identity.status {
            "valid" => TestResult {
                valid: true,
                ..Default::default()
            },
            "invalid" => err_result(false, identity.error.as_deref().unwrap_or("")),
            _ => TestResult {
                valid: true,
                error: Some(format!(
                    "Could not verify the session: {}",
                    identity.error.as_deref().unwrap_or("")
                )),
                ..Default::default()
            },
        };
    }

    // Helper bentuk probe switch asal: fn bebas probe_res_ok/probe_res_not401403 (di atas).
    let anthropic_body = |model: &str| {
        json!({
            "model": model, "max_tokens": 1,
            "messages": [{"role": "user", "content": "test"}],
        })
    };
    let anthropic_headers = |key: &str| -> Vec<(String, String)> {
        vec![
            ("x-api-key".into(), key.to_string()),
            ("anthropic-version".into(), "2023-06-01".into()),
            ("content-type".into(), "application/json".into()),
        ]
    };

    match provider.as_str() {
        "commandcode" => {
            let mut h = Headers::new();
            h.set("Authorization", &format!("Bearer {api_key}"));
            h.set("Accept", "application/json");
            match fetch_conn_proxy(
                "https://api.commandcode.ai/alpha/whoami?limits=1",
                "GET",
                &h,
                None,
                15000,
                proxy,
            )
            .await
            {
                Ok((status, _)) => {
                    let valid = (200..300).contains(&status);
                    TestResult {
                        valid,
                        error: if valid {
                            None
                        } else if status == 401 || status == 403 {
                            Some("Invalid API key".into())
                        } else {
                            Some(format!("Command Code API error ({status})"))
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "cloudflare-ai" => {
            let account_id = psd_str(conn, "accountId");
            if account_id.is_empty() {
                return err_result(false, "Missing Account ID");
            }
            let default_model =
                crate::open_sse_index::get_default_model("cloudflare-ai").unwrap_or_default();
            let url = format!(
                "https://api.cloudflare.com/client/v4/accounts/{account_id}/ai/v1/chat/completions"
            );
            let mut h = Headers::new();
            h.set("Authorization", &format!("Bearer {api_key}"));
            h.set("Content-Type", "application/json");
            let body = json!({
                "model": default_model,
                "messages": [{"role": "user", "content": "test"}],
                "max_tokens": 1,
            });
            match fetch_conn_proxy(&url, "POST", &h, Some(body), 15000, proxy).await {
                Ok((status, _)) => {
                    let valid = status != 401 && status != 403 && status != 404;
                    TestResult {
                        valid,
                        error: if valid {
                            None
                        } else {
                            Some("Invalid API token or Account ID".into())
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "azure" => {
            let endpoint = psd_str(conn, "azureEndpoint")
                .trim_end_matches('/')
                .to_string();
            let deployment_raw = psd_str(conn, "deployment");
            let deployment = if deployment_raw.is_empty() {
                "gpt-4"
            } else {
                deployment_raw
            };
            let version_raw = psd_str(conn, "apiVersion");
            let api_version = if version_raw.is_empty() {
                "2024-10-01-preview"
            } else {
                version_raw
            };
            let url = format!(
                "{endpoint}/openai/deployments/{deployment}/chat/completions?api-version={api_version}"
            );
            let mut h = Headers::new();
            h.set("api-key", &api_key);
            h.set("Content-Type", "application/json");
            let org = psd_str(conn, "organization");
            if !org.is_empty() {
                h.set("OpenAI-Organization", org);
            }
            let body = json!({
                "messages": [{"role": "user", "content": "test"}],
                "max_completion_tokens": 1,
            });
            match fetch_conn_proxy(&url, "POST", &h, Some(body), 15000, proxy).await {
                Ok((status, _)) => {
                    let valid = status != 401 && status != 403;
                    TestResult {
                        valid,
                        error: if valid {
                            None
                        } else {
                            Some("Invalid API key or Azure configuration".into())
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "openai" => probe_res_ok("https://api.openai.com/v1/models", &api_key, proxy).await,
        "vercel-ai-gateway" => {
            probe_res_ok("https://ai-gateway.vercel.sh/v1/models", &api_key, proxy).await
        }
        "anthropic" => {
            let mut h = Headers::new();
            for (k, v) in anthropic_headers(&api_key) {
                h.set(&k, &v);
            }
            let body = anthropic_body("claude-3-haiku-20240307");
            match fetch_conn_proxy(
                "https://api.anthropic.com/v1/messages",
                "POST",
                &h,
                Some(body),
                15000,
                proxy,
            )
            .await
            {
                Ok((status, _)) => {
                    let valid = status != 401;
                    TestResult {
                        valid,
                        error: if valid {
                            None
                        } else {
                            Some("Invalid API key".into())
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "gemini" => {
            let url = format!("https://generativelanguage.googleapis.com/v1/models?key={api_key}");
            match fetch_conn_proxy(&url, "GET", &Headers::new(), None, 15000, proxy).await {
                Ok((status, _)) => {
                    let ok = (200..300).contains(&status);
                    TestResult {
                        valid: ok,
                        error: if ok {
                            None
                        } else {
                            Some("Invalid API key".into())
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "openrouter" => {
            probe_res_ok("https://openrouter.ai/api/v1/auth/key", &api_key, proxy).await
        }
        "nous" => {
            let probe = crate::open_sse_services_nous::create_nous_api_key_probe(&api_key);
            let url = probe
                .get("url")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string();
            let options = probe.get("options").cloned().unwrap_or(JsonValue::Null);
            let mut h = headers_from_json(options.get("headers"));
            let body_str = options
                .get("body")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string();
            let body = if body_str.is_empty() {
                None
            } else {
                Some(JsonValue::String(body_str))
            };
            for (k, v) in [
                ("Authorization", format!("Bearer {api_key}")),
                ("Content-Type", "application/json".into()),
            ] {
                h.set(k, &v);
            }
            match fetch_conn_proxy(&url, "POST", &h, body, 8000, proxy).await {
                Ok((status, _)) => {
                    let valid = crate::open_sse_services_nous::is_nous_api_key_accepted(status);
                    TestResult {
                        valid,
                        error: if valid {
                            None
                        } else {
                            Some(
                                crate::open_sse_services_nous::get_nous_api_key_validation_error(
                                    status,
                                ),
                            )
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "glm" => {
            let mut h = Headers::new();
            for (k, v) in anthropic_headers(&api_key) {
                h.set(&k, &v);
            }
            match fetch_conn_proxy(
                "https://api.z.ai/api/anthropic/v1/messages",
                "POST",
                &h,
                Some(anthropic_body("glm-4.7")),
                15000,
                proxy,
            )
            .await
            {
                Ok((status, _)) => {
                    let valid = status != 401 && status != 403;
                    TestResult {
                        valid,
                        error: if valid {
                            None
                        } else {
                            Some("Invalid API key".into())
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "glm-cn" => {
            probe_res_not401403(
                "https://open.bigmodel.cn/api/coding/paas/v4/chat/completions",
                "POST",
                Some(anthropic_body("glm-4.7")),
                "Invalid API key",
                &api_key,
                proxy,
            )
            .await
        }
        "minimax" | "minimax-cn" => {
            let url = if provider == "minimax-cn" {
                "https://api.minimaxi.com/anthropic/v1/messages"
            } else {
                "https://api.minimax.io/anthropic/v1/messages"
            };
            let mut h = Headers::new();
            for (k, v) in anthropic_headers(&api_key) {
                h.set(&k, &v);
            }
            match fetch_conn_proxy(
                url,
                "POST",
                &h,
                Some(anthropic_body("minimax-m2")),
                15000,
                proxy,
            )
            .await
            {
                Ok((status, _)) => {
                    let valid = status != 401 && status != 403;
                    TestResult {
                        valid,
                        error: if valid {
                            None
                        } else {
                            Some("Invalid API key".into())
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "kimi" => {
            let mut h = Headers::new();
            for (k, v) in anthropic_headers(&api_key) {
                h.set(&k, &v);
            }
            match fetch_conn_proxy(
                "https://api.kimi.com/coding/v1/messages",
                "POST",
                &h,
                Some(anthropic_body("kimi-latest")),
                15000,
                proxy,
            )
            .await
            {
                Ok((status, _)) => {
                    let valid = status != 401 && status != 403;
                    TestResult {
                        valid,
                        error: if valid {
                            None
                        } else {
                            Some("Invalid API key".into())
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "alicode" | "alicode-intl" | "alims-intl" => {
            let url = if provider == "alicode-intl" {
                "https://coding-intl.dashscope.aliyuncs.com/v1/chat/completions"
            } else if provider == "alims-intl" {
                "https://dashscope-intl.aliyuncs.com/compatible-mode/v1/chat/completions"
            } else {
                "https://coding.dashscope.aliyuncs.com/v1/chat/completions"
            };
            let default_model =
                crate::open_sse_index::get_default_model(&provider).unwrap_or_default();
            probe_res_not401403(
                url,
                "POST",
                Some(anthropic_body(&default_model)),
                "Invalid API key",
                &api_key,
                proxy,
            )
            .await
        }
        "volcengine-ark" | "byteplus" => {
            let base = reg_field(&provider, "baseUrl").unwrap_or_default();
            let default_model =
                crate::open_sse_index::get_default_model(&provider).unwrap_or_default();
            probe_res_not401403(
                &base,
                "POST",
                Some(anthropic_body(&default_model)),
                "Invalid API key",
                &api_key,
                proxy,
            )
            .await
        }
        "deepseek" => probe_res_ok("https://api.deepseek.com/models", &api_key, proxy).await,
        "groq" => probe_res_ok("https://api.groq.com/openai/v1/models", &api_key, proxy).await,
        "mistral" => probe_res_ok("https://api.mistral.ai/v1/models", &api_key, proxy).await,
        "xai" => probe_res_ok("https://api.x.ai/v1/models", &api_key, proxy).await,
        "nvidia" => {
            probe_res_ok(
                "https://integrate.api.nvidia.com/v1/models",
                &api_key,
                proxy,
            )
            .await
        }
        "perplexity" => probe_res_ok("https://api.perplexity.ai/v1/models", &api_key, proxy).await,
        "together" => probe_res_ok("https://api.together.xyz/v1/models", &api_key, proxy).await,
        "fireworks" => {
            probe_res_ok(
                "https://api.fireworks.ai/inference/v1/models",
                &api_key,
                proxy,
            )
            .await
        }
        "cerebras" => probe_res_ok("https://api.cerebras.ai/v1/models", &api_key, proxy).await,
        "cohere" => probe_res_ok("https://api.cohere.ai/v1/models", &api_key, proxy).await,
        "nebius" => probe_res_ok("https://api.studio.nebius.ai/v1/models", &api_key, proxy).await,
        "siliconflow" => {
            probe_res_ok("https://api.siliconflow.com/v1/models", &api_key, proxy).await
        }
        "hyperbolic" => probe_res_ok("https://api.hyperbolic.xyz/v1/models", &api_key, proxy).await,
        "tokenharbor" | "dahl" | "atria" | "agnes" | "bai" | "muse" | "runcrate" | "synthetic" => {
            let url = reg_field(&provider, "validateUrl").unwrap_or_default();
            probe_res_ok(&url, &api_key, proxy).await
        }
        "ollama" => {
            // ponytail: asal fetch langsung tanpa proxy (bukan fetchWithConnectionProxy).
            let mut h = Headers::new();
            h.set("Authorization", &format!("Bearer {api_key}"));
            match fetch_conn_proxy("https://ollama.com/api/tags", "GET", &h, None, 15000, None)
                .await
            {
                Ok((status, _)) => {
                    let ok = (200..300).contains(&status);
                    TestResult {
                        valid: ok,
                        error: if ok {
                            None
                        } else {
                            Some("Invalid API key".into())
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "ollama-local" => {
            let host = crate::open_sse_executors::ollama_local::resolve_ollama_local_host(conn);
            let url = format!("{host}/api/tags");
            match fetch_conn_proxy(&url, "GET", &Headers::new(), None, 15000, None).await {
                Ok((status, _)) => {
                    let ok = (200..300).contains(&status);
                    TestResult {
                        valid: ok,
                        error: if ok {
                            None
                        } else {
                            Some(format!("Ollama not reachable at {host}"))
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "deepgram" => {
            let mut h = Headers::new();
            h.set("Authorization", &format!("Token {api_key}"));
            match fetch_conn_proxy(
                "https://api.deepgram.com/v1/projects",
                "GET",
                &h,
                None,
                15000,
                proxy,
            )
            .await
            {
                Ok((status, _)) => {
                    let ok = (200..300).contains(&status);
                    TestResult {
                        valid: ok,
                        error: if ok {
                            None
                        } else {
                            Some("Invalid API key".into())
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "assemblyai" => {
            probe_res_ok("https://api.assemblyai.com/v1/account", &api_key, proxy).await
        }
        "nanobanana" => {
            probe_res_ok("https://api.nanobananaapi.ai/v1/models", &api_key, proxy).await
        }
        "fal-ai" => {
            let mut h = Headers::new();
            h.set("Authorization", &format!("Key {api_key}"));
            match fetch_conn_proxy(
                "https://api.fal.ai/v1/models?limit=1",
                "GET",
                &h,
                None,
                15000,
                proxy,
            )
            .await
            {
                Ok((status, _)) => {
                    let valid = status != 401 && status != 403;
                    TestResult {
                        valid,
                        error: if valid {
                            None
                        } else {
                            Some("Invalid API key".into())
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "chutes" => probe_res_ok("https://llm.chutes.ai/v1/models", &api_key, proxy).await,
        "grok-web" => {
            // Probe web grok: status 401/403 = cookie invalid, selain itu valid
            // (logika status persis asal; body ping minimal).
            let token = api_key.strip_prefix("sso=").unwrap_or(&api_key).to_string();
            let statsig_id = {
                use base64::{engine::general_purpose::STANDARD, Engine as _};
                STANDARD.encode("e:TypeError: Cannot read properties of null (reading 'children')")
            };
            let mut buf16 = [0u8; 16];
            let mut buf8 = [0u8; 8];
            let _ = getrandom::fill(&mut buf16);
            let _ = getrandom::fill(&mut buf8);
            let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
            let mut h = Headers::new();
            h.set("Accept", "*/*");
            h.set("Content-Type", "application/json");
            h.set("Cookie", &format!("sso={token}"));
            h.set("Origin", "https://grok.com");
            h.set("Referer", "https://grok.com/");
            h.set(
                "User-Agent",
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36",
            );
            h.set("x-statsig-id", &statsig_id);
            h.set("x-xai-request-id", &uuid_v4_like());
            h.set(
                "traceparent",
                &format!("00-{}-{}-00", hex(&buf16), hex(&buf8)),
            );
            let body = json!({
                "temporary": true, "modelName": "grok-4", "message": "ping",
                "fileAttachments": [], "imageAttachments": [], "disableSearch": false,
                "enableImageGeneration": false, "sendFinalMetadata": true,
            });
            match fetch_conn_proxy(
                "https://grok.com/rest/app-chat/conversations/new",
                "POST",
                &h,
                Some(body),
                15000,
                proxy,
            )
            .await
            {
                Ok((status, _)) => {
                    let valid = status != 401 && status != 403;
                    TestResult {
                        valid,
                        error: if valid {
                            None
                        } else {
                            Some("Invalid SSO cookie".into())
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "perplexity-web" => {
            let token = api_key
                .strip_prefix("__Secure-next-auth.session-token=")
                .unwrap_or(&api_key)
                .to_string();
            let mut h = Headers::new();
            h.set(
                "User-Agent",
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36",
            );
            h.set(
                "Cookie",
                &format!("__Secure-next-auth.session-token={token}"),
            );
            match fetch_conn_proxy(
                "https://www.perplexity.ai/api/auth/session",
                "GET",
                &h,
                None,
                15000,
                proxy,
            )
            .await
            {
                Ok((status, text)) => {
                    if !(200..300).contains(&status) {
                        return err_result(false, "Invalid session cookie");
                    }
                    let data: Option<JsonValue> = serde_json::from_str(&text).ok();
                    let valid = data
                        .as_ref()
                        .map(|d| d.get("user").map(|u| !u.is_null()).unwrap_or(false))
                        .unwrap_or(false);
                    TestResult {
                        valid,
                        error: if valid {
                            None
                        } else {
                            Some("Session expired — re-paste cookie".into())
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "opencode" => {
            let mut h = Headers::new();
            h.set("Authorization", "Bearer public");
            h.set("User-Agent", "opencode/1.18.31");
            match fetch_conn_proxy(
                "https://opencode.ai/zen/v1/models",
                "GET",
                &h,
                None,
                15000,
                proxy,
            )
            .await
            {
                Ok((status, _)) => {
                    let ok = (200..300).contains(&status);
                    TestResult {
                        valid: ok,
                        error: if ok {
                            None
                        } else {
                            Some("OpenCode free tier unavailable".into())
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "opencode-go" => {
            let default_model =
                crate::open_sse_index::get_default_model("opencode-go").unwrap_or_default();
            let mut h = Headers::new();
            h.set("Content-Type", "application/json");
            h.set("Authorization", &format!("Bearer {api_key}"));
            let body = json!({
                "model": default_model,
                "messages": [{"role": "user", "content": "ping"}],
                "max_tokens": 1, "stream": false,
            });
            match fetch_conn_proxy(
                "https://opencode.ai/inference/go/openai/v1/chat/completions",
                "POST",
                &h,
                Some(body),
                15000,
                proxy,
            )
            .await
            {
                Ok((status, _)) => {
                    let valid = status != 401 && status != 403;
                    TestResult {
                        valid,
                        error: if valid {
                            None
                        } else {
                            Some("Invalid API key".into())
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "xiaomi-mimo" | "xiaomi-tokenplan" => {
            let base = if provider == "xiaomi-tokenplan" {
                "https://token-plan-sgp.xiaomimimo.com/v1"
            } else {
                "https://api.xiaomimimo.com/v1"
            };
            probe_res_ok(&format!("{base}/models"), &api_key, proxy).await
        }
        "blackbox" => {
            let base = reg_field("blackbox", "baseUrl")
                .map(|b| {
                    b.trim_end_matches("/chat/completions")
                        .trim_end_matches('/')
                        .to_string()
                })
                .filter(|b| !b.is_empty())
                .unwrap_or_else(|| "https://api.blackbox.ai/v1".to_string());
            probe_res_ok(&format!("{base}/models"), &api_key, proxy).await
        }
        "qoder" | "qoder-cn" => {
            let exchange_url = if provider == "qoder-cn" {
                "https://openapi.qoder.com.cn/api/v1/jobToken/exchange"
            } else {
                "https://openapi.qoder.sh/api/v1/jobToken/exchange"
            };
            let raw = api_key.clone();
            let pat = if raw.starts_with("pt-") {
                raw
            } else {
                format!("pt-{raw}")
            };
            let mut h = Headers::new();
            h.set("Content-Type", "application/json");
            h.set("Accept", "application/json");
            h.set("Cosy-Version", "1.0.1");
            h.set("Cosy-ClientType", "5");
            let body = json!({ "personal_token": pat });
            match fetch_conn_proxy(exchange_url, "POST", &h, Some(body), 15000, proxy).await {
                Ok((status, _)) => {
                    let ok = (200..300).contains(&status);
                    TestResult {
                        valid: ok,
                        error: if ok {
                            None
                        } else {
                            Some("Invalid Personal Access Token".into())
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "llm7" => {
            let base = {
                let b = psd_str(conn, "baseUrl");
                if b.is_empty() {
                    "https://api.llm7.io/v1"
                } else {
                    b
                }
            };
            let url = format!("{}/models", base.trim_end_matches('/'));
            let mut hh = Headers::new();
            hh.set("Authorization", &format!("Bearer {api_key}"));
            match fetch_conn_proxy(&url, "GET", &hh, None, 15000, proxy).await {
                Ok((status, _)) => {
                    let ok = (200..300).contains(&status);
                    TestResult {
                        valid: ok,
                        error: if ok {
                            None
                        } else {
                            Some("Invalid API key or base URL".into())
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "sensenova" | "sensenova-intl" => {
            let validate_url = reg_field(&provider, "validateUrl").unwrap_or_default();
            if validate_url.is_empty() {
                return err_result(false, "Provider test not supported");
            }
            let mut h = Headers::new();
            h.set("Authorization", &format!("Bearer {api_key}"));
            h.set("Accept", "application/json");
            match fetch_conn_proxy(&validate_url, "GET", &h, None, 15000, proxy).await {
                Ok((status, _)) => {
                    let valid = (200..300).contains(&status);
                    TestResult {
                        valid,
                        error: if valid {
                            None
                        } else if status == 401 || status == 403 {
                            Some("Invalid API key".into())
                        } else {
                            Some(format!("SenseNova API error ({status})"))
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        "kimchi" => {
            let url = {
                let u = crate::registry::by_id("kimchi")
                    .and_then(|d| d.oauth())
                    .and_then(|o| o.get("validationUrl"))
                    .and_then(crate::registry::Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if u.is_empty() {
                    "https://api.cast.ai/v1/llm/openai/supported-providers".to_string()
                } else {
                    u
                }
            };
            let mut h = Headers::new();
            h.set("Accept", "application/json");
            h.set("Authorization", &format!("Bearer {api_key}"));
            h.set("User-Agent", "kimchi/0.1.40");
            match fetch_conn_proxy(&url, "GET", &h, None, 15000, proxy).await {
                Ok((status, _)) => {
                    let ok = (200..300).contains(&status);
                    TestResult {
                        valid: ok,
                        error: if ok {
                            None
                        } else {
                            Some("Invalid API key".into())
                        },
                        ..Default::default()
                    }
                }
                Err(e) => err_result(false, &e),
            }
        }
        _ => err_result(false, "Provider test not supported"),
    }
}

fn uuid_v4_like() -> String {
    let mut b = [0u8; 16];
    let _ = getrandom::fill(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format!(
        "{}-{}-{}-{}-{}",
        hex_bytes(&b[0..4]),
        hex_bytes(&b[4..6]),
        hex_bytes(&b[6..8]),
        hex_bytes(&b[8..10]),
        hex_bytes(&b[10..16])
    )
}

fn hex_bytes(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn iso_now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// `testSingleConnection(id)` asal — port penuh.
pub async fn test_single_connection(db: &crate::db::driver::DbPool, id: &str) -> TestResult {
    let tested_at = iso_now();
    let conn_opt =
        match crate::db::repos::connectionsRepo::get_provider_connection_by_id(db, id).await {
            Ok(c) => c,
            Err(e) => {
                let mut r = TestResult::default();
                r.error = Some(e.to_string());
                r.tested_at = Some(tested_at);
                return r;
            }
        };
    let Some(conn) = conn_opt else {
        let mut r = TestResult::default();
        r.error = Some("Connection not found".into());
        r.latency_ms = 0;
        r.tested_at = Some(tested_at);
        return r;
    };
    let psd = conn
        .get("providerSpecificData")
        .cloned()
        .unwrap_or(json!({}));
    let effective_proxy =
        crate::stub_lib_network_connectionProxy::resolve_connection_proxy_config(db, &psd).await;
    let conn_enabled = effective_proxy
        .get("connectionProxyEnabled")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    let conn_url = effective_proxy
        .get("connectionProxyUrl")
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    let vercel = effective_proxy
        .get("vercelRelayUrl")
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    if conn_enabled && !conn_url.is_empty() && vercel.is_empty() {
        let proxy_result =
            crate::stub_lib_network_proxyTest::test_proxy_url(Some(conn_url), None, None).await;
        if !proxy_result.ok {
            let proxy_error = proxy_result
                .error
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    format!("Proxy test failed with status {}", proxy_result.status)
                });
            let mut upd = serde_json::Map::new();
            upd.insert("testStatus".into(), json!("error"));
            upd.insert("lastError".into(), json!(proxy_error));
            upd.insert("lastErrorAt".into(), json!(iso_now()));
            let _ = crate::db::repos::connectionsRepo::update_provider_connection(
                db,
                id,
                &JsonValue::Object(upd),
            )
            .await;
            let mut r = TestResult::default();
            r.error = Some(proxy_error);
            r.latency_ms = 0;
            r.tested_at = Some(tested_at);
            return r;
        }
    }

    let start = Instant::now();
    let result =
        if conn_str(&conn, "authType") == "apikey" || conn_str(&conn, "authType") == "cookie" {
            test_apikey_connection(&conn, Some(&effective_proxy)).await
        } else {
            test_oauth_connection(&conn, Some(&effective_proxy)).await
        };
    let latency_ms = start.elapsed().as_millis() as i64;

    let soft_warning = if result.valid {
        result.warning.clone().or_else(|| result.error.clone())
    } else {
        None
    };
    let mut update: serde_json::Map<String, JsonValue> = serde_json::Map::new();
    update.insert(
        "testStatus".into(),
        json!(if result.valid { "active" } else { "error" }),
    );
    update.insert(
        "lastError".into(),
        if result.valid {
            soft_warning
                .clone()
                .map(JsonValue::String)
                .unwrap_or(JsonValue::Null)
        } else {
            result
                .error
                .clone()
                .map(JsonValue::String)
                .unwrap_or(JsonValue::Null)
        },
    );
    update.insert(
        "lastErrorAt".into(),
        if result.valid {
            if soft_warning.is_some() {
                json!(iso_now())
            } else {
                JsonValue::Null
            }
        } else {
            json!(iso_now())
        },
    );
    if result.refreshed {
        if let Some(tokens) = &result.new_tokens {
            let put_str = |key: &str, map: &mut serde_json::Map<String, JsonValue>| {
                if let Some(s) = tokens
                    .get(key)
                    .and_then(JsonValue::as_str)
                    .filter(|s| !s.is_empty())
                {
                    map.insert(key.to_string(), json!(s));
                }
            };
            put_str("accessToken", &mut update);
            put_str("refreshToken", &mut update);
            put_str("apiKey", &mut update);
            put_str("idToken", &mut update);
            put_str("lastRefreshAt", &mut update);
            let has_expires_in = tokens.get("expiresIn").is_some();
            if has_expires_in {
                update.insert(
                    "expiresIn".into(),
                    tokens.get("expiresIn").cloned().unwrap(),
                );
                let secs = tokens
                    .get("expiresIn")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                let exp = Utc::now() + chrono::Duration::milliseconds((secs * 1000.0) as i64);
                update.insert(
                    "expiresAt".into(),
                    json!(exp.to_rfc3339_opts(SecondsFormat::Millis, true)),
                );
            } else if let Some(exp) = tokens.get("expiresAt").and_then(JsonValue::as_str) {
                update.insert("expiresAt".into(), json!(exp));
            }
            if let Some(psd_new) = tokens
                .get("providerSpecificData")
                .and_then(JsonValue::as_object)
            {
                let mut merged = psd.as_object().cloned().unwrap_or_default();
                for (k, v) in psd_new {
                    merged.insert(k.clone(), v.clone());
                }
                update.insert("providerSpecificData".into(), JsonValue::Object(merged));
            }
        }
    }
    let _ = crate::db::repos::connectionsRepo::update_provider_connection(
        db,
        id,
        &JsonValue::Object(update),
    )
    .await;

    let mut out = result;
    out.latency_ms = latency_ms;
    out.tested_at = Some(tested_at);
    out
}

pub fn result_to_json(r: &TestResult) -> JsonValue {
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_utils_seam_default_invalid() {
        assert!(!TestResult::default().valid);
        assert_eq!(
            result_to_json(&TestResult::default())["valid"],
            json!(false)
        );
    }
    #[test]
    fn classify_matches_upstream() {
        let (v, e, s) = classify_oauth_probe_result(402, false, &[402], &[(402, "soft!")]);
        assert!(v && s && e.as_deref() == Some("soft!"));
        let (v, e, _) = classify_oauth_probe_result(401, false, &[], &[]);
        assert!(!v && e.as_deref() == Some("Token invalid or revoked"));
        let (v, e, _) = classify_oauth_probe_result(400, true, &[400], &[]);
        assert!(v && e.is_none());
    }
}
