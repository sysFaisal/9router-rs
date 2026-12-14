//! port dari 9router `open-sse/utils/ollamaTransform.js` — 1:1.
//!
//! ponytail: `TransformStream`/`ReadableStream` Web tidak ada padanan di
//! tree Rust; bentuknya adalah processor stateful [`OllamaTransform`]
//! dengan `push(chunk) -> Vec<u8>` + `flush() -> Vec<u8>` (pola
//! `open-sse/transformer/streamToJsonConverter.rs` yang sudah ada).
//! Dekode UTF-8 inkremental mengikuti `TextDecoder` dengan `{stream:true}`
//! asal (byte akhir tak lengkap ditahan sampai chunk berikut).

#![allow(dead_code)]

use std::collections::HashMap;

use serde_json::{json, Value};

/// Processor `transformToOllama(response, model)` asal.
#[derive(Debug, Default)]
pub struct OllamaTransform {
    model: String,
    buffer: String,
    pending: Vec<u8>,
    pending_tool_calls: HashMap<i64, PendingToolCall>,
}

#[derive(Debug, Clone, Default)]
struct PendingToolCall {
    id: String,
    name: String,
    arguments: String,
}

impl OllamaTransform {
    pub fn new(model: &str) -> Self {
        OllamaTransform {
            model: model.to_string(),
            ..Default::default()
        }
    }

    /// `transform(chunk, controller)` asal: kembalikan bytes yang akan
    /// di-enqueue (NDJSON lines).
    pub fn push(&mut self, chunk: &[u8]) -> Vec<u8> {
        let text = self.decode_stream(chunk);
        self.buffer.push_str(&text);
        let mut out = Vec::new();
        let lines: Vec<String> = self.buffer.split('\n').map(str::to_string).collect();
        let (complete, last) = lines.split_at(lines.len() - 1);
        self.buffer = last[0].clone();
        for line in complete {
            self.process_line(line, &mut out);
        }
        out
    }

    /// `flush(controller)` asal.
    pub fn flush(&mut self) -> Vec<u8> {
        let end = json!({
            "model": self.model,
            "message": { "role": "assistant", "content": "" },
            "done": true,
        });
        format!("{}\n", serde_json::to_string(&end).unwrap_or_default()).into_bytes()
    }

    fn decode_stream(&mut self, chunk: &[u8]) -> String {
        let mut combined = std::mem::take(&mut self.pending);
        combined.extend_from_slice(chunk);
        match std::str::from_utf8(&combined) {
            Ok(s) => {
                self.pending.clear();
                s.to_string()
            }
            Err(e) => {
                let valid = e.valid_up_to();
                let text = String::from_utf8_lossy(&combined[..valid]).into_owned();
                self.pending = combined[valid..].to_vec();
                text
            }
        }
    }

    fn process_line(&mut self, line: &str, out: &mut Vec<u8>) {
        if !line.starts_with("data:") {
            return;
        }
        let data = line[5..].trim();
        if data == "[DONE]" {
            out.extend_from_slice(&self.flush());
            return;
        }
        let Ok(parsed) = serde_json::from_str::<Value>(data) else {
            return; // Silently ignore parse errors (asal).
        };
        let choice = parsed
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|a| a.first());
        let delta = choice
            .and_then(|c| c.get("delta"))
            .cloned()
            .unwrap_or(Value::Null);
        let content = delta
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
            for tc in calls {
                let idx = tc.get("index").and_then(Value::as_i64).unwrap_or(0);
                let entry = self.pending_tool_calls.entry(idx).or_default();
                if entry.id.is_empty() {
                    entry.id = tc
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                }
                if let Some(name) = tc
                    .get("function")
                    .and_then(|f| f.get("name"))
                    .and_then(Value::as_str)
                {
                    entry.name.push_str(name);
                }
                if let Some(args) = tc
                    .get("function")
                    .and_then(|f| f.get("arguments"))
                    .and_then(Value::as_str)
                {
                    entry.arguments.push_str(args);
                }
            }
        }

        if !content.is_empty() {
            let ollama = json!({
                "model": self.model,
                "message": { "role": "assistant", "content": content },
                "done": false,
            });
            out.extend_from_slice(
                format!("{}\n", serde_json::to_string(&ollama).unwrap_or_default()).as_bytes(),
            );
        }

        let finish_reason = choice
            .and_then(|c| c.get("finish_reason"))
            .and_then(Value::as_str);
        if finish_reason == Some("tool_calls") || finish_reason == Some("stop") {
            if !self.pending_tool_calls.is_empty() {
                let mut keys: Vec<i64> = self.pending_tool_calls.keys().cloned().collect();
                keys.sort_unstable();
                let formatted_calls: Vec<Value> = keys
                    .iter()
                    .map(|k| self.pending_tool_calls.get(k).unwrap())
                    .map(|tc| {
                        let args: Value = serde_json::from_str(if tc.arguments.is_empty() {
                            "{}"
                        } else {
                            &tc.arguments
                        })
                        .unwrap_or_else(|_| json!({}));
                        json!({
                            "function": { "name": tc.name, "arguments": args }
                        })
                    })
                    .collect();
                let ollama = json!({
                    "model": self.model,
                    "message": { "role": "assistant", "content": "", "tool_calls": formatted_calls },
                    "done": true,
                });
                out.extend_from_slice(
                    format!("{}\n", serde_json::to_string(&ollama).unwrap_or_default())
                        .as_bytes(),
                );
                self.pending_tool_calls.clear();
            } else if finish_reason == Some("stop") {
                out.extend_from_slice(&self.flush());
            }
        }
    }
}

/// `transformToOllama(response, model)` asal sebagai processor.
pub fn transform_to_ollama(model: &str) -> OllamaTransform {
    OllamaTransform::new(model)
}

pub fn module_name() -> &'static str {
    "open-sse/utils/ollamaTransform.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_becomes_ndjson_and_done_closes() {
        let mut t = transform_to_ollama("m1");
        let out = t.push(b"data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n");
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("\"content\":\"hi\""));
        assert!(text.contains("\"done\":false"));
        let end = t.push(b"data: [DONE]\n");
        assert!(String::from_utf8(end).unwrap().contains("\"done\":true"));
    }
}
