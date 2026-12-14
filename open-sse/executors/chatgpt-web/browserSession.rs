//! Port dari 9router `open-sse/executors/chatgpt-web/browserSession.js` (213 baris).
//!
//! Decoder SSE direktur `/f/conversation` (`parseChatGptWebDirectConversation`)
//! dan guard murni diport 1:1. Kelas Playwright
//! (`PlaywrightChatGptWebBrowserSession`) adalah seam fail-closed: konstruktor
//! prompt/url/selection divalidasi persis asal, tetapi `start`/`submit_prompt`
//! menolak dengan pesan page-unavailable — tidak ada sukses palsu.
//!
//! ponytail: `run_chat_gpt_web_browser_turn` menerapkan timeout race dengan
//! `tokio::time::timeout` (JS `Promise.race` + timer).

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

use super::deltaV1::{parse_chat_gpt_web_encoded_item, ChatGptWebDeltaV1Decoder};
use super::firstParty::{execute_chat_gpt_web_first_party_turn, FIRST_PARTY_PAGE_UNAVAILABLE};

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
}

/// `PlaywrightChatGptWebBrowserSession` asal — seam fail-closed.
#[derive(Debug, Clone)]
pub struct PlaywrightChatGptWebBrowserSession {
    pub page_url: String,
    pub selection: Option<JsonValue>,
    pub close_page_on_cleanup: bool,
}

impl PlaywrightChatGptWebBrowserSession {
    /// `constructor(page, options)` asal (page tidak dibawa — tidak ada Playwright).
    pub fn new(page_url: Option<&str>, selection: Option<JsonValue>, close_page_on_cleanup: bool) -> Self {
        PlaywrightChatGptWebBrowserSession {
            page_url: page_url
                .unwrap_or("https://chatgpt.com/?temporary-chat=true")
                .to_string(),
            selection,
            close_page_on_cleanup,
        }
    }

    /// `url()` asal.
    pub fn url(&self) -> &str {
        &self.page_url
    }

    /// `start()` asal — fail-closed (validasi URL persis asal dulu).
    pub async fn start(&self) -> Result<(), String> {
        require_first_party_url(&self.page_url)?;
        // ponytail: tanpa Playwright, goto/warmup tidak tersedia.
        Err(FIRST_PARTY_PAGE_UNAVAILABLE.to_string())
    }

    /// `submitPrompt(request)` asal — fail-closed.
    pub async fn submit_prompt(&self, request: &SubmitPromptRequest) -> Result<String, String> {
        if self.selection.is_none() {
            return Err("ChatGPT Web direct request requires a model selection".to_string());
        }
        require_first_party_url(&self.page_url)?;
        require_prompt(&request.prompt)?;
        let input = json!({
            "prompt": request.prompt,
            "attachments": request.attachments,
            "selection": self.selection.clone().unwrap_or(JsonValue::Null),
            "pluginHints": request.plugin_hints,
        });
        execute_chat_gpt_web_first_party_turn(&input).await
    }
}

/// Request `runChatGptWebBrowserTurn` asal.
#[derive(Debug, Clone)]
pub struct BrowserTurnRequest {
    pub prompt: String,
    pub attachments: Vec<JsonValue>,
    pub plugin_hints: Vec<String>,
    pub timeout_ms: Option<u64>,
}

/// `runChatGptWebBrowserTurn(session, request)` asal — fail-closed dengan race timeout.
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
    let turn = async {
        session.start().await?;
        let direct_response = session
            .submit_prompt(&SubmitPromptRequest {
                prompt: prompt.clone(),
                attachments: request.attachments.clone(),
                plugin_hints: request.plugin_hints.clone(),
            })
            .await?;
        parse_chat_gpt_web_direct_conversation(&direct_response)
    };
    match tokio::time::timeout(std::time::Duration::from_millis(timeout_ms), turn).await {
        Ok(result) => result,
        Err(_) => Err("ChatGPT Web browser turn timed out".to_string()),
    }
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
