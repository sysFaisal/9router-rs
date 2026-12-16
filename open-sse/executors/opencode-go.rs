//! Port dari 9router `open-sse/executors/opencode-go.js` (186 baris).
//!
//! `OpenCodeGoExecutor extends DefaultExecutor` dengan `super("opencode-go")`;
//! `buildUrl`, `prepareRequestCredentials`, `execute`, `buildHeaders`, dan
//! `transformRequest` di-override persis asal. Pola mengikuti executor yang
//! sudah terport (`azure.rs`, `kimi.rs`, `default.rs`).
//!
//! Dependensi:
//! - `resolveSessionId` -> `crate::open_sse_utils_session_manager::resolve_session_id`.
//! - `normalizeResponsesInput`/`clampResponsesCallId`/`coerceResponsesArguments`/
//!   `coerceResponsesOutput` -> `crate::open_sse_translator::formats::responses_api`.
//! - `getModelTargetFormat("opencode-go", model)` JS: belum ada padanan
//!   `config/providerModels` generik di Rust. [`is_responses_model`] memakai
//!   `targetFormat` dari registry entry model (`crate::registry`), dengan
//!   fallback Muse Spark (`getModelTargetFormat` asal selalu mengembalikan
//!   `openai-responses` untuk model Muse Spark pada alias OpenCode) dan
//!   keluarga endpoint [`opencode_family_formats`] untuk passthrough ids.
//! - `thinkingLevels.js` / `opencodeFingerprint.js` TIDAK direferensikan
//!   file asal executor ini (slice executor opencode penuh) — tidak ada
//!   ponytail untuk keduanya di file ini.

#![allow(dead_code)]

use std::collections::HashSet;

use serde_json::{json, Map, Value as JsonValue};
use sha2::{Digest, Sha256};

use super::base::{ExecuteArgs, Headers};
use super::default_executor::DefaultExecutor;
use crate::open_sse_providers_models_helpers::{is_muse_spark_model, opencode_family_formats};

use crate::open_sse_translator::FORMATS;
use crate::open_sse_utils_session_manager::resolve_session_id;

/// `SESSION_HEADER` (opencode-go.js).
pub const SESSION_HEADER: &str = "x-opencode-session";
/// `SESSION_FIELD` (opencode-go.js).
pub const SESSION_FIELD: &str = "_opencodeGoSession";
/// `MAX_SESSION_LENGTH` (opencode-go.js).
pub const MAX_SESSION_LENGTH: usize = 256;

/// `RESPONSES_BASE_URL` (opencode-go.js).
pub const RESPONSES_BASE_URL: &str = "https://opencode.ai/inference/go/openai/v1/responses";
/// `MAX_TOOL_NAME_LEN` (opencode-go.js).
pub const MAX_TOOL_NAME_LEN: usize = 128;

/// `normalizeSession(value)` — string non-string -> null; trim; kosong atau
/// >256 char -> null. JS `length` = jumlah UTF-16 code unit; Rust memakai
/// jumlah char (selisih hanya untuk karakter di luar BMP).
pub fn normalize_session(value: Option<&JsonValue>) -> Option<String> {
    let value = value?.as_str()?;
    let normalized = value.trim();
    if normalized.is_empty() || normalized.chars().count() > MAX_SESSION_LENGTH {
        return None;
    }
    Some(normalized.to_string())
}

/// `nativeSession(headers)` — entri header `x-opencode-session`
/// (case-insensitive) pertama yang valid.
pub fn native_session(headers: Option<&JsonValue>) -> Option<String> {
    let obj = headers.and_then(JsonValue::as_object)?;
    for (key, value) in obj {
        if key.to_lowercase() == SESSION_HEADER {
            return normalize_session(Some(value));
        }
    }
    None
}

/// `translatedSession(sessionId, clientTool)` — `ses_` + 32 hex pertama
/// sha256(`opencode-go\0{clientTool||generic}\0{sessionId}`). JS string
/// `"\0"` = byte NUL; `clientTool || "generic"` = truthy JS (string kosong
/// falsy). `resolved` di asal selalu string dari `resolveSessionId`.
pub fn translated_session(session_id: &str, client_tool: Option<&str>) -> String {
    let client_tool = client_tool.filter(|t| !t.is_empty()).unwrap_or("generic");
    let mut hasher = Sha256::new();
    hasher.update(format!("opencode-go\0{client_tool}\0{session_id}").as_bytes());
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("ses_{}", &hex[..32])
}

/// `getModelTargetFormat("opencode-go", model)` — padanan Rust dari
/// `config/providerModels.js` asal (belum ada fungsi generiknya):
/// 1. Muse Spark pada alias OpenCode selalu `openai-responses`
///    (cek pertama `getModelTargetFormat` asal);
/// 2. `targetFormat` registry entry model (`modelTargetFormat`:
///    `model.targetFormat || null`);
/// 3. fallback keluarga endpoint (`opencodeFamilyFormats`) untuk
///    passthrough ids — hanya `targetFormat` eksplisit keluarga yang
///    dihitung, sisanya null seperti `?.targetFormat || null` asal.
pub fn get_model_target_format_go(model: Option<&str>) -> Option<&'static str> {
    let model = model?;
    if is_muse_spark_model(Some(model)) {
        return Some(FORMATS::OPENAI_RESPONSES);
    }
    let def = crate::registry::by_id("opencode-go")?;
    let base = strip_thinking_suffix_go(model);
    let models = def.models()?;
    // findModel: exact id atau base id (strip suffix thinking).
    let found = models
        .iter()
        .find_map(|m| {
            let id = m.get("id")?.as_str()?;
            if id == model || id == base.as_str() {
                Some(m)
            } else {
                None
            }
        });
    if let Some(found) = found {
        return found.get("targetFormat").and_then(|v| v.as_str());
    }
    opencode_family_formats(Some(model)).and_then(|f| f.target_format)
}

/// Strip suffix thinking `"model(level)"` — pola `/\([^()]+\)\s*$/` asal
/// (sama dengan `strip_thinking_suffix` di `providers/models/helpers.rs`,
/// diduplikasi lokal agar modul helpers tetap pure tanpa registry).
fn strip_thinking_suffix_go(model: &str) -> String {
    let trimmed_end = model.trim_end();
    if trimmed_end.ends_with(')') {
        if let Some(idx) = trimmed_end.rfind('(') {
            let inner = &trimmed_end[idx + 1..trimmed_end.len() - 1];
            if !inner.is_empty() && !inner.contains('(') && !inner.contains(')') {
                return trimmed_end[..idx].trim().to_string();
            }
        }
    }
    model.trim().to_string()
}

/// `isResponsesModel(model)` — `getModelTargetFormat(...) === FORMATS.OPENAI_RESPONSES`.
pub fn is_responses_model(model: Option<&str>) -> bool {
    get_model_target_format_go(model) == Some(FORMATS::OPENAI_RESPONSES)
}

/// Nama tool dari deklarasi Chat Completions: `tool.name` menang atas
/// `tool.function.name` (JS `typeof ... === "string"`).
fn tool_name_raw(tool: &JsonValue) -> String {
    if let Some(name) = tool.get("name").and_then(JsonValue::as_str) {
        return name.to_string();
    }
    let fn_obj = tool.get("function").filter(|f| f.is_object());
    fn_obj
        .and_then(|f| f.get("name"))
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string()
}

/// `normalizeResponsesTools(body)` — flatten deklarasi tool Chat Completions
/// ke bentuk Responses flat; hosted/nameless dibuang; `properties:{}` diisi
/// bila `type:"object"` tanpa properties; nama dipotong 128 char. Mutasi
/// in-place mengikuti filter JS asal (tool non-object dibuang).
pub fn normalize_responses_tools(body: &mut JsonValue) {
    let Some(tools) = body.get_mut("tools") else { return };
    let Some(tools) = tools.as_array_mut() else { return };
    let mut valid_names: HashSet<String> = HashSet::new();
    let mut kept: Vec<JsonValue> = Vec::with_capacity(tools.len());
    for tool in tools.iter() {
        let Some(obj) = tool.as_object() else { continue };
        let fn_obj = obj.get("function").filter(|f| f.is_object());
        let raw_name = tool_name_raw(tool);
        let name = raw_name.trim();
        if name.is_empty() {
            continue;
        }
        let description = match obj.get("description").and_then(JsonValue::as_str) {
            Some(d) => d.to_string(),
            None => fn_obj
                .and_then(|f| f.get("description"))
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string(),
        };
        let mut parameters: JsonValue = match obj.get("parameters").filter(|p| p.is_object()) {
            Some(p) => p.clone(),
            None => match fn_obj
                .and_then(|f| f.get("parameters"))
                .filter(|p| p.is_object())
            {
                Some(p) => p.clone(),
                None => json!({ "type": "object", "properties": {} }),
            },
        };
        // Mirror request translator: {type:"object"} tanpa properties ditolak
        // backend Responses strict.
        if parameters.get("type").and_then(JsonValue::as_str) == Some("object")
            && parameters.get("properties").is_none_or(|p| p.is_null())
        {
            if let Some(map) = parameters.as_object_mut() {
                map.insert("properties".to_string(), json!({}));
            }
        }
        let truncated_name: String = name.chars().take(MAX_TOOL_NAME_LEN).collect();
        let mut next = Map::new();
        next.insert("type".to_string(), JsonValue::String("function".to_string()));
        next.insert(
            "name".to_string(),
            JsonValue::String(truncated_name.clone()),
        );
        if !description.is_empty() {
            next.insert("description".to_string(), JsonValue::String(description));
        }
        next.insert("parameters".to_string(), parameters);
        valid_names.insert(truncated_name);
        kept.push(JsonValue::Object(next));
    }
    *tools = kept;

    // tool_choice function yang menunjuk nama tak valid dihapus (asal).
    let drop_choice = match body.get("tool_choice") {
        Some(choice) if choice.is_object() => {
            choice.get("type").and_then(JsonValue::as_str) == Some("function") && {
                let n = choice
                    .get("name")
                    .and_then(JsonValue::as_str)
                    .map(str::trim)
                    .unwrap_or("");
                n.is_empty() || !valid_names.contains(n)
            }
        }
        _ => false,
    };
    if drop_choice {
        if let Some(obj) = body.as_object_mut() {
            obj.remove("tool_choice");
        }
    }
}

/// `sanitizeResponsesItems(body)` — last line of defense untuk native
/// Responses clients: reasoning items dibuang, `encrypted_content*`
/// dihapus, function_call/function_call_output dinormalisasi.
pub fn sanitize_responses_items(body: &mut JsonValue) {
    let Some(input) = body.get_mut("input") else { return };
    let Some(items) = input.as_array_mut() else { return };
    let mut kept: Vec<JsonValue> = Vec::with_capacity(items.len());
    for item in items.drain(..) {
        let Some(obj) = item.as_object() else {
            kept.push(item);
            continue;
        };
        let item_type = obj.get("type").and_then(JsonValue::as_str).unwrap_or("").to_string();
        if item_type == "reasoning" {
            continue;
        }
        let mut next = item.clone();
        if let Some(map) = next.as_object_mut() {
            map.remove("encrypted_content");
            map.remove("reasoning_encrypted_content");
        }
        if item_type == "function_call" {
            let name_raw = obj
                .get("name")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if name_raw.is_empty() {
                continue;
            }
            let truncated: String = name_raw.chars().take(MAX_TOOL_NAME_LEN).collect();
            if let Some(map) = next.as_object_mut() {
                map.insert("name".to_string(), JsonValue::String(truncated));
                let call_id = crate::open_sse_translator::formats::responses_api::clamp_responses_call_id(
                    obj.get("call_id").and_then(JsonValue::as_str),
                );
                map.insert("call_id".to_string(), JsonValue::String(call_id));
                let arguments =
                    crate::open_sse_translator::formats::responses_api::coerce_responses_arguments(
                        obj.get("arguments"),
                    );
                map.insert("arguments".to_string(), JsonValue::String(arguments));
            }
            kept.push(next);
            continue;
        }
        if item_type == "function_call_output" {
            if let Some(map) = next.as_object_mut() {
                let call_id = crate::open_sse_translator::formats::responses_api::clamp_responses_call_id(
                    obj.get("call_id").and_then(JsonValue::as_str),
                );
                map.insert("call_id".to_string(), JsonValue::String(call_id));
                let output =
                    crate::open_sse_translator::formats::responses_api::coerce_responses_output(
                        obj.get("output"),
                    );
                map.insert("output".to_string(), JsonValue::String(output));
            }
            kept.push(next);
            continue;
        }
        kept.push(next);
    }
    *items = kept;
}

/// Input `prepareRequestCredentials` (arg object JS asal).
pub struct PrepareCredentialsArgs<'a> {
    pub body: Option<&'a JsonValue>,
    pub credentials: Option<&'a JsonValue>,
    pub provider_session_id: Option<&'a JsonValue>,
    pub client_tool: Option<&'a str>,
}

/// `OpenCodeGoExecutor` (opencode-go.js) — `DefaultExecutor("opencode-go")`
/// dengan override session headers + Responses transform.
#[derive(Clone)]
pub struct OpenCodeGoExecutor {
    pub inner: DefaultExecutor,
}

impl OpenCodeGoExecutor {
    /// `constructor()`: `super("opencode-go")`.
    pub fn new() -> Self {
        OpenCodeGoExecutor {
            inner: DefaultExecutor::new("opencode-go"),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.inner.provider
    }

    /// `buildUrl(model, stream, urlIndex = 0, credentials = null)` — model
    /// Responses selalu ke `RESPONSES_BASE_URL` (termasuk Muse Spark walau
    /// runtimeTransport stale bocor), selain itu delegasi super.
    pub fn build_url(
        &self,
        model: &str,
        stream: bool,
        url_index: usize,
        credentials: &JsonValue,
    ) -> Result<String, String> {
        if is_responses_model(Some(model)) {
            return Ok(RESPONSES_BASE_URL.to_string());
        }
        self.inner.build_url(model, stream, url_index, credentials)
    }

    /// `prepareRequestCredentials({ body, credentials, providerSessionId, clientTool })`.
    pub fn prepare_request_credentials(&self, args: &PrepareCredentialsArgs<'_>) -> JsonValue {
        let source = args
            .credentials
            .cloned()
            .unwrap_or_else(|| JsonValue::Object(Map::new()));
        let native = native_session(source.get("rawHeaders"));
        let resolved = normalize_session(args.provider_session_id).unwrap_or_else(|| {
            resolve_session_id(&crate::open_sse_utils_session_manager::ResolveSessionIdentityOptions {
                headers: source.get("rawHeaders").cloned(),
                body: args.body.cloned(),
                connection_id: source
                    .get("connectionId")
                    .and_then(JsonValue::as_str)
                    .map(str::to_string),
                workspace_id: None,
                scope: "opencode-go".to_string(),
            })
        });
        let session = native.unwrap_or_else(|| translated_session(&resolved, args.client_tool));
        let mut next = match source {
            JsonValue::Object(map) => map,
            other => {
                let mut map = Map::new();
                if let Some(obj) = other.as_object() {
                    for (k, v) in obj {
                        map.insert(k.clone(), v.clone());
                    }
                }
                map
            }
        };
        next.insert(SESSION_FIELD.to_string(), JsonValue::String(session));
        JsonValue::Object(next)
    }

    /// `buildHeaders(credentials, stream = true, url, model)`.
    pub fn build_headers(
        &self,
        credentials: &JsonValue,
        stream: bool,
        url: &str,
        model: &str,
        body: Option<&JsonValue>,
    ) -> Result<Headers, String> {
        let mut headers = self.inner.build_headers(credentials, stream, url, model, body)?;
        if let Some(prepared) = credentials
            .get(SESSION_FIELD)
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
        {
            headers.set(SESSION_HEADER, prepared);
            return Ok(headers);
        }
        let fallback = self.prepare_request_credentials(&PrepareCredentialsArgs {
            body: None,
            credentials: Some(credentials),
            provider_session_id: None,
            client_tool: None,
        });
        if let Some(session) = fallback.get(SESSION_FIELD).and_then(JsonValue::as_str) {
            headers.set(SESSION_HEADER, session);
        }
        Ok(headers)
    }

    /// `transformRequest(model, body, stream, credentials=...)` — super
    /// dulu, lalu khusus model Responses: input dinormalisasi, token cap
    /// -> `max_output_tokens`, reasoning summary `auto`, `stream: true`,
    /// `store: false`, tools di-flatten, items dibersihkan.
    pub fn transform_request(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> JsonValue {
        let mut out = self.inner.transform_request(model, body, stream, credentials);
        let effective_model = if model.is_empty() {
            body.get("model").and_then(JsonValue::as_str).unwrap_or("")
        } else {
            model
        };
        if !is_responses_model(Some(effective_model)) {
            return out;
        }
        if let Some(input) = out.get("input").cloned() {
            if let Some(normalized) =
                crate::open_sse_translator::formats::responses_api::normalize_responses_input(&input)
            {
                if let Some(obj) = out.as_object_mut() {
                    obj.insert("input".to_string(), JsonValue::Array(normalized));
                }
            }
        }
        let needs_placeholder = match out.get("input") {
            Some(v) => !v.is_array() || v.as_array().is_some_and(|a| a.is_empty()),
            None => true,
        };
        if needs_placeholder {
            if let Some(obj) = out.as_object_mut() {
                obj.insert(
                    "input".to_string(),
                    json!([{
                        "type": "message",
                        "role": "user",
                        "content": [{ "type": "input_text", "text": "..." }]
                    }]),
                );
            }
        }
        if let Some(obj) = out.as_object_mut() {
            if !obj.contains_key("max_output_tokens") {
                if let Some(v) = obj.get("max_completion_tokens").cloned() {
                    obj.insert("max_output_tokens".to_string(), v);
                } else if let Some(v) = obj.get("max_tokens").cloned() {
                    obj.insert("max_output_tokens".to_string(), v);
                }
            }
            obj.remove("max_tokens");
            obj.remove("max_completion_tokens");
            if obj.contains_key("reasoning_effort") && !obj.contains_key("reasoning") {
                let effort = obj.get("reasoning_effort").cloned().unwrap_or(JsonValue::Null);
                obj.insert(
                    "reasoning".to_string(),
                    json!({ "effort": effort, "summary": "auto" }),
                );
            }
            if obj.get("reasoning").is_some_and(|r| r.is_object()) {
                let summary_missing = obj
                    .get("reasoning")
                    .and_then(|r| r.get("summary"))
                    .is_none_or(|s| s.is_null() || s.as_str() == Some("") || (s.is_string() && s.as_str().is_some_and(|t| t.is_empty())));
                if summary_missing {
                    if let Some(reasoning) = obj.get_mut("reasoning").and_then(JsonValue::as_object_mut) {
                        reasoning.insert("summary".to_string(), JsonValue::String("auto".to_string()));
                    }
                }
            }
            obj.remove("reasoning_effort");
            obj.insert("stream".to_string(), JsonValue::Bool(true));
            obj.insert("store".to_string(), JsonValue::Bool(false));
        }
        normalize_responses_tools(&mut out);
        sanitize_responses_items(&mut out);
        out
    }

    async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        // `execute(args)` asal: prepare credentials dulu, lalu super.execute.
        // Argumen JS membawa `providerSessionId`/`clientTool` terpisah; di
        // kontrak trait hanya credentials yang tersedia, dibaca dari field
        // asal bila ada (`providerSessionId`/`clientTool` pada credentials).
        let prepared = self.prepare_request_credentials(&PrepareCredentialsArgs {
            body: Some(body),
            credentials: Some(credentials),
            provider_session_id: credentials.get("providerSessionId"),
            client_tool: credentials.get("clientTool").and_then(JsonValue::as_str),
        });
        // Mirror DefaultExecutor::execute_common: sisipkan model/stream.
        let mut effective_body = body.clone();
        if let Some(obj) = effective_body.as_object_mut() {
            obj.insert("model".to_string(), JsonValue::String(model.to_string()));
            obj.insert("stream".to_string(), JsonValue::Bool(stream));
        }
        let me = self.clone();
        let result = self
            .inner
            .base
            .execute_with(
                ExecuteArgs {
                    model,
                    body: &effective_body,
                    stream,
                    credentials: &prepared,
                    provider_overrides: None,
                    abort,
                },
                {
                    let me = me.clone();
                    move |m, s, idx, c| me.build_url(m, s, idx, c)
                },
                {
                    let me = me.clone();
                    move |c, s, url, m, b| me.build_headers(c, s, url, m, Some(b))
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

impl crate::open_sse_handlers::chat_core::ChatExecutor for OpenCodeGoExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, true, &req.credentials, Some(req.abort.clone())).await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(&req.model, &req.body, false, &req.credentials, Some(req.abort.clone())).await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/opencode-go.js"
}
