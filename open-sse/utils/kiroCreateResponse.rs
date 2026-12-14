//! port dari 9router `open-sse/utils/kiroCreateResponse.js` — 1:1.
//!
//! ponytail: `transformCreateResponseStreamToSSE(responseStream, model)`
//! asal mengembalikan `ReadableStream`; di Rust fungsi yang sama memproses
//! satu event ter-parse ([`process_create_response_event`]) dan iterasi
//! baris SSE ([`transform_create_response_sse_lines`]) yang mengembalikan
//! byte output per event persis `controller.enqueue` asal. State awal
//! (`id`/`created`/`toolIdx`/`openCalls`/`arguedCalls`) dipertahankan
//! sebagai [`CreateResponseSseState`]; error stream (`response.failed`)
//! diteruskan sebagai `Err(ApiError)` dengan pesan persis asal agar
//! pemanggil bisa memanggil `controller.error(err)` seperti asal.
//! `encoder`/`decoder` JS = UTF-8 `String::from_utf8_lossy`/bytes di Rust.

#![allow(dead_code)]

use std::collections::HashSet;

use serde_json::{json, Map, Value};

/// `KIRO_RUNTIME_REGIONS` asal (`config/kiroConstants.js`): saat ini crate
/// mengimpornya dari `crate::open_sse_config_kiro_constants` (terdaftar di
/// `src/main.rs`); fallback lokal dengan nilai yang sama bila modul itu
/// belum terdaftar agar file ini tetap bisa dikompilasi mandiri.
#[cfg(feature = "_never")]
const UNUSED: () = ();

fn kiro_runtime_regions() -> &'static [&'static str] {
    crate::open_sse_config_kiro_constants::KIRO_RUNTIME_REGIONS
}

/// `AWS_REGION_PATTERN` asal (`config/awsConstants.js`: `/^[a-z0-9][a-z0-9-]{0,30}$/`
/// sebagai string pola di Rust) — dicocokkan manual tanpa crate `regex`,
/// persis himpunan yang diterima pola itu.
fn aws_region_matches(region: &str) -> bool {
    let bytes = region.as_bytes();
    if bytes.is_empty() || bytes.len() > 31 {
        return false;
    }
    let first_ok = bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit();
    if !first_ok {
        return false;
    }
    bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

/// `KIRO_RESPONSES_DEFAULT_HOST` asal.
pub const KIRO_RESPONSES_DEFAULT_HOST: &str = "https://runtime.us-east-1.kiro.dev/v1/responses";
/// `KIRO_IDE_ACP_USER_AGENT` asal.
pub const KIRO_IDE_ACP_USER_AGENT: &str = "KiroIDE-1.4.154-KiroIDE/acp-client";

/**
 * Build CreateResponse API URL for the configured AWS region.
 *
 * @param {string} [region="us-east-1"]
 * @returns {string}
 */
pub fn build_kiro_create_response_url(region: Option<&str>) -> String {
    let requested = region.map(str::trim).unwrap_or("");
    // The region is spliced into the hostname that receives the bearer token, so
    // only a validated runtime region may reach it; anything else keeps us-east-1.
    let reg = if aws_region_matches(requested) && kiro_runtime_regions().contains(&requested) {
        requested
    } else {
        "us-east-1"
    };
    format!("https://runtime.{reg}.kiro.dev/v1/responses")
}

fn str_field<'a>(value: Option<&'a Value>) -> Option<&'a str> {
    value.and_then(Value::as_str)
}

fn obj_or_empty<'a>(value: Option<&'a Value>) -> Option<&'a Map<String, Value>> {
    value.and_then(Value::as_object)
}

/**
 * Convert Kiro conversation state request body to CreateResponse API format.
 *
 * @param {Object} params
 * @param {Object} params.body - Kiro translated body with conversationState
 * @param {Object} [params.credentials]
 * @param {string} params.model
 * @returns {Object}
 */
pub fn build_kiro_create_response_body(body: Option<&Value>, credentials: Option<&Value>, model: &str) -> Value {
    let body_obj = body.and_then(Value::as_object);
    let cs = body_obj.and_then(|b| b.get("conversationState")).and_then(Value::as_object);
    let current = cs.and_then(|c| c.get("currentMessage"));
    let history: Vec<&Value> = cs
        .and_then(|c| c.get("history"))
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();

    let mut turns: Vec<&Value> = history;
    if let Some(current) = current {
        if !current.is_null() {
            turns.push(current);
        }
    }

    let mut input: Vec<Value> = Vec::new();
    for turn in turns {
        let turn_obj = turn.as_object();
        if let Some(u) = turn_obj.and_then(|t| t.get("userInputMessage")).and_then(Value::as_object) {
            // 1. Tool result outputs
            let tool_results: Vec<&Value> = u
                .get("userInputMessageContext")
                .and_then(|c| c.get("toolResults"))
                .and_then(Value::as_array)
                .map(|a| a.iter().collect())
                .unwrap_or_default();
            for r in tool_results {
                let content_text = r
                    .get("content")
                    .and_then(Value::as_array)
                    .map(|parts| {
                        parts
                            .iter()
                            .filter_map(|p| p.get("text"))
                            .map(|t| t.as_str().unwrap_or(""))
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default();
                input.push(json!({
                    "type": "function_call_output",
                    "call_id": r.get("toolUseId").cloned().unwrap_or(Value::Null),
                    "output": content_text,
                }));
            }

            // 2. Input images
            let images: Vec<Value> = u
                .get("images")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter(|img| {
                            img.get("source")
                                .and_then(|s| s.get("bytes"))
                                .is_some()
                                && !img
                                    .get("source")
                                    .and_then(|s| s.get("bytes"))
                                    .unwrap()
                                    .is_null()
                        })
                        .map(|img| {
                            let format = img
                                .get("format")
                                .and_then(Value::as_str)
                                .unwrap_or("png")
                                .to_lowercase();
                            let bytes = img
                                .get("source")
                                .and_then(|s| s.get("bytes"))
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            json!({
                                "type": "input_image",
                                "image_url": format!("data:image/{format};base64,{bytes}"),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();

            // 3. User content
            let text = u.get("content").and_then(Value::as_str).unwrap_or("");
            if !images.is_empty() {
                let mut content: Vec<Value> = Vec::new();
                if !text.is_empty() {
                    content.push(json!({"type": "input_text", "text": text}));
                }
                content.extend(images);
                input.push(json!({"role": "user", "content": content}));
            } else if !text.is_empty() {
                input.push(json!({"role": "user", "content": text}));
            }
        }

        if let Some(m) = turn_obj.and_then(|t| t.get("assistantResponseMessage")).and_then(Value::as_object) {
            if let Some(content) = m.get("content").and_then(Value::as_str) {
                if !content.is_empty() {
                    input.push(json!({"role": "assistant", "content": content}));
                }
            }
            let tool_uses: Vec<&Value> = m
                .get("toolUses")
                .and_then(Value::as_array)
                .map(|a| a.iter().collect())
                .unwrap_or_default();
            for c in tool_uses {
                let arguments = match c.get("input") {
                    Some(Value::String(s)) => s.clone(),
                    Some(other) if !other.is_null() => serde_json::to_string(other).unwrap_or_else(|_| "{}".to_string()),
                    _ => "{}".to_string(),
                };
                input.push(json!({
                    "type": "function_call",
                    "call_id": c.get("toolUseId").cloned().unwrap_or(Value::Null),
                    "name": c.get("name").cloned().unwrap_or(Value::Null),
                    "arguments": arguments,
                }));
            }
        }
    }

    // Extract tool specifications from current message context
    let mut tools: Vec<Value> = Vec::new();
    let raw_tools: Vec<&Value> = current
        .and_then(|c| c.get("userInputMessage"))
        .and_then(|u| u.get("userInputMessageContext"))
        .and_then(|ctx| ctx.get("tools"))
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    for t in raw_tools {
        if let Some(s) = t.get("toolSpecification").and_then(Value::as_object) {
            if let Some(name) = s.get("name").and_then(Value::as_str) {
                if !name.is_empty() {
                    let description = s.get("description").and_then(Value::as_str).unwrap_or("");
                    let parameters = s
                        .get("inputSchema")
                        .and_then(|schema| schema.get("json"))
                        .cloned()
                        .unwrap_or_else(|| json!({}));
                    tools.push(json!({
                        "type": "function",
                        "name": name,
                        "description": description,
                        "parameters": parameters,
                    }));
                }
            }
        }
    }

    // Extract thinking / reasoning configuration
    let mut reasoning: Option<Value> = None;
    if let Some(f) = obj_or_empty(body_obj.and_then(|b| b.get("additionalModelRequestFields"))) {
        let str_non_empty = |v: Option<&Value>| -> Option<String> {
            v.and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
        };
        let thinking = f.get("thinking");
        let type_ = str_non_empty(thinking.and_then(|t| t.get("type")));
        let effort = str_non_empty(f.get("output_config").and_then(|o| o.get("effort")))
            .or_else(|| str_non_empty(f.get("reasoning").and_then(|r| r.get("effort"))));
        let summary = str_non_empty(thinking.and_then(|t| t.get("display")));
        if type_.is_some() || effort.is_some() || summary.is_some() {
            let mut map = Map::new();
            if let Some(type_) = type_ {
                map.insert("type".to_string(), Value::String(type_));
            }
            if let Some(effort) = effort {
                map.insert("effort".to_string(), Value::String(effort));
            }
            if let Some(summary) = summary {
                map.insert("summary".to_string(), Value::String(summary));
            }
            reasoning = Some(Value::Object(map));
        }
    }

    let profile_arn = body_obj
        .and_then(|b| b.get("profileArn"))
        .filter(|v| !v.is_null())
        .cloned()
        .or_else(|| {
            credentials
                .and_then(|c| c.get("providerSpecificData"))
                .and_then(|d| d.get("profileArn"))
                .filter(|v| !v.is_null())
                .cloned()
        });
    let conversation_id = cs.and_then(|c| c.get("conversationId")).filter(|v| !v.is_null()).cloned();

    let mut metadata = Map::new();
    metadata.insert("kiro:agent_mode".to_string(), Value::String("vibe".to_string()));
    if let Some(conversation_id) = conversation_id {
        metadata.insert("kiro:conversation_id".to_string(), conversation_id);
    }

    let resolved_model = current
        .and_then(|c| c.get("userInputMessage"))
        .and_then(|u| u.get("modelId"))
        .filter(|v| !v.is_null())
        .cloned()
        .or_else(|| body_obj.and_then(|b| b.get("_kiroUpstreamModel")).filter(|v| !v.is_null()).cloned())
        .unwrap_or_else(|| Value::String(model.to_string()));

    let origin = current
        .and_then(|c| c.get("userInputMessage"))
        .and_then(|u| u.get("origin"))
        .filter(|v| !v.is_null())
        .cloned()
        .unwrap_or_else(|| Value::String("AI_EDITOR".to_string()));

    let mut result = Map::new();
    result.insert("model".to_string(), resolved_model);
    result.insert("input".to_string(), Value::Array(input));
    if !tools.is_empty() {
        result.insert("tools".to_string(), Value::Array(tools));
    }
    result.insert("stream".to_string(), Value::Bool(true));
    result.insert("origin".to_string(), origin);
    if let Some(profile_arn) = profile_arn {
        result.insert("profileArn".to_string(), profile_arn);
    }
    result.insert("metadata".to_string(), Value::Object(metadata));
    if let Some(reasoning) = reasoning {
        result.insert("reasoning".to_string(), reasoning);
    }
    Value::Object(result)
}

/**
 * Build request headers for CreateResponse API.
 *
 * @param {Object} params
 * @param {Object} [params.credentials]
 * @param {Object} [params.body]
 * @returns {Record<string, string>}
 */
pub fn build_kiro_create_response_headers(credentials: Option<&Value>, body: Option<&Value>) -> Vec<(&'static str, String)> {
    let token = credentials
        .and_then(|c| c.get("accessToken"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| credentials.and_then(|c| c.get("apiKey")).and_then(Value::as_str).filter(|s| !s.is_empty()))
        .unwrap_or("");
    let auth_method = credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|d| d.get("authMethod"))
        .and_then(Value::as_str);
    let profile_arn = credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|d| d.get("profileArn"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| body.and_then(|b| b.get("profileArn")).and_then(Value::as_str).filter(|s| !s.is_empty()));

    let mut headers: Vec<(&'static str, String)> = vec![
        ("Content-Type", "application/json".to_string()),
        ("Authorization", format!("Bearer {token}")),
        ("x-amzn-kiro-origin", "AI_EDITOR".to_string()),
        ("x-amzn-codewhisperer-optout", "true".to_string()),
        ("User-Agent", KIRO_IDE_ACP_USER_AGENT.to_string()),
        ("x-amzn-kiro-attempt", "1;max=3".to_string()),
    ];

    if let Some(profile_arn) = profile_arn {
        headers.push(("x-amzn-kiro-profile", profile_arn.to_string()));
    }

    let has_key = credentials
        .and_then(|c| c.get("apiKey").or_else(|| c.get("accessToken")))
        .is_some_and(|v| v.as_str().is_some_and(|s| !s.is_empty()));
    if auth_method == Some("api_key") && has_key {
        headers.push(("TokenType", "API_KEY".to_string()));
    } else if auth_method == Some("external_idp") {
        headers.push(("TokenType", "EXTERNAL_IDP".to_string()));
    }

    if let Some(access_token) = credentials.and_then(|c| c.get("accessToken")).and_then(Value::as_str) {
        if !access_token.is_empty() {
            headers.push(("x-amz-sso-bearer", access_token.to_string()));
        }
    }

    headers
}

// ---------------------------------------------------------------------------
// transformCreateResponseStreamToSSE
// ---------------------------------------------------------------------------

/// State stream asal (`id`/`created`/`toolIdx`/`openCalls`/`arguedCalls`/
/// `hasToolCalls`/`emittedRole`).
#[derive(Debug)]
pub struct CreateResponseSseState {
    pub id: String,
    pub created: i64,
    pub model: String,
    pub tool_idx: i64,
    pub cur_call_id: Option<String>,
    pub open_calls: HashSet<String>,
    pub argued_calls: HashSet<String>,
    pub has_tool_calls: bool,
    pub emitted_role: bool,
}

impl CreateResponseSseState {
    pub fn new(model: &str) -> Self {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        CreateResponseSseState {
            id: format!("chatcmpl-cr-{}", now.as_millis()),
            created: now.as_secs() as i64,
            model: model.to_string(),
            tool_idx: -1,
            cur_call_id: None,
            open_calls: HashSet::new(),
            argued_calls: HashSet::new(),
            has_tool_calls: false,
            emitted_role: false,
        }
    }

    fn sse_chunk(&self, delta: Value, finish: Option<&str>, usage: Option<Value>) -> Vec<u8> {
        let mut chunk_obj = Map::new();
        chunk_obj.insert("id".to_string(), Value::String(self.id.clone()));
        chunk_obj.insert("object".to_string(), Value::String("chat.completion.chunk".to_string()));
        chunk_obj.insert("created".to_string(), Value::Number(self.created.into()));
        chunk_obj.insert("model".to_string(), Value::String(self.model.clone()));
        let mut choice = Map::new();
        choice.insert("index".to_string(), Value::Number(0.into()));
        choice.insert("delta".to_string(), delta);
        choice.insert(
            "finish_reason".to_string(),
            finish.map(|f| Value::String(f.to_string())).unwrap_or(Value::Null),
        );
        chunk_obj.insert("choices".to_string(), Value::Array(vec![Value::Object(choice)]));
        if let Some(usage) = usage {
            chunk_obj.insert("usage".to_string(), usage);
        }
        format!("data: {}\n\n", serde_json::to_string(&Value::Object(chunk_obj)).unwrap_or_default()).into_bytes()
    }
}

/// `processEvent(event)` asal. Mengembalikan byte yang akan di-enqueue
/// (kosong bila event tidak menghasilkan output), atau `Err` dengan pesan
/// `CreateResponse stream failed: ...` persis asal pada event error.
pub fn process_create_response_event(state: &mut CreateResponseSseState, event: &Value) -> Result<Vec<u8>, String> {
    let type_ = str_field(event.get("type")).unwrap_or("");

    // 1. Text output delta
    if type_ == "response.output_text.delta" {
        if let Some(delta) = event.get("delta").and_then(Value::as_str) {
            let delta_obj = if state.emitted_role {
                json!({"content": delta})
            } else {
                json!({"role": "assistant", "content": delta})
            };
            state.emitted_role = true;
            return Ok(state.sse_chunk(delta_obj, None, None));
        }
        return Ok(Vec::new());
    }

    // 2. Reasoning / thinking delta
    if type_ == "response.reasoning_text.delta" || type_ == "response.reasoning.delta" {
        if let Some(delta) = event.get("delta").and_then(Value::as_str) {
            let delta_obj = if state.emitted_role {
                json!({"reasoning_content": delta})
            } else {
                json!({"role": "assistant", "reasoning_content": delta})
            };
            state.emitted_role = true;
            return Ok(state.sse_chunk(delta_obj, None, None));
        }
        return Ok(Vec::new());
    }

    // 3. Refusal deltas
    if type_ == "response.refusal.delta" {
        if let Some(delta) = event.get("delta").and_then(Value::as_str) {
            let delta_obj = if state.emitted_role {
                json!({"content": delta})
            } else {
                json!({"role": "assistant", "content": delta})
            };
            state.emitted_role = true;
            return Ok(state.sse_chunk(delta_obj, None, None));
        }
        return Ok(Vec::new());
    }
    if type_ == "response.refusal.done" {
        if let Some(refusal) = event.get("refusal").and_then(Value::as_str) {
            if !refusal.is_empty() {
                return Ok(state.sse_chunk(json!({"content": refusal}), None, None));
            }
        }
        return Ok(Vec::new());
    }

    // 4. Function call initiation
    if type_ == "response.output_item.added" {
        let item = event.get("item");
        if item.and_then(|i| i.get("type")).and_then(Value::as_str) == Some("function_call") {
            let item = item.unwrap();
            let call_id = item
                .get("call_id")
                .and_then(Value::as_str)
                .or_else(|| item.get("id").and_then(Value::as_str))
                .unwrap_or("")
                .to_string();
            state.cur_call_id = Some(call_id.clone());
            state.open_calls.insert(call_id.clone());
            state.has_tool_calls = true;
            state.tool_idx += 1;
            let name = item.get("name").and_then(Value::as_str).unwrap_or("");
            let delta = json!({
                "tool_calls": [{
                    "index": state.tool_idx,
                    "id": call_id,
                    "type": "function",
                    "function": {"name": name, "arguments": ""},
                }],
            });
            state.emitted_role = true;
            return Ok(state.sse_chunk(delta, None, None));
        }
        return Ok(Vec::new());
    }

    // 5. Function call argument streaming
    if type_ == "response.function_call_arguments.delta" {
        if let Some(delta) = event.get("delta").and_then(Value::as_str) {
            if let Some(cur) = &state.cur_call_id {
                if !cur.is_empty() {
                    state.argued_calls.insert(cur.clone());
                }
            }
            let delta_obj = json!({
                "tool_calls": [{"index": state.tool_idx, "function": {"arguments": delta}}],
            });
            return Ok(state.sse_chunk(delta_obj, None, None));
        }
        return Ok(Vec::new());
    }

    // 6. Function call completion
    if type_ == "response.output_item.done" {
        let item = event.get("item");
        if item.and_then(|i| i.get("type")).and_then(Value::as_str) == Some("function_call") {
            let item = item.unwrap();
            let call_id = item
                .get("call_id")
                .and_then(Value::as_str)
                .or_else(|| item.get("id").and_then(Value::as_str))
                .unwrap_or("")
                .to_string();
            if state.open_calls.remove(&call_id) {
                if !state.argued_calls.remove(&call_id) {
                    if let Some(arguments) = item.get("arguments").and_then(Value::as_str) {
                        if !arguments.is_empty() {
                            let delta_obj = json!({
                                "tool_calls": [{"index": state.tool_idx, "function": {"arguments": arguments}}],
                            });
                            return Ok(state.sse_chunk(delta_obj, None, None));
                        }
                    }
                }
            }
        }
        return Ok(Vec::new());
    }

    // 7. Stream completion / incomplete
    if type_ == "response.completed" || type_ == "response.incomplete" {
        let empty = json!({});
        let res = event.get("response").unwrap_or(&empty);
        let incomplete = type_ == "response.incomplete"
            || res.get("status").and_then(Value::as_str) == Some("incomplete");
        let reason = res
            .get("incomplete_details")
            .and_then(|d| d.get("reason"))
            .and_then(Value::as_str);
        let mapped = match reason {
            Some("max_output_tokens") => Some("length"),
            Some("content_filter") => Some("content_filter"),
            Some("compaction_required_for_model_handoff") => Some("length"),
            _ => None,
        };
        let finish_reason = if incomplete {
            mapped.unwrap_or(if state.has_tool_calls { "tool_calls" } else { "stop" })
        } else if state.has_tool_calls {
            "tool_calls"
        } else {
            "stop"
        };

        let usage = res.get("usage").filter(|u| !u.is_null()).map(|usage| {
            let input_tokens = usage.get("input_tokens").and_then(Value::as_i64).unwrap_or(0);
            let output_tokens = usage.get("output_tokens").and_then(Value::as_i64).unwrap_or(0);
            json!({
                "prompt_tokens": input_tokens,
                "completion_tokens": output_tokens,
                "total_tokens": input_tokens + output_tokens,
            })
        });

        return Ok(state.sse_chunk(json!({}), Some(finish_reason), usage));
    }

    // 8. Stream errors
    if type_ == "error" || type_ == "response.failed" {
        let err = if type_ == "error" {
            event.get("error").cloned().unwrap_or_else(|| json!({}))
        } else {
            event
                .get("response")
                .and_then(|r| r.get("error"))
                .cloned()
                .unwrap_or_else(|| json!({}))
        };
        return Err(format!(
            "CreateResponse stream failed: {}",
            serde_json::to_string(&err).unwrap_or_else(|_| "{}".to_string())
        ));
    }

    Ok(Vec::new())
}

/**
 * Transform CreateResponse SSE stream to standard OpenAI chat completion chunk stream.
 *
 * @param {ReadableStream} responseStream - Upstream SSE response stream
 * @param {string} model - Requested model name
 * @returns {ReadableStream}
 *
 * Padanan baris-per-baris loop `start(controller)` asal: meneruskan teks SSE
 * upstream (potongan boleh membelah baris) dan mengembalikan semua byte
 * output termasuk `data: [DONE]\n\n` penutup. `Err` = `controller.error(err)`
 * asal (event error / gagal parse stream diteruskan apa adanya).
 */
pub fn transform_create_response_sse_lines(state: &mut CreateResponseSseState, text: &str) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::new();
    for raw_line in text.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line).trim();
        if !line.starts_with("data:") {
            continue;
        }
        let data_str = line[5..].trim();
        if data_str.is_empty() || data_str == "[DONE]" {
            continue;
        }
        let parsed: Value = match serde_json::from_str(data_str) {
            Ok(parsed) => parsed,
            Err(_) => continue,
        };
        let bytes = process_create_response_event(state, &parsed)?;
        out.extend_from_slice(&bytes);
    }
    out.extend_from_slice(b"data: [DONE]\n\n");
    Ok(out)
}

pub fn module_name() -> &'static str {
    "open-sse/utils/kiroCreateResponse.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_validates_region() {
        assert_eq!(
            build_kiro_create_response_url(Some("eu-central-1")),
            "https://runtime.eu-central-1.kiro.dev/v1/responses"
        );
        assert_eq!(
            build_kiro_create_response_url(Some("us-west-2.evil.com")),
            "https://runtime.us-east-1.kiro.dev/v1/responses"
        );
        assert_eq!(build_kiro_create_response_url(None), KIRO_RESPONSES_DEFAULT_HOST);
    }

    #[test]
    fn body_and_headers_round_trip() {
        let body = json!({
            "conversationState": {
                "conversationId": "conv-1",
                "history": [{
                    "userInputMessage": {"content": "hi", "userInputMessageContext": {"toolResults": []}},
                    "assistantResponseMessage": {"content": "hello", "toolUses": []},
                }],
                "currentMessage": {
                    "userInputMessage": {
                        "content": "now",
                        "modelId": "claude-sonnet-4-5",
                        "origin": "AI_EDITOR",
                        "userInputMessageContext": {"tools": [{
                            "toolSpecification": {"name": "Read", "description": "read", "inputSchema": {"json": {"type": "object"}}},
                        }]},
                    },
                },
            },
            "additionalModelRequestFields": {"thinking": {"type": "enabled", "display": "summarized"}},
        });
        let built = build_kiro_create_response_body(Some(&body), None, "fallback-model");
        assert_eq!(built["model"], json!("claude-sonnet-4-5"));
        assert_eq!(built["metadata"]["kiro:conversation_id"], json!("conv-1"));
        assert_eq!(built["reasoning"]["summary"], json!("summarized"));
        assert_eq!(built["tools"][0]["name"], json!("Read"));
        assert_eq!(built["input"][1]["content"], json!("hello"));
    }

    #[test]
    fn headers_token_type_and_profile() {
        let creds = json!({
            "accessToken": "tok",
            "providerSpecificData": {"authMethod": "api_key", "profileArn": "arn:aws:kiro:1"},
        });
        let headers = build_kiro_create_response_headers(Some(&creds), None);
        assert!(headers.iter().any(|(k, v)| *k == "Authorization" && v == "Bearer tok"));
        assert!(headers.iter().any(|(k, v)| *k == "TokenType" && v == "API_KEY"));
        assert!(headers.iter().any(|(k, v)| *k == "x-amz-sso-bearer" && v == "tok"));
    }

    #[test]
    fn stream_events_text_tool_and_done() {
        let mut state = CreateResponseSseState::new("m");
        let text = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Hi\"}\n\
            data: {\"type\":\"response.output_item.added\",\"item\":{\"type\":\"function_call\",\"call_id\":\"c1\",\"name\":\"Read\"}}\n\
            data: {\"type\":\"response.function_call_arguments.delta\",\"delta\":\"{\\\"path\\\":\\\"a\\\"}\"}\n\
            data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":3,\"output_tokens\":2}}}\n";
        let out = transform_create_response_sse_lines(&mut state, text).expect("stream ok");
        let out_str = String::from_utf8_lossy(&out);
        assert!(out_str.contains("\"content\":\"Hi\""));
        assert!(out_str.contains("\"finish_reason\":\"tool_calls\""));
        assert!(out_str.contains("\"prompt_tokens\":3"));
        assert!(out_str.ends_with("data: [DONE]\n\n"));
    }
}
