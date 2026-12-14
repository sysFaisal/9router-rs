//! Port dari 9router `open-sse/translator/concerns/kiroConversation.js`.
//! Mapping nama JS->Rust: `kiroEmptyUserContent` -> `kiro_empty_user_content`,
//! `normalizeKiroToolSpecs` -> `normalize_kiro_tool_specs`,
//! `validateKiroConversation` -> `validate_kiro_conversation`,
//! `canonicalizeKiroConversation` -> `canonicalize_kiro_conversation`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `nameMap` JS (`Map`) menjadi `Vec<(String, String)>` berurutan insert
//!   (lookup dengan pencarian linear — daftar tool kecil; urutan insert
//!   dipertahankan seperti `Map`).
//! - `canonicalizeKiroConversation({ history, currentMessage, modelId, toolSpecs,
//!   nameMap })` JS menjadi [`CanonicalizeParams`]; `history`/`current_message`
//!   yang absen menjadi array kosong/`Value::Null`-turn yang dibuang oleh
//!   `normalizeTurns` mengikuti guard `isUser === isAssistant` asal.
//! - `toolSpecs` JS adalah array object `Value`; nama spec dibaca dari
//!   `toolSpecification.name` persis asal.
//! - Trim JS (`String.trim()` / `text(...).trim()`) memakai trim Unicode
//!   `str::trim()` Rust — set karakter whitespace JS dan Rust nyaris sama untuk
//!   input translator nyata.
//! - `[...String(value)]` JS mengiterasi code point; di Rust `chars()` —
//!   `trim_code_points` mempertahankan semantik code-point (bukan byte).
//! - Urutan key JSON mengikuti urutan insert asal persis.

use std::collections::HashSet;

use serde_json::{json, Map, Value};

use crate::open_sse_config_kiro_constants::{
    KIRO_TOOL_DESCRIPTION_MAX_LENGTH, KIRO_TOOL_ID_MAX_LENGTH, KIRO_TOOL_NAME_MAX_LENGTH,
};

fn tool_id_pattern_ok(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// `KIRO_TOOL_RESULTS_PLACEHOLDER`.
pub const KIRO_TOOL_RESULTS_PLACEHOLDER: &str = "Tool results provided.";
/// `KIRO_EMPTY_USER_PLACEHOLDER`.
pub const KIRO_EMPTY_USER_PLACEHOLDER: &str = "continue";

/// `kiroEmptyUserContent(hasToolResults)` — Placeholder content for a user turn
/// with no text of its own.
pub fn kiro_empty_user_content(has_tool_results: bool) -> &'static str {
    if has_tool_results {
        KIRO_TOOL_RESULTS_PLACEHOLDER
    } else {
        KIRO_EMPTY_USER_PLACEHOLDER
    }
}

fn clone(value: &Value) -> Value {
    value.clone()
}

/// `text(value)` lokal asal.
fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => serde_json::to_string(other).unwrap_or_else(|_| other.to_string()),
    }
}

/// `text(undefined)` JS = `""` (value absent); pemanggil di Rust memakai
/// `text_or_empty` dengan `Option`.
fn text_of(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(v) => text(v),
    }
}

fn append_text(target: &mut Map<String, Value>, extra: &str) {
    if extra.is_empty() {
        return;
    }
    let current = target
        .get("content")
        .and_then(|c| c.as_str())
        .unwrap_or("")
        .to_string();
    let next = if !current.is_empty() {
        format!("{current}\n\n{extra}")
    } else {
        extra.to_string()
    };
    target.insert("content".to_string(), Value::String(next));
}

fn trim_code_points(value: &str, limit: usize) -> String {
    value.chars().take(limit).collect()
}

fn unique_name(raw_name: &str, index: usize, used_names: &mut HashSet<String>) -> String {
    let trimmed = raw_name.trim();
    // JS: replace(/[^a-zA-Z0-9_-]/g, "_") tanpa flag /u beroperasi per unit
    // UTF-16 (karakter astral menjadi dua "_"); ditiru per unit di sini.
    let mut cleaned = String::new();
    for unit in trimmed.encode_utf16() {
        if (unit as u8).is_ascii_alphanumeric() && unit < 128 || unit == b'_' as u16 || unit == b'-' as u16 {
            cleaned.push(char::from(unit as u8));
        } else {
            cleaned.push('_');
        }
    }
    let cleaned = cleaned.trim_matches('_').to_string();
    let fallback = format!("tool_{}", index + 1);
    let base_source = if cleaned.is_empty() { fallback.as_str() } else { cleaned.as_str() };
    let base = trim_code_points(base_source, KIRO_TOOL_NAME_MAX_LENGTH);
    let mut candidate = base.clone();
    let mut suffix = 2usize;
    while used_names.contains(&candidate) {
        let tail = format!("_{suffix}");
        suffix += 1;
        let keep = KIRO_TOOL_NAME_MAX_LENGTH.saturating_sub(tail.chars().count());
        candidate = format!("{}{tail}", trim_code_points(&base, keep));
    }
    used_names.insert(candidate.clone());
    candidate
}

fn clean_schema_value(value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(clean_schema_value).collect()),
        Value::Object(map) => {
            let mut cleaned = Map::new();
            for (key, child) in map {
                if key == "additionalProperties" {
                    continue;
                }
                if key == "required"
                    && child.as_array().is_some_and(|a| a.is_empty())
                {
                    continue;
                }
                cleaned.insert(key.clone(), clean_schema_value(child));
            }
            Value::Object(cleaned)
        }
        other => other.clone(),
    }
}

fn normalize_root_schema(schema: &Value) -> Value {
    let source = if schema.is_object() { clone(schema) } else { json!({}) };
    let Value::Object(mut cleaned) = clean_schema_value(&source) else {
        return json!({ "type": "object", "properties": {} });
    };
    cleaned.insert("type".to_string(), Value::String("object".to_string()));
    let props_ok = matches!(cleaned.get("properties"), Some(Value::Object(_)));
    if !props_ok {
        cleaned.insert("properties".to_string(), json!({}));
    }
    if let Some(Value::Array(required)) = cleaned.get("required").cloned() {
        let props = cleaned
            .get("properties")
            .and_then(|p| p.as_object())
            .cloned()
            .unwrap_or_default();
        let mut seen: Vec<String> = Vec::new();
        let mut filtered: Vec<Value> = Vec::new();
        for name in &required {
            let Some(name) = name.as_str() else { continue };
            if !props.contains_key(name) {
                continue;
            }
            if seen.iter().any(|s| s == name) {
                continue;
            }
            seen.push(name.to_string());
            filtered.push(Value::String(name.to_string()));
        }
        if filtered.is_empty() {
            cleaned.remove("required");
        } else {
            cleaned.insert("required".to_string(), Value::Array(filtered));
        }
    }
    Value::Object(cleaned)
}

/// Hasil `normalizeKiroToolSpecs(tools)` asal: `{ specs, nameMap }`.
/// `name_map` adalah daftar berurutan `(rawName, cleanedName)`.
#[derive(Debug, Clone)]
pub struct NormalizeToolSpecsResult {
    pub specs: Vec<Value>,
    pub name_map: Vec<(String, String)>,
}

/// `normalizeKiroToolSpecs(tools)` — Normalize OpenAI- or Claude-shaped tool
/// definitions into Kiro tool specs.
pub fn normalize_kiro_tool_specs(tools: Option<&Value>) -> NormalizeToolSpecsResult {
    let mut specs: Vec<Value> = Vec::new();
    let mut name_map: Vec<(String, String)> = Vec::new();
    let mut used_names: HashSet<String> = HashSet::new();

    let Some(Value::Array(items)) = tools else {
        return NormalizeToolSpecsResult { specs, name_map };
    };
    for (index, tool) in items.iter().enumerate() {
        if !tool.is_object() {
            continue;
        }
        let raw_name_value = tool
            .get("function")
            .and_then(|f| f.get("name"))
            .cloned()
            .or_else(|| tool.get("name").cloned());
        let Some(raw_name) = raw_name_value.and_then(|v| v.as_str().map(|s| s.to_string())) else {
            continue;
        };
        if raw_name.trim().is_empty() {
            continue;
        }
        // A repeated definition with the same source name describes the same tool.
        if name_map.iter().any(|(k, _)| *k == raw_name) {
            continue;
        }
        let name = unique_name(&raw_name, index, &mut used_names);
        name_map.push((raw_name.clone(), name.clone()));

        let raw_description = tool
            .get("function")
            .and_then(|f| f.get("description"))
            .cloned()
            .or_else(|| tool.get("description").cloned())
            .and_then(|v| v.as_str().map(|s| s.to_string()))
            .unwrap_or_else(|| format!("Tool: {raw_name}"));
        let description = trim_code_points(
            &raw_description,
            KIRO_TOOL_DESCRIPTION_MAX_LENGTH,
        );
        let schema = tool
            .get("function")
            .and_then(|f| f.get("parameters"))
            .cloned()
            .or_else(|| tool.get("parameters").cloned())
            .or_else(|| tool.get("input_schema").cloned())
            .unwrap_or_else(|| json!({}));
        specs.push(json!({
            "toolSpecification": {
                "name": name,
                "description": description,
                "inputSchema": { "json": normalize_root_schema(&schema) },
            }
        }));
    }
    NormalizeToolSpecsResult { specs, name_map }
}

fn tool_call_text(name: Option<&str>, input: Option<&Value>) -> String {
    // JS: `text(toolUse?.input || {})` — input falsy menjadi {}.
    let input_text = match input {
        Some(v) if js_truthy(v) => text(v),
        _ => "{}".to_string(),
    };
    format!("[Tool call: {}({})]", name.unwrap_or("unknown"), input_text)
}

fn tool_result_text(tool_result: &Value) -> String {
    let content = match tool_result.get("content") {
        Some(Value::Array(parts)) => parts
            .iter()
            .map(|part| {
                match part.get("text") {
                    Some(text_value) if !text_value.is_null() => text(text_value),
                    _ => text(part),
                }
            })
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        other => text_of(other),
    };
    let error_suffix = if tool_result.get("status").and_then(|s| s.as_str()) == Some("error") {
        " (error)"
    } else {
        ""
    };
    format!("[Tool result{error_suffix}: {content}]")
}

fn merge_user(target: &mut Map<String, Value>, source: &Map<String, Value>) {
    let extra = source.get("content").map(|c| text(c)).unwrap_or_default();
    append_text(target, &extra);
    if let Some(Value::Array(images)) = source.get("images").cloned() {
        if !images.is_empty() {
            let mut merged = target
                .get("images")
                .and_then(|i| i.as_array())
                .cloned()
                .unwrap_or_default();
            merged.extend(images);
            target.insert("images".to_string(), Value::Array(merged));
        }
    }
    let results = source
        .get("userInputMessageContext")
        .and_then(|c| c.get("toolResults"))
        .and_then(|r| r.as_array())
        .cloned();
    if let Some(results) = results.filter(|r| !r.is_empty()) {
        let mut context = target
            .get("userInputMessageContext")
            .and_then(|c| c.as_object())
            .cloned()
            .unwrap_or_default();
        let mut merged = context
            .get("toolResults")
            .and_then(|r| r.as_array())
            .cloned()
            .unwrap_or_default();
        merged.extend(results);
        context.insert("toolResults".to_string(), Value::Array(merged));
        target.insert("userInputMessageContext".to_string(), Value::Object(context));
    }
}

fn merge_assistant(target: &mut Map<String, Value>, source: &Map<String, Value>) {
    let extra = source.get("content").map(|c| text(c)).unwrap_or_default();
    append_text(target, &extra);
    if let Some(Value::Array(uses)) = source.get("toolUses").cloned() {
        if !uses.is_empty() {
            let mut merged = target
                .get("toolUses")
                .and_then(|t| t.as_array())
                .cloned()
                .unwrap_or_default();
            merged.extend(uses);
            target.insert("toolUses".to_string(), Value::Array(merged));
        }
    }
}

/// Satu turn ternormalisasi: `(kind, messageObject)`.
#[derive(Debug, Clone, PartialEq)]
enum TurnKind {
    User,
    Assistant,
}

#[derive(Debug, Clone)]
struct Turn {
    kind: TurnKind,
    message: Map<String, Value>,
}

fn normalize_turns(history: Option<&Value>, current_message: Option<&Value>, model_id: Option<&str>) -> Vec<Turn> {
    let mut raw_turns: Vec<Value> = history
        .and_then(|h| h.as_array())
        .cloned()
        .unwrap_or_default();
    if let Some(current) = current_message {
        if !current.is_null() {
            raw_turns.push(current.clone());
        }
    }
    let mut turns: Vec<Turn> = Vec::new();
    for raw in &raw_turns {
        let is_user = raw.get("userInputMessage").is_some_and(js_truthy);
        let is_assistant = raw.get("assistantResponseMessage").is_some_and(js_truthy);
        if is_user == is_assistant {
            continue;
        }
        let (kind, source_map) = if is_user {
            (
                TurnKind::User,
                raw.get("userInputMessage").and_then(|v| v.as_object()).cloned().unwrap_or_default(),
            )
        } else {
            (
                TurnKind::Assistant,
                raw.get("assistantResponseMessage").and_then(|v| v.as_object()).cloned().unwrap_or_default(),
            )
        };
        let previous_kind = turns.last().map(|t| &t.kind);
        match (&kind, previous_kind) {
            (TurnKind::User, Some(TurnKind::User)) => {
                let prev = turns.last_mut().expect("checked");
                merge_user(&mut prev.message, &source_map);
            }
            (TurnKind::Assistant, Some(TurnKind::Assistant)) => {
                let prev = turns.last_mut().expect("checked");
                merge_assistant(&mut prev.message, &source_map);
            }
            _ => turns.push(Turn { kind, message: source_map }),
        }
    }

    if matches!(turns.first(), Some(Turn { kind: TurnKind::Assistant, .. })) {
        let mut msg = Map::new();
        msg.insert("content".to_string(), Value::String("continue".to_string()));
        // JS: `modelId: undefined` hilang saat JSON.stringify — di Rust key
        // hanya ditulis bila modelId ada.
        if let Some(model_id) = model_id {
            msg.insert("modelId".to_string(), Value::String(model_id.to_string()));
        }
        turns.insert(0, Turn { kind: TurnKind::User, message: msg });
    }
    if turns.is_empty()
        || matches!(turns.last(), Some(Turn { kind: TurnKind::Assistant, .. }))
    {
        let mut msg = Map::new();
        msg.insert("content".to_string(), Value::String("continue".to_string()));
        // JS: `modelId: undefined` hilang saat JSON.stringify — di Rust key
        // hanya ditulis bila modelId ada.
        if let Some(model_id) = model_id {
            msg.insert("modelId".to_string(), Value::String(model_id.to_string()));
        }
        turns.push(Turn { kind: TurnKind::User, message: msg });
    }

    for turn in &mut turns {
        match turn.kind {
            TurnKind::User => {
                let trimmed = turn
                    .message
                    .get("content")
                    .map(|c| text(c))
                    .unwrap_or_default();
                let trimmed = trimmed.trim().to_string();
                let content = if trimmed.is_empty() {
                    // hasToolResults JS: toolResults?.length > 0 (truthiness panjang).
                    let has = turn
                        .message
                        .get("userInputMessageContext")
                        .and_then(|c| c.get("toolResults"))
                        .and_then(|r| r.as_array())
                        .is_some_and(|r| r.len() > 0);
                    kiro_empty_user_content(has).to_string()
                } else {
                    trimmed
                };
                turn.message.insert("content".to_string(), Value::String(content));
                let has_model = turn.message.get("modelId").is_some_and(js_truthy);
                if !has_model {
                    if let Some(model_id) = model_id {
                        turn.message
                            .insert("modelId".to_string(), Value::String(model_id.to_string()));
                    }
                }
                if turn
                    .message
                    .get("userInputMessageContext")
                    .and_then(|c| c.as_object())
                    .is_some_and(|c| c.contains_key("tools"))
                {
                    let mut context = turn
                        .message
                        .get("userInputMessageContext")
                        .and_then(|c| c.as_object())
                        .cloned()
                        .unwrap_or_default();
                    context.remove("tools");
                    turn.message.insert("userInputMessageContext".to_string(), Value::Object(context));
                }
            }
            TurnKind::Assistant => {
                let trimmed = turn
                    .message
                    .get("content")
                    .map(|c| text(c))
                    .unwrap_or_default();
                let trimmed = trimmed.trim().to_string();
                let content = if trimmed.is_empty() { "...".to_string() } else { trimmed };
                turn.message.insert("content".to_string(), Value::String(content));
            }
        }
    }
    turns
}

fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn raw_id(value: Option<&Value>) -> String {
    value.and_then(|v| v.as_str()).unwrap_or("").to_string()
}

fn reserve_tool_id(
    value: &str,
    turn_index: usize,
    call_index: usize,
    name: &str,
    used_ids: &mut HashSet<String>,
) -> String {
    let sanitized: String = value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let generated = format!(
        "call_msg{turn_index}_tc{call_index}_{}",
        if name.is_empty() { "tool" } else { name }
    );
    let base_source = if tool_id_pattern_ok(&sanitized) && !sanitized.is_empty() {
        sanitized.as_str()
    } else {
        generated.as_str()
    };
    let base = trim_code_points(base_source, KIRO_TOOL_ID_MAX_LENGTH);
    let mut candidate = base.clone();
    let mut suffix = 2usize;
    while used_ids.contains(&candidate) {
        let tail = format!("_{suffix}");
        suffix += 1;
        let keep = KIRO_TOOL_ID_MAX_LENGTH.saturating_sub(tail.chars().count());
        candidate = format!("{}{tail}", trim_code_points(&base, keep));
    }
    used_ids.insert(candidate.clone());
    candidate
}

fn normalize_tool_input(input: Option<&Value>) -> Option<Value> {
    match input {
        Some(Value::Object(map)) => Some(Value::Object(map.clone())),
        Some(Value::String(s)) => {
            match serde_json::from_str::<Value>(s) {
                Ok(Value::Object(map)) => Some(Value::Object(map)),
                Ok(_) => None,
                Err(_) => None,
            }
        }
        None | Some(Value::Null) => Some(json!({})),
        Some(_) => None,
    }
}

fn normalize_tool_result(result: &Value) -> Value {
    let content: Vec<Value> = match result.get("content") {
        Some(Value::Array(parts)) => parts
            .iter()
            .map(|part| {
                let text_value = match part.get("text") {
                    Some(text_value) if !text_value.is_null() => text(text_value),
                    _ => text(part),
                };
                json!({ "text": text_value })
            })
            .collect(),
        other => vec![json!({ "text": text_of(other) })],
    };
    let status = if result.get("status").and_then(|s| s.as_str()) == Some("error") {
        "error"
    } else {
        "success"
    };
    json!({
        "toolUseId": raw_id(result.get("toolUseId")),
        "status": status,
        "content": if content.is_empty() {
            vec![json!({ "text": "" })]
        } else {
            content
        },
    })
}

fn flatten_results(user_message: &mut Map<String, Value>, results: &[Value]) {
    for result in results {
        let rendered = tool_result_text(result);
        append_text(user_message, &rendered);
    }
}

fn clean_user_context(user_message: &mut Map<String, Value>) {
    let Some(context) = user_message
        .get("userInputMessageContext")
        .and_then(|c| c.as_object())
        .cloned()
    else {
        return;
    };
    let mut context = context;
    let tool_results_empty = context
        .get("toolResults")
        .and_then(|r| r.as_array())
        .is_none_or(|r| r.is_empty());
    if tool_results_empty {
        // JS: `if (!context.toolResults?.length) delete context.toolResults;`
        // — termasuk bila toolResults bukan array (length undefined -> hapus).
        context.remove("toolResults");
    }
    let tools_empty = context
        .get("tools")
        .and_then(|r| r.as_array())
        .is_none_or(|r| r.is_empty());
    if tools_empty {
        context.remove("tools");
    }
    if context.is_empty() {
        user_message.remove("userInputMessageContext");
    } else {
        user_message.insert("userInputMessageContext".to_string(), Value::Object(context));
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Repairs {
    pub missing_results: i64,
    pub orphan_results: i64,
    pub invalid_tool_uses: i64,
}

fn reconcile_tool_pair(
    assistant: &mut Map<String, Value>,
    user: &mut Map<String, Value>,
    turn_index: usize,
    name_map: &[(String, String)],
    spec_names: &HashSet<String>,
    used_ids: &mut HashSet<String>,
    repairs: &mut Repairs,
) {
    let calls: Vec<Value> = assistant
        .get("toolUses")
        .and_then(|t| t.as_array())
        .cloned()
        .unwrap_or_default();
    let results: Vec<Value> = user
        .get("userInputMessageContext")
        .and_then(|c| c.get("toolResults"))
        .and_then(|r| r.as_array())
        .map(|arr| arr.iter().map(normalize_tool_result).collect())
        .unwrap_or_default();
    if calls.is_empty() {
        if !results.is_empty() {
            flatten_results(user, &results);
            repairs.orphan_results += results.len() as i64;
        }
        if user.contains_key("userInputMessageContext") {
            if let Some(context) = user
                .get_mut("userInputMessageContext")
                .and_then(|c| c.as_object_mut())
            {
                context.remove("toolResults");
            }
        }
        clean_user_context(user);
        return;
    }

    struct CallRecord {
        call: Value,
        call_index: usize,
        key: String,
        mapped_name: Option<String>,
        input: Option<Value>,
        result: Option<Value>,
    }

    let mut call_records: Vec<CallRecord> = Vec::new();
    for (call_index, call) in calls.iter().enumerate() {
        let key = raw_id(call.get("toolUseId"));
        let raw_name = call.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
        let mapped_name: Option<String> = name_map
            .iter()
            .find(|(k, _)| *k == raw_name)
            .map(|(_, v)| v.clone())
            .or_else(|| call.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()));
        let input = normalize_tool_input(call.get("input"));
        call_records.push(CallRecord {
            call: call.clone(),
            call_index,
            key,
            mapped_name,
            input,
            result: None,
        });
    }

    let mut orphan_results: Vec<Value> = Vec::new();
    for result in &results {
        let result_id = raw_id(result.get("toolUseId"));
        match call_records
            .iter_mut()
            .find(|record| record.key == result_id && record.result.is_none())
        {
            Some(record) => record.result = Some(result.clone()),
            None => orphan_results.push(result.clone()),
        }
    }

    let mut kept_calls: Vec<Value> = Vec::new();
    let mut kept_results: Vec<Value> = Vec::new();
    for record in &call_records {
        let mapped_name = record.mapped_name.clone().unwrap_or_default();
        let has_spec = record
            .mapped_name
            .as_ref()
            .is_some_and(|n| spec_names.contains(n));
        let valid = record.result.is_some() && has_spec && record.input.is_some();
        if !valid {
            let rendered = tool_call_text(record.mapped_name.as_deref(), record.call.get("input"));
            append_text(assistant, &rendered);
            if record.result.is_none() {
                repairs.missing_results += 1;
            }
            if !(has_spec && record.input.is_some()) {
                repairs.invalid_tool_uses += 1;
            }
            if let Some(result) = &record.result {
                flatten_results(user, std::slice::from_ref(result));
                repairs.orphan_results += 1;
            }
            continue;
        }
        let tool_use_id = reserve_tool_id(
            &record.key,
            turn_index,
            record.call_index,
            &mapped_name,
            used_ids,
        );
        kept_calls.push(json!({
            "toolUseId": tool_use_id,
            "name": record.mapped_name.clone().unwrap_or_default(),
            "input": record.input.clone().unwrap_or(Value::Null),
        }));
        let mut kept_result = record.result.clone().unwrap_or(Value::Null);
        if let Value::Object(map) = &mut kept_result {
            map.insert("toolUseId".to_string(), Value::String(tool_use_id));
        }
        kept_results.push(kept_result);
    }

    if !orphan_results.is_empty() {
        flatten_results(user, &orphan_results);
        repairs.orphan_results += orphan_results.len() as i64;
    }

    if !kept_calls.is_empty() {
        assistant.insert("toolUses".to_string(), Value::Array(kept_calls));
    } else {
        assistant.remove("toolUses");
    }
    let mut context = user
        .get("userInputMessageContext")
        .and_then(|c| c.as_object())
        .cloned()
        .unwrap_or_default();
    if !kept_results.is_empty() {
        context.insert("toolResults".to_string(), Value::Array(kept_results));
    } else {
        context.remove("toolResults");
    }
    if context.is_empty() {
        user.remove("userInputMessageContext");
    } else {
        user.insert("userInputMessageContext".to_string(), Value::Object(context));
    }
    clean_user_context(user);
}

fn spec_names_of(tool_specs: &[Value]) -> HashSet<String> {
    let mut names = HashSet::new();
    for spec in tool_specs {
        if let Some(name) = spec
            .get("toolSpecification")
            .and_then(|s| s.get("name"))
            .and_then(|n| n.as_str())
            .filter(|n| !n.is_empty())
        {
            names.insert(name.to_string());
        }
    }
    names
}

/// `validateKiroConversation(history, currentMessage, toolSpecs = [])` — Validate
/// the final Kiro wire conversation without mutating it.
pub fn validate_kiro_conversation(
    history: &[Value],
    current_message: &Value,
    tool_specs: &[Value],
) -> (bool, Vec<String>) {
    let mut errors: Vec<String> = Vec::new();
    // JS: `[...(history || []), currentMessage].filter(Boolean)`.
    let mut turns: Vec<Value> = history.iter().filter(|t| js_truthy(t)).cloned().collect();
    if js_truthy(current_message) {
        turns.push(current_message.clone());
    }
    let spec_names = spec_names_of(tool_specs);
    let mut used_ids: HashSet<String> = HashSet::new();

    for index in 0..turns.len() {
        let expected_user = index % 2 == 0;
        let is_user = turns[index].get("userInputMessage").is_some_and(js_truthy);
        if is_user != expected_user {
            errors.push(format!("role:{index}"));
        }
        if !is_user {
            let calls: Vec<Value> = turns[index]
                .get("assistantResponseMessage")
                .and_then(|a| a.get("toolUses"))
                .and_then(|t| t.as_array())
                .cloned()
                .unwrap_or_default();
            let results: Vec<Value> = turns
                .get(index + 1)
                .and_then(|t| t.get("userInputMessage"))
                .and_then(|u| u.get("userInputMessageContext"))
                .and_then(|c| c.get("toolResults"))
                .and_then(|r| r.as_array())
                .cloned()
                .unwrap_or_default();
            let call_ids: Vec<Option<String>> = calls
                .iter()
                .map(|c| c.get("toolUseId").and_then(|v| v.as_str()).map(|s| s.to_string()))
                .collect();
            let result_ids: Vec<Option<String>> = results
                .iter()
                .map(|r| r.get("toolUseId").and_then(|v| v.as_str()).map(|s| s.to_string()))
                .collect();
            let pair_ok = calls.len() == results.len()
                && call_ids
                    .iter()
                    .all(|id| result_ids.iter().any(|r| r == id));
            if !pair_ok {
                errors.push(format!("pair:{index}"));
            }
            for call in &calls {
                let id = call.get("toolUseId").and_then(|v| v.as_str());
                if id.is_none_or(|s| s.is_empty()) || id.is_some_and(|s| used_ids.contains(s)) {
                    errors.push(format!("id:{index}"));
                }
                if let Some(id) = id {
                    used_ids.insert(id.to_string());
                }
                let name = call.get("name").and_then(|n| n.as_str());
                if !name.is_some_and(|n| spec_names.contains(n)) {
                    errors.push(format!("spec:{index}"));
                }
            }
        } else if index == 0 {
            let results = turns[index]
                .get("userInputMessage")
                .and_then(|u| u.get("userInputMessageContext"))
                .and_then(|c| c.get("toolResults"))
                .and_then(|r| r.as_array());
            if results.is_some_and(|r| !r.is_empty()) {
                errors.push("orphan:0".to_string());
            }
        }
    }
    let current_content = current_message
        .get("userInputMessage")
        .and_then(|u| u.get("content"));
    if !current_content.is_some_and(js_truthy) {
        errors.push("current".to_string());
    }
    let valid = errors.is_empty();
    (valid, errors)
}

fn flatten_all_structured_tools(turns: &mut [Turn], repairs: &mut Repairs) {
    for turn in turns.iter_mut() {
        if turn.kind == TurnKind::Assistant {
            let calls: Vec<Value> = turn
                .message
                .get("toolUses")
                .and_then(|t| t.as_array())
                .cloned()
                .unwrap_or_default();
            if !calls.is_empty() {
                for call in &calls {
                    let rendered = tool_call_text(
                        call.get("name").and_then(|n| n.as_str()),
                        call.get("input"),
                    );
                    append_text(&mut turn.message, &rendered);
                }
                repairs.invalid_tool_uses += calls.len() as i64;
                turn.message.remove("toolUses");
            }
        }
        if turn.kind == TurnKind::User {
            let results: Vec<Value> = turn
                .message
                .get("userInputMessageContext")
                .and_then(|c| c.get("toolResults"))
                .and_then(|r| r.as_array())
                .cloned()
                .unwrap_or_default();
            if !results.is_empty() {
                flatten_results(&mut turn.message, &results);
                repairs.orphan_results += results.len() as i64;
                if let Some(context) = turn
                    .message
                    .get_mut("userInputMessageContext")
                    .and_then(|c| c.as_object_mut())
                {
                    context.remove("toolResults");
                }
                clean_user_context(&mut turn.message);
            }
        }
    }
}

/// Parameter `canonicalizeKiroConversation({...})` asal.
#[derive(Debug, Clone, Default)]
pub struct CanonicalizeParams {
    pub history: Option<Value>,
    pub current_message: Option<Value>,
    pub model_id: Option<String>,
    pub tool_specs: Vec<Value>,
    pub name_map: Vec<(String, String)>,
}

/// Hasil `canonicalizeKiroConversation` asal.
#[derive(Debug, Clone)]
pub struct CanonicalizeResult {
    pub history: Vec<Value>,
    pub current_message: Value,
    pub repairs: Repairs,
    pub valid: bool,
    pub errors: Vec<String>,
}

fn turn_to_value(turn: &Turn) -> Value {
    match turn.kind {
        TurnKind::User => json!({ "userInputMessage": Value::Object(turn.message.clone()) }),
        TurnKind::Assistant => {
            json!({ "assistantResponseMessage": Value::Object(turn.message.clone()) })
        }
    }
}

/// `canonicalizeKiroConversation({...})` — Produce a strict Kiro conversation:
/// alternating turns, current user message, adjacent one-to-one tool
/// use/result pairs, and tool specs only on currentMessage.
pub fn canonicalize_kiro_conversation(params: &CanonicalizeParams) -> CanonicalizeResult {
    let mut turns = normalize_turns(
        params.history.as_ref(),
        params.current_message.as_ref(),
        params.model_id.as_deref(),
    );
    let mut repairs = Repairs::default();
    let spec_names = spec_names_of(&params.tool_specs);
    let mut used_ids: HashSet<String> = HashSet::new();

    let mut index = 0usize;
    while index < turns.len() {
        // JS: `const user = turns[index].userInputMessage;` — turn pada index
        // genap selalu user sesudah normalizeTurns (alternasi dimulai user).
        if turns[index].kind == TurnKind::User {
            if index == 0 {
                let leading_results: Vec<Value> = turns[index]
                    .message
                    .get("userInputMessageContext")
                    .and_then(|c| c.get("toolResults"))
                    .and_then(|r| r.as_array())
                    .cloned()
                    .unwrap_or_default();
                if !leading_results.is_empty() {
                    let count = leading_results.len() as i64;
                    flatten_results(&mut turns[index].message, &leading_results);
                    repairs.orphan_results += count;
                    if let Some(context) = turns[index]
                        .message
                        .get_mut("userInputMessageContext")
                        .and_then(|c| c.as_object_mut())
                    {
                        context.remove("toolResults");
                    }
                    clean_user_context(&mut turns[index].message);
                }
            }
            let has_assistant_next = index + 1 < turns.len()
                && turns[index + 1].kind == TurnKind::Assistant;
            let has_user_after = index + 2 < turns.len()
                && turns[index + 2].kind == TurnKind::User;
            if has_assistant_next && has_user_after {
                // Pecah borrow: assistant = index+1, user = index+2.
                let mut assistant_msg = turns[index + 1].message.clone();
                let mut user_msg = turns[index + 2].message.clone();
                reconcile_tool_pair(
                    &mut assistant_msg,
                    &mut user_msg,
                    index + 1,
                    &params.name_map,
                    &spec_names,
                    &mut used_ids,
                    &mut repairs,
                );
                turns[index + 1].message = assistant_msg;
                turns[index + 2].message = user_msg;
            }
        }
        index += 2;
    }

    // finalCurrent.userInputMessage.userInputMessageContext ||= {};
    let last_index = turns.len() - 1;
    {
        let has_context = turns[last_index]
            .message
            .get("userInputMessageContext")
            .is_some_and(js_truthy);
        if !has_context {
            turns[last_index]
                .message
                .insert("userInputMessageContext".to_string(), json!({}));
        }
    }
    if !params.tool_specs.is_empty() {
        let tools = Value::Array(params.tool_specs.clone());
        if let Some(context) = turns[last_index]
            .message
            .get_mut("userInputMessageContext")
            .and_then(|c| c.as_object_mut())
        {
            context.insert("tools".to_string(), tools);
        }
    }
    clean_user_context(&mut turns[last_index].message);

    let mut final_history: Vec<Value> = turns[..turns.len() - 1].iter().map(turn_to_value).collect();
    let final_current = turn_to_value(&turns[last_index]);
    let (mut valid, mut errors) =
        validate_kiro_conversation(&final_history, &final_current, &params.tool_specs);
    if !valid {
        flatten_all_structured_tools(&mut turns, &mut repairs);
        final_history = turns[..turns.len() - 1].iter().map(turn_to_value).collect();
        let final_current = turn_to_value(&turns[last_index]);
        let (v, e) = validate_kiro_conversation(&final_history, &final_current, &params.tool_specs);
        valid = v;
        errors = e;
    }

    CanonicalizeResult {
        history: final_history,
        current_message: turn_to_value(&turns[turns.len() - 1]),
        repairs,
        valid,
        errors,
    }
}
