//! Port dari 9router `open-sse/translator/deepseekWebTools.js` (1033 baris).
//!
//! DeepSeek-web-specific tool-call translation. `chat.deepseek.com` tidak
//! punya native function calling, jadi `tools[]` OpenAI diserialisasi
//! menjadi kontrak prompt dan balasan teks model di-parse kembali menjadi
//! `tool_calls` OpenAI. Parser kanonis `webTools.rs` menangani bentuk
//! `<tool>{json}</tool>` / bare-JSON yang baik dan MUST tetap tidak
//! disentuh; file ini hanya menangani zoo bentuk DeepSeek:
//!
//!   <tool:todowrite>{json}</tool>            name di suffix tag, body = arguments
//!   <tool_call>{id,type,params}</tool_call>  alternate key names
//!   <tool name="x">{json}</tool>             name di atribut
//!   <tool id="todo_write">{json}</tool>      tool name di atribut id
//!   <tool><tool ...>{json}</tool></tool>     doubled / nested wrappers
//!   <tool id="1"><name>x</name><arguments>{json}</arguments></tool>   XML children
//!   <tool:write><parameter name="content" content="...">             parameter style
//!   <｜｜DSML｜｜ calls><｜｜DSML｜｜ invoke name="bash">…             DSML native dialect
//!
//! Satu regex tidak bisa menutupi semua ini (nesting + atribut + XML
//! children), jadi parser men-tokenize tag tool dan berjalan dengan stack.
//! Helper JSON-normalization / fuzzy-name / range-stripping dipakai ulang
//! dari `webTools.rs` sesuai asal.
//!
//! Perbedaan yang dipaksa port (tanpa crate `regex`):
//! - Semua regex asal diimplementasikan sebagai scanner manual setara:
//!   tokenisasi tag, pasangan blok, parameter tempered-greedy, DSML
//!   double-pipe/single-pipe/full-width, native token
//!   `<|tool_call_begin|>`, normalisasi markup.
//! - Indeks range adalah byte offset (JS: indeks UTF-16); konsisten
//!   internal karena range berasal dari string yang sama.
//! - `Ajv` validator asal pindah ke `deepseekWebToolBinding.rs` subset
//!   (lihat header file itu).

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};

use crate::open_sse_translator::web_tools::{
    get_requested_tool_names, get_tool_nonce, parse_loose_json_object,
    parse_tool_calls_from_text, resolve_requested_tool_name, strip_ranges,
    to_arguments_string, TextRange,
};

use crate::open_sse_translator::deepseek_web_tool_binding::{
    as_record, finalize_bound_calls, finalize_parsed_tool_calls,
    validate_tool_arguments, ParsedToolCallsLike,
};

// Re-export detector publik persis asal:
// export { hasMalformedDeepSeekToolIntent, hasMalformedDeepSeekToolMarkup }
//   from "./deepseekWebToolBinding.js";
pub use crate::open_sse_translator::deepseek_web_tool_binding::{
    has_malformed_deepseek_tool_intent, has_malformed_deepseek_tool_markup,
};

// ---------------------------------------------------------------------------
// Prompt tool spesifik (serializeDeepSeekToolPrompt)
// ---------------------------------------------------------------------------

/// `serializeDeepSeekToolPrompt(tools)` asal: kontrak `<tool>` yang lebih
/// ketat dari generik, dengan nonce binding per-request.
pub fn serialize_deepseek_tool_prompt(tools: Option<&[Value]>) -> String {
    let Some(tools) = tools else { return String::new() };
    if tools.is_empty() {
        return String::new();
    }
    let nonce = get_tool_nonce(Some(tools));
    if nonce.is_empty() {
        return String::new();
    }

    let mut lines: Vec<String> = Vec::new();
    for tool in tools {
        let Some(function) = tool.get("function") else {
            continue;
        };
        let Some(name) = function.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let desc = function
            .get("description")
            .and_then(|v| v.as_str())
            .filter(|d| !d.is_empty())
            .unwrap_or("");
        let params = {
            let schema = function.get("parameters");
            let schema_map = schema.and_then(|s| as_record(Some(s)));
            let properties = schema_map
                .and_then(|s| s.get("properties"))
                .and_then(|p| as_record(Some(p)))
                .cloned();
            let required: Vec<String> = schema_map
                .and_then(|s| s.get("required"))
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            let bound_schema: Option<Value> = schema_map.map(|schema_obj| {
                let mut props = properties.unwrap_or_default();
                props.insert(
                    "_nonce".to_string(),
                    json!({"type": "string", "const": nonce}),
                );
                let mut required_with_nonce: Vec<String> = required.clone();
                if !required_with_nonce.iter().any(|r| r == "_nonce") {
                    required_with_nonce.push("_nonce".to_string());
                }
                let mut bound = schema_obj.clone();
                bound.insert("properties".to_string(), Value::Object(props));
                bound.insert(
                    "required".to_string(),
                    Value::Array(
                        required_with_nonce
                            .into_iter()
                            .map(Value::String)
                            .collect(),
                    ),
                );
                Value::Object(bound)
            });
            match bound_schema {
                Some(value) => serde_json::to_string(&value).unwrap_or_default(),
                None => match schema {
                    Some(value) if !value.is_null() => {
                        serde_json::to_string(value).unwrap_or_default()
                    }
                    _ => String::new(),
                },
            }
        };
        let mut line = format!("- {name}");
        if !desc.is_empty() {
            line.push_str(&format!(": {desc}"));
        }
        if !params.is_empty() {
            line.push_str(&format!("\n  parameters: {params}"));
        }
        lines.push(line);
    }
    if lines.is_empty() {
        return String::new();
    }

    let mut out = vec![
        "You can call tools. To call a tool, output ONLY this exact block (no markdown fence):".to_string(),
        (format!("<tool>{{\"name\": \"<tool_name>\", \"arguments\": {{ ... }}, \"_nonce\": \"{nonce}\"") + "}</tool>"),
        "Rules:".to_string(),
        "- Use exactly <tool>...</tool>. Do NOT use <tool:name>, <tool_call>, <name>, <parameter>, id=/name= attributes, <｜｜DSML｜｜> markers, or code fences.".to_string(),
        format!("- Include the secret binding \"_nonce\": \"{nonce}\" exactly as shown."),
        "- \"name\" must be one of the tools below; \"arguments\" must be a JSON object.".to_string(),
        "- When a tool is needed, emit the <tool> block instead of only describing the plan.".to_string(),
        "- Emit one <tool> block per call; you may put several blocks back to back.".to_string(),
        "- If your runtime forces DSML instead, every DSML invoke MUST include this exact binding:".to_string(),
        format!("<｜｜DSML｜｜ parameter name=\"_nonce\" string=\"true\">{nonce}</｜｜DSML｜｜ parameter>"),
        "  A DSML invoke without that binding is invalid and will be rejected.".to_string(),
        "- If no tool is needed, just answer normally without any <tool> block.".to_string(),
        "".to_string(),
        "Available tools:".to_string(),
    ];
    out.extend(lines);
    out.join("\n")
}

// ---------------------------------------------------------------------------
// Prompt percakapan (buildToolConversationPrompt)
// ---------------------------------------------------------------------------

fn extract_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::Array(items)) => items
            .iter()
            .filter(|item| item.get("type").and_then(|v| v.as_str()) == Some("text"))
            .map(|item| item.get("text").and_then(|v| v.as_str()).unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n"),
        Some(Value::Null) | None => String::new(),
        Some(other) => js_string(other),
    }
}

fn js_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) => a.iter().map(js_string).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

/// `buildToolConversationPrompt(messages, toolSystemPrompt)` asal: replay
/// seluruh trajectory (termasuk prior `<tool>` calls + tool results) agar
/// agent loop tidak amnesia.
pub fn build_tool_conversation_prompt(messages: &[Value], tool_system_prompt: &str) -> String {
    let mut system_parts: Vec<String> = Vec::new();
    if !tool_system_prompt.is_empty() {
        system_parts.push(tool_system_prompt.to_string());
    }

    let mut lines: Vec<String> = Vec::new();
    let mut call_name_by_id: HashMap<String, String> = HashMap::new();
    let mut saw_tool_activity = false;

    for m in messages {
        let role = m.get("role").and_then(|v| v.as_str()).unwrap_or("");
        if role == "system" {
            let t = extract_text(m.get("content")).trim().to_string();
            if !t.is_empty() {
                system_parts.push(t);
            }
        } else if role == "user" {
            let t = extract_text(m.get("content")).trim().to_string();
            if !t.is_empty() {
                lines.push(format!("User: {t}"));
            }
        } else if role == "assistant" {
            let t = extract_text(m.get("content")).trim().to_string();
            let calls = m
                .get("tool_calls")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let mut parts: Vec<String> = Vec::new();
            if !t.is_empty() {
                parts.push(t);
            }
            for c in &calls {
                let name = c
                    .get("function")
                    .and_then(|f| f.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let raw_args = c.get("function").and_then(|f| f.get("arguments"));
                let args_text = match raw_args {
                    Some(Value::String(s)) if !s.is_empty() => s.clone(),
                    Some(other) => serde_json::to_string(other).unwrap_or_else(|_| "{}".to_string()),
                    None => "{}".to_string(),
                };
                if let Some(id) = c.get("id").and_then(|v| v.as_str()) {
                    call_name_by_id.insert(id.to_string(), name.clone());
                }
                parts.push(format!(
                    "<tool>{{\"name\": {}, \"arguments\": {args_text}}}</tool>",
                    serde_json::to_string(&name).unwrap_or_else(|_| "\"\"".to_string())
                ));
                saw_tool_activity = true;
            }
            if !parts.is_empty() {
                lines.push(format!("Assistant: {}", parts.join("\n")));
            }
        } else if role == "tool" {
            let t = extract_text(m.get("content")).trim().to_string();
            let name = m
                .get("tool_call_id")
                .and_then(|v| v.as_str())
                .and_then(|id| call_name_by_id.get(id).cloned())
                .or_else(|| m.get("name").and_then(|v| v.as_str()).map(|s| s.to_string()))
                .unwrap_or_else(|| "tool".to_string());
            lines.push(format!(
                "Tool result ({name}): {}",
                if t.is_empty() { "(no output)" } else { &t }
            ));
            saw_tool_activity = true;
        }
    }

    let mut parts: Vec<String> = Vec::new();
    if !system_parts.is_empty() {
        parts.push(system_parts.join("\n\n"));
    }
    if !lines.is_empty() {
        parts.push(lines.join("\n\n"));
    }
    if saw_tool_activity {
        parts.push(
            "Continue the task using the tool results above. Do NOT repeat tool calls that already succeeded; perform the next step or give the final answer."
                .to_string(),
        );
    }

    strip_markdown_images(&parts.join("\n\n"))
}

fn strip_markdown_images(text: &str) -> String {
    // text.replace(/!\[.*?\]\(.*?\)/g, "") — manual scan.
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'!' && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            if let Some(end) = find_image_end(text, i) {
                i = end;
                continue;
            }
        }
        let ch_len = utf8_len(text, i);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

fn find_image_end(text: &str, start: usize) -> Option<usize> {
    // ![ ... ]( ... ) non-greedy; newline di dalam tidak diizinkan di JS
    // karena `.` tidak match \n.
    let after_bracket = start + 2;
    let close_bracket = text[after_bracket..].find("](").map(|i| after_bracket + i)?;
    let alt = &text[after_bracket..close_bracket];
    if alt.contains('\n') {
        return None;
    }
    let paren_start = close_bracket + 2;
    let close_paren = text[paren_start..].find(')')?;
    let url = &text[paren_start..paren_start + close_paren];
    if url.contains('\n') {
        return None;
    }
    Some(paren_start + close_paren + 1)
}

fn utf8_len(text: &str, pos: usize) -> usize {
    text[pos..].chars().next().map(|c| c.len_utf8()).unwrap_or(1)
}

// ---------------------------------------------------------------------------
// Tag tokenizer (tokenizeToolTags + pairToolBlocks)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct TagToken {
    start: usize,
    end: usize,
    closing: bool,
    suffix: String,
    attrs: String,
}

#[derive(Debug, Clone)]
struct ToolBlock {
    open: TagToken,
    close: TagToken,
    inner_start: usize,
    inner_end: usize,
}

fn tokenize_tool_tags(text: &str) -> Vec<TagToken> {
    // /<(\/?)(?:tool_call|tool)(:[A-Za-z0-9_.+-]+)?((?:\s[^>]*)?)\/?>/g
    let mut tokens = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let Some(token) = parse_tool_tag_at(text, i) else {
            i += 1;
            continue;
        };
        i = token.end;
        tokens.push(token);
    }
    tokens
}

fn parse_tool_tag_at(text: &str, start: usize) -> Option<TagToken> {
    let bytes = text.as_bytes();
    let mut pos = start + 1;
    let closing = pos < bytes.len() && bytes[pos] == b'/';
    if closing {
        pos += 1;
    }
    // tool_call listed first so it wins the alternation.
    let mut matched_word: Option<usize> = None;
    for word in ["tool_call", "tool"] {
        if text[pos..].len() >= word.len() && text[pos..pos + word.len()].eq_ignore_ascii_case(word) {
            matched_word = Some(word.len());
            break;
        }
    }
    let word_len = matched_word?;
    pos += word_len;

    // Optional :name suffix [A-Za-z0-9_.+-]+
    let mut suffix = String::new();
    if pos < bytes.len() && bytes[pos] == b':' {
        let s = pos + 1;
        let mut e = s;
        while e < bytes.len()
            && (bytes[e].is_ascii_alphanumeric()
                || matches!(bytes[e], b'_' | b'.' | b'+' | b'-'))
        {
            e += 1;
        }
        if e == s {
            return None;
        }
        suffix = text[s..e].to_string();
        pos = e;
    }

    // Attribute list: (?:\s[^>]*)? then optional / then >
    let attrs_start = pos;
    // attrs must start with whitespace if present before > or />
    if pos < bytes.len() && bytes[pos] == b'>' {
        return Some(TagToken {
            start,
            end: pos + 1,
            closing,
            suffix,
            attrs: String::new(),
        });
    }
    if pos < bytes.len() && bytes[pos] == b'/' && pos + 1 < bytes.len() && bytes[pos + 1] == b'>' {
        return Some(TagToken {
            start,
            end: pos + 2,
            closing,
            suffix,
            attrs: String::new(),
        });
    }
    if pos >= bytes.len() || !bytes[pos].is_ascii_whitespace() {
        return None;
    }
    let mut e = pos;
    while e < bytes.len() && bytes[e] != b'>' {
        e += 1;
    }
    if e >= bytes.len() {
        return None;
    }
    let mut attr_end = e;
    let self_closing = attr_end > attrs_start && bytes[attr_end - 1] == b'/';
    if self_closing {
        attr_end -= 1;
    }
    let attrs = text[attrs_start..attr_end].to_string();
    Some(TagToken {
        start,
        end: e + 1,
        closing,
        suffix,
        attrs,
    })
}

fn pair_tool_blocks(tokens: &[TagToken], text_len: usize) -> Vec<ToolBlock> {
    let mut blocks: Vec<ToolBlock> = Vec::new();
    let mut stack: Vec<TagToken> = Vec::new();
    for tok in tokens {
        if !tok.closing {
            stack.push(tok.clone());
            continue;
        }
        let Some(open) = stack.pop() else { continue };
        blocks.push(ToolBlock {
            inner_start: open.end,
            inner_end: tok.start,
            open,
            close: tok.clone(),
        });
    }
    for open in stack {
        let synthetic = TagToken {
            start: text_len,
            end: text_len,
            closing: true,
            suffix: String::new(),
            attrs: String::new(),
        };
        blocks.push(ToolBlock {
            inner_start: open.end,
            inner_end: text_len,
            close: synthetic,
            open,
        });
    }
    blocks
}

// ---------------------------------------------------------------------------
// Attribute / XML-child helpers
// ---------------------------------------------------------------------------

/// `getAttr(attrs, name)` asal: `\b{name}\s*=\s*("|')`, nilai toleran
/// backslash-escaped quote.
fn get_attr(attrs: &str, name: &str) -> Option<String> {
    let needle = format!("{name}");
    let bytes = attrs.as_bytes();
    let mut search_from = 0usize;
    while let Some(rel) = attrs[search_from..].find(&needle) {
        let m_start = search_from + rel;
        // \b before name: previous char must not be word char
        let boundary_ok = m_start == 0
            || !(bytes[m_start - 1].is_ascii_alphanumeric() || bytes[m_start - 1] == b'_');
        if boundary_ok {
            let mut pos = m_start + needle.len();
            while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                pos += 1;
            }
            if pos < bytes.len() && bytes[pos] == b'=' {
                pos += 1;
                while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                    pos += 1;
                }
                if pos < bytes.len() && (bytes[pos] == b'"' || bytes[pos] == b'\'') {
                    let quote = bytes[pos];
                    pos += 1;
                    let mut out = String::new();
                    while pos < bytes.len() {
                        let ch = attrs[pos..].chars().next().unwrap();
                        if ch == '\\' {
                            pos += 1;
                            if pos < bytes.len() {
                                let escaped = attrs[pos..].chars().next().unwrap();
                                out.push(escaped);
                                pos += escaped.len_utf8();
                            }
                            continue;
                        }
                        if bytes[pos] == quote {
                            break;
                        }
                        out.push(ch);
                        pos += ch.len_utf8();
                    }
                    return Some(out);
                }
            }
        }
        search_from = m_start + needle.len();
    }
    None
}

fn get_xml_child(inner: &str, tag: &str) -> Option<String> {
    // /<tag\b[^>]*>([\s\S]*?)<\/tag>/i — first non-greedy match.
    let open_pat = format!("<{tag}");
    let close_pat = format!("</{tag}>");
    let lower = inner.to_lowercase();
    let mut search_from = 0usize;
    while let Some(rel) = lower[search_from..].find(&open_pat) {
        let open_start = search_from + rel;
        let after = open_start + open_pat.len();
        // \b after tag name
        let boundary_ok = inner[after..]
            .chars()
            .next()
            .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
        if !boundary_ok {
            search_from = after;
            continue;
        }
        let Some(gt_rel) = inner[after..].find('>') else {
            return None;
        };
        let body_start = after + gt_rel + 1;
        let Some(close_rel) = lower[body_start..].find(&close_pat) else {
            return None;
        };
        let body_end = body_start + close_rel;
        return Some(inner[body_start..body_end].trim().to_string());
    }
    None
}

/// `buildArgsFromParameters(inner)` asal: tempered-greedy body
/// `(?:(?!<parameter\b)[\s\S])*?` — body sebuah parameter berhenti di
/// parameter berikutnya (atau akhir). Komentar asal dipertahankan.
fn build_args_from_parameters(inner: &str) -> Option<Map<String, Value>> {
    let mut out = Map::new();
    let mut found = false;
    let lower = inner.to_lowercase();
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("<parameter") {
        let tag_start = pos + rel;
        let after = tag_start + "<parameter".len();
        let boundary_ok = inner[after..]
            .chars()
            .next()
            .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
        if !boundary_ok {
            pos = after;
            continue;
        }
        let Some(gt_rel) = inner[after..].find('>') else {
            break;
        };
        let attrs = &inner[after..after + gt_rel];
        let self_closing = attrs.trim_end().ends_with('/');
        let body_start = after + gt_rel + 1;
        let body = if self_closing {
            None
        } else {
            // tempered: body ends at next <parameter or </parameter>
            let rest_lower = &lower[body_start..];
            let next_open = rest_lower.find("<parameter").map(|i| body_start + i);
            let next_close = rest_lower.find("</parameter>").map(|i| body_start + i);
            let end = [next_open, next_close]
                .into_iter()
                .flatten()
                .min()
                .unwrap_or(inner.len());
            Some(&inner[body_start..end])
        };
        let name = get_attr(attrs, "name");
        if let Some(name) = name {
            if !name.is_empty() {
                let value = get_attr(attrs, "content")
                    .unwrap_or_else(|| body.map(|b| b.trim().to_string()).unwrap_or_default());
                out.insert(name, Value::String(value));
                found = true;
            }
        }
        pos = body_start;
        if self_closing {
            continue;
        }
        // advance past consumed body to avoid re-matching nested opens
        if let Some(body_text) = body {
            pos = body_start + body_text.len();
        }
    }
    if found {
        Some(out)
    } else {
        None
    }
}

fn as_string(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

/// `buildSchemaParamMap(requestedTools)` asal.
fn build_schema_param_map(
    requested_tools: Option<&[Value]>,
) -> HashMap<String, HashSet<String>> {
    let mut map: HashMap<String, HashSet<String>> = HashMap::new();
    let Some(tools) = requested_tools else {
        return map;
    };
    for tool in tools {
        let Some(function) = tool.get("function") else {
            continue;
        };
        let Some(name) = function.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let props = function
            .get("parameters")
            .and_then(|p| p.get("properties"));
        let keys: HashSet<String> = match props {
            Some(Value::Object(obj)) => obj.keys().cloned().collect(),
            _ => HashSet::new(),
        };
        map.insert(name.to_string(), keys);
    }
    map
}

/// `salvageLeadingJsonObject(text)` asal: scan balanced `{...}` pertama
/// (quote/escape aware).
fn salvage_leading_json_object(text: &str) -> Option<String> {
    let start = text.find('{')?;
    let mut depth = 0i32;
    let mut quote = '\0';
    let mut escaped = false;
    for (offset, ch) in text[start..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if quote != '\0' {
            if ch == '\\' {
                escaped = true;
            } else if ch == quote {
                quote = '\0';
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = ch;
            continue;
        }
        if ch == '{' {
            depth += 1;
            continue;
        }
        if ch == '}' {
            depth -= 1;
            if depth == 0 {
                return Some(text[start..start + offset + ch.len_utf8()].to_string());
            }
        }
    }
    None
}

struct ExtractedCall {
    name: String,
    arguments: String,
}

/// `extractCall(tagName, innerRaw, requested, schemaMap)` asal.
fn extract_call(
    tag_name: &str,
    inner_raw: &str,
    requested: &[RequestedName],
    schema_map: &HashMap<String, HashSet<String>>,
) -> Option<ExtractedCall> {
    let inner = inner_raw.trim();

    let name_child = get_xml_child(inner, "name");
    let args_child = get_xml_child(inner, "arguments").or_else(|| get_xml_child(inner, "parameters"));
    let param_obj = if args_child.is_some() {
        None
    } else {
        build_args_from_parameters(inner)
    };
    let has_xml_children = name_child.is_some() || args_child.is_some() || param_obj.is_some();

    let mut json_obj: Option<Map<String, Value>> = if has_xml_children {
        None
    } else {
        parse_loose_json_object(inner)
    };
    if json_obj.is_none() && !has_xml_children {
        if let Some(salvaged) = salvage_leading_json_object(inner) {
            json_obj = parse_loose_json_object(&salvaged);
        }
    }
    let json_name = json_obj.as_ref().and_then(|j| {
        as_string(j.get("name")).or_else(|| as_string(j.get("type")))
    });

    let child_resolved = name_child
        .as_deref()
        .and_then(|n| resolve_requested_tool_name(n, requested));
    let json_resolved = json_name
        .as_deref()
        .and_then(|n| resolve_requested_tool_name(n, requested));
    let tag_resolved = if tag_name.is_empty() {
        None
    } else {
        resolve_requested_tool_name(tag_name, requested)
    };

    let mut name: Option<String> = None;
    let mut name_from_tag = false;
    let mut pick = |val: Option<String>, from_tag: bool, name: &mut Option<String>, from: &mut bool| {
        if name.is_none() {
            if let Some(v) = val {
                *name = Some(v);
                *from = from_tag;
            }
        }
    };
    pick(child_resolved.clone(), false, &mut name, &mut name_from_tag);
    pick(json_resolved.clone(), false, &mut name, &mut name_from_tag);
    pick(tag_resolved.clone(), true, &mut name, &mut name_from_tag);
    pick(name_child.clone(), false, &mut name, &mut name_from_tag);
    pick(json_name.clone(), false, &mut name, &mut name_from_tag);
    pick(
        if tag_name.is_empty() { None } else { Some(tag_name.to_string()) },
        true,
        &mut name,
        &mut name_from_tag,
    );

    // Shell-style `{ "command": "..." }` with no tag name.
    if name.is_none() && tag_name.is_empty() {
        if let Some(json_map) = &json_obj {
            if let Some(command) = as_string(json_map.get("command")) {
                if let Some(resolved) = resolve_requested_tool_name(&command, requested) {
                    name = Some(resolved);
                }
            }
        }
    }

    // Nameless-block fallback: conservative schema-based match.
    if name.is_none() {
        if let Some(param_obj) = &param_obj {
            if !schema_map.is_empty() {
                let extracted_keys: Vec<String> = param_obj.keys().cloned().collect();
                if !extracted_keys.is_empty() {
                    let mut candidates: Vec<String> = Vec::new();
                    for (tool_name, schema_keys) in schema_map {
                        if !schema_keys.is_empty()
                            && extracted_keys.iter().all(|k| schema_keys.contains(k))
                        {
                            candidates.push(tool_name.clone());
                        }
                    }
                    if candidates.len() == 1 {
                        name = Some(candidates[0].clone());
                        name_from_tag = false;
                    }
                }
            }
        }
    }

    let name = name?;

    let args_value: Value = if let Some(args_child) = &args_child {
        parse_loose_json_object(args_child)
            .map(Value::Object)
            .unwrap_or_else(|| Value::String(args_child.clone()))
    } else if let Some(param_obj) = &param_obj {
        Value::Object(param_obj.clone())
    } else if let Some(json_map) = &json_obj {
        if let Some(arguments) = json_map.get("arguments") {
            arguments.clone()
        } else if let Some(params) = json_map.get("params") {
            params.clone()
        } else if name_from_tag {
            Value::Object(json_map.clone())
        } else {
            let mut rest = json_map.clone();
            for key in ["name", "type", "id", "command", "arguments", "params"] {
                rest.remove(key);
            }
            Value::Object(rest)
        }
    } else {
        json!({})
    };

    Some(ExtractedCall {
        name,
        arguments: to_arguments_string(Some(&args_value)),
    })
}

type RequestedName = crate::open_sse_translator::web_tools::RequestedToolName;

// ---------------------------------------------------------------------------
// DSML double-pipe dialect (parseDsmlBlocks)
// ---------------------------------------------------------------------------

const DSML_PIPE: &str = "｜";

#[derive(Debug, Clone)]
struct DsmlTag {
    start: usize,
    end: usize,
    attrs: String,
}

fn eat_dsml_pipe_pair(text: &str, mut pos: usize) -> Option<usize> {
    // [｜|]{2} — exactly the double-pipe mark.
    let mut count = 0;
    while count < 2 {
        if text[pos..].starts_with(DSML_PIPE) {
            pos += DSML_PIPE.len();
            count += 1;
        } else if text[pos..].starts_with('|') {
            pos += 1;
            count += 1;
        } else {
            return None;
        }
    }
    Some(pos)
}

fn has_dsml_tags(text: &str) -> bool {
    // /<\/?[｜|]{2}DSML[｜|]{2}\s*(?:calls|invoke|parameter)\b/i
    scan_dsml_double_pipe(text, &["calls", "invoke", "parameter"])
}

fn scan_dsml_double_pipe(text: &str, words: &[&str]) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let mut pos = i + 1;
            if pos < bytes.len() && bytes[pos] == b'/' {
                pos += 1;
            }
            if let Some(after_pipe) = eat_dsml_pipe_pair(text, pos) {
                if text[after_pipe..].len() >= 4
                    && text[after_pipe..after_pipe + 4].eq_ignore_ascii_case("DSML")
                {
                    if let Some(after_mark) = eat_dsml_pipe_pair(text, after_pipe + 4) {
                        let mut k = after_mark;
                        while k < text.len() && bytes[k].is_ascii_whitespace() {
                            k += 1;
                        }
                        for word in words {
                            if text[k..].len() >= word.len()
                                && text[k..k + word.len()].eq_ignore_ascii_case(word)
                            {
                                let end = k + word.len();
                                let boundary = text[end..]
                                    .chars()
                                    .next()
                                    .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
                                if boundary {
                                    return true;
                                }
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    false
}

/// `(?:</?MARK\s*kind\b([^>]*)>|<MARK\s*/\s*kind\s*>)` — collect tags.
fn collect_dsml_tags(source: &str, kind: &str, base: usize) -> Vec<DsmlTag> {
    let mut out = Vec::new();
    let bytes = source.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if let Some(tag) = parse_dsml_tag_at(source, i, kind, base) {
            i = tag.end - base;
            out.push(tag);
            continue;
        }
        i += 1;
    }
    out
}

fn parse_dsml_tag_at(source: &str, start: usize, kind: &str, base: usize) -> Option<DsmlTag> {
    let bytes = source.as_bytes();
    let mut pos = start + 1;
    // Form A: </?MARK\s*kind\b([^>]*)>
    let mut try_a = pos;
    if try_a < bytes.len() && bytes[try_a] == b'/' {
        try_a += 1;
    }
    if let Some(after_pipe) = eat_dsml_pipe_pair(source, try_a) {
        if source[after_pipe..].len() >= 4
            && source[after_pipe..after_pipe + 4].eq_ignore_ascii_case("DSML")
        {
            if let Some(after_mark) = eat_dsml_pipe_pair(source, after_pipe + 4) {
                let mut k = after_mark;
                while k < source.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if source[k..].len() >= kind.len()
                    && source[k..k + kind.len()].eq_ignore_ascii_case(kind)
                {
                    let end_word = k + kind.len();
                    let boundary = source[end_word..]
                        .chars()
                        .next()
                        .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
                    if boundary {
                        let gt = source[end_word..].find('>')?;
                        let attrs = &source[end_word..end_word + gt];
                        return Some(DsmlTag {
                            start: base + start,
                            end: base + end_word + gt + 1,
                            attrs: attrs.to_string(),
                        });
                    }
                }
            }
        }
    }
    // Form B: <MARK\s*/\s*kind\s*>
    let mut pos_b = start + 1;
    if let Some(after_pipe) = eat_dsml_pipe_pair(source, pos_b) {
        if source[after_pipe..].len() >= 4
            && source[after_pipe..after_pipe + 4].eq_ignore_ascii_case("DSML")
        {
            if let Some(after_mark) = eat_dsml_pipe_pair(source, after_pipe + 4) {
                let mut k = after_mark;
                while k < source.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k < source.len() && bytes[k] == b'/' {
                    k += 1;
                    while k < source.len() && bytes[k].is_ascii_whitespace() {
                        k += 1;
                    }
                    if source[k..].len() >= kind.len()
                        && source[k..k + kind.len()].eq_ignore_ascii_case(kind)
                    {
                        let mut end_word = k + kind.len();
                        while end_word < source.len() && bytes[end_word].is_ascii_whitespace() {
                            end_word += 1;
                        }
                        if end_word < source.len() && bytes[end_word] == b'>' {
                            return Some(DsmlTag {
                                start: base + start,
                                end: base + end_word + 1,
                                attrs: String::new(),
                            });
                        }
                    }
                }
            }
        }
    }
    let _ = pos_b;
    None
}

struct DsmlCall {
    start: usize,
    end: usize,
    name: String,
    args: Map<String, Value>,
}

fn build_dsml_call(
    open: &DsmlTag,
    close: Option<&DsmlTag>,
    text: &str,
    text_end: usize,
    requested: &[RequestedName],
) -> Option<DsmlCall> {
    let raw_name = get_attr(&open.attrs, "name")?;
    if raw_name.is_empty() {
        return None;
    }
    let inner_end = close.map(|c| c.start).unwrap_or(text_end);
    let inner = &text[open.end..inner_end];
    let ptags = collect_dsml_tags(inner, "parameter", open.end);
    let mut args = Map::new();
    let mut consumed_end = open.end;
    for k in 0..ptags.len() {
        let p_open = &ptags[k];
        let Some(p_name) = get_attr(&p_open.attrs, "name").filter(|n| !n.is_empty()) else {
            continue;
        };
        let p_close = ptags.get(k + 1);
        let body_end = p_close.map(|c| c.start).unwrap_or(inner_end);
        let raw_body = text[p_open.end..body_end].trim().to_string();
        let value = if !raw_body.is_empty() {
            raw_body
        } else {
            get_attr(&p_open.attrs, "content").unwrap_or_default()
        };
        args.insert(p_name, Value::String(value));
        consumed_end = p_close.map(|c| c.end).unwrap_or(inner_end);
    }
    if !args.values().any(|v| v.as_str().is_some_and(|s| !s.is_empty())) {
        return None;
    }
    let name = resolve_requested_tool_name(&raw_name, requested)
        .unwrap_or(raw_name);
    Some(DsmlCall {
        start: open.start,
        end: close.map(|c| c.end).unwrap_or(consumed_end),
        name,
        args,
    })
}

struct DsmlParsed {
    calls: Vec<DsmlCall>,
    strip: Vec<TextRange>,
}

fn parse_dsml_blocks(text: &str, requested: &[RequestedName]) -> DsmlParsed {
    let mut out: Vec<DsmlCall> = Vec::new();
    let mut strip: Vec<TextRange> = Vec::new();
    let mut envelope_ranges: Vec<TextRange> = Vec::new();

    // /<MARK\s*calls\s*>([\s\S]*?)(?:<\/MARK\s*calls\s*>|<MARK\s*/\s*calls\s*>)/
    let mut pos = 0usize;
    while let Some((env_start, body_start, env_end)) = find_dsml_envelope(text, pos) {
        envelope_ranges.push(TextRange {
            start: env_start,
            end: env_end,
        });
        // closeRe on cm[0]
        let envelope_text = &text[env_start..env_end];
        let close_offset = find_dsml_close_at_end(envelope_text);
        let close_start = close_offset.map(|o| env_start + o).unwrap_or(env_start);
        strip.push(TextRange {
            start: env_start,
            end: body_start,
        });
        strip.push(TextRange {
            start: close_start,
            end: env_end,
        });

        let body = &text[body_start..close_start];
        let tags = collect_dsml_tags(body, "invoke", body_start);
        let mut i = 0;
        while i < tags.len() {
            if get_attr(&tags[i].attrs, "name").is_none_or(|n| n.is_empty()) {
                i += 1;
                continue;
            }
            let next = tags.get(i + 1);
            if let Some(call) = build_dsml_call(&tags[i], next, text, body_start + body.len(), requested) {
                out.push(call);
            }
            if next.is_some() {
                i += 1;
            }
            i += 1;
        }
        pos = env_end;
    }

    // Bare root-level invokes outside any envelope.
    let root_tags: Vec<DsmlTag> = collect_dsml_tags(text, "invoke", 0)
        .into_iter()
        .filter(|t| !envelope_ranges.iter().any(|r| t.start >= r.start && t.end <= r.end))
        .collect();
    let mut i = 0;
    while i < root_tags.len() {
        if get_attr(&root_tags[i].attrs, "name").is_none_or(|n| n.is_empty()) {
            i += 1;
            continue;
        }
        let next = root_tags.get(i + 1);
        if let Some(call) = build_dsml_call(&root_tags[i], next, text, text.len(), requested) {
            out.push(call);
        }
        if next.is_some() {
            i += 1;
        }
        i += 1;
    }

    out.sort_by_key(|c| c.start);
    DsmlParsed { calls: out, strip }
}

/// Find salah satu `<MARK\s*calls\s*>BODY(CLOSE)` mulai dari `from`;
/// mengembalikan (start, body_start, end).
fn find_dsml_envelope(text: &str, from: usize) -> Option<(usize, usize, usize)> {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let mut pos = i + 1;
            if let Some(after_pipe) = eat_dsml_pipe_pair(text, pos) {
                if text[after_pipe..].len() >= 4
                    && text[after_pipe..after_pipe + 4].eq_ignore_ascii_case("DSML")
                {
                    if let Some(after_mark) = eat_dsml_pipe_pair(text, after_pipe + 4) {
                        let mut k = after_mark;
                        while k < text.len() && bytes[k].is_ascii_whitespace() {
                            k += 1;
                        }
                        if text[k..].len() >= 5 && text[k..k + 5].eq_ignore_ascii_case("calls") {
                            let mut m = k + 5;
                            while m < text.len() && bytes[m].is_ascii_whitespace() {
                                m += 1;
                            }
                            if m < text.len() && bytes[m] == b'>' {
                                let body_start = m + 1;
                                // Find close: </MARK\s*calls\s*> or <MARK\s*/\s*calls\s*>
                                if let Some(end) = find_dsml_envelope_close(text, body_start) {
                                    return Some((i, body_start, end));
                                }
                                return None;
                            }
                        }
                    }
                }
            }
            let _ = &mut pos;
        }
        i += 1;
    }
    None
}

fn find_dsml_envelope_close(text: &str, from: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        // Form </MARK\s*calls\s*>
        let mut pos = i + 1;
        let closing_slash = pos < bytes.len() && bytes[pos] == b'/';
        if closing_slash {
            if let Some(end) = match_calls_tail(text, pos + 1) {
                return Some(end);
            }
        }
        // Form <MARK\s*/\s*calls\s*>
        if let Some(after_pipe) = eat_dsml_pipe_pair(text, i + 1) {
            if text[after_pipe..].len() >= 4
                && text[after_pipe..after_pipe + 4].eq_ignore_ascii_case("DSML")
            {
                if let Some(after_mark) = eat_dsml_pipe_pair(text, after_pipe + 4) {
                    let mut k = after_mark;
                    while k < text.len() && bytes[k].is_ascii_whitespace() {
                        k += 1;
                    }
                    if k < text.len() && bytes[k] == b'/' {
                        k += 1;
                        while k < text.len() && bytes[k].is_ascii_whitespace() {
                            k += 1;
                        }
                        if text[k..].len() >= 5
                            && text[k..k + 5].eq_ignore_ascii_case("calls")
                        {
                            let mut m = k + 5;
                            while m < text.len() && bytes[m].is_ascii_whitespace() {
                                m += 1;
                            }
                            if m < text.len() && bytes[m] == b'>' {
                                return Some(m + 1);
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn match_calls_tail(text: &str, pos: usize) -> Option<usize> {
    let after_pipe = eat_dsml_pipe_pair(text, pos)?;
    if text[after_pipe..].len() < 4
        || !text[after_pipe..after_pipe + 4].eq_ignore_ascii_case("DSML")
    {
        return None;
    }
    let after_mark = eat_dsml_pipe_pair(text, after_pipe + 4)?;
    let bytes = text.as_bytes();
    let mut k = after_mark;
    while k < text.len() && bytes[k].is_ascii_whitespace() {
        k += 1;
    }
    if text[k..].len() < 5 || !text[k..k + 5].eq_ignore_ascii_case("calls") {
        return None;
    }
    let mut m = k + 5;
    while m < text.len() && bytes[m].is_ascii_whitespace() {
        m += 1;
    }
    if m < text.len() && bytes[m] == b'>' {
        Some(m + 1)
    } else {
        None
    }
}

fn find_dsml_close_at_end(envelope_text: &str) -> Option<usize> {
    // closeRe /(?:<\/MARK\s*calls\s*>|<MARK\s*/\s*calls\s*>)\s*$/i
    let bytes = envelope_text.as_bytes();
    let mut trim_end = envelope_text.len();
    while trim_end > 0 && bytes[trim_end - 1].is_ascii_whitespace() {
        trim_end -= 1;
    }
    // scan for a close pattern ending exactly at trim_end
    let mut i = 0;
    while i < trim_end {
        if bytes[i] == b'<' {
            let mut pos = i + 1;
            if pos < bytes.len() && bytes[pos] == b'/' {
                if let Some(end) = match_calls_tail(envelope_text, pos + 1) {
                    if end == trim_end {
                        return Some(i);
                    }
                }
            }
            if let Some(after_pipe) = eat_dsml_pipe_pair(envelope_text, i + 1) {
                if envelope_text[after_pipe..].len() >= 4
                    && envelope_text[after_pipe..after_pipe + 4].eq_ignore_ascii_case("DSML")
                {
                    if let Some(after_mark) = eat_dsml_pipe_pair(envelope_text, after_pipe + 4) {
                        let mut k = after_mark;
                        while k < envelope_text.len() && bytes[k].is_ascii_whitespace() {
                            k += 1;
                        }
                        if k < envelope_text.len() && bytes[k] == b'/' {
                            k += 1;
                            while k < envelope_text.len() && bytes[k].is_ascii_whitespace() {
                                k += 1;
                            }
                            if envelope_text[k..].len() >= 5
                                && envelope_text[k..k + 5].eq_ignore_ascii_case("calls")
                            {
                                let mut m = k + 5;
                                while m < envelope_text.len() && bytes[m].is_ascii_whitespace() {
                                    m += 1;
                                }
                                if m < envelope_text.len()
                                    && bytes[m] == b'>'
                                    && m + 1 == trim_end
                                {
                                    return Some(i);
                                }
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// `DSML_ANY_TAG_RE` scrub: `/<\/?MARK\s*(?:calls|invoke|parameter)\b[^>]*>|<MARK\s*/\s*(?:calls|invoke|parameter)\s*>/gi`
fn scrub_dsml_any_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(end) = parse_dsml_any_tag_at(text, i) {
                i = end;
                continue;
            }
        }
        let ch_len = utf8_len(text, i);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

fn parse_dsml_any_tag_at(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut pos = start + 1;
    if pos < bytes.len() && bytes[pos] == b'/' {
        pos += 1;
    }
    if let Some(after_pipe) = eat_dsml_pipe_pair(text, pos) {
        if text[after_pipe..].len() >= 4
            && text[after_pipe..after_pipe + 4].eq_ignore_ascii_case("DSML")
        {
            if let Some(after_mark) = eat_dsml_pipe_pair(text, after_pipe + 4) {
                let mut k = after_mark;
                while k < text.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                for word in ["calls", "invoke", "parameter"] {
                    if text[k..].len() >= word.len()
                        && text[k..k + word.len()].eq_ignore_ascii_case(word)
                    {
                        let end_word = k + word.len();
                        let boundary = text[end_word..]
                            .chars()
                            .next()
                            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
                        if boundary {
                            let gt = text[end_word..].find('>')?;
                            return Some(end_word + gt + 1);
                        }
                    }
                }
            }
        }
    }
    // Form <MARK\s*/\s*word\s*>
    if let Some(after_pipe) = eat_dsml_pipe_pair(text, start + 1) {
        if text[after_pipe..].len() >= 4
            && text[after_pipe..after_pipe + 4].eq_ignore_ascii_case("DSML")
        {
            if let Some(after_mark) = eat_dsml_pipe_pair(text, after_pipe + 4) {
                let mut k = after_mark;
                while k < text.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k < text.len() && bytes[k] == b'/' {
                    k += 1;
                    while k < text.len() && bytes[k].is_ascii_whitespace() {
                        k += 1;
                    }
                    for word in ["calls", "invoke", "parameter"] {
                        if text[k..].len() >= word.len()
                            && text[k..k + word.len()].eq_ignore_ascii_case(word)
                        {
                            let mut m = k + word.len();
                            while m < text.len() && bytes[m].is_ascii_whitespace() {
                                m += 1;
                            }
                            if m < text.len() && bytes[m] == b'>' {
                                return Some(m + 1);
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Normalisasi markup (normalizeDsmlInvokeMarkup + normalizeDeepSeekMarkup)
// ---------------------------------------------------------------------------

fn normalize_dsml_invoke_markup(text: &str) -> String {
    if !text.contains("DSML") {
        return text.to_string();
    }
    // Opens: /<[｜|]{1,2}DSML[｜|]{1,2}\s+(calls|invoke|parameter)([^>]*)>/gi
    let opened = replace_dsml_opens(text);
    // Closes: /<\/[｜|]{1,2}DSML[｜|]{1,2}\s+(calls|invoke|parameter)\s*>/gi
    replace_dsml_closes(&opened)
}

fn eat_dsml_pipe_1_or_2(text: &str, mut pos: usize) -> Option<usize> {
    let mut count = 0;
    while count < 2 {
        if text[pos..].starts_with(DSML_PIPE) {
            pos += DSML_PIPE.len();
            count += 1;
        } else if text[pos..].starts_with('|') {
            pos += 1;
            count += 1;
        } else {
            break;
        }
        // continue consuming up to 2; caller loop continues
        if count == 2 {
            break;
        }
    }
    if count >= 1 {
        Some(pos)
    } else {
        None
    }
}

fn eat_ws1(text: &str, mut pos: usize) -> Option<usize> {
    // \s+ requires at least one whitespace
    let bytes = text.as_bytes();
    if pos >= bytes.len() || !bytes[pos].is_ascii_whitespace() {
        return None;
    }
    while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
        pos += 1;
    }
    Some(pos)
}

fn match_word_ci(text: &str, pos: usize, word: &str) -> Option<usize> {
    if text[pos..].len() >= word.len() && text[pos..pos + word.len()].eq_ignore_ascii_case(word) {
        Some(pos + word.len())
    } else {
        None
    }
}

fn replace_dsml_opens(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some((end, replacement)) = parse_normalize_open(text, i) {
                out.push_str(&replacement);
                i = end;
                continue;
            }
        }
        let ch_len = utf8_len(text, i);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

fn parse_normalize_open(text: &str, start: usize) -> Option<(usize, String)> {
    let after_pipe = eat_dsml_pipe_1_or_2(text, start + 1)?;
    if text[after_pipe..].len() < 4
        || !text[after_pipe..after_pipe + 4].eq_ignore_ascii_case("DSML")
    {
        return None;
    }
    let after_mark = eat_dsml_pipe_1_or_2(text, after_pipe + 4)?;
    let k = eat_ws1(text, after_mark)?;
    for word in ["calls", "invoke", "parameter"] {
        if let Some(end_word) = match_word_ci(text, k, word) {
            let gt_rel = text[end_word..].find('>')?;
            let attrs = &text[end_word..end_word + gt_rel];
            let end = end_word + gt_rel + 1;
            if word == "calls" {
                return Some((end, String::new()));
            }
            let name = get_attr(attrs, "name");
            let name_attr = match &name {
                Some(n) => format!(" name=\"{n}\""),
                None => String::new(),
            };
            let tag = if word == "invoke" { "tool" } else { "parameter" };
            return Some((end, format!("<{tag}{name_attr}>")));
        }
    }
    None
}

fn replace_dsml_closes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            if let Some((end, replacement)) = parse_normalize_close(text, i) {
                out.push_str(&replacement);
                i = end;
                continue;
            }
        }
        let ch_len = utf8_len(text, i);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

fn parse_normalize_close(text: &str, start: usize) -> Option<(usize, String)> {
    let after_pipe = eat_dsml_pipe_1_or_2(text, start + 2)?;
    if text[after_pipe..].len() < 4
        || !text[after_pipe..after_pipe + 4].eq_ignore_ascii_case("DSML")
    {
        return None;
    }
    let after_mark = eat_dsml_pipe_1_or_2(text, after_pipe + 4)?;
    let k = eat_ws1(text, after_mark)?;
    for word in ["calls", "invoke", "parameter"] {
        if let Some(end_word) = match_word_ci(text, k, word) {
            let bytes = text.as_bytes();
            let mut m = end_word;
            while m < bytes.len() && bytes[m].is_ascii_whitespace() {
                m += 1;
            }
            if m < bytes.len() && bytes[m] == b'>' {
                let replacement = match word {
                    "calls" => String::new(),
                    "invoke" => "</tool>".to_string(),
                    _ => "</parameter>".to_string(),
                };
                return Some((m + 1, replacement));
            }
        }
    }
    None
}

fn normalize_deepseek_markup(text_in: &str) -> String {
    let mut text = normalize_dsml_invoke_markup(text_in);

    let has_dsml_pipe = contains_dsml_pipe_1_or_2(&text);
    let has_parameter = contains_ci(&text, "<parameter");
    let has_closing_vocab = contains_closing_vocab(&text);
    let has_disclaimer = text.contains("This response is AI-generated, for reference only.");

    if has_dsml_pipe || has_parameter || has_closing_vocab || has_disclaimer {
        text = strip_trailing_disclaimer(&text);
        text = replace_dsml_calls_tags(&text);
        text = rewrite_invoke_to_tool(&text);
        text = rewrite_parameter_tags(&text);
        text = replace_brace_close_vocab(&text);

        if contains_ci(&text, "<parameter") && !contains_ci(&text, "<tool") {
            text = wrap_bare_parameters(&text);
        }
    }
    text
}

fn contains_ci(text: &str, needle: &str) -> bool {
    text.to_lowercase().contains(&needle.to_lowercase())
}

fn contains_dsml_pipe_1_or_2(text: &str) -> bool {
    // /[｜|]{1,2}DSML[｜|]{1,2}/i
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' || text[i..].starts_with(DSML_PIPE) || bytes[i] == b'|' {
            // check pipe run starting here followed by DSML + pipes
            if let Some(after) = eat_dsml_pipe_1_or_2(text, i) {
                if text[after..].len() >= 4
                    && text[after..after + 4].eq_ignore_ascii_case("DSML")
                {
                    if eat_dsml_pipe_1_or_2(text, after + 4).is_some() {
                        return true;
                    }
                }
            }
        }
        i += 1;
    }
    false
}

fn contains_closing_vocab(text: &str) -> bool {
    // /<\/(?:parameter|invoke|arguments|calls|tool_calls|function_calls)>/i
    let lower = text.to_lowercase();
    for word in ["parameter", "invoke", "arguments", "calls", "tool_calls", "function_calls"] {
        if lower.contains(&format!("</{word}>")) {
            return true;
        }
    }
    false
}

fn strip_trailing_disclaimer(text: &str) -> String {
    // /\s*This response is AI-generated, for reference only\.\s*$/i
    let suffix = "This response is AI-generated, for reference only.";
    let trimmed_end_len = text.trim_end().len();
    if trimmed_end_len >= suffix.len()
        && text[trimmed_end_len - suffix.len()..trimmed_end_len].eq_ignore_ascii_case(suffix)
    {
        let start = trimmed_end_len - suffix.len();
        // \s* before: backtrack whitespace
        let mut s = start;
        let bytes = text.as_bytes();
        while s > 0 && bytes[s - 1].is_ascii_whitespace() {
            s -= 1;
        }
        return text[..s].to_string();
    }
    text.to_string()
}

fn replace_dsml_calls_tags(text: &str) -> String {
    // /<\/?(?:[｜|]{1,2})DSML(?:[｜|]{1,2})\s*(?:calls|tool_calls|function_calls)>/gi -> ""
    scan_replace_tag_word(text, &["calls", "tool_calls", "function_calls"], "")
}

fn rewrite_invoke_to_tool(text: &str) -> String {
    // /<(\/?)(?:(?:[｜|]{1,2})DSML(?:[｜|]{1,2})\s*)?invoke\b/gi -> "<$1tool"
    // Rest of tag (attrs, >) preserved because \b stops at word boundary
    // and replacement only consumes through "invoke".
    rewrite_tag_prefix(text, "invoke", "tool")
}

fn rewrite_parameter_tags(text: &str) -> String {
    rewrite_tag_prefix(text, "parameter", "parameter")
}

fn rewrite_tag_prefix(text: &str, from_word: &str, to_word: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some((end, replacement)) = parse_tag_prefix_rewrite(text, i, from_word, to_word) {
                out.push_str(&replacement);
                i = end;
                continue;
            }
        }
        let ch_len = utf8_len(text, i);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

fn parse_tag_prefix_rewrite(
    text: &str,
    start: usize,
    from_word: &str,
    to_word: &str,
) -> Option<(usize, String)> {
    let bytes = text.as_bytes();
    let mut pos = start + 1;
    let mut closing = String::new();
    if pos < bytes.len() && bytes[pos] == b'/' {
        closing = "/".to_string();
        pos += 1;
    }
    // Optional DSML mark prefix (consumed)
    let mut k = pos;
    if let Some(after_pipe) = eat_dsml_pipe_1_or_2(text, k) {
        if text[after_pipe..].len() >= 4
            && text[after_pipe..after_pipe + 4].eq_ignore_ascii_case("DSML")
        {
            if let Some(after_mark) = eat_dsml_pipe_1_or_2(text, after_pipe + 4) {
                let mut m = after_mark;
                while m < text.len() && bytes[m].is_ascii_whitespace() {
                    m += 1;
                }
                k = m;
            }
        }
    }
    // \b word
    if text[k..].len() >= from_word.len()
        && text[k..k + from_word.len()].eq_ignore_ascii_case(from_word)
    {
        let end_word = k + from_word.len();
        let boundary = text[end_word..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
        if boundary {
            return Some((end_word, format!("<{closing}{to_word}")));
        }
    }
    None
}

fn scan_replace_tag_word(text: &str, words: &[&str], replacement: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(end) = parse_calls_tag_at(text, i, words) {
                out.push_str(replacement);
                i = end;
                continue;
            }
        }
        let ch_len = utf8_len(text, i);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

fn parse_calls_tag_at(text: &str, start: usize, words: &[&str]) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut pos = start + 1;
    if pos < bytes.len() && bytes[pos] == b'/' {
        pos += 1;
    }
    let after_pipe = eat_dsml_pipe_1_or_2(text, pos)?;
    if text[after_pipe..].len() < 4
        || !text[after_pipe..after_pipe + 4].eq_ignore_ascii_case("DSML")
    {
        return None;
    }
    let after_mark = eat_dsml_pipe_1_or_2(text, after_pipe + 4)?;
    let mut k = after_mark;
    while k < text.len() && bytes[k].is_ascii_whitespace() {
        k += 1;
    }
    for word in words {
        if text[k..].len() >= word.len() && text[k..k + word.len()].eq_ignore_ascii_case(word) {
            let end = k + word.len();
            if end < text.len() && bytes[end] == b'>' {
                return Some(end + 1);
            }
        }
    }
    None
}

fn replace_brace_close_vocab(text: &str) -> String {
    // /(}\s*)<\/(?:parameter|invoke|calls|tool_calls|function_calls)>/gi -> "$1"
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            // check preceding char in out is } possibly with whitespace:
            // emulate by looking back in original text
            if let Some(end) = parse_brace_close_vocab(text, i) {
                // remove the tag; whitespace before it already emitted?
                // JS keeps group1 (}\s*). Our streaming emitted chars one by
                // one including `}` and spaces; simply skip tag.
                i = end;
                continue;
            }
        }
        let ch_len = utf8_len(text, i);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

fn parse_brace_close_vocab(text: &str, start: usize) -> Option<usize> {
    // preceding non-space char must be }
    let bytes = text.as_bytes();
    let mut j = start;
    while j > 0 && bytes[j - 1].is_ascii_whitespace() {
        j -= 1;
    }
    if j == 0 || bytes[j - 1] != b'}' {
        return None;
    }
    let lower = text[start..].to_lowercase();
    for word in ["parameter", "invoke", "calls", "tool_calls", "function_calls"] {
        let pat = format!("</{word}>");
        if lower.starts_with(&pat) {
            return Some(start + pat.len());
        }
        let pat2 = format!("</{word} >");
        let _ = pat2;
    }
    None
}

fn wrap_bare_parameters(text: &str) -> String {
    // /((?:<parameter\b[\s\S]*?<\/parameter>\s*)+)/gi -> "<tool>$1</tool>"
    let mut out = String::with_capacity(text.len() + 16);
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if let Some(run_end) = bare_parameter_run_end(text, i) {
            out.push_str("<tool>");
            out.push_str(&text[i..run_end]);
            out.push_str("</tool>");
            i = run_end;
            continue;
        }
        let ch_len = utf8_len(text, i);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

fn bare_parameter_run_end(text: &str, start: usize) -> Option<usize> {
    // Parse one or more <parameter ...>...</parameter>\s* at start.
    let mut pos = start;
    let mut any = false;
    loop {
        let Some(after_open) = match_parameter_open(text, pos) else {
            break;
        };
        // find </parameter> (case-insensitive)
        let lower = text.to_lowercase();
        let Some(close_rel) = lower[after_open..].find("</parameter>") else {
            break;
        };
        let close_end = after_open + close_rel + "</parameter>".len();
        let mut next = close_end;
        let bytes = text.as_bytes();
        while next < bytes.len() && bytes[next].is_ascii_whitespace() {
            next += 1;
        }
        pos = next;
        any = true;
        // continue if another parameter follows (regex + greedy)
        if match_parameter_open(text, pos).is_none() {
            // trailing whitespace already consumed as part of group?
            // JS group includes trailing \s* of last iteration's segment;
            // our pos includes it. fine.
            break;
        }
    }
    if any {
        Some(pos)
    } else {
        None
    }
}

fn match_parameter_open(text: &str, pos: usize) -> Option<usize> {
    if pos >= text.len() || text.as_bytes()[pos] != b'<' {
        return None;
    }
    let after = pos + 1;
    if text[after..].len() < "parameter".len()
        || !text[after..after + "parameter".len()].eq_ignore_ascii_case("parameter")
    {
        return None;
    }
    let end_word = after + "parameter".len();
    let boundary = text[end_word..]
        .chars()
        .next()
        .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
    if !boundary {
        return None;
    }
    let gt = text[end_word..].find('>')?;
    Some(end_word + gt + 1)
}

// ---------------------------------------------------------------------------
// Native DeepSeek calls (parseNativeDeepSeekCalls)
// ---------------------------------------------------------------------------

fn parse_json_or_null(raw: &str) -> Option<Value> {
    serde_json::from_str::<Value>(raw).ok()
}

/// `normalizeDeepSeekNativeArguments(args, name, tools)` asal.
fn normalize_deepseek_native_arguments(
    args: &mut Map<String, Value>,
    name: &str,
    tools: Option<&[Value]>,
) {
    let Some(tools) = tools else { return };
    let Some(tool) = tools
        .iter()
        .find(|t| t.get("function").and_then(|f| f.get("name")).and_then(|v| v.as_str()) == Some(name))
    else {
        return;
    };
    let Some(properties) = tool
        .get("function")
        .and_then(|f| f.get("parameters"))
        .and_then(|p| p.get("properties"))
        .and_then(|v| v.as_object().cloned())
    else {
        return;
    };
    for (key, value) in args.iter_mut() {
        let expects_string = properties
            .get(key)
            .and_then(|schema| schema.get("type"))
            .and_then(|t| t.as_str())
            == Some("string");
        if expects_string && !value.is_string() {
            *value = Value::String(serde_json::to_string(value).unwrap_or_default());
        }
    }
}

struct NativeParsed {
    content: String,
    tool_calls: Option<Vec<Value>>,
    recognized: bool,
}

/// `collectNativeToolCallTokens` asal.
fn collect_native_tool_call_tokens(
    text: &str,
    id_seed: &str,
    requested: &[RequestedName],
    requested_tools: Option<&[Value]>,
    calls: &mut Vec<Value>,
    ranges: &mut Vec<TextRange>,
) {
    // /(?:<\|tool_call_begin\|>|<｜tool▁call▁begin｜>)[\s\n]*([^<\s]+)[\s\n]*
    //  (?:<\|tool_call_argument_begin\|>|<｜tool▁call▁argument▁begin｜>)
    //  ([\s\S]*?)(?:<\|tool_call_argument_end\|>|...)[\s\n]*
    //  (?:<\|tool_call_end\|>|<｜tool▁call▁end｜>)/g
    let mut pos = 0usize;
    while let Some((start, end, name_raw, args_raw)) = find_native_token(text, pos) {
        pos = end;
        let Some(resolved) = resolve_requested_tool_name(&name_raw, requested) else {
            continue;
        };
        let Some(parsed) = parse_json_or_null(args_raw.trim()) else {
            continue;
        };
        if !parsed.is_object() {
            continue;
        }
        let mut args_map = parsed.as_object().cloned().unwrap_or_default();
        normalize_deepseek_native_arguments(&mut args_map, &resolved, requested_tools);
        calls.push(json!({
            "id": format!("{id_seed}_{}", calls.len()),
            "type": "function",
            "function": {
                "name": resolved,
                "arguments": serde_json::to_string(&Value::Object(args_map)).unwrap_or_default(),
            },
        }));
        ranges.push(TextRange { start, end });
    }
}

fn find_native_token(text: &str, from: usize) -> Option<(usize, usize, String, String)> {
    let markers_begin = ["<|tool_call_begin|>", "<｜tool▁call▁begin｜>"];
    let markers_arg_begin = [
        "<|tool_call_argument_begin|>",
        "<｜tool▁call▁argument▁begin｜>",
    ];
    let markers_arg_end = [
        "<|tool_call_argument_end|>",
        "<｜tool▁call▁argument▁end｜>",
    ];
    let markers_end = ["<|tool_call_end|>", "<｜tool▁call▁end｜>"];

    let mut search = from;
    while search < text.len() {
        let begin = markers_begin
            .iter()
            .filter_map(|m| text[search..].find(m).map(|i| (search + i, m.len())))
            .min_by_key(|(s, _)| *s)?;
        let (b_start, b_len) = begin;
        let mut pos = b_start + b_len;
        // [\s\n]*
        while pos < text.len() && text[pos..].chars().next().is_some_and(|c| c.is_whitespace()) {
            pos += 1;
        }
        // ([^<\s]+)
        let name_start = pos;
        while pos < text.len() {
            let c = text[pos..].chars().next().unwrap();
            if c == '<' || c.is_whitespace() {
                break;
            }
            pos += c.len_utf8();
        }
        if pos == name_start {
            search = b_start + 1;
            continue;
        }
        let name_raw = text[name_start..pos].to_string();
        while pos < text.len() && text[pos..].chars().next().is_some_and(|c| c.is_whitespace()) {
            pos += 1;
        }
        let arg_begin = markers_arg_begin
            .iter()
            .find(|m| text[pos..].starts_with(**m));
        let Some(arg_begin) = arg_begin else {
            search = b_start + 1;
            continue;
        };
        let args_start = pos + arg_begin.len();
        // find arg_end then end marker
        let Some((arg_end_start, arg_end_len)) = markers_arg_end
            .iter()
            .filter_map(|m| text[args_start..].find(m).map(|i| (args_start + i, m.len())))
            .min_by_key(|(s, _)| *s)
        else {
            return None;
        };
        let args_raw = text[args_start..arg_end_start].to_string();
        let mut tail = arg_end_start + arg_end_len;
        while tail < text.len() && text[tail..].chars().next().is_some_and(|c| c.is_whitespace()) {
            tail += 1;
        }
        if !markers_end.iter().any(|m| text[tail..].starts_with(m)) {
            search = b_start + 1;
            continue;
        }
        let end_len = markers_end
            .iter()
            .find(|m| text[tail..].starts_with(**m))
            .unwrap()
            .len();
        return Some((b_start, tail + end_len, name_raw, args_raw));
    }
    None
}

/// `collectDsmlInvokeParameters(body)` asal.
fn collect_dsml_invoke_parameters(body: &str) -> (Map<String, Value>, bool) {
    // /<(?:(?:\|DSML\|)|(?:｜｜DSML｜｜))parameter\b([^>]*)>([\s\S]*?)
    //  (?:<\/(?:(?:\|DSML\|)|(?:｜｜DSML｜｜))parameter\s*>|
    //     <(?:(?:\|DSML\|)|(?:｜｜DSML｜｜))parameter\s*>)/gi
    let mut args = Map::new();
    let mut found = false;
    let bytes = body.as_bytes();
    let mut pos = 0usize;
    while pos < bytes.len() {
        if bytes[pos] != b'<' {
            pos += 1;
            continue;
        }
        let Some((attrs_start, attrs_end)) = parse_native_dsml_prefix(body, pos, "parameter") else {
            pos += 1;
            continue;
        };
        let attrs = &body[attrs_start..attrs_end];
        let body_start = attrs_end + 1;
        let Some(name) = get_attr(attrs, "name").filter(|n| !n.is_empty()) else {
            pos = body_start;
            continue;
        };
        // find terminator: close-tag or next open-tag
        let Some(body_end) = find_native_dsml_param_end(body, body_start) else {
            break;
        };
        let raw = body[body_start..body_end].trim();
        let value = parse_json_or_null(raw).unwrap_or_else(|| Value::String(raw.to_string()));
        args.insert(name, value);
        found = true;
        pos = body_end;
    }
    (args, found)
}

fn parse_native_dsml_prefix(text: &str, start: usize, word: &str) -> Option<(usize, usize)> {
    // <(?:\|DSML\||｜｜DSML｜｜)word\b([^>]*)>
    let pos = start + 1;
    let after_mark = parse_native_dsml_mark(text, pos)?;
    if text[after_mark..].len() < word.len()
        || !text[after_mark..after_mark + word.len()].eq_ignore_ascii_case(word)
    {
        return None;
    }
    let end_word = after_mark + word.len();
    let boundary = text[end_word..]
        .chars()
        .next()
        .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
    if !boundary {
        return None;
    }
    let gt = text[end_word..].find('>')?;
    Some((end_word, end_word + gt))
}

fn parse_native_dsml_mark(text: &str, pos: usize) -> Option<usize> {
    // \|DSML\|  (single pipe each side)
    if text[pos..].starts_with("|DSML|") {
        return Some(pos + "|DSML|".len());
    }
    // ｜｜DSML｜｜
    if let Some(after) = eat_dsml_pipe_pair(text, pos) {
        if text[after..].len() >= 4 && text[after..after + 4].eq_ignore_ascii_case("DSML") {
            if let Some(end) = eat_dsml_pipe_pair(text, after + 4) {
                return Some(end);
            }
        }
    }
    None
}

fn find_native_dsml_param_end(text: &str, from: usize) -> Option<usize> {
    // terminators: </MARKparameter\s*> or <MARKparameter\s*>
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        // close form
        if i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            if let Some(after) = parse_native_dsml_mark(text, i + 2) {
                if text[after..].len() >= "parameter".len()
                    && text[after..after + "parameter".len()].eq_ignore_ascii_case("parameter")
                {
                    let mut m = after + "parameter".len();
                    while m < bytes.len() && bytes[m].is_ascii_whitespace() {
                        m += 1;
                    }
                    if m < bytes.len() && bytes[m] == b'>' {
                        return Some(i);
                    }
                }
            }
        }
        // open form <MARKparameter\b
        if let Some(after) = parse_native_dsml_mark(text, i + 1) {
            if text[after..].len() >= "parameter".len()
                && text[after..after + "parameter".len()].eq_ignore_ascii_case("parameter")
            {
                let end_word = after + "parameter".len();
                let boundary = text[end_word..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
                if boundary {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

/// `collectDsmlInvokeCalls` asal.
fn collect_dsml_invoke_calls(
    text: &str,
    id_seed: &str,
    requested: &[RequestedName],
    requested_tools: Option<&[Value]>,
    calls: &mut Vec<Value>,
    ranges: &mut Vec<TextRange>,
) {
    // /<(?:(?:\|DSML\|)|(?:｜｜DSML｜｜))invoke\b([^>]*)>([\s\S]*?)<\/(?:... )invoke\s*>/gi
    let mut pos = 0usize;
    while let Some((start, end, body_start, body_end)) = find_dsml_invoke_block(text, pos) {
        pos = end;
        let open_attrs_start = start;
        let _ = open_attrs_start;
        // attrs are between invoke word end and first >
        let name = {
            // re-parse to get attrs
            let open = parse_native_dsml_prefix(text, start, "invoke");
            match open {
                Some((ws, we)) => get_attr(&text[ws..we], "name"),
                None => None,
            }
        };
        let Some(name) = name.filter(|n| !n.is_empty()) else {
            continue;
        };
        let Some(resolved) = resolve_requested_tool_name(&name, requested) else {
            continue;
        };
        let body = &text[body_start..body_end];
        let (mut args_map, found) = collect_dsml_invoke_parameters(body);
        if !found && !body.trim().is_empty() {
            continue;
        }
        normalize_deepseek_native_arguments(&mut args_map, &resolved, requested_tools);
        calls.push(json!({
            "id": format!("{id_seed}_{}", calls.len()),
            "type": "function",
            "function": {
                "name": resolved,
                "arguments": serde_json::to_string(&Value::Object(args_map)).unwrap_or_default(),
            },
        }));
        ranges.push(TextRange { start, end });
    }
}

fn find_dsml_invoke_block(text: &str, from: usize) -> Option<(usize, usize, usize, usize)> {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let Some((_ws, we)) = parse_native_dsml_prefix(text, i, "invoke") else {
            i += 1;
            continue;
        };
        let body_start = we + 1;
        // find </MARKinvoke\s*>
        let mut j = body_start;
        while j < bytes.len() {
            if bytes[j] == b'<' && j + 1 < bytes.len() && bytes[j + 1] == b'/' {
                if let Some(after) = parse_native_dsml_mark(text, j + 2) {
                    if text[after..].len() >= "invoke".len()
                        && text[after..after + "invoke".len()].eq_ignore_ascii_case("invoke")
                    {
                        let mut m = after + "invoke".len();
                        while m < bytes.len() && bytes[m].is_ascii_whitespace() {
                            m += 1;
                        }
                        if m < bytes.len() && bytes[m] == b'>' {
                            return Some((i, m + 1, body_start, j));
                        }
                    }
                }
            }
            j += 1;
        }
        return None;
    }
    None
}

/// `extendRangesForDsmlWrapper` asal.
fn extend_ranges_for_dsml_wrapper(text: &str, ranges: &mut Vec<TextRange>) {
    // /<(?:(?:\|DSML\|)|(?:｜｜DSML｜｜))calls\s*>[\s\S]*?<\/(?:... )calls\s*>/gi
    let mut pos = 0usize;
    while let Some((start, end)) = find_dsml_calls_wrapper(text, pos) {
        pos = end;
        if ranges.iter().any(|r| r.start >= start && r.end <= end) {
            ranges.push(TextRange { start, end });
        }
    }
}

fn find_dsml_calls_wrapper(text: &str, from: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if let Some(after) = parse_native_dsml_mark(text, i + 1) {
            if text[after..].len() >= "calls".len()
                && text[after..after + "calls".len()].eq_ignore_ascii_case("calls")
            {
                let mut m = after + "calls".len();
                while m < bytes.len() && bytes[m].is_ascii_whitespace() {
                    m += 1;
                }
                if m < bytes.len() && bytes[m] == b'>' {
                    // find close
                    let mut j = m + 1;
                    while j < bytes.len() {
                        if bytes[j] == b'<' && j + 1 < bytes.len() && bytes[j + 1] == b'/' {
                            if let Some(after2) = parse_native_dsml_mark(text, j + 2) {
                                if text[after2..].len() >= "calls".len()
                                    && text[after2..after2 + "calls".len()].eq_ignore_ascii_case("calls")
                                {
                                    let mut n = after2 + "calls".len();
                                    while n < bytes.len() && bytes[n].is_ascii_whitespace() {
                                        n += 1;
                                    }
                                    if n < bytes.len() && bytes[n] == b'>' {
                                        return Some((i, n + 1));
                                    }
                                }
                            }
                        }
                        j += 1;
                    }
                    return None;
                }
            }
        }
        i += 1;
    }
    None
}

/// `parseNativeDeepSeekCalls` asal.
fn parse_native_deepseek_calls(
    text: &str,
    id_seed: &str,
    requested_tools: Option<&[Value]>,
) -> NativeParsed {
    let requested = get_requested_tool_names(requested_tools);
    let mut calls: Vec<Value> = Vec::new();
    let mut ranges: Vec<TextRange> = Vec::new();
    collect_native_tool_call_tokens(text, id_seed, &requested, requested_tools, &mut calls, &mut ranges);
    collect_dsml_invoke_calls(text, id_seed, &requested, requested_tools, &mut calls, &mut ranges);
    if !calls.is_empty() {
        extend_ranges_for_dsml_wrapper(text, &mut ranges);
    }
    let recognized = {
        // DSML_TOKEN_RE: /<(?:(?:\|DSML\|)|(?:｜｜DSML｜｜))(?:calls|call|invoke|parameter)\b[^>]*>[^]*?<\/(?:... )(?:calls|call|invoke|parameter)\s*>/i
        // Dipersingkat setara: ada token DSML native dengan bentuk pasangan.
        has_native_dsml_token(text)
            || contains_ci(text, "<|tool_call_")
            || contains_ci(text, "<｜tool▁call▁")
    };
    if calls.is_empty() {
        return NativeParsed {
            content: text.to_string(),
            tool_calls: None,
            recognized,
        };
    }
    NativeParsed {
        content: strip_ranges(text, &ranges),
        tool_calls: Some(calls),
        recognized,
    }
}

fn has_native_dsml_token(text: &str) -> bool {
    // open: <MARK(calls|call|invoke|parameter)\b[^>]*> ... close: </MARK(same-kind-any)\s*>
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if let Some(after) = parse_native_dsml_mark(text, i + 1) {
            for word in ["calls", "call", "invoke", "parameter"] {
                if text[after..].len() >= word.len()
                    && text[after..after + word.len()].eq_ignore_ascii_case(word)
                {
                    let end_word = after + word.len();
                    let boundary = text[end_word..]
                        .chars()
                        .next()
                        .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
                    if !boundary {
                        continue;
                    }
                    let Some(gt_rel) = text[end_word..].find('>') else {
                        continue;
                    };
                    let body_start = end_word + gt_rel + 1;
                    // find any close of same family
                    let mut j = body_start;
                    while j < bytes.len() {
                        if bytes[j] == b'<' && j + 1 < bytes.len() && bytes[j + 1] == b'/' {
                            if let Some(after2) = parse_native_dsml_mark(text, j + 2) {
                                for w2 in ["calls", "call", "invoke", "parameter"] {
                                    if text[after2..].len() >= w2.len()
                                        && text[after2..after2 + w2.len()].eq_ignore_ascii_case(w2)
                                    {
                                        let mut m = after2 + w2.len();
                                        while m < bytes.len() && bytes[m].is_ascii_whitespace() {
                                            m += 1;
                                        }
                                        if m < bytes.len() && bytes[m] == b'>' {
                                            return true;
                                        }
                                    }
                                }
                            }
                        }
                        j += 1;
                    }
                }
            }
        }
        i += 1;
    }
    false
}

// ---------------------------------------------------------------------------
// Full-width DSML (parseFullWidthDsmlCalls)
// ---------------------------------------------------------------------------

struct FullWidthParsed {
    content: String,
    tool_calls: Option<Vec<Value>>,
    recognized: bool,
}

/// `extractFullWidthDsmlArgs(body)` asal.
fn extract_full_width_dsml_args(body: &str) -> Map<String, Value> {
    // /<(?:｜｜DSML｜｜|\|DSML\|)\s*parameter\s+name=["']([^"']+)["'][^>]*>([\s\S]*?)
    //  (?:<\/?(?:｜｜DSML｜｜|\|DSML\|)\s*parameter\s*>|
    //     (?=<(?:｜｜DSML｜｜|\|DSML\|)\s*parameter\s+name=|
    //          <\/(?:｜｜DSML｜｜|\|DSML\|)\s*invoke\s*>))/g
    let mut args = Map::new();
    let bytes = body.as_bytes();
    let mut pos = 0usize;
    while pos < bytes.len() {
        if bytes[pos] != b'<' {
            pos += 1;
            continue;
        }
        let Some((name, value_start)) = parse_fullwidth_param_open(body, pos) else {
            pos += 1;
            continue;
        };
        let Some(value_end) = find_fullwidth_param_end(body, value_start) else {
            break;
        };
        let raw = body[value_start..value_end].trim();
        let value = parse_json_or_null(raw).unwrap_or_else(|| Value::String(raw.to_string()));
        args.insert(name, value);
        pos = value_end;
    }
    if !args.is_empty() {
        return args;
    }
    let trimmed_body = body.trim();
    let trimmed_body = if trimmed_body.is_empty() { "{}" } else { trimmed_body };
    if let Some(parsed) = parse_json_or_null(trimmed_body) {
        if let Value::Object(map) = parsed {
            return map;
        }
    }
    args
}



fn parse_fullwidth_param_open(text: &str, start: usize) -> Option<(String, usize)> {
    // <MARK\s*parameter\s+name=["']([^"']+)["'][^>]*>
    let after_mark = parse_fullwidth_mark(text, start + 1)?;
    let bytes = text.as_bytes();
    let mut k = after_mark;
    while k < text.len() && bytes[k].is_ascii_whitespace() {
        k += 1;
    }
    if text[k..].len() < "parameter".len()
        || !text[k..k + "parameter".len()].eq_ignore_ascii_case("parameter")
    {
        return None;
    }
    let mut m = k + "parameter".len();
    // \s+ required
    if m >= bytes.len() || !bytes[m].is_ascii_whitespace() {
        return None;
    }
    while m < bytes.len() && bytes[m].is_ascii_whitespace() {
        m += 1;
    }
    if text[m..].len() < "name".len() || !text[m..m + 4].eq_ignore_ascii_case("name") {
        return None;
    }
    m += 4;
    while m < bytes.len() && bytes[m].is_ascii_whitespace() {
        m += 1;
    }
    if m >= bytes.len() || bytes[m] != b'=' {
        return None;
    }
    m += 1;
    while m < bytes.len() && bytes[m].is_ascii_whitespace() {
        m += 1;
    }
    if m >= bytes.len() || (bytes[m] != b'"' && bytes[m] != b'\'') {
        return None;
    }
    let quote = bytes[m];
    m += 1;
    let name_start = m;
    while m < bytes.len() && bytes[m] != quote {
        m += 1;
    }
    if m >= bytes.len() {
        return None;
    }
    let name = text[name_start..m].to_string();
    m += 1;
    let gt = text[m..].find('>')?;
    Some((name, m + gt + 1))
}

fn parse_fullwidth_mark(text: &str, pos: usize) -> Option<usize> {
    // ｜｜DSML｜｜
    if let Some(after) = eat_dsml_pipe_pair(text, pos) {
        if text[after..].len() >= 4 && text[after..after + 4].eq_ignore_ascii_case("DSML") {
            if let Some(end) = eat_dsml_pipe_pair(text, after + 4) {
                return Some(end);
            }
        }
    }
    // |DSML|
    if text[pos..].starts_with("|DSML|") {
        return Some(pos + "|DSML|".len());
    }
    None
}

fn find_fullwidth_param_end(text: &str, from: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        // terminator 1: <\/?MARK\s*parameter\s*>
        let mut pos = i + 1;
        if pos < bytes.len() && bytes[pos] == b'/' {
            if let Some(after) = parse_fullwidth_mark(text, pos + 1) {
                let mut k = after;
                while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if text[k..].len() >= "parameter".len()
                    && text[k..k + "parameter".len()].eq_ignore_ascii_case("parameter")
                {
                    let mut m = k + "parameter".len();
                    while m < bytes.len() && bytes[m].is_ascii_whitespace() {
                        m += 1;
                    }
                    if m < bytes.len() && bytes[m] == b'>' {
                        return Some(i);
                    }
                }
            }
        }
        // lookahead: <MARK\s*parameter\s+name=
        if let Some(after) = parse_fullwidth_mark(text, i + 1) {
            let mut k = after;
            while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                k += 1;
            }
            if text[k..].len() >= "parameter".len()
                && text[k..k + "parameter".len()].eq_ignore_ascii_case("parameter")
            {
                let mut m = k + "parameter".len();
                let had_ws = m < bytes.len() && bytes[m].is_ascii_whitespace();
                while m < bytes.len() && bytes[m].is_ascii_whitespace() {
                    m += 1;
                }
                if had_ws
                    && text[m..].len() >= 5
                    && text[m..m + 5].eq_ignore_ascii_case("name=")
                {
                    return Some(i);
                }
            }
        }
        // lookahead: </MARK\s*invoke\s*>
        if i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            if let Some(after) = parse_fullwidth_mark(text, i + 2) {
                let mut k = after;
                while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if text[k..].len() >= "invoke".len()
                    && text[k..k + "invoke".len()].eq_ignore_ascii_case("invoke")
                {
                    let mut m = k + "invoke".len();
                    while m < bytes.len() && bytes[m].is_ascii_whitespace() {
                        m += 1;
                    }
                    if m < bytes.len() && bytes[m] == b'>' {
                        return Some(i);
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// `parseFullWidthDsmlCalls` asal.
fn parse_full_width_dsml_calls(
    text: &str,
    id_seed: &str,
    requested_tools: Option<&[Value]>,
) -> FullWidthParsed {
    // marker /<(?:(?:｜｜DSML｜｜)|(?:\|DSML\|))/
    let has_marker = {
        let bytes = text.as_bytes();
        let mut found = false;
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'<' && parse_fullwidth_mark(text, i + 1).is_some() {
                found = true;
                break;
            }
            i += 1;
        }
        found
    };
    if !has_marker {
        return FullWidthParsed {
            content: text.to_string(),
            tool_calls: None,
            recognized: false,
        };
    }

    let requested = get_requested_tool_names(requested_tools);
    let tools_slice = requested_tools.unwrap_or(&[]);
    let nonce = get_tool_nonce(requested_tools);
    let mut calls: Vec<Value> = Vec::new();
    let mut ranges: Vec<TextRange> = Vec::new();
    let mut saw_invoke_tag = false;
    let mut rejected_invoke = false;

    // invokeRe /<(?<dsml>｜｜DSML｜｜|\|DSML\|)\s*invoke\s+name=["']([^"']+)["']\s*>([\s\S]*?)<\/\k<dsml>\s*invoke\s*>/g
    let mut pos = 0usize;
    while let Some((start, end, raw_name, body_start, body_end, _mark)) =
        find_fullwidth_invoke(text, pos)
    {
        pos = end;
        saw_invoke_tag = true;
        let Some(resolved) = resolve_requested_tool_name(&raw_name, &requested) else {
            rejected_invoke = true;
            continue;
        };
        if nonce.is_empty() {
            rejected_invoke = true;
            continue;
        }
        let body = &text[body_start..body_end];
        let parsed_args = extract_full_width_dsml_args(body);
        let nested_args = parsed_args
            .get("arguments")
            .and_then(|v| v.as_object().cloned());
        let emitted_nonce = parsed_args
            .get("_nonce")
            .cloned()
            .or_else(|| nested_args.as_ref().and_then(|n| n.get("_nonce").cloned()));
        if emitted_nonce.as_ref().and_then(|v| v.as_str()) != Some(nonce.as_str()) {
            rejected_invoke = true;
            continue;
        }
        let args_map: Map<String, Value> = if let Some(nested) = &nested_args {
            let mut rest = nested.clone();
            rest.remove("_nonce");
            rest
        } else {
            let mut rest = parsed_args.clone();
            rest.remove("_nonce");
            rest.remove("name");
            rest
        };
        if !validate_tool_arguments(tools_slice, &resolved, &Value::Object(args_map.clone())) {
            rejected_invoke = true;
            continue;
        }
        calls.push(json!({
            "id": format!("{id_seed}_{}", calls.len()),
            "type": "function",
            "function": {
                "name": resolved,
                "arguments": serde_json::to_string(&Value::Object(args_map)).unwrap_or_default(),
            },
        }));
        ranges.push(TextRange { start, end });
    }

    if rejected_invoke || calls.is_empty() {
        return FullWidthParsed {
            content: text.to_string(),
            tool_calls: None,
            recognized: saw_invoke_tag,
        };
    }

    // callsEnvelope /<\/?(?:｜｜DSML｜｜|\|DSML\|)\s*calls\s*>/g
    for (s, e) in find_fullwidth_calls_envelope_tags(text) {
        ranges.push(TextRange { start: s, end: e });
    }
    FullWidthParsed {
        content: strip_ranges(text, &ranges),
        tool_calls: Some(calls),
        recognized: true,
    }
}

fn find_fullwidth_invoke(
    text: &str,
    from: usize,
) -> Option<(usize, usize, String, usize, usize, String)> {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let Some((mark_text, after_mark)) = parse_fullwidth_mark_with_text(text, i + 1) else {
            i += 1;
            continue;
        };
        let mut k = after_mark;
        while k < bytes.len() && bytes[k].is_ascii_whitespace() {
            k += 1;
        }
        if text[k..].len() < "invoke".len()
            || !text[k..k + "invoke".len()].eq_ignore_ascii_case("invoke")
        {
            i += 1;
            continue;
        }
        let mut m = k + "invoke".len();
        // \s+name=
        if m >= bytes.len() || !bytes[m].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        while m < bytes.len() && bytes[m].is_ascii_whitespace() {
            m += 1;
        }
        if text[m..].len() < 5 || !text[m..m + 5].eq_ignore_ascii_case("name=") {
            i += 1;
            continue;
        }
        m += 5;
        if m >= bytes.len() || (bytes[m] != b'"' && bytes[m] != b'\'') {
            i += 1;
            continue;
        }
        let quote = bytes[m];
        m += 1;
        let name_start = m;
        while m < bytes.len() && bytes[m] != quote {
            m += 1;
        }
        if m >= bytes.len() {
            return None;
        }
        let raw_name = text[name_start..m].to_string();
        m += 1;
        while m < bytes.len() && bytes[m].is_ascii_whitespace() {
            m += 1;
        }
        if m >= bytes.len() || bytes[m] != b'>' {
            i += 1;
            continue;
        }
        let body_start = m + 1;
        // find </mark\s*invoke\s*> with same mark text
        let mut j = body_start;
        while j < bytes.len() {
            if bytes[j] == b'<' && j + 1 < bytes.len() && bytes[j + 1] == b'/' {
                if text[j + 2..].starts_with(&mark_text) {
                    let mut n = j + 2 + mark_text.len();
                    while n < bytes.len() && bytes[n].is_ascii_whitespace() {
                        n += 1;
                    }
                    if text[n..].len() >= "invoke".len()
                        && text[n..n + "invoke".len()].eq_ignore_ascii_case("invoke")
                    {
                        let mut p = n + "invoke".len();
                        while p < bytes.len() && bytes[p].is_ascii_whitespace() {
                            p += 1;
                        }
                        if p < bytes.len() && bytes[p] == b'>' {
                            return Some((i, p + 1, raw_name, body_start, j, mark_text));
                        }
                    }
                }
            }
            j += 1;
        }
        return None;
    }
    None
}

fn parse_fullwidth_mark_with_text(text: &str, pos: usize) -> Option<(String, usize)> {
    if let Some(after) = eat_dsml_pipe_pair(text, pos) {
        if text[after..].len() >= 4 && text[after..after + 4].eq_ignore_ascii_case("DSML") {
            if let Some(end) = eat_dsml_pipe_pair(text, after + 4) {
                return Some((text[pos..end].to_string(), end));
            }
        }
    }
    if text[pos..].starts_with("|DSML|") {
        return Some(("|DSML|".to_string(), pos + "|DSML|".len()));
    }
    None
}

fn find_fullwidth_calls_envelope_tags(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let mut pos = i + 1;
        if pos < bytes.len() && bytes[pos] == b'/' {
            pos += 1;
        }
        if let Some(after) = parse_fullwidth_mark(text, pos) {
            let mut k = after;
            while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                k += 1;
            }
            if text[k..].len() >= "calls".len()
                && text[k..k + "calls".len()].eq_ignore_ascii_case("calls")
            {
                let mut m = k + "calls".len();
                while m < bytes.len() && bytes[m].is_ascii_whitespace() {
                    m += 1;
                }
                if m < bytes.len() && bytes[m] == b'>' {
                    out.push((i, m + 1));
                    i = m + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

// ---------------------------------------------------------------------------
// Public parser (parseDeepSeekToolCalls)
// ---------------------------------------------------------------------------

/// Hasil `parseDeepSeekToolCalls` asal: `{content, toolCalls}`.
#[derive(Debug, Clone)]
pub struct ParseDeepSeekResult {
    pub content: String,
    pub tool_calls: Option<Vec<Value>>,
}

/// `parseDeepSeekToolCalls(text, idSeed, requestedTools)` asal.
pub fn parse_deepseek_tool_calls(
    text_in: Option<&str>,
    id_seed: &str,
    requested_tools: Option<&[Value]>,
) -> ParseDeepSeekResult {
    let Some(raw_text) = text_in else {
        return ParseDeepSeekResult {
            content: String::new(),
            tool_calls: None,
        };
    };
    if raw_text.is_empty() {
        return ParseDeepSeekResult {
            content: String::new(),
            tool_calls: None,
        };
    }
    let mut text = strip_trailing_disclaimer(raw_text);

    let tools_slice: &[Value] = requested_tools.unwrap_or(&[]);
    let requested = get_requested_tool_names(requested_tools);

    let dsml_parsed = if has_dsml_tags(&text) {
        Some(parse_dsml_blocks(&text, &requested))
    } else {
        None
    };
    let dsml = dsml_parsed
        .as_ref()
        .filter(|d| !d.calls.is_empty());

    let mut dsml_owned: Option<DsmlParsed> = None;
    if dsml.is_none() {
        let has_tag_block = contains_ci(&text, "<tool") && {
            // /<tool\b|<tool:/ — approximated: "<tool" followed by word-boundary or ':'
            text.to_lowercase().contains("<tool")
        };
        let claims = |tool_calls: &Option<Vec<Value>>| -> bool {
            tool_calls.as_ref().is_some_and(|c| !c.is_empty()) || !has_tag_block
        };

        let fork_dsml = parse_full_width_dsml_calls(&text, id_seed, requested_tools);
        if fork_dsml.recognized && claims(&fork_dsml.tool_calls) {
            let parsed = ParsedToolCallsLike {
                content: fork_dsml.content,
                tool_calls: fork_dsml.tool_calls,
            };
            let (out, _reset) = finalize_parsed_tool_calls(&text, &parsed, tools_slice);
            return ParseDeepSeekResult {
                content: out.content,
                tool_calls: out.tool_calls,
            };
        }

        let native = parse_native_deepseek_calls(&text, id_seed, requested_tools);
        if native.recognized && claims(&native.tool_calls) {
            let parsed = ParsedToolCallsLike {
                content: native.content,
                tool_calls: native.tool_calls,
            };
            let (out, _reset) = finalize_parsed_tool_calls(&text, &parsed, tools_slice);
            return ParseDeepSeekResult {
                content: out.content,
                tool_calls: out.tool_calls,
            };
        }
        text = normalize_deepseek_markup(&text);
    } else {
        dsml_owned = dsml_parsed;
    }

    let tokens = tokenize_tool_tags(&text);
    if tokens.is_empty() && dsml_owned.is_none() {
        let canonical = parse_tool_calls_from_text(&text, id_seed, requested_tools);
        let parsed = ParsedToolCallsLike {
            content: canonical.content,
            tool_calls: canonical.tool_calls,
        };
        let (out, _reset) = finalize_parsed_tool_calls(&text, &parsed, tools_slice);
        return ParseDeepSeekResult {
            content: out.content,
            tool_calls: out.tool_calls,
        };
    }

    let schema_map = build_schema_param_map(requested_tools);
    let blocks = pair_tool_blocks(&tokens, text.len());

    let is_leaf = |block: &ToolBlock, all: &[ToolBlock]| -> bool {
        !all.iter().any(|o| {
            !(std::ptr::eq(o, block))
                && o.open.start >= block.inner_start
                && o.close.end <= block.inner_end
        })
    };
    // ptr::eq di atas tidak stabil antar clone; gunakan perbandingan posisi.
    let is_leaf_pos = |block: &ToolBlock| -> bool {
        !blocks.iter().any(|o| {
            !(o.open.start == block.open.start && o.close.end == block.close.end)
                && o.open.start >= block.inner_start
                && o.close.end <= block.inner_end
        })
    };
    let _ = is_leaf;

    struct Found {
        start: usize,
        end: usize,
        call: ExtractedCall,
    }
    let mut found: Vec<Found> = Vec::new();
    let nonce = get_tool_nonce(requested_tools);

    let mut leaf_blocks: Vec<&ToolBlock> = blocks.iter().filter(|b| is_leaf_pos(b)).collect();
    leaf_blocks.sort_by_key(|b| b.open.start);

    for block in leaf_blocks {
        let tag_name = if !block.open.suffix.is_empty() {
            block.open.suffix.clone()
        } else {
            get_attr(&block.open.attrs, "name")
                .or_else(|| get_attr(&block.open.attrs, "id"))
                .unwrap_or_default()
        };
        let inner_raw = &text[block.inner_start..block.inner_end];
        let inner = scrub_dsml_any_tags(inner_raw);
        let Some(call) = extract_call(&tag_name, &inner, &requested, &schema_map) else {
            continue;
        };

        if !nonce.is_empty() {
            if let Some(parsed) = parse_loose_json_object(&inner) {
                if parsed.get("name").and_then(|v| v.as_str()).is_some() {
                    if let Some(emitted_nonce) = parsed.get("_nonce") {
                        if emitted_nonce.as_str() != Some(nonce.as_str()) {
                            continue;
                        }
                    }
                }
            }
        }

        found.push(Found {
            start: block.open.start,
            end: block.close.end,
            call,
        });
    }

    let mut dsml_strip: Vec<TextRange> = Vec::new();
    if let Some(dsml) = &dsml_owned {
        dsml_strip = dsml.strip.clone();
        for d in &dsml.calls {
            found.push(Found {
                start: d.start,
                end: d.end,
                call: ExtractedCall {
                    name: d.name.clone(),
                    arguments: to_arguments_string(Some(&Value::Object(d.args.clone()))),
                },
            });
        }
    }

    if found.is_empty() {
        return ParseDeepSeekResult {
            content: text,
            tool_calls: None,
        };
    }

    found.sort_by_key(|f| f.start);
    let mut tool_calls: Vec<Value> = Vec::new();
    let mut accepted_ranges: Vec<TextRange> = Vec::new();
    for f in &found {
        tool_calls.push(json!({
            "id": format!("{id_seed}_{}", tool_calls.len()),
            "type": "function",
            "function": {"name": f.call.name, "arguments": f.call.arguments},
        }));
        accepted_ranges.push(TextRange {
            start: f.start,
            end: f.end,
        });
    }

    let within = |tok: &TagToken| -> bool {
        accepted_ranges.iter().any(|r| tok.start >= r.start && tok.end <= r.end)
    };
    let mut ranges: Vec<TextRange> = Vec::new();
    ranges.extend(accepted_ranges.iter().cloned());
    ranges.extend(dsml_strip.iter().cloned());
    for t in tokens.iter().filter(|t| !within(t)) {
        ranges.push(TextRange {
            start: t.start,
            end: t.end,
        });
    }

    let mut content = strip_ranges(&text, &ranges);
    if !tool_calls.is_empty() {
        content = strip_leftover_tool_markup(&content);
        content = collapse_newlines_3plus(&content).trim().to_string();
    }

    let parsed = ParsedToolCallsLike {
        content,
        tool_calls: Some(tool_calls),
    };
    let (out, _reset) = finalize_bound_calls(&text, &parsed, tools_slice);
    ParseDeepSeekResult {
        content: out.content,
        tool_calls: out.tool_calls,
    }
}

fn strip_leftover_tool_markup(content: &str) -> String {
    // .replace(/<parameter\b[^>]*>[\s\S]*?(?:<\/parameter>|$)/gi, "")
    // .replace(/<\/?(?:parameter|invoke|tool|calls|tool_calls|function_calls)\b[^>]*>/gi, "")
    let after_params = strip_parameter_leftovers(content);
    strip_vocab_tags(&after_params)
}

fn strip_parameter_leftovers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(open_end) = match_parameter_open_any(text, i) {
                // find </parameter> or end
                let rest = &text[open_end..];
                let lower = rest.to_lowercase();
                if let Some(rel) = lower.find("</parameter") {
                    // consume through closing > if present
                    let after_close_word = open_end + rel + "</parameter".len();
                    let gt = text[after_close_word..].find('>').map(|g| after_close_word + g + 1);
                    i = gt.unwrap_or(text.len());
                    continue;
                } else {
                    break; // to end
                }
            }
        }
        let ch_len = utf8_len(text, i);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

fn match_parameter_open_any(text: &str, pos: usize) -> Option<usize> {
    let after = pos + 1;
    if text[after..].len() < "parameter".len()
        || !text[after..after + "parameter".len()].eq_ignore_ascii_case("parameter")
    {
        return None;
    }
    let end_word = after + "parameter".len();
    let boundary = text[end_word..]
        .chars()
        .next()
        .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
    if !boundary {
        return None;
    }
    let gt = text[end_word..].find('>')?;
    Some(end_word + gt + 1)
}

fn strip_vocab_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(end) = parse_vocab_tag(text, i) {
                i = end;
                continue;
            }
        }
        let ch_len = utf8_len(text, i);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

fn parse_vocab_tag(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut pos = start + 1;
    if pos < bytes.len() && bytes[pos] == b'/' {
        pos += 1;
    }
    for word in ["parameter", "invoke", "tool", "calls", "tool_calls", "function_calls"] {
        if text[pos..].len() >= word.len()
            && text[pos..pos + word.len()].eq_ignore_ascii_case(word)
        {
            let end_word = pos + word.len();
            let boundary = text[end_word..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
            if boundary {
                let gt = text[end_word..].find('>')?;
                return Some(end_word + gt + 1);
            }
        }
    }
    None
}

fn collapse_newlines_3plus(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run = 0usize;
    for ch in text.chars() {
        if ch == '\n' {
            run += 1;
            if run <= 2 {
                out.push(ch);
            }
        } else {
            run = 0;
            out.push(ch);
        }
    }
    out
}

pub fn module_name() -> &'static str {
    "open-sse/translator/deepseekWebTools.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bash_tool() -> Vec<Value> {
        vec![json!({
            "type": "function",
            "function": {
                "name": "bash",
                "description": "Run shell",
                "parameters": {
                    "type": "object",
                    "properties": {"command": {"type": "string"}},
                    "required": ["command"],
                }
            }
        })]
    }

    #[test]
    fn prompt_contains_nonce_and_rules() {
        let tools = bash_tool();
        let prompt = serialize_deepseek_tool_prompt(Some(&tools));
        let nonce = get_tool_nonce(Some(&tools));
        assert!(prompt.contains(&nonce));
        assert!(prompt.contains("Available tools:"));
        assert!(prompt.contains("- bash: Run shell"));
        assert!(prompt.contains("\"_nonce\""));
        assert!(serialize_deepseek_tool_prompt(None).is_empty());
        assert!(serialize_deepseek_tool_prompt(Some(&[])).is_empty());
    }

    #[test]
    fn conversation_prompt_replays_tool_history() {
        let messages = vec![
            json!({"role": "system", "content": "SYS"}),
            json!({"role": "user", "content": "do X"}),
            json!({"role": "assistant", "content": "", "tool_calls": [
                {"id": "c1", "function": {"name": "bash", "arguments": "{\"command\":\"ls\"}"}}
            ]}),
            json!({"role": "tool", "tool_call_id": "c1", "content": "out.txt"}),
        ];
        let prompt = build_tool_conversation_prompt(&messages, "TOOLPROMPT");
        assert!(prompt.contains("SYS"));
        assert!(prompt.contains("User: do X"));
        assert!(prompt.contains("<tool>{\"name\": \"bash\", \"arguments\": {\"command\":\"ls\"}}</tool>"));
        assert!(prompt.contains("Tool result (bash): out.txt"));
        assert!(prompt.contains("Continue the task"));
    }

    #[test]
    fn parses_canonical_tool_block() {
        let tools = bash_tool();
        let nonce = get_tool_nonce(Some(&tools));
        let text = format!(
            "Let me run.\n<tool>{{\"name\": \"bash\", \"arguments\": {{\"command\": \"ls\"}}, \"_nonce\": \"{nonce}\"}}</tool>\nDone."
        );
        let result = parse_deepseek_tool_calls(Some(&text), "call", Some(&tools));
        let calls = result.tool_calls.expect("tool call parsed");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0]["id"], "call_0");
        assert_eq!(calls[0]["function"]["name"], "bash");
        // _nonce stripped by finalize (bound path strips when present at args top)
        let args: Value = serde_json::from_str(calls[0]["function"]["arguments"].as_str().unwrap()).unwrap();
        assert_eq!(args["command"], "ls");
        assert!(result.content.contains("Let me run."));
        assert!(!result.content.contains("<tool>"));
    }

    #[test]
    fn rejects_wrong_nonce() {
        let tools = bash_tool();
        let text = "<tool>{\"name\": \"bash\", \"arguments\": {\"command\": \"ls\"}, \"_nonce\": \"wrongnonce\"}</tool>";
        let result = parse_deepseek_tool_calls(Some(text), "call", Some(&tools));
        assert!(result.tool_calls.is_none());
    }

    #[test]
    fn parses_tag_suffix_and_name_attr() {
        let tools = bash_tool();
        let suffix = parse_deepseek_tool_calls(
            Some("<tool:bash>{\"command\": \"pwd\"}</tool>"),
            "call",
            Some(&tools),
        );
        let calls = suffix.tool_calls.expect("suffix parsed");
        assert_eq!(calls[0]["function"]["name"], "bash");

        let attr = parse_deepseek_tool_calls(
            Some("<tool name=\"bash\">{\"command\": \"whoami\"}</tool>"),
            "call",
            Some(&tools),
        );
        let calls = attr.tool_calls.expect("attr parsed");
        assert_eq!(calls[0]["function"]["name"], "bash");
    }

    #[test]
    fn malformed_detection_reexported() {
        assert!(has_malformed_deepseek_tool_markup("<tool:bash>"));
        assert!(!has_malformed_deepseek_tool_markup("hello"));
    }

    #[test]
    fn empty_and_plain_text() {
        let tools = bash_tool();
        assert_eq!(parse_deepseek_tool_calls(None, "call", Some(&tools)).content, "");
        let plain = parse_deepseek_tool_calls(Some("just text"), "call", Some(&tools));
        assert!(plain.tool_calls.is_none());
        assert_eq!(plain.content, "just text");
    }
}
