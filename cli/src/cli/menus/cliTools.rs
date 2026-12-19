//! Port dari 9router `cli/src/cli/menus/cliTools.js` v0.5.123 untuk 9router-rs.
//!
//! Input teks bernomor via stdin (bukan enquirer upstream). Endpoint naik
//! lewat `crate::api_client`: GET/POST/DELETE
//! `/api/cli-tools/{tool}-settings`, GET `/api/cli-tools/hermes-profiles`,
//! GET `/api/keys`, GET `/api/models`, GET `/api/tunnel/status`.
//!
//! ponytail: util `modelSelector` masih stub, jadi pemilihan model memakai
//! daftar bernomor dari `/api/models` + entri manual di file ini — bukan
//! grouping provider/search upstream. Upgrade: panggil
//! `crate::model_selector::select_model_from_list` bila sudah diport.

use serde_json::{json, Value};

use crate::api_client;
use crate::display::{show_status, StatusType};
use crate::input::{confirm_async, pause_async, prompt};

pub fn module_name() -> &'static str {
    "cli/src/cli/menus/cliTools.js"
}

const RESET: &str = "\x1b[0m";
const GREEN: &str = "\x1b[32m";
const RED: &str = "\x1b[31m";
const DIM: &str = "\x1b[2m";
const CYAN: &str = "\x1b[36m";

const CLAUDE_MODEL_TYPES: &[(&str, &str, &str)] = &[
    ("sonnet", "ANTHROPIC_DEFAULT_SONNET_MODEL", "cc/claude-sonnet-4-5-20250929"),
    ("opus", "ANTHROPIC_DEFAULT_OPUS_MODEL", "cc/claude-opus-4-5-20251101"),
    ("haiku", "ANTHROPIC_DEFAULT_HAIKU_MODEL", "cc/claude-haiku-4-5-20251001"),
];

fn str_field(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn nested_str(v: &Value, path: &[&str]) -> String {
    let mut cur = v;
    for key in path {
        match cur.get(*key) {
            Some(next) => cur = next,
            None => return String::new(),
        }
    }
    cur.as_str().unwrap_or("").to_string()
}

fn failed_header() -> String {
    format!("  {RED}Failed to load settings{RESET}")
}

fn not_configured_lines() -> String {
    format!("Status:   {RED}✗ Not configured{RESET}\n{DIM}Run \"Quick Setup\" to configure{RESET}")
}

async fn endpoint_url() -> String {
    match api_client::get_tunnel_status().await {
        r if r.success => {
            let data = r.data.get("tunnel").cloned().unwrap_or_else(|| r.data.clone());
            let enabled = data.get("enabled").and_then(Value::as_bool).unwrap_or(false);
            let public = str_field(&data, "publicUrl");
            let public = public.trim_end_matches('/');
            if enabled && !public.is_empty() {
                format!("{public}/v1")
            } else {
                "http://localhost:20228/v1".to_string()
            }
        }
        _ => "http://localhost:20228/v1".to_string(),
    }
}

async fn first_api_key() -> Option<String> {
    let result = api_client::get_api_keys().await;
    if !result.success {
        return None;
    }
    result
        .data
        .get("keys")
        .and_then(Value::as_array)
        .and_then(|keys| keys.first())
        .map(|k| str_field(k, "key"))
        .filter(|s| !s.is_empty())
}

async fn load_model_ids() -> Vec<String> {
    let result = api_client::get_models().await;
    if !result.success {
        return Vec::new();
    }
    let Some(models) = result.data.get("models").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for m in models {
        let full = str_field(m, "fullModel");
        if !full.is_empty() {
            out.push(full);
            continue;
        }
        let provider = str_field(m, "provider");
        let model = str_field(m, "model");
        if !provider.is_empty() && !model.is_empty() {
            out.push(format!("{provider}/{model}"));
        }
    }
    out
}

/// ponytail: pengganti lean `selectModelFromList` (util masih stub).
async fn select_model(title: &str, current: &str) -> Option<String> {
    let models = load_model_ids().await;
    println!("\n🎯 {title}");
    println!("{}", "=".repeat(50));
    if !current.is_empty() {
        println!("Current: {current}\n");
    }
    if models.is_empty() {
        println!("  No models found. Enter a custom model ID.");
        println!("  0. Cancel");
        let act = prompt("\nSelect option (Enter custom model ID or 0): ");
        let trimmed = act.trim();
        if trimmed == "0" || trimmed.is_empty() {
            return None;
        }
        return Some(trimmed.to_string());
    }
    for (i, m) in models.iter().enumerate() {
        println!("  {}. {m}", i + 1);
    }
    println!("\n  m. ✍️  Enter custom model ID");
    println!("  0. Cancel");

    loop {
        let input = prompt("\nEnter choice (number / m / 0): ");
        let trimmed = input.trim();
        if trimmed.is_empty() || trimmed == "0" {
            return None;
        }
        if trimmed.eq_ignore_ascii_case("m") {
            let custom = prompt("Enter custom model ID: ");
            let custom = custom.trim().to_string();
            if !custom.is_empty() {
                return Some(custom);
            }
            continue;
        }
        match trimmed.parse::<usize>() {
            Ok(n) if n >= 1 && n <= models.len() => return Some(models[n - 1].clone()),
            _ => {
                show_status("Invalid choice", StatusType::Error);
                pause_async().await;
            }
        }
    }
}

// ─── Claude Code ──────────────────────────────────────────────────────────────

async fn claude_header() -> String {
    let result = api_client::get_cli_tool_settings("claude", None).await;
    if !result.success {
        return failed_header();
    }
    let settings = result.data.get("settings").cloned().unwrap_or(Value::Null);
    let current_url = nested_str(&settings, &["env", "ANTHROPIC_BASE_URL"]);
    let current_key = nested_str(&settings, &["env", "ANTHROPIC_AUTH_TOKEN"]);
    if !current_url.is_empty() {
        let mut lines = vec![
            format!("Status:   {GREEN}✓ Configured{RESET}"),
            format!("Endpoint: {CYAN}{current_url}{RESET}"),
        ];
        if !current_key.is_empty() {
            let prefix: String = current_key.chars().take(10).collect();
            lines.push(format!("API Key:  {DIM}{prefix}...{RESET}"));
        }
        lines.join("\n")
    } else {
        format!("Status:   {RED}✗ Not configured{RESET}\n{DIM}Run \"Quick Setup\" to configure{RESET}")
    }
}

async fn claude_model(env_key: &str) -> String {
    let result = api_client::get_cli_tool_settings("claude", None).await;
    if !result.success {
        return "Not set".to_string();
    }
    let v = nested_str(&result.data, &["settings", "env", env_key]);
    if v.is_empty() { "Not set".to_string() } else { v }
}

async fn claude_quick_setup() {
    let endpoint = endpoint_url().await;
    let Some(api_key) = first_api_key().await else {
        show_status("No API keys found. Create one in API Keys menu first.", StatusType::Error);
        pause_async().await;
        return;
    };
    let mut env = serde_json::Map::new();
    env.insert("ANTHROPIC_BASE_URL".to_string(), json!(endpoint));
    env.insert("ANTHROPIC_AUTH_TOKEN".to_string(), json!(api_key));
    env.insert("API_TIMEOUT_MS".to_string(), json!("600000"));
    for (_, env_key, default) in CLAUDE_MODEL_TYPES {
        env.insert(env_key.to_string(), json!(default));
    }
    let result = api_client::apply_cli_tool_settings("claude", json!({ "env": Value::Object(env) })).await;
    let msg = if result.success {
        "Quick Setup completed!".to_string()
    } else {
        format!("Failed: {}", result.error.unwrap_or_default())
    };
    show_status(
        &msg,
        if result.success { StatusType::Success } else { StatusType::Error },
    );
    pause_async().await;
}

async fn claude_select_model(model_type: (&str, &str, &str)) {
    let (name, env_key, _) = model_type;
    let current = claude_model(env_key).await;
    let Some(selected) = select_model(&format!("Select {name} Model"), &current).await else {
        return;
    };

    let mut env = serde_json::Map::new();
    env.insert(env_key.to_string(), json!(selected));

    let settings_result = api_client::get_cli_tool_settings("claude", None).await;
    let base_url = settings_result
        .data
        .get("settings")
        .map(|s| nested_str(s, &["env", "ANTHROPIC_BASE_URL"]))
        .unwrap_or_default();
    if base_url.is_empty() {
        env.insert("ANTHROPIC_BASE_URL".to_string(), json!(endpoint_url().await));
        env.insert("API_TIMEOUT_MS".to_string(), json!("600000"));
        if let Some(api_key) = first_api_key().await {
            env.insert("ANTHROPIC_AUTH_TOKEN".to_string(), json!(api_key));
        }
    }

    let result = api_client::apply_cli_tool_settings("claude", json!({ "env": Value::Object(env.clone()) })).await;
    let selected_label = env.get(env_key).and_then(Value::as_str).unwrap_or("");
    let msg = if result.success {
        format!("{name} → {selected_label} saved!")
    } else {
        format!("Failed: {}", result.error.unwrap_or_default())
    };
    show_status(
        &msg,
        if result.success { StatusType::Success } else { StatusType::Error },
    );
    pause_async().await;
}

async fn reset_tool(tool: &str, profile: Option<&str>, ok_message: String) {
    let result = api_client::reset_cli_tool_settings(tool, profile).await;
    let msg = if result.success {
        ok_message
    } else {
        format!("Failed: {}", result.error.unwrap_or_default())
    };
    show_status(
        &msg,
        if result.success { StatusType::Success } else { StatusType::Error },
    );
    pause_async().await;
}

async fn show_claude_menu() {
    loop {
        println!("\n🔧 Claude Code Settings");
        println!("{}", claude_header().await);
        let sonnet = claude_model("ANTHROPIC_DEFAULT_SONNET_MODEL").await;
        let opus = claude_model("ANTHROPIC_DEFAULT_OPUS_MODEL").await;
        let haiku = claude_model("ANTHROPIC_DEFAULT_HAIKU_MODEL").await;
        println!("\n  1. ⚡ Quick Setup (recommended)");
        println!("  2. Sonnet → {sonnet}");
        println!("  3. Opus → {opus}");
        println!("  4. Haiku → {haiku}");
        println!("  5. Reset to Default");
        println!("  0. ← Back");

        match prompt("\nSelect option: ").trim() {
            "1" => claude_quick_setup().await,
            "2" => claude_select_model(CLAUDE_MODEL_TYPES[0]).await,
            "3" => claude_select_model(CLAUDE_MODEL_TYPES[1]).await,
            "4" => claude_select_model(CLAUDE_MODEL_TYPES[2]).await,
            "5" => reset_tool("claude", None, "Settings reset successfully!".to_string()).await,
            "0" | "" => return,
            _ => {
                show_status("Invalid option", StatusType::Error);
                pause_async().await;
            }
        }
    }
}

// ─── Codex CLI ────────────────────────────────────────────────────────────────

fn parse_toml_value(config: &str, key: &str) -> String {
    for line in config.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(key) {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('=') {
                let rest = rest.trim().trim_matches('"');
                return rest.to_string();
            }
        }
    }
    String::new()
}

async fn codex_header() -> String {
    let result = api_client::get_cli_tool_settings("codex", None).await;
    if !result.success {
        return failed_header();
    }
    if !result.data.get("installed").and_then(Value::as_bool).unwrap_or(false) {
        return format!("Status:   {RED}✗ Codex CLI not installed{RESET}");
    }
    if !result.data.get("has9Router").and_then(Value::as_bool).unwrap_or(false) {
        return not_configured_lines();
    }
    let config = str_field(&result.data, "config");
    let base_url = parse_toml_value(&config, "base_url");
    let model = parse_toml_value(&config, "model");
    let mut lines = vec![format!("Status:   {GREEN}✓ Configured{RESET}")];
    if !base_url.is_empty() {
        lines.push(format!("Endpoint: {CYAN}{base_url}{RESET}"));
    }
    if !model.is_empty() {
        lines.push(format!("Model:    {DIM}{model}{RESET}"));
    }
    lines.join("\n")
}

async fn generic_quick_setup(tool: &str, title: &str, default_model: &str, ok_message: &str) {
    let endpoint = endpoint_url().await;
    let Some(api_key) = first_api_key().await else {
        show_status("No API keys found. Create one in API Keys menu first.", StatusType::Error);
        pause_async().await;
        return;
    };
    let Some(model) = select_model(&format!("Select {title} Model"), default_model).await else {
        return;
    };
    let result = api_client::apply_cli_tool_settings(
        tool,
        json!({ "baseUrl": endpoint, "apiKey": api_key, "model": model }),
    )
    .await;
    let msg = if result.success {
        ok_message.to_string()
    } else {
        format!("Failed: {}", result.error.unwrap_or_default())
    };
    show_status(
        &msg,
        if result.success { StatusType::Success } else { StatusType::Error },
    );
    pause_async().await;
}

async fn show_codex_menu() {
    loop {
        println!("\n🤖 Codex CLI Settings");
        println!("{}", codex_header().await);
        println!("\n  1. ⚡ Quick Setup");
        println!("  2. Reset to Default");
        println!("  0. ← Back");
        match prompt("\nSelect option: ").trim() {
            "1" => generic_quick_setup("codex", "Codex", "cx/claude-sonnet-4-5-20250929", "Codex setup completed!").await,
            "2" => reset_tool("codex", None, "Codex settings reset!".to_string()).await,
            "0" | "" => return,
            _ => {
                show_status("Invalid option", StatusType::Error);
                pause_async().await;
            }
        }
    }
}

// ─── Factory Droid ────────────────────────────────────────────────────────────

async fn droid_header() -> String {
    let result = api_client::get_cli_tool_settings("droid", None).await;
    if !result.success {
        return failed_header();
    }
    if !result.data.get("installed").and_then(Value::as_bool).unwrap_or(false) {
        return format!("Status:   {RED}✗ Factory Droid not installed{RESET}");
    }
    if !result.data.get("has9Router").and_then(Value::as_bool).unwrap_or(false) {
        return not_configured_lines();
    }
    let custom = result
        .data
        .get("settings")
        .and_then(|s| s.get("customModels"))
        .and_then(Value::as_array)
        .and_then(|list| list.iter().find(|m| str_field(m, "id") == "custom:9Router-0").cloned())
        .unwrap_or(Value::Null);
    let mut lines = vec![format!("Status:   {GREEN}✓ Configured{RESET}")];
    let base_url = str_field(&custom, "baseUrl");
    let model = str_field(&custom, "model");
    if !base_url.is_empty() {
        lines.push(format!("Endpoint: {CYAN}{base_url}{RESET}"));
    }
    if !model.is_empty() {
        lines.push(format!("Model:    {DIM}{model}{RESET}"));
    }
    lines.join("\n")
}

async fn show_droid_menu() {
    loop {
        println!("\n🤖 Factory Droid Settings");
        println!("{}", droid_header().await);
        println!("\n  1. ⚡ Quick Setup");
        println!("  2. Reset to Default");
        println!("  0. ← Back");
        match prompt("\nSelect option: ").trim() {
            "1" => generic_quick_setup("droid", "Droid", "cc/claude-sonnet-4-5-20250929", "Factory Droid setup completed!").await,
            "2" => reset_tool("droid", None, "Factory Droid settings reset!".to_string()).await,
            "0" | "" => return,
            _ => {
                show_status("Invalid option", StatusType::Error);
                pause_async().await;
            }
        }
    }
}

// ─── Open Claw ────────────────────────────────────────────────────────────────

async fn openclaw_header() -> String {
    let result = api_client::get_cli_tool_settings("openclaw", None).await;
    if !result.success {
        return failed_header();
    }
    if !result.data.get("installed").and_then(Value::as_bool).unwrap_or(false) {
        return format!("Status:   {RED}✗ Open Claw not installed{RESET}");
    }
    if !result.data.get("has9Router").and_then(Value::as_bool).unwrap_or(false) {
        return not_configured_lines();
    }
    let settings = result.data.get("settings").cloned().unwrap_or(Value::Null);
    let provider = settings
        .get("models")
        .and_then(|m| m.get("providers"))
        .and_then(|p| p.get("9router"))
        .cloned()
        .unwrap_or(Value::Null);
    let primary = nested_str(&settings, &["agents", "defaults", "model", "primary"]);
    let model = if let Some(stripped) = primary.strip_prefix("9router/") {
        stripped.to_string()
    } else {
        provider
            .get("models")
            .and_then(Value::as_array)
            .and_then(|list| list.first())
            .map(|m| str_field(m, "id"))
            .unwrap_or_default()
    };
    let mut lines = vec![format!("Status:   {GREEN}✓ Configured{RESET}")];
    let base_url = str_field(&provider, "baseUrl");
    if !base_url.is_empty() {
        lines.push(format!("Endpoint: {CYAN}{base_url}{RESET}"));
    }
    if !model.is_empty() {
        lines.push(format!("Model:    {DIM}{model}{RESET}"));
    }
    lines.join("\n")
}

async fn show_openclaw_menu() {
    loop {
        println!("\n🦞 Open Claw Settings");
        println!("{}", openclaw_header().await);
        println!("\n  1. ⚡ Quick Setup");
        println!("  2. Reset to Default");
        println!("  0. ← Back");
        match prompt("\nSelect option: ").trim() {
            "1" => generic_quick_setup("openclaw", "OpenClaw", "cc/claude-sonnet-4-5-20250929", "Open Claw setup completed!").await,
            "2" => reset_tool("openclaw", None, "Open Claw settings reset!".to_string()).await,
            "0" | "" => return,
            _ => {
                show_status("Invalid option", StatusType::Error);
                pause_async().await;
            }
        }
    }
}

// ─── OpenCode CLI ─────────────────────────────────────────────────────────────

async fn opencode_header() -> String {
    let result = api_client::get_cli_tool_settings("opencode", None).await;
    if !result.success {
        return failed_header();
    }
    if !result.data.get("installed").and_then(Value::as_bool).unwrap_or(false) {
        return format!("Status:   {RED}✗ OpenCode CLI not installed{RESET}");
    }
    if !result.data.get("has9Router").and_then(Value::as_bool).unwrap_or(false) {
        return not_configured_lines();
    }
    let oc = result.data.get("opencode").cloned().unwrap_or(Value::Null);
    let mut lines = vec![format!("Status:   {GREEN}✓ Configured{RESET}")];
    let base_url = str_field(&oc, "baseURL");
    let active = str_field(&oc, "activeModel");
    if !base_url.is_empty() {
        lines.push(format!("Endpoint: {CYAN}{base_url}{RESET}"));
    }
    if !active.is_empty() {
        lines.push(format!("Active:   {DIM}{active}{RESET}"));
    }
    if let Some(models) = oc.get("models").and_then(Value::as_array) {
        if !models.is_empty() {
            let joined: Vec<String> = models.iter().map(|m| m.as_str().unwrap_or("").to_string()).collect();
            lines.push(format!("Models:   {DIM}{}{RESET}", joined.join(", ")));
        }
    }
    lines.join("\n")
}

async fn opencode_quick_setup() {
    let endpoint = endpoint_url().await;
    let Some(api_key) = first_api_key().await else {
        show_status("No API keys found. Create one in API Keys menu first.", StatusType::Error);
        pause_async().await;
        return;
    };
    let Some(first_model) = select_model("Select Active Model (OpenCode)", "").await else {
        return;
    };
    let mut models = vec![first_model.clone()];

    loop {
        if !confirm_async(&format!("Add another model? (current: {})", models.len())).await {
            break;
        }
        let Some(next) = select_model(&format!("Add Model #{}", models.len() + 1), &models.join(", ")).await else {
            break;
        };
        if !models.contains(&next) {
            models.push(next);
        }
    }

    let mut subagent_model = first_model.clone();
    if confirm_async(&format!("Set a different subagent model? (default: {first_model})")).await {
        if let Some(picked) = select_model("Select Subagent Model", &first_model).await {
            subagent_model = picked;
        }
    }

    let result = api_client::apply_cli_tool_settings(
        "opencode",
        json!({
            "baseUrl": endpoint,
            "apiKey": api_key,
            "models": models,
            "activeModel": first_model,
            "subagentModel": subagent_model,
        }),
    )
    .await;
    let msg = if result.success {
        "OpenCode setup completed!".to_string()
    } else {
        format!("Failed: {}", result.error.unwrap_or_default())
    };
    show_status(
        &msg,
        if result.success { StatusType::Success } else { StatusType::Error },
    );
    pause_async().await;
}

async fn show_opencode_menu() {
    loop {
        println!("\n💻 OpenCode CLI Settings");
        println!("{}", opencode_header().await);
        println!("\n  1. ⚡ Quick Setup");
        println!("  2. Reset to Default");
        println!("  0. ← Back");
        match prompt("\nSelect option: ").trim() {
            "1" => opencode_quick_setup().await,
            "2" => reset_tool("opencode", None, "OpenCode settings reset!".to_string()).await,
            "0" | "" => return,
            _ => {
                show_status("Invalid option", StatusType::Error);
                pause_async().await;
            }
        }
    }
}

// ─── Hermes Agent ─────────────────────────────────────────────────────────────

async fn fetch_hermes_profiles() -> Vec<Value> {
    let result = api_client::list_hermes_profiles().await;
    if !result.success {
        return Vec::new();
    }
    result
        .data
        .get("profiles")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn hermes_profile_line(p: &Value) -> String {
    let name_field = str_field(p, "name");
    let display = str_field(p, "displayName");
    let is_default = p.get("isDefault").and_then(Value::as_bool).unwrap_or(false);
    let name = if !display.is_empty() && !is_default {
        format!("{name_field} ({display})")
    } else {
        name_field
    };
    let state = if p.get("has9Router").and_then(Value::as_bool).unwrap_or(false) {
        format!("{GREEN}✓ 9router{RESET}")
    } else if !str_field(p, "baseUrl").is_empty() {
        format!("{RED}other: {}{RESET}", str_field(p, "baseUrl"))
    } else {
        format!("{RED}✗ not configured{RESET}")
    };
    let model = str_field(p, "model");
    let model_part = if model.is_empty() { String::new() } else { format!(" {DIM}· {model}{RESET}") };
    format!("{name} — {state}{model_part}")
}

async fn hermes_header(active_profile: &str, profiles: &[Value]) -> String {
    let result = api_client::get_cli_tool_settings("hermes", Some(active_profile)).await;
    if !result.success {
        return failed_header();
    }
    if !result.data.get("installed").and_then(Value::as_bool).unwrap_or(false) {
        return format!("Status:   {RED}✗ Hermes Agent not installed{RESET}");
    }
    let profile_name = result
        .data
        .get("profile")
        .map(|p| str_field(p, "name"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| active_profile.to_string());
    let has_router = result.data.get("has9Router").and_then(Value::as_bool).unwrap_or(false);
    let mut lines: Vec<String> = Vec::new();
    if has_router {
        lines.push(format!("Status:   {GREEN}✓ Configured{RESET} ({profile_name})"));
    } else {
        lines.push(format!("Status:   {RED}✗ Not configured{RESET} ({profile_name})"));
        lines.push(format!("{DIM}Run \"Quick Setup\" to configure{RESET}"));
    }
    let settings = result.data.get("settings").cloned().unwrap_or(Value::Null);
    let base_url = nested_str(&settings, &["model", "base_url"]);
    let model_default = nested_str(&settings, &["model", "default"]);
    if !base_url.is_empty() {
        lines.push(format!("Endpoint: {CYAN}{base_url}{RESET}"));
    }
    if !model_default.is_empty() {
        lines.push(format!("Model:    {DIM}{model_default}{RESET}"));
    }
    if profiles.len() > 1 {
        let summary: Vec<String> = profiles
            .iter()
            .map(|p| {
                let mark = if p.get("has9Router").and_then(Value::as_bool).unwrap_or(false) {
                    format!("{GREEN}✓{RESET}")
                } else {
                    format!("{RED}✗{RESET}")
                };
                format!("{}{}", str_field(p, "name"), mark)
            })
            .collect();
        lines.push(format!("Profiles:  {}{RESET}", summary.join(" ")));
    }
    lines.join("\n")
}

async fn hermes_quick_setup(active_profile: &str) {
    let endpoint = endpoint_url().await;
    let Some(api_key) = first_api_key().await else {
        show_status("No API keys found. Create one in API Keys menu first.", StatusType::Error);
        pause_async().await;
        return;
    };
    let Some(model) = select_model(&format!("Select Hermes Model ({active_profile})"), "").await else {
        return;
    };
    let result = api_client::apply_cli_tool_settings(
        "hermes",
        json!({
            "profile": active_profile,
            "baseUrl": endpoint,
            "apiKey": api_key,
            "model": model,
        }),
    )
    .await;
    let msg = if result.success {
        format!("Hermes setup completed for profile \"{active_profile}\"!")
    } else {
        format!("Failed: {}", result.error.unwrap_or_default())
    };
    show_status(
        &msg,
        if result.success { StatusType::Success } else { StatusType::Error },
    );
    pause_async().await;
}

async fn hermes_apply_all() {
    let endpoint = endpoint_url().await;
    let Some(api_key) = first_api_key().await else {
        show_status("No API keys found. Create one in API Keys menu first.", StatusType::Error);
        pause_async().await;
        return;
    };
    let Some(model) = select_model("Select Model (used only for profiles with no model yet)", "").await else {
        return;
    };
    let result = api_client::apply_cli_tool_settings(
        "hermes",
        json!({ "applyToAll": true, "baseUrl": endpoint, "apiKey": api_key, "model": model }),
    )
    .await;
    if !result.success {
        show_status(&format!("Failed: {}", result.error.unwrap_or_default()), StatusType::Error);
        pause_async().await;
        return;
    }
    let updated = result.data.get("updated").and_then(Value::as_i64).unwrap_or(0);
    let results: Vec<Value> = result
        .data
        .get("results")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let skipped: Vec<&Value> = results
        .iter()
        .filter(|r| str_field(r, "status") != "updated")
        .collect();
    if skipped.is_empty() {
        show_status(&format!("Endpoint applied to {updated} profile(s)."), StatusType::Success);
    } else {
        let detail: Vec<String> = skipped
            .iter()
            .map(|r| {
                let reason = str_field(r, "reason");
                let reason = if reason.is_empty() { str_field(r, "status") } else { reason };
                format!("  {}: {reason}", str_field(r, "profile"))
            })
            .collect();
        show_status(
            &format!(
                "Updated {updated} profile(s), skipped {}:\n{}",
                skipped.len(),
                detail.join("\n")
            ),
            if updated > 0 { StatusType::Success } else { StatusType::Error },
        );
    }
    pause_async().await;
}

async fn show_hermes_menu() {
    let mut active_profile = "default".to_string();
    loop {
        let profiles = fetch_hermes_profiles().await;
        if !profiles.is_empty() && !profiles.iter().any(|p| str_field(p, "name") == active_profile) {
            active_profile = "default".to_string();
        }

        println!("\n⚡ Hermes Agent Settings");
        println!("{}", hermes_header(&active_profile, &profiles).await);
        println!("\n  1. 🎯 Profile: {active_profile}");
        println!("  2. ⚡ Quick Setup");
        println!("  3. 🔁 Apply to All Profiles");
        println!("  4. ↺ Reset Profile: {active_profile}");
        println!("  0. ← Back");

        match prompt("\nSelect option: ").trim() {
            "1" => {
                let profiles = fetch_hermes_profiles().await;
                if profiles.is_empty() {
                    show_status("No Hermes profiles found.", StatusType::Error);
                    pause_async().await;
                    continue;
                }
                for (i, p) in profiles.iter().enumerate() {
                    println!("  {}. {}", i + 1, hermes_profile_line(p));
                }
                println!("  0. Cancel");
                let choice = prompt("\nSelect Hermes profile: ");
                match choice.trim().parse::<usize>() {
                    Ok(n) if n >= 1 && n <= profiles.len() => {
                        active_profile = str_field(&profiles[n - 1], "name");
                        show_status(&format!("Active profile: \"{active_profile}\""), StatusType::Success);
                        pause_async().await;
                    }
                    _ => {}
                }
            }
            "2" => hermes_quick_setup(&active_profile).await,
            "3" => hermes_apply_all().await,
            "4" => {
                reset_tool(
                    "hermes",
                    Some(&active_profile),
                    format!("Hermes settings reset for profile \"{active_profile}\"!"),
                )
                .await
            }
            "0" | "" => return,
            _ => {
                show_status("Invalid option", StatusType::Error);
                pause_async().await;
            }
        }
    }
}

// ─── Main CLI Tools Menu ──────────────────────────────────────────────────────

/// Main CLI Tools menu — padanan `showCliToolsMenu(port, breadcrumb)`.
pub async fn show_cli_tools_menu() {
    loop {
        println!("\n🔧 CLI Tools");
        println!("Configure CLI tools to use 9Router");
        println!("Endpoint: {}", endpoint_url().await);
        println!("\n  1. Claude Code");
        println!("  2. Codex CLI");
        println!("  3. Factory Droid");
        println!("  4. Open Claw");
        println!("  5. OpenCode");
        println!("  6. Hermes");
        println!("  0. ← Back");

        match prompt("\nSelect option: ").trim() {
            "1" => show_claude_menu().await,
            "2" => show_codex_menu().await,
            "3" => show_droid_menu().await,
            "4" => show_openclaw_menu().await,
            "5" => show_opencode_menu().await,
            "6" => show_hermes_menu().await,
            "0" | "" => return,
            _ => {
                show_status("Invalid option", StatusType::Error);
                pause_async().await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_toml_values() {
        let cfg = "model = \"cx/gpt-5\"\nbase_url = \"http://localhost:20228/v1\"";
        assert_eq!(parse_toml_value(cfg, "model"), "cx/gpt-5");
        assert_eq!(parse_toml_value(cfg, "base_url"), "http://localhost:20228/v1");
    }

    #[test]
    fn hermes_line_mentions_profile() {
        let p = json!({"name": "work", "has9Router": true, "model": "cc/x"});
        let line = hermes_profile_line(&p);
        assert!(line.contains("work"));
        assert!(line.contains("cc/x"));
    }
}
