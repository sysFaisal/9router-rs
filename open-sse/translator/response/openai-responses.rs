//! Port dari 9router `open-sse/translator/response/openai-responses.js`.
//! Translator: OpenAI Chat Completions <-> OpenAI Responses API (response).
//! Mapping nama JS->Rust: `openaiToOpenAIResponsesResponse` ->
//! `open_ai_to_open_ai_responses_response`,
//! `openaiResponsesToOpenAIResponse` -> `open_ai_responses_to_open_ai_response`,
//! helper lokal `startReasoning`/`closeReasoning`/`emitReasoningDelta`/
//! `emitTextContent`/`closeMessage`/`emitToolCall`/`closeToolCall`/
//! `recordCompletedOutputItem`/`collectCompletedOutputItems`/`sendCompleted`/
//! `flushEvents`/`computeFinishReason`/`toResponsesUsage`/`isCustomTool`/
//! `extractCustomToolInput` -> snake_case yang sama.
//!
//! State: field khusus responses (`seq`, `responseId`, `created`, `started`,
//! `msgTextBuf` dst.) memakai field dedicated [`TranslatorState`] yang sudah
//! disiapkan `init_state` untuk source `openai-responses`; field JS lain
//! yang belum punya field dedicated (`targetFormat`, `completedOutputItems`,
//! `chatId`, `toolCallIndex`, `currentToolCallId`, `respToolChatIndex`,
//! `respToolArgsEmitted`, `finishReason`, `error`) disimpan di `extra`
//! dengan nama JS apa adanya (keputusan koordinator; lihat
//! `extra_get`/`extra_set`). Map JS berkunci numerik-accessed sebagai
//! `HashMap<String, Value>` dengan key `idx.to_string()`; iterasi
//! `for...in` asal diurutkan numerik naik (urutan integer-key JS).
//! `completedOutputItems` (Map JS) disimpan sebagai object JSON di `extra`
//! berkunci string(output_index) dan dikoleksi terurut numerik.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use crate::open_sse_translator::concerns_chunk::build_chunk;
use crate::open_sse_translator::concerns_reasoning::{extract_reasoning_text, reasoning_delta};
use crate::open_sse_translator::concerns_tool_call::fallback_tool_call_id;
use crate::open_sse_translator::concerns_usage::{build_usage, BuildUsageParams};
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{MODEL_FALLBACK, OPENAI_BLOCK, OPENAI_FINISH, RESPONSES_ITEM, ROLE};
use crate::open_sse_translator::TranslatorState;

fn now_unix_s() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn now_unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// Truthiness JS atas `Value` (`null`/false/0/"" falsy; sisanya truthy).
fn is_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// Interpolasi template JS `${v}` untuk skalar.
fn js_interp(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

/// Key object/Map JS dari skalar (`String(v)`); null/undefined -> None.
fn js_key_string(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Number(_) | Value::Bool(_) => Some(js_interp(v)),
        _ => None,
    }
}

/// `parseInt(s)` (tanpa radix): whitespace awal + tanda + digit awal.
fn parse_int(s: &str) -> Option<i64> {
    let t = s.trim_start();
    let (sign, rest) = if let Some(r) = t.strip_prefix('-') {
        (-1i64, r)
    } else if let Some(r) = t.strip_prefix('+') {
        (1i64, r)
    } else {
        (1i64, t)
    };
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<i64>().ok().map(|n| sign * n)
}

/// Index JS -> i64 (`Number` apa adanya; string lewat parseInt; lain -> 0).
fn index_to_i64(v: &Value) -> i64 {
    match v {
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(0),
        Value::String(s) => parse_int(s).unwrap_or(0),
        _ => 0,
    }
}

/// `typeof v === "number" ? v : 0`.
fn token_num(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(0),
        _ => 0,
    }
}

/// `Number.isInteger(v)` pertama dari daftar kandidat (undefined dilewati).
fn find_integer(candidates: &[Option<&Value>]) -> Option<i64> {
    for cand in candidates {
        if let Some(Value::Number(n)) = cand {
            let int = n
                .as_i64()
                .or_else(|| n.as_u64().and_then(|u| i64::try_from(u).ok()))
                .or_else(|| {
                    let f = n.as_f64()?;
                    if f.is_finite() && f.fract() == 0.0 {
                        Some(f as i64)
                    } else {
                        None
                    }
                });
            if let Some(i) = int {
                return Some(i);
            }
        }
    }
    None
}

/// `prev || fallback || 0` berantai atas truthiness JS (`value1 || value2 || 0`).
fn js_token_chain(candidates: &[Option<&Value>]) -> i64 {
    for cand in candidates {
        if let Some(v) = cand.filter(|x| is_truthy(x)) {
            return token_num(Some(v));
        }
    }
    0
}

// ---------------------------------------------------------------------------
// Helpers state responses
// ---------------------------------------------------------------------------

/// Lazily create dedicated responses fields (asal: `initState("openai-responses")`;
/// komentar `recordCompletedOutputItem` asal menyebut stream layer dapat
/// menyerahkan state bangunannya sendiri — map object JS lahir malas di situ).
fn ensure_responses_state(state: &mut TranslatorState) {
    if state.seq.is_none() {
        state.seq = Some(0);
    }
    if state.response_id.is_none() {
        state.response_id = Some(format!("resp_{}", now_unix_ms()));
    }
    if state.created.is_none() {
        state.created = Some(now_unix_s());
    }
    if state.started.is_none() {
        state.started = Some(false);
    }
    if state.msg_text_buf.is_none() {
        state.msg_text_buf = Some(HashMap::new());
    }
    if state.msg_item_added.is_none() {
        state.msg_item_added = Some(HashMap::new());
    }
    if state.msg_content_added.is_none() {
        state.msg_content_added = Some(HashMap::new());
    }
    if state.msg_item_done.is_none() {
        state.msg_item_done = Some(HashMap::new());
    }
    if state.reasoning_id.is_none() {
        state.reasoning_id = Some(String::new());
    }
    if state.reasoning_index.is_none() {
        state.reasoning_index = Some(-1);
    }
    if state.reasoning_buf.is_none() {
        state.reasoning_buf = Some(String::new());
    }
    if state.reasoning_part_added.is_none() {
        state.reasoning_part_added = Some(false);
    }
    if state.reasoning_done.is_none() {
        state.reasoning_done = Some(false);
    }
    if state.in_thinking.is_none() {
        state.in_thinking = Some(false);
    }
    if state.func_args_buf.is_none() {
        state.func_args_buf = Some(HashMap::new());
    }
    if state.func_names.is_none() {
        state.func_names = Some(HashMap::new());
    }
    if state.func_call_ids.is_none() {
        state.func_call_ids = Some(HashMap::new());
    }
    if state.func_item_added.is_none() {
        state.func_item_added = Some(HashMap::new());
    }
    if state.func_args_done.is_none() {
        state.func_args_done = Some(HashMap::new());
    }
    if state.func_item_done.is_none() {
        state.func_item_done = Some(HashMap::new());
    }
    if state.custom_tool_names.is_none() {
        state.custom_tool_names = Some(Vec::new());
    }
    if state.completion_pending.is_none() {
        state.completion_pending = Some(false);
    }
    if state.completed_sent.is_none() {
        state.completed_sent = Some(false);
    }
}

fn response_id_string(state: &TranslatorState) -> String {
    state
        .response_id
        .clone()
        .unwrap_or_else(|| "undefined".to_string())
}

fn created_value(state: &TranslatorState) -> Value {
    state.created.map(Value::from).unwrap_or(Value::Null)
}

fn map_get<'a>(map: &'a Option<HashMap<String, Value>>, key: &str) -> Option<&'a Value> {
    map.as_ref().and_then(|m| m.get(key))
}

fn map_set(map: &mut Option<HashMap<String, Value>>, key: &str, value: Value) {
    map.get_or_insert_with(HashMap::new)
        .insert(key.to_string(), value);
}

fn map_truthy(map: &Option<HashMap<String, Value>>, key: &str) -> bool {
    map_get(map, key).is_some_and(is_truthy)
}

/// Snapshot key map object JS terurut seperti `for...in`: integer-key numerik
/// naik lalu key string lain (urutan insert tidak tersedia di HashMap Rust).
fn sorted_map_keys(map: &Option<HashMap<String, Value>>) -> Vec<String> {
    let Some(map) = map else { return Vec::new() };
    let mut keys: Vec<String> = map.keys().cloned().collect();
    keys.sort_by(|a, b| {
        let rank = |k: &str| match parse_int(k) {
            Some(n) if k.trim().trim_start_matches(['+', '-']).bytes().all(|c| c.is_ascii_digit()) && !k.trim().is_empty() => (0, n),
            _ => (1, 0),
        };
        rank(a).cmp(&rank(b)).then_with(|| a.cmp(b))
    });
    keys
}

/// `emit(eventType, data)` lokal asal: `data.sequence_number = ++state.seq`,
/// lalu push `{event, data}`. Urutan key persis asal (sequence_number terakhir).
fn emit(events: &mut Vec<Value>, state: &mut TranslatorState, event_type: &str, data: Value) {
    let seq = state.seq.unwrap_or(0) + 1;
    state.seq = Some(seq);
    let mut data = data;
    if let Value::Object(obj) = &mut data {
        obj.insert("sequence_number".to_string(), Value::from(seq));
    }
    events.push(json!({"event": event_type, "data": data}));
}

/// `state.completedOutputItems` (Map nomor -> item) di `extra`; lazily created.
fn record_completed_output_item(state: &mut TranslatorState, output_index: i64, item: Value) {
    let mut map = match state.extra_get("completedOutputItems").cloned() {
        Some(Value::Object(o)) => o,
        _ => Map::new(),
    };
    map.insert(output_index.to_string(), item);
    state.extra_set("completedOutputItems", Value::Object(map));
}

fn collect_completed_output_items(state: &TranslatorState) -> Vec<Value> {
    let Some(Value::Object(map)) = state.extra_get("completedOutputItems") else {
        return Vec::new();
    };
    if map.is_empty() {
        return Vec::new();
    }
    let mut entries: Vec<(i64, Value)> = map
        .iter()
        .map(|(k, v)| (parse_int(k).unwrap_or(0), v.clone()))
        .collect();
    entries.sort_by_key(|(idx, _)| *idx);
    entries.into_iter().map(|(_, item)| item).collect()
}

fn is_custom_tool(state: &TranslatorState, name: Option<&str>) -> bool {
    let Some(name) = name.filter(|n| !n.is_empty()) else {
        return false;
    };
    // Dedicated field (init_state) dan/atau extra "customToolNames" (array)
    // — stream layer asal menulis `state.customToolNames = new Set(...)`.
    if state
        .custom_tool_names
        .as_ref()
        .is_some_and(|names| names.iter().any(|n| n == name))
    {
        return true;
    }
    match state.extra_get("customToolNames") {
        Some(Value::Array(names)) => names.iter().any(|n| n.as_str() == Some(name)),
        _ => false,
    }
}

fn extract_custom_tool_input(arguments_text: &str) -> String {
    if let Ok(Value::Object(parsed)) = serde_json::from_str::<Value>(arguments_text) {
        if let Some(input) = parsed.get("input").filter(|v| v.is_string()) {
            return input.as_str().unwrap_or("").to_string();
        }
    }
    arguments_text.to_string()
}

// ---------------------------------------------------------------------------
// OpenAI chunk -> Responses events
// ---------------------------------------------------------------------------

/// Upstream Chat Completions usage -> Responses API usage shape (`toResponsesUsage`
/// lokal asal). Tanpa ini `/v1/responses` tidak pernah melaporkan usage.
/// Disimpan di `responsesUsage`, BUKAN `usage` (milik stream layer).
fn to_responses_usage(usage: Option<&Value>) -> Option<Value> {
    let usage = usage?;
    // JS: `!usage || typeof usage !== "object"` (array lolos, lalu field hilang).
    if !is_truthy(usage) || !(usage.is_object() || usage.is_array()) {
        return None;
    }
    let input_tokens = find_integer(&[usage.get("input_tokens"), usage.get("prompt_tokens")])?;
    let output_tokens =
        find_integer(&[usage.get("output_tokens"), usage.get("completion_tokens")])?;
    // Some upstreams attach zeroed placeholders to every chunk. Wait for real counts
    // so response.completed cannot freeze the placeholder before the usage trailer.
    if input_tokens + output_tokens <= 0 {
        return None;
    }
    let mut response_usage = Map::new();
    response_usage.insert("input_tokens".to_string(), Value::from(input_tokens));
    response_usage.insert("output_tokens".to_string(), Value::from(output_tokens));
    response_usage.insert(
        "total_tokens".to_string(),
        Value::from(input_tokens + output_tokens),
    );
    let cached_tokens = find_integer(&[
        usage
            .get("input_tokens_details")
            .and_then(|d| d.get("cached_tokens")),
        usage
            .get("prompt_tokens_details")
            .and_then(|d| d.get("cached_tokens")),
    ]);
    let reasoning_tokens = find_integer(&[
        usage
            .get("output_tokens_details")
            .and_then(|d| d.get("reasoning_tokens")),
        usage
            .get("completion_tokens_details")
            .and_then(|d| d.get("reasoning_tokens")),
    ]);
    if let Some(cached) = cached_tokens {
        let mut details = Map::new();
        details.insert("cached_tokens".to_string(), Value::from(cached));
        response_usage.insert("input_tokens_details".to_string(), Value::Object(details));
    }
    if let Some(reasoning) = reasoning_tokens {
        let mut details = Map::new();
        details.insert(
            "reasoning_tokens".to_string(),
            Value::from(reasoning),
        );
        response_usage.insert(
            "output_tokens_details".to_string(),
            Value::Object(details),
        );
    }
    Some(Value::Object(response_usage))
}

fn start_reasoning(state: &mut TranslatorState, events: &mut Vec<Value>, idx: i64) {
    let needs_start = state
        .reasoning_id
        .as_deref()
        .is_none_or(|id| id.is_empty());
    if needs_start {
        let reasoning_id = format!("rs_{}_{}", response_id_string(state), idx);
        state.reasoning_id = Some(reasoning_id.clone());
        state.reasoning_index = Some(idx);

        emit(
            events,
            state,
            "response.output_item.added",
            json!({
                "type": "response.output_item.added",
                "output_index": idx,
                "item": {"id": reasoning_id, "type": RESPONSES_ITEM::REASONING, "summary": []}
            }),
        );

        emit(
            events,
            state,
            "response.reasoning_summary_part.added",
            json!({
                "type": "response.reasoning_summary_part.added",
                "item_id": reasoning_id,
                "output_index": idx,
                "summary_index": 0,
                "part": {"type": RESPONSES_ITEM::SUMMARY_TEXT, "text": ""}
            }),
        );
        state.reasoning_part_added = Some(true);
    }
}

fn emit_reasoning_delta(state: &mut TranslatorState, events: &mut Vec<Value>, text: &str) {
    if text.is_empty() {
        return;
    }
    let buf = state.reasoning_buf.get_or_insert_with(String::new);
    buf.push_str(text);
    emit(
        events,
        state,
        "response.reasoning_summary_text.delta",
        json!({
            "type": "response.reasoning_summary_text.delta",
            "item_id": state.reasoning_id.clone().unwrap_or_default(),
            "output_index": state.reasoning_index.unwrap_or(0),
            "summary_index": 0,
            "delta": text
        }),
    );
}

fn close_reasoning(state: &mut TranslatorState, events: &mut Vec<Value>) {
    let has_id = state.reasoning_id.as_deref().is_some_and(|id| !id.is_empty());
    let done = state.reasoning_done.unwrap_or(false);
    if has_id && !done {
        state.reasoning_done = Some(true);
        let reasoning_id = state.reasoning_id.clone().unwrap_or_default();
        let reasoning_index = state.reasoning_index.unwrap_or(0);
        let reasoning_buf = state.reasoning_buf.clone().unwrap_or_default();

        emit(
            events,
            state,
            "response.reasoning_summary_text.done",
            json!({
                "type": "response.reasoning_summary_text.done",
                "item_id": reasoning_id,
                "output_index": reasoning_index,
                "summary_index": 0,
                "text": reasoning_buf
            }),
        );

        emit(
            events,
            state,
            "response.reasoning_summary_part.done",
            json!({
                "type": "response.reasoning_summary_part.done",
                "item_id": reasoning_id,
                "output_index": reasoning_index,
                "summary_index": 0,
                "part": {"type": RESPONSES_ITEM::SUMMARY_TEXT, "text": reasoning_buf}
            }),
        );

        let item = json!({
            "id": reasoning_id,
            "type": RESPONSES_ITEM::REASONING,
            "summary": [{"type": RESPONSES_ITEM::SUMMARY_TEXT, "text": reasoning_buf}]
        });

        emit(
            events,
            state,
            "response.output_item.done",
            json!({
                "type": "response.output_item.done",
                "output_index": reasoning_index,
                "item": item.clone()
            }),
        );

        record_completed_output_item(state, reasoning_index, item);
    }
}

fn emit_text_content(state: &mut TranslatorState, events: &mut Vec<Value>, idx: i64, content: &str) {
    let key = idx.to_string();
    let msg_id = format!("msg_{}_{}", response_id_string(state), idx);

    if !map_truthy(&state.msg_item_added, &key) {
        map_set(&mut state.msg_item_added, &key, json!(true));

        emit(
            events,
            state,
            "response.output_item.added",
            json!({
                "type": "response.output_item.added",
                "output_index": idx,
                "item": {"id": msg_id, "type": RESPONSES_ITEM::MESSAGE, "content": [], "role": ROLE::ASSISTANT}
            }),
        );
    }

    if !map_truthy(&state.msg_content_added, &key) {
        map_set(&mut state.msg_content_added, &key, json!(true));

        emit(
            events,
            state,
            "response.content_part.added",
            json!({
                "type": "response.content_part.added",
                "item_id": msg_id,
                "output_index": idx,
                "content_index": 0,
                "part": {"type": RESPONSES_ITEM::OUTPUT_TEXT, "annotations": [], "logprobs": [], "text": ""}
            }),
        );
    }

    emit(
        events,
        state,
        "response.output_text.delta",
        json!({
            "type": "response.output_text.delta",
            "item_id": msg_id,
            "output_index": idx,
            "content_index": 0,
            "delta": content,
            "logprobs": []
        }),
    );

    let prev = map_get(&state.msg_text_buf, &key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    map_set(
        &mut state.msg_text_buf,
        &key,
        Value::from(format!("{prev}{content}")),
    );
}

fn close_message(state: &mut TranslatorState, events: &mut Vec<Value>, idx_key: &str) {
    if map_truthy(&state.msg_item_added, idx_key) && !map_truthy(&state.msg_item_done, idx_key) {
        map_set(&mut state.msg_item_done, idx_key, json!(true));
        let full_text = map_get(&state.msg_text_buf, idx_key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let output_index = parse_int(idx_key).unwrap_or(0);
        let msg_id = format!("msg_{}_{}", response_id_string(state), idx_key);

        emit(
            events,
            state,
            "response.output_text.done",
            json!({
                "type": "response.output_text.done",
                "item_id": msg_id,
                "output_index": output_index,
                "content_index": 0,
                "text": full_text,
                "logprobs": []
            }),
        );

        emit(
            events,
            state,
            "response.content_part.done",
            json!({
                "type": "response.content_part.done",
                "item_id": msg_id,
                "output_index": output_index,
                "content_index": 0,
                "part": {"type": RESPONSES_ITEM::OUTPUT_TEXT, "annotations": [], "logprobs": [], "text": full_text}
            }),
        );

        let item = json!({
            "id": msg_id,
            "type": RESPONSES_ITEM::MESSAGE,
            "content": [{"type": RESPONSES_ITEM::OUTPUT_TEXT, "annotations": [], "logprobs": [], "text": full_text}],
            "role": ROLE::ASSISTANT
        });

        emit(
            events,
            state,
            "response.output_item.done",
            json!({
                "type": "response.output_item.done",
                "output_index": output_index,
                "item": item.clone()
            }),
        );

        record_completed_output_item(state, output_index, item);
    }
}

fn emit_tool_call(state: &mut TranslatorState, events: &mut Vec<Value>, tc: &Value) {
    // `tc.index ?? 0`
    let tc_idx = match tc.get("index") {
        None | Some(Value::Null) => 0,
        Some(v) => index_to_i64(v),
    };
    let key = tc_idx.to_string();
    let new_call_id = tc.get("id").cloned().filter(|v| is_truthy(v));
    let func_name = tc
        .get("function")
        .and_then(|f| f.get("name"))
        .cloned()
        .filter(|v| is_truthy(v));

    if let Some(name) = &func_name {
        map_set(&mut state.func_names, &key, name.clone());
    }
    if let Some(id) = &new_call_id {
        map_set(&mut state.func_call_ids, &key, id.clone());
    }

    // Some compatible providers split the call id and function name across
    // chunks. Wait for both before deciding whether this is a custom tool;
    // otherwise an `exec` call can be irreversibly announced as function_call.
    let call_id = map_get(&state.func_call_ids, &key).cloned().filter(|v| is_truthy(v));
    let stored_name = map_get(&state.func_names, &key).cloned().filter(|v| is_truthy(v));
    if !map_truthy(&state.func_item_added, &key)
        && call_id.is_some()
        && stored_name.is_some()
    {
        map_set(&mut state.func_item_added, &key, json!(true));
        let name_str = stored_name.as_ref().and_then(|v| v.as_str());
        let custom = is_custom_tool(state, name_str);
        let call_id_value = call_id.clone().unwrap_or(Value::Null);

        let mut item = Map::new();
        item.insert(
            "id".to_string(),
            Value::from(format!(
                "{}_{}",
                if custom { "ctc" } else { "fc" },
                js_interp(&call_id_value)
            )),
        );
        item.insert(
            "type".to_string(),
            Value::from(if custom {
                RESPONSES_ITEM::CUSTOM_TOOL_CALL
            } else {
                RESPONSES_ITEM::FUNCTION_CALL
            }),
        );
        if custom {
            item.insert("input".to_string(), Value::from(""));
        } else {
            item.insert("arguments".to_string(), Value::from(""));
        }
        item.insert("call_id".to_string(), call_id_value);
        item.insert(
            "name".to_string(),
            stored_name.clone().unwrap_or_else(|| Value::from("")),
        );

        emit(
            events,
            state,
            "response.output_item.added",
            json!({
                "type": "response.output_item.added",
                "output_index": tc_idx,
                "item": Value::Object(item)
            }),
        );
    }

    if !map_truthy(&state.func_args_buf, &key) {
        map_set(&mut state.func_args_buf, &key, Value::from(""));
    }

    let args_value = tc
        .get("function")
        .and_then(|f| f.get("arguments"))
        .cloned()
        .filter(|v| is_truthy(v));
    if let Some(args_value) = args_value {
        let args_str = args_value
            .as_str()
            .map(|s| s.to_string())
            .unwrap_or_else(|| js_interp(&args_value));
        let ref_call_id = map_get(&state.func_call_ids, &key)
            .cloned()
            .filter(|v| is_truthy(v))
            .or_else(|| new_call_id.clone());
        let stored_name = map_get(&state.func_names, &key).and_then(|v| v.as_str());
        if map_truthy(&state.func_item_added, &key)
            && ref_call_id.is_some()
            && !is_custom_tool(state, stored_name)
        {
            emit(
                events,
                state,
                "response.function_call_arguments.delta",
                json!({
                    "type": "response.function_call_arguments.delta",
                    "item_id": format!("fc_{}", js_interp(ref_call_id.as_ref().unwrap())),
                    "output_index": tc_idx,
                    "delta": args_str
                }),
            );
        }
        // Custom input is emitted once at close, after the Chat JSON wrapper can be
        // parsed and unwrapped. Streaming the raw JSON fragments would expose
        // {"input":"..."} instead of the freeform program Codex expects.
        let prev = map_get(&state.func_args_buf, &key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        map_set(
            &mut state.func_args_buf,
            &key,
            Value::from(format!("{prev}{args_str}")),
        );
    }
}

fn close_tool_call(state: &mut TranslatorState, events: &mut Vec<Value>, idx_key: &str) {
    let call_id = map_get(&state.func_call_ids, idx_key).cloned().filter(|v| is_truthy(v));
    let Some(call_id) = call_id else { return };
    if map_truthy(&state.func_item_done, idx_key) {
        return;
    }
    let args = map_get(&state.func_args_buf, idx_key)
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("{}")
        .to_string();
    let output_index = parse_int(idx_key).unwrap_or(0);
    let name_value = map_get(&state.func_names, idx_key).cloned();
    let custom = is_custom_tool(state, name_value.as_ref().and_then(|v| v.as_str()));

    if custom {
        let input = extract_custom_tool_input(&args);
        emit(
            events,
            state,
            "response.custom_tool_call_input.delta",
            json!({
                "type": "response.custom_tool_call_input.delta",
                "item_id": format!("ctc_{}", js_interp(&call_id)),
                "output_index": output_index,
                "delta": input
            }),
        );
        emit(
            events,
            state,
            "response.custom_tool_call_input.done",
            json!({
                "type": "response.custom_tool_call_input.done",
                "item_id": format!("ctc_{}", js_interp(&call_id)),
                "output_index": output_index,
                "input": input
            }),
        );
    } else {
        emit(
            events,
            state,
            "response.function_call_arguments.done",
            json!({
                "type": "response.function_call_arguments.done",
                "item_id": format!("fc_{}", js_interp(&call_id)),
                "output_index": output_index,
                "arguments": args
            }),
        );
    }

    let mut item = Map::new();
    item.insert(
        "id".to_string(),
        Value::from(format!(
            "{}_{}",
            if custom { "ctc" } else { "fc" },
            js_interp(&call_id)
        )),
    );
    item.insert(
        "type".to_string(),
        Value::from(if custom {
            RESPONSES_ITEM::CUSTOM_TOOL_CALL
        } else {
            RESPONSES_ITEM::FUNCTION_CALL
        }),
    );
    if custom {
        item.insert(
            "input".to_string(),
            Value::from(extract_custom_tool_input(&args)),
        );
    } else {
        item.insert("arguments".to_string(), Value::from(args));
    }
    item.insert("call_id".to_string(), call_id);
    item.insert(
        "name".to_string(),
        name_value.filter(|v| is_truthy(v)).unwrap_or_else(|| Value::from("")),
    );
    let item_value = Value::Object(item);

    emit(
        events,
        state,
        "response.output_item.done",
        json!({
            "type": "response.output_item.done",
            "output_index": output_index,
            "item": item_value.clone()
        }),
    );

    record_completed_output_item(state, output_index, item_value);

    map_set(&mut state.func_item_done, idx_key, json!(true));
    map_set(&mut state.func_args_done, idx_key, json!(true));
}

// response.completed carries the finished Response object, so response.output has
// to repeat the items already delivered in response.output_item.done. Clients that
// build their final result from the terminal event (GitHub Copilot CLI, the OpenAI
// SDK "final response" helpers) otherwise treat the turn as empty even though the
// text was streamed - see issue #4307.
fn send_completed(state: &mut TranslatorState, events: &mut Vec<Value>) {
    if !state.completed_sent.unwrap_or(false) {
        state.completed_sent = Some(true);
        let mut response = Map::new();
        response.insert(
            "id".to_string(),
            state
                .response_id
                .clone()
                .map(Value::from)
                .unwrap_or(Value::Null),
        );
        response.insert("object".to_string(), Value::from("response"));
        response.insert("created_at".to_string(), created_value(state));
        response.insert("status".to_string(), Value::from("completed"));
        response.insert("background".to_string(), Value::from(false));
        response.insert("error".to_string(), Value::Null);
        response.insert(
            "output".to_string(),
            Value::Array(collect_completed_output_items(state)),
        );
        if let Some(usage) = state.responses_usage.clone() {
            response.insert("usage".to_string(), usage);
        }
        emit(
            events,
            state,
            "response.completed",
            json!({"type": "response.completed", "response": Value::Object(response)}),
        );
    }
}

fn flush_events(state: &mut TranslatorState) -> Vec<Value> {
    if state.completed_sent.unwrap_or(false) {
        return Vec::new();
    }
    let mut events = Vec::new();
    for key in sorted_map_keys(&state.msg_item_added) {
        close_message(state, &mut events, &key);
    }
    close_reasoning(state, &mut events);
    for key in sorted_map_keys(&state.func_call_ids) {
        close_tool_call(state, &mut events, &key);
    }
    send_completed(state, &mut events);
    events
}

/// Translate OpenAI chunk to Responses API events (`openaiToOpenAIResponsesResponse` asal).
/// @returns {Array} Array of events with { event, data } structure.
pub fn open_ai_to_open_ai_responses_response(
    chunk: &Value,
    state: &mut TranslatorState,
) -> Option<Vec<Value>> {
    ensure_responses_state(state);

    if !is_truthy(chunk) {
        return Some(flush_events(state));
    }

    // Capture usage before the choices guard: OpenAI may send it in a trailer
    // whose choices array is empty.
    if let Some(response_usage) = to_responses_usage(chunk.get("usage")) {
        state.responses_usage = Some(response_usage);
    }

    let choices = chunk.get("choices").and_then(|c| c.as_array());
    if choices.map_or(true, |c| c.is_empty()) {
        if state.completion_pending.unwrap_or(false) && state.responses_usage.is_some() {
            return Some(flush_events(state));
        }
        return Some(Vec::new());
    }
    let choice = choices.unwrap()[0].clone();

    let mut events = Vec::new();
    // `choice.index || 0`
    let idx = choice
        .get("index")
        .filter(|v| is_truthy(v))
        .map(index_to_i64)
        .unwrap_or(0);
    let delta = choice
        .get("delta")
        .filter(|v| is_truthy(v))
        .cloned()
        .unwrap_or_else(|| json!({}));

    // Emit initial events
    if !state.started.unwrap_or(false) {
        state.started = Some(true);
        if let Some(id) = chunk.get("id").filter(|v| is_truthy(v)) {
            state.response_id = Some(format!("resp_{}", js_interp(id)));
        }

        emit(
            &mut events,
            state,
            "response.created",
            json!({
                "type": "response.created",
                "response": {
                    "id": state.response_id.clone().unwrap_or_default(),
                    "object": "response",
                    "created_at": created_value(state),
                    "status": "in_progress",
                    "background": false,
                    "error": null,
                    "output": []
                }
            }),
        );

        emit(
            &mut events,
            state,
            "response.in_progress",
            json!({
                "type": "response.in_progress",
                "response": {
                    "id": state.response_id.clone().unwrap_or_default(),
                    "object": "response",
                    "created_at": created_value(state),
                    "status": "in_progress"
                }
            }),
        );
    }

    // Handle reasoning across vendor shapes (reasoning_content / reasoning / reasoning_details)
    let reasoning_text = extract_reasoning_text(&delta);
    if !reasoning_text.is_empty() {
        start_reasoning(state, &mut events, idx);
        emit_reasoning_delta(state, &mut events, &reasoning_text);
    }

    // Handle text content
    if let Some(raw_content) = delta.get("content").filter(|v| is_truthy(v)).and_then(|v| v.as_str()) {
        let mut content = raw_content.to_string();

        if content.contains("<think>") {
            state.in_thinking = Some(true);
            content = content.replacen("<think>", "", 1);
            start_reasoning(state, &mut events, idx);
        }

        if content.contains("</think>") {
            let mut split = content.split("</think>");
            let think_part = split.next().unwrap_or("").to_string();
            let text_part = split.collect::<Vec<_>>().join("</think>");
            if !think_part.is_empty() {
                emit_reasoning_delta(state, &mut events, &think_part);
            }
            close_reasoning(state, &mut events);
            state.in_thinking = Some(false);
            content = text_part;
        }

        if state.in_thinking.unwrap_or(false) && !content.is_empty() {
            emit_reasoning_delta(state, &mut events, &content);
            return Some(events);
        }

        if !content.is_empty() {
            // The answer starts, so thinking is over. Upstreams that send reasoning via
            // reasoning_content never emit "</think>", so close it here rather than at finish.
            close_reasoning(state, &mut events);
            emit_text_content(state, &mut events, idx, &content);
        }
    }

    // Handle tool_calls (empty array is truthy; require a real call)
    if let Some(tool_calls) = delta.get("tool_calls").and_then(|t| t.as_array()).cloned() {
        if !tool_calls.is_empty() {
            close_reasoning(state, &mut events);
            close_message(state, &mut events, &idx.to_string());
            for tc in &tool_calls {
                emit_tool_call(state, &mut events, tc);
            }
        }
    }

    // Handle finish_reason
    if choice.get("finish_reason").is_some_and(is_truthy) {
        for key in sorted_map_keys(&state.msg_item_added) {
            close_message(state, &mut events, &key);
        }
        close_reasoning(state, &mut events);
        for key in sorted_map_keys(&state.func_call_ids) {
            close_tool_call(state, &mut events, &key);
        }
        // Upstreams report usage either on the finish chunk itself or on a trailing chunk
        // whose `choices` array is empty (OpenAI does the latter). Emitting
        // response.completed here would freeze the payload before that trailing chunk is
        // parsed, so when usage is not known yet we leave completion to flushEvents(),
        // which runs once the upstream stream ends and by then has seen every chunk.
        //
        // That only holds on the direct openai:openai-responses route. When this converter
        // runs as the second hop of a pivot (Claude/Gemini/Kiro upstream), translateResponse()
        // drops the terminal null chunk before reaching us — the first hop returns null for
        // it, leaving nothing to iterate — so flushEvents() is never called and deferring
        // would swallow the terminal event entirely. Keep the old behaviour there.
        // `state.targetFormat` ditulis stream layer asal (utils/stream.js);
        // di Rust disimpan di extra dengan nama JS apa adanya.
        let flush_reaches_us = state
            .extra_get("targetFormat")
            .and_then(|v| v.as_str())
            == Some(FORMATS::OPENAI);
        if state.responses_usage.is_some() || !flush_reaches_us {
            send_completed(state, &mut events);
        } else {
            state.completion_pending = Some(true);
        }
    }

    Some(events)
}

// ---------------------------------------------------------------------------
// Responses events -> OpenAI chunks
// ---------------------------------------------------------------------------

// currentToolCallId is intentionally sticky for the current turn so flush/completion
// can still finalize as tool_calls even if the tool call was emitted before stream end.
fn compute_finish_reason(state: &TranslatorState) -> &'static str {
    let tool_call_index = state
        .extra_get("toolCallIndex")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let has_current = state
        .extra_get("currentToolCallId")
        .is_some_and(is_truthy);
    if tool_call_index > 0 || has_current {
        OPENAI_FINISH::TOOL_CALLS
    } else {
        OPENAI_FINISH::STOP
    }
}

fn started_flag(state: &TranslatorState) -> bool {
    state.started.unwrap_or(false)
        || state.extra_get("started").is_some_and(is_truthy)
}

/// `buildChunk({id: state.chatId || fresh, created: state.created || fresh,
/// model: state.model || MODEL_FALLBACK}, delta, finishReason)` reverse asal.
fn reverse_chunk(state: &TranslatorState, delta: Value, finish_reason: Option<&Value>) -> Value {
    let id = match state.extra_get("chatId") {
        Some(v) if is_truthy(v) => v.clone(),
        _ => Value::from(format!("chatcmpl-{}", now_unix_ms())),
    };
    let created = match state.created {
        Some(c) if c != 0 => Value::from(c),
        _ => Value::from(now_unix_s()),
    };
    let model = match state.model.as_deref() {
        Some(m) if !m.is_empty() => Value::from(m),
        _ => Value::from(MODEL_FALLBACK),
    };
    build_chunk(&id, &created, &model, delta, finish_reason)
}

/// `if (state.usage && typeof state.usage === "object") finalChunk.usage = state.usage`.
fn attach_usage(state: &TranslatorState, chunk: &mut Value) {
    if let Some(usage) = state
        .usage
        .as_ref()
        .filter(|u| u.is_object() || u.is_array())
    {
        if let Value::Object(obj) = chunk {
            obj.insert("usage".to_string(), usage.clone());
        }
    }
}

fn tool_chat_index_get(state: &TranslatorState, key: &str) -> Option<i64> {
    match state.extra_get("respToolChatIndex") {
        Some(Value::Object(map)) => map.get(key).and_then(|v| v.as_i64()),
        _ => None,
    }
}

fn tool_chat_index_set(state: &mut TranslatorState, key: &str, idx: i64) {
    let mut map = match state.extra_get("respToolChatIndex").cloned() {
        Some(Value::Object(o)) => o,
        _ => Map::new(),
    };
    map.insert(key.to_string(), Value::from(idx));
    state.extra_set("respToolChatIndex", Value::Object(map));
}

fn args_emitted_contains(state: &TranslatorState, idx: i64) -> bool {
    match state.extra_get("respToolArgsEmitted") {
        Some(Value::Array(items)) => items.iter().any(|v| v.as_i64() == Some(idx)),
        _ => false,
    }
}

fn args_emitted_add(state: &mut TranslatorState, idx: i64) {
    let mut items = match state.extra_get("respToolArgsEmitted").cloned() {
        Some(Value::Array(a)) => a,
        _ => Vec::new(),
    };
    if !items.iter().any(|v| v.as_i64() == Some(idx)) {
        items.push(Value::from(idx));
    }
    state.extra_set("respToolArgsEmitted", Value::Array(items));
}

/// `Math.max(0, (state.toolCallIndex || 1) - 1)`.
fn fallback_tool_index(state: &TranslatorState) -> i64 {
    let tci = state
        .extra_get("toolCallIndex")
        .and_then(|v| v.as_i64())
        .filter(|n| *n != 0)
        .unwrap_or(1);
    (tci - 1).max(0)
}

fn item_is_tool_call(item: Option<&Value>) -> bool {
    matches!(
        item.and_then(|i| i.get("type")).and_then(|t| t.as_str()),
        Some(RESPONSES_ITEM::FUNCTION_CALL) | Some(RESPONSES_ITEM::CUSTOM_TOOL_CALL)
    )
}

fn mark_finish_sent(state: &mut TranslatorState, finish_reason: &str) {
    state.finish_reason_sent = true;
    state.finish_reason = Some(finish_reason.to_string());
    state.extra_set("finishReason", Value::from(finish_reason));
}

/// Translate OpenAI Responses API chunk to OpenAI Chat Completions format
/// (`openaiResponsesToOpenAIResponse` asal). This is for when Codex returns data
/// and we need to send it to an OpenAI-compatible client.
pub fn open_ai_responses_to_open_ai_response(
    chunk: &Value,
    state: &mut TranslatorState,
) -> Option<Vec<Value>> {
    if !is_truthy(chunk) {
        // Flush: send final chunk with finish_reason
        if state.finish_reason_sent || !started_flag(state) {
            return None;
        }

        let finish_reason = compute_finish_reason(state).to_string();
        mark_finish_sent(state, &finish_reason);

        let finish_value = Value::from(finish_reason.as_str());
        let mut final_chunk = reverse_chunk(state, json!({}), Some(&finish_value));
        attach_usage(state, &mut final_chunk);
        return Some(vec![final_chunk]);
    }

    // Handle different event types from Responses API
    let event_type = chunk
        .get("type")
        .filter(|v| is_truthy(v))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| {
            chunk
                .get("event")
                .filter(|v| is_truthy(v))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        });
    let data = chunk
        .get("data")
        .filter(|v| is_truthy(v))
        .cloned()
        .unwrap_or_else(|| chunk.clone());

    // Initialize state
    if !started_flag(state) {
        state.started = Some(true);
        state.extra_set("started", json!(true));
        state.extra_set(
            "chatId",
            Value::from(format!("chatcmpl-{}", now_unix_ms())),
        );
        state.created = Some(now_unix_s());
        state.extra_set("toolCallIndex", json!(0));
        state.extra_set("currentToolCallId", Value::Null);
        // item_id → chat tool_calls index. Deltas carry item_id; keying on it (not
        // stream position) keeps parallel calls separate when upstream emits all
        // output_item.added events before any done/delta. Lazily created so callers
        // that build their own state object (stream.js) need no changes.
        if state.extra_get("respToolChatIndex").is_none() {
            state.extra_set("respToolChatIndex", Value::Object(Map::new()));
        }
        // Indices that already received argument deltas (guards done-with-args).
        if state.extra_get("respToolArgsEmitted").is_none() {
            state.extra_set("respToolArgsEmitted", Value::Array(Vec::new()));
        }
    }

    // Text content delta
    if event_type.as_deref() == Some("response.output_text.delta") {
        let delta = data.get("delta").and_then(|v| v.as_str()).unwrap_or("");
        if delta.is_empty() {
            return None;
        }
        return Some(vec![reverse_chunk(
            state,
            json!({"content": delta}),
            None,
        )]);
    }

    // Text content done (ignore, we handle via delta)
    if event_type.as_deref() == Some("response.output_text.done") {
        return None;
    }

    // Function call started (standard function_call or custom_tool_call).
    // Index is assigned here (not on done): attributing deltas by stream position
    // merges parallel calls into index 0 whenever upstream emits all addeds
    // before dones — the client then concatenates N JSON payloads into one
    // tool input and fails validation. The server item id is the correlator.
    if event_type.as_deref() == Some("response.output_item.added")
        && item_is_tool_call(data.get("item"))
    {
        let item = data.get("item").cloned().unwrap_or(Value::Null);
        let current_id = item
            .get("call_id")
            .filter(|v| is_truthy(v))
            .cloned()
            .unwrap_or_else(|| Value::from(fallback_tool_call_id(None)));
        state.extra_set("currentToolCallId", current_id.clone());
        let key_value = item
            .get("id")
            .filter(|v| is_truthy(v))
            .cloned()
            .or_else(|| data.get("item_id").filter(|v| is_truthy(v)).cloned())
            .unwrap_or_else(|| current_id.clone());
        let key = js_key_string(&key_value).filter(|k| !k.is_empty());
        let idx = match key.as_deref().and_then(|k| tool_chat_index_get(state, k)) {
            Some(existing) => existing, // duplicate added (retry) — reuse
            None => {
                let idx = state
                    .extra_get("toolCallIndex")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                state.extra_set("toolCallIndex", json!(idx + 1));
                if let Some(k) = &key {
                    tool_chat_index_set(state, k, idx);
                }
                idx
            }
        };

        let name = item
            .get("name")
            .filter(|v| is_truthy(v))
            .cloned()
            .unwrap_or_else(|| Value::from(""));
        return Some(vec![reverse_chunk(
            state,
            json!({
                "tool_calls": [{
                    "index": idx,
                    "id": current_id,
                    "type": OPENAI_BLOCK::FUNCTION,
                    "function": {"name": name, "arguments": ""}
                }]
            }),
            None,
        )]);
    }

    // Function call arguments delta (standard or custom_tool_call variant).
    // Routed by item_id so interleaved parallel fragments stay on their own call.
    if matches!(
        event_type.as_deref(),
        Some("response.function_call_arguments.delta")
            | Some("response.custom_tool_call_input.delta")
    ) {
        let args_delta = data.get("delta").and_then(|v| v.as_str()).unwrap_or("");
        if args_delta.is_empty() {
            return None;
        }

        let known = data
            .get("item_id")
            .filter(|v| is_truthy(v))
            .and_then(js_key_string)
            .and_then(|k| tool_chat_index_get(state, &k));
        let idx = known.unwrap_or_else(|| fallback_tool_index(state));
        args_emitted_add(state, idx);
        return Some(vec![reverse_chunk(
            state,
            json!({"tool_calls": [{"index": idx, "function": {"arguments": args_delta}}]}),
            None,
        )]);
    }

    // Function call done (standard or custom_tool_call variant).
    // Index was assigned at added-time; nothing to advance. Some upstreams send
    // complete arguments only here (no deltas) — emit them once in that case.
    if event_type.as_deref() == Some("response.output_item.done")
        && item_is_tool_call(data.get("item"))
    {
        let key_value = data
            .get("item")
            .and_then(|i| i.get("id"))
            .filter(|v| is_truthy(v))
            .cloned()
            .or_else(|| data.get("item_id").filter(|v| is_truthy(v)).cloned());
        let idx = key_value
            .as_ref()
            .and_then(|k| js_key_string(k))
            .and_then(|k| tool_chat_index_get(state, &k))
            .unwrap_or_else(|| fallback_tool_index(state));
        let full_args = data.get("item").and_then(|i| i.get("arguments"));
        if let Some(full_args) = full_args.and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
            if !args_emitted_contains(state, idx) {
                args_emitted_add(state, idx);
                return Some(vec![reverse_chunk(
                    state,
                    json!({"tool_calls": [{"index": idx, "function": {"arguments": full_args}}]}),
                    None,
                )]);
            }
        }
        return None;
    }

    // Response completed
    if matches!(
        event_type.as_deref(),
        Some("response.completed") | Some("response.done")
    ) {
        // Extract usage from response.completed event
        let response_usage = data.get("response").and_then(|r| r.get("usage"));
        if let Some(usage) = response_usage.filter(|u| u.is_object() || u.is_array()) {
            let input_tokens = js_token_chain(&[
                usage.get("input_tokens"),
                usage.get("prompt_tokens"),
            ]);
            let output_tokens = js_token_chain(&[
                usage.get("output_tokens"),
                usage.get("completion_tokens"),
            ]);
            // OpenAI Responses API: input_tokens already includes cached_tokens
            // Cache info is in input_tokens_details.cached_tokens
            let cache_read_tokens = js_token_chain(&[
                usage
                    .get("input_tokens_details")
                    .and_then(|d| d.get("cached_tokens")),
                usage.get("cache_read_input_tokens"),
            ]);

            state.usage = Some(build_usage(&BuildUsageParams {
                prompt_tokens: input_tokens,
                completion_tokens: output_tokens,
                total_tokens: input_tokens + output_tokens,
                cached_tokens: cache_read_tokens,
                cache_creation_tokens: 0,
                reasoning_tokens: 0,
            }));
        }

        if !state.finish_reason_sent {
            let finish_reason = compute_finish_reason(state).to_string();
            mark_finish_sent(state, &finish_reason);

            let finish_value = Value::from(finish_reason.as_str());
            let mut final_chunk = reverse_chunk(state, json!({}), Some(&finish_value));

            // Include usage in final chunk if available
            attach_usage(state, &mut final_chunk);

            return Some(vec![final_chunk]);
        }
        return None;
    }

    // Error events from Responses API (e.g. model_not_found)
    if matches!(event_type.as_deref(), Some("error") | Some("response.failed")) {
        // Avoid emitting duplicate errors (error + response.failed arrive back-to-back)
        if state.finish_reason_sent {
            return None;
        }

        let error = data
            .get("error")
            .filter(|v| is_truthy(v))
            .cloned()
            .or_else(|| {
                data.get("response")
                    .and_then(|r| r.get("error"))
                    .filter(|v| is_truthy(v))
                    .cloned()
            });
        if let Some(error) = error {
            state.extra_set("error", error.clone());
            state.finish_reason_sent = true;

            // Surface the error as an OpenAI-compatible error chunk
            let message = match error.get("message").filter(|v| is_truthy(v)) {
                Some(message) => js_interp(message),
                None => serde_json::to_string(&error).unwrap_or_default(),
            };
            let finish_value = Value::from(OPENAI_FINISH::STOP);
            return Some(vec![reverse_chunk(
                state,
                json!({"content": format!("[Error] {message}")}),
                Some(&finish_value),
            )]);
        }
        return None;
    }

    // Reasoning summary delta → emit as reasoning_content for client thinking display
    if event_type.as_deref() == Some("response.reasoning_summary_text.delta") {
        let delta = data.get("delta").and_then(|v| v.as_str()).unwrap_or("");
        if delta.is_empty() {
            return None;
        }
        return Some(vec![reverse_chunk(state, reasoning_delta(delta, false), None)]);
    }

    // Ignore other events
    None
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.OPENAI, FORMATS.OPENAI_RESPONSES, null, openaiToOpenAIResponsesResponse)`
/// `register(FORMATS.OPENAI_RESPONSES, FORMATS.OPENAI, null, openaiResponsesToOpenAIResponse)`
pub fn register_openai_responses_response() {
    crate::open_sse_translator::register_response(
        FORMATS::OPENAI,
        FORMATS::OPENAI_RESPONSES,
        open_ai_to_open_ai_responses_response,
    );
    crate::open_sse_translator::register_response(
        FORMATS::OPENAI_RESPONSES,
        FORMATS::OPENAI,
        open_ai_responses_to_open_ai_response,
    );
}
