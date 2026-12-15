//! Port 1:1 dari 9router `src/shared/constants/coworkPlugins.js` (72 baris).
//!
//! Default remote plugins for Claude Cowork (3p managedMcpServers,
//! HTTPS only) + local stdio plugins bridged via inline SSE endpoint.

#![allow(dead_code)]

use serde_json::{json, Map, Value};

/// Satu entri plugin (bentuk JS asal: name/title/description + url/oauth/
/// toolNames untuk remote, extensionUrl/command/args untuk lokal).
#[derive(Debug, Clone)]
pub struct CoworkPlugin {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub url: Option<&'static str>,
    pub transport: Option<&'static str>,
    pub oauth: bool,
    pub extension_url: Option<&'static str>,
    pub command: Option<&'static str>,
    pub args: &'static [&'static str],
    pub tool_names: &'static [&'static str],
}

/// `DEFAULT_PLUGINS` asal.
pub const DEFAULT_PLUGINS: &[CoworkPlugin] = &[
    CoworkPlugin {
        name: "exa",
        title: "Exa",
        description: "Real-time web search and code documentation",
        url: Some("https://mcp.exa.ai/mcp"),
        transport: Some("http"),
        oauth: false,
        extension_url: None,
        command: None,
        args: &[],
        tool_names: &["web_search_exa", "web_fetch_exa"],
    },
    CoworkPlugin {
        name: "tavily",
        title: "Tavily",
        description: "Real-time web search optimized for LLM agents",
        url: Some("https://mcp.tavily.com/mcp"),
        transport: Some("http"),
        oauth: true,
        extension_url: None,
        command: None,
        args: &[],
        tool_names: &["tavily_search", "tavily_extract", "tavily_crawl", "tavily_map"],
    },
];

/// `LOCAL_STDIO_PLUGINS` asal.
pub const LOCAL_STDIO_PLUGINS: &[CoworkPlugin] = &[CoworkPlugin {
    name: "browsermcp",
    title: "Browser MCP",
    description: "Control your running Chrome (requires Chrome extension)",
    url: None,
    transport: None,
    oauth: false,
    extension_url: Some("https://chromewebstore.google.com/detail/browser-mcp-automate-your/bjfgambnhccakkhmkepdoekmckoijdlc"),
    command: Some("npx"),
    args: &["-y", "@browsermcp/mcp@latest"],
    tool_names: &[
        "browser_navigate",
        "browser_snapshot",
        "browser_click",
        "browser_type",
        "browser_screenshot",
        "browser_get_console_logs",
        "browser_wait",
        "browser_press_key",
        "browser_go_back",
        "browser_go_forward",
    ],
}];

fn is_sse_url(url: &str) -> bool {
    // JS: /\/sse(\b|\/)/i.test(url)
    let lower = url.to_lowercase();
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut start = 0;
    while let Some(pos) = lower[start..].find("/sse") {
        let after = start + pos + 4;
        let boundary = match lower[after..].chars().next() {
            None => true,
            Some(c) => !is_word(c) || c == '/',
        };
        if boundary {
            return true;
        }
        start = after;
    }
    false
}

/// `buildManagedMcpServers(plugins)` asal: bangun `managedMcpServers`
/// (HTTPS only — entri tanpa `url` atau nama duplikat dilewati).
pub fn build_managed_mcp_servers(plugins: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for p in plugins {
        let Some(name) = p.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()) else { continue };
        let Some(url) = p.get("url").and_then(Value::as_str).filter(|s| !s.is_empty()) else { continue };
        if seen.iter().any(|s| s == name) {
            continue;
        }
        seen.push(name.to_string());
        let transport = p
            .get("transport")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| if is_sse_url(url) { "sse".to_string() } else { "http".to_string() });
        let mut entry = Map::new();
        entry.insert("name".to_string(), json!(name));
        entry.insert("url".to_string(), json!(url));
        entry.insert("transport".to_string(), json!(transport));
        if p.get("oauth").and_then(Value::as_bool) == Some(true) {
            entry.insert("oauth".to_string(), json!(true));
        }
        if let Some(tools) = p.get("toolNames").and_then(Value::as_array) {
            if !tools.is_empty() {
                // Strip any pre-existing "{name}-" prefixes (idempotent
                // across re-applies), then emit both bare +
                // single-prefixed variants to match runtime tool naming.
                let prefix = format!("{name}-");
                let mut bare: Vec<String> = Vec::new();
                for t in tools {
                    let Some(raw) = t.as_str().filter(|s| !s.is_empty()) else { continue };
                    let mut name_ = raw;
                    while let Some(rest) = name_.strip_prefix(prefix.as_str()) {
                        name_ = rest;
                    }
                    if !bare.iter().any(|b| b == name_) {
                        bare.push(name_.to_string());
                    }
                }
                let mut policy = Map::new();
                for t in &bare {
                    policy.insert(t.clone(), json!("allow"));
                    policy.insert(format!("{prefix}{t}"), json!("allow"));
                }
                entry.insert("toolPolicy".to_string(), Value::Object(policy));
            }
        }
        out.push(Value::Object(entry));
    }
    out
}

/// `DEFAULT_PLUGINS` sebagai JSON (bentuk asal) — untuk konsumen JSON route.
pub fn default_plugins_json() -> Vec<Value> {
    DEFAULT_PLUGINS
        .iter()
        .map(|p| {
            json!({
                "name": p.name,
                "title": p.title,
                "description": p.description,
                "url": p.url.unwrap_or(""),
                "transport": p.transport.unwrap_or("http"),
                "oauth": p.oauth,
                "toolNames": p.tool_names,
            })
        })
        .collect()
}

/// `LOCAL_STDIO_PLUGINS` sebagai JSON (bentuk asal) — untuk konsumen JSON route.
pub fn local_stdio_plugins_json() -> Vec<Value> {
    LOCAL_STDIO_PLUGINS
        .iter()
        .map(|p| {
            json!({
                "name": p.name,
                "title": p.title,
                "description": p.description,
                "extensionUrl": p.extension_url.unwrap_or(""),
                "command": p.command.unwrap_or(""),
                "args": p.args,
                "toolNames": p.tool_names,
            })
        })
        .collect()
}

pub fn module_name() -> &'static str {
    "src/shared/constants/coworkPlugins.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_servers_skip_no_url_and_dedup() {
        let plugins = vec![
            json!({ "name": "exa", "url": "https://mcp.exa.ai/mcp", "toolNames": ["web_search_exa"] }),
            json!({ "name": "exa", "url": "https://dup.example/mcp" }),
            json!({ "name": "nolocal", "command": "npx" }),
            json!({ "name": "sseone", "url": "https://x.example/sse", "oauth": true, "toolNames": ["sseone-tool", "tool"] }),
        ];
        let out = build_managed_mcp_servers(&plugins);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0]["transport"], json!("http"));
        assert_eq!(out[1]["transport"], json!("sse"));
        assert_eq!(out[1]["oauth"], json!(true));
        // Prefix "sseone-" distrip sekali → bare {"tool"} → policy tool + sseone-tool.
        assert_eq!(out[1]["toolPolicy"]["tool"], json!("allow"));
        assert_eq!(out[1]["toolPolicy"]["sseone-tool"], json!("allow"));
        assert_eq!(out[0]["toolPolicy"]["exa-web_search_exa"], json!("allow"));
    }
}
