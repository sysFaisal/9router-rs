//! Port 1:1 dari 9router `open-sse/transformer/streamToJsonConverter.js`
//! (105 baris): Responses API SSE stream -> satu JSON response. Dipakai
//! saat client meminta non-streaming tetapi provider memaksa streaming
//! (mis. Codex).
//!
//! JS name mapping: `processSSEMessage(msg, state)` -> method
//! [`ResponsesStreamToJsonState::process_sse_message`],
//! `convertResponsesStreamToJson(stream)` ->
//! [`convert_responses_stream_to_json`], cabang stream tidak valid ->
//! [`failed_response`].
//!
//! Perbedaan yang dipaksa port:
//! - `ReadableStream.getReader()` + `readResponsesJsonChunk` (idle
//!   timeout 120s dari `utils/responsesJsonIdleTimeout.js`) tidak
//!   di-port di sini: fungsi menerima iterator chunk
//!   `Result<Vec<u8>, E>` dan melemparkan error iterator apa adanya
//!   (padanan `throw` JS; wiring membungkus timeout per chunk).
//!   Cabang "stream null" tidak punya padanan iterator, jadi disediakan
//!   [`failed_response`] untuk dipakai wiring saat body stream kosong.
//! - `responseId` disimpan `String` (JS menyimpan nilai mentah apa
//!   adanya); id provider selalu string, number di-stringifikasi
//!   mengikuti interpolasi template literal asal.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

// ---------------------------------------------------------------------------
// Waktu & id acak (Date.now / Math.random asal)
// ---------------------------------------------------------------------------

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn now_sec() -> i64 {
    (now_ms() / 1000) as i64
}

/// `Math.random().toString(36).slice(2, 2 + len)` — char base36 acak.
fn random_base36(len: usize) -> String {
    const DIGITS36: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut buf = vec![0u8; len];
    if getrandom::fill(&mut buf).is_err() {
        // Fail-open deterministik: asal tidak pernah gagal (Math.random).
        let seed = now_ms() as u64
            ^ (std::process::id() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        for (i, byte) in buf.iter_mut().enumerate() {
            let shift = (i % 8) * 8;
            *byte = ((seed >> shift) ^ (seed.wrapping_mul(0x2545_F491_4F6C_DD1D) >> shift)) as u8;
        }
    }
    buf.iter()
        .map(|b| DIGITS36[(*b % 36) as usize] as char)
        .collect()
}

/// Truthiness JS (`value || fallback`) untuk nilai JSON.
fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `value || 0` untuk field usage (`input_tokens || 0`): falsy menjadi
/// number 0, selain itu nilai asal dipertahankan (termasuk string).
fn usage_value(v: Option<&Value>) -> Value {
    match v {
        Some(v) if js_truthy(v) => v.clone(),
        _ => json!(0),
    }
}

/// `value ?? 0` untuk `output_index` (number/string numerik).
fn js_index(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_u64().map(|u| u as i64))
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// Capture grup 1 regex asal `/^event:\s*(.+)$/m` / `/^data:\s*(.+)$/m`:
/// baris pertama yang diawali prefix, dengan spasi awal di-strip.
fn field_capture<'a>(msg: &'a str, prefix: &str) -> Option<&'a str> {
    for line in msg.lines() {
        if let Some(rest) = line.strip_prefix(prefix) {
            return Some(rest.trim_start());
        }
    }
    None
}

/// `EMPTY_RESPONSE` asal.
fn empty_usage() -> Value {
    json!({ "input_tokens": 0, "output_tokens": 0, "total_tokens": 0 })
}

// ---------------------------------------------------------------------------
// State & processSSEMessage
// ---------------------------------------------------------------------------

/// State `processSSEMessage` + `convertResponsesStreamToJson` asal.
pub struct ResponsesStreamToJsonState {
    pub response_id: String,
    pub created: i64,
    pub status: String,
    pub usage: Value,
    pub items: BTreeMap<i64, Value>,
}

impl ResponsesStreamToJsonState {
    /// State awal asal: `created = Math.floor(Date.now() / 1000)`,
    /// `status = "in_progress"`, usage kosong, items kosong.
    pub fn new() -> Self {
        Self {
            response_id: String::new(),
            created: now_sec(),
            status: "in_progress".to_string(),
            usage: empty_usage(),
            items: BTreeMap::new(),
        }
    }

    /// `processSSEMessage(msg, state)` asal.
    pub fn process_sse_message(&mut self, msg: &str) {
        if msg.trim().is_empty() {
            return;
        }
        let (Some(event_match), Some(data_match)) = (
            field_capture(msg, "event:"),
            field_capture(msg, "data:"),
        ) else {
            return;
        };

        let event_type = event_match.trim();
        let data_str = data_match.trim();
        if data_str == "[DONE]" {
            return;
        }
        let Ok(parsed) = serde_json::from_str::<Value>(data_str) else {
            return;
        };

        if event_type == "response.created" {
            if let Some(id) = parsed.get("response").and_then(|r| r.get("id")) {
                // `parsed.response?.id || state.responseId`
                let id_str = match id {
                    Value::String(s) if !s.is_empty() => Some(s.clone()),
                    Value::Number(n) if js_truthy(id) => Some(n.to_string()),
                    Value::Bool(true) => Some("true".to_string()),
                    _ => None,
                };
                if let Some(id_str) = id_str {
                    self.response_id = id_str;
                }
            }
            // `parsed.response?.created_at || state.created`
            if let Some(created) = parsed
                .get("response")
                .and_then(|r| r.get("created_at"))
                .and_then(Value::as_f64)
                .filter(|f| *f != 0.0)
            {
                self.created = created as i64;
            }
        } else if event_type == "response.output_item.done" {
            let index = js_index(parsed.get("output_index"));
            let item = parsed.get("item").cloned().unwrap_or(Value::Null);
            self.items.insert(index, item);
        } else if event_type == "response.completed" || event_type == "response.done" {
            self.status = "completed".to_string();
            if let Some(usage) = parsed.get("response").and_then(|r| r.get("usage")) {
                if let Some(obj) = self.usage.as_object_mut() {
                    obj.insert(
                        "input_tokens".to_string(),
                        usage_value(usage.get("input_tokens")),
                    );
                    obj.insert(
                        "output_tokens".to_string(),
                        usage_value(usage.get("output_tokens")),
                    );
                    obj.insert(
                        "total_tokens".to_string(),
                        usage_value(usage.get("total_tokens")),
                    );
                }
            }
        } else if event_type == "response.failed" {
            self.status = "failed".to_string();
        }
    }

    /// Bangun JSON response final asal (output terurut per indeks,
    /// indeks hilang diisi message kosong, id fallback acak).
    pub fn into_response(self) -> Value {
        let max_index = self.items.keys().max().copied().unwrap_or(-1);
        let mut output: Vec<Value> = Vec::new();
        for i in 0..=max_index {
            match self.items.get(&i) {
                // `state.items.get(i) || { type: "message", content: [], role: "assistant" }`
                Some(item) if js_truthy(item) => output.push(item.clone()),
                _ => output.push(json!({
                    "type": "message",
                    "content": [],
                    "role": "assistant"
                })),
            }
        }

        let id = if !self.response_id.is_empty() {
            self.response_id.clone()
        } else {
            format!("resp_{}_{}", now_ms(), random_base36(6))
        };
        let status = if self.status.is_empty() {
            "completed".to_string()
        } else {
            self.status.clone()
        };

        json!({
            "id": id,
            "object": "response",
            "created_at": self.created,
            "status": status,
            "output": output,
            "usage": self.usage
        })
    }
}

impl Default for ResponsesStreamToJsonState {
    fn default() -> Self {
        Self::new()
    }
}

/// Cabang stream tidak valid asal:
/// `{ id: resp_<now>, object: "response", created_at: <now sec>,
///    status: "failed", output: [], usage: EMPTY_RESPONSE }`.
pub fn failed_response() -> Value {
    json!({
        "id": format!("resp_{}", now_ms()),
        "object": "response",
        "created_at": now_sec(),
        "status": "failed",
        "output": [],
        "usage": empty_usage()
    })
}

// ---------------------------------------------------------------------------
// convertResponsesStreamToJson
// ---------------------------------------------------------------------------

/// `convertResponsesStreamToJson(stream)` asal untuk stream yang valid:
/// gabung chunk, split pada `\n\n`, proses tiap pesan, lalu proses sisa
/// buffer terakhir yang tidak diakhiri `\n\n`. Error iterator
/// diteruskan apa adanya (padanan `throw` dari
/// `readResponsesJsonChunk` asal, mis. idle-timeout).
pub fn convert_responses_stream_to_json<I, E>(chunks: I) -> Result<Value, E>
where
    I: Iterator<Item = Result<Vec<u8>, E>>,
{
    let mut state = ResponsesStreamToJsonState::new();
    let mut buffer = String::new();

    for chunk in chunks {
        let chunk = chunk?;
        buffer.push_str(&String::from_utf8_lossy(&chunk));
        let buf = std::mem::take(&mut buffer);
        let mut messages: Vec<String> = buf.split("\n\n").map(str::to_string).collect();
        buffer = messages.pop().unwrap_or_default();
        for msg in &messages {
            state.process_sse_message(msg);
        }
    }

    if !buffer.trim().is_empty() {
        state.process_sse_message(&buffer);
    }

    Ok(state.into_response())
}

pub fn module_name() -> &'static str {
    "open-sse/transformer/streamToJsonConverter.js"
}

#[cfg(test)]
mod convert_checks {
    use super::*;

    // Satu self-check port 1:1: created -> item.done (indeks 1, 0 hilang
    // diisi default) -> completed dengan usage. Terakhir tanpa "\n\n"
    // ikut diproses dari sisa buffer.
    // Jalankan: cargo test --bin 9router-rs convert_checks
    #[test]
    fn stream_to_json_orders_items_and_usage() {
        let sse = concat!(
            "event: response.created\n",
            "data: {\"response\":{\"id\":\"resp_x\",\"created_at\":1700000000}}\n\n",
            "event: response.output_item.done\n",
            "data: {\"output_index\":1,\"item\":{\"id\":\"fc_1\",\"type\":\"function_call\"}}\n\n",
            "event: response.completed\n",
            "data: {\"response\":{\"usage\":{\"input_tokens\":3,\"output_tokens\":4,\"total_tokens\":7}}}",
        );
        let result = convert_responses_stream_to_json::<_, String>(
            std::iter::once(Ok(sse.as_bytes().to_vec())),
        )
        .unwrap();

        assert_eq!(result["id"], "resp_x");
        assert_eq!(result["created_at"], 1700000000);
        assert_eq!(result["status"], "completed");
        assert_eq!(result["output"][0]["type"], "message");
        assert!(result["output"][0]["content"].as_array().unwrap().is_empty());
        assert_eq!(result["output"][1]["id"], "fc_1");
        assert_eq!(result["usage"]["input_tokens"], 3);
        assert_eq!(result["usage"]["output_tokens"], 4);
        assert_eq!(result["usage"]["total_tokens"], 7);

        let failed = failed_response();
        assert_eq!(failed["status"], "failed");
        assert!(failed["output"].as_array().unwrap().is_empty());
        assert_eq!(failed["usage"]["total_tokens"], 0);
    }

    #[test]
    fn usage_falsy_fields_become_zero() {
        let mut usage = Map::new();
        usage.insert("input_tokens".to_string(), json!(0));
        assert_eq!(usage_value(usage.get("input_tokens")), json!(0));
        assert_eq!(usage_value(None), json!(0));
    }
}
