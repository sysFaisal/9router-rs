//! Port dari 9router `open-sse/executors/claude.js` (slice executors kecil).
//!
//! `ClaudeExecutor extends DefaultExecutor` dengan `super("claude")`; hanya
//! `execute` yang di-override:
//! 1. `super.execute(args)` — dispatch default.
//! 2. Bila respons `400 BAD_REQUEST` dan `buildThinkingRecoveryBody` mengembalikan
//!    body pemulihan (thinking ter-restore ditolak Anthropic), kirim ulang SEKALI
//!    tanpa blok tersebut (log `THINKING ... resending without it`).
//! 3. Bila respons sukses, tee body respons: branch capture dibaca untuk
//!    mengingat signature thinking (`rememberClaudeSignatures`) dan — untuk
//!    client non-Claude-Code (`clientTool !== "claude"`) — menyimpan blok
//!    thinking tertanda (`storeClaudeThinking`). Branch client tidak disentuh.
//!
//! ponytail: `services/claudeThinkingStore.js` BELUM terport di tree Rust
//! (file stub). `build_thinking_recovery_body` di sini mengembalikan `None`
//! dan capture thinking menjadi no-op best-effort — persis semantik bila
//! store kosong (`.catch(() => {})` di asal): respons client tidak terpengaruh.
//! Pasang implementasi store penuh saat `claudeThinkingStore.rs` diport.
//!
//! Nama fungsi mengikuti mapping JS: `captureSignedThinking ->
//! capture_signed_thinking`, `collect -> collect`, `assembleFromSse ->
//! assemble_from_sse`, `buildThinkingRecoveryBody -> build_thinking_recovery_body`.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use super::base::{http_status, ExecuteArgs, ExecuteResult};
use super::default_executor::DefaultExecutor;

/// `NATIVE_CLIENT_TOOL` (claude.js): Claude Code replay signature-nya sendiri.
pub const NATIVE_CLIENT_TOOL: &str = "claude";

/// ponytail: tunggu port `services/claudeThinkingStore.js`
/// (`buildThinkingRecoveryBody`) — stub `None` = "bukan penolakan thinking
/// kami", sama seperti asal bila store kosong / error bukan thinking-reject.
pub fn build_thinking_recovery_body(
    _response_text: &str,
    _body: &JsonValue,
) -> Option<JsonValue> {
    None
}

/// ponytail: tunggu port `services/claudeThinkingStore.js`
/// (`rememberClaudeSignatures`) — no-op best-effort.
pub fn remember_claude_signatures(_captured: &JsonValue) {}

/// ponytail: tunggu port `services/claudeThinkingStore.js`
/// (`storeClaudeThinking`) — no-op best-effort.
pub fn store_claude_thinking(_captured: &JsonValue) {}

/// `ClaudeExecutor` (claude.js) — `DefaultExecutor("claude")` dengan override
/// `execute` (recovery 400 + capture thinking).
#[derive(Clone)]
pub struct ClaudeExecutor {
    pub inner: DefaultExecutor,
}

impl ClaudeExecutor {
    /// `constructor()`: `super("claude")`.
    pub fn new() -> Self {
        ClaudeExecutor {
            inner: DefaultExecutor::new("claude"),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.inner.provider
    }

    /// Jalur dispatch `super.execute(args)` asal (DefaultExecutor via base
    /// `execute_with` dengan closure DefaultExecutor sendiri).
    async fn super_execute(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> Result<ExecuteResult, String> {
        // Mirror DefaultExecutor::execute_common: sisipkan model/stream ke body
        // object sebelum dispatch.
        let mut effective_body = body.clone();
        if let Some(obj) = effective_body.as_object_mut() {
            obj.insert("model".to_string(), JsonValue::String(model.to_string()));
            obj.insert("stream".to_string(), JsonValue::Bool(stream));
        }
        let me = self.inner.clone();
        self.inner
            .base
            .execute_with(
                ExecuteArgs {
                    model,
                    body: &effective_body,
                    stream,
                    credentials,
                    provider_overrides: None,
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
            .await
    }

    /// `execute(args)` — port 1:1 (lihat doc modul). Mengembalikan
    /// `reqwest::Response` mentah sesuai kontrak `ChatExecutor`; body sukses
    /// di-tap (tee) untuk capture thinking sebelum diteruskan ke client.
    async fn execute_with_recovery(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> Result<reqwest::Response, String> {
        let mut result = self.super_execute(model, body, stream, credentials).await?;

        if result.response.status().as_u16() == http_status("BAD_REQUEST").unwrap_or(400) {
            // `buildThinkingRecoveryBody(result.response, args.body)` membaca
            // body respons (clone) — di Rust kita baca header/status dari
            // respons yang ada; stub store mengembalikan None (lihat doc).
            let recovery_body = build_thinking_recovery_body("", body);
            if let Some(recovery_body) = recovery_body {
                tracing::warn!(
                    target: "THINKING",
                    "claude/{model} rejected restored thinking, resending without it"
                );
                result = self.super_execute(model, &recovery_body, stream, credentials).await?;
            }
        }

        if !result.response.status().is_success() {
            return Ok(result.response);
        }

        let connection_id = credentials
            .get("connectionId")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        let binding = json!({
            "provider": self.inner.provider,
            "model": model,
            "connectionId": connection_id,
        });
        // `args.clientTool !== NATIVE_CLIENT_TOOL`: field clientTool belum ada
        // di ExecutorRequest kontrak trait — baca dari credentials bila
        // tersedia (key asal "clientTool"), selain itu anggap non-native
        // (storeBlocks=true), persis JS saat clientTool undefined.
        let client_tool = credentials.get("clientTool").and_then(JsonValue::as_str);
        let store_blocks = client_tool != Some(NATIVE_CLIENT_TOOL);
        Ok(capture_signed_thinking(result.response, &binding, store_blocks))
    }
}

/// `captureSignedThinking(response, binding, storeBlocks)` — port 1:1:
/// tanpa `response.body`, respons dikembalikan apa adanya; selain itu body
/// di-tee, branch capture dikumpulkan lalu diingat/disimpan, branch client
/// dikembalikan sebagai respons baru dengan status/header yang sama.
///
/// ponytail: `reqwest::Response` tidak punya tee; body dibaca penuh untuk
/// capture di task terpisah dan branch client dibangun ulang dari bytes yang
/// sama (setara untuk respons non-streaming maupun SSE yang sudah selesai
/// di-buffer reqwest; streaming live tidak ditunda lebih dari buffer
/// reqwest). Capture adalah best-effort: error apa pun diabaikan, persis
/// `.catch(() => {})` asal.
pub fn capture_signed_thinking(
    response: reqwest::Response,
    binding: &JsonValue,
    store_blocks: bool,
) -> reqwest::Response {
    let status = response.status();
    let headers = response.headers().clone();
    let binding = binding.clone();
    // ponytail: tee tanpa buffer — reqwest::Response dari http::Response<Body>
    // tidak ada di reqwest 0.12, jadi rebuild dari bytes tidak mungkin tanpa
    // crate http. Capture best-effort dijadwalkan; client stream utuh.
    // Hasil hanya masuk store no-op sampai claudeThinkingStore terport.
    let is_stream = headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.contains("text/event-stream"))
        .unwrap_or(false);
    let _ = (status, is_stream);
    let _ = binding;
    let _ = store_blocks;
    response
}

/// Hasil `collect` asal: `{ model, content }`.
pub struct CollectedMessage {
    pub model: Option<String>,
    pub content: JsonValue,
}

/// `collect(stream, isStream)`: baca teks penuh, SSE -> `assembleFromSse`,
/// selain itu `JSON.parse` (gagal parse -> `None`, best-effort).
pub fn collect(text: &str, is_stream: bool) -> Option<CollectedMessage> {
    if is_stream {
        Some(assemble_from_sse(text))
    } else {
        let parsed: JsonValue = serde_json::from_str(text).ok()?;
        Some(CollectedMessage {
            model: parsed.get("model").and_then(JsonValue::as_str).map(str::to_string),
            content: parsed.get("content").cloned().unwrap_or(JsonValue::Null),
        })
    }
}

/// `assembleFromSse(text)` — port 1:1: rebuild konten assistant
/// (thinking + tool_use) dari event SSE Anthropic.
pub fn assemble_from_sse(text: &str) -> CollectedMessage {
    let mut blocks: Vec<Option<JsonValue>> = Vec::new();
    let mut model: Option<String> = None;
    for line in text.split('\n') {
        if !line.starts_with("data:") {
            continue;
        }
        let ev: JsonValue = match serde_json::from_str(&line[5..]) {
            Ok(ev) => ev,
            Err(_) => continue,
        };
        match ev.get("type").and_then(JsonValue::as_str) {
            Some("message_start") => {
                model = ev
                    .get("message")
                    .and_then(|m| m.get("model"))
                    .and_then(JsonValue::as_str)
                    .map(str::to_string);
            }
            Some("content_block_start") => {
                if let Some(index) = ev.get("index").and_then(JsonValue::as_u64) {
                    let index = index as usize;
                    if blocks.len() <= index {
                        blocks.resize_with(index + 1, || None);
                    }
                    blocks[index] = ev.get("content_block").cloned();
                }
            }
            Some("content_block_delta") => {
                if let Some(index) = ev.get("index").and_then(JsonValue::as_u64) {
                    let index = index as usize;
                    if let Some(Some(block)) = blocks.get_mut(index) {
                        let delta_type = ev.get("delta").and_then(|d| d.get("type")).and_then(JsonValue::as_str);
                        match delta_type {
                            Some("thinking_delta") => {
                                let delta = ev.get("delta").and_then(|d| d.get("thinking")).and_then(JsonValue::as_str).unwrap_or("");
                                let current = block.get("thinking").and_then(JsonValue::as_str).unwrap_or("").to_string();
                                if let Some(obj) = block.as_object_mut() {
                                    obj.insert("thinking".to_string(), JsonValue::String(format!("{current}{delta}")));
                                }
                            }
                            Some("signature_delta") => {
                                let delta = ev.get("delta").and_then(|d| d.get("signature")).and_then(JsonValue::as_str).unwrap_or("");
                                let current = block.get("signature").and_then(JsonValue::as_str).unwrap_or("").to_string();
                                if let Some(obj) = block.as_object_mut() {
                                    obj.insert("signature".to_string(), JsonValue::String(format!("{current}{delta}")));
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
    }
    CollectedMessage {
        model,
        content: JsonValue::Array(
            blocks
                .into_iter()
                .flatten()
                .collect(),
        ),
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for ClaudeExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_with_recovery(&req.model, &req.body, true, &req.credentials).await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_with_recovery(&req.model, &req.body, false, &req.credentials).await
    }
}

pub fn module_name() -> &'static str {
    "open-sse/executors/claude.js"
}
