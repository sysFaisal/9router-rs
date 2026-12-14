//! Port dari 9router `open-sse/executors/grok-web-tools.js`.
//!
//! Grok Web client-tool bridge: stream Grok mengekspos empat native tool
//! card (bash / readFile / webSearch / browsePage). Bila client mendeklarasikan
//! OpenAI `tools`, bridge ini (1) menginjeksi manifest CLIENT_TOOLS ke prompt
//! agar Grok juga bisa memanggil tool arbitrari via markup `<tool_call>`, dan
//! (2) memetakan native card ke declared tool terbaik berdasarkan scoring
//! nama/deskripsi/skema — keduanya menghasilkan OpenAI tool_calls standar
//! kembali ke client.
//!
//! File ini bridge/helper, BUKAN executor provider: tidak terdaftar di
//! `SPECIALIZED_PROVIDERS` / varian `Executor` / arm `get_executor`.
//!
//! ponytail: deklarasi lokal SATU tempat di `open-sse/executors/index.rs`
//! (`pub mod grok_web_tools`) agar terkompilasi untuk slice ini; koordinator
//! hoist ke deklarasi crate root (`open_sse_executors_grok_web_tools`) di
//! `src/main.rs` bila executor grok-web diport.
//!
//! Mapping nama: `buildToolRegistry -> build_tool_registry`,
//! `buildClientToolManifest -> build_client_tool_manifest`,
//! `buildGrokMessage -> build_grok_message`,
//! `mapNativeToolCard -> map_native_tool_card`,
//! `parseClientToolCallMarkup -> parse_client_tool_call_markup`,
//! `hasOpenToolCallMarkup -> has_open_tool_call_markup`,
//! `stripClientToolManifest -> strip_client_tool_manifest`, dan helper
//! internal snake_case mengikuti nama JS-nya.
//!
//! ponytail: tidak ada crate regex; pencocokan pola dilakukan dengan pencarian
//! substring manual yang setara dengan regex asal untuk pola-pola terbatas di
//! sini (`\s+`, `["'\`]`, `\b(word)\b`, `https?://[^\s"'<>)]+`,
//! `CLIENT_TOOLS: [\s\S]*?(?=\n\n|$)`). Upgrade path: bila pola kelak butuh
//! `.{0,N}` antar kata, pertahankan helper manual per-fungsi, bukan tambah
//! crate regex ke Cargo.toml.

#![allow(dead_code)]

use std::collections::HashSet;

use serde_json::{Map, Value};
use uuid::Uuid;

/// Satu tool function yang terdeklarasi client (`{ name, description?, parameters }`
/// di JS). `description` absen bila asal tidak string (spread kondisional JS).
#[derive(Debug, Clone)]
pub struct ClientTool {
    pub name: String,
    pub description: Option<String>,
    pub parameters: Value,
}

/// Registry tool hasil `buildToolRegistry(...)` asal.
#[derive(Debug, Clone, Default)]
pub struct ToolRegistry {
    pub enabled: bool,
    /// `Map<string, tool>` JS — insertion order = urutan declared tools.
    pub tools_by_name: Vec<ClientTool>,
    pub last_user_text: String,
    pub executed_tool_keys: HashSet<String>,
    pub completed_tool_calls: Vec<String>,
}

impl ToolRegistry {
    pub fn get_tool(&self, name: &str) -> Option<&ClientTool> {
        self.tools_by_name.iter().find(|t| t.name == name)
    }
}

fn is_object(value: &Value) -> bool {
    matches!(value, Value::Object(_))
}

fn as_object(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

fn get<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.as_object().and_then(|m| m.get(key))
}

fn js_str(value: Option<&Value>) -> Option<&str> {
    value.and_then(|v| v.as_str())
}

// ——— helper teks kecil (string-only JS) ———

/// `extractTextContent(msg)` — string apa adanya; array: part string atau
/// `part?.text ?? ""`, filter Boolean (truthy), join "\n".
fn extract_text_content(msg: &Value) -> String {
    match get(msg, "content") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .map(|part| match part {
                Value::String(s) => s.clone(),
                _ => js_str(get(part, "text")).unwrap_or_default().to_string(),
            })
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn role_of(msg: &Value) -> String {
    js_str(get(msg, "role")).unwrap_or_default().to_string()
}

/// `getLastUserText(messages)` — iterasi balik, `String(role || "") === "user"`.
fn get_last_user_text(messages: &[Value]) -> String {
    for msg in messages.iter().rev() {
        if js_str(get(msg, "role")).unwrap_or_default() == "user" {
            return extract_text_content(msg);
        }
    }
    String::new()
}

/// `stableJson(value)` — `JSON.stringify` dengan replacer yang mengurutkan
/// key object secara rekursif. Kembalikan `None` padanan `undefined`
/// (hanya untuk input top-level undefined/null fungsi; di sini selalu JSON).
fn stable_json(value: &Value) -> String {
    sort_value(value).to_string()
}

fn sort_value(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = Map::new();
            for key in keys {
                out.insert(key.clone(), sort_value(&map[key]));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(sort_value).collect()),
        other => other.clone(),
    }
}

/// `normalizeLike(value)` — hanya string yang diproses; nilai lain lolos apa
/// adanya (di `semanticToolKey` join akan meng-`String()`-kannya).
fn normalize_like(value: &Value) -> Value {
    match value {
        Value::String(s) => Value::String(normalize_like_str(s)),
        other => other.clone(),
    }
}

/// `value.replace(/\s+/g, " ").replace(/["'`]/g, "").toLowerCase()` —
/// ponytail: tidak ada regex; `\s` JS = whitespace Unicode.
fn normalize_like_str(value: &str) -> String {
    let mut collapsed = String::with_capacity(value.len());
    let mut in_ws = false;
    for ch in value.chars() {
        if ch.is_whitespace() {
            if !in_ws {
                collapsed.push(' ');
                in_ws = true;
            }
        } else {
            collapsed.push(ch);
            in_ws = false;
        }
    }
    collapsed
        .chars()
        .filter(|c| !matches!(c, '"' | '\'' | '`'))
        .collect::<String>()
        .to_lowercase()
}

/// JS `String(value)` untuk nilai JSON (dipakai `${...}` di asal).
fn js_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => js_number_string(n),
        Value::Array(_) | Value::Object(_) => stable_json(value),
    }
}

fn js_number_string(n: &serde_json::Number) -> String {
    // JS Number#toString ≈ repr terpendek; serde memakai ryu yang sama.
    n.to_string()
}

/// `semanticToolKey(name, args)` — key terurut (sorted keys), nilai lewat
/// `normalizeLike` lalu template `${key}=${value}` (String() implisit).
fn semantic_tool_key(name: &str, args: &Value) -> String {
    let record = if is_object(args) { args } else { &Value::Null };
    let empty = Map::new();
    let obj = record.as_object().unwrap_or(&empty);
    let mut keys: Vec<&String> = obj.keys().collect();
    keys.sort();
    let parts: Vec<String> = keys
        .iter()
        .map(|key| format!("{}={}", key, js_string(&normalize_like(&obj[*key]))))
        .collect();
    format!("{}({})", name, parts.join(","))
}

/// `summarizeCompletedToolCall(name, args)` — `String(value).slice(0, 60)`
/// per key terurut, join ", ".
fn summarize_completed_tool_call(name: &str, args: &Value) -> String {
    let empty = Map::new();
    let obj = if is_object(args) {
        args.as_object().unwrap_or(&empty)
    } else {
        &empty
    };
    let mut keys: Vec<&String> = obj.keys().collect();
    keys.sort();
    let brief: Vec<String> = keys
        .iter()
        .map(|key| {
            let s = js_string(&obj[*key]);
            // JS slice(0, 60) bekerja per code unit UTF-16; ambil 60 char
            // (cukup untuk teks output tool; perbedaan hanya pada surrogate).
            s.chars().take(60).collect::<String>()
        })
        .collect();
    format!("{}({})", name, brief.join(", "))
}

/// `getExecutedToolState(messages)` — kumpulkan semantic keys + summaries
/// dari assistant `tool_calls` yang sudah pernah dieksekusi client.
fn get_executed_tool_state(messages: &[Value]) -> (HashSet<String>, Vec<String>) {
    let mut keys = HashSet::new();
    let mut summaries = Vec::new();
    for msg in messages {
        if role_of(msg) != "assistant" {
            continue;
        }
        let Some(calls) = get(msg, "tool_calls").and_then(|v| v.as_array()) else {
            continue;
        };
        for call in calls {
            let fn_obj = get(call, "function").cloned().unwrap_or(Value::Null);
            let empty_fn = Value::Object(Map::new());
            let fn_ref = if is_object(&fn_obj) { &fn_obj } else { &empty_fn };
            let name = js_str(get(fn_ref, "name")).unwrap_or_default();
            let raw_args = js_str(get(fn_ref, "arguments")).unwrap_or("{}");
            let args: Value = serde_json::from_str(raw_args).unwrap_or(Value::Null);
            // `try { args = JSON.parse(...) } catch {}` — gagal parse tetap {}.
            let args = if matches!(args, Value::Null) && serde_json::from_str::<Value>(raw_args).is_err() {
                Value::Object(Map::new())
            } else {
                args
            };
            keys.insert(semantic_tool_key(name, &args));
            summaries.push(summarize_completed_tool_call(
                if name.is_empty() { "tool" } else { name },
                &args,
            ));
        }
    }
    (keys, summaries)
}

/// `extractFirstUrl(text)` — `/https?:\/\/[^\s"'<>)]+/` manual.
fn extract_first_url(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let mut from = 0usize;
    loop {
        let rest = &lower[from..];
        let start = match find_url_start(rest) {
            Some(s) => from + s,
            None => return None,
        };
        let end = text[start..]
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')'))
            .map(|i| start + i)
            .unwrap_or(text.len());
        if end > start {
            return Some(text[start..end].to_string());
        }
        from = start + 1;
        if from >= text.len() {
            return None;
        }
    }
}

fn find_url_start(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    (0..bytes.len().saturating_sub(6)).find_map(|i| {
        if s[i..].starts_with("http://") {
            Some(i)
        } else if s[i..].starts_with("https://") {
            Some(i)
        } else {
            None
        }
    })
}

/// `wantsUrlFetch(text)` — `/https?:\/\//.test(...)`.
fn wants_url_fetch(text: &str) -> bool {
    find_url_start(&text.to_lowercase()).is_some()
}

/// `String(x || "")` untuk slice JSON: string apa adanya, null/absen "",
/// nilai lain ikut String() JS.
fn js_or_empty_string(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(v) => js_string(v),
    }
}

/// `forcedToolChoiceName(toolChoice)` — object dengan `function.name` string.
fn forced_tool_choice_name(tool_choice: &Value) -> Option<String> {
    match tool_choice {
        Value::Object(_) => js_str(get(tool_choice, "function"))
            .and_then(|_| None)
            .or_else(|| {
                get(tool_choice, "function")
                    .and_then(|f| js_str(get(f, "name")))
                    .map(|s| s.to_string())
            }),
        _ => None,
    }
}

/// `getSchemaProperties(parameters)` — `parameters.properties` bila object,
/// selain itu `{}`.
fn get_schema_properties(parameters: &Value) -> Map<String, Value> {
    match get(parameters, "properties") {
        Some(v) if is_object(v) => v.as_object().cloned().unwrap_or_default(),
        _ => Map::new(),
    }
}

/// `getSchemaRequired(parameters)` — array `parameters.required` atau `[]`.
fn get_schema_required(parameters: &Value) -> Vec<Value> {
    match get(parameters, "required") {
        Some(Value::Array(items)) => items.clone(),
        _ => Vec::new(),
    }
}

/// `formatToolArgsSummary(parameters)` — ` (args=a,b; required=c)` atau "".
fn format_tool_args_summary(parameters: &Value) -> String {
    let props = get_schema_properties(parameters);
    let prop_names: Vec<&String> = props.keys().collect();
    let required = get_schema_required(parameters);
    let mut segments = Vec::new();
    if !prop_names.is_empty() {
        segments.push(format!(
            "args={}",
            prop_names
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(",")
        ));
    }
    if !required.is_empty() {
        segments.push(format!(
            "required={}",
            required.iter().map(js_string).collect::<Vec<_>>().join(",")
        ));
    }
    if segments.is_empty() {
        String::new()
    } else {
        format!(" ({})", segments.join("; "))
    }
}

fn tool_text(tool: &ClientTool) -> String {
    format!("{} {}", tool.name, tool.description.as_deref().unwrap_or_default()).to_lowercase()
}

/// `names.some(lowerProps.has)` — case-insensitive pada nama properti skema.
fn has_any_property(tool: &ClientTool, names: &[&str]) -> bool {
    let lower_props: HashSet<String> = get_schema_properties(&tool.parameters)
        .keys()
        .map(|k| k.to_lowercase())
        .collect();
    names.iter().any(|name| lower_props.contains(&name.to_lowercase()))
}

// ——— pencocokan `\b(word|...)\b` manual (tanpa crate regex) ———

/// `is_word_char` — karakter kata JS `\w` = `[A-Za-z0-9_]`.
fn is_word_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

/// `\b(word)\b` pada `text` (sudah lowercase untuk pola lowercase).
fn has_word_in(text: &str, word: &str) -> bool {
    let mut from = 0usize;
    while let Some(rel) = text[from..].find(word) {
        let start = from + rel;
        let end = start + word.len();
        let before_ok = start == 0 || !is_word_char(text[..start].chars().last().unwrap_or(' '));
        let after_ok = end >= text.len() || !is_word_char(text[end..].chars().next().unwrap_or(' '));
        if before_ok && after_ok {
            return true;
        }
        from = start + 1;
    }
    false
}

fn has_any_word(text: &str, words: &[&str]) -> bool {
    words.iter().any(|w| has_word_in(text, w))
}

/// `\bA\b.{0,N}\bB\b`: A terbatasi kata, lalu B terbatasi kata dalam
/// `max_gap` karakter sesudah akhir A.
fn has_word_pair_within(text: &str, before: &[&str], after: &[&str], max_gap: usize) -> bool {
    for word_a in before {
        let mut from = 0usize;
        while let Some(rel) = text[from..].find(word_a) {
            let start_a = from + rel;
            let end_a = start_a + word_a.len();
            let before_ok = start_a == 0 || !is_word_char(text[..start_a].chars().last().unwrap_or(' '));
            if before_ok {
                let window_end = (end_a + max_gap).min(text.len());
                for word_b in after {
                    let mut inner_from = end_a;
                    while let Some(rel_b) = text[inner_from..window_end].find(word_b) {
                        let sb = inner_from + rel_b;
                        let eb = sb + word_b.len();
                        let before_b_ok = sb == 0 || !is_word_char(text[..sb].chars().last().unwrap_or(' '));
                        let after_b_ok = eb >= text.len() || !is_word_char(text[eb..].chars().next().unwrap_or(' '));
                        if before_b_ok && after_b_ok {
                            return true;
                        }
                        inner_from = sb + 1;
                    }
                }
            }
            from = start_a + 1;
        }
    }
    false
}

fn is_meta_or_infrastructure_tool(tool: &ClientTool) -> bool {
    has_any_word(
        &tool_text(tool),
        &[
            "mcp",
            "mcpproxy",
            "upstream",
            "registry",
            "oauth",
            "cache key",
            "token usage",
            "handoff",
            "context management",
            "memory",
            "memories",
            "lsp",
            "language server",
            "plan file",
            "server management",
            "tool discovery",
        ],
    )
}

fn is_context_memory_tool(tool: &ClientTool) -> bool {
    has_any_word(
        &tool_text(tool),
        &[
            "ctx_",
            "memory",
            "memories",
            "conversation history",
            "session notes",
            "project memories",
            "context.db",
        ],
    )
}

fn is_terminal_tool(tool: &ClientTool) -> bool {
    if is_meta_or_infrastructure_tool(tool) {
        return false;
    }
    let text = tool_text(tool);
    let name = tool.name.to_lowercase();
    let explicit_name = has_any_word(&name, &["bash", "shell", "terminal", "run_command", "execute_command", "exec", "command"]);
    // /\b(?:run|execute).{0,24}\b(?:shell|bash|terminal|command)\b|\b(?:shell|bash|terminal)\b/
    let explicit_text = has_word_pair_within(&text, &["run", "execute"], &["shell", "bash", "terminal", "command"], 24)
        || has_any_word(&text, &["shell", "bash", "terminal"]);
    explicit_name || (has_any_property(tool, &["command", "cmd", "shell"]) && explicit_text)
}

fn is_file_read_tool(tool: &ClientTool) -> bool {
    let text = tool_text(tool);
    has_any_property(tool, &["filePath", "file_path", "path"])
        && has_any_word(&text, &["read", "file", "filesystem", "open"])
        && !has_any_word(&text, &["write", "edit", "patch", "delete", "remove", "grep", "search", "bash", "shell", "command"])
}

fn is_url_fetch_tool(tool: &ClientTool) -> bool {
    let text = tool_text(tool);
    let name = tool.name.to_lowercase();
    // /\b(webfetch|web.fetch|fetch_url|url_fetch|read_url|browse_page|browsepage)\b/
    let explicit_name = has_any_word(
        &name,
        &["webfetch", "web.fetch", "fetch_url", "url_fetch", "read_url", "browse_page", "browsepage"],
    );
    // /\b(?:fetch|browse|read).{0,32}\b(?:url|uri|web page|page content)\b|\b(?:url|uri|web page|page content).{0,32}\b(?:fetch|browse|read)\b/
    let explicit_url_text = has_word_pair_within(&text, &["fetch", "browse", "read"], &["url", "uri", "web page", "page content"], 32)
        || has_word_pair_within(&text, &["url", "uri", "web page", "page content"], &["fetch", "browse", "read"], 32);
    explicit_name
        || (!is_meta_or_infrastructure_tool(tool) && has_any_property(tool, &["url", "uri"]) && explicit_url_text)
}

fn is_web_search_tool(tool: &ClientTool) -> bool {
    let text = tool_text(tool);
    has_any_property(tool, &["query", "search"])
        && has_any_word(&text, &["web", "internet", "exa", "browser", "browse", "serp"])
        && !is_meta_or_infrastructure_tool(tool)
        && !is_context_memory_tool(tool)
}

/// `buildToolRegistry(body)` — bangun registry dari request body OpenAI.
pub fn build_tool_registry(body: &Value) -> ToolRegistry {
    let tools: Vec<&Value> = match get(body, "tools") {
        Some(Value::Array(items)) => items.iter().collect(),
        _ => Vec::new(),
    };
    let messages: Vec<Value> = match get(body, "messages") {
        Some(Value::Array(items)) => items.clone(),
        _ => Vec::new(),
    };
    let tool_choice: Value = get(body, "tool_choice").cloned().or_else(|| Some(Value::String("auto".to_string()))).unwrap_or(Value::String("auto".to_string()));
    let (executed_keys, completed) = get_executed_tool_state(&messages);

    if tool_choice == Value::String("none".to_string()) {
        return ToolRegistry {
            enabled: false,
            tools_by_name: Vec::new(),
            last_user_text: get_last_user_text(&messages),
            executed_tool_keys: executed_keys,
            completed_tool_calls: completed,
        };
    }

    let mut function_tools: Vec<ClientTool> = Vec::new();
    for tool in &tools {
        if js_str(get(tool, "type")) != Some("function") {
            continue;
        }
        let Some(fn_obj) = get(tool, "function") else {
            continue;
        };
        if !is_object(fn_obj) {
            continue;
        }
        let name = js_str(get(fn_obj, "name")).unwrap_or_default().trim().to_string();
        if name.is_empty() {
            continue;
        }
        function_tools.push(ClientTool {
            name,
            description: js_str(get(fn_obj, "description")).map(|s| s.to_string()),
            parameters: get(fn_obj, "parameters").cloned().unwrap_or_else(|| {
                let mut p = Map::new();
                p.insert("type".to_string(), Value::String("object".to_string()));
                p.insert("properties".to_string(), Value::Object(Map::new()));
                Value::Object(p)
            }),
        });
    }

    let forced = forced_tool_choice_name(&tool_choice);
    let visible: Vec<ClientTool> = match &forced {
        Some(name) => function_tools.into_iter().filter(|t| &t.name == name).collect(),
        None => function_tools,
    };

    ToolRegistry {
        enabled: !visible.is_empty(),
        tools_by_name: visible,
        last_user_text: get_last_user_text(&messages),
        executed_tool_keys: executed_keys,
        completed_tool_calls: completed,
    }
}

fn base_tool_order_score(tool: &ClientTool) -> i32 {
    if is_url_fetch_tool(tool) {
        return 90;
    }
    if is_web_search_tool(tool) {
        return 85;
    }
    if is_file_read_tool(tool) {
        return 75;
    }
    if is_terminal_tool(tool) {
        return 70;
    }
    let text = tool_text(tool);
    if has_any_word(&text, &["glob", "grep"]) || text.contains("search files") || text.contains("file search") || text.contains("content search") {
        return 60;
    }
    if has_any_word(&text, &["edit", "write", "patch", "modify", "apply"]) {
        return 50;
    }
    if has_any_word(&text, &["task", "agent", "delegate", "subagent"]) {
        return 40;
    }
    if is_context_memory_tool(tool) {
        return 20;
    }
    if is_meta_or_infrastructure_tool(tool) {
        return 10;
    }
    30
}

/// `orderedTools(registry)` — urut skor desc, stabil pada indeks asal.
fn ordered_tools(registry: &ToolRegistry) -> Vec<&ClientTool> {
    let mut indexed: Vec<(usize, i32, &ClientTool)> = registry
        .tools_by_name
        .iter()
        .enumerate()
        .map(|(index, tool)| (index, base_tool_order_score(tool), tool))
        .collect();
    indexed.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    indexed.into_iter().map(|(_, _, tool)| tool).collect()
}

/// `buildClientToolManifest(registry, toolChoice)` — blok CLIENT_TOOLS untuk
/// disisipkan ke prompt Grok.
pub fn build_client_tool_manifest(registry: &ToolRegistry, tool_choice: &Value) -> String {
    if !registry.enabled {
        return String::new();
    }
    let mut lines: Vec<String> = vec![
        "CLIENT_TOOLS: use this caller-runtime tool list as the tool interface for this request. To call one, respond only with <tool_call>{\"name\":\"exact_tool_name\",\"arguments\":{...}}</tool_call>. After tool results, answer normally.".to_string(),
        format!("tool_choice={}", tool_choice_json(tool_choice)),
    ];
    if !registry.completed_tool_calls.is_empty() {
        lines.push("completed_tool_calls:".to_string());
        for summary in &registry.completed_tool_calls {
            lines.push(format!("- {}", summary));
        }
        lines.push("Do not repeat completed tool calls unless a different result is required; use their tool results to answer.".to_string());
    }
    lines.push("tools (priority order for this request):".to_string());
    for (index, tool) in ordered_tools(registry).iter().enumerate() {
        let mut line = format!(
            "{}. name: {}{}",
            index + 1,
            tool.name,
            format_tool_args_summary(&tool.parameters)
        );
        if let Some(desc) = &tool.description {
            line.push_str(&format!("\n   description: {}", desc));
        }
        lines.push(line);
    }
    lines.join("\n")
}

/// `JSON.stringify(toolChoice ?? "auto")` untuk nilai JSON.
fn tool_choice_json(tool_choice: &Value) -> String {
    if matches!(tool_choice, Value::Null) {
        "\"auto\"".to_string()
    } else {
        tool_choice.to_string()
    }
}

/// `buildGrokMessage(messages, registry, toolChoice)` — parse pesan OpenAI ke
/// format single-message Grok, tool-aware.
pub fn build_grok_message(messages: &[Value], registry: &ToolRegistry, tool_choice: &Value) -> String {
    let manifest = build_client_tool_manifest(registry, tool_choice);
    let mut parts: Vec<String> = Vec::new();

    let mut last_user_source_idx: i64 = -1;
    for (i, msg) in messages.iter().enumerate().rev() {
        if role_of(msg) == "user" {
            last_user_source_idx = i as i64;
            break;
        }
    }

    let mut extracted: Vec<(String, String)> = Vec::new();
    for (i, msg) in messages.iter().enumerate() {
        let mut role = js_str(get(msg, "role")).unwrap_or("user").to_string();
        if role.is_empty() {
            role = "user".to_string();
        }
        if role == "developer" {
            role = "system".to_string();
        }
        let mut content = extract_text_content(msg);
        if role == "tool" {
            if (i as i64) < last_user_source_idx {
                continue;
            }
            let tool_name = js_str(get(msg, "name")).unwrap_or("unknown_tool");
            let call_id = js_str(get(msg, "tool_call_id")).unwrap_or("unknown_call");
            content = format!(
                "CLIENT TOOL RESULT from caller runtime for {} ({}). Use this result to answer; do not call the same tool again:\n{}",
                tool_name, call_id, content
            );
        } else if role == "assistant" {
            if let Some(calls) = get(msg, "tool_calls").and_then(|v| v.as_array()) {
                if (i as i64) < last_user_source_idx {
                    continue;
                }
                let mapped: Vec<Value> = calls
                    .iter()
                    .map(|call| {
                        let mut obj = Map::new();
                        obj.insert("id".to_string(), get(call, "id").cloned().unwrap_or(Value::Null));
                        obj.insert("function".to_string(), get(call, "function").cloned().unwrap_or(Value::Null));
                        Value::Object(obj)
                    })
                    .collect();
                let suffix = format!("Previous assistant tool calls: {}", Value::Array(mapped).to_string());
                // JS: `[content, suffix].filter(Boolean)` — drop string kosong
                // saja (bukan trim-kosong).
                let kept: Vec<String> = [content, suffix].into_iter().filter(|s| !s.is_empty()).collect();
                content = kept.join("\n");
            }
        }
        if content.trim().is_empty() {
            continue;
        }
        extracted.push((role, content));
    }

    let mut last_user_idx: i64 = -1;
    for (i, (role, _)) in extracted.iter().enumerate().rev() {
        if role == "user" {
            last_user_idx = i as i64;
            break;
        }
    }
    for (i, (role, text)) in extracted.iter().enumerate() {
        if i as i64 == last_user_idx {
            parts.push(text.clone());
        } else {
            parts.push(format!("{}: {}", role, text));
        }
    }
    if !manifest.trim().is_empty() {
        parts.push(manifest.trim().to_string());
    }
    parts.join("\n\n")
}

/// `firstString(...values)` — string pertama yang trim-nya non-kosong.
fn first_string(values: &[Option<Value>]) -> Option<String> {
    for value in values {
        if let Some(Value::String(s)) = value {
            if !s.trim().is_empty() {
                return Some(s.clone());
            }
        }
    }
    None
}

/// `hasValue(value)` — `!== undefined && !== null && !== ""`.
fn has_value(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

fn arg_str<'a>(args: &'a Map<String, Value>, key: &str) -> Option<Value> {
    args.get(key).cloned()
}

/// `defaultRequiredValue(key, args, intent)`.
fn default_required_value(key: &str, args: &Map<String, Value>, intent: &str) -> Option<String> {
    let lower = key.to_lowercase();
    let command = first_string(&[arg_str(args, "command"), arg_str(args, "cmd"), arg_str(args, "shell"), arg_str(args, "input")]);
    let path = first_string(&[arg_str(args, "filePath"), arg_str(args, "file_path"), arg_str(args, "path"), arg_str(args, "filename")]);
    let query = first_string(&[arg_str(args, "query"), arg_str(args, "search"), arg_str(args, "input")]);
    let url = first_string(&[arg_str(args, "url"), arg_str(args, "uri")]);
    match lower.as_str() {
        "command" | "cmd" => command,
        "filepath" | "file_path" | "path" => path,
        "query" | "search" => query,
        "url" | "uri" => url,
        "input" => query.or(url).or(command).or(path),
        "description" | "reason" => {
            if let Some(command) = command {
                Some(format!("Execute shell command: {}", command))
            } else if let Some(path) = path {
                Some(format!("Read file: {}", path))
            } else if let Some(url) = url {
                Some(format!("Fetch URL: {}", url))
            } else if let Some(query) = query {
                Some(format!("Search: {}", query))
            } else {
                Some(format!("Grok Web {} tool call", intent))
            }
        }
        _ => None,
    }
}

/// `adaptArguments(toolName, args, registry, intent)` — lengkapi alias
/// properti skema, isi required default, lalu drop arg tak dikenal skema.
fn adapt_arguments(tool_name: &str, args: &Value, registry: &ToolRegistry, intent: &str) -> Value {
    let Some(tool) = registry.get_tool(tool_name) else {
        return args.clone();
    };
    let properties = get_schema_properties(&tool.parameters);
    let required = get_schema_required(&tool.parameters);
    let mut out: Map<String, Value> = match args {
        Value::Object(m) => m.clone(),
        _ => Map::new(),
    };

    let fill = |out: &mut Map<String, Value>, key: &str, candidates: &[&str]| {
        if properties.contains_key(key) && !has_value(out.get(key)) {
            let picked: Vec<Option<Value>> = candidates
                .iter()
                .map(|c| out.get(*c).cloned().or_else(|| args.as_object().and_then(|m| m.get(*c).cloned())))
                .collect();
            if let Some(v) = first_string(&picked) {
                out.insert(key.to_string(), Value::String(v));
            }
        }
    };
    // Catatan urutan persis asal (filePath, file_path, path, query, url, uri,
    // input) — memakai nilai `out` yang sedang dibangun seperti JS `{...args}`.
    fill(&mut out, "filePath", &["filePath", "file_path", "path"]);
    fill(&mut out, "file_path", &["file_path", "filePath", "path"]);
    fill(&mut out, "path", &["path", "filePath", "file_path"]);
    fill(&mut out, "query", &["query", "search", "input"]);
    fill(&mut out, "url", &["url", "uri"]);
    fill(&mut out, "uri", &["uri", "url"]);
    fill(&mut out, "input", &["input", "query", "command"]);

    for key in &required {
        let key_str = js_string(key);
        if has_value(out.get(&key_str)) {
            continue;
        }
        if let Some(v) = default_required_value(&key_str, &out, intent) {
            out.insert(key_str, Value::String(v));
        }
    }

    // Drop args yang tidak dikenal skema (client validator happy).
    let known: HashSet<String> = [
        properties.keys().cloned().collect::<Vec<_>>(),
        required.iter().map(js_string).collect::<Vec<_>>(),
    ]
    .concat()
    .into_iter()
    .collect();
    let mut filtered = Map::new();
    for (key, value) in out.iter() {
        if known.is_empty() || known.contains(key) {
            filtered.insert(key.clone(), value.clone());
        }
    }
    Value::Object(filtered)
}

// ——— Native card mapping (bash / readFile / webSearch / browsePage) ———

fn tool_score(tool: &ClientTool, intent: &str, last_user_text: &str) -> i32 {
    let name = tool.name.to_lowercase();
    let description = tool.description.as_deref().unwrap_or_default().to_lowercase();
    let prop_names: HashSet<String> = get_schema_properties(&tool.parameters)
        .keys()
        .map(|k| k.to_lowercase())
        .collect();
    let text = format!("{} {}", name, description);
    let user_text = last_user_text.to_lowercase();
    let mut score: i32 = 0;

    if intent == "bash" {
        if !is_terminal_tool(tool) {
            score -= 80;
        }
        if name == "bash" {
            score += 100;
        }
        if ["shell", "terminal", "run_command", "execute_command", "exec", "command"].contains(&name.as_str()) {
            score += 80;
        }
        if prop_names.contains("command") || prop_names.contains("cmd") {
            score += 60;
        }
        if text.contains("bash")
            || text.contains("shell")
            || text.contains("terminal")
            || text.contains("command")
            || text.contains("execute")
            || text.contains("run")
        {
            score += 25;
        }
        if name.contains("read")
            || name.contains("search")
            || name.contains("grep")
            || name.contains("web")
            || name.contains("http")
            || name.contains("browser")
            || name.contains("context")
            || name.contains("note")
            || name.contains("memory")
        {
            score -= 50;
        }
    } else if intent == "readFile" {
        if !is_file_read_tool(tool) {
            score -= 60;
        }
        if ["read", "read_file", "readfile", "file_read"].contains(&name.as_str()) {
            score += 100;
        }
        if prop_names.contains("filepath") || prop_names.contains("file_path") || prop_names.contains("path") {
            score += 50;
        }
        // /read.*file|file.*read|filesystem/ — substring pair apa pun.
        if has_word_pair_any(&text, "read", "file", usize::MAX)
            || has_word_pair_any(&text, "file", "read", usize::MAX)
            || text.contains("filesystem")
        {
            score += 25;
        }
        if ["write", "edit", "delete", "remove", "bash", "shell", "command"].iter().any(|w| text.contains(w)) {
            score -= 50;
        }
    } else if intent == "webSearch" || intent == "browsePage" {
        if is_context_memory_tool(tool) || is_meta_or_infrastructure_tool(tool) {
            score -= 180;
        }
        if intent == "browsePage" || wants_url_fetch(&user_text) {
            if !is_url_fetch_tool(tool) {
                score -= 60;
            }
            if name.contains("webfetch")
                || name.contains("web_fetch")
                || name.contains("fetch")
                || name.contains("browse")
                || name.contains("browse_page")
                || name.contains("read_url")
                || name.contains("url_fetch")
                || name.contains("page")
            {
                score += 140;
            }
            if prop_names.contains("url") || prop_names.contains("uri") {
                score += 90;
            }
            if text.contains("fetch")
                || text.contains("browse")
                || text.contains("url")
                || text.contains("web page")
                || text.contains("page content")
                || has_word_pair_any(&text, "extract", "url", usize::MAX)
                || has_word_pair_any(&text, "read", "url", usize::MAX)
            {
                score += 55;
            }
            if (name.contains("websearch") || name.contains("web_search") || name.contains("search"))
                && !(prop_names.contains("url") || prop_names.contains("uri"))
            {
                score -= 80;
            }
        }
        if intent == "webSearch" && !is_web_search_tool(tool) {
            score -= 60;
        }
        if ["web_search", "websearch", "search"].contains(&name.as_str()) {
            score += 100;
        }
        if prop_names.contains("query") || prop_names.contains("search") {
            score += 50;
        }
        // /web.*search|search.*web|internet|browse/
        if has_word_pair_any(&text, "web", "search", usize::MAX)
            || has_word_pair_any(&text, "search", "web", usize::MAX)
            || text.contains("internet")
            || text.contains("browse")
        {
            score += 25;
        }
        if ["file", "bash", "shell", "command", "write", "edit"].iter().any(|w| text.contains(w)) {
            score -= 50;
        }
    }
    score
}

/// Kemunculan `a` lalu `b` (substring bebas, boleh overlap) — padanan pola
/// `.` JS yang melewati karakter apa pun; `max_gap` karakter. Regex asal
/// tidak selektif batas kata untuk pola-pola ini.
fn has_word_pair_any(text: &str, a: &str, b: &str, max_gap: usize) -> bool {
    if let Some(pos_a) = text.find(a) {
        let from = pos_a + a.len();
        let end = from.saturating_add(max_gap).min(text.len());
        text[from..end].contains(b)
    } else {
        false
    }
}

fn pick_declared_tool(intent: &str, registry: &ToolRegistry) -> Option<String> {
    let mut best: Option<(String, i32)> = None;
    for tool in &registry.tools_by_name {
        let score = tool_score(tool, intent, &registry.last_user_text);
        if score <= 0 {
            continue;
        }
        if best.as_ref().map(|(_, s)| score > *s).unwrap_or(true) {
            best = Some((tool.name.clone(), score));
        }
    }
    best.map(|(name, _)| name)
}

fn tool_call_value(id: &str, name: &str, args: &Value) -> Value {
    let mut function = Map::new();
    function.insert("name".to_string(), Value::String(name.to_string()));
    function.insert("arguments".to_string(), Value::String(args.to_string()));
    let mut call = Map::new();
    call.insert("id".to_string(), Value::String(id.to_string()));
    call.insert("type".to_string(), Value::String("function".to_string()));
    call.insert("function".to_string(), Value::Object(function));
    Value::Object(call)
}

/// `mapNativeToolCard(card, cardId, registry)` — petakan native toolUsageCard
/// Grok ke declared client tool. Kembalikan OpenAI tool_call atau `None`.
pub fn map_native_tool_card(card: &Value, card_id: Option<&str>, registry: &ToolRegistry) -> Option<Value> {
    if !registry.enabled || !is_object(card) {
        return None;
    }
    let id = card_id
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("call_{}", Uuid::new_v4()));

    let try_intent = |intent: &str, raw_args: &Value| -> Option<Value> {
        if !is_object(raw_args) {
            return None;
        }
        let name = pick_declared_tool(intent, registry)?;
        let args = adapt_arguments(&name, raw_args, registry, intent);
        if registry.executed_tool_keys.contains(&semantic_tool_key(&name, &args)) {
            return None;
        }
        Some(tool_call_value(&id, &name, &args))
    };

    let card_args = |keys: &[&str]| {
        for key in keys {
            if let Some(sub) = get(card, key) {
                if let Some(args) = get(sub, "args") {
                    return Some(args.clone());
                }
            }
        }
        None
    };

    if let Some(args) = card_args(&["bash"]) {
        if let Some(call) = try_intent("bash", &args) {
            return Some(call);
        }
    }
    if let Some(args) = card_args(&["readFile", "read_file"]) {
        if let Some(call) = try_intent("readFile", &args) {
            return Some(call);
        }
    }
    if let Some(args) = card_args(&["webSearch"]) {
        if let Some(call) = try_intent("webSearch", &args) {
            return Some(call);
        }
    }
    if let Some(args) = card_args(&["browsePage", "browse_page"]) {
        if let Some(call) = try_intent("browsePage", &args) {
            return Some(call);
        }
    }
    None
}

// ——— Markup fallback for arbitrary tools ———

/// `findTagBlocks(text, openRe, closeRe)` — generator JS: cari `<tool_call>`
/// lalu `</tool_call>` pertama sesudahnya; lanjutkan dari sisa teks setelah
/// close; berhenti bila sisa tidak lagi memuat `<tool_call>`.
fn find_tag_blocks(text: &str) -> Vec<(String, usize)> {
    let mut blocks = Vec::new();
    let mut rest = text;
    loop {
        let Some(open_idx) = rest.find("<tool_call>") else {
            break;
        };
        let inner_start = open_idx + "<tool_call>".len();
        let Some(close_rel) = rest[inner_start..].find("</tool_call>") else {
            break;
        };
        let inner = rest[inner_start..inner_start + close_rel].to_string();
        let after_rel = inner_start + close_rel + "</tool_call>".len();
        rest = &rest[after_rel..];
        blocks.push((inner, after_rel));
        if !rest.contains("<tool_call>") {
            break;
        }
    }
    blocks
}

/// `normalizeArbitraryArgs(value)` — object lolos; string dicoba parse JSON
/// (object → pakai, selain itu `{}`), gagal parse → `{ input: value }`.
fn normalize_arbitrary_args(value: &Value) -> Value {
    match value {
        Value::Null => Value::Object(Map::new()),
        Value::Object(_) => value.clone(),
        Value::String(s) => match serde_json::from_str::<Value>(s) {
            Ok(parsed) if is_object(&parsed) => parsed,
            Ok(_) => Value::Object(Map::new()),
            Err(_) => {
                let mut m = Map::new();
                m.insert("input".to_string(), Value::String(s.clone()));
                Value::Object(m)
            }
        },
        _ => Value::Object(Map::new()),
    }
}

/// `parseClientToolCallMarkup(text, registry)` — ekstrak blok
/// `<tool_call>{"name":...,"arguments":...}</tool_call>` dari reply Grok.
/// Kembalikan array tool_calls atau `None` (tidak ada blok valid / disabled).
pub fn parse_client_tool_call_markup(text: &str, registry: &ToolRegistry) -> Option<Vec<Value>> {
    if !registry.enabled || !text.contains("<tool_call>") {
        return None;
    }
    let mut calls = Vec::new();
    for (inner, _) in find_tag_blocks(text) {
        let parsed: Value = match serde_json::from_str(inner.trim()) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if !is_object(&parsed) {
            continue;
        }
        let name = js_str(get(&parsed, "name")).unwrap_or_default().trim().to_string();
        if name.is_empty() || registry.get_tool(&name).is_none() {
            continue;
        }
        let raw_args = get(&parsed, "arguments").cloned().unwrap_or(Value::Null);
        let args = adapt_arguments(&name, &normalize_arbitrary_args(&raw_args), registry, "clientTool");
        if registry.executed_tool_keys.contains(&semantic_tool_key(&name, &args)) {
            continue;
        }
        let id = match get(&parsed, "id") {
            Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
            _ => format!("call_{}", Uuid::new_v4()),
        };
        calls.push(tool_call_value(&id, &name, &args));
    }
    if calls.is_empty() {
        None
    } else {
        Some(calls)
    }
}

/// `hasOpenToolCallMarkup(text)` — true selama blok `<tool_call>` masih
/// mungkin sedang streaming: `/<tool(?:_call)?$|<tool_call[^>]*$/` atau
/// open tanpa close.
pub fn has_open_tool_call_markup(text: &str) -> bool {
    let tail = text;
    let regex_tail = {
        let trimmed_end = tail;
        // Suffix `<tool` atau `<tool_call` di akhir
        if trimmed_end.ends_with("<tool") || trimmed_end.ends_with("<tool_call") {
            true
        } else if let Some(idx) = trimmed_end.rfind("<tool_call") {
            // `<tool_call[^>]*$` — dari `<tool_call` terakhir sampai akhir
            // tidak ada `>`.
            !trimmed_end[idx..].contains('>')
        } else {
            false
        }
    };
    regex_tail || (text.contains("<tool_call>") && !text.contains("</tool_call>"))
}

/// `stripClientToolManifest(text)` — hapus manifest yang diinjeksi dari teks
/// yang kembali ke client: `CLIENT_TOOLS: [\s\S]*?(?=\n\n|$)` lalu trim.
pub fn strip_client_tool_manifest(text: &str) -> String {
    let Some(start) = text.find("CLIENT_TOOLS: ") else {
        return text.trim().to_string();
    };
    // Lazy sampai `\n\n` pertama atau akhir string.
    let after_start = start + "CLIENT_TOOLS: ".len();
    let end = text[after_start..]
        .find("\n\n")
        .map(|i| after_start + i)
        .unwrap_or(text.len());
    let mut out = String::with_capacity(text.len() - (end - start));
    out.push_str(&text[..start]);
    out.push_str(&text[end..]);
    out.trim().to_string()
}

pub fn module_name() -> &'static str {
    "open-sse/executors/grok-web-tools.js"
}
