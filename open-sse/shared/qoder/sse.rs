//! Port 1:1 dari 9router `open-sse/shared/qoder/sse.js` (208 baris).
//!
//! Mapping nama: `canonicalizeQoderUsage -> canonicalize_qoder_usage`,
//! `createQoderSseCoalescer -> QoderSseCoalescer` (struct; `handleInner ->
//! handle_inner`, `flush -> flush`, getter `doneEmitted -> done_emitted()`).
//! Helper privat asal (`num`, `finishReasonOf`, `hasValuableDelta`,
//! `parseInner`) menjadi fn privat.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `controller.enqueue(encoder.encode(text))` asal digantikan `Vec<u8>`
//!   yang dikembalikan tiap panggilan (`handle_inner`/`flush` mengembalikan
//!   byte yang akan di-enqueue pemanggil) — pemanggil (executor) yang
//!   mengurus stream. Urutan chunk dan isi persis sama.
//! - `Date.now()` asal untuk id fallback `qoder-<ms>` dipertahankan
//!   (SystemTime millis).
//! - `handle_inner -> bool terminal` menggantikan `{terminal: true}` / `{}`.
//!
//! Logika coalesce dipertahankan 1:1: frame finish+usage ditahan sampai
//! keduanya tiba, lalu satu chunk terminal `{choices:[{delta:{},
//! finish_reason}], usage}` + `[DONE]` di-emit.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

fn num(v: Option<&JsonValue>) -> Option<f64> {
    let v = v?;
    if v.is_number() {
        let n = v.as_f64()?;
        n.is_finite().then_some(n)
    } else if let Some(s) = v.as_str() {
        // `Number(v)` JS mengonversi string numerik; string kosong -> 0.
        let t = s.trim();
        if t.is_empty() {
            return Some(0.0);
        }
        t.parse::<f64>().ok().filter(|n| n.is_finite())
    } else {
        // Number(true)=1, Number(null)=0 di JS — asal hanya
        // mengonsumsinya lewat field usage numerik, jadi None aman.
        None
    }
}

/**
 * Normalize Qoder/OpenAI usage into the shape stream.js + Claude translation
 * already understand (prompt_tokens + prompt_tokens_details.cached_tokens).
 */
pub fn canonicalize_qoder_usage(usage: Option<&JsonValue>) -> Option<JsonValue> {
    let usage = usage?;
    if !usage.is_object() {
        return None;
    }
    let prompt = num(usage.get("prompt_tokens").or_else(|| usage.get("input_tokens")));
    let completion = num(
        usage
            .get("completion_tokens")
            .or_else(|| usage.get("output_tokens")),
    );
    if prompt.is_none() && completion.is_none() {
        return None;
    }

    let mut details: Map<String, JsonValue> = usage
        .get("prompt_tokens_details")
        .filter(|d| d.is_object())
        .and_then(JsonValue::as_object)
        .cloned()
        .unwrap_or_default();
    let cached = num(
        details
            .get("cached_tokens")
            .or_else(|| usage.get("cached_tokens"))
            .or_else(|| usage.get("prompt_cache_hit_tokens"))
            .or_else(|| usage.get("cache_read_input_tokens")),
    );
    let cache_creation = num(
        details
            .get("cache_creation_tokens")
            .or_else(|| usage.get("cache_creation_input_tokens")),
    );

    let prompt_tokens = prompt.unwrap_or(0.0);
    let completion_tokens = completion.unwrap_or(0.0);
    let total = num(usage.get("total_tokens"))
        .unwrap_or(prompt_tokens + completion_tokens);

    let mut out = Map::new();
    out.insert("prompt_tokens".to_string(), json!(as_int(prompt_tokens)));
    out.insert("completion_tokens".to_string(), json!(as_int(completion_tokens)));
    out.insert("total_tokens".to_string(), json!(as_int(total)));

    if let Some(cached) = cached {
        out.insert("cached_tokens".to_string(), json!(as_int(cached)));
        details.insert("cached_tokens".to_string(), json!(as_int(cached)));
    }
    if let Some(cache_creation) = cache_creation {
        details.insert(
            "cache_creation_tokens".to_string(),
            json!(as_int(cache_creation)),
        );
    }
    if !details.is_empty() {
        out.insert("prompt_tokens_details".to_string(), JsonValue::Object(details));
    }
    if let Some(ctd) = usage.get("completion_tokens_details").filter(|d| d.is_object()) {
        out.insert("completion_tokens_details".to_string(), ctd.clone());
    }
    let reasoning = num(
        usage
            .get("reasoning_tokens")
            .or_else(|| usage.get("completion_tokens_details").and_then(|d| d.get("reasoning_tokens"))),
    );
    if let Some(reasoning) = reasoning {
        out.insert("reasoning_tokens".to_string(), json!(as_int(reasoning)));
    }
    Some(JsonValue::Object(out))
}

fn as_int(n: f64) -> serde_json::Number {
    // Nilai JS number bulat ditulis tanpa desimal; serde_json::json!(f64)
    // akan menulis "180000.0" untuk float — pakai i64 bila bulat (kasus usage).
    if n == n.trunc() && n.abs() < 9_007_199_254_740_992.0 {
        serde_json::Number::from(n as i64)
    } else {
        serde_json::Number::from_f64(n).unwrap_or_else(|| serde_json::Number::from(0))
    }
}

fn finish_reason_of(parsed: &JsonValue) -> Option<String> {
    let choice = parsed
        .get("choices")
        .and_then(JsonValue::as_array)
        .and_then(|a| a.first());
    let pick = |v: Option<&JsonValue>| -> Option<String> {
        v.and_then(JsonValue::as_str).filter(|s| !s.is_empty()).map(str::to_string)
    };
    pick(choice.and_then(|c| c.get("finish_reason")))
        .or_else(|| pick(choice.and_then(|c| c.get("delta")).and_then(|d| d.get("finish_reason"))))
        .or_else(|| pick(parsed.get("finish_reason")))
}

fn has_valuable_delta(parsed: &JsonValue) -> bool {
    let Some(delta) = parsed
        .get("choices")
        .and_then(JsonValue::as_array)
        .and_then(|a| a.first())
        .and_then(|c| c.get("delta"))
        .filter(|d| d.is_object())
    else {
        return false;
    };
    if delta
        .get("content")
        .and_then(JsonValue::as_str)
        .map_or(false, |s| !s.is_empty())
    {
        return true;
    }
    if delta
        .get("reasoning_content")
        .and_then(JsonValue::as_str)
        .map_or(false, |s| !s.is_empty())
    {
        return true;
    }
    if delta
        .get("tool_calls")
        .and_then(JsonValue::as_array)
        .map_or(false, |a| !a.is_empty())
    {
        return true;
    }
    // `if (delta.role) return true` — truthy JS (string non-kosong / object).
    match delta.get("role") {
        Some(JsonValue::String(s)) => !s.is_empty(),
        Some(v) => !v.is_null(),
        None => false,
    }
}

enum ParsedInner {
    Done,
    Raw(String),
    Parsed(JsonValue),
    Empty,
}

fn parse_inner(inner: Option<&JsonValue>) -> ParsedInner {
    let Some(inner) = inner else {
        return ParsedInner::Empty;
    };
    if inner.is_null() || inner.as_str() == Some("") {
        return ParsedInner::Empty;
    }
    if inner.as_str() == Some("[DONE]") {
        return ParsedInner::Done;
    }
    match inner {
        JsonValue::String(text) => match serde_json::from_str::<JsonValue>(text) {
            Ok(parsed) => ParsedInner::Parsed(parsed),
            Err(_) => ParsedInner::Raw(text.clone()),
        },
        JsonValue::Object(_) | JsonValue::Array(_) => ParsedInner::Parsed(inner.clone()),
        other => ParsedInner::Raw(other.to_string()),
    }
}

fn now_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// Padanan persis `.replace(/\r?\n/g, "")` asal (hanya "\r\n" dan "\n").
fn sanitize_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' && chars.peek() == Some(&'\n') {
            chars.next();
        } else if c == '\n' {
            // sudah ditangani pasangan di atas; '\n' telanjang jatuh ke sini
            continue;
        } else {
            out.push(c);
        }
    }
    out
}

/**
 * @param opts.model   model fallback untuk chunk terminal
 * @param opts.sseDone "data: [DONE]\n\n"
 */
pub struct QoderSseCoalescer {
    model: String,
    sse_done: String,
    pending_finish: Option<String>,
    pending_usage: Option<JsonValue>,
    last_id: Option<String>,
    last_created: Option<f64>,
    last_model: Option<String>,
    done_emitted: bool,
    finish_already_forwarded: bool,
}

impl QoderSseCoalescer {
    pub fn new(model: impl Into<String>, sse_done: impl Into<String>) -> Self {
        let model = model.into();
        QoderSseCoalescer {
            last_model: Some(model.clone()),
            model,
            sse_done: sse_done.into(),
            pending_finish: None,
            pending_usage: None,
            last_id: None,
            last_created: None,
            done_emitted: false,
            finish_already_forwarded: false,
        }
    }

    pub fn done_emitted(&self) -> bool {
        self.done_emitted
    }

    fn emit_json(&self, out: &mut Vec<u8>, obj: &JsonValue) {
        let sanitized = sanitize_line(&obj.to_string());
        out.extend_from_slice(format!("data: {sanitized}\n\n").as_bytes());
    }

    fn emit_raw(&self, out: &mut Vec<u8>, text: &str) {
        let body = sanitize_line(text);
        out.extend_from_slice(format!("data: {body}\n\n").as_bytes());
    }

    fn emit_done(&mut self, out: &mut Vec<u8>) {
        if self.done_emitted {
            return;
        }
        out.extend_from_slice(self.sse_done.as_bytes());
        self.done_emitted = true;
    }

    fn emit_terminal(&mut self, out: &mut Vec<u8>) {
        if self.pending_finish.is_none() && self.pending_usage.is_none() {
            return;
        }
        let mut chunk = Map::new();
        chunk.insert(
            "id".to_string(),
            JsonValue::String(
                self.last_id
                    .clone()
                    .unwrap_or_else(|| format!("qoder-{}", now_millis())),
            ),
        );
        chunk.insert(
            "object".to_string(),
            JsonValue::String("chat.completion.chunk".to_string()),
        );
        let created = self
            .last_created
            .filter(|n| n.is_finite())
            .map(|n| n as i64)
            .unwrap_or_else(|| (now_millis() / 1000) as i64);
        chunk.insert("created".to_string(), json!(created));
        chunk.insert(
            "model".to_string(),
            JsonValue::String(
                self.last_model
                    .clone()
                    .filter(|m| !m.is_empty())
                    .unwrap_or_else(|| self.model.clone()),
            ),
        );
        chunk.insert(
            "choices".to_string(),
            json!([{
                "index": 0,
                "delta": {},
                "finish_reason": self.pending_finish.clone().unwrap_or_else(|| "stop".to_string()),
            }]),
        );
        if let Some(usage) = &self.pending_usage {
            chunk.insert("usage".to_string(), usage.clone());
        }
        self.emit_json(out, &JsonValue::Object(chunk));
        self.pending_finish = None;
        self.pending_usage = None;
    }

    pub fn flush(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        if self.done_emitted {
            return out;
        }
        if self.pending_usage.is_some()
            || (self.pending_finish.is_some() && !self.finish_already_forwarded)
        {
            self.emit_terminal(&mut out);
        }
        self.emit_done(&mut out);
        out
    }

    /// Mengembalikan (byte untuk stream, terminal?).
    pub fn handle_inner(&mut self, inner: Option<&JsonValue>) -> (Vec<u8>, bool) {
        let mut out: Vec<u8> = Vec::new();
        if self.done_emitted {
            return (out, true);
        }
        match parse_inner(inner) {
            ParsedInner::Done => {
                let flushed = self.flush();
                out.extend_from_slice(&flushed);
                return (out, true);
            }
            ParsedInner::Raw(text) => {
                self.emit_raw(&mut out, &text);
                return (out, false);
            }
            ParsedInner::Empty => return (out, false),
            ParsedInner::Parsed(parsed) => {
                if !parsed.is_object() {
                    return (out, false);
                }
                if let Some(id) = parsed.get("id").and_then(JsonValue::as_str) {
                    if !id.is_empty() {
                        self.last_id = Some(id.to_string());
                    }
                }
                if let Some(created) = parsed.get("created").and_then(JsonValue::as_f64) {
                    if parsed.get("created").map(|v| v.is_number()).unwrap_or(false) {
                        self.last_created = Some(created);
                    }
                }
                if let Some(m) = parsed.get("model").and_then(JsonValue::as_str) {
                    if !m.is_empty() {
                        self.last_model = Some(m.to_string());
                    }
                }

                if let Some(usage) = canonicalize_qoder_usage(parsed.get("usage")) {
                    self.pending_usage = Some(usage);
                }

                let finish = finish_reason_of(&parsed);
                if has_valuable_delta(&parsed) {
                    // Stream content as-is (preserves upstream JSON for tests/clients).
                    let raw_text = match inner.and_then(JsonValue::as_str) {
                        Some(s) => s.to_string(),
                        None => parsed.to_string(),
                    };
                    self.emit_raw(&mut out, &raw_text);
                    if let Some(f) = &finish {
                        self.finish_already_forwarded = true;
                        // Keep finish around only if we still need a usage trailer.
                        self.pending_finish = if self.pending_usage.is_some() {
                            Some(f.clone())
                        } else {
                            None
                        };
                    }
                    if self.pending_finish.is_some() && self.pending_usage.is_some() {
                        self.emit_terminal(&mut out);
                        self.emit_done(&mut out);
                        return (out, true);
                    }
                    return (out, false);
                }

                if let Some(f) = &finish {
                    self.pending_finish = Some(f.clone());
                }

                // Empty finish and/or usage-only: emit as soon as we have both (Qoder
                // order is finish then usage). Don't wait for the later [DONE]/keepalive.
                if (self.pending_finish.is_some() || self.finish_already_forwarded)
                    && self.pending_usage.is_some()
                {
                    if self.pending_finish.is_none() {
                        self.pending_finish = Some("stop".to_string());
                    }
                    self.emit_terminal(&mut out);
                    self.emit_done(&mut out);
                    return (out, true);
                }
                (out, false)
            }
        }
    }
}

pub fn module_name() -> &'static str {
    "open-sse/shared/qoder/sse.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text(bytes: &[u8]) -> String {
        String::from_utf8(bytes.to_vec()).expect("utf8")
    }

    #[test]
    fn canonicalizes_usage_shapes() {
        let u = canonicalize_qoder_usage(Some(&json!({
            "prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15,
            "prompt_tokens_details": {"cached_tokens": 3},
            "completion_tokens_details": {"reasoning_tokens": 2}
        }))).expect("usage");
        assert_eq!(u["prompt_tokens"], 10);
        assert_eq!(u["completion_tokens"], 5);
        assert_eq!(u["total_tokens"], 15);
        assert_eq!(u["cached_tokens"], 3);
        assert_eq!(u["prompt_tokens_details"]["cached_tokens"], 3);
        assert_eq!(u["completion_tokens_details"]["reasoning_tokens"], 2);
        assert_eq!(u["reasoning_tokens"], 2);

        // input/output alias + total dihitung.
        let u = canonicalize_qoder_usage(Some(&json!({"input_tokens": 7, "output_tokens": 8}))).expect("usage");
        assert_eq!(u["total_tokens"], 15);
        assert!(u.get("prompt_tokens_details").is_none());

        assert!(canonicalize_qoder_usage(Some(&json!({}))).is_none());
        assert!(canonicalize_qoder_usage(Some(&json!([1]))).is_none());
        assert!(canonicalize_qoder_usage(None).is_none());
    }

    #[test]
    fn coalesces_finish_then_usage() {
        let mut c = QoderSseCoalescer::new("qmodel", "data: [DONE]\n\n");
        let (out, term) = c.handle_inner(Some(&json!({
            "id": "chatcmpl-1", "model": "qmodel", "created": 123,
            "choices": [{"delta": {"content": "hi"}}]
        })));
        assert!(!term);
        assert!(text(&out).contains("\"content\":\"hi\""));

        // finish kosong ditahan.
        let (out, term) = c.handle_inner(Some(&json!({
            "choices": [{"delta": {}, "finish_reason": "stop"}]
        })));
        assert!(!term);
        assert!(out.is_empty());

        // usage tiba -> satu chunk terminal + [DONE], terminal=true.
        let (out, term) = c.handle_inner(Some(&json!({
            "usage": {"prompt_tokens": 10, "completion_tokens": 5}
        })));
        assert!(term);
        let s = text(&out);
        assert!(s.contains("\"finish_reason\":\"stop\""), "{s}");
        assert!(s.contains("\"prompt_tokens\":10"), "{s}");
        assert!(s.contains("\"id\":\"chatcmpl-1\""), "{s}");
        assert!(s.ends_with("data: [DONE]\n\n"), "{s}");
        assert!(c.done_emitted());
        // Setelah done: handle_inner selalu terminal tanpa output.
        let (out2, term2) = c.handle_inner(Some(&json!({"choices": [{"delta": {"content": "x"}}]})));
        assert!(term2 && out2.is_empty());
    }

    #[test]
    fn flush_emits_pending_and_done_once() {
        let mut c = QoderSseCoalescer::new("m", "data: [DONE]\n\n");
        let (out, term) = c.handle_inner(Some(&JsonValue::String("[DONE]".into())));
        assert!(term);
        assert_eq!(text(&out), "data: [DONE]\n\n");
        assert!(c.flush().is_empty());
    }

    #[test]
    fn raw_and_garbage_pass_through() {
        let mut c = QoderSseCoalescer::new("m", "data: [DONE]\n\n");
        let (out, term) = c.handle_inner(Some(&JsonValue::String("keepalive".into())));
        assert!(!term);
        assert_eq!(text(&out), "data: keepalive\n\n");
        let (out, term) = c.handle_inner(None);
        assert!(!term && out.is_empty());
    }
}
