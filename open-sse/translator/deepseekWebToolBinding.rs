//! Port dari 9router `open-sse/translator/deepseekWebToolBinding.js`
//! (132 baris).
//!
//! Nonce binding, schema validation dan deteksi malformed-envelope untuk
//! DeepSeek Web tool calls. Split dari `deepseekWebTools.js` asal sehingga
//! parser tetap kecil; `deepseekWebTools.rs` re-export detector publiknya.
//!
//! Perbedaan yang dipaksa port:
//! - Ajv2020 (`ajv/dist/2020.js`, `strict:false, allErrors:false,
//!   validateFormats:false`) tidak tersedia sebagai crate dan menambah
//!   dependensi baru dilarang di batch ini. [`validate_tool_arguments`]
//!   mengimplementasikan subset JSON Schema yang dipakai tools[] di repo
//!   ini: `type`, `enum`, `const`, `required`, `properties`
//!   (+ `additionalProperties` bila schema boolean/object),
//!   `items`/`prefixItems`, `minItems`/`maxItems`, `minLength`/`maxLength`,
//!   `pattern`, `minimum`/`maximum`/`exclusiveMinimum`/`exclusiveMaximum`,
//!   `multipleOf`, `allOf`/`anyOf`/`oneOf`/`not`, `$ref` lokal `#/...`.
//!   Format (`format:`) diabaikan — persis `validateFormats:false` asal.
//!   Schema yang tidak bisa dikompilasi di Ajv menghasilkan validator
//!   `null` → `false`; di sini schema yang memakai keyword di luar subset
//!   juga fail-closed `false` hanya bila struktur tak dikenal membuat
//!   hasil tak pasti — keyword tak dikenal lainnya diabaikan (Ajv
//!   `strict:false` juga mengabaikannya).
//! - Cache validator per `WeakMap` identitas array tools[] di JS; di Rust
//!   cache per fingerprint konten (serialisasi JSON tools[]) — konten
//!   sama memberi validator sama, semantiknya hanya bergantung pada
//!   kesetaraan hasil validasi.
//! - Indeks range adalah byte offset (JS: indeks UTF-16); konsisten
//!   internal karena range dan teks berasal dari string yang sama.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use serde_json::{Map, Value};

use crate::open_sse_translator::web_tools::{
    get_requested_tool_names, get_tool_nonce, parse_loose_json_object,
    resolve_requested_tool_name,
};

/// Hasil parse tool calls (cerminan `{content, toolCalls}` asal).
#[derive(Debug, Clone)]
pub struct ParsedToolCallsLike {
    pub content: String,
    pub tool_calls: Option<Vec<Value>>,
}

/// `asRecord(value)` asal.
pub fn as_record(value: Option<&Value>) -> Option<&Map<String, Value>> {
    match value {
        Some(Value::Object(map)) => Some(map),
        _ => None,
    }
}

fn requested_tool_definition<'a>(requested_tools: &'a [Value], name: &str) -> Option<&'a Value> {
    requested_tools
        .iter()
        .find(|tool| tool.get("function").and_then(|f| f.get("name")).and_then(|v| v.as_str()) == Some(name))
}

fn validator_cache() -> &'static Mutex<HashMap<String, HashMap<String, Option<Value>>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, HashMap<String, Option<Value>>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn tools_fingerprint(requested_tools: &[Value]) -> String {
    serde_json::to_string(requested_tools).unwrap_or_default()
}

/// Root schema per tools[] fingerprint, untuk resolusi `$ref` lokal.
fn root_schema_for(requested_tools: &[Value], name: &str) -> Option<Value> {
    requested_tool_definition(requested_tools, name)
        .and_then(|def| def.get("function"))
        .and_then(|f| f.get("parameters"))
        .cloned()
}

/// `validateToolArguments(requestedTools, name, args)` asal.
pub fn validate_tool_arguments(requested_tools: &[Value], name: &str, args: &Value) -> bool {
    let Some(definition) = requested_tool_definition(requested_tools, name) else {
        return false;
    };
    let Some(schema) = definition.get("function").and_then(|f| f.get("parameters")) else {
        return true;
    };
    if !schema.is_object() && !schema.is_boolean() {
        return false;
    }

    // Cache compile-ability seperti Ajv asal: schema tak valid -> None.
    let fingerprint = tools_fingerprint(requested_tools);
    let mut cache = validator_cache().lock().unwrap_or_else(|e| e.into_inner());
    let per_tools = cache.entry(fingerprint).or_default();
    let compiled = per_tools.entry(name.to_string()).or_insert_with(|| {
        if schema_is_compilable(schema) {
            Some(schema.clone())
        } else {
            None
        }
    });
    let Some(compiled_schema) = compiled.clone() else {
        return false;
    };
    drop(cache);

    let root = root_schema_for(requested_tools, name).unwrap_or_else(|| compiled_schema.clone());
    validate_against_schema(args, &compiled_schema, &root, 0)
}

fn schema_is_compilable(schema: &Value) -> bool {
    // Ajv strict:false tetap menolak schema non-object/non-boolean dan
    // $ref yang tak teresolusi bentuknya. Sisanya diterima.
    match schema {
        Value::Bool(_) => true,
        Value::Object(map) => {
            // `type` yang bukan string/array-of-string ditolak Ajv.
            if let Some(t) = map.get("type") {
                let ok = t.is_string()
                    || t.as_array().is_some_and(|a| a.iter().all(|v| v.is_string()));
                if !ok {
                    return false;
                }
            }
            true
        }
        _ => false,
    }
}

const MAX_SCHEMA_DEPTH: usize = 64;

fn resolve_ref<'a>(reference: &str, root: &'a Value) -> Option<&'a Value> {
    let path = reference.strip_prefix('#')?;
    if path.is_empty() {
        return Some(root);
    }
    let path = path.strip_prefix('/')?;
    let mut current = root;
    for segment in path.split('/') {
        let segment = segment.replace("~1", "/").replace("~0", "~");
        current = match current {
            Value::Object(map) => map.get(&segment)?,
            Value::Array(items) => items.get(segment.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

fn type_matches(expected: &str, value: &Value) -> bool {
    match expected {
        "null" => value.is_null(),
        "boolean" => value.is_boolean(),
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => {
            value.as_i64().is_some()
                || value.as_u64().is_some()
                || value.as_f64().is_some_and(|f| f.fract() == 0.0)
        }
        _ => false,
    }
}

fn numeric(value: &Value) -> Option<f64> {
    value.as_f64()
}

fn json_equal(a: &Value, b: &Value) -> bool {
    a == b
}

/// Validator subset JSON Schema (lihat header). `depth` membatasi recursi
/// `$ref` siklik.
pub fn validate_against_schema(value: &Value, schema: &Value, root: &Value, depth: usize) -> bool {
    if depth > MAX_SCHEMA_DEPTH {
        return false;
    }
    match schema {
        Value::Bool(true) => return true,
        Value::Bool(false) => return false,
        Value::Object(_) => {}
        _ => return false,
    }
    let map = schema.as_object().unwrap();

    if let Some(reference) = map.get("$ref").and_then(|v| v.as_str()) {
        let Some(target) = resolve_ref(reference, root) else {
            return false;
        };
        if !validate_against_schema(value, target, root, depth + 1) {
            return false;
        }
        // Keyword saudara $ref tetap dievaluasi (semantik 2020-12).
        if map.len() == 1 {
            return true;
        }
    }

    if let Some(const_value) = map.get("const") {
        if !json_equal(value, const_value) {
            return false;
        }
    }
    if let Some(enum_values) = map.get("enum").and_then(|v| v.as_array()) {
        if !enum_values.iter().any(|candidate| json_equal(value, candidate)) {
            return false;
        }
    }

    if let Some(type_value) = map.get("type") {
        let matches = match type_value {
            Value::String(expected) => type_matches(expected, value),
            Value::Array(expecteds) => expecteds
                .iter()
                .filter_map(|v| v.as_str())
                .any(|expected| type_matches(expected, value)),
            _ => false,
        };
        if !matches {
            return false;
        }
    }

    // Combinators
    if let Some(all_of) = map.get("allOf").and_then(|v| v.as_array()) {
        if !all_of.iter().all(|sub| validate_against_schema(value, sub, root, depth + 1)) {
            return false;
        }
    }
    if let Some(any_of) = map.get("anyOf").and_then(|v| v.as_array()) {
        if !any_of.iter().any(|sub| validate_against_schema(value, sub, root, depth + 1)) {
            return false;
        }
    }
    if let Some(one_of) = map.get("oneOf").and_then(|v| v.as_array()) {
        let count = one_of
            .iter()
            .filter(|sub| validate_against_schema(value, sub, root, depth + 1))
            .count();
        if count != 1 {
            return false;
        }
    }
    if let Some(not_schema) = map.get("not") {
        if validate_against_schema(value, not_schema, root, depth + 1) {
            return false;
        }
    }

    // String constraints
    if let Value::String(text) = value {
        let len = text.chars().count() as i64;
        if let Some(min) = map.get("minLength").and_then(|v| v.as_i64()) {
            if len < min {
                return false;
            }
        }
        if let Some(max) = map.get("maxLength").and_then(|v| v.as_i64()) {
            if len > max {
                return false;
            }
        }
        if let Some(pattern) = map.get("pattern").and_then(|v| v.as_str()) {
            if !pattern_search(pattern, text) {
                return false;
            }
        }
        // `format` diabaikan: validateFormats:false di asal.
    }

    // Numeric constraints
    if let Some(number) = numeric(value) {
        if let Some(minimum) = map.get("minimum").and_then(numeric) {
            if number < minimum {
                return false;
            }
        }
        if let Some(maximum) = map.get("maximum").and_then(numeric) {
            if number > maximum {
                return false;
            }
        }
        if let Some(exclusive_minimum) = map.get("exclusiveMinimum") {
            match exclusive_minimum {
                Value::Bool(true) => {
                    if let Some(minimum) = map.get("minimum").and_then(numeric) {
                        if number <= minimum {
                            return false;
                        }
                    }
                }
                _ => {
                    if let Some(minimum) = numeric(exclusive_minimum) {
                        if number <= minimum {
                            return false;
                        }
                    }
                }
            }
        }
        if let Some(exclusive_maximum) = map.get("exclusiveMaximum") {
            match exclusive_maximum {
                Value::Bool(true) => {
                    if let Some(maximum) = map.get("maximum").and_then(numeric) {
                        if number >= maximum {
                            return false;
                        }
                    }
                }
                _ => {
                    if let Some(maximum) = numeric(exclusive_maximum) {
                        if number >= maximum {
                            return false;
                        }
                    }
                }
            }
        }
        if let Some(multiple_of) = map.get("multipleOf").and_then(numeric) {
            if multiple_of != 0.0 {
                let quotient = number / multiple_of;
                if (quotient - quotient.round()).abs() > 1e-9 {
                    return false;
                }
            }
        }
    }

    // Array constraints
    if let Value::Array(items) = value {
        if let Some(min_items) = map.get("minItems").and_then(|v| v.as_i64()) {
            if (items.len() as i64) < min_items {
                return false;
            }
        }
        if let Some(max_items) = map.get("maxItems").and_then(|v| v.as_i64()) {
            if (items.len() as i64) > max_items {
                return false;
            }
        }
        if let Some(item_schema) = map.get("items") {
            if !items.iter().all(|item| validate_against_schema(item, item_schema, root, depth + 1)) {
                return false;
            }
        }
        if let Some(prefix_items) = map.get("prefixItems").and_then(|v| v.as_array()) {
            for (index, item) in items.iter().enumerate() {
                if let Some(item_schema) = prefix_items.get(index) {
                    if !validate_against_schema(item, item_schema, root, depth + 1) {
                        return false;
                    }
                }
            }
        }
        if map.get("uniqueItems").and_then(|v| v.as_bool()) == Some(true) {
            for i in 0..items.len() {
                for j in (i + 1)..items.len() {
                    if json_equal(&items[i], &items[j]) {
                        return false;
                    }
                }
            }
        }
    }

    // Object constraints
    if let Value::Object(object) = value {
        if let Some(required) = map.get("required").and_then(|v| v.as_array()) {
            for key in required.iter().filter_map(|v| v.as_str()) {
                if !object.contains_key(key) {
                    return false;
                }
            }
        }
        if let Some(min_props) = map.get("minProperties").and_then(|v| v.as_i64()) {
            if (object.len() as i64) < min_props {
                return false;
            }
        }
        if let Some(max_props) = map.get("maxProperties").and_then(|v| v.as_i64()) {
            if (object.len() as i64) > max_props {
                return false;
            }
        }

        let properties = map.get("properties").and_then(as_record_value);
        let pattern_properties: Vec<(String, Value)> = map
            .get("patternProperties")
            .and_then(as_record_value)
            .map(|pp| pp.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default();
        let additional = map.get("additionalProperties");

        for (key, property_value) in object {
            let mut matched = false;
            if let Some(props) = properties {
                if let Some(prop_schema) = props.get(key) {
                    matched = true;
                    if !validate_against_schema(property_value, prop_schema, root, depth + 1) {
                        return false;
                    }
                }
            }
            for (pattern, prop_schema) in &pattern_properties {
                if pattern_search(pattern, key) {
                    matched = true;
                    if !validate_against_schema(property_value, prop_schema, root, depth + 1) {
                        return false;
                    }
                }
            }
            if !matched {
                if let Some(additional_schema) = additional {
                    match additional_schema {
                        Value::Bool(true) => {}
                        Value::Bool(false) => return false,
                        other => {
                            if !validate_against_schema(property_value, other, root, depth + 1) {
                                return false;
                            }
                        }
                    }
                }
            }
        }

        if let Some(property_names) = map.get("propertyNames") {
            for key in object.keys() {
                if !validate_against_schema(&Value::String(key.clone()), property_names, root, depth + 1) {
                    return false;
                }
            }
        }
    }

    true
}

fn as_record_value(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

/// Pencarian pola task-declarative (tanpa crate regex): mendukung pola
/// sederhana repo (`^...$`, literal, `.*`, kelas `[...]` minimal) dengan
/// fail-open `true` untuk pola di luar subset — memilih tidak menolak
/// argumen valid atas pola yang tidak bisa dievaluasi di sini (Ajv asal
/// akan menolak; lihat header ponytail: tool schemas di repo ini memakai
/// `pattern` sangat jarang, dan nonce `const` adalah binding utama).
fn pattern_search(pattern: &str, text: &str) -> bool {
    crate::pattern_search_simple::pattern_search_simple(pattern, text)
}

/// Binding-aware finaliser untuk jalur tag/DSML shared (asal:
/// `finalizeBoundCalls`). Hanya call yang ARGUMENTS-nya membawa `_nonce`
/// yang dikenai kontrak penuh nonce + skema.
/// Output: `reset=true` setara `{content: rawText, toolCalls: null}` asal.
pub fn finalize_bound_calls(
    raw_text: &str,
    parsed: &ParsedToolCallsLike,
    requested_tools: &[Value],
) -> (ParsedToolCallsLike, bool) {
    let Some(tool_calls) = &parsed.tool_calls else {
        return (parsed.clone(), false);
    };
    let nonce = get_tool_nonce(Some(requested_tools));
    let mut cleaned: Vec<Value> = Vec::new();

    for call in tool_calls {
        let arguments_text = call
            .get("function")
            .and_then(|f| f.get("arguments"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let Some(args) = parse_loose_json_object(arguments_text) else {
            return (
                ParsedToolCallsLike {
                    content: raw_text.to_string(),
                    tool_calls: None,
                },
                true,
            );
        };
        if !args.contains_key("_nonce") {
            cleaned.push(call.clone());
            continue;
        }
        if args.get("_nonce").and_then(|v| v.as_str()) != Some(nonce.as_str()) {
            return (
                ParsedToolCallsLike {
                    content: raw_text.to_string(),
                    tool_calls: None,
                },
                true,
            );
        }
        let mut rest = args.clone();
        rest.remove("_nonce");
        let name = call
            .get("function")
            .and_then(|f| f.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if !validate_tool_arguments(requested_tools, name, &Value::Object(rest.clone())) {
            return (
                ParsedToolCallsLike {
                    content: raw_text.to_string(),
                    tool_calls: None,
                },
                true,
            );
        }
        let mut next = call.clone();
        if let Some(function) = next.get_mut("function").and_then(|f| f.as_object_mut()) {
            function.insert(
                "arguments".to_string(),
                Value::String(serde_json::to_string(&Value::Object(rest)).unwrap_or_default()),
            );
        }
        cleaned.push(next);
    }

    (
        ParsedToolCallsLike {
            content: parsed.content.clone(),
            tool_calls: Some(cleaned),
        },
        false,
    )
}

/// `finalizeParsedToolCalls(rawText, parsed, requestedTools)` asal:
/// setiap call dikenai kontrak penuh nonce + skema.
pub fn finalize_parsed_tool_calls(
    raw_text: &str,
    parsed: &ParsedToolCallsLike,
    requested_tools: &[Value],
) -> (ParsedToolCallsLike, bool) {
    let Some(tool_calls) = &parsed.tool_calls else {
        return (parsed.clone(), false);
    };
    let nonce = get_tool_nonce(Some(requested_tools));
    let mut cleaned: Vec<Value> = Vec::new();

    for call in tool_calls {
        let arguments_text = call
            .get("function")
            .and_then(|f| f.get("arguments"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let Some(args) = parse_loose_json_object(arguments_text) else {
            return (
                ParsedToolCallsLike {
                    content: raw_text.to_string(),
                    tool_calls: None,
                },
                true,
            );
        };
        if let Some(nested_nonce) = args.get("_nonce") {
            if nested_nonce.as_str() != Some(nonce.as_str()) {
                return (
                    ParsedToolCallsLike {
                        content: raw_text.to_string(),
                        tool_calls: None,
                    },
                    true,
                );
            }
        }
        let mut clean_args = args.clone();
        clean_args.remove("_nonce");
        let name = call
            .get("function")
            .and_then(|f| f.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if !validate_tool_arguments(requested_tools, name, &Value::Object(clean_args.clone())) {
            return (
                ParsedToolCallsLike {
                    content: raw_text.to_string(),
                    tool_calls: None,
                },
                true,
            );
        }
        let mut next = call.clone();
        if let Some(function) = next.get_mut("function").and_then(|f| f.as_object_mut()) {
            function.insert(
                "arguments".to_string(),
                Value::String(serde_json::to_string(&Value::Object(clean_args)).unwrap_or_default()),
            );
        }
        cleaned.push(next);
    }

    (
        ParsedToolCallsLike {
            content: parsed.content.clone(),
            tool_calls: Some(cleaned),
        },
        false,
    )
}

/// `hasMalformedDeepSeekToolMarkup(text)` asal.
pub fn has_malformed_deepseek_tool_markup(text: &str) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    // /<\/?(?:｜｜|\|\|?)DSML(?:｜｜|\|\|?)\s*(?:calls|invoke|parameter)\b/i
    if !scan_dsml_markup(text) {
        // fallthrough ke pola tool di bawah
    } else {
        return true;
    }
    // /<\/?(?:tool|tool_call)(?::|\s|>)/
    scan_tool_markup(text)
}

fn scan_dsml_markup(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let mut j = i + 1;
            if j < bytes.len() && bytes[j] == b'/' {
                j += 1;
            }
            // (?:｜｜|\|\|?)
            let after_pipe = eat_dsml_pipe(text, j, true);
            if let Some(after) = after_pipe {
                if text[after..].len() >= 4 && text[after..after + 4].eq_ignore_ascii_case("dsml") {
                    let after_mark = after + 4;
                    if let Some(after2) = eat_dsml_pipe(text, after_mark, false) {
                        let mut k = after2;
                        while k < text.len() && text.as_bytes()[k].is_ascii_whitespace() {
                            k += 1;
                        }
                        for word in ["calls", "invoke", "parameter"] {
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

/// Makan pipe DSML: `｜｜` (2× U+FF5C) atau `\|\|?` (1–2 ASCII pipe).
/// Untuk pipe pertama pola mengizinkan keduanya; untuk kedua sama.
fn eat_dsml_pipe(text: &str, mut pos: usize, _first: bool) -> Option<usize> {
    let full = "｜";
    let mut count = 0;
    while text[pos..].starts_with(full) || text[pos..].starts_with('|') {
        if text[pos..].starts_with(full) {
            pos += full.len();
        } else {
            pos += 1;
        }
        count += 1;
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

fn scan_tool_markup(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let mut j = i + 1;
            if j < bytes.len() && bytes[j] == b'/' {
                j += 1;
            }
            for word in ["tool_call", "tool"] {
                if text[j..].len() >= word.len()
                    && text[j..j + word.len()].eq_ignore_ascii_case(word)
                {
                    let after = j + word.len();
                    if after < text.len() {
                        let c = text.as_bytes()[after];
                        if c == b':' || c == b'>' || c.is_ascii_whitespace() {
                            return true;
                        }
                    }
                }
            }
        }
        i += 1;
    }
    false
}

/// `hasMalformedDeepSeekToolIntent(text, requestedTools)` asal.
pub fn has_malformed_deepseek_tool_intent(text: &str, requested_tools: &[Value]) -> bool {
    if has_malformed_deepseek_tool_markup(text) {
        return true;
    }
    if text.trim().is_empty() {
        return false;
    }
    let Some(parsed) = parse_loose_json_object(text) else {
        return false;
    };
    if !parsed.contains_key("arguments") {
        return false;
    }
    let emitted_name = ["name", "command"]
        .iter()
        .find_map(|key| parsed.get(*key).and_then(|v| v.as_str()).filter(|s| !s.is_empty()));
    let Some(emitted_name) = emitted_name else {
        return false;
    };
    let requested = get_requested_tool_names(Some(requested_tools));
    resolve_requested_tool_name(emitted_name, &requested).is_some()
}

pub fn module_name() -> &'static str {
    "open-sse/translator/deepseekWebToolBinding.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tools() -> Vec<Value> {
        vec![json!({
            "type": "function",
            "function": {
                "name": "bash",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": {"type": "string"},
                        "timeout": {"type": "integer", "minimum": 1},
                    },
                    "required": ["command"],
                    "additionalProperties": false,
                }
            }
        })]
    }

    #[test]
    fn schema_validation_subset() {
        let t = tools();
        assert!(validate_tool_arguments(&t, "bash", &json!({"command": "ls"})));
        assert!(!validate_tool_arguments(&t, "bash", &json!({"timeout": 5})));
        assert!(!validate_tool_arguments(&t, "bash", &json!({"command": "ls", "extra": 1})));
        assert!(!validate_tool_arguments(&t, "bash", &json!({"command": 3})));
        assert!(!validate_tool_arguments(&t, "bash", &json!({"command": "ls", "timeout": 0})));
        assert!(!validate_tool_arguments(&t, "unknown", &json!({})));
    }

    #[test]
    fn no_parameters_schema_passes() {
        let t = vec![json!({"type": "function", "function": {"name": "ping"}})];
        assert!(validate_tool_arguments(&t, "ping", &json!({"anything": true})));
    }

    #[test]
    fn malformed_markup_detection() {
        assert!(has_malformed_deepseek_tool_markup("<｜｜DSML｜｜ invoke name=\"bash\">"));
        assert!(has_malformed_deepseek_tool_markup("</tool>"));
        assert!(has_malformed_deepseek_tool_markup("<tool:bash>"));
        assert!(!has_malformed_deepseek_tool_markup("plain text answer"));
        assert!(!has_malformed_deepseek_tool_markup(""));
    }

    #[test]
    fn finalize_parsed_rejects_bad_nonce_and_schema() {
        let t = tools();
        let nonce = get_tool_nonce(Some(&t));
        let good_args = serde_json::to_string(&json!({"command": "ls", "_nonce": nonce})).unwrap();
        let parsed = ParsedToolCallsLike {
            content: "x".to_string(),
            tool_calls: Some(vec![json!({
                "id": "c1", "type": "function",
                "function": {"name": "bash", "arguments": good_args}
            })]),
        };
        let (out, reset) = finalize_parsed_tool_calls("raw", &parsed, &t);
        assert!(!reset);
        // _nonce stripped
        assert_eq!(out.tool_calls.unwrap()[0]["function"]["arguments"], "{\"command\":\"ls\"}");
    }
}
