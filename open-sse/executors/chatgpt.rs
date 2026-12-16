//! Port dari 9router `open-sse/executors/chatgpt.js` (108 baris).
//!
//! `ChatGptExecutor extends BaseExecutor` dengan
//! `super("chatgpt", PROVIDERS.chatgpt)`. `execute` (bukan hanya
//! `transformRequest`) di-override:
//! 1. cek scope plan (`hasChatGptPlanScope`) -> 403 bila tidak ada,
//! 2. `prepareChatGptRequest` gagal -> 400,
//! 3. sukses -> `super.execute({...input, stream: true})`.
//!
//! `prepareChatGptRequest(model, source)` dipertahankan persis: salin
//! source, set `model`/`store:false`/`stream:true`, hapus key berawalan
//! `_` dan field `OMIT_FIELDS`, input string -> array user, role
//! `system` -> `developer` (plus `checkTools` pada item
//! `additional_tools`), tools klien (function/custom) dipindah ke
//! `input[0]` sebagai `additional_tools`, hosted tools (web_search*)
//! tetap. `checkTools` menolak depth > 5 dan tipe tak dikenal.
//!
//! Perbedaan yang dipaksa port:
//! - `errorResponse(status, message)` (utils/error.js) dibangun sebagai
//!   `reqwest::Response` lewat `axum::http::Response` (pola
//!   `claude.rs::rebuild_response`), body mengikuti `buildErrorBody`:
//!   `{error:{message,type,code}}`, type/code dari `ERROR_TYPES` asal
//!   (400 invalid_request_error/bad_request, 403
//!   permission_error/insufficient_quota).
//! - `refreshCredentials` memanggil `refreshProviderCredentials`
//!   (services/oauthCredentialManager.js) yang BELUM terport
//!   (`oauthCredentialManager.rs` masih stub): kembalikan `None`.
//!   ponytail: sambungkan saat oauthCredentialManager terport.
//! - `hasChatGptPlanScope` memakai `crate::oauth::providers::chatgpt::has_chatgpt_plan_scope`
//!   (`src/lib/oauth/providers/chatgpt.rs`, signature `(&[String]) -> bool`).
//!   JS membaca `credentials.providerSpecificData.scopes` apa adanya
//!   (string apa pun -> `Array.isArray` false -> scope tidak ok).
//! - `super.execute(stream=true)` selalu streaming, termasuk jalur
//!   `execute_json` kontrak trait (asal `execute` tidak membedakan).
//!
//! Nama fungsi mengikuti mapping JS: `prepareChatGptRequest ->
//! prepare_chatgpt_request`, `checkTools -> check_tools`,
//! `isRecord -> is_record`, `errorResponse -> error_response`.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use super::base::{credential_str, BaseExecutor, ExecuteArgs, Headers};
use super::default_executor::registry_value_to_json;

/// `OMIT_FIELDS` (chatgpt.js): param yang ditolak endpoint plan ChatGPT.
pub const OMIT_FIELDS: &[&str] = &[
    "background",
    "conversation",
    "max_output_tokens",
    "max_tokens",
    "max_completion_tokens",
    "max_tool_calls",
    "metadata",
    "moderation",
    "multi_agent",
    "prompt",
    "prompt_cache_retention",
    "safety_identifier",
    "temperature",
    "top_logprobs",
    "top_p",
    "truncation",
    "user",
    "previous_response_id",
];

/// `HOSTED_TOOL_TYPES`: tools yang dieksekusi server-side oleh ChatGPT.
pub const HOSTED_TOOL_TYPES: &[&str] = &["web_search", "web_search_preview"];

/// `CLIENT_TOOL_TYPES`: tools yang dieksekusi klien; dipindah ke additional_tools.
pub const CLIENT_TOOL_TYPES: &[&str] = &["function", "custom"];

fn is_record(value: &JsonValue) -> bool {
    value.is_object()
}

/// `String(item.type || "")` JS untuk nilai JSON apa pun.
fn js_string(value: &JsonValue) -> String {
    match value {
        JsonValue::String(s) => s.clone(),
        JsonValue::Null => String::new(),
        JsonValue::Bool(b) => b.to_string(),
        JsonValue::Number(n) => {
            let f = n.as_f64().unwrap_or(0.0);
            if f == f.trunc() && f.abs() < 1e21 {
                format!("{}", f as i64)
            } else {
                n.to_string()
            }
        }
        other => other.to_string(),
    }
}

/// `type.slice(0, 60)` JS: potong 60 unit UTF-16 — di Rust potong 60 char
/// (tipe tool ASCII pada praktiknya; beda hanya untuk input non-ASCII).
fn slice_60(s: &str) -> String {
    s.chars().take(60).collect()
}

/// `checkTools(tools, depth = 0)` — port 1:1.
pub fn check_tools(tools: &JsonValue, depth: u32) -> Result<(), String> {
    let Some(items) = tools.as_array() else {
        return Err("Invalid ChatGPT tools.".to_string());
    };
    if depth > 5 {
        return Err("Invalid ChatGPT tools.".to_string());
    }
    for item in items {
        if !is_record(item) {
            return Err("Invalid ChatGPT tools.".to_string());
        }
        let type_value = item.get("type").cloned().unwrap_or(JsonValue::Null);
        let type_str = js_string(&type_value);
        if type_str == "namespace" {
            let nested = item.get("tools").cloned().unwrap_or(JsonValue::Null);
            check_tools(&nested, depth + 1)?;
        } else if !HOSTED_TOOL_TYPES.contains(&type_str.as_str())
            && !CLIENT_TOOL_TYPES.contains(&type_str.as_str())
        {
            return Err(format!(
                "ChatGPT does not support tool type: {}",
                slice_60(&type_str)
            ));
        }
    }
    Ok(())
}

/// `prepareChatGptRequest(model, source)` — port 1:1. Mengembalikan
/// `Err(String)` dengan pesan asal bila `checkTools` menolak.
pub fn prepare_chatgpt_request(model: &str, source: &JsonValue) -> Result<JsonValue, String> {
    // const body = { ...(source || {}), model, store: false, stream: true }
    let mut body_map: Map<String, JsonValue> = match source.as_object() {
        Some(obj) => obj.clone(),
        None => Map::new(),
    };
    body_map.insert("model".to_string(), JsonValue::String(model.to_string()));
    body_map.insert("store".to_string(), JsonValue::Bool(false));
    body_map.insert("stream".to_string(), JsonValue::Bool(true));
    let mut body = JsonValue::Object(body_map);

    // for (const key of Object.keys(body)) if (key.startsWith("_")) delete body[key];
    if let Some(obj) = body.as_object_mut() {
        let drop_keys: Vec<String> = obj
            .keys()
            .filter(|k| k.starts_with('_'))
            .cloned()
            .collect();
        for key in drop_keys {
            obj.remove(&key);
        }
        // for (const key of OMIT_FIELDS) delete body[key];
        for key in OMIT_FIELDS {
            obj.remove(*key);
        }
    }

    // input: string -> [{role:"user", content}], array -> apa adanya, lain -> []
    let input_raw = body.get("input").cloned().unwrap_or(JsonValue::Null);
    let input_items: Vec<JsonValue> = match &input_raw {
        JsonValue::String(s) => vec![json!({ "role": "user", "content": s })],
        JsonValue::Array(arr) => arr.clone(),
        _ => Vec::new(),
    };
    // body.input = input.map(...)
    let mut mapped_input: Vec<JsonValue> = Vec::with_capacity(input_items.len());
    for value in &input_items {
        if !is_record(value) {
            mapped_input.push(value.clone());
            continue;
        }
        let item = value.clone();
        if item.get("type").and_then(JsonValue::as_str) == Some("additional_tools") {
            let tools_value = item.get("tools").cloned().unwrap_or(JsonValue::Null);
            check_tools(&tools_value, 0)?;
        }
        if item.get("role").and_then(JsonValue::as_str) == Some("system") {
            let mut next = item.clone();
            if let Some(obj) = next.as_object_mut() {
                obj.insert("role".to_string(), JsonValue::String("developer".to_string()));
            }
            mapped_input.push(next);
        } else {
            mapped_input.push(item);
        }
    }
    if let Some(obj) = body.as_object_mut() {
        obj.insert("input".to_string(), JsonValue::Array(mapped_input));
    }

    // if (body.tools !== undefined) { ... }
    if let Some(tools_value) = body.get("tools").cloned() {
        check_tools(&tools_value, 0)?;
        let tools_arr: Vec<JsonValue> = tools_value.as_array().cloned().unwrap_or_default();
        let client_tools: Vec<JsonValue> = tools_arr
            .iter()
            .filter(|tool| {
                is_record(tool)
                    && CLIENT_TOOL_TYPES
                        .contains(&tool.get("type").and_then(JsonValue::as_str).unwrap_or(""))
            })
            .cloned()
            .collect();
        let kept_tools: Vec<JsonValue> = tools_arr
            .iter()
            .filter(|tool| {
                is_record(tool)
                    && !CLIENT_TOOL_TYPES
                        .contains(&tool.get("type").and_then(JsonValue::as_str).unwrap_or(""))
            })
            .cloned()
            .collect();
        if let Some(obj) = body.as_object_mut() {
            obj.insert("tools".to_string(), JsonValue::Array(kept_tools));
            if !client_tools.is_empty() {
                if let Some(JsonValue::Array(input_arr)) = obj.get_mut("input") {
                    input_arr.insert(
                        0,
                        json!({
                            "type": "additional_tools",
                            "role": "developer",
                            "tools": client_tools,
                        }),
                    );
                }
            }
        }
    }
    Ok(body)
}

/// `errorResponse(statusCode, message)` (utils/error.js) sebagai
/// `reqwest::Response`: body `buildErrorBody` persis asal
/// (`{error:{message,type,code}}`), header Content-Type application/json
/// + Access-Control-Allow-Origin "*".
pub fn error_response(status: u16, message: &str) -> reqwest::Response {
    let (error_type, code) = match status {
        400 => ("invalid_request_error", "bad_request"),
        401 => ("authentication_error", "invalid_api_key"),
        402 => ("billing_error", "payment_required"),
        403 => ("permission_error", "insufficient_quota"),
        404 => ("invalid_request_error", "model_not_found"),
        406 => ("invalid_request_error", "model_not_supported"),
        429 => ("rate_limit_error", "rate_limit_exceeded"),
        500 => ("server_error", "internal_server_error"),
        502 => ("server_error", "bad_gateway"),
        503 => ("server_error", "service_unavailable"),
        504 => ("server_error", "gateway_timeout"),
        s if s >= 500 => ("server_error", "internal_server_error"),
        _ => ("invalid_request_error", ""),
    };
    let body = json!({
        "error": {
            "message": message,
            "type": error_type,
            "code": code,
        }
    });
    let text = body.to_string();
    let http_response = axum::http::Response::builder()
        .status(status)
        .header("Content-Type", "application/json")
        .header("Access-Control-Allow-Origin", "*")
        .body(text)
        .expect("valid response builder");
    reqwest::Response::from(http_response)
}

/// `hasChatGptPlanScope` pada `credentials.providerSpecificData.scopes`
/// (bentuk array string; bentuk lain -> false seperti JS).
fn plan_scope_ok(credentials: &JsonValue) -> bool {
    let scopes: Vec<String> = credentials
        .get("providerSpecificData")
        .and_then(|d| d.get("scopes"))
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(JsonValue::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    crate::oauth::providers::chatgpt::has_chatgpt_plan_scope(&scopes)
}

/// `ChatGptExecutor` (chatgpt.js) — `BaseExecutor("chatgpt")` langsung.
#[derive(Clone)]
pub struct ChatGptExecutor {
    pub base: BaseExecutor,
}

impl ChatGptExecutor {
    /// `constructor()`: `super("chatgpt", PROVIDERS.chatgpt)`.
    pub fn new() -> Self {
        let config = crate::registry::by_id("chatgpt")
            .and_then(|d| d.transport())
            .map(registry_value_to_json);
        ChatGptExecutor {
            base: BaseExecutor::new("chatgpt", config),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.base.provider
    }

    /// `buildUrl()`: `` `${PROVIDERS.chatgpt.baseUrl}` ``.
    pub fn build_url(
        &self,
        _model: &str,
        _stream: bool,
        _url_index: usize,
        _credentials: &JsonValue,
    ) -> Result<String, String> {
        self.base
            .cfg_str("baseUrl")
            .map(str::to_string)
            .ok_or_else(|| "provider chatgpt has no baseUrl in registry".to_string())
    }

    /// `buildHeaders(credentials, stream = true)` — urutan persis asal.
    /// `Bearer ${credentials.accessToken || credentials.apiKey || ""}`:
    /// token absen menghasilkan literal "Bearer ".
    pub fn build_headers(&self, credentials: &JsonValue, _stream: bool) -> Headers {
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/json");
        headers.set("Accept", "text/event-stream");
        let token = credential_str(credentials, "accessToken")
            .or_else(|| credential_str(credentials, "apiKey"))
            .unwrap_or("");
        headers.set("Authorization", &format!("Bearer {token}"));
        headers.set("User-Agent", "9Router");
        headers
    }

    /// `transformRequest(model, body)`: `prepareChatGptRequest(model, body)`.
    /// Closure `execute_with` tidak bisa gagal; pesan error prepare
    /// dibuang menjadi body kosong — jalur normal tidak pernah sampai
    /// sini karena `execute` sudah memvalidasi prepare lebih dulu
    /// (asal: `execute` memanggil prepare untuk validasi, lalu
    /// `super.execute` memanggilnya lagi lewat transformRequest).
    pub fn transform_request(
        &self,
        model: &str,
        body: &JsonValue,
        _stream: bool,
        _credentials: &JsonValue,
    ) -> JsonValue {
        prepare_chatgpt_request(model, body).unwrap_or_else(|_| json!({}))
    }

    /// `execute(input)` — cek scope (403), validasi prepare (400),
    /// lalu `super.execute({...input, stream: true})`.
    async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        if !plan_scope_ok(credentials) {
            return Ok(error_response(
                403,
                "ChatGPT plan usage has not been authorized. Sign in again and allow plan usage.",
            ));
        }
        if prepare_chatgpt_request(model, body).is_err() {
            return Ok(error_response(
                400,
                "This request contains unsupported ChatGPT input or tools. Check the ChatGPT preview limitations.",
            ));
        }
        let me = self.clone();
        let result = self
            .base
            .execute_with(
                ExecuteArgs {
                    model,
                    body,
                    stream: true,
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
                    move |c, s, _url, _m, _b| Ok(me.build_headers(c, s))
                },
                {
                    let me = me.clone();
                    move |m, b, s, c| me.transform_request(m, b, s, c)
                },
            )
            .await?;
        Ok(result.response)
    }

    /// `refreshCredentials(credentials)` asal: delegasi ke
    /// `refreshTokenByProvider("chatgpt", credentials)` lalu gabung hasil
    /// (`merge_refreshed_credentials` manager). Tanpa refreshToken -> None
    /// persis plafon asal di `getAccessToken`.
    pub async fn refresh_credentials(&self, credentials: &JsonValue) -> Option<JsonValue> {
        let refresh_token = credentials
            .get("refreshToken")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())?;
        let _ = refresh_token;
        let refreshed = crate::sse_services::token_refresh::refresh_token_by_provider(
            "chatgpt",
            credentials,
        )
        .await?;
        crate::open_sse_services_oauth_credential_manager::merge_refreshed_credentials(
            "chatgpt",
            Some(credentials),
            Some(&refreshed),
            None,
        )
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for ChatGptExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, &req.credentials, Some(req.abort.clone()))
            .await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        // Asal tidak membedakan: execute selalu stream=true.
        self.execute_common(&req.model, &req.body, &req.credentials, Some(req.abort.clone()))
            .await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/chatgpt.js"
}
