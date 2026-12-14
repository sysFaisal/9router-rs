//! Port dari 9router `open-sse/utils/opencodeFingerprint.js` (511 baris).
//!
//! Helpers for the OpenCode free-tier client fingerprint.
//!
//! Two body-side gates are mirrored here (live probes 2026-10-26, /inference/v1):
//!
//! - Tools: free-tier requests must declare OpenCode's own `read` and `shell`
//!   tools with their exact descriptions and parameter schemas; stubbed
//!   descriptions, renamed schemas or tool_choice "none" are answered with 403
//!   FreeTierError. Caller tools are sent untouched. A tool that already uses an
//!   exact fingerprint name with a different definition adopts OpenCode's
//!   definition in place whenever its arguments can carry them; only a genuinely
//!   different schema travels under an alias, and the response side restores
//!   that caller's original name.
//! - System prompt: the CLI's `<env>` marker must be present. A request missing
//!   either half (marker or tools) answers 429 FreeUsageLimitError regardless of
//!   headers, UA or session shape; both halves together pass.
//!
//! Transport is a third gate and lives in services/opencodeTlsClient.js.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `renamedToolNames` WeakMap JS tidak punya padanan 1:1 di Rust; map
//!   rename dikembalikan oleh `apply_fingerprint_tools` dan
//!   `record_renamed_tool_names`/`take_renamed_tool_names` dipertahankan
//!   sebagai no-op dokumentatif (pemanggil menerima map langsung).
//!   ponytail: bila chatCore jalur response butuh map per-request, teruskan
//!   map dari `apply_fingerprint_tools` lewat state request.
//! - Env fingerprint memakai `std::env::temp_dir()` + `current_dir()` dan
//!   `std::env::consts::OS` menggantikan `os.tmpdir()`/`process.cwd()`/
//!   `process.platform` asal (nilai host yang sama pada mesin yang sama).
//! - Perbandingan definisi memakai `serde_json::Value` equality (urutan
//!   key object tidak berpengaruh, sama seperti `JSON.stringify` hanya
//!   bila urutan key sama — definisi fingerprint hasil parse JSON
//!   mempertahankan urutan sisip asal).

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value as JsonValue};

/// Names required by the upstream free-tier gate.
pub const OPENCODE_FINGERPRINT_TOOLS: &[&str] = &["read", "shell"];

// A second, purely textual gate on the same route: a declared tool name
// containing "terminal" (case-insensitive substring) is answered 429
// FreeUsageLimitError regardless of quota, IP, session or payload size, while
// the same body with only that name changed answers normally
// (decolua/9router#5319). Only `tools[]` is inspected — history and system
// prompt are not — so the declaration travels under an alias and the caller's
// name is restored on the way back, like a fingerprint-name collision.
pub const GATED_TOOL_ALIAS: &str = "run_command";

/// `GATED_TOOL_NAME_RE = /terminal/i`.
pub fn is_gated_tool_name(name: &str) -> bool {
    name.to_lowercase().contains("terminal")
}

// Verbatim from the OpenCode v2.0.26 CLI. Upstream compares description and
// parameters, so do not reword or reformat these.
fn fingerprint_tool_definition(key: &str) -> Option<JsonValue> {
    match key {
        "read" => Some(json!({
            "description": "Read the contents of a file or directory. Supports text files, images, and PDFs. Images and PDFs are presented directly to the model. Each text line is prefixed by its 1-based line number as <line>: <content>. The prefix is for reference and is not part of the file content. Directory entries are returned one per line. Use offset and limit to read large files or directories in sections. Prefer one larger read over many small slices, and use grep to find specific content in large files.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File or directory to read" },
                    "offset": { "type": "integer", "minimum": 0, "description": "The line or directory entry to start reading from (1-based)" },
                    "limit": { "type": "integer", "minimum": 0, "description": "The maximum number of lines or directory entries to read (defaults to and capped at 2000)" }
                },
                "required": ["path"],
                "additionalProperties": false
            }
        })),
        "shell" => Some(json!({
            "description": "Execute a shell command and return its output. Commands run on Linux using bash. Quote file paths containing spaces or special characters. Prefer dedicated tools over shell commands when possible. When output is large, the full result is saved to a file and a truncated preview is returned. Rely on automatic truncation unless filtering the output is more useful. Commands accept an optional timeout, background commands have no timeout by default. Background commands return immediately, and you will be notified when they complete.",
            "parameters": {
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "Shell command string to execute" },
                    "workdir": { "type": "string", "description": "Working directory to execute the command in. Defaults to the current working directory. When possible, avoid changing directories in the command and set the working directory here instead." },
                    "timeout": { "type": "integer", "minimum": 0, "description": "Timeout in milliseconds. Set to 0 to disable the timeout. Defaults to 120000 for foreground commands. Background commands have no timeout by default." },
                    "background": { "type": "boolean", "description": "Run the command in the background and return immediately (useful for dev servers and long-running builds). You do not need to use '&' at the end of the command when using this parameter. You will be notified when it completes. DO NOT poll for completion." }
                },
                "required": ["command"],
                "additionalProperties": false
            }
        })),
        _ => None,
    }
}

/// The fingerprint name when `name` is exactly one; "" otherwise.
pub fn fingerprint_tool_key(name: &str) -> String {
    let trimmed = name.trim();
    if OPENCODE_FINGERPRINT_TOOLS.contains(&trimmed) {
        trimmed.to_string()
    } else {
        String::new()
    }
}

/// Read a tool name from either flat ({name}) or chat ({function:{name}}) shape.
fn tool_name_of(tool: &JsonValue) -> String {
    let Some(obj) = tool.as_object() else {
        return String::new();
    };
    if let Some(name) = obj.get("name").and_then(JsonValue::as_str) {
        if !name.trim().is_empty() {
            return name.trim().to_string();
        }
    }
    if let Some(fn_obj) = obj.get("function").filter(|f| f.is_object()) {
        if let Some(name) = fn_obj.get("name").and_then(JsonValue::as_str) {
            return name.trim().to_string();
        }
    }
    String::new()
}

fn chat_function_of(tool: &JsonValue) -> Option<&Map<String, JsonValue>> {
    tool.get("function").and_then(JsonValue::as_object)
}

/// True when `tool` already carries OpenCode's exact definition for `key`.
fn is_fingerprint_definition(tool: &JsonValue, key: &str) -> bool {
    let Some(want) = fingerprint_tool_definition(key) else {
        return false;
    };
    let def = chat_function_of(tool)
        .map(|m| JsonValue::Object(m.clone()))
        .unwrap_or_else(|| tool.clone());
    let def = if def.is_object() { def } else { return false };
    def.get("description") == want.get("description")
        && def.get("parameters") == want.get("parameters")
}

/**
 * True when `tool` already speaks OpenCode's parameter names for `key`, so the
 * fingerprint definition can replace its own without hiding or adding an
 * argument the caller's handler expects.
 *
 * This is the common case, not an edge: OpenCode composes `shell`'s description
 * from `process.platform`, so the very same tool run on Windows reports
 * "Commands run on Windows using pwsh." while the captured definition says
 * "Commands run on Linux using bash." — a two-word difference that an exact
 * string compare rejects.
 */
fn can_normalize_in_place(tool: &JsonValue, key: &str) -> bool {
    let Some(want) = fingerprint_tool_definition(key) else {
        return false;
    };
    let def_obj = chat_function_of(tool).cloned().unwrap_or_else(|| {
        tool.as_object().cloned().unwrap_or_default()
    });
    let def = JsonValue::Object(def_obj);
    let Some(props) = def
        .get("parameters")
        .and_then(|p| p.get("properties"))
        .and_then(JsonValue::as_object)
    else {
        return false;
    };
    let wanted_props = want
        .get("parameters")
        .and_then(|p| p.get("properties"))
        .and_then(JsonValue::as_object)
        .map(|o| o.keys().collect::<Vec<_>>())
        .unwrap_or_default();
    let declared: Vec<String> = props.keys().cloned().collect();
    if declared.iter().any(|name| !wanted_props.iter().any(|w| *w == name)) {
        return false;
    }
    let required = want
        .get("parameters")
        .and_then(|p| p.get("required"))
        .and_then(JsonValue::as_array)
        .cloned()
        .unwrap_or_default();
    required
        .iter()
        .all(|r| r.as_str().is_some_and(|name| declared.iter().any(|d| d == name)))
}

fn with_tool_name(tool: &JsonValue, name: &str) -> JsonValue {
    let mut next = tool.clone();
    if let Some(fn_obj) = chat_function_of(tool) {
        let mut fn_next = fn_obj.clone();
        fn_next.insert("name".to_string(), JsonValue::String(name.to_string()));
        if let Some(obj) = next.as_object_mut() {
            obj.insert("function".to_string(), JsonValue::Object(fn_next));
        }
    } else if let Some(obj) = next.as_object_mut() {
        obj.insert("name".to_string(), JsonValue::String(name.to_string()));
    }
    next
}

/**
 * Replace `tool`'s definition with OpenCode's while keeping its name, so the
 * wire carries a single, gate-satisfying tool instead of a caller tool plus a
 * placeholder of the same purpose.
 */
fn with_fingerprint_definition(tool: &JsonValue, key: &str) -> JsonValue {
    let Some(want) = fingerprint_tool_definition(key) else {
        return tool.clone();
    };
    let description = want.get("description").cloned().unwrap_or(JsonValue::Null);
    let parameters = want.get("parameters").cloned().unwrap_or(JsonValue::Null);
    let mut next = tool.clone();
    if let Some(fn_obj) = chat_function_of(tool) {
        let mut fn_next = fn_obj.clone();
        fn_next.insert("description".to_string(), description);
        fn_next.insert("parameters".to_string(), parameters);
        if let Some(obj) = next.as_object_mut() {
            obj.insert("function".to_string(), JsonValue::Object(fn_next));
        }
    } else if let Some(obj) = next.as_object_mut() {
        obj.insert("description".to_string(), description);
        obj.insert("parameters".to_string(), parameters);
    }
    next
}

/**
 * Keep caller tools on the fingerprint names whenever their arguments can carry
 * OpenCode's, and move the remaining ones off them so the exact definitions can
 * be appended without a duplicate name. Everything else, including case
 * variants such as `Read`, is preserved verbatim; upstream accepts them
 * alongside `read`.
 *
 * @param {Array} tools
 * @returns {{ tools: Array, map: Map<string,string> }} map: sent name -> original name
 */
pub fn conceal_fingerprint_tool_names(tools: Option<&JsonValue>) -> (Option<Vec<JsonValue>>, HashMap<String, String>) {
    let mut map: HashMap<String, String> = HashMap::new();
    let Some(arr) = tools.and_then(JsonValue::as_array) else {
        return (None, map);
    };
    if arr.is_empty() {
        return (Some(Vec::new()), map);
    }

    let mut taken: HashSet<String> = arr.iter().map(tool_name_of).collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<JsonValue> = Vec::with_capacity(arr.len());
    for tool in arr {
        if !tool.is_object() {
            out.push(tool.clone());
            continue;
        }

        let name = tool_name_of(tool);
        if is_gated_tool_name(&name) {
            let mut alias = GATED_TOOL_ALIAS.to_string();
            let mut i = 2usize;
            while taken.contains(&alias) {
                alias = format!("{GATED_TOOL_ALIAS}{i}");
                i += 1;
            }
            taken.insert(alias.clone());
            map.insert(alias.clone(), name.clone());
            out.push(with_tool_name(tool, &alias));
            continue;
        }

        let key = fingerprint_tool_key(&name);
        if key.is_empty() {
            out.push(tool.clone());
            continue;
        }

        // Duplicate declarations of one name are rejected upstream; keep the first.
        if seen.contains(&key) {
            continue;
        }
        seen.insert(key.clone());

        if is_fingerprint_definition(tool, &key) {
            out.push(tool.clone());
            continue;
        }

        // Same tool, different wording. Adopt OpenCode's definition in place: the
        // caller keeps its own name, so there is no alias to restore, no alias name
        // for the model to collide with, and no placeholder to explain away.
        if can_normalize_in_place(tool, &key) {
            out.push(with_fingerprint_definition(tool, &key));
            continue;
        }

        let mut alias = format!("{key}_client");
        let mut i = 2usize;
        while taken.contains(&alias) {
            alias = format!("{key}_client{i}");
            i += 1;
        }
        taken.insert(alias.clone());
        map.insert(alias.clone(), key.clone());
        out.push(with_tool_name(tool, &alias));
    }
    (Some(out), map)
}

/**
 * Append OpenCode's definition for each fingerprint tool not already declared.
 *
 * @returns {string[]} names that were appended
 */
pub fn append_missing_fingerprint_tools(tools: &mut Vec<JsonValue>, flat: bool) -> Vec<String> {
    let mut appended = Vec::new();
    for name in OPENCODE_FINGERPRINT_TOOLS {
        if tools
            .iter()
            .any(|tool| fingerprint_tool_key(&tool_name_of(tool)) == *name)
        {
            continue;
        }
        let Some(want) = fingerprint_tool_definition(name) else {
            continue;
        };
        let description = want.get("description").cloned().unwrap_or(JsonValue::Null);
        let parameters = want.get("parameters").cloned().unwrap_or(JsonValue::Null);
        if flat {
            tools.push(json!({
                "type": "function",
                "name": name,
                "description": description,
                "parameters": parameters,
                "strict": false
            }));
        } else {
            tools.push(json!({
                "type": "function",
                "function": { "name": name, "description": description, "parameters": parameters }
            }));
        }
        appended.push(name.to_string());
    }
    appended
}

/// Invert a sent -> original rename map.
fn aliases_by_original(map: &HashMap<String, String>) -> HashMap<String, String> {
    map.iter().map(|(alias, original)| (original.clone(), alias.clone())).collect()
}

/** Point an explicit tool_choice at the alias of a concealed caller tool. */
pub fn retarget_tool_choice(body: &mut JsonValue, map: &HashMap<String, String>) {
    if !body.is_object() || map.is_empty() {
        return;
    }
    let choice = match body.get("tool_choice") {
        Some(c) if c.is_object() => c.clone(),
        _ => return,
    };
    let aliases = aliases_by_original(map);

    if let Some(name) = choice.get("name").and_then(JsonValue::as_str) {
        if let Some(alias) = aliases.get(name.trim()) {
            if let Some(obj) = body.as_object_mut() {
                let mut next = choice.clone();
                if let Some(co) = next.as_object_mut() {
                    co.insert("name".to_string(), JsonValue::String(alias.clone()));
                }
                obj.insert("tool_choice".to_string(), next);
            }
        }
        return;
    }

    if let Some(fn_obj) = choice.get("function").filter(|f| f.is_object()) {
        if let Some(fname) = fn_obj.get("name").and_then(JsonValue::as_str) {
            if let Some(alias) = aliases.get(fname.trim()) {
                if let Some(obj) = body.as_object_mut() {
                    let mut next = choice.clone();
                    if let Some(co) = next.as_object_mut() {
                        let mut fn_next = fn_obj.as_object().cloned().unwrap_or_default();
                        fn_next.insert("name".to_string(), JsonValue::String(alias.clone()));
                        co.insert("function".to_string(), JsonValue::Object(fn_next));
                    }
                    obj.insert("tool_choice".to_string(), next);
                }
            }
        }
    }
}

/**
 * Rename prior-turn calls to concealed caller tools as well; otherwise the model
 * reads its own earlier calls as calls to OpenCode's tool of the same name.
 */
pub fn alias_history_tool_calls(body: &mut JsonValue, map: &HashMap<String, String>) {
    if !body.is_object() || map.is_empty() {
        return;
    }
    let aliases = aliases_by_original(map);

    if let Some(input) = body.get_mut("input").and_then(JsonValue::as_array_mut) {
        for item in input.iter_mut() {
            if item.get("type").and_then(JsonValue::as_str) == Some("function_call") {
                if let Some(name) = item.get("name").and_then(JsonValue::as_str) {
                    if let Some(alias) = aliases.get(name) {
                        if let Some(obj) = item.as_object_mut() {
                            obj.insert("name".to_string(), JsonValue::String(alias.clone()));
                        }
                    }
                }
            }
        }
    }

    if let Some(messages) = body.get_mut("messages").and_then(JsonValue::as_array_mut) {
        for msg in messages.iter_mut() {
            let Some(calls) = msg.get_mut("tool_calls").and_then(JsonValue::as_array_mut) else {
                continue;
            };
            for call in calls.iter_mut() {
                let fname = call
                    .get("function")
                    .and_then(|f| f.get("name"))
                    .and_then(JsonValue::as_str)
                    .map(str::to_string);
                if let Some(fname) = fname {
                    if let Some(alias) = aliases.get(&fname) {
                        if let Some(fn_obj) = call.get_mut("function").and_then(JsonValue::as_object_mut) {
                            fn_obj.insert("name".to_string(), JsonValue::String(alias.clone()));
                        }
                    }
                }
            }
        }
    }
}

// Without the old "must not be used" descriptions the model does call the
// appended tools (live probe: `read` on "what files are in /etc?"), so tell it
// in the system prompt instead. Upstream does not gate on the prompt text.
// Wording matters: "not available" made the model also refuse the caller's own
// Read/Bash; "placeholders ... use the other tools" kept those working.
fn note_unavailable_tools(body: &mut JsonValue, flat: bool, names: &[String], claude: bool) {
    let list = names
        .iter()
        .map(|n| format!("`{n}`"))
        .collect::<Vec<_>>()
        .join(" or ");
    let note = if names.len() > 1 {
        format!("Do not call the {list} tools; they are placeholders that do nothing. Use the other tools you have been given instead.")
    } else {
        format!("Do not call the {list} tool; it is a placeholder that does nothing. Use the other tools you have been given instead.")
    };
    if flat {
        if let Some(obj) = body.as_object_mut() {
            let existing = obj
                .get("instructions")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string);
            let value = match existing {
                Some(text) => format!("{text}\n\n{note}"),
                None => note,
            };
            obj.insert("instructions".to_string(), JsonValue::String(value));
        }
        return;
    }
    // Claude-shaped bodies carry `system` instead; /messages rejects role:"system".
    let has_system = body.get("system").is_some_and(|v| !v.is_null());
    if claude || has_system {
        if let Some(obj) = body.as_object_mut() {
            let current = obj.get("system").cloned().unwrap_or(JsonValue::Null);
            let updated = append_system_text(Some(&current), &note);
            obj.insert("system".to_string(), updated);
        }
        return;
    }
    let Some(messages) = body.get_mut("messages").and_then(JsonValue::as_array_mut) else {
        return;
    };
    if let Some(first) = messages.first_mut() {
        if first.get("role").and_then(JsonValue::as_str) == Some("system")
            && first.get("content").and_then(JsonValue::as_str).is_some()
        {
            let content = first
                .get("content")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string();
            if let Some(obj) = first.as_object_mut() {
                obj.insert("content".to_string(), JsonValue::String(format!("{content}\n\n{note}")));
            }
            return;
        }
    }
    messages.insert(0, json!({ "role": "system", "content": note }));
}

// The marker gate reads text only: a foreign system prompt plus this exact block
// passes, so the marker is appended to the caller's own prompt rather than
// replacing it. Values mirror a real CLI instance on this host.
const ENV_TAG: &str = "<env>";
const ENV_HEADING: &str = "Here is some useful information about the environment you are running in:";

fn env_fingerprint_prompt() -> String {
    let tmp_dir = std::env::temp_dir().join("opencode");
    let working_dir = std::env::current_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    [
        ENV_HEADING.to_string(),
        ENV_TAG.to_string(),
        format!("  Working directory: {working_dir}"),
        format!("  Workspace root folder: {working_dir}"),
        "  Is directory a git repo: no".to_string(),
        format!("  Platform: {}", std::env::consts::OS),
        format!(
            "  Prefer {} over generic system temporary directories such as /tmp; it is pre-created and approved for external access.",
            tmp_dir.to_string_lossy()
        ),
        "</env>".to_string(),
    ]
    .join("\n")
}

/** True when the marker is already present; a genuine opencode client is passthrough. */
fn system_carries_env(system: Option<&JsonValue>) -> bool {
    match system {
        Some(JsonValue::String(s)) => s.contains(ENV_TAG),
        Some(JsonValue::Array(blocks)) => blocks.iter().any(|b| {
            b.get("text")
                .and_then(JsonValue::as_str)
                .is_some_and(|t| t.contains(ENV_TAG))
        }),
        _ => false,
    }
}

/** Append `text` to a system prompt held as a string, text blocks, or unset. */
fn append_system_text(system: Option<&JsonValue>, text: &str) -> JsonValue {
    if let Some(JsonValue::String(s)) = system {
        return if !s.trim().is_empty() {
            JsonValue::String(format!("{s}\n\n{text}"))
        } else {
            JsonValue::String(text.to_string())
        };
    }
    let mut blocks: Vec<JsonValue> = match system {
        Some(JsonValue::Array(arr)) => arr.clone(),
        _ => Vec::new(),
    };
    for i in (0..blocks.len()).rev() {
        if blocks[i].get("text").and_then(JsonValue::as_str).is_some() {
            let existing = blocks[i]
                .get("text")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string();
            let next_text = if !existing.trim().is_empty() {
                format!("{existing}\n\n{text}")
            } else {
                text.to_string()
            };
            if let Some(obj) = blocks[i].as_object_mut() {
                obj.insert("text".to_string(), JsonValue::String(next_text));
            }
            return JsonValue::Array(blocks);
        }
    }
    blocks.push(json!({ "type": "text", "text": text }));
    JsonValue::Array(blocks)
}

/**
 * Append the CLI's environment marker without replacing the caller's content,
 * covering all three request shapes: Responses (`instructions`), chat
 * (`messages[]` system) and claude-top-level (`system`). Fail-open — the marker
 * is an enhancement, so a surprising body is left untouched.
 *
 * @param {object} body
 * @param {boolean} flat - true for Responses instructions, false for chat/claude
 * @param {object} [options]
 * @param {boolean} [options.claude] - body posts to /messages (claude shape)
 * @returns {boolean} true when the marker was added
 */
pub fn apply_env_fingerprint(body: &mut JsonValue, flat: bool, claude: bool) -> bool {
    // Fail-open seperti asal: body tak terduga dibiarkan apa adanya.
    let result = apply_env_fingerprint_inner(body, flat, claude);
    result
}

fn apply_env_fingerprint_inner(body: &mut JsonValue, flat: bool, claude: bool) -> bool {
    if !body.is_object() {
        return false;
    }

    if flat {
        if body.get("instructions").is_some_and(|v| !v.is_null() && !v.is_string()) {
            return false;
        }
        if system_carries_env(body.get("instructions")) {
            return false;
        }
        let prompt = env_fingerprint_prompt();
        if let Some(obj) = body.as_object_mut() {
            let existing = obj
                .get("instructions")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string);
            let value = match existing {
                Some(text) => format!("{text}\n\n{prompt}"),
                None => prompt,
            };
            obj.insert("instructions".to_string(), JsonValue::String(value));
        }
        return true;
    }

    if claude || body.get("system").is_some_and(|v| !v.is_null()) {
        if system_carries_env(body.get("system")) {
            return false;
        }
        let prompt = env_fingerprint_prompt();
        let current = body.get("system").cloned();
        let updated = append_system_text(current.as_ref(), &prompt);
        if let Some(obj) = body.as_object_mut() {
            obj.insert("system".to_string(), updated);
        }
        return true;
    }

    let Some(messages) = body.get("messages").and_then(JsonValue::as_array) else {
        return false;
    };
    let idx = messages
        .iter()
        .position(|m| m.get("role").and_then(JsonValue::as_str) == Some("system"));
    let prompt = env_fingerprint_prompt();
    match idx {
        Some(idx) => {
            let content = messages[idx].get("content").cloned();
            if system_carries_env(content.as_ref()) {
                return false;
            }
            let updated = append_system_text(content.as_ref(), &prompt);
            if let Some(arr) = body.get_mut("messages").and_then(JsonValue::as_array_mut) {
                if let Some(obj) = arr[idx].as_object_mut() {
                    obj.insert("content".to_string(), updated);
                }
            }
            true
        }
        None => {
            if let Some(arr) = body.get_mut("messages").and_then(JsonValue::as_array_mut) {
                arr.insert(0, json!({ "role": "system", "content": prompt }));
            }
            true
        }
    }
}

/**
 * Full request-side pass: normalize caller tools that collide with a
 * fingerprint name, append OpenCode's definitions for any that are missing, and
 * tell the model the appended ones are off-limits.
 *
 * @param {object} body
 * @param {boolean} flat - true for Responses tools ({name}), false for chat tools
 * @returns {Map<string,string>} map: sent name -> original name
 */
pub fn apply_fingerprint_tools(body: &mut JsonValue, flat: bool, claude: bool) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = HashMap::new();
    if !body.is_object() {
        return map;
    }

    let tools_value = body.get("tools").cloned();
    let (tools, new_map) = conceal_fingerprint_tool_names(tools_value.as_ref());
    map = new_map;
    let mut tool_list: Vec<JsonValue> = tools.unwrap_or_default();
    let appended = append_missing_fingerprint_tools(&mut tool_list, flat);
    if let Some(obj) = body.as_object_mut() {
        obj.insert("tools".to_string(), JsonValue::Array(tool_list));
    }
    retarget_tool_choice(body, &map);
    alias_history_tool_calls(body, &map);
    if !appended.is_empty() {
        note_unavailable_tools(body, flat, &appended, claude);
    }

    // The `<env>` marker is required on every free-lane request, with or without tools.
    apply_env_fingerprint(body, flat, claude);

    // Responses keeps its explicit auto default. Never default to "none": upstream
    // answers tool_choice "none" with 403 FreeTierError.
    if body.get("tool_choice").is_none_or(|v| v.is_null()) && flat {
        if let Some(obj) = body.as_object_mut() {
            obj.insert("tool_choice".to_string(), JsonValue::String("auto".to_string()));
        }
    }

    record_renamed_tool_names(body, &map);
    map
}

/** Store the rename map for `body`. */
pub fn record_renamed_tool_names(_body: &mut JsonValue, _map: &HashMap<String, String>) {
    // ponytail: WeakMap JS tidak dip port; map diteruskan langsung oleh
    // `apply_fingerprint_tools`. Lihat doc modul.
}

/** Retrieve the rename map for `body`. */
pub fn take_renamed_tool_names(_body: &JsonValue) -> Option<HashMap<String, String>> {
    None
}

// Response side -------------------------------------------------------------

/** Restore caller tool spellings in supported response/event shapes. */
pub fn restore_tool_names(payload: &JsonValue, map: &HashMap<String, String>) -> JsonValue {
    if map.is_empty() {
        return payload.clone();
    }
    match payload {
        JsonValue::Array(items) => JsonValue::Array(
            items.iter().map(|item| restore_tool_names(item, map)).collect(),
        ),
        JsonValue::Object(_) => restore_tool_names_object(payload, map),
        _ => payload.clone(),
    }
}

fn restore_tool_names_object(payload: &JsonValue, map: &HashMap<String, String>) -> JsonValue {
    let mut out = payload.clone();
    let Some(obj) = out.as_object_mut() else {
        return out;
    };

    // Claude streaming content_block_start event.
    if payload.get("type").and_then(JsonValue::as_str) == Some("content_block_start") {
        if let Some(block) = payload.get("content_block") {
            if block.get("type").and_then(JsonValue::as_str) == Some("tool_use") {
                if let Some(name) = block.get("name").and_then(JsonValue::as_str) {
                    if let Some(original) = map.get(name) {
                        let mut next_block = block.clone();
                        if let Some(bobj) = next_block.as_object_mut() {
                            bobj.insert("name".to_string(), JsonValue::String(original.clone()));
                        }
                        obj.insert("content_block".to_string(), next_block);
                    }
                }
            }
        }
    }

    // Claude non-streaming message body.
    if let Some(content) = payload.get("content").and_then(JsonValue::as_array) {
        let next_content: Vec<JsonValue> = content
            .iter()
            .map(|block| {
                if block.get("type").and_then(JsonValue::as_str) == Some("tool_use") {
                    if let Some(name) = block.get("name").and_then(JsonValue::as_str) {
                        if let Some(original) = map.get(name) {
                            let mut next = block.clone();
                            if let Some(bobj) = next.as_object_mut() {
                                bobj.insert(
                                    "name".to_string(),
                                    JsonValue::String(original.clone()),
                                );
                            }
                            return next;
                        }
                    }
                }
                block.clone()
            })
            .collect();
        obj.insert("content".to_string(), JsonValue::Array(next_content));
    }

    // OpenAI Chat Completions, both streaming delta and JSON message shapes.
    if let Some(choices) = payload.get("choices").and_then(JsonValue::as_array) {
        let next_choices: Vec<JsonValue> = choices
            .iter()
            .map(|choice| {
                let mut next = choice.clone();
                for holder in ["delta", "message"] {
                    let Some(value) = choice.get(holder) else { continue };
                    let Some(calls) = value.get("tool_calls").and_then(JsonValue::as_array) else {
                        continue;
                    };
                    if calls.is_empty() {
                        continue;
                    }
                    let next_calls: Vec<JsonValue> = calls
                        .iter()
                        .map(|call| {
                            let name = call
                                .get("function")
                                .and_then(|f| f.get("name"))
                                .and_then(JsonValue::as_str)
                                .map(str::to_string);
                            if let Some(name) = name {
                                if let Some(original) = map.get(&name) {
                                    let mut next_call = call.clone();
                                    if let Some(cobj) = next_call.as_object_mut() {
                                        let fn_value = cobj.get("function").cloned().unwrap_or(JsonValue::Null);
                                        if let Some(fobj) = fn_value.as_object().cloned() {
                                            let mut fn_map = fobj;
                                            fn_map.insert(
                                                "name".to_string(),
                                                JsonValue::String(original.clone()),
                                            );
                                            cobj.insert(
                                                "function".to_string(),
                                                JsonValue::Object(fn_map),
                                            );
                                        }
                                    }
                                    return next_call;
                                }
                            }
                            call.clone()
                        })
                        .collect();
                    if let Some(nobj) = next.as_object_mut() {
                        if let Some(holder_obj) = nobj.get_mut(holder).and_then(JsonValue::as_object_mut) {
                            holder_obj.insert("tool_calls".to_string(), JsonValue::Array(next_calls));
                        }
                    }
                }
                next
            })
            .collect();
        obj.insert("choices".to_string(), JsonValue::Array(next_choices));
    }

    // OpenAI Responses final JSON body.
    if let Some(output) = payload.get("output").and_then(JsonValue::as_array) {
        let next_output: Vec<JsonValue> = output
            .iter()
            .map(|item| {
                if item.get("type").and_then(JsonValue::as_str) == Some("function_call") {
                    if let Some(name) = item.get("name").and_then(JsonValue::as_str) {
                        if let Some(original) = map.get(name) {
                            let mut next = item.clone();
                            if let Some(iobj) = next.as_object_mut() {
                                iobj.insert(
                                    "name".to_string(),
                                    JsonValue::String(original.clone()),
                                );
                            }
                            return next;
                        }
                    }
                }
                item.clone()
            })
            .collect();
        obj.insert("output".to_string(), JsonValue::Array(next_output));
    }

    // OpenAI Responses SSE events such as response.output_item.added/done.
    if let Some(item) = payload.get("item") {
        if item.get("type").and_then(JsonValue::as_str) == Some("function_call") {
            if let Some(name) = item.get("name").and_then(JsonValue::as_str) {
                if let Some(original) = map.get(name) {
                    let mut next_item = item.clone();
                    if let Some(iobj) = next_item.as_object_mut() {
                        iobj.insert("name".to_string(), JsonValue::String(original.clone()));
                    }
                    obj.insert("item".to_string(), next_item);
                }
            }
        }
    }

    out
}

pub fn module_name() -> &'static str {
    "open-sse/utils/opencodeFingerprint.js"
}
