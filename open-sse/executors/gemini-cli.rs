//! Port dari 9router `open-sse/executors/gemini-cli.js` (89 baris).
//!
//! `GeminiCLIExecutor extends BaseExecutor` dengan
//! `super("gemini-cli", PROVIDERS["gemini-cli"])`. Override:
//! `buildUrl` (`:streamGenerateContent?alt=sse` / `:generateContent`),
//! `buildHeaders` (Bearer + User-Agent per-model + X-Goog-Api-Client +
//! Accept per stream), `transformRequest` (bungkus `{project, model,
//! request}` kecuali body sudah punya `request` dan `model`),
//! `parseError` (RetryInfo hanya 429), `refreshCredentials` (form POST).
//!
//! Perbedaan yang dipaksa port:
//! - State JS `_currentModel` (disimpan `transformRequest`, dibaca
//!   `buildHeaders`) diteruskan eksplisit sebagai argumen `model` pada
//!   closure di `execute_with` — tanpa mutable global baru.
//! - `geminiCLIUserAgent()` (config/appConstants.js) BELUM ada di tree
//!   Rust (`appConstants.rs` masih stub). [`gemini_cli_user_agent`]
//!   lokal mengikuti asal persis: versi dari registry `cliVersion`,
//!   platform/arch Node dipetakan dari `std::env::consts`
//!   (darwin/win32; x86_64->x64, aarch64->arm64, ia32->x86).
//! - `OAUTH_ENDPOINTS.google.token` juga belum ada di tree Rust;
//!   endpoint yang sama tersedia sebagai `oauth.tokenUrl` pada
//!   registry gemini-cli (`https://oauth2.googleapis.com/token`) dan
//!   dipakai `refresh_credentials` dari sana.
//! - `Authorization: Bearer ${credentials.accessToken}` asal menghasilkan
//!   "Bearer undefined" bila token absen; di Rust mengikuti preseden
//!   `default.rs`: header tetap diset dengan nilai kosong.
//!
//! Nama fungsi mengikuti mapping JS: `buildUrl -> build_url`,
//! `buildHeaders -> build_headers`, `transformRequest -> transform_request`,
//! `parseError -> parse_error`, `refreshCredentials -> refresh_credentials`.

#![allow(dead_code)]

use serde_json::Value as JsonValue;

use super::base::{credential_str, BaseExecutor, ExecuteArgs, Headers};
use super::default_executor::registry_value_to_json;

/// `GEMINI_CLI_API_CLIENT` lokal bila registry tidak menyediakannya
/// (asal: `PROVIDERS["gemini-cli"]?.apiClient`).
const GEMINI_CLI_API_CLIENT_FALLBACK: &str = "google-genai-sdk/1.41.0 gl-node/v22.19.0";

/// `geminiCLIArch()` (appConstants.js): Node `ia32` -> "x86", lainnya apa adanya.
/// Pemetaan dari `std::env::consts::ARCH` (Rust) ke string Node `arch()`.
fn gemini_cli_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        // Node melaporkan "ia32" untuk x86 32-bit; geminiCLIArch memetakannya ke "x86".
        "x86" => "x86",
        other => other,
    }
}

/// Node `platform()` dari `std::env::consts::OS` Rust.
fn node_platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    }
}

/// `geminiCLIUserAgent(model)` (config/appConstants.js asal) — port lokal
/// karena `appConstants.rs` belum diport. Format persis asal:
/// `GeminiCLI/${version}/${model || "unknown"} (${platform}; ${arch}; terminal)`.
pub fn gemini_cli_user_agent(model: &str, cli_version: &str) -> String {
    let model = if model.is_empty() { "unknown" } else { model };
    format!(
        "GeminiCLI/{cli_version}/{model} ({}; {}; terminal)",
        node_platform(),
        gemini_cli_arch()
    )
}

/// JS truthiness untuk nilai JSON (`body.request`, `body.model`, ...):
/// null/undefined/false/0/"" = falsy; array/object selalu truthy.
fn js_truthy(value: Option<&JsonValue>) -> bool {
    match value {
        None | Some(JsonValue::Null) | Some(JsonValue::Bool(false)) => false,
        Some(JsonValue::Bool(true)) => true,
        Some(JsonValue::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Some(JsonValue::String(s)) => !s.is_empty(),
        Some(JsonValue::Array(_)) | Some(JsonValue::Object(_)) => true,
    }
}

/// `percent-encode` untuk `application/x-www-form-urlencoded`
/// (serialisasi `URLSearchParams` JS: spasi -> `+`, unreserved dipertahankan).
fn form_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// `GeminiCLIExecutor` (gemini-cli.js) — `BaseExecutor("gemini-cli")`
/// langsung (bukan DefaultExecutor).
#[derive(Clone)]
pub struct GeminiCliExecutor {
    pub base: BaseExecutor,
}

impl GeminiCliExecutor {
    /// `constructor()`: `super("gemini-cli", PROVIDERS["gemini-cli"])`.
    pub fn new() -> Self {
        let config = crate::registry::by_id("gemini-cli")
            .and_then(|d| d.transport())
            .map(registry_value_to_json);
        GeminiCliExecutor {
            base: BaseExecutor::new("gemini-cli", config),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `buildUrl(model, stream, urlIndex = 0)`: `` `${baseUrl}:${action}` ``.
    pub fn build_url(
        &self,
        _model: &str,
        stream: bool,
        _url_index: usize,
        _credentials: &JsonValue,
    ) -> Result<String, String> {
        let action = if stream {
            "streamGenerateContent?alt=sse"
        } else {
            "generateContent"
        };
        let base_url = self
            .base
            .cfg_str("baseUrl")
            .ok_or_else(|| "provider gemini-cli has no baseUrl in registry".to_string())?;
        Ok(format!("{base_url}:{action}"))
    }

    /// `buildHeaders(credentials, stream = true)` — urutan header persis asal.
    /// Model (`_currentModel` di JS) diteruskan eksplisit dari `execute_with`.
    pub fn build_headers(&self, credentials: &JsonValue, stream: bool, model: &str) -> Headers {
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/json");
        let token = credential_str(credentials, "accessToken").unwrap_or("");
        headers.set("Authorization", &format!("Bearer {token}"));
        let version = self.base.cfg_str("cliVersion").unwrap_or("");
        headers.set("User-Agent", &gemini_cli_user_agent(model, version));
        headers.set(
            "X-Goog-Api-Client",
            self.base
                .cfg_str("apiClient")
                .unwrap_or(GEMINI_CLI_API_CLIENT_FALLBACK),
        );
        headers.set(
            "Accept",
            if stream {
                "text/event-stream"
            } else {
                "application/json"
            },
        );
        headers
    }

    /// `transformRequest(model, body, stream, credentials)`:
    /// bila body sudah punya `request` dan `model` (truthy), kembalikan
    /// apa adanya; selain itu bungkus `{project, model, request: body}`.
    /// `project`: `credentials.projectId || body?.project` — bila keduanya
    /// falsy, key dihilangkan (JS: nilai `undefined` hilang saat serialisasi).
    pub fn transform_request(
        &self,
        model: &str,
        body: &JsonValue,
        _stream: bool,
        credentials: &JsonValue,
    ) -> JsonValue {
        if js_truthy(body.get("request")) && js_truthy(body.get("model")) {
            return body.clone();
        }
        let project = match credentials.get("projectId") {
            Some(v) if js_truthy(Some(v)) => Some(v.clone()),
            _ => match body.get("project") {
                Some(v) if js_truthy(Some(v)) => Some(v.clone()),
                _ => None,
            },
        };
        let mut wrapped = serde_json::Map::new();
        if let Some(project) = project {
            wrapped.insert("project".to_string(), project);
        }
        wrapped.insert("model".to_string(), JsonValue::String(model.to_string()));
        wrapped.insert("request".to_string(), body.clone());
        JsonValue::Object(wrapped)
    }

    /// `parseError(response, bodyText)`: base + `retryAfter` dari
    /// `RetryInfo.retryDelay`, hanya untuk status 429.
    pub fn parse_error(status: u16, body_text: &str) -> JsonValue {
        let mut base = BaseExecutor::parse_error(status, body_text);
        if status != 429 || body_text.is_empty() {
            return base;
        }
        if let Ok(parsed) = serde_json::from_str::<JsonValue>(body_text) {
            if let Some(details) = parsed
                .get("error")
                .and_then(|e| e.get("details"))
                .and_then(JsonValue::as_array)
            {
                for d in details {
                    if d.get("@type").and_then(JsonValue::as_str)
                        == Some("type.googleapis.com/google.rpc.RetryInfo")
                    {
                        if let Some(retry_delay) = d.get("retryDelay") {
                            if js_truthy(Some(retry_delay)) {
                                if let Some(obj) = base.as_object_mut() {
                                    obj.insert("retryAfter".to_string(), retry_delay.clone());
                                }
                                break;
                            }
                        }
                    }
                }
            }
        }
        base
    }

    /// `refreshCredentials(credentials)`: form POST ke token endpoint.
    /// Endpoint dibaca dari registry `oauth.tokenUrl` (nilai sama dengan
    /// `OAUTH_ENDPOINTS.google.token` asal yang belum ada di tree Rust).
    /// Kegagalan apa pun -> `None` (pemanggil pakai kredensial lama).
    pub async fn refresh_credentials(&self, credentials: &JsonValue) -> Option<JsonValue> {
        let refresh_token = credential_str(credentials, "refreshToken")?;
        let token_url = crate::registry::by_id("gemini-cli")
            .and_then(|d| d.oauth_token_url())?;
        let client_id = self.base.cfg_str("clientId").unwrap_or("");
        let client_secret = self.base.cfg_str("clientSecret").unwrap_or("");
        let body = format!(
            "grant_type={}&refresh_token={}&client_id={}&client_secret={}",
            form_encode("refresh_token"),
            form_encode(refresh_token),
            form_encode(client_id),
            form_encode(client_secret),
        );
        let response = reqwest::Client::new()
            .post(token_url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Accept", "application/json")
            .body(body)
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let tokens: JsonValue = response.json().await.ok()?;
        tracing::info!(target: "TOKEN", "Gemini CLI refreshed");
        let project_id = credentials.get("projectId").cloned();
        let mut out = serde_json::Map::new();
        out.insert(
            "accessToken".to_string(),
            tokens
                .get("access_token")
                .cloned()
                .unwrap_or(JsonValue::Null),
        );
        out.insert(
            "refreshToken".to_string(),
            match tokens.get("refresh_token") {
                Some(v) if js_truthy(Some(v)) => v.clone(),
                _ => JsonValue::String(refresh_token.to_string()),
            },
        );
        out.insert(
            "expiresIn".to_string(),
            tokens.get("expires_in").cloned().unwrap_or(JsonValue::Null),
        );
        out.insert(
            "projectId".to_string(),
            project_id.unwrap_or(JsonValue::Null),
        );
        Some(JsonValue::Object(out))
    }

    async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        // Body diteruskan apa adanya ke transformRequest (tanpa sisipan
        // model/stream seperti pola DefaultExecutor): pembungkus Cloud Code
        // Assist di transformRequest adalah satu-satunya modifikasi asal.
        let me = self.clone();
        let result = self
            .base
            .execute_with(
                ExecuteArgs {
                    model,
                    body,
                    stream,
                    credentials,
                    provider_overrides: None,
                    abort,
                },
                {
                    let me = me.clone();
                    move |m, s, idx, c| me.build_url(m, s, idx, c)
                },
                {
                    let me = me.clone();
                    move |c, s, _url, m, _b| Ok(me.build_headers(c, s, m))
                },
                {
                    let me = me.clone();
                    move |m, b, s, c| me.transform_request(m, b, s, c)
                },
            )
            .await?;
        Ok(result.response)
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for GeminiCliExecutor {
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
    "open-sse/executors/gemini-cli.js"
}
