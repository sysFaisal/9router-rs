//! Port dari 9router `open-sse/translator/formats/gemini.js`.
//! Gemini helper functions for translator.
//!
//! Dependensi asal yang masih stub Fase 0:
//! - `safeParseJSON` dari `concerns/json.js` — hanya dipakai `try_parse_json`;
//!   port inline di bawah (logika identik `concerns/json.js` asal, tanpa import
//!   concerns yang belum diport).
//! - `isGemini4Model` dari `providers/capabilities.js` — port lokal regex asal
//!   (capabilities.rs masih stub Fase 0, di luar scope); pindahkan ke import
//!   provider saat file itu diport.
//!
//! ponytail: regex `isGemini4Model` + `safe_parse_json` inline dari file asal
//! masing-masing; upgrade path: import dari `concerns/json` + `providers/capabilities`
//! saat keduanya diport.

use serde_json::{json, Map, Value};

use super::super::schema::{DEFAULT_IMAGE_MIME, OPENAI_BLOCK};

/// `UNSUPORTED_SCHEMA_CONSTRAINTS` — Unsupported JSON Schema constraints that
/// should be removed for Antigravity (daftar persis asal, gemini.js).
pub const UNSUPPORTED_SCHEMA_CONSTRAINTS: &[&str] = &[
    // Basic constraints (not supported by Gemini API)
    "minLength", "maxLength", "exclusiveMinimum", "exclusiveMaximum",
    "minItems", "maxItems", "format", "multipleOf",
    // Array keywords the Gemini schema proto has no field for. Agent tool
    // schemas set these routinely, and one occurrence rejects the whole request
    // with "Unknown name ...: Cannot find field".
    "uniqueItems", "contains",
    // 2020-12 keywords with no Gemini equivalent
    "unevaluatedProperties", "unevaluatedItems", "contentSchema",
    // Tuple-array keywords; converted to items first, leftovers stripped
    "prefixItems", "additionalItems",
    // Claude rejects these in VALIDATED mode
    "default", "examples",
    // JSON Schema meta keywords
    "$schema", "$defs", "definitions", "const", "$ref", "$comment",
    // Annotation keywords (rejected by Gemini/Antigravity - e.g. MCP tool schemas set these)
    "deprecated", "readOnly", "writeOnly",
    // Object validation keywords (not supported)
    "additionalProperties", "propertyNames", "patternProperties", "enumDescriptions",
    // Complex schema keywords (handled by flattenAnyOfOneOf/mergeAllOf)
    "anyOf", "oneOf", "allOf", "not",
    // Dependency keywords (not supported)
    "dependencies", "dependentSchemas", "dependentRequired",
    // Other unsupported keywords
    "title", "optional", "~optional", "deprecated", "if", "then", "else", "contentMediaType", "contentEncoding",
    // UI/Styling properties (from Cursor tools - NOT JSON Schema standard)
    "cornerRadius", "fillColor", "fontFamily", "fontSize", "fontWeight",
    "gap", "padding", "strokeColor", "strokeThickness", "textColor",
    // Non-standard annotation/error keywords used by some MCP tool schemas (#4283).
    // Gemini's schema proto has no field for these and rejects the whole request with
    // "Unknown name X: Cannot find field" if any nested schema node carries them.
    "errorMessage", "errorMessages", "x-errorMessage", "x-errorMessages",
    "markdownDescription", "x-intellij-html-description",
    "x-taplo-info", "x-taplo", "doNotSuggest", "suggestSortText",
    "minProperties", "maxProperties",
];

/// `DEFAULT_SAFETY_SETTINGS` (gemini.js asal) — Default safety settings.
pub fn default_safety_settings() -> Value {
    json!([
        {"category": "HARM_CATEGORY_HATE_SPEECH", "threshold": "OFF"},
        {"category": "HARM_CATEGORY_DANGEROUS_CONTENT", "threshold": "OFF"},
        {"category": "HARM_CATEGORY_SEXUALLY_EXPLICIT", "threshold": "OFF"},
        {"category": "HARM_CATEGORY_HARASSMENT", "threshold": "OFF"},
        {"category": "HARM_CATEGORY_CIVIC_INTEGRITY", "threshold": "OFF"}
    ])
}

fn remote_image_mime_type(url: &str) -> &'static str {
    // ponytail: JS memakai `new URL(url).pathname`; di Rust pathname diambil
    // dengan strip scheme+authority secara lokal (tanpa dependensi url baru),
    // lalu suffix dicek lowercase — sama seperti asal untuk URL valid.
    let pathname = {
        let after_scheme = url.splitn(2, "://").nth(1).unwrap_or(url);
        let slash = after_scheme.find('/').map(|i| &after_scheme[i..]).unwrap_or("");
        let end = slash.find(|c| c == '?' || c == '#').unwrap_or(slash.len());
        slash[..end].to_lowercase()
    };
    if pathname.ends_with(".jpg") || pathname.ends_with(".jpeg") {
        "image/jpeg"
    } else if pathname.ends_with(".webp") {
        "image/webp"
    } else if pathname.ends_with(".gif") {
        "image/gif"
    } else if pathname.ends_with(".bmp") {
        "image/bmp"
    } else {
        DEFAULT_IMAGE_MIME
    }
}

/// `convertOpenAIContentToParts(content)` — Convert OpenAI content to Gemini parts.
pub fn convert_openai_content_to_parts(content: &Value) -> Vec<Value> {
    let mut parts: Vec<Value> = Vec::new();

    if let Some(s) = content.as_str() {
        parts.push(json!({"text": s}));
    } else if let Some(arr) = content.as_array() {
        for item in arr {
            let itype = item.get("type").and_then(|t| t.as_str());
            if itype == Some(OPENAI_BLOCK::TEXT) {
                parts.push(json!({"text": item.get("text").cloned().unwrap_or(Value::Null)}));
            } else if itype == Some(OPENAI_BLOCK::IMAGE_URL)
                && item
                    .get("image_url")
                    .and_then(|u| u.get("url"))
                    .and_then(|u| u.as_str())
                    .is_some_and(|u| u.starts_with("data:"))
            {
                let url = item["image_url"]["url"].as_str().unwrap_or("");
                if let Some(comma) = url.find(',') {
                    let mime_part = &url[5..comma]; // skip "data:"
                    let data = &url[comma + 1..];
                    let mime_type = mime_part.split(';').next().unwrap_or("");
                    parts.push(json!({"inlineData": {"mime_type": mime_type, "data": data}}));
                }
            } else if itype == Some(OPENAI_BLOCK::IMAGE_URL)
                && item
                    .get("image_url")
                    .and_then(|u| u.get("url"))
                    .and_then(|u| u.as_str())
                    .is_some_and(|u| u.starts_with("http://") || u.starts_with("https://"))
            {
                let url = item["image_url"]["url"].as_str().unwrap_or("");
                parts.push(json!({"fileData": {"fileUri": url, "mimeType": remote_image_mime_type(url)}}));
            } else if itype == Some(OPENAI_BLOCK::INPUT_AUDIO)
                && item.get("input_audio").and_then(|a| a.get("data")).is_some_and(|d| !d.is_null())
            {
                let format = item["input_audio"]["format"].as_str().unwrap_or("wav");
                let mime_type = if format == "mp3" {
                    "audio/mpeg".to_string()
                } else {
                    format!("audio/{format}")
                };
                parts.push(json!({"inlineData": {"mime_type": mime_type, "data": item["input_audio"]["data"].clone()}}));
            } else if itype == Some(OPENAI_BLOCK::AUDIO_URL)
                && item
                    .get("audio_url")
                    .and_then(|u| u.get("url"))
                    .and_then(|u| u.as_str())
                    .is_some_and(|u| u.starts_with("data:"))
            {
                let url = item["audio_url"]["url"].as_str().unwrap_or("");
                if let Some(comma) = url.find(',') {
                    let mime_part = &url[5..comma];
                    let data = &url[comma + 1..];
                    let mime_type = mime_part.split(';').next().unwrap_or("");
                    parts.push(json!({"inlineData": {"mime_type": mime_type, "data": data}}));
                }
            } else if itype == Some(OPENAI_BLOCK::FILE)
                && item
                    .get("file")
                    .and_then(|f| f.get("file_data"))
                    .and_then(|u| u.as_str())
                    .is_some_and(|u| u.starts_with("data:"))
            {
                let url = item["file"]["file_data"].as_str().unwrap_or("");
                if let Some(comma) = url.find(',') {
                    let mime_type = url[5..comma].split(';').next().unwrap_or("");
                    let data = &url[comma + 1..];
                    parts.push(json!({"inlineData": {"mime_type": mime_type, "data": data}}));
                }
            }
        }
    }

    parts
}

/// `extractTextContent(content, separator?)` — Extract text content from OpenAI content.
pub fn extract_text_content(content: &Value, separator: Option<&str>) -> String {
    extract_text_content_with(content, separator.unwrap_or(""))
}

/// Bentuk dengan separator eksplisit (default JS `""`).
pub fn extract_text_content_with(content: &Value, separator: &str) -> String {
    if let Some(s) = content.as_str() {
        return s.to_string();
    }
    if let Some(arr) = content.as_array() {
        return arr
            .iter()
            .filter(|c| c.get("type").and_then(|t| t.as_str()) == Some(OPENAI_BLOCK::TEXT))
            .map(|c| c.get("text").and_then(|t| t.as_str()).unwrap_or(""))
            .collect::<Vec<_>>()
            .join(separator);
    }
    String::new()
}

/// `safeParseJSON(str, fallback)` concern lokal (`concerns/json.js` asal):
/// non-string passthrough; parse error → fallback.
fn safe_parse_json(value: &Value, fallback: Value) -> Value {
    match value.as_str() {
        None => value.clone(),
        Some(s) => serde_json::from_str(s).unwrap_or(fallback),
    }
}

/// `tryParseJSON(str)` — Try parse JSON safely (null fallback on parse error).
pub fn try_parse_json(str_: &Value) -> Value {
    safe_parse_json(str_, Value::Null)
}

/// `generateRequestId()` — Generate request ID.
pub fn generate_request_id() -> String {
    format!("agent-{}", uuid::Uuid::new_v4())
}

/// `generateSessionId()` — Generate session ID (binary-compatible format: UUID + timestamp).
pub fn generate_session_id() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{}{}", uuid::Uuid::new_v4(), ms)
}

/// `generateProjectId()` — Generate project ID.
pub fn generate_project_id() -> String {
    const ADJECTIVES: [&str; 5] = ["useful", "bright", "swift", "calm", "bold"];
    const NOUNS: [&str; 5] = ["fuze", "wave", "spark", "flow", "core"];
    // ponytail: Math.random JS → indeks dari SystemTime nanos lokal (tanpa
    // dependensi rand baru); upgrade path: crate rand bila sudah jadi dependensi.
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as usize ^ d.as_millis() as usize)
        .unwrap_or(0);
    let adj = ADJECTIVES[seed % ADJECTIVES.len()];
    let noun = NOUNS[(seed / 7) % NOUNS.len()];
    let uuid = uuid::Uuid::new_v4().to_string();
    format!("{}-{}-{}", adj, noun, &uuid[..5])
}

const GEMINI_SCHEMA_TYPES: &[&str] = &["string", "number", "integer", "boolean", "object", "array"];
const GEMINI_SCHEMA_FIELDS: &[&str] = &[
    "type", "description", "enum", "items", "properties", "required",
    "nullable", "minimum", "maximum", "pattern", "propertyOrdering",
];

fn is_schema_object(value: &Value) -> bool {
    // JS: value !== null && typeof value === "object" && !Array.isArray(value)
    value.is_object()
}

// forEachSubschema (gemini.js asal): visit properties values, items, lalu
// allOf/anyOf/oneOf/prefixItems elements secara rekursif.
//
// ponytail: JS mengumpulkan referensi object lalu memanggil visit; di Rust
// (&mut tidak bisa dikumpulkan lebih dari satu pada map yang sama) visit
// dilakukan langsung per slot — urutan dan hasil akhir identik, tanpa
// colect pointer.
fn for_each_subschema<F: FnMut(&mut Value)>(schema: &mut Value, mut visit: F) {
    let Some(obj) = schema.as_object_mut() else { return };
    if let Some(props) = obj.get_mut("properties") {
        if let Some(pmap) = props.as_object_mut() {
            for (_, child) in pmap.iter_mut() {
                visit(child);
            }
        }
    }
    if let Some(items) = obj.get_mut("items") {
        if items.is_object() {
            visit(items);
        }
    }
    for key in ["allOf", "anyOf", "oneOf", "prefixItems"] {
        if let Some(arr) = obj.get_mut(key).and_then(|v| v.as_array_mut()) {
            for el in arr.iter_mut() {
                visit(el);
            }
        }
    }
}

// Merge allOf schemas
fn merge_all_of(obj: &mut Value) {
    if !is_schema_object(obj) {
        return;
    }
    // ponytail: JS memutasi `obj` in-place; di Rust kita rebuild nilai allOf
    // dari clone item lalu tulis balik — hasil akhir identik.
    let all_of = obj.get("allOf").and_then(|v| v.as_array()).cloned();
    if let Some(items) = all_of {
        let mut merged_props: Map<String, Value> = Map::new();
        let mut merged_required: Vec<Value> = Vec::new();
        let mut has_props = false;
        let mut has_required = false;
        for item in &items {
            if !is_schema_object(item) {
                continue;
            }
            if let Some(props) = item.get("properties").and_then(|p| p.as_object()) {
                has_props = true;
                for (k, v) in props {
                    merged_props.insert(k.clone(), v.clone());
                }
            }
            if let Some(req) = item.get("required").and_then(|r| r.as_array()) {
                has_required = true;
                for r in req {
                    if !merged_required.contains(r) {
                        merged_required.push(r.clone());
                    }
                }
            }
        }
        let Some(map) = obj.as_object_mut() else { return };
        map.remove("allOf");
        if has_props {
            if let Some(existing) = map.get_mut("properties").and_then(|p| p.as_object_mut()) {
                for (k, v) in merged_props {
                    existing.insert(k, v);
                }
            } else {
                map.insert("properties".to_string(), Value::Object(merged_props));
            }
        }
        if has_required {
            if let Some(existing_req) = map.get_mut("required").and_then(|r| r.as_array_mut()) {
                for r in merged_required {
                    if !existing_req.contains(&r) {
                        existing_req.push(r);
                    }
                }
            } else {
                map.insert("required".to_string(), Value::Array(merged_required));
            }
        }
    }

    for_each_subschema(obj, merge_all_of);
}

// Select best schema from anyOf/oneOf
fn select_best(items: &[Value]) -> usize {
    let mut best_idx = 0usize;
    let mut best_score: i64 = -1;
    for (i, item) in items.iter().enumerate() {
        let type_ = item.get("type").and_then(|t| t.as_str());
        let mut score: i64 = 0;
        if type_ == Some("object") || item.get("properties").is_some_and(|p| !p.is_null()) {
            score = 3;
        } else if type_ == Some("array") || item.get("items").is_some_and(|p| !p.is_null()) {
            score = 2;
        } else if type_.is_some_and(|t| t != "null") {
            score = 1;
        }
        if score > best_score {
            best_score = score;
            best_idx = i;
        }
    }
    best_idx
}

// Flatten anyOf/oneOf
fn flatten_any_of_one_of(obj: &mut Value) {
    if !is_schema_object(obj) {
        return;
    }
    for keyword in ["anyOf", "oneOf"] {
        let Some(arr) = obj.get(keyword).and_then(|v| v.as_array()).cloned() else {
            continue;
        };
        let non_null: Vec<Value> = arr
            .into_iter()
            .filter(|s| is_schema_object(s) && s.get("type").and_then(|t| t.as_str()) != Some("null"))
            .collect();
        if non_null.is_empty() {
            continue;
        }
        let best_idx = select_best(&non_null);
        let selected = non_null[best_idx].clone();
        let Some(map) = obj.as_object_mut() else { return };
        map.remove(keyword);
        if let Some(sel_obj) = selected.as_object() {
            for (k, v) in sel_obj {
                if k != "__proto__" {
                    map.insert(k.clone(), v.clone());
                }
            }
        }
    }

    for_each_subschema(obj, flatten_any_of_one_of);
}

// Flatten type arrays
fn flatten_type_arrays(obj: &mut Value) {
    if !is_schema_object(obj) {
        return;
    }
    let type_is_array = obj.get("type").is_some_and(|t| t.is_array());
    if type_is_array {
        let types = obj["type"].as_array().cloned().unwrap_or_default();
        let non_null: Vec<Value> = types
            .iter()
            .filter(|t| !(t.is_string() && t.as_str() == Some("null")))
            .cloned()
            .collect();
        let new_type: String = if non_null.is_empty() {
            "string".to_string()
        } else if non_null.len() == 1 {
            non_null[0].as_str().unwrap_or("").to_string()
        } else {
            let has = |s: &str| non_null.iter().any(|t| t.as_str() == Some(s));
            let items_has_type = obj
                .get("items")
                .and_then(|i| i.as_object())
                .is_some_and(|m| !m.is_empty() && m.get("type").is_some_and(|t| !t.is_null()));
            if obj.get("properties").is_some_and(|p| !p.is_null()) && has("object") {
                "object".to_string()
            } else if items_has_type && has("array") {
                "array".to_string()
            } else if has("string") {
                "string".to_string()
            } else if has("number") {
                "number".to_string()
            } else if has("integer") {
                "integer".to_string()
            } else if has("boolean") {
                "boolean".to_string()
            } else {
                non_null[0].as_str().unwrap_or("").to_string()
            }
        };
        if let Some(map) = obj.as_object_mut() {
            map.insert("type".to_string(), json!(new_type));
        }
    }

    for_each_subschema(obj, flatten_type_arrays);
}

// Convert prefixItems (tuple validation) to items — Gemini cannot express tuples,
// and a type:"array" schema without items is rejected with "missing field"
fn convert_prefix_items(obj: &mut Value) {
    if !is_schema_object(obj) {
        return;
    }
    let prefix = obj.get("prefixItems").and_then(|v| v.as_array()).cloned();
    if let Some(items) = prefix.filter(|a| !a.is_empty()) {
        let variants: Vec<Value> = items
            .into_iter()
            .filter(|s| is_schema_object(s) && s.get("type").and_then(|t| t.as_str()) != Some("null"))
            .collect();
        let has_items = obj.get("items").is_some_and(|v| !v.is_null());
        let Some(map) = obj.as_object_mut() else { return };
        if !has_items && variants.len() == 1 {
            map.insert("items".to_string(), variants.into_iter().next().unwrap());
        } else if !has_items && variants.len() > 1 {
            map.insert("items".to_string(), json!({"anyOf": variants}));
        }
        map.remove("prefixItems");
    }

    for_each_subschema(obj, convert_prefix_items);
}

fn finalize_gemini_schema(schema: &mut Value) {
    let enum_values: Option<Vec<Value>> = if let Some(e) = schema.get("enum").and_then(|v| v.as_array()).cloned() {
        Some(e)
    } else if schema.get("const").is_some_and(|v| !v.is_null()) {
        Some(vec![schema["const"].clone()])
    } else {
        None
    };
    let type_lower = schema
        .get("type")
        .and_then(|t| t.as_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();
    let empty = schema
        .as_object()
        .map(|m| m.keys().all(|k| !GEMINI_SCHEMA_FIELDS.contains(&k.as_str())))
        .unwrap_or(true);
    let new_type: &str = if GEMINI_SCHEMA_TYPES.contains(&type_lower.as_str()) {
        // type from schema (lowercased) — leak-free: match on known values
        match type_lower.as_str() {
            "string" => "string",
            "number" => "number",
            "integer" => "integer",
            "boolean" => "boolean",
            "object" => "object",
            _ => "array",
        }
    } else if is_schema_object(&schema.get("properties").cloned().unwrap_or(Value::Null)) {
        "object"
    } else if is_schema_object(&schema.get("items").cloned().unwrap_or(Value::Null)) {
        "array"
    } else if enum_values.is_some() {
        "string"
    } else if empty {
        "object"
    } else {
        "string"
    };

    let Some(map) = schema.as_object_mut() else { return };
    // schema.type = ...
    map.insert("type".to_string(), json!(new_type));
    // delete non-field keys
    let to_delete: Vec<String> = map
        .keys()
        .filter(|k| !GEMINI_SCHEMA_FIELDS.contains(&k.as_str()))
        .cloned()
        .collect();
    for k in to_delete {
        map.remove(&k);
    }
    if map.get("description").is_some_and(|d| !d.is_string()) {
        map.remove("description");
    }
    if map.get("nullable").is_some_and(|d| !d.is_boolean()) {
        map.remove("nullable");
    }
    if new_type == "string" {
        if let Some(vals) = &enum_values {
            if !vals.is_empty() {
                let mapped: Vec<Value> = vals
                    .iter()
                    .map(|v| match v {
                        Value::String(s) => Value::String(s.clone()),
                        Value::Null => Value::String("null".to_string()),
                        other => Value::String(other.to_string()),
                    })
                    .collect();
                map.insert("enum".to_string(), Value::Array(mapped));
            } else {
                map.remove("enum");
            }
        } else {
            map.remove("enum");
        }
    } else {
        map.remove("enum");
    }
    if !(new_type == "string" && map.get("pattern").is_some_and(|p| p.is_string())) {
        map.remove("pattern");
    }
    if !(matches!(new_type, "number" | "integer")
        && map.get("minimum").and_then(|v| v.as_f64()).is_some_and(|f| f.is_finite()))
    {
        map.remove("minimum");
    }
    if !(matches!(new_type, "number" | "integer")
        && map.get("maximum").and_then(|v| v.as_f64()).is_some_and(|f| f.is_finite()))
    {
        map.remove("maximum");
    }

    if new_type == "array" {
        let need_default = {
            let items = schema.get("items").cloned().unwrap_or(Value::Null);
            !(is_schema_object(&items) && items.as_object().is_some_and(|m| !m.is_empty()))
        };
        if need_default {
            if let Some(m) = schema.as_object_mut() {
                m.insert("items".to_string(), json!({"type": "string"}));
            }
        }
        let mut items = schema["items"].clone();
        finalize_gemini_schema(&mut items);
        if let Some(m) = schema.as_object_mut() {
            m.insert("items".to_string(), items);
        }
    } else if let Some(m) = schema.as_object_mut() {
        m.remove("items");
    }

    if new_type != "object" {
        if let Some(m) = schema.as_object_mut() {
            m.remove("properties");
            m.remove("required");
            m.remove("propertyOrdering");
        }
        return;
    }

    // type === "object"
    let mut properties_obj: Map<String, Value> = match schema.get("properties").cloned() {
        Some(p) if p.is_object() => p.as_object().cloned().unwrap_or_default(),
        _ => Map::new(),
    };
    for (_, child) in properties_obj.iter_mut() {
        if is_schema_object(child) {
            finalize_gemini_schema(child);
        } else {
            *child = json!({"type": "string"});
        }
    }

    if properties_obj.is_empty() {
        if let Some(m) = schema.as_object_mut() {
            m.insert(
                "properties".to_string(),
                json!({
                    "reason": {"type": "string", "description": "Brief explanation of why you are calling this tool"}
                }),
            );
            m.insert("required".to_string(), json!(["reason"]));
            m.remove("propertyOrdering");
        }
        return;
    }

    if let Some(m) = schema.as_object_mut() {
        m.insert("properties".to_string(), Value::Object(properties_obj.clone()));
    }
    for field in ["required", "propertyOrdering"] {
        let names: Vec<Value> = schema
            .get(field)
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let mut valid: Vec<Value> = Vec::new();
        for n in &names {
            if let Some(s) = n.as_str() {
                if properties_obj.contains_key(s) && !valid.contains(n) {
                    valid.push(n.clone());
                }
            }
        }
        if let Some(m) = schema.as_object_mut() {
            if !valid.is_empty() {
                m.insert(field.to_string(), Value::Array(valid));
            } else {
                m.remove(field);
            }
        }
    }
}

/// `cleanJSONSchemaForAntigravity(schema)` (gemini.js asal).
pub fn clean_json_schema_for_antigravity<'a>(schema: &'a mut Value) -> &'a mut Value {
    if !is_schema_object(schema) {
        return schema;
    }
    merge_all_of(schema);
    convert_prefix_items(schema);
    flatten_any_of_one_of(schema);
    flatten_type_arrays(schema);
    finalize_gemini_schema(schema);
    schema
}

/// `GEMINI_RESERVED_RESPONSE_KEYS` (gemini.js asal).
pub const GEMINI_RESERVED_RESPONSE_KEYS: &[(&str, &str)] = &[("$ref", "_ref")];

fn reserved_key(key: &str) -> &str {
    GEMINI_RESERVED_RESPONSE_KEYS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| *v)
        .unwrap_or(key)
}

/// `sanitizeFunctionResponsePayload(value)` (gemini.js asal) — Recursively rename
/// reserved keys in a tool-result payload (arrays/objects only).
pub fn sanitize_function_response_payload(value: &Value) -> Value {
    if let Some(arr) = value.as_array() {
        return Value::Array(arr.iter().map(sanitize_function_response_payload).collect());
    }
    if !value.is_object() {
        return value.clone();
    }
    let Some(obj) = value.as_object() else {
        return value.clone();
    };
    let mut out = Map::new();
    for (k, v) in obj {
        out.insert(reserved_key(k).to_string(), sanitize_function_response_payload(v));
    }
    Value::Object(out)
}

// Return the part with a sanitized functionResponse.response (same reference when untouched)
fn sanitize_function_response_part(part: Value) -> Value {
    let response = part
        .get("functionResponse")
        .and_then(|f| f.get("response"))
        .cloned();
    match response {
        Some(r) if r.is_object() => {
            let sanitized = sanitize_function_response_payload(&r);
            let mut out = part.clone();
            if let Some(fr) = out.get_mut("functionResponse").and_then(|f| f.as_object_mut()) {
                fr.insert("response".to_string(), sanitized);
            }
            out
        }
        _ => part,
    }
}

// Gemini 4 rejects a merged user turn whose last part is not a functionResponse (#4802)
fn move_function_responses_last(parts: Vec<Value>) -> Vec<Value> {
    let has = parts.iter().any(|p| p.get("functionResponse").is_some_and(|v| !v.is_null()));
    if !has {
        return parts;
    }
    let mut rest: Vec<Value> = Vec::new();
    let mut responses: Vec<Value> = Vec::new();
    for p in parts {
        if p.get("functionResponse").is_some_and(|v| !v.is_null()) {
            responses.push(p);
        } else {
            rest.push(p);
        }
    }
    rest.extend(responses);
    rest
}

/// `isGemini4Model(model)` lokal (`providers/capabilities.js` asal):
/// `/(?:^|\/)gemini-4(?:$|[-.])/i`.
fn is_gemini4_model(model: Option<&str>) -> bool {
    let Some(model) = model else { return false };
    let lower = model.to_lowercase();
    // segment setelah '/' terakhir (atau seluruh string)
    let tail = lower.rsplit('/').next().unwrap_or(&lower);
    tail == "gemini-4" || tail.starts_with("gemini-4-") || tail.starts_with("gemini-4.")
}

/// `normalizeGeminiContents(contents, model?)` (gemini.js asal) — Merge adjacent
/// same-role messages, strip empty parts, ensure initial and terminal user turns.
pub fn normalize_gemini_contents(contents: &[Value], model: Option<&str>) -> Vec<Value> {
    let fr_last = is_gemini4_model(model);
    let mut out: Vec<Value> = Vec::new();
    for c in contents {
        let Some(role) = c.get("role").and_then(|r| r.as_str()) else {
            continue;
        };
        let Some(parts_arr) = c.get("parts").and_then(|p| p.as_array()) else {
            continue;
        };
        let parts: Vec<Value> = parts_arr
            .iter()
            .filter(|p| p.is_object() && p.as_object().is_some_and(|m| !m.is_empty()))
            .cloned()
            .map(sanitize_function_response_part)
            .collect();
        if parts.is_empty() {
            continue;
        }
        let last_role = out.last().and_then(|m| m.get("role")).and_then(|r| r.as_str()).map(|s| s.to_string());
        if last_role.as_deref() == Some(role) {
            if let Some(last) = out.last_mut() {
                if let Some(lp) = last.get_mut("parts").and_then(|p| p.as_array_mut()) {
                    lp.extend(parts);
                    if fr_last {
                        let moved = move_function_responses_last(std::mem::take(lp));
                        *lp = moved;
                    }
                }
            }
        } else {
            let mut msg = c.clone();
            if let Value::Object(o) = &mut msg {
                o.insert("parts".to_string(), Value::Array(parts));
            }
            out.push(msg);
        }
    }
    if !out.is_empty() && out[0].get("role").and_then(|r| r.as_str()) != Some("user") {
        out.insert(0, json!({"role": "user", "parts": [{"text": "..."}]}));
    }
    if !out.is_empty() && out.last().and_then(|m| m.get("role")).and_then(|r| r.as_str()) == Some("model") {
        let last_parts = out
            .last()
            .and_then(|m| m.get("parts"))
            .and_then(|p| p.as_array())
            .cloned()
            .unwrap_or_default();
        let fn_calls: Vec<Value> = last_parts
            .iter()
            .filter(|p| p.get("functionCall").is_some_and(|v| !v.is_null()))
            .cloned()
            .collect();
        if !fn_calls.is_empty() {
            let responses: Vec<Value> = fn_calls
                .iter()
                .map(|p| {
                    let call = p.get("functionCall").cloned().unwrap_or(Value::Null);
                    let mut fr = json!({
                        "name": call.get("name").and_then(|n| n.as_str()).unwrap_or("tool"),
                        "response": {"result": "Continue."}
                    });
                    if let Some(id) = call.get("id").filter(|v| !v.is_null()) {
                        if let Value::Object(o) = &mut fr {
                            o.insert("id".to_string(), id.clone());
                        }
                    }
                    json!({"functionResponse": fr})
                })
                .collect();
            out.push(json!({"role": "user", "parts": responses}));
        } else {
            out.push(json!({"role": "user", "parts": [{"text": "Continue."}]}));
        }
    }
    out
}
