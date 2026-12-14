//! port dari 9router `open-sse/utils/toolDeduper.js` — 1:1.
//!
//! ponytail: `CLAUDE_BLOCK` diambil dari `crate::open_sse_translator::schema`
//! (tree yang sama dengan `translator/index.rs`); `isDeepSeekModel` dari
//! `providers/models/helpers.rs` sudah terport penuh. Kedua modul itu
//! terdaftar di `src/main.rs` oleh koordinator — di batch ini verifikasi
//! lokal mendaftarkan keduanya sementara (lihat laporan wiring).
//! Pola regex DEDUP_RULES (`/^mcp__browsermcp__/`,
//! `/^mcp__Claude_in_Chrome__/`) diterapkan sebagai prefix check (tanpa
//! crate regex di workspace).

#![allow(dead_code)]

use serde_json::Value;

use crate::open_sse_providers_models_helpers::is_deepseek_model;
use crate::open_sse_translator::schema::CLAUDE_BLOCK;

/// Hasil `dedupeTools` asal: `{ tools, stripped }`.
#[derive(Debug, Clone)]
pub struct DedupeToolsResult {
    pub tools: Value,
    pub stripped: Vec<String>,
}

/// `getToolName(t)` asal.
fn get_tool_name(t: &Value) -> String {
    t.get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            t.get("function")
                .and_then(|f| f.get("name"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_default()
}

/// `matches(name, pattern)` asal.
fn matches(name: &str, pattern: ToolNamePattern) -> bool {
    match pattern {
        ToolNamePattern::Exact(exact) => name == exact,
        ToolNamePattern::Prefix(prefix) => name.starts_with(prefix),
    }
}

#[derive(Clone, Copy)]
enum ToolNamePattern {
    Exact(&'static str),
    Prefix(&'static str),
}

/// `DEDUP_RULES` asal persis (regex `^` -> prefix).
const DEDUP_RULES: &[(&[ToolNamePattern], &[ToolNamePattern])] = &[
    (
        &[
            ToolNamePattern::Exact("mcp__exa__web_search_exa"),
            ToolNamePattern::Exact("mcp__exa__web_fetch_exa"),
        ],
        &[
            ToolNamePattern::Exact("WebSearch"),
            ToolNamePattern::Exact("WebFetch"),
            ToolNamePattern::Exact("mcp__workspace__web_fetch"),
        ],
    ),
    (
        &[
            ToolNamePattern::Exact("mcp__tavily__tavily_search"),
            ToolNamePattern::Exact("mcp__tavily__tavily_extract"),
        ],
        &[
            ToolNamePattern::Exact("WebSearch"),
            ToolNamePattern::Exact("WebFetch"),
            ToolNamePattern::Exact("mcp__workspace__web_fetch"),
        ],
    ),
    (
        &[ToolNamePattern::Prefix("mcp__browsermcp__")],
        &[ToolNamePattern::Prefix("mcp__Claude_in_Chrome__")],
    ),
];

fn clean_stripped_tool_references(messages: &mut Value, stripped_names: &[String]) -> usize {
    if stripped_names.is_empty() {
        return 0;
    }
    let Some(messages) = messages.as_array_mut() else {
        return 0;
    };
    let mut cleaned = 0usize;
    for msg in messages.iter_mut() {
        let Some(content) = msg.get_mut("content").and_then(Value::as_array_mut) else {
            continue;
        };
        for block in content.iter_mut() {
            if block.get("type").and_then(Value::as_str) != Some(CLAUDE_BLOCK::TOOL_RESULT) {
                continue;
            }
            let Some(block_content) = block.get_mut("content").and_then(Value::as_array_mut) else {
                continue;
            };
            let removed: Vec<Value> = block_content
                .iter()
                .filter(|p| {
                    p.get("type").and_then(Value::as_str) == Some(CLAUDE_BLOCK::TOOL_REFERENCE)
                        && p.get("tool_name")
                            .and_then(Value::as_str)
                            .map(|n| stripped_names.iter().any(|s| s == n))
                            .unwrap_or(false)
                })
                .cloned()
                .collect();
            if removed.is_empty() {
                continue;
            }
            cleaned += removed.len();
            let kept: Vec<Value> = block_content
                .iter()
                .filter(|p| !removed.contains(p))
                .cloned()
                .collect();
            let replacement = if kept.is_empty() {
                let text = removed
                    .iter()
                    .map(|p| {
                        format!(
                            "[Tool {} is unavailable]",
                            p.get("tool_name").and_then(Value::as_str).unwrap_or("")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                vec![serde_json::json!({ "type": CLAUDE_BLOCK::TEXT, "text": text })]
            } else {
                kept
            };
            *block_content = replacement;
        }
    }
    cleaned
}

/// Opsi `dedupeTools(tools, opts)` asal.
#[derive(Debug, Clone, Default)]
pub struct DedupeToolsOptions {
    pub client_tool: Option<String>,
    pub model: Option<String>,
    pub messages: Option<Value>,
}

/// `dedupeTools(tools, opts)` asal.
pub fn dedupe_tools(tools: &Value, opts: &DedupeToolsOptions) -> DedupeToolsResult {
    let Some(tool_arr) = tools.as_array() else {
        return DedupeToolsResult {
            tools: tools.clone(),
            stripped: Vec::new(),
        };
    };
    if tool_arr.is_empty() {
        return DedupeToolsResult {
            tools: tools.clone(),
            stripped: Vec::new(),
        };
    }
    let names: Vec<String> = tool_arr.iter().map(get_tool_name).collect();
    let mut to_strip: Vec<String> = Vec::new();
    let mut to_drop: Vec<usize> = Vec::new();

    if opts.client_tool.as_deref() == Some("claude") {
        for (triggers, strip) in DEDUP_RULES {
            let has_trigger = names
                .iter()
                .any(|n| triggers.iter().any(|p| matches(n, *p)));
            if !has_trigger {
                continue;
            }
            for n in &names {
                if strip.iter().any(|p| matches(n, *p)) && !to_strip.contains(n) {
                    to_strip.push(n.clone());
                }
            }
        }
    }

    if is_deepseek_model(opts.model.as_deref()) {
        let mut seen: Vec<String> = Vec::new();
        for (i, tool) in tool_arr.iter().enumerate() {
            let n = get_tool_name(tool);
            if n.is_empty() {
                continue;
            }
            if seen.contains(&n) {
                to_drop.push(i);
            } else {
                seen.push(n);
            }
        }
    }

    if to_strip.is_empty() && to_drop.is_empty() {
        return DedupeToolsResult {
            tools: tools.clone(),
            stripped: Vec::new(),
        };
    }
    let mut messages = opts.messages.clone().unwrap_or(Value::Null);
    let _ = clean_stripped_tool_references(&mut messages, &to_strip);
    let out: Vec<Value> = tool_arr
        .iter()
        .enumerate()
        .filter(|(i, t)| !to_drop.contains(i) && !to_strip.contains(&get_tool_name(t)))
        .map(|(_, t)| t.clone())
        .collect();
    let mut stripped: Vec<String> = to_drop.iter().map(|i| names[*i].clone()).collect();
    stripped.extend(to_strip.iter().cloned());
    DedupeToolsResult {
        tools: Value::Array(out),
        stripped,
    }
}

pub fn module_name() -> &'static str {
    "open-sse/utils/toolDeduper.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn claude_exa_strips_builtin_web_tools() {
        let tools = json!([
            { "name": "mcp__exa__web_search_exa" },
            { "name": "WebSearch" },
            { "name": "Read" }
        ]);
        let opts = DedupeToolsOptions {
            client_tool: Some("claude".to_string()),
            ..Default::default()
        };
        let out = dedupe_tools(&tools, &opts);
        assert_eq!(out.stripped, vec!["WebSearch".to_string()]);
        assert_eq!(out.tools.as_array().unwrap().len(), 2);
    }

    #[test]
    fn deepseek_dedups_exact_names_first_wins() {
        let tools = json!([{ "name": "a" }, { "name": "a" }, { "name": "b" }]);
        let opts = DedupeToolsOptions {
            model: Some("deepseek-chat".to_string()),
            ..Default::default()
        };
        let out = dedupe_tools(&tools, &opts);
        assert_eq!(out.tools.as_array().unwrap().len(), 2);
        assert_eq!(out.stripped, vec!["a".to_string()]);
    }
}
