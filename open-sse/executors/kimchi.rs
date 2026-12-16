//! Port dari 9router `open-sse/executors/kimchi.js` (123 baris).
//!
//! `KimchiExecutor extends DefaultExecutor` dengan `super("kimchi")`;
//! hanya `transformRequest` yang di-override: delegasi super dulu, lalu
//! merge top-level `system`, hapus key gateway OpenAI + `system`,
//! (model anthropic-backed) hapus reasoning params, dan strip artifact
//! cache/signature/reasoning_content. `execute` diwarisi dari
//! `DefaultExecutor`.
//!
//! Metadata katalog model dibaca dari `../services/kimchiModels.js`
//! (`getCachedKimchiModelMetadata`) — file service itu baru terport
//! sebagian pada slice ini (lihat doc di sana: cache kosong, regex nama
//! model menjadi jalur efektif `isAnthropicBackedKimchiModel`).

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use super::base::ExecuteArgs;
use super::default_executor::DefaultExecutor;

// kimchiModels terdaftar sekali di crate root (`open_sse_services_kimchi_models`).

/// `TOP_LEVEL_OPENAI_GATEWAY_DROPS` (kimchi.js).
pub const TOP_LEVEL_OPENAI_GATEWAY_DROPS: &[&str] = &[
    "anthropic_version",
    "anthropic_beta",
    "client_metadata",
    "mcp_servers",
    "stop_sequences",
    "thinking",
    "top_k",
];

/// `REASONING_PLACEHOLDER_MAX_LEN` (kimchi.js) — placeholder 1 char dari
/// `injectReasoningContent` dipertahankan (threshold dengan margin).
pub const REASONING_PLACEHOLDER_MAX_LEN: usize = 8;

/// `systemToText(system)`: string apa adanya; array -> gabung part string /
/// `part.text` non-kosong dengan `"\n"`; bentuk lain -> `""`.
fn system_to_text(system: &JsonValue) -> String {
    match system {
        JsonValue::String(s) => s.clone(),
        JsonValue::Array(parts) => parts
            .iter()
            .map(|part| match part {
                JsonValue::String(s) => s.clone(),
                // JS: `typeof part?.text === "string" ? part.text : ""`.
                other => other
                    .get("text")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .to_string(),
            })
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// `mergeTopLevelSystem(body)`: teks `system` top-level (trim) di-prepend
/// ke pesan system pertama yang ada (string concat `text\n\nold` atau
/// unshift block text); tanpa pesan system, unshift pesan system baru.
fn merge_top_level_system(body: &mut JsonValue) {
    let system = match body.get("system") {
        Some(s) if !s.is_null() && s.as_bool() != Some(false) && s.as_str() != Some("") => s,
        _ => return,
    };
    let text = system_to_text(system).trim().to_string();
    if text.is_empty() {
        return;
    }
    let Some(messages) = body.get_mut("messages").and_then(JsonValue::as_array_mut) else {
        return;
    };
    let existing_idx = messages
        .iter()
        .position(|msg| msg.get("role").and_then(JsonValue::as_str) == Some("system"));
    match existing_idx {
        None => messages.insert(0, json!({ "role": "system", "content": text })),
        Some(idx) => {
            let content_is_string = messages[idx]
                .get("content")
                .map(JsonValue::is_string)
                .unwrap_or(false);
            let content_is_array = messages[idx]
                .get("content")
                .map(JsonValue::is_array)
                .unwrap_or(false);
            if content_is_string {
                let old = messages[idx]
                    .get("content")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .to_string();
                if let Some(obj) = messages[idx].as_object_mut() {
                    obj.insert(
                        "content".to_string(),
                        JsonValue::String(format!("{text}\n\n{old}")),
                    );
                }
            } else if content_is_array {
                if let Some(parts) = messages[idx]
                    .get_mut("content")
                    .and_then(JsonValue::as_array_mut)
                {
                    parts.insert(0, json!({ "type": "text", "text": text }));
                }
            }
        }
    }
}

/// `stripMessageArtifacts(body)`: hapus `cache_control` di pesan dan
/// `cache_control` + `signature` di content parts (object).
fn strip_message_artifacts(body: &mut JsonValue) {
    let Some(messages) = body.get_mut("messages").and_then(JsonValue::as_array_mut) else {
        return;
    };
    for msg in messages.iter_mut() {
        let Some(obj) = msg.as_object_mut() else {
            continue;
        };
        obj.remove("cache_control");
        if let Some(parts) = obj.get_mut("content").and_then(JsonValue::as_array_mut) {
            for part in parts.iter_mut() {
                let Some(p) = part.as_object() else {
                    continue;
                };
                let clean: Map<String, JsonValue> = p
                    .iter()
                    .filter(|(k, _)| k.as_str() != "cache_control" && k.as_str() != "signature")
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                *part = JsonValue::Object(clean);
            }
        }
    }
}

/// `stripToolArtifacts(body)`: hapus `cache_control` dari tiap tool object.
fn strip_tool_artifacts(body: &mut JsonValue) {
    let Some(tools) = body.get_mut("tools").and_then(JsonValue::as_array_mut) else {
        return;
    };
    for tool in tools.iter_mut() {
        let Some(obj) = tool.as_object_mut() else {
            continue;
        };
        obj.remove("cache_control");
    }
}

/// `stripReasoningContent(body)` (diekspor di asal): hapus
/// `reasoning_content` string pada pesan assistant hanya bila panjangnya
/// (UTF-16 code units, sama seperti `String.length` JS) melebihi
/// `REASONING_PLACEHOLDER_MAX_LEN` — placeholder kecil dipertahankan.
pub fn strip_reasoning_content(body: &mut JsonValue) {
    let Some(messages) = body.get_mut("messages").and_then(JsonValue::as_array_mut) else {
        return;
    };
    for msg in messages.iter_mut() {
        let is_assistant = msg.get("role").and_then(JsonValue::as_str) == Some("assistant");
        let len = msg
            .get("reasoning_content")
            .and_then(JsonValue::as_str)
            .map(|s| s.encode_utf16().count());
        if is_assistant && matches!(len, Some(n) if n > REASONING_PLACEHOLDER_MAX_LEN) {
            if let Some(obj) = msg.as_object_mut() {
                obj.remove("reasoning_content");
            }
        }
    }
}

/// `isAnthropicBackedKimchiModel(model)`: metadata katalog
/// (`provider`/`upstreamProvider === "anthropic"`) menang; fallback regex
/// asal `/(^|[-_/])(?:claude|anthropic)(?:[-_/]|$)/i` — ekuivalen dengan
/// segmen model (split `[-_/]`) yang sama persis `claude`/`anthropic`.
fn is_anthropic_backed_kimchi_model(model: &str) -> bool {
    if let Some(meta) = crate::open_sse_services_kimchi_models::get_cached_kimchi_model_metadata(model) {
        if meta.get("provider").and_then(JsonValue::as_str) == Some("anthropic")
            || meta.get("upstreamProvider").and_then(JsonValue::as_str) == Some("anthropic")
        {
            return true;
        }
    }
    model
        .to_lowercase()
        .split(|c| c == '-' || c == '_' || c == '/')
        .any(|segment| segment == "claude" || segment == "anthropic")
}

/// `KimchiExecutor` (kimchi.js) — `DefaultExecutor("kimchi")` dengan
/// override `transform_request`.
#[derive(Clone)]
pub struct KimchiExecutor {
    pub inner: DefaultExecutor,
}

impl KimchiExecutor {
    /// `constructor()`: `super("kimchi")`.
    pub fn new() -> Self {
        KimchiExecutor {
            inner: DefaultExecutor::new("kimchi"),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.inner.provider
    }

    /// `transformRequest(model, body, stream, credentials)` — port 1:1:
    /// super dulu, lalu merge system, drops, anthropic-backed cleanup,
    /// strip artifacts + reasoning content. Body non-object dikembalikan
    /// apa adanya (asal: `!transformed || typeof !== "object"`).
    pub fn transform_request(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> JsonValue {
        let mut transformed = self.inner.transform_request(model, body, stream, credentials);
        if !transformed.is_object() {
            return transformed;
        }

        merge_top_level_system(&mut transformed);
        if let Some(obj) = transformed.as_object_mut() {
            for key in TOP_LEVEL_OPENAI_GATEWAY_DROPS {
                if obj.contains_key(*key) {
                    obj.remove(*key);
                }
            }
            obj.remove("system");
            if is_anthropic_backed_kimchi_model(model) {
                obj.remove("reasoning_effort");
                obj.remove("reasoning");
                obj.remove("thinking");
            }
        }

        strip_message_artifacts(&mut transformed);
        strip_tool_artifacts(&mut transformed);
        strip_reasoning_content(&mut transformed);
        transformed
    }

    async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        // Mirror DefaultExecutor::execute_common: sisipkan model/stream ke
        // body object sebelum dispatch (transformRequest kimchi berjalan
        // sebagai closure transform di sini, persis override JS).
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
                    credentials,
                    provider_overrides: None,
                    abort,
                },
                {
                    let me = me.clone();
                    move |m, s, idx, c| me.inner.build_url(m, s, idx, c)
                },
                {
                    let me = me.clone();
                    move |c, s, url, m, b| me.inner.build_headers(c, s, url, m, Some(b))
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

impl crate::open_sse_handlers::chat_core::ChatExecutor for KimchiExecutor {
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
    "open-sse/executors/kimchi.js"
}
