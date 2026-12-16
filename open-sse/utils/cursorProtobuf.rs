//! port dari 9router `open-sse/utils/cursorProtobuf.js` — 1:1.
//!
//! ponytail: dua batas bahasa yang dijaga eksplisit, bukan dibuat-buat:
//! 1. `zlib.gzipSync`/`gunzipSync` asal via crate `flate2` (ada di
//!    Cargo.toml): [`gzip`]/[`gunzip`]; helper [`inflate`]/[`inflate_raw`]
//!    memakai `flate2::read::ZlibDecoder`/`DeflateDecoder` untuk rantai
//!    fallback `decompressPayload` di executor cursor. [`wrap_connect_rpc_frame`]
//!    dengan `compress=true` memakai `gzip`; jalur tanpa kompresi (yang
//!    dipakai `generateCursorBody`/`generateToolResultBody` asal:
//!    `compress=false`) identik byte-per-byte. `parseConnectRPCFrame` asal
//!    menelan error gunzip dan tetap mengembalikan payload mentah —
//!    perilaku itu dipertahankan di [`parse_connect_rpc_frame`].
//! 2. `process.platform`/`process.arch`/`process.version`/`process.cwd()`
//!    asal pada `encodeMetadata` dipetakan ke `std::env::consts` + cwd
//!    lokal (nilai host yang sama); `uuidv4` memakai crate `uuid` yang
//!    sudah ada. `TextDecoder` lossy JS = `String::from_utf8_lossy`.
//!
//! `decodeVarint` JS memakai aritmetika 32-bit (`|`/`<<`); nilai tag/length
//! protobuf dalam batas buffer, jadi `u64` dengan overflow-check setara
//! untuk semua input valid. `encodeVarint` memakai `u64 >>>= 7` asal.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};

use serde_json::Value as JsonValue;
use uuid::Uuid;

/// `CURSOR_PROTOBUF_DEBUG` asal (`process.env.CURSOR_PROTOBUF_DEBUG === "1"`).
fn debug_enabled() -> bool {
    static VALUE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *VALUE.get_or_init(|| std::env::var("CURSOR_PROTOBUF_DEBUG").ok().as_deref() == Some("1"))
}

fn log(tag: &str, args: &str) {
    if debug_enabled() {
        println!("[PROTOBUF:{tag}] {args}");
    }
}

/// `PROTOBUF_SCHEMA_VERSION` asal.
pub const PROTOBUF_SCHEMA_VERSION: &str = "1.1.3";

// ==================== SCHEMAS ====================

/// `WIRE_TYPE` asal.
pub mod WIRE_TYPE {
    pub const VARINT: u64 = 0;
    pub const FIXED64: u64 = 1;
    pub const LEN: u64 = 2;
    pub const FIXED32: u64 = 5;
}

/// `ROLE` asal.
pub mod ROLE {
    pub const USER: u64 = 1;
    pub const ASSISTANT: u64 = 2;
}

/// `UNIFIED_MODE` asal.
pub mod UNIFIED_MODE {
    pub const CHAT: u64 = 1;
    pub const AGENT: u64 = 2;
}

/// `THINKING_LEVEL` asal.
pub mod THINKING_LEVEL {
    pub const UNSPECIFIED: u64 = 0;
    pub const MEDIUM: u64 = 1;
    pub const HIGH: u64 = 2;
}

/// `CLIENT_SIDE_TOOL_V2` asal.
pub mod CLIENT_SIDE_TOOL_V2 {
    pub const MCP: u64 = 19;
}

/// `CLIENT_SIDE_TOOL_V2_MCP` asal.
pub const CLIENT_SIDE_TOOL_V2_MCP: u64 = 19;

/// `FIELD` asal (nomor field protobuf).
pub mod FIELD {
    // StreamUnifiedChatRequestWithTools (top level)
    pub const REQUEST: u64 = 1;
    // StreamUnifiedChatRequest
    pub const MESSAGES: u64 = 1;
    pub const UNKNOWN_2: u64 = 2;
    pub const INSTRUCTION: u64 = 3;
    pub const UNKNOWN_4: u64 = 4;
    pub const MODEL: u64 = 5;
    pub const WEB_TOOL: u64 = 8;
    pub const UNKNOWN_13: u64 = 13;
    pub const CURSOR_SETTING: u64 = 15;
    pub const UNKNOWN_19: u64 = 19;
    pub const CONVERSATION_ID: u64 = 23;
    pub const METADATA: u64 = 26;
    pub const IS_AGENTIC: u64 = 27;
    pub const SUPPORTED_TOOLS: u64 = 29;
    pub const MESSAGE_IDS: u64 = 30;
    pub const MCP_TOOLS: u64 = 34;
    pub const LARGE_CONTEXT: u64 = 35;
    pub const UNKNOWN_38: u64 = 38;
    pub const UNIFIED_MODE: u64 = 46;
    pub const UNKNOWN_47: u64 = 47;
    pub const SHOULD_DISABLE_TOOLS: u64 = 48;
    pub const THINKING_LEVEL: u64 = 49;
    pub const UNKNOWN_51: u64 = 51;
    pub const UNKNOWN_53: u64 = 53;
    pub const UNIFIED_MODE_NAME: u64 = 54;
    // ConversationMessage
    pub const MSG_CONTENT: u64 = 1;
    pub const MSG_ROLE: u64 = 2;
    pub const MSG_ID: u64 = 13;
    pub const MSG_TOOL_RESULTS: u64 = 18;
    pub const MSG_IS_AGENTIC: u64 = 29;
    pub const MSG_SERVER_BUBBLE_ID: u64 = 32;
    pub const MSG_UNIFIED_MODE: u64 = 47;
    pub const MSG_SUPPORTED_TOOLS: u64 = 51;
    // ConversationMessage.ToolResult
    pub const TOOL_RESULT_CALL_ID: u64 = 1;
    pub const TOOL_RESULT_NAME: u64 = 2;
    pub const TOOL_RESULT_INDEX: u64 = 3;
    pub const TOOL_RESULT_RAW_ARGS: u64 = 5;
    pub const TOOL_RESULT_RESULT: u64 = 8;
    pub const TOOL_RESULT_TOOL_CALL: u64 = 11;
    pub const TOOL_RESULT_MODEL_CALL_ID: u64 = 12;
    // ClientSideToolV2Result (nested inside ToolResult.result)
    pub const CLIENT_RESULT_TOOL: u64 = 1;
    pub const CLIENT_RESULT_MCP_RESULT: u64 = 28;
    pub const CLIENT_RESULT_TOOL_CALL_ID: u64 = 35;
    pub const CLIENT_RESULT_MODEL_CALL_ID: u64 = 48;
    pub const CLIENT_RESULT_TOOL_INDEX: u64 = 49;
    // Aliases used by encodeClientSideToolV2Result
    pub const CV2R_TOOL: u64 = 1;
    pub const CV2R_MCP_RESULT: u64 = 28;
    pub const CV2R_CALL_ID: u64 = 35;
    pub const CV2R_MODEL_CALL_ID: u64 = 48;
    pub const CV2R_TOOL_INDEX: u64 = 49;
    // MCPResult (nested inside ClientSideToolV2Result.mcp_result)
    pub const MCP_RESULT_SELECTED_TOOL: u64 = 1;
    pub const MCP_RESULT_RESULT: u64 = 2;
    // Aliases used by encodeMcpResult
    pub const MCPR_SELECTED_TOOL: u64 = 1;
    pub const MCPR_RESULT: u64 = 2;
    // ClientSideToolV2Call (nested inside ToolResult.tool_call)
    pub const CLIENT_CALL_TOOL: u64 = 1;
    pub const CLIENT_CALL_MCP_PARAMS: u64 = 27;
    pub const CLIENT_CALL_TOOL_CALL_ID: u64 = 3;
    pub const CLIENT_CALL_NAME: u64 = 9;
    pub const CLIENT_CALL_RAW_ARGS: u64 = 10;
    pub const CLIENT_CALL_TOOL_INDEX: u64 = 48;
    pub const CLIENT_CALL_MODEL_CALL_ID: u64 = 49;
    // Aliases used by encodeClientSideToolV2Call
    pub const CV2C_TOOL: u64 = 1;
    pub const CV2C_MCP_PARAMS: u64 = 27;
    pub const CV2C_CALL_ID: u64 = 3;
    pub const CV2C_NAME: u64 = 9;
    pub const CV2C_RAW_ARGS: u64 = 10;
    pub const CV2C_TOOL_INDEX: u64 = 48;
    pub const CV2C_MODEL_CALL_ID: u64 = 49;
    // Model
    pub const MODEL_NAME: u64 = 1;
    pub const MODEL_EMPTY: u64 = 4;
    // Instruction
    pub const INSTRUCTION_TEXT: u64 = 1;
    // CursorSetting
    pub const SETTING_PATH: u64 = 1;
    pub const SETTING_UNKNOWN_3: u64 = 3;
    pub const SETTING_UNKNOWN_6: u64 = 6;
    pub const SETTING_UNKNOWN_8: u64 = 8;
    pub const SETTING_UNKNOWN_9: u64 = 9;
    // CursorSetting.Unknown6
    pub const SETTING6_FIELD_1: u64 = 1;
    pub const SETTING6_FIELD_2: u64 = 2;
    // Metadata
    pub const META_PLATFORM: u64 = 1;
    pub const META_ARCH: u64 = 2;
    pub const META_VERSION: u64 = 3;
    pub const META_CWD: u64 = 4;
    pub const META_TIMESTAMP: u64 = 5;
    // MessageId
    pub const MSGID_ID: u64 = 1;
    pub const MSGID_SUMMARY: u64 = 2;
    pub const MSGID_ROLE: u64 = 3;
    // MCPTool
    pub const MCP_TOOL_NAME: u64 = 1;
    pub const MCP_TOOL_DESC: u64 = 2;
    pub const MCP_TOOL_PARAMS: u64 = 3;
    pub const MCP_TOOL_SERVER: u64 = 4;
    // StreamUnifiedChatResponseWithTools (response)
    pub const TOOL_CALL: u64 = 1;
    pub const RESPONSE: u64 = 2;
    // ClientSideToolV2Call
    pub const TOOL_ID: u64 = 3;
    pub const TOOL_NAME: u64 = 9;
    pub const TOOL_RAW_ARGS: u64 = 10;
    pub const TOOL_IS_LAST: u64 = 11;
    pub const TOOL_IS_LAST_ALT: u64 = 15;
    pub const TOOL_MCP_PARAMS: u64 = 27;
    // MCPParams
    pub const MCP_TOOLS_LIST: u64 = 1;
    // MCPParams.Tool (nested)
    pub const MCP_NESTED_NAME: u64 = 1;
    pub const MCP_NESTED_PARAMS: u64 = 3;
    // StreamUnifiedChatResponse
    pub const RESPONSE_TEXT: u64 = 1;
    pub const THINKING: u64 = 25;
    // Thinking
    pub const THINKING_TEXT: u64 = 1;
}

/// Known response field numbers — used to detect unknown fields from protocol updates.
fn known_response_fields() -> HashSet<u64> {
    HashSet::from([
        FIELD::TOOL_CALL,
        FIELD::RESPONSE,
        FIELD::TOOL_ID,
        FIELD::TOOL_NAME,
        FIELD::TOOL_RAW_ARGS,
        FIELD::TOOL_IS_LAST,
        FIELD::TOOL_MCP_PARAMS,
        FIELD::RESPONSE_TEXT,
        FIELD::THINKING,
    ])
}

// ==================== PRIMITIVE ENCODING ====================

/// `encodeVarint(value)` asal.
pub fn encode_varint(mut value: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    while value >= 0x80 {
        bytes.push(((value & 0x7F) as u8) | 0x80);
        value >>= 7;
    }
    bytes.push((value & 0x7F) as u8);
    bytes
}

/// Nilai yang bisa di-encode field: string / bytes kosong — padanan cabang
/// `typeof value === "string" ? ... : value instanceof Uint8Array ? value :
/// Buffer.isBuffer(value) ? ... : new Uint8Array(0)` asal.
#[derive(Debug, Clone)]
pub enum FieldValue {
    Str(String),
    Bytes(Vec<u8>),
}

impl FieldValue {
    fn as_bytes(&self) -> Vec<u8> {
        match self {
            FieldValue::Str(s) => s.as_bytes().to_vec(),
            FieldValue::Bytes(b) => b.clone(),
        }
    }
}

impl From<&str> for FieldValue {
    fn from(value: &str) -> Self {
        FieldValue::Str(value.to_string())
    }
}

impl From<String> for FieldValue {
    fn from(value: String) -> Self {
        FieldValue::Str(value)
    }
}

impl From<Vec<u8>> for FieldValue {
    fn from(value: Vec<u8>) -> Self {
        FieldValue::Bytes(value)
    }
}

impl From<&[u8]> for FieldValue {
    fn from(value: &[u8]) -> Self {
        FieldValue::Bytes(value.to_vec())
    }
}

/// `encodeField(fieldNum, wireType, value)` asal.
pub fn encode_field(field_num: u64, wire_type: u64, value: &FieldValue) -> Vec<u8> {
    let tag = (field_num << 3) | wire_type;
    let tag_bytes = encode_varint(tag);

    if wire_type == WIRE_TYPE::VARINT {
        // value varint: hanya jalur numerik asli; FieldValue::Str/Bytes
        // tidak pernah diminta pada jalur ini di asal (selalu number).
        let numeric = match value {
            FieldValue::Str(s) => s.parse::<u64>().unwrap_or(0),
            FieldValue::Bytes(b) => b.first().copied().unwrap_or(0) as u64,
        };
        let value_bytes = encode_varint(numeric);
        return concat_arrays(&[&tag_bytes, &value_bytes]);
    }

    if wire_type == WIRE_TYPE::LEN {
        let data_bytes = value.as_bytes();
        let length_bytes = encode_varint(data_bytes.len() as u64);
        return concat_arrays(&[&tag_bytes, &length_bytes, &data_bytes]);
    }

    if wire_type == WIRE_TYPE::FIXED64 {
        let numeric = match value {
            FieldValue::Str(s) => s.parse::<f64>().unwrap_or(0.0),
            FieldValue::Bytes(b) => {
                if b.len() >= 8 {
                    f64::from_le_bytes(b[..8].try_into().unwrap_or([0; 8]))
                } else {
                    0.0
                }
            }
        };
        let buf = numeric.to_le_bytes();
        return concat_arrays(&[&tag_bytes, &buf]);
    }

    Vec::new()
}

/// `encodeField` dengan nilai varint numerik — jalur `WIRE_TYPE.VARINT` asal.
pub fn encode_field_varint(field_num: u64, wire_type: u64, value: u64) -> Vec<u8> {
    if wire_type == WIRE_TYPE::VARINT {
        let tag_bytes = encode_varint((field_num << 3) | wire_type);
        let value_bytes = encode_varint(value);
        return concat_arrays(&[&tag_bytes, &value_bytes]);
    }
    encode_field(field_num, wire_type, &FieldValue::Bytes(Vec::new()))
}

/// `encodeField` dengan nilai fixed64 double — jalur `WIRE_TYPE.FIXED64` asal.
pub fn encode_field_fixed64(field_num: u64, value: f64) -> Vec<u8> {
    let tag_bytes = encode_varint((field_num << 3) | WIRE_TYPE::FIXED64);
    let buf = value.to_le_bytes();
    concat_arrays(&[&tag_bytes, &buf])
}

fn concat_arrays(arrays: &[&[u8]]) -> Vec<u8> {
    let total_length: usize = arrays.iter().map(|arr| arr.len()).sum();
    let mut result = Vec::with_capacity(total_length);
    for arr in arrays {
        result.extend_from_slice(arr);
    }
    result
}

fn concat_vecs(parts: &[Vec<u8>]) -> Vec<u8> {
    let refs: Vec<&[u8]> = parts.iter().map(|p| p.as_slice()).collect();
    concat_arrays(&refs)
}

// ==================== MESSAGE ENCODING ====================

/**
 * Format tool name: "toolName" → "mcp_custom_toolName"
 * Also handles: "mcp__server__tool" → "mcp_server_tool"
 */
fn format_tool_name(name: Option<&str>) -> String {
    let base = match name {
        Some(s) if !s.is_empty() => s,
        _ => "tool",
    };

    if let Some(rest) = base.strip_prefix("mcp__") {
        if let Some(split_idx) = rest.find("__") {
            let server = if split_idx == 0 { "custom" } else { &rest[..split_idx] };
            let tool_name = {
                let tail = &rest[split_idx + 2..];
                if tail.is_empty() { "tool" } else { tail }
            };
            return format!("mcp_{server}_{tool_name}");
        }
        return format!("mcp_custom_{}", if rest.is_empty() { "tool" } else { rest });
    }

    if base.starts_with("mcp_") {
        return base.to_string();
    }
    format!("mcp_custom_{base}")
}

/**
 * Parse formatted tool name: "mcp_server_tool" → { serverName, selectedTool }
 */
fn parse_tool_name(formatted_name: Option<&str>) -> (String, String) {
    let Some(formatted_name) = formatted_name else {
        return ("custom".to_string(), "tool".to_string());
    };
    if !formatted_name.starts_with("mcp_") {
        return (
            "custom".to_string(),
            if formatted_name.is_empty() { "tool".to_string() } else { formatted_name.to_string() },
        );
    }

    let tail = &formatted_name["mcp_".len()..];
    let Some(split_idx) = tail.find('_') else {
        return (
            "custom".to_string(),
            if tail.is_empty() { "tool".to_string() } else { tail.to_string() },
        );
    };

    let server = &tail[..split_idx];
    let selected = &tail[split_idx + 1..];
    (
        if server.is_empty() { "custom".to_string() } else { server.to_string() },
        if selected.is_empty() { "tool".to_string() } else { selected.to_string() },
    )
}

/**
 * Parse tool_call_id into { toolCallId, modelCallId }
 * Cursor uses "\nmc_" delimiter for model_call_id
 */
fn parse_tool_id(id: &str) -> (String, Option<String>) {
    let delimiter = "\nmc_";
    if let Some(idx) = id.find(delimiter) {
        (
            id[..idx].to_string(),
            Some(id[idx + delimiter.len()..].to_string()),
        )
    } else {
        (id.to_string(), None)
    }
}

/**
 * Encode MCPResult proto: { selected_tool, result }
 */
fn encode_mcp_result(selected_tool: &str, result_content: &str) -> Vec<u8> {
    concat_arrays(&[
        &encode_field(FIELD::MCPR_SELECTED_TOOL, WIRE_TYPE::LEN, &FieldValue::from(selected_tool)),
        &encode_field(FIELD::MCPR_RESULT, WIRE_TYPE::LEN, &FieldValue::from(result_content)),
    ])
}

/**
 * Encode ClientSideToolV2Result proto: { tool, mcp_result, call_id, model_call_id, tool_index }
 * Represents the result of executing a tool
 */
fn encode_client_side_tool_v2_result(
    tool_call_id: &str,
    model_call_id: Option<&str>,
    selected_tool: &str,
    result_content: &str,
    tool_index: i64,
) -> Vec<u8> {
    let mut parts: Vec<Vec<u8>> = vec![
        encode_field_varint(FIELD::CV2R_TOOL, WIRE_TYPE::VARINT, CLIENT_SIDE_TOOL_V2_MCP),
        encode_field(
            FIELD::CV2R_MCP_RESULT,
            WIRE_TYPE::LEN,
            &FieldValue::Bytes(encode_mcp_result(selected_tool, result_content)),
        ),
        encode_field(FIELD::CV2R_CALL_ID, WIRE_TYPE::LEN, &FieldValue::from(tool_call_id)),
    ];
    if let Some(model_call_id) = model_call_id {
        if !model_call_id.is_empty() {
            parts.push(encode_field(
                FIELD::CV2R_MODEL_CALL_ID,
                WIRE_TYPE::LEN,
                &FieldValue::from(model_call_id),
            ));
        }
    }
    parts.push(encode_field_varint(
        FIELD::CV2R_TOOL_INDEX,
        WIRE_TYPE::VARINT,
        if tool_index > 0 { tool_index as u64 } else { 1 },
    ));
    concat_vecs(&parts)
}

/**
 * Encode MCPParams.Tool nested inside ClientSideToolV2Call
 */
fn encode_mcp_params_for_call(tool_name: &str, raw_args: &str, server_name: &str) -> Vec<u8> {
    let tool = concat_arrays(&[
        &encode_field(FIELD::MCP_TOOL_NAME, WIRE_TYPE::LEN, &FieldValue::from(tool_name)),
        &encode_field(FIELD::MCP_TOOL_PARAMS, WIRE_TYPE::LEN, &FieldValue::from(raw_args)),
        &encode_field(FIELD::MCP_TOOL_SERVER, WIRE_TYPE::LEN, &FieldValue::from(server_name)),
    ]);
    encode_field(FIELD::MCP_TOOLS_LIST, WIRE_TYPE::LEN, &FieldValue::Bytes(tool))
}

/**
 * Encode ClientSideToolV2Call proto: { tool, mcp_params, call_id, name, raw_args, tool_index, model_call_id }
 * Represents a tool call definition
 */
fn encode_client_side_tool_v2_call(
    tool_call_id: &str,
    tool_name: &str,
    selected_tool: &str,
    server_name: &str,
    raw_args: &str,
    model_call_id: Option<&str>,
    tool_index: i64,
) -> Vec<u8> {
    let mut parts: Vec<Vec<u8>> = vec![
        encode_field_varint(FIELD::CV2C_TOOL, WIRE_TYPE::VARINT, CLIENT_SIDE_TOOL_V2_MCP),
        encode_field(
            FIELD::CV2C_MCP_PARAMS,
            WIRE_TYPE::LEN,
            &FieldValue::Bytes(encode_mcp_params_for_call(selected_tool, raw_args, server_name)),
        ),
        encode_field(FIELD::CV2C_CALL_ID, WIRE_TYPE::LEN, &FieldValue::from(tool_call_id)),
        encode_field(FIELD::CV2C_NAME, WIRE_TYPE::LEN, &FieldValue::from(tool_name)),
        encode_field(FIELD::CV2C_RAW_ARGS, WIRE_TYPE::LEN, &FieldValue::from(raw_args)),
        encode_field_varint(
            FIELD::CV2C_TOOL_INDEX,
            WIRE_TYPE::VARINT,
            if tool_index > 0 { tool_index as u64 } else { 1 },
        ),
    ];
    if let Some(model_call_id) = model_call_id {
        if !model_call_id.is_empty() {
            parts.push(encode_field(
                FIELD::CV2C_MODEL_CALL_ID,
                WIRE_TYPE::LEN,
                &FieldValue::from(model_call_id),
            ));
        }
    }
    concat_vecs(&parts)
}

fn field_str<'a>(value: Option<&'a JsonValue>, keys: &[&str]) -> Option<&'a str> {
    let mut current = value?;
    for key in keys {
        current = current.get(*key)?;
    }
    current.as_str()
}

fn field_value<'a>(value: Option<&'a JsonValue>, keys: &[&str]) -> Option<&'a JsonValue> {
    let mut current = value?;
    for key in keys {
        current = current.get(*key)?;
    }
    Some(current)
}

/**
 * Encode ConversationMessage.ToolResult with full structure
 * Matches Cursor proto: tool_call_id, tool_name, tool_index, raw_args, result, tool_call
 */
pub fn encode_tool_result(tool_result: &JsonValue) -> Vec<u8> {
    let original_name = field_str(Some(tool_result), &["tool_name"])
        .or_else(|| field_str(Some(tool_result), &["name"]))
        .unwrap_or("");
    let tool_name = format_tool_name(if original_name.is_empty() { None } else { Some(original_name) });
    let raw_args = field_str(Some(tool_result), &["raw_args"]).unwrap_or("{}");
    let result_content = field_str(Some(tool_result), &["result_content"])
        .or_else(|| field_str(Some(tool_result), &["result"]))
        .unwrap_or("");
    let raw_call_id = field_str(Some(tool_result), &["tool_call_id"]).unwrap_or("");
    let (tool_call_id, model_call_id) = parse_tool_id(raw_call_id);
    let tool_index = tool_result
        .get("tool_index")
        .and_then(JsonValue::as_i64)
        .or_else(|| tool_result.get("index").and_then(JsonValue::as_i64))
        .unwrap_or(1);

    // Parse tool name to extract server and selected tool
    let (server_name, selected_tool) = parse_tool_name(Some(&tool_name));

    let mut parts: Vec<Vec<u8>> = vec![
        encode_field(FIELD::TOOL_RESULT_CALL_ID, WIRE_TYPE::LEN, &FieldValue::from(tool_call_id.as_str())),
        encode_field(FIELD::TOOL_RESULT_NAME, WIRE_TYPE::LEN, &FieldValue::from(tool_name.as_str())),
        encode_field_varint(
            FIELD::TOOL_RESULT_INDEX,
            WIRE_TYPE::VARINT,
            if tool_index > 0 { tool_index as u64 } else { 1 },
        ),
    ];
    if let Some(model_call_id) = &model_call_id {
        if !model_call_id.is_empty() {
            parts.push(encode_field(
                FIELD::TOOL_RESULT_MODEL_CALL_ID,
                WIRE_TYPE::LEN,
                &FieldValue::from(model_call_id.as_str()),
            ));
        }
    }
    parts.push(encode_field(
        FIELD::TOOL_RESULT_RAW_ARGS,
        WIRE_TYPE::LEN,
        &FieldValue::from(raw_args),
    ));
    parts.push(encode_field(
        FIELD::TOOL_RESULT_RESULT,
        WIRE_TYPE::LEN,
        &FieldValue::Bytes(encode_client_side_tool_v2_result(
            &tool_call_id,
            model_call_id.as_deref(),
            &selected_tool,
            result_content,
            tool_index,
        )),
    ));
    parts.push(encode_field(
        FIELD::TOOL_RESULT_TOOL_CALL,
        WIRE_TYPE::LEN,
        &FieldValue::Bytes(encode_client_side_tool_v2_call(
            &tool_call_id,
            &tool_name,
            &selected_tool,
            &server_name,
            raw_args,
            model_call_id.as_deref(),
            tool_index,
        )),
    ));
    concat_vecs(&parts)
}

/// `encodeMessage(content, role, messageId, chatModeEnum = null, isLast = false, hasTools = false, toolResults = [], serverBubbleId = null)` asal.
pub fn encode_message(
    content: &str,
    role: u64,
    message_id: &str,
    _chat_mode_enum: Option<u64>,
    is_last: bool,
    has_tools: bool,
    tool_results: &[JsonValue],
    server_bubble_id: Option<&str>,
) -> Vec<u8> {
    let has_tool_results = !tool_results.is_empty();
    let mut parts: Vec<Vec<u8>> = vec![
        encode_field(FIELD::MSG_CONTENT, WIRE_TYPE::LEN, &FieldValue::from(content)),
        encode_field_varint(FIELD::MSG_ROLE, WIRE_TYPE::VARINT, role),
        encode_field(FIELD::MSG_ID, WIRE_TYPE::LEN, &FieldValue::from(message_id)),
    ];
    // Only include server_bubble_id if explicitly provided (last assistant message only)
    if let Some(server_bubble_id) = server_bubble_id {
        if !server_bubble_id.is_empty() {
            parts.push(encode_field(
                FIELD::MSG_SERVER_BUBBLE_ID,
                WIRE_TYPE::LEN,
                &FieldValue::from(server_bubble_id),
            ));
        }
    }
    if has_tool_results {
        for tr in tool_results {
            parts.push(encode_field(
                FIELD::MSG_TOOL_RESULTS,
                WIRE_TYPE::LEN,
                &FieldValue::Bytes(encode_tool_result(tr)),
            ));
        }
    }
    parts.push(encode_field_varint(
        FIELD::MSG_IS_AGENTIC,
        WIRE_TYPE::VARINT,
        if has_tools { 1 } else { 0 },
    ));
    parts.push(encode_field_varint(
        FIELD::MSG_UNIFIED_MODE,
        WIRE_TYPE::VARINT,
        if has_tools { UNIFIED_MODE::AGENT } else { UNIFIED_MODE::CHAT },
    ));
    if is_last && has_tools {
        parts.push(encode_field(
            FIELD::MSG_SUPPORTED_TOOLS,
            WIRE_TYPE::LEN,
            &FieldValue::Bytes(encode_varint(1)),
        ));
    }
    concat_vecs(&parts)
}

/// `encodeInstruction(text)` asal.
pub fn encode_instruction(text: &str) -> Vec<u8> {
    if !text.is_empty() {
        encode_field(FIELD::INSTRUCTION_TEXT, WIRE_TYPE::LEN, &FieldValue::from(text))
    } else {
        Vec::new()
    }
}

/// `encodeModel(modelName)` asal.
pub fn encode_model(model_name: &str) -> Vec<u8> {
    concat_arrays(&[
        &encode_field(FIELD::MODEL_NAME, WIRE_TYPE::LEN, &FieldValue::from(model_name)),
        &encode_field(FIELD::MODEL_EMPTY, WIRE_TYPE::LEN, &FieldValue::Bytes(Vec::new())),
    ])
}

/// `encodeCursorSetting()` asal.
pub fn encode_cursor_setting() -> Vec<u8> {
    let unknown6 = concat_arrays(&[
        &encode_field(FIELD::SETTING6_FIELD_1, WIRE_TYPE::LEN, &FieldValue::Bytes(Vec::new())),
        &encode_field(FIELD::SETTING6_FIELD_2, WIRE_TYPE::LEN, &FieldValue::Bytes(Vec::new())),
    ]);

    concat_arrays(&[
        &encode_field(FIELD::SETTING_PATH, WIRE_TYPE::LEN, &FieldValue::from("cursor\\aisettings")),
        &encode_field(FIELD::SETTING_UNKNOWN_3, WIRE_TYPE::LEN, &FieldValue::Bytes(Vec::new())),
        &encode_field(FIELD::SETTING_UNKNOWN_6, WIRE_TYPE::LEN, &FieldValue::Bytes(unknown6)),
        &encode_field_varint(FIELD::SETTING_UNKNOWN_8, WIRE_TYPE::VARINT, 1),
        &encode_field_varint(FIELD::SETTING_UNKNOWN_9, WIRE_TYPE::VARINT, 1),
    ])
}

/// `encodeMetadata()` asal.
pub fn encode_metadata() -> Vec<u8> {
    let platform = std::env::consts::OS;
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        other => other,
    };
    let version = format!("rust-{}", env!("CARGO_PKG_VERSION"));
    let cwd = std::env::current_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| "/".to_string());
    let timestamp = {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let secs = now.as_secs() as i64;
        let days = secs.div_euclid(86_400);
        let tod = secs.rem_euclid(86_400);
        let z = days + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = (z - era * 146_097) as u64;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe as i64 + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let year = if m <= 2 { y + 1 } else { y };
        format!(
            "{year:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
            tod / 3600,
            (tod % 3600) / 60,
            tod % 60,
            now.subsec_millis()
        )
    };
    concat_arrays(&[
        &encode_field(FIELD::META_PLATFORM, WIRE_TYPE::LEN, &FieldValue::from(platform)),
        &encode_field(FIELD::META_ARCH, WIRE_TYPE::LEN, &FieldValue::from(arch)),
        &encode_field(FIELD::META_VERSION, WIRE_TYPE::LEN, &FieldValue::from(version.as_str())),
        &encode_field(FIELD::META_CWD, WIRE_TYPE::LEN, &FieldValue::from(cwd.as_str())),
        &encode_field(FIELD::META_TIMESTAMP, WIRE_TYPE::LEN, &FieldValue::from(timestamp.as_str())),
    ])
}

/// `encodeMessageId(messageId, role, summaryId = null)` asal.
pub fn encode_message_id(message_id: &str, role: u64, summary_id: Option<&str>) -> Vec<u8> {
    let mut parts: Vec<Vec<u8>> = vec![
        encode_field(FIELD::MSGID_ID, WIRE_TYPE::LEN, &FieldValue::from(message_id)),
    ];
    if let Some(summary_id) = summary_id {
        if !summary_id.is_empty() {
            parts.push(encode_field(
                FIELD::MSGID_SUMMARY,
                WIRE_TYPE::LEN,
                &FieldValue::from(summary_id),
            ));
        }
    }
    parts.push(encode_field_varint(FIELD::MSGID_ROLE, WIRE_TYPE::VARINT, role));
    concat_vecs(&parts)
}

/// `encodeMcpTool(tool)` asal.
pub fn encode_mcp_tool(tool: &JsonValue) -> Vec<u8> {
    let tool_name = field_str(Some(tool), &["function", "name"])
        .or_else(|| field_str(Some(tool), &["name"]))
        .unwrap_or("");
    let tool_desc = field_str(Some(tool), &["function", "description"])
        .or_else(|| field_str(Some(tool), &["description"]))
        .unwrap_or("");
    let input_schema = field_value(Some(tool), &["function", "parameters"])
        .or_else(|| tool.get("input_schema"))
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let schema_is_empty = matches!(&input_schema, JsonValue::Object(m) if m.is_empty())
        || matches!(&input_schema, JsonValue::Array(a) if a.is_empty());

    let mut parts: Vec<Vec<u8>> = Vec::new();
    if !tool_name.is_empty() {
        parts.push(encode_field(FIELD::MCP_TOOL_NAME, WIRE_TYPE::LEN, &FieldValue::from(tool_name)));
    }
    if !tool_desc.is_empty() {
        parts.push(encode_field(FIELD::MCP_TOOL_DESC, WIRE_TYPE::LEN, &FieldValue::from(tool_desc)));
    }
    if !schema_is_empty {
        let schema_text = serde_json::to_string(&input_schema).unwrap_or_default();
        parts.push(encode_field(
            FIELD::MCP_TOOL_PARAMS,
            WIRE_TYPE::LEN,
            &FieldValue::from(schema_text.as_str()),
        ));
    }
    parts.push(encode_field(FIELD::MCP_TOOL_SERVER, WIRE_TYPE::LEN, &FieldValue::from("custom")));
    concat_vecs(&parts)
}

// ==================== REQUEST BUILDING ====================

struct FormattedMessage {
    content: String,
    role: u64,
    message_id: String,
    is_last: bool,
    has_tools: bool,
    tool_results: Vec<JsonValue>,
}

/// `encodeRequest(messages, modelName, tools = [], reasoningEffort = null, forceAgentMode = false)` asal.
pub fn encode_request(
    messages: &[JsonValue],
    model_name: &str,
    tools: &[JsonValue],
    reasoning_effort: Option<&str>,
    force_agent_mode: bool,
) -> Vec<u8> {
    let has_tools = !tools.is_empty();
    let is_agentic = has_tools || force_agent_mode;
    let mut formatted_messages: Vec<FormattedMessage> = Vec::new();
    let mut message_ids: Vec<(String, u64)> = Vec::new();
    let mut normalized_messages: Vec<JsonValue> = Vec::new();

    // Guardrail: split mixed assistant payload into separate assistant messages
    // This prevents protobuf encoding errors when tool calls and results are in same message
    for (i, msg) in messages.iter().enumerate() {
        let has_tool_calls = msg
            .get("tool_calls")
            .and_then(JsonValue::as_array)
            .is_some_and(|a| !a.is_empty());
        let has_tool_results = msg
            .get("tool_results")
            .and_then(JsonValue::as_array)
            .is_some_and(|a| !a.is_empty());

        if msg.get("role").and_then(JsonValue::as_str) == Some("assistant") && has_tool_calls && has_tool_results {
            log(
                "ENCODE",
                &format!(
                    "normalizing mixed assistant tool payload at msg[{i}] (calls={}, results={})",
                    msg.get("tool_calls").and_then(JsonValue::as_array).map(|a| a.len()).unwrap_or(0),
                    msg.get("tool_results").and_then(JsonValue::as_array).map(|a| a.len()).unwrap_or(0)
                ),
            );

            // Keep assistant tool call message without embedded results
            let mut without_results = msg.clone();
            if let Some(obj) = without_results.as_object_mut() {
                obj.insert("tool_results".to_string(), JsonValue::Array(Vec::new()));
            }
            normalized_messages.push(without_results);

            // Avoid inserting duplicate assistant tool-result message if next one already matches
            let next_msg = messages.get(i + 1);
            let next_has_tool_results = next_msg.and_then(|m| m.get("role")).and_then(JsonValue::as_str) == Some("assistant")
                && next_msg
                    .and_then(|m| m.get("tool_results"))
                    .and_then(JsonValue::as_array)
                    .is_some_and(|a| !a.is_empty());
            let current_ids: HashSet<String> = msg
                .get("tool_results")
                .and_then(JsonValue::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|tr| tr.get("tool_call_id").and_then(JsonValue::as_str).map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let next_ids: HashSet<String> = next_msg
                .and_then(|m| m.get("tool_results"))
                .and_then(JsonValue::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|tr| tr.get("tool_call_id").and_then(JsonValue::as_str).map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let mut same_ids = !current_ids.is_empty() && current_ids.len() == next_ids.len();
            if same_ids {
                for id in &current_ids {
                    if !next_ids.contains(id) {
                        same_ids = false;
                        break;
                    }
                }
            }

            if !(next_has_tool_results && same_ids) {
                let tool_results = msg.get("tool_results").cloned().unwrap_or_else(|| JsonValue::Array(Vec::new()));
                normalized_messages.push(serde_json::json!({
                    "role": "assistant",
                    "content": "",
                    "tool_results": tool_results,
                }));
            }

            continue;
        }

        normalized_messages.push(msg.clone());
    }

    // Prepare messages
    for (i, msg) in normalized_messages.iter().enumerate() {
        let role = if msg.get("role").and_then(JsonValue::as_str) == Some("user") {
            ROLE::USER
        } else {
            ROLE::ASSISTANT
        };
        let msg_id = Uuid::new_v4().to_string();
        let is_last = i == normalized_messages.len() - 1;

        formatted_messages.push(FormattedMessage {
            content: msg.get("content").and_then(JsonValue::as_str).unwrap_or("").to_string(),
            role,
            message_id: msg_id.clone(),
            is_last,
            has_tools,
            tool_results: msg
                .get("tool_results")
                .and_then(JsonValue::as_array)
                .cloned()
                .unwrap_or_default(),
        });

        message_ids.push((msg_id, role));
    }

    // Map reasoning effort to thinking level
    let mut thinking_level = THINKING_LEVEL::UNSPECIFIED;
    if reasoning_effort == Some("medium") {
        thinking_level = THINKING_LEVEL::MEDIUM;
    } else if reasoning_effort == Some("high") {
        thinking_level = THINKING_LEVEL::HIGH;
    }

    // Build request
    let mut parts: Vec<Vec<u8>> = Vec::new();
    for fm in &formatted_messages {
        parts.push(encode_field(
            FIELD::MESSAGES,
            WIRE_TYPE::LEN,
            &FieldValue::Bytes(encode_message(
                &fm.content,
                fm.role,
                &fm.message_id,
                None,
                fm.is_last,
                fm.has_tools,
                &fm.tool_results,
                None,
            )),
        ));
    }

    // Static fields
    parts.push(encode_field_varint(FIELD::UNKNOWN_2, WIRE_TYPE::VARINT, 1));
    parts.push(encode_field(
        FIELD::INSTRUCTION,
        WIRE_TYPE::LEN,
        &FieldValue::Bytes(encode_instruction("")),
    ));
    parts.push(encode_field_varint(FIELD::UNKNOWN_4, WIRE_TYPE::VARINT, 1));
    parts.push(encode_field(
        FIELD::MODEL,
        WIRE_TYPE::LEN,
        &FieldValue::Bytes(encode_model(model_name)),
    ));
    parts.push(encode_field(FIELD::WEB_TOOL, WIRE_TYPE::LEN, &FieldValue::from("")));
    parts.push(encode_field_varint(FIELD::UNKNOWN_13, WIRE_TYPE::VARINT, 1));
    parts.push(encode_field(
        FIELD::CURSOR_SETTING,
        WIRE_TYPE::LEN,
        &FieldValue::Bytes(encode_cursor_setting()),
    ));
    parts.push(encode_field_varint(FIELD::UNKNOWN_19, WIRE_TYPE::VARINT, 1));
    parts.push(encode_field(
        FIELD::CONVERSATION_ID,
        WIRE_TYPE::LEN,
        &FieldValue::from(Uuid::new_v4().to_string().as_str()),
    ));
    parts.push(encode_field(
        FIELD::METADATA,
        WIRE_TYPE::LEN,
        &FieldValue::Bytes(encode_metadata()),
    ));

    // Tool-related fields
    parts.push(encode_field_varint(
        FIELD::IS_AGENTIC,
        WIRE_TYPE::VARINT,
        if is_agentic { 1 } else { 0 },
    ));
    if is_agentic {
        parts.push(encode_field(
            FIELD::SUPPORTED_TOOLS,
            WIRE_TYPE::LEN,
            &FieldValue::Bytes(encode_varint(1)),
        ));
    }

    // Message IDs
    for (message_id, role) in &message_ids {
        parts.push(encode_field(
            FIELD::MESSAGE_IDS,
            WIRE_TYPE::LEN,
            &FieldValue::Bytes(encode_message_id(message_id, *role, None)),
        ));
    }

    // MCP Tools
    if !tools.is_empty() {
        for tool in tools {
            parts.push(encode_field(
                FIELD::MCP_TOOLS,
                WIRE_TYPE::LEN,
                &FieldValue::Bytes(encode_mcp_tool(tool)),
            ));
        }
    }

    // Mode fields
    parts.push(encode_field_varint(FIELD::LARGE_CONTEXT, WIRE_TYPE::VARINT, 0));
    parts.push(encode_field_varint(FIELD::UNKNOWN_38, WIRE_TYPE::VARINT, 0));
    parts.push(encode_field_varint(
        FIELD::UNIFIED_MODE,
        WIRE_TYPE::VARINT,
        if is_agentic { UNIFIED_MODE::AGENT } else { UNIFIED_MODE::CHAT },
    ));
    parts.push(encode_field(FIELD::UNKNOWN_47, WIRE_TYPE::LEN, &FieldValue::from("")));
    parts.push(encode_field_varint(
        FIELD::SHOULD_DISABLE_TOOLS,
        WIRE_TYPE::VARINT,
        if is_agentic { 0 } else { 1 },
    ));
    parts.push(encode_field_varint(FIELD::THINKING_LEVEL, WIRE_TYPE::VARINT, thinking_level));
    parts.push(encode_field_varint(FIELD::UNKNOWN_51, WIRE_TYPE::VARINT, 0));
    parts.push(encode_field_varint(FIELD::UNKNOWN_53, WIRE_TYPE::VARINT, 1));
    parts.push(encode_field(
        FIELD::UNIFIED_MODE_NAME,
        WIRE_TYPE::LEN,
        &FieldValue::from(if is_agentic { "Agent" } else { "Ask" }),
    ));

    concat_vecs(&parts)
}

/// `buildChatRequest(messages, modelName, tools, reasoningEffort, forceAgentMode)` asal.
pub fn build_chat_request(
    messages: &[JsonValue],
    model_name: &str,
    tools: &[JsonValue],
    reasoning_effort: Option<&str>,
    force_agent_mode: bool,
) -> Vec<u8> {
    encode_field(
        FIELD::REQUEST,
        WIRE_TYPE::LEN,
        &FieldValue::Bytes(encode_request(messages, model_name, tools, reasoning_effort, force_agent_mode)),
    )
}

/**
 * Encode a tool result as ClientSideToolV2Result (field 2 of StreamUnifiedChatRequestWithTools)
 * This is sent as a SEPARATE request frame, not inside conversation messages.
 * Proto: StreamUnifiedChatRequestWithTools.client_side_tool_v2_result = 2
 */
pub fn build_tool_result_request(tool_result: &JsonValue) -> Vec<u8> {
    let raw_call_id = tool_result.get("tool_call_id").and_then(JsonValue::as_str).unwrap_or("");
    let (tool_call_id, model_call_id) = parse_tool_id(raw_call_id);
    let raw_name = tool_result.get("tool_name").and_then(JsonValue::as_str).unwrap_or("");
    let result_content = tool_result.get("result_content").and_then(JsonValue::as_str).unwrap_or("");

    // selected_tool = raw tool name (e.g. "Write", "Read") per cursor-api Rust source:
    // McpResult { selected_tool: tool_name, result } where tool_name is the mcpParams.tools[0].name
    // which is the name AFTER server prefix stripping (e.g. "custom_Write" -> name = "Write")
    // Actually cursor-api uses: name = tool_name.slice_unchecked(d+1..) → raw name without "custom_"
    // So selected_tool = raw tool name without any prefix
    let selected_tool = if let Some(stripped) = raw_name.strip_prefix("mcp_custom_") {
        stripped
    } else if let Some(stripped) = raw_name.strip_prefix("mcp_") {
        stripped
    } else {
        raw_name
    };

    // ClientSideToolV2Result per proto:
    //   field 1 (tool): varint = 19 (MCP)
    //   field 28 (mcp_result): LEN { field 1: selected_tool, field 2: result }
    //   field 35 (tool_call_id): string
    //   field 48 (model_call_id): string (optional)
    //   NO tool_index (None in Rust source: encode_tool_result sets tool_index: None)
    let mut parts: Vec<Vec<u8>> = vec![
        encode_field_varint(FIELD::CV2R_TOOL, WIRE_TYPE::VARINT, CLIENT_SIDE_TOOL_V2_MCP),
        encode_field(
            FIELD::CV2R_MCP_RESULT,
            WIRE_TYPE::LEN,
            &FieldValue::Bytes(encode_mcp_result(selected_tool, result_content)),
        ),
        encode_field(FIELD::CV2R_CALL_ID, WIRE_TYPE::LEN, &FieldValue::from(tool_call_id.as_str())),
    ];
    if let Some(model_call_id) = &model_call_id {
        if !model_call_id.is_empty() {
            parts.push(encode_field(
                FIELD::CV2R_MODEL_CALL_ID,
                WIRE_TYPE::LEN,
                &FieldValue::from(model_call_id.as_str()),
            ));
        }
    }
    let cv2_result = concat_vecs(&parts);

    // StreamUnifiedChatRequestWithTools: field 2 = client_side_tool_v2_result
    encode_field(2, WIRE_TYPE::LEN, &FieldValue::Bytes(cv2_result))
}

/// `wrapConnectRPCFrame(payload, compress = false)` asal (`zlib.gzipSync`).
pub fn wrap_connect_rpc_frame(payload: &[u8], compress: bool) -> Result<Vec<u8>, String> {
    let final_payload: Vec<u8>;
    let mut flags: u8 = 0x00;

    if compress {
        final_payload = gzip(payload).ok_or_else(|| "cursorProtobuf: gzip failed".to_string())?;
        flags = 0x01;
    } else {
        final_payload = payload.to_vec();
    }

    let len = final_payload.len();
    let mut frame = Vec::with_capacity(5 + len);
    frame.push(flags);
    frame.push(((len >> 24) & 0xFF) as u8);
    frame.push(((len >> 16) & 0xFF) as u8);
    frame.push(((len >> 8) & 0xFF) as u8);
    frame.push((len & 0xFF) as u8);
    frame.extend_from_slice(&final_payload);

    Ok(frame)
}

/// `zlib.gzipSync` asal via `flate2` (rust_backend).
pub fn gzip(payload: &[u8]) -> Option<Vec<u8>> {
    use std::io::Write;
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(payload).ok()?;
    enc.finish().ok()
}

/// `zlib.gunzipSync` asal via `flate2`. Gagal -> `None` (pemanggil
/// meneruskan `?` pada `Option` sehingga kegagalan gunzip menjadi `null`
/// persis catch asal di `cursorConnectTrailerError`).
pub fn gunzip(payload: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut dec = flate2::read::GzDecoder::new(payload);
    let mut out = Vec::new();
    dec.read_to_end(&mut out).ok()?;
    Some(out)
}

/// `zlib.inflateSync` asal via `flate2::read::ZlibDecoder`. Gagal -> `None`.
pub fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut dec = flate2::read::ZlibDecoder::new(data);
    let mut out = Vec::new();
    dec.read_to_end(&mut out).ok()?;
    Some(out)
}

/// `zlib.inflateRawSync` asal via `flate2::read::DeflateDecoder`. Gagal -> `None`.
pub fn inflate_raw(data: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut dec = flate2::read::DeflateDecoder::new(data);
    let mut out = Vec::new();
    dec.read_to_end(&mut out).ok()?;
    Some(out)
}

/// `generateCursorBody(messages, modelName, tools = [], reasoningEffort = null, forceAgentMode = false)` asal.
pub fn generate_cursor_body(
    messages: &[JsonValue],
    model_name: &str,
    tools: &[JsonValue],
    reasoning_effort: Option<&str>,
    force_agent_mode: bool,
) -> Vec<u8> {
    log(
        "BODY",
        &format!(
            "Generating: {} msgs, model={}, tools={}, reasoning={}, forceAgentMode={}",
            messages.len(),
            model_name,
            tools.len(),
            reasoning_effort.unwrap_or("none"),
            force_agent_mode
        ),
    );

    let protobuf = build_chat_request(messages, model_name, tools, reasoning_effort, force_agent_mode);
    let framed = wrap_connect_rpc_frame(&protobuf, false).unwrap_or_default(); // Cursor doesn't support compressed requests

    log(
        "BODY",
        &format!("Protobuf={}B, Framed={}B", protobuf.len(), framed.len()),
    );
    framed
}

/**
 * Generate a framed tool result body to send as a separate request frame.
 * Uses field 2 (client_side_tool_v2_result) of StreamUnifiedChatRequestWithTools.
 */
pub fn generate_tool_result_body(tool_result: &JsonValue) -> Vec<u8> {
    let protobuf = build_tool_result_request(tool_result);
    wrap_connect_rpc_frame(&protobuf, false).unwrap_or_default()
}

// ==================== PRIMITIVE DECODING ====================

/// `decodeVarint(buffer, offset)` asal: `[result, pos]`.
pub fn decode_varint(buffer: &[u8], offset: usize) -> (u64, usize) {
    let mut result: u64 = 0;
    let mut shift: u32 = 0;
    let mut pos = offset;

    while pos < buffer.len() {
        let b = buffer[pos];
        result |= ((b & 0x7F) as u64) << shift;
        pos += 1;
        if b & 0x80 == 0 {
            break;
        }
        shift += 7;
    }

    (result, pos)
}

/// Satu field ter-decode — padanan `{ wireType, value }` asal; `value` varint
/// disimpan sebagai `U64`, LEN/FIXED sebagai bytes mentah.
#[derive(Debug, Clone, PartialEq)]
pub enum DecodedValue {
    Varint(u64),
    Bytes(Vec<u8>),
    Null,
}

/// Hasil `parseConnectRPCFrame` asal.
#[derive(Debug, Clone)]
pub struct ConnectRpcFrame {
    pub flags: u8,
    pub length: usize,
    pub payload: Vec<u8>,
    pub consumed: usize,
}

/// `decodeField(buffer, offset)` asal: `[fieldNum, wireType, value, pos]`.
/// `field_num: None` = offset melewati akhir (return `[null, null, null, offset]` asal).
pub fn decode_field(buffer: &[u8], offset: usize) -> (Option<u64>, u64, DecodedValue, usize) {
    if offset >= buffer.len() {
        return (None, 0, DecodedValue::Null, offset);
    }

    let (tag, pos1) = decode_varint(buffer, offset);
    let field_num = tag >> 3;
    let wire_type = tag & 0x07;

    let mut pos = pos1;
    let value = if wire_type == WIRE_TYPE::VARINT {
        let (v, p) = decode_varint(buffer, pos);
        pos = p;
        DecodedValue::Varint(v)
    } else if wire_type == WIRE_TYPE::LEN {
        let (length, pos2) = decode_varint(buffer, pos);
        let end = (pos2 + length as usize).min(buffer.len());
        let slice = if pos2 <= buffer.len() { buffer[pos2..end].to_vec() } else { Vec::new() };
        pos = pos2 + length as usize;
        DecodedValue::Bytes(slice)
    } else if wire_type == WIRE_TYPE::FIXED64 {
        let end = (pos + 8).min(buffer.len());
        let slice = if pos <= buffer.len() { buffer[pos..end].to_vec() } else { Vec::new() };
        pos += 8;
        DecodedValue::Bytes(slice)
    } else if wire_type == WIRE_TYPE::FIXED32 {
        let end = (pos + 4).min(buffer.len());
        let slice = if pos <= buffer.len() { buffer[pos..end].to_vec() } else { Vec::new() };
        pos += 4;
        DecodedValue::Bytes(slice)
    } else {
        DecodedValue::Null
    };

    (Some(field_num), wire_type, value, pos)
}

/// `decodeMessage(data)` asal: `Map<fieldNum, [{ wireType, value }]>`.
pub fn decode_message(data: &[u8]) -> HashMap<u64, Vec<(u64, DecodedValue)>> {
    let mut fields: HashMap<u64, Vec<(u64, DecodedValue)>> = HashMap::new();
    let mut pos = 0usize;

    while pos < data.len() {
        let (field_num, wire_type, value, new_pos) = decode_field(data, pos);
        let Some(field_num) = field_num else {
            break;
        };

        fields.entry(field_num).or_default().push((wire_type, value));
        pos = new_pos;
    }

    fields
}

// ==================== RESPONSE PARSING ====================

/// `parseConnectRPCFrame(buffer)` asal.
pub fn parse_connect_rpc_frame(buffer: &[u8]) -> Option<ConnectRpcFrame> {
    if buffer.len() < 5 {
        return None;
    }

    let flags = buffer[0];
    let length = ((buffer[1] as usize) << 24)
        | ((buffer[2] as usize) << 16)
        | ((buffer[3] as usize) << 8)
        | buffer[4] as usize;

    if buffer.len() < 5 + length {
        return None;
    }

    let mut payload = buffer[5..5 + length].to_vec();

    // Decompress if gzip
    if flags == 0x01 {
        match gunzip(&payload) {
            Some(decompressed) => payload = decompressed,
            None => {
                // asal: catch menelan error dan payload mentah dipertahankan.
                log("PARSE", "Decompression failed");
            }
        }
    }

    Some(ConnectRpcFrame {
        flags,
        length,
        payload,
        consumed: 5 + length,
    })
}

fn field_bytes<'a>(
    fields: &'a HashMap<u64, Vec<(u64, DecodedValue)>>,
    field: u64,
) -> Option<&'a [u8]> {
    fields.get(&field).and_then(|entries| entries.first()).and_then(|(_, value)| match value {
        DecodedValue::Bytes(bytes) => Some(bytes.as_slice()),
        _ => None,
    })
}

fn field_varint(
    fields: &HashMap<u64, Vec<(u64, DecodedValue)>>,
    field: u64,
) -> Option<u64> {
    fields.get(&field).and_then(|entries| entries.first()).and_then(|(_, value)| match value {
        DecodedValue::Varint(v) => Some(*v),
        _ => None,
    })
}

fn decode_lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).to_string()
}

/// Hasil `extractTextFromResponse` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct ExtractedText {
    pub text: Option<String>,
    pub error: Option<String>,
    pub tool_call: Option<JsonValue>,
    pub thinking: Option<String>,
    pub raw: Option<String>,
    pub decode_error: Option<String>,
}

fn extract_tool_call(tool_call_data: &[u8]) -> Option<JsonValue> {
    let tool_call = decode_message(tool_call_data);
    let mut tool_call_id = String::new();
    let mut tool_name = String::new();
    let mut raw_args = String::new();
    let mut is_last = false;

    // Extract tool call ID
    if let Some(bytes) = field_bytes(&tool_call, FIELD::TOOL_ID) {
        let full_id = decode_lossy(bytes);
        tool_call_id = full_id.split('\n').next().unwrap_or("").to_string(); // Cursor returns multi-line ID, take first line
    }

    // Extract tool name
    if let Some(bytes) = field_bytes(&tool_call, FIELD::TOOL_NAME) {
        tool_name = decode_lossy(bytes);
    }

    // Extract is_last flag
    if let Some(value) = field_varint(&tool_call, FIELD::TOOL_IS_LAST) {
        is_last = value != 0;
    }

    // Extract MCP params - nested real tool info
    if let Some(mcp_bytes) = field_bytes(&tool_call, FIELD::TOOL_MCP_PARAMS) {
        let mcp_params = decode_message(mcp_bytes);

        if let Some(tool_bytes) = field_bytes(&mcp_params, FIELD::MCP_TOOLS_LIST) {
            let tool = decode_message(tool_bytes);

            if let Some(bytes) = field_bytes(&tool, FIELD::MCP_NESTED_NAME) {
                tool_name = decode_lossy(bytes);
            }

            if let Some(bytes) = field_bytes(&tool, FIELD::MCP_NESTED_PARAMS) {
                raw_args = decode_lossy(bytes);
            }
        }
    }

    // Fallback to raw_args
    if raw_args.is_empty() {
        if let Some(bytes) = field_bytes(&tool_call, FIELD::TOOL_RAW_ARGS) {
            raw_args = decode_lossy(bytes);
        }
    }

    if !tool_call_id.is_empty() && !tool_name.is_empty() {
        return Some(serde_json::json!({
            "id": tool_call_id,
            "type": "function",
            "function": {
                "name": tool_name,
                "arguments": if raw_args.is_empty() { "{}".to_string() } else { raw_args },
            },
            "isLast": is_last,
        }));
    }

    None
}

fn extract_text_and_thinking(response_data: &[u8]) -> (Option<String>, Option<String>) {
    let nested = decode_message(response_data);
    let mut text: Option<String> = None;
    let mut thinking: Option<String> = None;

    // Extract text
    if let Some(bytes) = field_bytes(&nested, FIELD::RESPONSE_TEXT) {
        text = Some(decode_lossy(bytes));
    }

    // Extract thinking
    if let Some(thinking_bytes) = field_bytes(&nested, FIELD::THINKING) {
        let thinking_msg = decode_message(thinking_bytes);
        if let Some(bytes) = field_bytes(&thinking_msg, FIELD::THINKING_TEXT) {
            thinking = Some(decode_lossy(bytes));
        }
    }

    (text, thinking)
}

/// `extractTextFromResponse(payload)` asal.
pub fn extract_text_from_response(payload: &[u8]) -> ExtractedText {
    let fields = decode_message(payload);

    // Warn about unknown field numbers — may indicate a Cursor protocol update
    let known = known_response_fields();
    for field_num in fields.keys() {
        if !known.contains(field_num) {
            log(
                "SCHEMA",
                &format!(
                    "Unknown response field #{field_num} detected. Schema v{PROTOBUF_SCHEMA_VERSION} may be outdated."
                ),
            );
        }
    }

    // Field 1: ClientSideToolV2Call
    if let Some(bytes) = field_bytes(&fields, FIELD::TOOL_CALL) {
        if let Some(tool_call) = extract_tool_call(bytes) {
            let name = tool_call
                .get("function")
                .and_then(|f| f.get("name"))
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string();
            log("EXTRACT", &format!("Tool call: {name}"));
            return ExtractedText {
                text: None,
                error: None,
                tool_call: Some(tool_call),
                thinking: None,
                raw: None,
                decode_error: None,
            };
        }
    }

    // Field 2: StreamUnifiedChatResponse
    if let Some(bytes) = field_bytes(&fields, FIELD::RESPONSE) {
        let (text, thinking) = extract_text_and_thinking(bytes);

        if text.is_some() || thinking.is_some() {
            return ExtractedText {
                text,
                error: None,
                tool_call: None,
                thinking,
                raw: None,
                decode_error: None,
            };
        }
    }

    ExtractedText {
        text: None,
        error: None,
        tool_call: None,
        thinking: None,
        raw: None,
        decode_error: None,
    }
}

// ==================== AGENT SERVICE (google.protobuf.Value + MCP) ====================

/// `PB_VALUE` asal.
pub mod PB_VALUE {
    pub const NULL: u64 = 1;
    pub const NUMBER: u64 = 2;
    pub const STRING: u64 = 3;
    pub const BOOL: u64 = 4;
    pub const STRUCT: u64 = 5;
    pub const LIST: u64 = 6;
}

/// `PB_STRUCT_FIELDS` asal.
pub const PB_STRUCT_FIELDS: u64 = 1;
/// `PB_MAP_KEY` asal.
pub const PB_MAP_KEY: u64 = 1;
/// `PB_MAP_VALUE` asal.
pub const PB_MAP_VALUE: u64 = 2;
/// `PB_LIST_VALUES` asal.
pub const PB_LIST_VALUES: u64 = 1;

/// `MTD_NAME` asal.
pub const MTD_NAME: u64 = 1;
/// `MTD_DESCRIPTION` asal.
pub const MTD_DESCRIPTION: u64 = 2;
/// `MTD_INPUT_SCHEMA` asal.
pub const MTD_INPUT_SCHEMA: u64 = 3;
/// `MTD_PROVIDER` asal.
pub const MTD_PROVIDER: u64 = 4;
/// `MTD_TOOL_NAME` asal.
pub const MTD_TOOL_NAME: u64 = 5;

/// `MCP_TOOLS_TOOL` asal.
pub const MCP_TOOLS_TOOL: u64 = 1;

/// `MCP_ARGS_NAME` asal.
pub const MCP_ARGS_NAME: u64 = 1;
/// `MCP_ARGS_ENTRY` asal.
pub const MCP_ARGS_ENTRY: u64 = 2;
/// `MCP_ARGS_CALL_ID` asal.
pub const MCP_ARGS_CALL_ID: u64 = 3;
/// `MCP_ARGS_TOOL_NAME` asal.
pub const MCP_ARGS_TOOL_NAME: u64 = 5;

/// `MCR_SUCCESS` asal.
pub const MCR_SUCCESS: u64 = 1;
/// `MCR_ERROR` asal.
pub const MCR_ERROR: u64 = 2;
/// `MCR_TOOL_NOT_FOUND` asal.
pub const MCR_TOOL_NOT_FOUND: u64 = 5;
/// `MCS_CONTENT` asal.
pub const MCS_CONTENT: u64 = 1;
/// `MCS_IS_ERROR` asal.
pub const MCS_IS_ERROR: u64 = 2;
/// `MCC_TEXT` asal.
pub const MCC_TEXT: u64 = 1;
/// `MCC_IMAGE` asal.
pub const MCC_IMAGE: u64 = 2;
/// `MTC_TEXT` asal.
pub const MTC_TEXT: u64 = 1;
/// `MIC_DATA` asal.
pub const MIC_DATA: u64 = 1;
/// `MIC_MIME` asal.
pub const MIC_MIME: u64 = 2;
/// `MER_MESSAGE` asal.
pub const MER_MESSAGE: u64 = 1;
/// `TNF_NAME` asal.
pub const TNF_NAME: u64 = 1;

fn as_bytes(value: Option<&DecodedValue>) -> Vec<u8> {
    match value {
        None => Vec::new(),
        Some(DecodedValue::Bytes(bytes)) => bytes.clone(),
        Some(DecodedValue::Varint(v)) => v.to_le_bytes().to_vec(),
        Some(DecodedValue::Null) => Vec::new(),
    }
}

/**
 * Encode a JS value as google.protobuf.Value (oneof body, no outer tag).
 */
pub fn encode_agent_value(value: &JsonValue) -> Vec<u8> {
    match value {
        JsonValue::Null => encode_field_varint(PB_VALUE::NULL, WIRE_TYPE::VARINT, 0),
        JsonValue::Bool(b) => encode_field_varint(PB_VALUE::BOOL, WIRE_TYPE::VARINT, if *b { 1 } else { 0 }),
        JsonValue::Number(n) => {
            encode_field_fixed64(PB_VALUE::NUMBER, n.as_f64().unwrap_or(0.0))
        }
        JsonValue::String(s) => encode_field(PB_VALUE::STRING, WIRE_TYPE::LEN, &FieldValue::from(s.as_str())),
        JsonValue::Array(items) => {
            let encoded: Vec<Vec<u8>> = items
                .iter()
                .map(|item| encode_field(PB_LIST_VALUES, WIRE_TYPE::LEN, &FieldValue::Bytes(encode_agent_value(item))))
                .collect();
            encode_field(PB_VALUE::LIST, WIRE_TYPE::LEN, &FieldValue::Bytes(concat_vecs(&encoded)))
        }
        JsonValue::Object(map) => {
            let entries: Vec<Vec<u8>> = map
                .iter()
                .map(|(key, val)| {
                    encode_field(
                        PB_STRUCT_FIELDS,
                        WIRE_TYPE::LEN,
                        &FieldValue::Bytes(concat_arrays(&[
                            &encode_field(PB_MAP_KEY, WIRE_TYPE::LEN, &FieldValue::from(key.as_str())),
                            &encode_field(PB_MAP_VALUE, WIRE_TYPE::LEN, &FieldValue::Bytes(encode_agent_value(val))),
                        ])),
                    )
                })
                .collect();
            encode_field(PB_VALUE::STRUCT, WIRE_TYPE::LEN, &FieldValue::Bytes(concat_vecs(&entries)))
        }
    }
}

/**
 * Decode google.protobuf.Value bytes back to a JS value.
 */
pub fn decode_agent_value(bytes: &[u8]) -> JsonValue {
    let fields = decode_message(bytes);
    if fields.contains_key(&PB_VALUE::NULL) {
        return JsonValue::Null;
    }
    if let Some(v) = field_varint(&fields, PB_VALUE::BOOL) {
        return JsonValue::Bool(v != 0);
    }
    if let Some(bytes) = field_bytes(&fields, PB_VALUE::NUMBER) {
        let mut buf = [0u8; 8];
        buf[..bytes.len().min(8)].copy_from_slice(&bytes[..bytes.len().min(8)]);
        return serde_json::json!(f64::from_le_bytes(buf));
    }
    if let Some(bytes) = field_bytes(&fields, PB_VALUE::STRING) {
        return JsonValue::String(decode_lossy(bytes));
    }
    if let Some(struct_bytes) = field_bytes(&fields, PB_VALUE::STRUCT) {
        let mut result = serde_json::Map::new();
        let struct_fields = decode_message(struct_bytes);
        if let Some(entries) = struct_fields.get(&PB_STRUCT_FIELDS) {
            for (_, entry_value) in entries {
                let entry_bytes = as_bytes(Some(entry_value));
                let pair = decode_message(&entry_bytes);
                let key_bytes: Vec<u8> = pair
                    .get(&PB_MAP_KEY)
                    .and_then(|e| e.first())
                    .map(|(_, v)| as_bytes(Some(v)))
                    .unwrap_or_default();
                let key = decode_lossy(&key_bytes);
                if !key.is_empty() {
                    let value_bytes: Vec<u8> = pair
                        .get(&PB_MAP_VALUE)
                        .and_then(|e| e.first())
                        .map(|(_, v)| as_bytes(Some(v)))
                        .unwrap_or_default();
                    result.insert(key, decode_agent_value(&value_bytes));
                }
            }
        }
        return JsonValue::Object(result);
    }
    if let Some(list_bytes) = field_bytes(&fields, PB_VALUE::LIST) {
        let list_fields = decode_message(list_bytes);
        let items = list_fields
            .get(&PB_LIST_VALUES)
            .map(|entries| {
                entries
                    .iter()
                    .map(|(_, v)| decode_agent_value(&as_bytes(Some(v))))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        return JsonValue::Array(items);
    }
    JsonValue::Null
}

fn tool_name_and_schema(tool: &JsonValue) -> (String, String, JsonValue) {
    let fn_obj = tool.get("function").filter(|f| f.is_object());
    let source = fn_obj.unwrap_or(tool);
    let name = source
        .get("name")
        .and_then(JsonValue::as_str)
        .or_else(|| tool.get("name").and_then(JsonValue::as_str))
        .unwrap_or("")
        .to_string();
    let description = source
        .get("description")
        .and_then(JsonValue::as_str)
        .or_else(|| tool.get("description").and_then(JsonValue::as_str))
        .unwrap_or("")
        .to_string();
    let schema = source
        .get("parameters")
        .or_else(|| tool.get("parameters"))
        .or_else(|| tool.get("inputSchema"))
        .or_else(|| tool.get("input_schema"))
        .filter(|v| !v.is_null())
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    (name, description, schema)
}

/**
 * Encode agent.v1.McpToolDefinition body (name, description, Value schema, provider, tool_name).
 */
pub fn encode_mcp_tool_definition(tool: &JsonValue) -> Vec<u8> {
    let (name, description, schema) = tool_name_and_schema(tool);
    concat_arrays(&[
        &encode_field(MTD_NAME, WIRE_TYPE::LEN, &FieldValue::from(name.as_str())),
        &encode_field(MTD_DESCRIPTION, WIRE_TYPE::LEN, &FieldValue::from(description.as_str())),
        &encode_field(
            MTD_INPUT_SCHEMA,
            WIRE_TYPE::LEN,
            &FieldValue::Bytes(encode_agent_value(&schema)),
        ),
        &encode_field(MTD_PROVIDER, WIRE_TYPE::LEN, &FieldValue::from("9router")),
        &encode_field(MTD_TOOL_NAME, WIRE_TYPE::LEN, &FieldValue::from(name.as_str())),
    ])
}

/**
 * Encode AgentRunRequest.mcp_tools: repeated McpToolDefinition under field 1.
 */
pub fn encode_mcp_tools(tools: &[JsonValue]) -> Vec<u8> {
    if tools.is_empty() {
        return Vec::new();
    }
    let parts: Vec<Vec<u8>> = tools
        .iter()
        .map(|tool| encode_field(MCP_TOOLS_TOOL, WIRE_TYPE::LEN, &FieldValue::Bytes(encode_mcp_tool_definition(tool))))
        .collect();
    concat_vecs(&parts)
}

/// Hasil `decodeMcpArgs` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct McpArgs {
    pub name: String,
    pub tool_call_id: String,
    pub tool_name: String,
    pub args: JsonValue,
}

/**
 * Decode agent.v1.McpArgs (name, typed args map, toolCallId, toolName).
 */
pub fn decode_mcp_args(bytes: &[u8]) -> McpArgs {
    let msg = decode_message(bytes);
    let mut args = serde_json::Map::new();
    if let Some(entries) = msg.get(&MCP_ARGS_ENTRY) {
        for (_, entry_value) in entries {
            let entry_bytes = as_bytes(Some(entry_value));
            let pair = decode_message(&entry_bytes);
            let key_bytes: Vec<u8> = pair
                .get(&PB_MAP_KEY)
                .and_then(|e| e.first())
                .map(|(_, v)| as_bytes(Some(v)))
                .unwrap_or_default();
            let key = decode_lossy(&key_bytes);
            if !key.is_empty() {
                let value_bytes: Vec<u8> = pair
                    .get(&PB_MAP_VALUE)
                    .and_then(|e| e.first())
                    .map(|(_, v)| as_bytes(Some(v)))
                    .unwrap_or_default();
                args.insert(key, decode_agent_value(&value_bytes));
            }
        }
    }
    let read = |field: u64| -> String {
        let bytes: Vec<u8> = msg
            .get(&field)
            .and_then(|entries| entries.first())
            .map(|(_, v)| as_bytes(Some(v)))
            .unwrap_or_default();
        decode_lossy(&bytes)
    };
    McpArgs {
        name: read(MCP_ARGS_NAME),
        tool_call_id: read(MCP_ARGS_CALL_ID),
        tool_name: read(MCP_ARGS_TOOL_NAME),
        args: JsonValue::Object(args),
    }
}

fn encode_mcp_text_item(text: &str) -> Vec<u8> {
    encode_field(
        MCS_CONTENT,
        WIRE_TYPE::LEN,
        &FieldValue::Bytes(encode_field(
            MCC_TEXT,
            WIRE_TYPE::LEN,
            &FieldValue::Bytes(encode_field(MTC_TEXT, WIRE_TYPE::LEN, &FieldValue::from(text))),
        )),
    )
}

fn encode_mcp_image_item(data: &[u8], mime_type: &str) -> Vec<u8> {
    encode_field(
        MCS_CONTENT,
        WIRE_TYPE::LEN,
        &FieldValue::Bytes(encode_field(
            MCC_IMAGE,
            WIRE_TYPE::LEN,
            &FieldValue::Bytes(concat_arrays(&[
                &encode_field(MIC_DATA, WIRE_TYPE::LEN, &FieldValue::Bytes(data.to_vec())),
                &encode_field(MIC_MIME, WIRE_TYPE::LEN, &FieldValue::from(mime_type)),
            ])),
        )),
    )
}

/// Opsi `encodeMcpResultSuccess({ textItems, imageItems, isError })` asal.
#[derive(Debug, Default)]
pub struct McpResultSuccessOptions {
    pub text_items: Vec<String>,
    pub image_items: Vec<(Vec<u8>, String)>,
    pub is_error: bool,
}

/// `encodeMcpResultSuccess({ textItems = [], imageItems = [], isError = false } = {})` asal.
pub fn encode_mcp_result_success(options: &McpResultSuccessOptions) -> Vec<u8> {
    let mut parts: Vec<Vec<u8>> = Vec::new();
    for text in &options.text_items {
        parts.push(encode_mcp_text_item(text));
    }
    for (data, mime) in &options.image_items {
        parts.push(encode_mcp_image_item(data, mime));
    }
    parts.push(encode_field_varint(
        MCS_IS_ERROR,
        WIRE_TYPE::VARINT,
        if options.is_error { 1 } else { 0 },
    ));
    let success = concat_vecs(&parts);
    encode_field(MCR_SUCCESS, WIRE_TYPE::LEN, &FieldValue::Bytes(success))
}

/// `encodeMcpResultError(message)` asal.
pub fn encode_mcp_result_error(message: &str) -> Vec<u8> {
    encode_field(
        MCR_ERROR,
        WIRE_TYPE::LEN,
        &FieldValue::Bytes(encode_field(MER_MESSAGE, WIRE_TYPE::LEN, &FieldValue::from(message))),
    )
}

/// `encodeMcpResultToolNotFound(name)` asal.
pub fn encode_mcp_result_tool_not_found(name: &str) -> Vec<u8> {
    encode_field(
        MCR_TOOL_NOT_FOUND,
        WIRE_TYPE::LEN,
        &FieldValue::Bytes(encode_field(TNF_NAME, WIRE_TYPE::LEN, &FieldValue::from(name))),
    )
}

pub fn module_name() -> &'static str {
    "open-sse/utils/cursorProtobuf.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varint_round_trip_and_field_layout() {
        assert_eq!(encode_varint(0), vec![0]);
        assert_eq!(encode_varint(300), vec![0xAC, 0x02]);
        assert_eq!(decode_varint(&[0xAC, 0x02], 0), (300, 2));
        let field = encode_field_varint(1, WIRE_TYPE::VARINT, 1);
        assert_eq!(field, vec![0x08, 0x01]);
        let len_field = encode_field(FIELD::MSG_CONTENT, WIRE_TYPE::LEN, &FieldValue::from("hi"));
        assert_eq!(len_field, vec![0x0A, 0x02, b'h', b'i']);
    }

    #[test]
    fn chat_body_and_frame_shape() {
        let messages = vec![serde_json::json!({"role": "user", "content": "hello"})];
        let body = generate_cursor_body(&messages, "gpt-5", &[], None, false);
        assert_eq!(body[0], 0x00); // CONNECT flags: uncompressed
        let length = u32::from_be_bytes([body[1], body[2], body[3], body[4]]) as usize;
        assert_eq!(length, body.len() - 5);
        let parsed = parse_connect_rpc_frame(&body).expect("frame");
        assert_eq!(parsed.consumed, body.len());
        assert!(!parsed.payload.is_empty());
    }

    #[test]
    fn agent_value_round_trip() {
        // JS number 1 dan 1.0 identik; protobuf double selalu 1.0 di Rust.
        let value = serde_json::json!({"a": [1.0, "x", true], "b": {"c": 2.5}});
        let encoded = encode_agent_value(&value);
        assert_eq!(decode_agent_value(&encoded), value);
        assert_eq!(decode_agent_value(&encode_agent_value(&JsonValue::Null)), JsonValue::Null);
    }

    #[test]
    fn response_text_extraction_and_mcp_args() {
        // Build a response: field 2 { field 1: "answer" }.
        let inner = encode_field(FIELD::RESPONSE_TEXT, WIRE_TYPE::LEN, &FieldValue::from("answer"));
        let payload = encode_field(FIELD::RESPONSE, WIRE_TYPE::LEN, &FieldValue::Bytes(inner));
        let extracted = extract_text_from_response(&payload);
        assert_eq!(extracted.text.as_deref(), Some("answer"));

        // decodeMcpArgs round-trip via manual encode.
        let args_bytes = concat_arrays(&[
            &encode_field(MCP_ARGS_NAME, WIRE_TYPE::LEN, &FieldValue::from("call")),
            &encode_field(MCP_ARGS_CALL_ID, WIRE_TYPE::LEN, &FieldValue::from("id-1")),
            &encode_field(MCP_ARGS_TOOL_NAME, WIRE_TYPE::LEN, &FieldValue::from("Read")),
            &encode_field(
                MCP_ARGS_ENTRY,
                WIRE_TYPE::LEN,
                &FieldValue::Bytes(concat_arrays(&[
                    &encode_field(PB_MAP_KEY, WIRE_TYPE::LEN, &FieldValue::from("path")),
                    &encode_field(
                        PB_MAP_VALUE,
                        WIRE_TYPE::LEN,
                        &FieldValue::Bytes(encode_agent_value(&serde_json::json!("a.rs"))),
                    ),
                ])),
            ),
        ]);
        let decoded = decode_mcp_args(&args_bytes);
        assert_eq!(decoded.name, "call");
        assert_eq!(decoded.tool_call_id, "id-1");
        assert_eq!(decoded.tool_name, "Read");
        assert_eq!(decoded.args["path"], serde_json::json!("a.rs"));
    }

    #[test]
    fn tool_result_body_uses_field_2_without_tool_index() {
        let tool_result = serde_json::json!({
            "tool_call_id": "call-9\nmc_model-1",
            "tool_name": "mcp_custom_Write",
            "result_content": "done",
        });
        let body = generate_tool_result_body(&tool_result);
        assert_eq!(body[0], 0x00);
        let parsed = parse_connect_rpc_frame(&body).expect("frame");
        let fields = decode_message(&parsed.payload);
        assert!(fields.contains_key(&2));
        let inner_bytes = field_bytes(&fields, 2).expect("field 2");
        let inner = decode_message(inner_bytes);
        assert!(inner.contains_key(&FIELD::CV2R_TOOL));
        assert!(inner.contains_key(&FIELD::CV2R_MCP_RESULT));
        assert!(inner.contains_key(&FIELD::CV2R_MODEL_CALL_ID));
        assert!(!inner.contains_key(&FIELD::CV2R_TOOL_INDEX));
    }
}
