//! Port dari 9router `open-sse/executors/chatgpt-web/browserSession.js` (213 baris).
//!
//! Decoder SSE direktur `/f/conversation` (`parseChatGptWebDirectConversation`)
//! dan guard murni diport 1:1. Sesi page-backed (`new_with_page`) nyata:
//! `start`/`submit_prompt` berjalan di `CdpContextHandle` dari pool.
//! Konstruksi page-less (`new`, untuk test) tetap seam fail-closed —
//! `start`/`submit_prompt` menolak dengan pesan page-unavailable.
//!
//! ponytail: `run_chat_gpt_web_browser_turn` menerapkan timeout race dengan
//! `tokio::time::timeout` (JS `Promise.race` + timer).

#![allow(dead_code)]

use std::sync::Arc;

use serde_json::{json, Value as JsonValue};

use super::deltaV1::{parse_chat_gpt_web_encoded_item, ChatGptWebDeltaV1Decoder};
use super::firstParty::{
    abort_chat_gpt_web_first_party_turn_on_page,
    execute_chat_gpt_web_first_party_turn_on_page_with_id, FIRST_PARTY_PAGE_UNAVAILABLE,
};
use crate::open_sse_services_browser_pool::CdpContextHandle;

/// `CHATGPT_WEB_ORIGIN` asal.
pub const CHATGPT_WEB_ORIGIN: &str = "https://chatgpt.com";
/// `DEFAULT_TURN_TIMEOUT_MS` asal.
pub const DEFAULT_TURN_TIMEOUT_MS: u64 = 180_000;

fn is_record(value: &JsonValue) -> bool {
    value.is_object()
}

fn require_prompt(value: &str) -> Result<String, String> {
    if value.trim().is_empty() {
        return Err("ChatGPT Web browser turn requires a non-empty prompt".to_string());
    }
    Ok(value.to_string())
}

/// `requireFirstPartyUrl(value)` asal.
pub fn require_first_party_url(value: &str) -> Result<String, String> {
    let origin = url_origin(value).ok_or_else(|| {
        "ChatGPT Web browser session requires a valid URL".to_string()
    })?;
    if origin != CHATGPT_WEB_ORIGIN {
        return Err(
            "ChatGPT Web browser session requires the first-party chatgpt.com origin"
                .to_string(),
        );
    }
    Ok(value.to_string())
}

fn url_origin(value: &str) -> Option<String> {
    let (scheme, rest) = value.split_once("://")?;
    if scheme.is_empty() {
        return None;
    }
    let host = rest.split('/').next().unwrap_or("");
    if host.is_empty() {
        return None;
    }
    let host = host.rsplit('@').next().unwrap_or(host);
    Some(format!("{scheme}://{host}"))
}

/// Hasil terminal asal (`maybeTerminalResult`).
#[derive(Debug, Clone, PartialEq)]
pub struct TerminalResult {
    pub conversation_id: String,
    pub turn_exchange_id: String,
    pub text: String,
    pub status: String,
    pub end_turn: bool,
}

fn maybe_terminal_result(
    snapshot: &JsonValue,
    conversation_id: &str,
    turn_exchange_id: &str,
) -> Option<TerminalResult> {
    if !is_record(snapshot) || !is_record(snapshot.get("message")?) {
        return None;
    }
    let message = snapshot.get("message")?;
    let author = message.get("author").filter(|v| is_record(v));
    let content = message.get("content").filter(|v| is_record(v));
    let parts: Vec<&JsonValue> = content
        .and_then(|c| c.get("parts"))
        .and_then(JsonValue::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    let all_strings = parts.iter().all(|p| p.is_string());
    if author?.get("role").and_then(JsonValue::as_str) != Some("assistant")
        || content?.get("content_type").and_then(JsonValue::as_str) != Some("text")
        || !all_strings
        || message.get("status").and_then(JsonValue::as_str) != Some("finished_successfully")
        || message.get("end_turn").and_then(JsonValue::as_bool) != Some(true)
    {
        return None;
    }
    let text = parts
        .iter()
        .map(|p| p.as_str().unwrap_or(""))
        .collect::<String>();
    Some(TerminalResult {
        conversation_id: conversation_id.to_string(),
        turn_exchange_id: turn_exchange_id.to_string(),
        text,
        status: "finished_successfully".to_string(),
        end_turn: true,
    })
}

fn js_stringify(value: &JsonValue) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

fn terminal_result(
    snapshot: &JsonValue,
    conversation_id: &str,
    turn_exchange_id: &str,
) -> Result<TerminalResult, String> {
    if let Some(r) = maybe_terminal_result(snapshot, conversation_id, turn_exchange_id) {
        return Ok(r);
    }
    if !is_record(snapshot) || !is_record(snapshot.get("message").unwrap_or(&JsonValue::Null)) {
        let root_keys = if is_record(snapshot) {
            let mut keys: Vec<&String> = snapshot.as_object().unwrap().keys().collect();
            keys.sort();
            keys.iter().map(|k| k.as_str()).collect::<Vec<_>>().join(",")
        } else {
            "non-object".to_string()
        };
        return Err(format!(
            "ChatGPT Web assistant document is incomplete (root={})",
            root_keys
        ));
    }
    let message = snapshot.get("message").unwrap();
    let author = message.get("author").filter(|v| is_record(v));
    let content = message.get("content").filter(|v| is_record(v));
    let parts: Vec<&JsonValue> = content
        .and_then(|c| c.get("parts"))
        .and_then(JsonValue::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    let mut message_keys: Vec<&String> = message.as_object().map(|m| m.keys().collect()).unwrap_or_default();
    message_keys.sort();
    let part_types: Vec<&str> = parts
        .iter()
        .map(|p| match p {
            JsonValue::Null => "object",
            JsonValue::Bool(_) => "boolean",
            JsonValue::Number(_) => "number",
            JsonValue::String(_) => "string",
            JsonValue::Array(_) => "object",
            JsonValue::Object(_) => "object",
        })
        .collect();
    let summary = js_stringify(&json!({
        "messageKeys": message_keys,
        "role": author.and_then(|a| a.get("role")).cloned().unwrap_or(JsonValue::Null),
        "contentType": content.and_then(|c| c.get("content_type")).cloned().unwrap_or(JsonValue::Null),
        "partCount": parts.len(),
        "partTypes": part_types,
        "status": message.get("status").cloned().unwrap_or(JsonValue::Null),
        "endTurn": message.get("end_turn").cloned().unwrap_or(JsonValue::Null),
    }));
    Err(format!(
        "ChatGPT Web assistant document is incomplete ({})",
        summary
    ))
}

fn encode_parsed_event(event: &super::deltaV1::ParsedEncodedEvent) -> String {
    let event_line = if event.event == "message" {
        String::new()
    } else {
        format!("event: {}\n", event.event)
    };
    format!("{}data: {}\n\n", event_line, event.data)
}

/// `parseChatGptWebDirectConversation(sseText)` asal.
pub fn parse_chat_gpt_web_direct_conversation(sse_text: &str) -> Result<TerminalResult, String> {
    if sse_text.trim().is_empty() {
        return Err("ChatGPT Web direct conversation returned an empty stream".to_string());
    }
    let mut decoder = ChatGptWebDeltaV1Decoder::new();
    let mut conversation_id = String::new();
    let mut turn_exchange_id = String::new();
    let mut latest_terminal: Option<TerminalResult> = None;
    for event in parse_chat_gpt_web_encoded_item(sse_text) {
        if let Some(obj) = event.json.as_ref().filter(|v| is_record(v)) {
            if let Some(s) = obj.get("conversation_id").and_then(JsonValue::as_str) {
                conversation_id = s.to_string();
            }
            if let Some(s) = obj.get("turn_exchange_id").and_then(JsonValue::as_str) {
                turn_exchange_id = s.to_string();
            }
        }
        if event.event == "delta_encoding" {
            latest_terminal = maybe_terminal_result(
                &decoder.snapshot(),
                &conversation_id,
                &turn_exchange_id,
            )
            .or(latest_terminal);
            decoder = ChatGptWebDeltaV1Decoder::new();
        }
        decoder.ingest(&encode_parsed_event(&event))?;
        latest_terminal = maybe_terminal_result(
            &decoder.snapshot(),
            &conversation_id,
            &turn_exchange_id,
        )
        .or(latest_terminal);
    }
    let result = maybe_terminal_result(&decoder.snapshot(), &conversation_id, &turn_exchange_id)
        .or(latest_terminal);
    match result {
        Some(mut r) => {
            r.conversation_id = conversation_id;
            r.turn_exchange_id = turn_exchange_id;
            Ok(r)
        }
        None => terminal_result(&decoder.snapshot(), &conversation_id, &turn_exchange_id),
    }
}

/// Request `submitPrompt` asal.
#[derive(Debug, Clone)]
pub struct SubmitPromptRequest {
    pub prompt: String,
    pub attachments: Vec<JsonValue>,
    pub plugin_hints: Vec<String>,
    pub timeout_ms: Option<u64>,
    /// `options.requestId` asal: identitas turn untuk abort eksternal.
    /// `None` menghasilkan requestId segar per submit.
    pub request_id: Option<String>,
}

/// `PlaywrightChatGptWebBrowserSession` asal — page-backed bila dibangun
/// lewat `new_with_page`; page-less (`new`) fail-closed untuk test.
/// ponytail: `Debug` tidak di-derive — `CdpContextHandle` tidak Debug.
#[derive(Clone)]
pub struct PlaywrightChatGptWebBrowserSession {
    pub page: Option<Arc<CdpContextHandle>>,
    pub page_url: String,
    pub selection: Option<JsonValue>,
    pub close_page_on_cleanup: bool,
}

impl PlaywrightChatGptWebBrowserSession {
    /// `constructor(page, options)` asal tanpa page (seam test fail-closed).
    pub fn new(page_url: Option<&str>, selection: Option<JsonValue>, close_page_on_cleanup: bool) -> Self {
        PlaywrightChatGptWebBrowserSession {
            page: None,
            page_url: page_url
                .unwrap_or("https://chatgpt.com/?temporary-chat=true")
                .to_string(),
            selection,
            close_page_on_cleanup,
        }
    }

    /// `constructor(page, options)` asal dengan page CDP nyata dari pool.
    pub fn new_with_page(
        page: Arc<CdpContextHandle>,
        page_url: Option<&str>,
        selection: Option<JsonValue>,
        close_page_on_cleanup: bool,
    ) -> Self {
        let mut session = Self::new(page_url, selection, close_page_on_cleanup);
        session.page = Some(page);
        session
    }

    /// `url()` asal.
    pub fn url(&self) -> &str {
        &self.page_url
    }

    /// `start()` asal: goto hanya bila page belum first-party, lalu
    /// verifikasi ulang URL page saat ini first-party.
    pub async fn start(&self) -> Result<(), String> {
        require_first_party_url(&self.page_url)?;
        let Some(page) = &self.page else {
            return Err(FIRST_PARTY_PAGE_UNAVAILABLE.to_string());
        };
        let current_is_first_party = page
            .page_url()
            .await
            .map(|u| {
                crate::open_sse_services_browser_pool::origin_of(&u).as_deref()
                    == Some(CHATGPT_WEB_ORIGIN)
            })
            .unwrap_or(false);
        if !current_is_first_party {
            page.goto(&self.page_url, 30_000).await?;
        }
        let current = page.page_url().await?;
        require_first_party_url(&current)?;
        Ok(())
    }

    /// Cleanup `start()` asal: tutup page hanya bila `closePageOnCleanup`.
    pub async fn cleanup(&self) {
        if self.close_page_on_cleanup {
            if let Some(page) = &self.page {
                page.close_page().await;
            }
        }
    }

    /// Paksa pensiunkan page apa pun flag-nya — hanya untuk cabang timeout
    /// tokio: turn in-page mungkin masih jalan dan page tidak aman dipakai ulang.
    pub async fn cleanup_force(&self) {
        if let Some(page) = &self.page {
            page.close_page().await;
        }
    }

    /// `submitPrompt(request)` asal — jalan di page CDP sesi.
    pub async fn submit_prompt(&self, request: &SubmitPromptRequest) -> Result<String, String> {
        if self.selection.is_none() {
            return Err("ChatGPT Web direct request requires a model selection".to_string());
        }
        require_first_party_url(&self.page_url)?;
        let prompt = require_prompt(&request.prompt)?;
        let Some(page) = &self.page else {
            return Err(FIRST_PARTY_PAGE_UNAVAILABLE.to_string());
        };
        let input = json!({
            "prompt": prompt,
            "attachments": request.attachments,
            "selection": self.selection.clone().unwrap_or(JsonValue::Null),
            "pluginHints": request.plugin_hints,
        });
        let request_id = request
            .request_id
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        execute_chat_gpt_web_first_party_turn_on_page_with_id(
            page.clone(),
            &input,
            &request_id,
            request.timeout_ms,
        )
        .await
    }
}

/// Request `runChatGptWebBrowserTurn` asal.
#[derive(Clone)]
pub struct BrowserTurnRequest {
    pub prompt: String,
    pub attachments: Vec<JsonValue>,
    pub plugin_hints: Vec<String>,
    pub timeout_ms: Option<u64>,
    /// Token pembatalan per-request klien (padanan `options.signal`
    /// asal / `ExecutorRequest.abort`). `None` hanya untuk pemanggil
    /// tanpa jalur klien; timeout in-page tetap menjadi backstop.
    pub abort: Option<tokio_util::sync::CancellationToken>,
}

impl std::fmt::Debug for BrowserTurnRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrowserTurnRequest")
            .field("prompt", &self.prompt)
            .field("attachments", &self.attachments)
            .field("plugin_hints", &self.plugin_hints)
            .field("timeout_ms", &self.timeout_ms)
            .field("abort", &self.abort.as_ref().map(|t| t.is_cancelled()))
            .finish()
    }
}

/// `runChatGptWebBrowserTurn(session, request)` asal — race timeout +
/// cleanup di finally. Bila token pembatalan klien terpasang, race
/// juga mendengarkan token: pada cancel maupun timeout, abort
/// in-page dikirim ke turn yang sedang berjalan (requestId eksplisit
/// yang sama dengan yang dipakai driver) sebelum page dipensiunkan.
pub async fn run_chat_gpt_web_browser_turn(
    session: &PlaywrightChatGptWebBrowserSession,
    request: &BrowserTurnRequest,
) -> Result<TerminalResult, String> {
    let prompt = require_prompt(&request.prompt)?;
    require_first_party_url(session.url())?;
    let timeout_ms = request.timeout_ms.unwrap_or(DEFAULT_TURN_TIMEOUT_MS);
    if timeout_ms == 0 {
        return Err("ChatGPT Web browser turn requires a positive timeout".to_string());
    }
    let request_id = uuid::Uuid::new_v4().to_string();
    let turn = async {
        session.start().await?;
        let direct_response = session
            .submit_prompt(&SubmitPromptRequest {
                prompt: prompt.clone(),
                attachments: request.attachments.clone(),
                plugin_hints: request.plugin_hints.clone(),
                timeout_ms: Some(timeout_ms),
                request_id: Some(request_id.clone()),
            })
            .await?;
        parse_chat_gpt_web_direct_conversation(&direct_response)
    };
    let result = match race_turn_with_abort(session, &request_id, turn, timeout_ms, request.abort.clone()).await {
        Ok(result) => result,
        Err(()) => {
            // Timeout tokio atau cancel klien: turn in-page bisa belum
            // berhenti — pensiunkan page paksa sebelum gagal, apa pun
            // `close_page_on_cleanup`. Abort evaluate (di
            // race_turn_with_abort) sudah meminta driver berhenti di
            // titik await berikutnya; close adalah jaring pengaman.
            session.cleanup_force().await;
            return Err("ChatGPT Web browser turn timed out".to_string());
        }
    };
    session.cleanup().await;
    result
}

/// Race satu turn melawan deadline tokio dan token pembatalan klien.
/// Pada kalah race, kirim abort in-page ke requestId turn
/// (`abort_chat_gpt_web_first_party_turn_on_page` asli via dispatcher
/// CDP yang tidak lagi mengambil conn lock turn) lalu laporkan Err.
/// Abort evaluate bersifat best-effort: kegagalannya tidak
/// menggantikan pesan timeout pemanggil.
async fn race_turn_with_abort<T>(
    session: &PlaywrightChatGptWebBrowserSession,
    request_id: &str,
    turn: impl std::future::Future<Output = Result<T, String>>,
    timeout_ms: u64,
    abort: Option<tokio_util::sync::CancellationToken>,
) -> Result<Result<T, String>, ()> {
    tokio::pin!(turn);
    let deadline = tokio::time::sleep(std::time::Duration::from_millis(timeout_ms));
    tokio::pin!(deadline);
    let aborted = async {
        match &abort {
            Some(token) => token.cancelled().await,
            None => std::future::pending::<()>().await,
        }
    };
    tokio::pin!(aborted);
    let outcome = tokio::select! {
        result = &mut turn => Ok(result),
        _ = &mut deadline => Err(()),
        _ = &mut aborted => Err(()),
    };
    if outcome.is_err() {
        if let Some(page) = session.page.clone() {
            let _ = abort_chat_gpt_web_first_party_turn_on_page(page, request_id).await;
        }
    }
    outcome
}

pub fn module_name() -> &'static str {
    "open-sse/executors/chatgpt-web/browserSession.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn direct_parse_happy_path() {
        // delta_encoding v1 + delta add root document + [DONE]
        let doc = json!({
            "message": {
                "author": {"role": "assistant"},
                "content": {"content_type": "text", "parts": ["Hello", " world"]},
                "status": "finished_successfully",
                "end_turn": true
            }
        });
        let mut sse = String::from("event: delta_encoding\ndata: \"v1\"\n\n");
        sse.push_str(&format!("event: delta\ndata: {}\n\n", json!({"p": "", "o": "add", "v": doc})));
        sse.push_str("data: [DONE]\n\n");
        let r = parse_chat_gpt_web_direct_conversation(&sse).unwrap();
        assert_eq!(r.text, "Hello world");
        assert!(r.end_turn);
    }

    #[test]
    fn direct_parse_empty_and_incomplete() {
        assert!(parse_chat_gpt_web_direct_conversation("  ")
            .unwrap_err()
            .contains("empty stream"));
        let err = parse_chat_gpt_web_direct_conversation("data: {}\n\n").unwrap_err();
        assert!(err.contains("assistant document is incomplete"), "{err}");
    }

    #[tokio::test]
    async fn page_less_start_is_fail_closed() {
        let session = PlaywrightChatGptWebBrowserSession::new(
            Some("https://chatgpt.com/?temporary-chat=true"),
            Some(json!({"kind": "free", "thinkEnabled": false})),
            false,
        );
        let err = session.start().await.unwrap_err();
        assert_eq!(err, FIRST_PARTY_PAGE_UNAVAILABLE);
    }

    #[test]
    fn first_party_url_guard() {
        assert!(require_first_party_url("https://chatgpt.com/?temporary-chat=true").is_ok());
        assert!(require_first_party_url("https://evil.com/")
            .unwrap_err()
            .contains("first-party chatgpt.com origin"));
        assert!(require_first_party_url("not a url")
            .unwrap_err()
            .contains("requires a valid URL"));
    }
}
