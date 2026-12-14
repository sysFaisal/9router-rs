//! Port dari 9router `open-sse/translator/request/antigravity-to-openai.js`.
//! Convert Antigravity request to OpenAI format. Body asal:
//! `{ project, model, userAgent, requestType, requestId,
//!   request: { contents, systemInstruction, tools, toolConfig,
//!              generationConfig, sessionId } }`.
//! Mapping nama JS->Rust: `antigravityToOpenAIRequest` ->
//! `antigravity_to_open_ai_request`, `normalizeSchemaTypes` ->
//! `normalize_schema_types`, `convertContent` -> `convert_content`,
//! `extractText` -> `extract_text`.
//!
//! Registrasi dilakukan eksplisit oleh [`super::super::init_translators`]
//! via [`register_antigravity_openai_request`] (akhir file asal:
//! `register(FORMATS.ANTIGRAVITY, FORMATS.OPENAI,
//! antigravityToOpenAIRequest, null)`).
//!
//! Dependensi asal (import persis): `adjustMaxTokens`
//! (`../formats/maxTokens.js`), `encodeDataUri` (`../concerns/image.js`),
//! `budgetToEffort` (`../concerns/thinking.js`), `collapseTextParts`
//! (`../concerns/message.js`), `AntigravityInlineDataError`
//! (`../errors.js`), `ROLE`/`GEMINI_ROLE`/`OPENAI_BLOCK`
//! (`../schema/index.js`) — semuanya sudah terport dan dipakai apa adanya.
//!
//! Perbedaan yang dipaksa bahasa (JS `undefined` tidak punya beda di
//! `serde_json::Value`): field yang hilang menjadi `Value::Null` dan tetap
//! ditulis di object hasil (di JS `undefined` hilang saat JSON.stringify,
//! kecuali di dalam template string — khusus fallback id
//! `` `call_${name}` `` mengikuti `String(name)` JS: name hilang ->
//! `"call_undefined"`); cek `!== undefined` asal diterjemahkan sebagai
//! keberadaan key (`get(..).is_some()`, termasuk null) persis semantik JS;
//! gerbang truthiness JS dipertahankan (`js_truthy`: string kosong, 0,
//! false, null falsy; object/array truthy walau kosong). Urutan key JSON
//! mengikuti urutan insert asal persis (serde_json `preserve_order` di
//! crate root).
//!
//! ponytail (perbedaan yang dipaksa bahasa, menunjuk file asal):
//! - `throw new AntigravityInlineDataError(...)` pada path inlineData asal:
//!   fungsi dalam [`antigravity_to_open_ai_request_inner`] mengembalikan
//!   `Err(pesan)` dengan pesan persis asal (`"Invalid inline data
//!   payload"`, `"Invalid inline text data or charset"`,
//!   `"Unsupported inline data media type"`), karena port
//!   [`AntigravityInlineDataError`] di `translator/errors.rs` adalah unit
//!   struct tanpa field message (JS `errors.js` asal membawa message dari
//!   konstruktor). API publik [`antigravity_to_open_ai_request`]
//!   memetakan error itu ke `AntigravityInlineDataError` supaya pemanggil
//!   bisa membedakannya seperti `instanceof` di JS; closure registrasi
//!   memakai inner dan `panic!` dengan pesan persis (pola sama seperti
//!   `response/commandcode-to-openai.rs`) karena signature registry
//!   [`RequestFn`](super::super::RequestFn) tidak punya jalur `Result`.
//!   Upgrade path: tambahkan field message ke `errors.rs` lalu satukan
//!   kedua jalur itu, atau beri RequestFn jalur `Result`.
//! - `atob(data)` + `new TextDecoder(charset, { fatal: true })` asal:
//!   decode base64 mengikuti `atob` (whitespace ASCII dihapus; karakter
//!   di luar alfabet atau data setelah `=` Padding ditolak; panjang
//!   efektif %4==1 tanpa padding ditolak) lalu decode `fatal` sebagai
//!   UTF-8. Charset selain label UTF-8 (`utf-8`/`utf8`, case-insensitive
//!   mengikuti label WHATWG) ditolak dengan error yang sama persis
//!   `"Invalid inline text data or charset"` — Rust std hanya punya
//!   UTF-8 tanpa crate encoding baru. Upgrade path: tambahkan crate
//!   encoding saat dependency itu disetujui.
//! - `encodeDataUri(mime, data)` asal selalu memakai mime hasil
//!   normalisasi lokal (`mime`); di Rust [`encode_data_uri`]
//!   concerns/image dipakai persis.

use serde_json::{json, Map, Value};

use crate::open_sse_translator::concerns_image::encode_data_uri;
use crate::open_sse_translator::concerns_message::collapse_text_parts;
use crate::open_sse_translator::concerns_thinking::budget_to_effort;
use crate::open_sse_translator::errors::AntigravityInlineDataError;
use crate::open_sse_translator::formats::max_tokens::adjust_max_tokens;
use crate::open_sse_translator::formats::FORMATS;
use crate::open_sse_translator::schema::{GEMINI_ROLE, OPENAI_BLOCK, ROLE};

/// JS truthiness untuk `Value` (untuk gerbang `if (req.generationConfig)`
/// asal): object/array truthy walau kosong; string kosong, 0, false,
/// null falsy.
fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn js_truthy_opt(v: Option<&Value>) -> bool {
    v.is_some_and(js_truthy)
}

/// `String(x)` JS untuk template `` `call_${x}` `` dan koersi `+=`/`join`:
/// string apa adanya; null -> "null"; tidak ada/undefined -> "undefined";
/// array -> join "," (elemen null kosong); object -> "[object Object]".
fn js_template_string(v: Option<&Value>) -> String {
    match v {
        None => "undefined".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) => "null".to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Array(a)) => a
            .iter()
            .map(|e| {
                if e.is_null() {
                    String::new()
                } else {
                    js_template_string(Some(e))
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".to_string(),
    }
}

/// `JSON.stringify(v || {})` asal.
fn stringify_or_empty_obj(v: Option<&Value>) -> String {
    match v {
        Some(x) if js_truthy(x) => {
            serde_json::to_string(x).unwrap_or_else(|_| "{}".to_string())
        }
        _ => "{}".to_string(),
    }
}

/// Convert Antigravity request to OpenAI format
/// (`antigravityToOpenAIRequest` asal). Path `throw` inlineData asal
/// menjadi `Err(AntigravityInlineDataError)` (lihat header file).
pub fn antigravity_to_open_ai_request(
    model: &str,
    body: &Value,
    stream: bool,
) -> Result<Value, AntigravityInlineDataError> {
    antigravity_to_open_ai_request_inner(model, body, stream)
        .map_err(|_| AntigravityInlineDataError)
}

/// Bentuk dalam dengan pesan error persis asal (lihat header file).
fn antigravity_to_open_ai_request_inner(
    model: &str,
    body: &Value,
    stream: bool,
) -> Result<Value, &'static str> {
    // `const req = body.request || body;`
    let req: &Value = match body.get("request").filter(|v| js_truthy(v)) {
        Some(r) => r,
        None => body,
    };

    let mut result = Map::new();
    result.insert("model".to_string(), Value::from(model));
    result.insert("messages".to_string(), Value::Array(Vec::new()));
    result.insert("stream".to_string(), Value::from(stream));

    // Generation config
    if req.get("generationConfig").is_some_and(js_truthy) {
        let config = req.get("generationConfig").cloned().unwrap_or(Value::Null);
        if config.get("maxOutputTokens").is_some_and(js_truthy) {
            let temp_body = match req.get("tools") {
                Some(tools) => json!({
                    "max_tokens": config.get("maxOutputTokens").cloned().unwrap_or(Value::Null),
                    "tools": tools.clone()
                }),
                None => json!({
                    "max_tokens": config.get("maxOutputTokens").cloned().unwrap_or(Value::Null)
                }),
            };
            let adjusted = adjust_max_tokens(&temp_body, None);
            result.insert("max_tokens".to_string(), Value::from(adjusted));
        }
        // `config.temperature !== undefined` — key hadir (termasuk null).
        if config.get("temperature").is_some() {
            result.insert(
                "temperature".to_string(),
                config.get("temperature").cloned().unwrap(),
            );
        }
        if config.get("topP").is_some() {
            result.insert("top_p".to_string(), config.get("topP").cloned().unwrap());
        }
        if config.get("topK").is_some() {
            result.insert("top_k".to_string(), config.get("topK").cloned().unwrap());
        }

        // Thinking config -> reasoning_effort
        if config.get("thinkingConfig").is_some_and(js_truthy) {
            let budget = config
                .get("thinkingConfig")
                .and_then(|t| t.get("thinkingBudget"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            // `budgetToEffort(config.thinkingConfig.thinkingBudget || 0)`
            if let Some(effort) = budget_to_effort(budget) {
                result.insert("reasoning_effort".to_string(), Value::from(effort));
            }
        }
    }

    // System instruction
    if req.get("systemInstruction").is_some_and(js_truthy) {
        let system_text = extract_text(req.get("systemInstruction").unwrap());
        if !system_text.is_empty() {
            if let Some(messages) =
                result.get_mut("messages").and_then(|m| m.as_array_mut())
            {
                let mut msg = Map::new();
                msg.insert("role".to_string(), Value::from(ROLE::SYSTEM));
                msg.insert("content".to_string(), Value::from(system_text));
                messages.push(Value::Object(msg));
            }
        }
    }

    // Convert contents to messages
    if let Some(contents) = req.get("contents").and_then(|c| c.as_array()) {
        for content in contents {
            match convert_content(content)? {
                Some(Value::Array(converted)) => {
                    if let Some(messages) =
                        result.get_mut("messages").and_then(|m| m.as_array_mut())
                    {
                        messages.extend(converted);
                    }
                }
                Some(single) => {
                    if let Some(messages) =
                        result.get_mut("messages").and_then(|m| m.as_array_mut())
                    {
                        messages.push(single);
                    }
                }
                None => {}
            }
        }
    }

    // Tools
    if let Some(tools) = req.get("tools").and_then(|t| t.as_array()) {
        let mut out_tools: Vec<Value> = Vec::new();
        for tool in tools {
            // `if (tool.functionDeclarations)` — truthiness JS atas fieldnya.
            if let Some(decls) = tool
                .get("functionDeclarations")
                .filter(|v| js_truthy(v))
                .and_then(|v| v.as_array().cloned())
            {
                for func in &decls {
                    let description = func
                        .get("description")
                        .filter(|v| js_truthy(v))
                        .cloned()
                        .unwrap_or_else(|| Value::from(""));
                    let default_params = json!({"type": "object", "properties": {}});
                    let parameters = match func.get("parameters") {
                        Some(p) if js_truthy(p) => normalize_schema_types(p),
                        _ => default_params,
                    };
                    let mut function = Map::new();
                    function.insert(
                        "name".to_string(),
                        func.get("name").cloned().unwrap_or(Value::Null),
                    );
                    function.insert("description".to_string(), description);
                    function.insert("parameters".to_string(), parameters);
                    let mut entry = Map::new();
                    entry.insert(
                        "type".to_string(),
                        Value::from(OPENAI_BLOCK::FUNCTION),
                    );
                    entry.insert("function".to_string(), Value::Object(function));
                    out_tools.push(Value::Object(entry));
                }
            }
        }
        result.insert("tools".to_string(), Value::Array(out_tools));
    }

    Ok(Value::Object(result))
}

/// Recursively convert Antigravity schema types (OBJECT, STRING, etc.) to
/// lowercase and strip unsupported fields like enumDescriptions
/// (`normalizeSchemaTypes` asal).
fn normalize_schema_types(schema: &Value) -> Value {
    // `if (!schema || typeof schema !== "object") return schema;`
    // (object/array lolos; null adalah falsy sehingga ikut return juga).
    if !schema.is_object() && !schema.is_array() {
        return schema.clone();
    }

    let mut result: Value = match schema {
        Value::Array(arr) => Value::Array(arr.clone()),
        Value::Object(obj) => Value::Object(obj.clone()),
        other => other.clone(),
    };

    if let Some(s) = result.get("type").and_then(|t| t.as_str()) {
        let lowered = Value::from(s.to_lowercase());
        if let Value::Object(obj) = &mut result {
            obj.insert("type".to_string(), lowered);
        }
    }

    // Strip enumDescriptions — not supported by upstream APIs
    if let Value::Object(obj) = &mut result {
        obj.remove("enumDescriptions");
    }

    if result.get("properties").is_some_and(|p| p.is_object()) {
        let props = result.get("properties").unwrap().clone();
        let normalized: Map<String, Value> = props
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), normalize_schema_types(v)))
            .collect();
        if let Value::Object(obj) = &mut result {
            obj.insert("properties".to_string(), Value::Object(normalized));
        }
    }

    if result.get("items").is_some() {
        let items = normalize_schema_types(result.get("items").unwrap());
        if let Value::Object(obj) = &mut result {
            obj.insert("items".to_string(), items);
        }
    }

    result
}

/// `atob(data)` JS: whitespace ASCII dihapus; karakter di luar alfabet
/// base64, data (non-whitespace) setelah `=`, padding > 2, total
/// berkelipatan 4 tidak terpenuhi saat ada padding, atau sisa panjang
/// %4==1 tanpa padding -> None (JS melempar InvalidCharacterError yang
/// ditangkap pemanggil menjadi AntigravityInlineDataError).
fn atob_decode(data: &str) -> Option<Vec<u8>> {
    let mut vals: Vec<u8> = Vec::new();
    let mut padding = 0usize;
    let mut seen_pad = false;
    for &b in data.as_bytes() {
        match b {
            b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c => continue,
            b'=' => {
                seen_pad = true;
                padding += 1;
                vals.push(0);
            }
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'+' | b'/' => {
                if seen_pad {
                    return None;
                }
                let v = match b {
                    b'A'..=b'Z' => b - b'A',
                    b'a'..=b'z' => b - b'a' + 26,
                    b'0'..=b'9' => b - b'0' + 52,
                    b'+' => 62,
                    _ => 63,
                };
                vals.push(v);
            }
            _ => return None,
        }
    }
    if padding > 0 {
        if vals.len() % 4 != 0 || padding > 2 {
            return None;
        }
    } else if vals.len() % 4 == 1 {
        return None;
    }
    let mut out: Vec<u8> = Vec::new();
    for chunk in vals.chunks(4) {
        let mut buf = [0u32; 4];
        for (i, v) in chunk.iter().enumerate() {
            buf[i] = *v as u32;
        }
        let n = (buf[0] << 18) | (buf[1] << 12) | (buf[2] << 6) | buf[3];
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    if padding > 0 {
        out.truncate(out.len().saturating_sub(padding));
    }
    Some(out)
}

/// `const charset = /;\s*charset\s*=\s*"?([^";\s]+)/i.exec(mimeType)?.[1] || "utf-8";`
/// lalu `new TextDecoder(charset, { fatal: true }).decode(bytes)` asal.
/// Regex manual case-insensitive; decode fatal hanya UTF-8 di Rust std
/// (lihat header file) — label bukan `utf-8`/`utf8` -> None.
fn decode_inline_text(mime_type: &Value, data: &str) -> Option<String> {
    let raw_mime = mime_type.as_str();
    let charset: String = match raw_mime {
        Some(m) => {
            let lower = m.to_lowercase();
            let mut found: Option<String> = None;
            let mut search_from = 0usize;
            while search_from < lower.len() {
                let Some(rel) = lower[search_from..].find(';') else {
                    break;
                };
                let semi = search_from + rel;
                let rest = &lower[semi + 1..];
                let trimmed = rest.trim_start();
                if let Some(after) = trimmed.strip_prefix("charset") {
                    let after = after.trim_start();
                    if let Some(after_eq) = after.strip_prefix('=') {
                        let mut val = after_eq.trim_start();
                        if let Some(stripped) = val.strip_prefix('"') {
                            val = stripped;
                        }
                        let end = val
                            .find(|c: char| c == '"' || c == ';' || c.is_whitespace())
                            .unwrap_or(val.len());
                        if end > 0 {
                            found = Some(val[..end].to_string());
                            break;
                        }
                    }
                }
                search_from = semi + 1;
            }
            found.unwrap_or_else(|| "utf-8".to_string())
        }
        None => "utf-8".to_string(),
    };

    let label = charset.to_lowercase();
    if label != "utf-8" && label != "utf8" {
        return None;
    }
    let bytes = atob_decode(data)?;
    String::from_utf8(bytes).ok()
}

/// Convert Antigravity content to OpenAI message (`convertContent` asal).
/// Handles: text, thought, thoughtSignature, functionCall,
/// functionResponse, inlineData. Return: `None` untuk null JS,
/// `Some(Value::Array(..))` untuk return array
/// (`[...toolResults, assistantMsg]` / `toolResults`), `Some(single)`
/// untuk message. Error adalah pesan `throw` inlineData asal persis.
fn convert_content(content: &Value) -> Result<Option<Value>, &'static str> {
    // `content.role === GEMINI_ROLE.MODEL ? ROLE.ASSISTANT
    //  : content.role === GEMINI_ROLE.USER ? ROLE.USER : content.role`
    let role_owned: String;
    let role: &str = match content.get("role").and_then(|r| r.as_str()) {
        Some(r) if r == GEMINI_ROLE::MODEL => ROLE::ASSISTANT,
        Some(r) if r == GEMINI_ROLE::USER => ROLE::USER,
        Some(r) => {
            role_owned = r.to_string();
            &role_owned
        }
        None => {
            // role hilang/non-string: `content.role` JS apa adanya;
            // di Rust diteruskan sebagai hasil String(x) (input nyata
            // selalu membawa role string).
            role_owned = js_template_string(content.get("role"));
            &role_owned
        }
    };

    let Some(parts_input) = content.get("parts").and_then(|p| p.as_array()) else {
        return Ok(None);
    };

    let mut text_parts: Vec<Value> = Vec::new();
    let mut tool_calls: Vec<Value> = Vec::new();
    let mut tool_results: Vec<Value> = Vec::new();
    let mut reasoning_content = String::new();

    for part in parts_input {
        // Thinking content (thought === true, strict)
        if part.get("thought").and_then(|v| v.as_bool()) == Some(true)
            && part.get("text").is_some_and(js_truthy)
        {
            // `reasoningContent += part.text`
            reasoning_content.push_str(&js_template_string(part.get("text")));
            continue;
        }

        // Text with thoughtSignature = regular text after thinking.
        // `part.text !== undefined` — key hadir (termasuk null).
        if part.get("thoughtSignature").is_some_and(js_truthy)
            && part.get("text").is_some()
        {
            if part.get("text").is_some_and(js_truthy) {
                let mut p = Map::new();
                p.insert("type".to_string(), Value::from(OPENAI_BLOCK::TEXT));
                p.insert("text".to_string(), part.get("text").unwrap().clone());
                text_parts.push(Value::Object(p));
            }
            continue;
        }

        // Regular text: `part.text !== undefined && part.text !== ""`
        if part.get("text").is_some()
            && part.get("text").and_then(|v| v.as_str()) != Some("")
        {
            let mut p = Map::new();
            p.insert("type".to_string(), Value::from(OPENAI_BLOCK::TEXT));
            p.insert("text".to_string(), part.get("text").unwrap().clone());
            text_parts.push(Value::Object(p));
        }

        // Inline data (text or images)
        if part.get("inlineData").is_some_and(js_truthy) {
            let inline = part.get("inlineData").cloned().unwrap_or(Value::Null);
            let mime_type_val = inline.get("mimeType").cloned().unwrap_or(Value::Null);
            // `typeof mimeType === "string" ? mimeType.split(";")[0].trim().toLowerCase() : ""`
            let mime = match &mime_type_val {
                Value::String(s) => s.split(';').next().unwrap_or("").trim().to_lowercase(),
                _ => String::new(),
            };
            let is_text = mime.starts_with("text/")
                || mime == "application/json"
                || mime.ends_with("+json")
                || mime == "application/xml"
                || mime.ends_with("+xml")
                || mime == "application/yaml"
                || mime == "application/x-yaml";

            // `if (typeof data !== "string") throw new AntigravityInlineDataError("Invalid inline data payload")`
            let data_str = match inline.get("data") {
                Some(Value::String(s)) => s.clone(),
                _ => return Err("Invalid inline data payload"),
            };

            if mime.starts_with("image/") {
                let url = encode_data_uri(&mime, &data_str);
                let mut image_url = Map::new();
                image_url.insert("url".to_string(), Value::from(url));
                let mut p = Map::new();
                p.insert("type".to_string(), Value::from(OPENAI_BLOCK::IMAGE_URL));
                p.insert("image_url".to_string(), Value::Object(image_url));
                text_parts.push(Value::Object(p));
            } else if is_text {
                match decode_inline_text(&mime_type_val, &data_str) {
                    Some(text) => {
                        let mut p = Map::new();
                        p.insert("type".to_string(), Value::from(OPENAI_BLOCK::TEXT));
                        p.insert("text".to_string(), Value::from(text));
                        text_parts.push(Value::Object(p));
                    }
                    // catch { throw new AntigravityInlineDataError("Invalid inline text data or charset") }
                    None => return Err("Invalid inline text data or charset"),
                }
            } else {
                return Err("Unsupported inline data media type");
            }
        }

        // Function call
        if part.get("functionCall").is_some_and(js_truthy) {
            let fc = part.get("functionCall").cloned().unwrap_or(Value::Null);
            // Deterministic id from name so the matching functionResponse
            // pairs correctly: `part.functionCall.id || \`call_${name}\``
            let id_value = fc
                .get("id")
                .filter(|v| js_truthy(v))
                .cloned()
                .unwrap_or_else(|| {
                    Value::from(format!("call_{}", js_template_string(fc.get("name"))))
                });
            let mut function = Map::new();
            function.insert(
                "name".to_string(),
                fc.get("name").cloned().unwrap_or(Value::Null),
            );
            function.insert(
                "arguments".to_string(),
                Value::from(stringify_or_empty_obj(fc.get("args"))),
            );
            let mut call = Map::new();
            call.insert("id".to_string(), id_value);
            call.insert("type".to_string(), Value::from(OPENAI_BLOCK::FUNCTION));
            call.insert("function".to_string(), Value::Object(function));
            tool_calls.push(Value::Object(call));
        }

        // Function response -> collect all, each becomes a separate tool message
        if part.get("functionResponse").is_some_and(js_truthy) {
            let fr = part.get("functionResponse").cloned().unwrap_or(Value::Null);
            let tool_call_id = fr
                .get("id")
                .filter(|v| js_truthy(v))
                .cloned()
                .unwrap_or_else(|| {
                    Value::from(format!("call_{}", js_template_string(fr.get("name"))))
                });
            // `JSON.stringify(fr.response?.result || fr.response || {})`
            let response = fr.get("response");
            let result_field = response.and_then(|r| r.get("result"));
            let chosen = match (result_field, response) {
                (Some(r), _) if js_truthy(r) => r.clone(),
                (_, Some(r)) if js_truthy(r) => r.clone(),
                _ => Value::Object(Map::new()),
            };
            let content_str =
                serde_json::to_string(&chosen).unwrap_or_else(|_| "{}".to_string());
            let mut msg = Map::new();
            msg.insert("role".to_string(), Value::from(ROLE::TOOL));
            msg.insert("tool_call_id".to_string(), tool_call_id);
            msg.insert("content".to_string(), Value::from(content_str));
            tool_results.push(Value::Object(msg));
        }
    }

    // Content with functionResponses — return array of tool result messages,
    // plus an assistant message for any co-located tool calls / text.
    if !tool_results.is_empty() {
        if !tool_calls.is_empty() || !text_parts.is_empty() || !reasoning_content.is_empty() {
            let mut assistant_msg = Map::new();
            assistant_msg.insert("role".to_string(), Value::from(ROLE::ASSISTANT));
            if !text_parts.is_empty() {
                assistant_msg.insert(
                    "content".to_string(),
                    collapse_text_parts(&text_parts, false),
                );
            }
            if !reasoning_content.is_empty() {
                assistant_msg.insert(
                    "reasoning_content".to_string(),
                    Value::from(reasoning_content),
                );
            }
            if !tool_calls.is_empty() {
                assistant_msg.insert("tool_calls".to_string(), Value::Array(tool_calls));
            }
            let mut combined = tool_results;
            combined.push(Value::Object(assistant_msg));
            return Ok(Some(Value::Array(combined)));
        }
        return Ok(Some(Value::Array(tool_results)));
    }

    // Assistant with tool calls
    if !tool_calls.is_empty() {
        let mut msg = Map::new();
        msg.insert("role".to_string(), Value::from(ROLE::ASSISTANT));
        if !text_parts.is_empty() {
            msg.insert(
                "content".to_string(),
                collapse_text_parts(&text_parts, false),
            );
        }
        if !reasoning_content.is_empty() {
            msg.insert(
                "reasoning_content".to_string(),
                Value::from(reasoning_content),
            );
        }
        msg.insert("tool_calls".to_string(), Value::Array(tool_calls));
        return Ok(Some(Value::Object(msg)));
    }

    // Regular message
    if !text_parts.is_empty() || !reasoning_content.is_empty() {
        let mut msg = Map::new();
        msg.insert("role".to_string(), Value::from(role));
        if !text_parts.is_empty() {
            msg.insert(
                "content".to_string(),
                collapse_text_parts(&text_parts, false),
            );
        }
        if !reasoning_content.is_empty() {
            msg.insert(
                "reasoning_content".to_string(),
                Value::from(reasoning_content),
            );
        }
        return Ok(Some(Value::Object(msg)));
    }

    Ok(None)
}

/// Extract text from systemInstruction (`extractText` asal):
/// string -> dirinya; `{parts:[{text}]}` -> gabungan `p.text || ""`
/// (koersi join JS: text truthy non-string di-String(), falsy -> "").
fn extract_text(instruction: &Value) -> String {
    if let Some(s) = instruction.as_str() {
        return s.to_string();
    }
    if let Some(parts) = instruction.get("parts").and_then(|p| p.as_array()) {
        return parts
            .iter()
            .map(|p| {
                p.get("text")
                    .filter(|t| js_truthy(t))
                    .map(|t| js_template_string(Some(t)))
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join("");
    }
    String::new()
}

/// Registrasi pair ini (akhir file asal):
/// `register(FORMATS.ANTIGRAVITY, FORMATS.OPENAI,
/// antigravityToOpenAIRequest, null)`. Throw inlineData asal menjadi
/// `panic!` dengan pesan persis (lihat header file).
pub fn register_antigravity_openai_request() {
    crate::open_sse_translator::register_request(
        FORMATS::ANTIGRAVITY,
        FORMATS::OPENAI,
        |model, body, stream, _credentials, _opts| {
            antigravity_to_open_ai_request_inner(model, body, stream)
                .unwrap_or_else(|message| panic!("{message}"))
        },
    );
}
