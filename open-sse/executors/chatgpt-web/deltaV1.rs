//! Port dari 9router `open-sse/executors/chatgpt-web/deltaV1.js` (252 baris).
//!
//! Decoder stateful untuk stream dokumen `delta_encoding: v1` ChatGPT:
//! JSON Pointer add/append/patch/replace dengan guard key tidak aman
//! (`__proto__`/`constructor`/`prototype`). `structuredClone` JS diganti
//! `JsonValue::clone`.

#![allow(dead_code)]

use serde_json::{Map, Value as JsonValue};

fn is_record(value: &JsonValue) -> bool {
    value.is_object()
}

fn clone_value(value: &JsonValue) -> JsonValue {
    value.clone()
}

fn is_unsafe_segment(segment: &str) -> bool {
    matches!(segment, "__proto__" | "constructor" | "prototype")
}

fn assert_safe_value(value: &JsonValue) -> Result<(), String> {
    match value {
        JsonValue::Array(items) => {
            for item in items {
                assert_safe_value(item)?;
            }
            Ok(())
        }
        JsonValue::Object(map) => {
            for (key, item) in map {
                if is_unsafe_segment(key) {
                    return Err(format!("Unsafe object key in ChatGPT Web delta: {key}"));
                }
                assert_safe_value(item)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn parse_json(data: &str) -> Option<JsonValue> {
    serde_json::from_str::<JsonValue>(data).ok()
}

/// Satu frame hasil `parseChatGptWebEncodedItem`.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedEncodedEvent {
    pub event: String,
    pub data: String,
    pub json: Option<JsonValue>,
    pub done: bool,
}

/// `parseChatGptWebEncodedItem(encodedItem)` asal — parse SSE text satu
/// item menjadi event frames. `json` absen pada `[DONE]`/gagal parse.
pub fn parse_chat_gpt_web_encoded_item(encoded_item: &str) -> Vec<ParsedEncodedEvent> {
    let normalized = encoded_item.replace("\r\n", "\n").replace('\r', "\n");
    let mut events = Vec::new();
    let mut event_name = "message".to_string();
    let mut data_lines: Vec<String> = Vec::new();
    let mut has_data = false;

    fn dispatch(
        events: &mut Vec<ParsedEncodedEvent>,
        event_name: &mut String,
        data_lines: &mut Vec<String>,
        has_data: &mut bool,
    ) {
        if !*has_data {
            *event_name = "message".to_string();
            data_lines.clear();
            return;
        }
        let data = data_lines.join("\n");
        let parsed = if data == "[DONE]" {
            None
        } else {
            parse_json(&data)
        };
        events.push(ParsedEncodedEvent {
            event: event_name.clone(),
            data: data.clone(),
            json: parsed,
            done: data == "[DONE]",
        });
        *event_name = "message".to_string();
        data_lines.clear();
        *has_data = false;
    }

    for line in normalized.split('\n') {
        if line.is_empty() {
            dispatch(&mut events, &mut event_name, &mut data_lines, &mut has_data);
            continue;
        }
        if line.starts_with(':') {
            continue;
        }
        let (field, mut value) = match line.find(':') {
            Some(colon) => (&line[..colon], &line[colon + 1..]),
            None => (line, ""),
        };
        if let Some(stripped) = value.strip_prefix(' ') {
            value = stripped;
        }
        if field == "event" {
            event_name = if value.is_empty() {
                "message".to_string()
            } else {
                value.to_string()
            };
        } else if field == "data" {
            data_lines.push(value.to_string());
            has_data = true;
        }
    }
    dispatch(&mut events, &mut event_name, &mut data_lines, &mut has_data);
    events
}

fn pointer_segments(pointer: &str) -> Result<Vec<String>, String> {
    if pointer.is_empty() {
        return Ok(Vec::new());
    }
    if !pointer.starts_with('/') {
        return Err(format!("Invalid ChatGPT Web JSON Pointer: {pointer}"));
    }
    let mut segments = Vec::new();
    for segment in pointer[1..].split('/') {
        let decoded = segment.replace("~1", "/").replace("~0", "~");
        if is_unsafe_segment(&decoded) {
            return Err(format!("Unsafe JSON Pointer segment: {decoded}"));
        }
        segments.push(decoded);
    }
    Ok(segments)
}

fn array_index(segment: &str, length: usize, allow_end: bool) -> Result<usize, String> {
    if allow_end && segment == "-" {
        return Ok(length);
    }
    let valid_digits = !segment.is_empty()
        && segment.bytes().all(|b| b.is_ascii_digit())
        && (segment.len() == 1 || !segment.starts_with('0'));
    if !valid_digits {
        return Err(format!("Invalid ChatGPT Web array index: {segment}"));
    }
    let index: usize = segment
        .parse()
        .map_err(|_| format!("ChatGPT Web array index is out of bounds: {segment}"))?;
    let upper_bound = if allow_end { length } else { length.saturating_sub(1) };
    if index > upper_bound || (length == 0 && !allow_end) {
        return Err(format!("ChatGPT Web array index is out of bounds: {segment}"));
    }
    Ok(index)
}

fn js_typeof(value: &JsonValue) -> &'static str {
    match value {
        JsonValue::Null => "object",
        JsonValue::Bool(_) => "boolean",
        JsonValue::Number(_) => "number",
        JsonValue::String(_) => "string",
        JsonValue::Array(_) => "object",
        JsonValue::Object(_) => "object",
    }
}

fn append_value(current: Option<&JsonValue>, incoming: &JsonValue) -> Result<JsonValue, String> {
    assert_safe_value(incoming)?;
    match current {
        None | Some(JsonValue::Null) => return Ok(clone_value(incoming)),
        _ => {}
    }
    let current = current.unwrap();
    if let (JsonValue::String(a), JsonValue::String(b)) = (current, incoming) {
        let mut out = a.clone();
        out.push_str(b);
        return Ok(JsonValue::String(out));
    }
    if let JsonValue::Array(items) = current {
        let mut result = items.clone();
        if let JsonValue::Array(incoming_items) = incoming {
            result.extend(incoming_items.iter().cloned());
        } else {
            result.push(clone_value(incoming));
        }
        return Ok(JsonValue::Array(result));
    }
    if let (JsonValue::Object(a), JsonValue::Object(b)) = (current, incoming) {
        let mut result = a.clone();
        for (k, v) in b {
            result.insert(k.clone(), v.clone());
        }
        return Ok(JsonValue::Object(result));
    }
    Err(format!(
        "Cannot append ChatGPT Web delta values ({}, {})",
        js_typeof(current),
        js_typeof(incoming)
    ))
}

fn require_operation(value: Option<&JsonValue>) -> Result<String, String> {
    let rendered = match value {
        Some(JsonValue::String(s)) => s.clone(),
        Some(other) => js_stringify(other),
        None => "undefined".to_string(),
    };
    if matches!(rendered.as_str(), "add" | "append" | "patch" | "replace")
        && matches!(value, Some(JsonValue::String(_)))
    {
        Ok(rendered)
    } else {
        Err(format!("Unsupported delta operation: {rendered}"))
    }
}

fn js_stringify(value: &JsonValue) -> String {
    match value {
        JsonValue::Null => "null".to_string(),
        JsonValue::Bool(b) => b.to_string(),
        JsonValue::Number(n) => n.to_string(),
        JsonValue::String(s) => s.clone(),
        _ => serde_json::to_string(value).unwrap_or_default(),
    }
}

/// Hasil `ingest` decoder asal.
#[derive(Debug, Clone)]
pub struct IngestResult {
    pub events: Vec<ParsedEncodedEvent>,
    pub changed: bool,
    pub done: bool,
}

/// `ChatGptWebDeltaV1Decoder` asal.
#[derive(Debug, Default)]
pub struct ChatGptWebDeltaV1Decoder {
    document: Option<JsonValue>,
    last_path: Option<String>,
    last_operation: Option<String>,
    stream_done: bool,
}

impl ChatGptWebDeltaV1Decoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// `snapshot()` asal (`structuredClone(document)`; `null` sebelum ada dokumen).
    pub fn snapshot(&self) -> JsonValue {
        self.document.clone().unwrap_or(JsonValue::Null)
    }

    pub fn ingest(&mut self, encoded_item: &str) -> Result<IngestResult, String> {
        let events = parse_chat_gpt_web_encoded_item(encoded_item);
        let mut changed = false;
        for event in &events {
            if event.event == "delta_encoding" {
                match &event.json {
                    Some(JsonValue::String(s)) if s == "v1" => {}
                    other => {
                        let rendered = other
                            .as_ref()
                            .map(js_stringify)
                            .unwrap_or_else(|| "undefined".to_string());
                        return Err(format!(
                            "Unsupported ChatGPT Web delta encoding: {rendered}"
                        ));
                    }
                }
                self.document = None;
                self.last_path = None;
                self.last_operation = None;
                self.stream_done = false;
                continue;
            }
            if event.event == "delta" {
                let payload = event.json.clone().unwrap_or(JsonValue::Null);
                self.apply_delta(&payload)?;
                changed = true;
            }
            if event.done {
                self.stream_done = true;
            }
        }
        Ok(IngestResult {
            events,
            changed,
            done: self.stream_done,
        })
    }

    fn apply_delta(&mut self, value: &JsonValue) -> Result<(), String> {
        if !is_record(value) {
            return Err("ChatGPT Web delta payload must be an object".to_string());
        }
        let path_value = value.get("p");
        let path: Option<String> = match path_value {
            None => self.last_path.clone(),
            Some(JsonValue::Null) if path_value_is_undefined(value) => {
                self.last_path.clone()
            }
            Some(JsonValue::String(s)) => Some(s.clone()),
            _ => None,
        };
        let operation: Option<String> = if value.get("o").is_none() {
            self.last_operation.clone()
        } else {
            Some(require_operation(value.get("o"))?)
        };
        if path.is_none() || operation.is_none() {
            return Err(
                "ChatGPT Web delta requires a current or inherited path and operation"
                    .to_string(),
            );
        }
        let path = path.unwrap();
        let operation = operation.unwrap();
        self.last_path = Some(path.clone());
        self.last_operation = Some(operation.clone());
        self.apply_at(&path, &operation, value.get("v").cloned().unwrap_or(JsonValue::Null))
    }

    fn apply_at(&mut self, path: &str, operation: &str, value: JsonValue) -> Result<(), String> {
        assert_safe_value(&value)?;
        let segments = pointer_segments(path)?;
        if segments.is_empty() {
            return self.apply_at_root(operation, value);
        }
        self.apply_at_mut(&segments, operation, value)
    }

    fn apply_at_mut(&mut self, segments: &[String], operation: &str, value: JsonValue) -> Result<(), String> {
        // Jalur non-root: doc harus sudah ada; parent chain harus ada
        // (path dari encoder selalu menunjuk ke struktur yang sudah
        // dibuat delta sebelumnya). Leaf di-apply dengan semantik sama
        // seperti apply_at_root untuk add/replace/append/patch.
        let (leaf, parents) = segments.split_last().expect("non-empty segments");
        let Some(doc) = self.document.as_mut() else {
            return Err("ChatGPT Web delta requires an existing document".to_string());
        };
        let mut cur: &mut JsonValue = doc;
        for seg in parents {
            cur = match cur {
                JsonValue::Object(map) => map
                    .get_mut(seg)
                    .ok_or_else(|| "ChatGPT Web delta parent path does not exist".to_string())?,
                JsonValue::Array(arr) => {
                    let idx = array_index(seg, arr.len(), false)?;
                    arr.get_mut(idx)
                        .ok_or_else(|| "ChatGPT Web delta parent path does not exist".to_string())?
                }
                _ => return Err("ChatGPT Web delta parent path does not exist".to_string()),
            };
        }
        match cur {
            JsonValue::Object(map) => {
                if operation == "patch" {
                    return Err("Nested ChatGPT Web patch is unsupported".to_string());
                }
                if operation == "add" || operation == "replace" {
                    map.insert(leaf.clone(), clone_value(&value));
                    Ok(())
                } else if operation == "append" {
                    let current = map.get(leaf).cloned();
                    let merged = append_value(current.as_ref(), &value)?;
                    map.insert(leaf.clone(), merged);
                    Ok(())
                } else {
                    Err("Unsupported ChatGPT Web delta operation".to_string())
                }
            }
            JsonValue::Array(arr) => apply_to_array(arr, leaf, operation, value, ""),
            _ => Err("ChatGPT Web delta parent path does not exist".to_string()),
        }
    }

    fn apply_at_root(&mut self, operation: &str, value: JsonValue) -> Result<(), String> {
        match operation {
            "add" | "replace" => {
                self.document = Some(clone_value(&value));
                Ok(())
            }
            "append" => {
                let doc = self.document.take();
                let merged = append_value(doc.as_ref(), &value)?;
                self.document = Some(merged);
                Ok(())
            }
            "patch" => {
                let entries = match &value {
                    JsonValue::Array(items) => items.clone(),
                    _ => {
                        return Err(
                            "ChatGPT Web patch value must be an array".to_string()
                        )
                    }
                };
                for entry in &entries {
                    if !is_record(entry)
                        || !matches!(entry.get("p"), Some(JsonValue::String(_)))
                    {
                        return Err(
                            "ChatGPT Web patch entry requires an explicit path and operation"
                                .to_string(),
                        );
                    }
                    let p = entry.get("p").and_then(JsonValue::as_str).unwrap().to_string();
                    let op = require_operation(entry.get("o"))?;
                    let v = entry.get("v").cloned().unwrap_or(JsonValue::Null);
                    self.apply_at(&p, &op, v)?;
                }
                Ok(())
            }
            _ => Err("Unsupported ChatGPT Web delta operation".to_string()),
        }
    }
}

fn path_value_is_undefined(value: &JsonValue) -> bool {
    // JS `value.p === undefined`: key absen (null JSON ≠ undefined).
    !value.is_object()
        || !value.as_object().map(|m| m.contains_key("p")).unwrap_or(false)
}

fn apply_to_array(
    target: &mut Vec<JsonValue>,
    key: &str,
    operation: &str,
    value: JsonValue,
    _path: &str,
) -> Result<(), String> {
    if operation == "patch" {
        return Err("Nested ChatGPT Web patch is unsupported".to_string());
    }
    if operation == "add" {
        let idx = array_index(key, target.len(), true)?;
        target.insert(idx, clone_value(&value));
        return Ok(());
    }
    let index = array_index(key, target.len(), false)?;
    target[index] = if operation == "append" {
        let current = target[index].clone();
        append_value(Some(&current), &value)?
    } else {
        clone_value(&value)
    };
    Ok(())
}

fn apply_to_object(
    target: &mut Map<String, JsonValue>,
    key: &str,
    operation: &str,
    value: JsonValue,
) -> Result<(), String> {
    if operation == "patch" {
        return Err("Nested ChatGPT Web patch is unsupported".to_string());
    }
    if operation != "add" && !target.contains_key(key) {
        return Err(format!("ChatGPT Web delta target does not exist: {key}"));
    }
    let next = if operation == "append" {
        let current = target.get(key).cloned();
        append_value(current.as_ref(), &value)?
    } else {
        clone_value(&value)
    };
    target.insert(key.to_string(), next);
    Ok(())
}

pub fn module_name() -> &'static str {
    "open-sse/executors/chatgpt-web/deltaV1.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn delta_event(p: Option<&str>, o: Option<&str>, v: JsonValue) -> String {
        let mut payload = serde_json::Map::new();
        if let Some(p) = p {
            payload.insert("p".to_string(), json!(p));
        }
        if let Some(o) = o {
            payload.insert("o".to_string(), json!(o));
        }
        payload.insert("v".to_string(), v);
        format!("event: delta\ndata: {}\n\n", JsonValue::Object(payload))
    }

    #[test]
    fn decode_add_append_and_guard() {
        let mut dec = ChatGptWebDeltaV1Decoder::new();
        let r = dec
            .ingest(&delta_event(Some(""), Some("add"), json!({"message": {"content": {"parts": ["Hel"]}}})))
            .unwrap();
        assert!(r.changed);
        dec.ingest(&delta_event(Some("/message/content/parts/0"), Some("append"), json!("lo")))
            .unwrap();
        assert_eq!(dec.snapshot()["message"]["content"]["parts"][0], "Hello");

        let err = dec
            .ingest(&delta_event(Some("/__proto__"), Some("add"), json!(1)))
            .unwrap_err();
        assert!(err.contains("Unsafe JSON Pointer segment"), "{err}");
    }

    #[test]
    fn encoded_item_parsing() {
        let events = parse_chat_gpt_web_encoded_item(": comment\nevent: delta\ndata: {\"a\":1}\n\ndata: [DONE]\n\n");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event, "delta");
        assert_eq!(events[0].json, Some(json!({"a": 1})));
        assert!(events[1].done);
    }
}
