//! Port dari 9router `open-sse/executors/vertex.js` (185 baris).
//!
//! `VertexExecutor(provider)` untuk `vertex` (Gemini regional/global) dan
//! `vertex-partner` (partner global OpenAI-compatible). URL per provider,
//! envelope request, dan header Bearer mengikuti asal. `execute` asal memakai
//! `proxyAwareFetch` langsung (tanpa loop fallback base); di Rust itu dipetakan
//! ke `crate::open_sse_utils_proxy_fetch` (tree-root executors, koordinator hoist ke `crate::` di main.rs) (lihat header modul proxyFetch).
//!
//! Keputusan tokenRefresh (lihat `open-sse/services/tokenRefresh.rs`):
//! - `parseVertexSaJson` port penuh (parsing JSON murni).
//! - `refreshVertexToken` (JWT RS256 + cache) port penuh di
//!   `open_sse_services_token_refresh`; executor memanggilnya 1:1 (error
//!   "failed to mint" hanya bila mint benar-benar gagal).
//! - `refreshGoogleToken` (ADC `authorized_user`) port penuh: form POST.
//! - `getModelMeta` (`config/providerModels.js` masih stub): lookup `defaultLocation`
//!   dibaca langsung dari `crate::registry` (meta statis yang sama); bila tidak
//!   tersedia, fallback asal `"us-central1"` dipakai dan dilaporkan.
//!
//! ponytail (abort): `signal` JS kini dibawa sebagai
//! `Option<CancellationToken>` dari `req.abort` (clone di trait
//! `execute_streaming`/`execute_json`) dan dipoll di kepala
//! `execute_with_credentials_abort` dan pada tiap batas await
//! (sesudah mint/refresh token, sesudah resolve project, sebelum
//! fetch final); `None` = perilaku lama (signature publik
//! `execute_with_credentials` dipertahankan, delegasi dengan `None`).
//! Titik putus: `refresh_vertex_token`/`refresh_google_token`
//! (services/tokenRefresh), `resolve_project_id`, dan
//! `proxy_aware_fetch` final tidak menerima token — abort hanya
//! terlihat pada cek sebelum/sesudahnya, error konstan values-free
//! `"Request aborted"`.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use serde_json::Value as JsonValue;

use super::base::{credential_str, BaseExecutor};
use super::default_executor::registry_value_to_json;

/// `true` bila token abort klien sudah ter-cancel; `None` = tidak pernah
/// abort (perilaku lama persis).
fn is_aborted(abort: &Option<tokio_util::sync::CancellationToken>) -> bool {
    abort.as_ref().is_some_and(|t| t.is_cancelled())
}

/// `projectIdCache` asal: `{ apiKey -> projectId }` (resolveProjectId).
/// API key hanya sebagai kunci memori, tidak pernah di-log.
static PROJECT_ID_CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn project_id_cache() -> &'static Mutex<HashMap<String, String>> {
    PROJECT_ID_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Baca `credentials.providerSpecificData[key]` (JS truthy string).
fn psd_str<'a>(credentials: &'a JsonValue, key: &str) -> Option<&'a str> {
    credentials
        .get("providerSpecificData")
        .and_then(|d| d.get(key))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
}

/// `parseVertexAdcJson(apiKey)` asal — port 1:1.
pub fn parse_vertex_adc_json(api_key: &str) -> Option<JsonValue> {
    let parsed: JsonValue = serde_json::from_str(api_key).ok()?;
    if parsed.get("type").and_then(JsonValue::as_str) != Some("authorized_user") {
        return None;
    }
    for key in ["client_id", "client_secret", "refresh_token"] {
        let ok = parsed
            .get(key)
            .and_then(JsonValue::as_str)
            .map(|s| !s.is_empty())
            .unwrap_or(false);
        if !ok {
            return None;
        }
    }
    Some(parsed)
}

/// `parseVertexSaJson` (tokenRefresh.js, dip port di services/tokenRefresh.rs).
fn parse_vertex_sa_json_of(credentials: &JsonValue) -> Option<JsonValue> {
    credential_str(credentials, "apiKey")
        .and_then(crate::open_sse_services_token_refresh::parse_vertex_sa_json)
}

/// `getModelMeta(provider, model)?.defaultLocation` — baca dari registry statis.
/// `providerModels.js` Rust masih stub; meta yang sama tersedia di
/// `crate::registry` (`models[].defaultLocation`, mis. Argon `global`).
fn model_default_location(provider: &str, model: &str) -> Option<&'static str> {
    let def = crate::registry::by_id(provider)?;
    let models = def.models()?;
    let base = model.trim_end_matches(|c: char| c == ' ' || c == '\t');
    let base = base
        .rsplit_once('(')
        .filter(|(_, suffix)| suffix.ends_with(')'))
        .map(|(b, _)| b.trim())
        .unwrap_or(base);
    models
        .iter()
        .find(|m| m.get("id").and_then(|v| v.as_str()) == Some(base))
        .and_then(|m| m.get("defaultLocation"))
        .and_then(|v| v.as_str())
}

/// `resolveProjectId(apiKey)` asal: probe jaringan dummy 404 lalu parse
/// `projects/{id}/` dari pesan error. Cache per apiKey persis asal.
/// API key tidak pernah masuk log (hanya kegagalan dikembalikan sebagai None
/// seperti `match?.[1] || null` asal).
pub async fn resolve_project_id(api_key: &str) -> Option<String> {
    if let Ok(guard) = project_id_cache().lock() {
        if let Some(cached) = guard.get(api_key) {
            return Some(cached.clone());
        }
    }
    let probe_url = format!(
        "https://aiplatform.googleapis.com/v1/publishers/google/models/__probe__:generateContent?key={api_key}"
    );
    let response = crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(
        &probe_url,
        &crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions {
            method: Some("POST".to_string()),
            headers: {
                let mut h = crate::open_sse_executors::base::Headers::new();
                h.set("Content-Type", "application/json");
                h
            },
            body: Some(b"{}".to_vec()),
            ..Default::default()
        },
        None,
    )
    .await
    .ok()?;
    let json: Option<JsonValue> = response.json().await.ok();
    let msg = json
        .as_ref()
        .and_then(|j| j.as_array())
        .and_then(|arr| arr.first())
        .and_then(|first| first.get("error"))
        .and_then(|e| e.get("message"))
        .and_then(JsonValue::as_str)
        .or_else(|| {
            json.as_ref()
                .and_then(|j| j.get("error"))
                .and_then(|e| e.get("message"))
                .and_then(JsonValue::as_str)
        })
        .unwrap_or("");
    let project_id = msg
        .split("projects/")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if let Some(project_id) = &project_id {
        if let Ok(mut guard) = project_id_cache().lock() {
            guard.insert(api_key.to_string(), project_id.clone());
        }
    }
    project_id
}

/// `VertexExecutor` (vertex.js) — `BaseExecutor(providerId, PROVIDERS[providerId] || {})`.
#[derive(Clone)]
pub struct VertexExecutor {
    pub provider: String,
    pub base: BaseExecutor,
}

impl VertexExecutor {
    /// `constructor(providerId = "vertex")`.
    pub fn new(provider: &str) -> Self {
        let config = crate::registry::by_id(provider)
            .and_then(|d| d.transport())
            .map(registry_value_to_json);
        VertexExecutor {
            provider: provider.to_string(),
            base: BaseExecutor::new(provider, config),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.provider
    }

    /// `buildUrl(model, stream, urlIndex = 0, credentials)` — port 1:1.
    pub fn build_url(
        &self,
        model: &str,
        stream: bool,
        _url_index: usize,
        credentials: &JsonValue,
    ) -> Result<String, String> {
        let sa_json = parse_vertex_sa_json_of(credentials);
        let adc_json = credential_str(credentials, "apiKey")
            .and_then(parse_vertex_adc_json);
        let has_token = credential_str(credentials, "accessToken").is_some();
        let uses_oauth = sa_json.is_some() || adc_json.is_some() || has_token;
        let raw_key = if uses_oauth {
            None
        } else {
            credential_str(credentials, "apiKey")
        };
        let project_id = sa_json
            .as_ref()
            .and_then(|j| j.get("project_id"))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                adc_json
                    .as_ref()
                    .and_then(|j| j.get("quota_project_id"))
                    .and_then(JsonValue::as_str)
                    .filter(|s| !s.is_empty())
            })
            .or_else(|| psd_str(credentials, "projectId"));

        if self.provider == "vertex-partner" {
            let Some(project_id) = project_id else {
                return Err(
                    "Vertex partner models require a project_id. Add it in providerSpecificData or use Service Account JSON."
                        .to_string(),
                );
            };
            let url = format!(
                "https://aiplatform.googleapis.com/v1/projects/{project_id}/locations/global/endpoints/openapi/chat/completions"
            );
            return Ok(match raw_key {
                Some(key) => format!("{url}?key={key}"),
                None => url,
            });
        }

        let action = if stream {
            "streamGenerateContent"
        } else {
            "generateContent"
        };

        if uses_oauth {
            let Some(project_id) = project_id else {
                return Err(
                    "Vertex OAuth/ADC requires a project_id. Add quota_project_id to your ADC JSON or set providerSpecificData.projectId."
                        .to_string(),
                );
            };
            let location = psd_str(credentials, "location")
                .or_else(|| model_default_location(&self.provider, model))
                .unwrap_or("us-central1");
            let mut url = format!(
                "https://aiplatform.googleapis.com/v1/projects/{project_id}/locations/{location}/publishers/google/models/{model}:{action}"
            );
            if stream {
                url.push_str("?alt=sse");
            }
            return Ok(url);
        }

        let location = psd_str(credentials, "location").unwrap_or("global");
        let mut url = match project_id {
            Some(project_id) => format!(
                "https://aiplatform.googleapis.com/v1/projects/{project_id}/locations/{location}/publishers/google/models/{model}:{action}"
            ),
            None => format!(
                "https://aiplatform.googleapis.com/v1/publishers/google/models/{model}:{action}"
            ),
        };
        if stream {
            url.push_str("?alt=sse");
        }
        if let Some(key) = raw_key {
            url.push_str(if stream { "&key=" } else { "?key=" });
            url.push_str(key);
        }
        Ok(url)
    }

    /// `buildHeaders(credentials, stream = true)` — port 1:1: Bearer hanya
    /// dari `accessToken` yang sudah ada (raw key pergi ke URL `?key=`).
    pub fn build_headers(
        &self,
        credentials: &JsonValue,
        stream: bool,
    ) -> crate::open_sse_executors::base::Headers {
        let mut headers = crate::open_sse_executors::base::Headers::new();
        headers.set("Content-Type", "application/json");
        if let Some(token) = credential_str(credentials, "accessToken") {
            headers.set("Authorization", &format!("Bearer {token}"));
        }
        if stream {
            headers.set("Accept", "text/event-stream");
        }
        headers
    }

    /// `refreshCredentials(credentials, log)` asal: hanya jalur SA JSON.
    /// Kegagalan mint -> None; pemanggil memakai kredensial lama persis
    /// asal bila result null.
    pub async fn refresh_credentials(&self, credentials: &JsonValue) -> Option<JsonValue> {
        let sa_json = parse_vertex_sa_json_of(credentials)?;
        let proxy_options =
            crate::open_sse_services_token_refresh::proxy_options_from_credentials(Some(credentials));
        let (access_token, expires_at) =
            crate::open_sse_services_token_refresh::refresh_vertex_token(&sa_json, proxy_options.as_ref()).await?;
        Some(serde_json::json!({
            "accessToken": access_token,
            "expiresAt": expires_at,
        }))
    }

    /// `execute({model, body, stream, credentials, signal, log, proxyOptions})`
    /// — port 1:1 lewat `proxy_aware_fetch`. Transform: identitas asal
    /// (`BaseExecutor.transformRequest` tidak di-override vertex.js).
    pub async fn execute_with_credentials(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        mut credentials: JsonValue,
        proxy_options: Option<&JsonValue>,
    ) -> Result<reqwest::Response, String> {
        self.execute_with_credentials_abort(model, body, stream, credentials, proxy_options, None)
            .await
    }

    async fn execute_with_credentials_abort(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        mut credentials: JsonValue,
        proxy_options: Option<&JsonValue>,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        if is_aborted(&abort) {
            return Err("Request aborted".to_string());
        }
        let sa_json = parse_vertex_sa_json_of(&credentials);
        let adc_json = credential_str(&credentials, "apiKey")
            .map(str::to_string)
            .and_then(|k| parse_vertex_adc_json(&k));
        let refresh_proxy = proxy_options
            .map(|v| crate::open_sse_utils_proxy_fetch::ProxyOptions::from_json(Some(v)));

        // SA JSON flow: mint Bearer token via JWT assertion (cached).
        // Persis asal: token selalu di-mint ulang di sini; gagal -> throw
        // error asal (bukan memakai accessToken lama diam-diam).
        if let Some(sa) = &sa_json {
            match crate::open_sse_services_token_refresh::refresh_vertex_token(sa, refresh_proxy.as_ref()).await {
                Some((token, _expires_at)) if !token.is_empty() => {
                    if let Some(obj) = credentials.as_object_mut() {
                        obj.insert("accessToken".to_string(), JsonValue::String(token));
                    }
                }
                _ => {
                    return Err(
                        "Vertex: failed to mint access token from Service Account JSON".to_string(),
                    );
                }
            }
        }

        if is_aborted(&abort) {
            return Err("Request aborted".to_string());
        }

        // ADC user credential flow: refresh Bearer via Google OAuth2 endpoint.
        if let Some(adc) = &adc_json {
            let refresh_token = adc
                .get("refresh_token")
                .and_then(JsonValue::as_str)
                .unwrap_or("");
            let client_id = adc.get("client_id").and_then(JsonValue::as_str).unwrap_or("");
            let client_secret = adc
                .get("client_secret")
                .and_then(JsonValue::as_str)
                .unwrap_or("");
            match crate::open_sse_services_token_refresh::refresh_google_token(
                refresh_token,
                client_id,
                client_secret,
                refresh_proxy.as_ref(),
            )
            .await
            {
                Some(refreshed) => {
                    if let Some(token) = refreshed.get("accessToken").and_then(JsonValue::as_str) {
                        if let Some(obj) = credentials.as_object_mut() {
                            obj.insert(
                                "accessToken".to_string(),
                                JsonValue::String(token.to_string()),
                            );
                        }
                    }
                }
                None => {
                    return Err(
                        "Vertex: failed to refresh access token from ADC JSON (authorized_user)"
                            .to_string(),
                    );
                }
            }
        }

        if is_aborted(&abort) {
            return Err("Request aborted".to_string());
        }

        // vertex-partner dengan raw key: auto-resolve project_id bila belum ada.
        if self.provider == "vertex-partner"
            && sa_json.is_none()
            && adc_json.is_none()
            && psd_str(&credentials, "projectId").is_none()
        {
            let api_key = credential_str(&credentials, "apiKey").unwrap_or("");
            let Some(project_id) = resolve_project_id(api_key).await else {
                return Err(
                    "Vertex: could not resolve project_id from API key. Please add it manually in provider settings."
                        .to_string(),
                );
            };
            tracing::debug!(target: "VERTEX", "Resolved project_id: {project_id}");
            let mut psd = credentials
                .get("providerSpecificData")
                .cloned()
                .filter(|v| v.is_object())
                .unwrap_or_else(|| JsonValue::Object(serde_json::Map::new()));
            if let Some(obj) = psd.as_object_mut() {
                obj.insert(
                    "projectId".to_string(),
                    JsonValue::String(project_id),
                );
            }
            if let Some(obj) = credentials.as_object_mut() {
                obj.insert("providerSpecificData".to_string(), psd);
            }
        }

        if is_aborted(&abort) {
            return Err("Request aborted".to_string());
        }
        let url = self.build_url(model, stream, 0, &credentials)?;
        let headers = self.build_headers(&credentials, stream);
        let body_str = serde_json::to_string(body)
            .map_err(|e| format!("serialize request body: {e}"))?;
        let options = crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions::new(
            headers,
            Some(body_str.into_bytes()),
        );
        let proxy_opts = proxy_options
            .map(|v| crate::open_sse_utils_proxy_fetch::ProxyOptions::from_json(Some(v)));
        crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(
            &url,
            &options,
            proxy_opts.as_ref(),
        )
        .await
    }

    async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        self.execute_with_credentials_abort(model, body, stream, credentials.clone(), None, abort)
            .await
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for VertexExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, true, &req.credentials, Some(req.abort.clone()))
            .await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, false, &req.credentials, Some(req.abort.clone()))
            .await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/vertex.js"
}
