//! Port dari 9router `open-sse/executors/codebuddy-intl.js` (98 baris).
//!
//! `CodeBuddyIntlExecutor extends DefaultExecutor("codebuddy-intl")`.
//! Perbedaan dari executor CN (dibaca penuh dari asal): TIDAK ada
//! `execute` override (tidak ada normalize stream), tidak ada aturan
//! panjang >2000; transform menyatukan semua pesan system/developer
//! jadi satu leading system prompt (agen -> `NEUTRAL_PROMPT`, fallback
//! `"You are CodeBuddy Code."`), pesan user string dibungkus typed
//! blocks `[{type:"text",text}]`, `stream = true` selalu, dan
//! `reasoning_effort`/`reasoning_summary` persis jalur CN. `parseError`
//! identik dengan CN — memakai [`super::codebuddy_cn::codebuddy_parse_error`].
//!
//! Nama fungsi mengikuti mapping JS: `transformRequest -> transform_request`,
//! `parseError -> parse_error`.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use super::base::ExecuteArgs;
use super::codebuddy_cn::{agent_pattern_test, codebuddy_parse_error, flatten_content, NEUTRAL_PROMPT};
use super::default_executor::DefaultExecutor;

/// `CodeBuddyIntlExecutor` (codebuddy-intl.js) — `DefaultExecutor("codebuddy-intl")`
/// dengan override `transformRequest`/`parseError` persis asal.
#[derive(Clone)]
pub struct CodeBuddyIntlExecutor {
    pub inner: DefaultExecutor,
}

impl CodeBuddyIntlExecutor {
    /// `constructor()`: `super("codebuddy-intl")`.
    pub fn new() -> Self {
        CodeBuddyIntlExecutor {
            inner: DefaultExecutor::new("codebuddy-intl"),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.inner.provider
    }

    /// `transformRequest(model, body, stream, credentials)` — port 1:1:
    /// 1. `transformed.stream = true` setelah super.
    /// 2. reasoning params persis CN: none/off hapus, truthy lain ->
    ///    `reasoning_summary: "auto"`.
    /// 3. Satukan system/developer: teks tiap pesan di-flatten; yang
    ///    cocok AGENT_PATTERN diganti NEUTRAL_PROMPT; teks kosong
    ///    dibuang (`filter(Boolean)`); join `"\n\n"`, fallback persis
    ///    `"You are CodeBuddy Code."`.
    /// 4. `messages = [{role:"system", content}]` + pesan lain apa adanya
    ///    (system/developer dilewati); user string dibungkus block.
    pub fn transform_request(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> JsonValue {
        let mut transformed = self.inner.transform_request(model, body, stream, credentials);
        if let Some(obj) = transformed.as_object_mut() {
            obj.insert("stream".to_string(), JsonValue::Bool(true));
        }

        // reasoning params (persis codebuddy-intl.js asal).
        let eff = transformed.get("reasoning_effort").cloned();
        let eff_str = eff.as_ref().and_then(JsonValue::as_str);
        if eff_str == Some("none") || eff_str == Some("off") {
            if let Some(obj) = transformed.as_object_mut() {
                obj.remove("reasoning_effort");
            }
        } else if crate::open_sse_executors::codebuddy_cn::js_truthy_value(eff.as_ref()) {
            if let Some(obj) = transformed.as_object_mut() {
                obj.insert(
                    "reasoning_summary".to_string(),
                    JsonValue::String("auto".to_string()),
                );
            }
        }

        // Leading system prompt + typed blocks (persis asal).
        let source: Vec<JsonValue> = transformed
            .get("messages")
            .and_then(JsonValue::as_array)
            .cloned()
            .unwrap_or_default();
        let mut client_system_prompts: Vec<String> = Vec::new();
        for m in &source {
            if !m.is_object() {
                continue;
            }
            let role = m.get("role").and_then(JsonValue::as_str);
            if role != Some("system") && role != Some("developer") {
                continue;
            }
            // Asal: string -> content; array -> map(c?.text || "").join("\n").
            let text = flatten_content(m.get("content"));
            if !text.is_empty() && agent_pattern_test(&text) {
                client_system_prompts.push(NEUTRAL_PROMPT.to_string());
            } else {
                client_system_prompts.push(text);
            }
        }
        client_system_prompts.retain(|t| !t.is_empty());

        let system_prompt_text = if client_system_prompts.is_empty() {
            "You are CodeBuddy Code.".to_string()
        } else {
            client_system_prompts.join("\n\n")
        };

        let mut messages: Vec<JsonValue> =
            vec![json!({ "role": "system", "content": system_prompt_text })];
        for message in &source {
            if !message.is_object() {
                continue;
            }
            let role = message.get("role").and_then(JsonValue::as_str);
            if role == Some("system") || role == Some("developer") {
                continue;
            }
            if role == Some("user") {
                if let Some(text) = message.get("content").and_then(JsonValue::as_str) {
                    let mut next = message.clone();
                    if let Some(obj) = next.as_object_mut() {
                        obj.insert(
                            "content".to_string(),
                            json!([{ "type": "text", "text": text }]),
                        );
                    }
                    messages.push(next);
                    continue;
                }
            }
            messages.push(message.clone());
        }

        if let Some(obj) = transformed.as_object_mut() {
            obj.insert("messages".to_string(), JsonValue::Array(messages));
        }
        transformed
    }

    /// `parseError(response, bodyText)` asal (identik CN).
    pub fn parse_error(status: u16, body_text: &str) -> JsonValue {
        codebuddy_parse_error(status, body_text)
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
        // body object sebelum dispatch (transformRequest menimpa stream=true).
        let mut effective_body = body.clone();
        if let Some(obj) = effective_body.as_object_mut() {
            obj.insert("model".to_string(), JsonValue::String(model.to_string()));
            obj.insert("stream".to_string(), JsonValue::Bool(stream));
        }
        let me = self.inner.clone();
        let this = self.clone();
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
                    move |m, s, idx, c| me.build_url(m, s, idx, c)
                },
                {
                    let me = me.clone();
                    move |c, s, url, m, b| me.build_headers(c, s, url, m, Some(b))
                },
                move |m, b, s, c| this.transform_request(m, b, s, c),
            )
            .await?;
        Ok(result.response)
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for CodeBuddyIntlExecutor {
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
    "open-sse/executors/codebuddy-intl.js"
}
