//! Port dari 9router `cli/src/cli/menus/providers.js` v0.5.123 untuk 9router-rs.
//!
//! Input teks bernomor via stdin (bukan enquirer upstream). Endpoint naik
//! lewat `crate::api_client`: GET/POST `/api/providers`,
//! GET/PUT/DELETE `/api/providers/{id}`, POST `/api/providers/{id}/test`,
//! GET/POST `/api/provider-nodes`, PUT/DELETE `/api/provider-nodes/{id}`,
//! GET `/api/oauth/{provider}/authorize|device-code`,
//! POST `/api/oauth/{provider}/exchange|poll`.
//!
//! ponytail: daftar provider statis di bawah adalah daftar upstream yang
//! trim ke subset yang dipakai menu upstream (cc/cx/gc/qw/if/ag/gh/kr/glm +
//! API-key). Server main9 punya registry lebih besar; menu ini tidak
//! mengaku lengkap. Upgrade: baca `GET /api/providers/catalog` bila menu
//! harus menampilkan semua provider server.

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::api_client;
use crate::display::{clear_screen, show_header, show_status, StatusType};
use crate::input::{confirm_async, pause_async, prompt};

pub fn module_name() -> &'static str {
    "cli/src/cli/menus/providers.js"
}

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const CYAN: &str = "\x1b[36m";
const DIM: &str = "\x1b[2m";

#[derive(Clone, Copy)]
struct ProviderDef {
    id: &'static str,
    alias: &'static str,
    name: &'static str,
    auth_type: &'static str, // "oauth" | "apikey"
}

const OAUTH_PROVIDERS: &[ProviderDef] = &[
    ProviderDef { id: "claude", alias: "cc", name: "Claude Code", auth_type: "oauth" },
    ProviderDef { id: "codex", alias: "cx", name: "OpenAI Codex", auth_type: "oauth" },
    ProviderDef { id: "gemini-cli", alias: "gc", name: "Gemini CLI", auth_type: "oauth" },
    ProviderDef { id: "github", alias: "gh", name: "GitHub Copilot", auth_type: "oauth" },
    ProviderDef { id: "antigravity", alias: "ag", name: "Antigravity", auth_type: "oauth" },
    ProviderDef { id: "iflow", alias: "if", name: "iFlow AI", auth_type: "oauth" },
    ProviderDef { id: "qwen", alias: "qw", name: "Qwen Code", auth_type: "oauth" },
    ProviderDef { id: "kiro", alias: "kr", name: "Kiro AI", auth_type: "oauth" },
    ProviderDef { id: "glm", alias: "glm", name: "Zai GLM Coding", auth_type: "oauth" },
];

const APIKEY_PROVIDERS: &[ProviderDef] = &[
    ProviderDef { id: "openrouter", alias: "openrouter", name: "OpenRouter", auth_type: "apikey" },
    ProviderDef { id: "glm", alias: "glm", name: "Zai GLM Coding", auth_type: "apikey" },
    ProviderDef { id: "minimax", alias: "minimax", name: "Minimax Coding", auth_type: "apikey" },
    ProviderDef { id: "kimi", alias: "kimi", name: "Kimi", auth_type: "apikey" },
    ProviderDef { id: "openai", alias: "openai", name: "OpenAI", auth_type: "apikey" },
    ProviderDef { id: "anthropic", alias: "anthropic", name: "Anthropic", auth_type: "apikey" },
    ProviderDef { id: "gemini", alias: "gemini", name: "Gemini", auth_type: "apikey" },
];

const DEVICE_CODE_PROVIDERS: &[&str] = &["github", "qwen", "kiro", "glm"];
const CUSTOM_NODE_TYPES: &[&str] = &["openai-compatible", "anthropic-compatible"];
const OPENAI_API_TYPES: &[&str] = &["chat", "responses"];

fn str_field(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn provider_of(conn: &Value) -> String {
    let p = str_field(conn, "provider");
    if !p.is_empty() {
        p
    } else {
        str_field(conn, "providerId")
    }
}

fn conn_name(conn: &Value) -> String {
    for key in ["name", "email", "displayName"] {
        let v = str_field(conn, key);
        if !v.is_empty() {
            return v;
        }
    }
    "Unnamed".to_string()
}

fn conn_status(conn: &Value) -> &'static str {
    match str_field(conn, "testStatus").as_str() {
        "active" => "✓",
        "error" => "✗",
        _ => "?",
    }
}

fn count_by_provider(connections: &[Value]) -> HashMap<String, usize> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for conn in connections {
        let id = provider_of(conn);
        if !id.is_empty() {
            *counts.entry(id).or_insert(0) += 1;
        }
    }
    counts
}

fn all_providers() -> Vec<ProviderDef> {
    let mut out: Vec<ProviderDef> = OAUTH_PROVIDERS.to_vec();
    out.extend_from_slice(APIKEY_PROVIDERS);
    out
}

fn find_provider(id: &str) -> Option<ProviderDef> {
    all_providers().into_iter().find(|p| p.id == id)
}

fn lookup_alias(provider_id: &str) -> (String, Vec<String>) {
    match provider_id {
        "claude" => ("cc".into(), vec!["claude-opus-4-5-20251101".into(), "claude-sonnet-4-5-20250929".into(), "claude-haiku-4-5-20251001".into()]),
        "codex" => ("cx".into(), vec!["gpt-5.2-codex".into(), "gpt-5.2".into(), "gpt-5.1-codex-max".into(), "gpt-5.1-codex".into(), "gpt-5.1-codex-mini".into(), "gpt-5.1".into(), "gpt-5-codex".into(), "gpt-5-codex-mini".into()]),
        "gemini-cli" => ("gc".into(), vec!["gemini-3-flash-preview".into(), "gemini-3-pro-preview".into(), "gemini-2.5-pro".into(), "gemini-2.5-flash".into(), "gemini-2.5-flash-lite".into()]),
        "qwen" => ("qw".into(), vec!["qwen3-coder-plus".into(), "qwen3-coder-flash".into(), "vision-model".into()]),
        "iflow" => ("if".into(), vec!["qwen3-coder-plus".into(), "kimi-k2".into(), "kimi-k2-thinking".into(), "deepseek-r1".into(), "deepseek-v3.2-chat".into(), "deepseek-v3.2-reasoner".into(), "minimax-m2".into(), "glm-4.7".into()]),
        "github" => ("gh".into(), vec!["gpt-5".into(), "gpt-5-mini".into(), "gpt-5.1-codex".into(), "gpt-5.1-codex-max".into(), "gpt-4.1".into(), "claude-4.5-sonnet".into(), "claude-4.5-opus".into(), "claude-4.5-haiku".into(), "gemini-3-pro".into(), "gemini-3-flash".into(), "gemini-2.5-pro".into(), "grok-code-fast-1".into()]),
        "kiro" => ("kr".into(), vec!["claude-sonnet-5".into(), "claude-sonnet-4.5".into(), "claude-haiku-4.5".into()]),
        "openai" => ("openai".into(), vec!["gpt-4o".into(), "gpt-4o-mini".into(), "gpt-4-turbo".into(), "o1".into(), "o1-mini".into()]),
        "anthropic" => ("anthropic".into(), vec!["claude-sonnet-4-20250514".into(), "claude-opus-4-20250514".into(), "claude-3-5-sonnet-20241022".into()]),
        "gemini" => ("gemini".into(), vec!["gemini-4-hydrogen".into(), "gemini-3.8-flash".into(), "gemini-3.7-flash".into(), "gemini-3.6-flash".into(), "gemini-3.5-flash-lite".into(), "gemini-3-pro-preview".into(), "gemini-2.5-pro".into(), "gemini-2.5-flash".into(), "gemini-2.5-flash-lite".into()]),
        "openrouter" => ("openrouter".into(), vec!["auto".into()]),
        "glm" => ("glm".into(), vec!["glm-4.7".into(), "glm-4.6v".into()]),
        "kimi" => ("kimi".into(), vec!["kimi-latest".into()]),
        "minimax" => ("minimax".into(), vec!["MiniMax-M2.1".into()]),
        "antigravity" => ("ag".into(), vec!["gemini-3-flash".into()]),
        other => (other.to_string(), Vec::new()),
    }
}

fn provider_header(provider_id: &str) -> String {
    let (alias, models) = lookup_alias(provider_id);
    let mut lines = vec![format!("Alias: {CYAN}{alias}{RESET}")];
    if models.is_empty() {
        lines.push(format!("Models: {DIM}No models configured{RESET}"));
    } else {
        let shown: Vec<String> = models.iter().take(5).map(|m| format!("{alias}/{m}")).collect();
        let more = if models.len() > 5 { format!(" (+{} more)", models.len() - 5) } else { String::new() };
        lines.push(format!("Models: {DIM}{}{more}{RESET}", shown.join(", ")));
    }
    lines.join("\n")
}

async fn load_connections() -> Result<Vec<Value>, String> {
    let res = api_client::get_providers().await;
    if !res.success {
        return Err(res.error.unwrap_or_else(|| "unknown error".to_string()));
    }
    Ok(res.data.get("connections").and_then(Value::as_array).cloned().unwrap_or_default())
}

async fn load_nodes() -> Vec<Value> {
    let res = api_client::get_provider_nodes().await;
    if !res.success {
        return Vec::new();
    }
    match res.data.get("nodes").and_then(Value::as_array) {
        Some(n) => n.clone(),
        None => res.data.as_array().cloned().unwrap_or_default(),
    }
}

async fn handle_add_api_key_connection(provider: &ProviderDef) {
    clear_screen();
    println!("\n➕ Add {} API Key Connection\n", provider.name);

    let name = prompt("Connection Name: ");
    if name.is_empty() {
        show_status("Cancelled", StatusType::Warning);
        pause_async().await;
        return;
    }
    let api_key = prompt("API Key: ");
    if api_key.is_empty() {
        show_status("Cancelled", StatusType::Warning);
        pause_async().await;
        return;
    }

    show_status("Creating connection...", StatusType::Info);
    let result = api_client::create_api_key_provider(json!({
        "provider": provider.id,
        "name": name,
        "apiKey": api_key,
    }))
    .await;
    if result.success {
        show_status("✓ Connection created successfully!", StatusType::Success);
    } else {
        show_status(&format!("✗ Failed: {}", result.error.unwrap_or_default()), StatusType::Error);
    }
    pause_async().await;
}

async fn handle_add_oauth_connection(provider: &ProviderDef) {
    clear_screen();
    show_status("Requesting authorization URL...", StatusType::Info);
    let auth_result = api_client::get_oauth_auth_url(provider.id).await;
    if !auth_result.success {
        show_status(&format!("Failed: {}", auth_result.error.unwrap_or_default()), StatusType::Error);
        pause_async().await;
        return;
    }
    let auth_data = auth_result.data.clone();
    let auth_url = str_field(&auth_data, "authUrl");
    if auth_url.is_empty() {
        show_status("Failed: No auth URL received", StatusType::Error);
        pause_async().await;
        return;
    }
    let code_verifier = str_field(&auth_data, "codeVerifier");
    let state = str_field(&auth_data, "state");
    let redirect_uri = str_field(&auth_data, "redirectUri");

    clear_screen();
    show_header("🔐 OAuth Login", Some(&format!("Providers > {} > Add Connection", provider.name)));
    println!("  {BOLD}{CYAN}1.{RESET} Open this URL in your browser:");
    println!("     {DIM}{auth_url}{RESET}");
    if crate::clipboard::copy_to_clipboard(&auth_url) {
        println!("     \x1b[32m✓ Link copied to clipboard!\x1b[0m");
    }
    println!();
    println!("  {BOLD}{CYAN}2.{RESET} Complete authorization in browser");
    println!();
    println!("  {BOLD}{CYAN}3.{RESET} Copy the callback URL from address bar");
    println!("     {DIM}(looks like: http://localhost:20228/callback?code=...){RESET}");
    println!();

    let callback_url = prompt("  Paste callback URL: ");
    if callback_url.trim().is_empty() {
        show_status("Cancelled", StatusType::Warning);
        pause_async().await;
        return;
    }

    // Parse query params tanpa crate url tambahan.
    let query = callback_url.split('?').nth(1).unwrap_or("");
    let mut code = String::new();
    let mut url_state = String::new();
    let mut error_desc = String::new();
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            match k {
                "code" => code = v.to_string(),
                "state" => url_state = v.to_string(),
                "error" => error_desc = v.to_string(),
                "error_description" => {
                    if error_desc.is_empty() {
                        error_desc = v.to_string();
                    }
                }
                _ => {}
            }
        }
    }
    if !error_desc.is_empty() {
        show_status(&format!("Authorization failed: {error_desc}"), StatusType::Error);
        pause_async().await;
        return;
    }
    if code.is_empty() {
        show_status("No authorization code found in URL", StatusType::Error);
        pause_async().await;
        return;
    }

    println!();
    show_status("Exchanging code for tokens...", StatusType::Info);
    let result = api_client::exchange_oauth_code(
        provider.id,
        json!({
            "code": code,
            "redirectUri": redirect_uri,
            "codeVerifier": code_verifier,
            "state": if url_state.is_empty() { state } else { url_state },
        }),
    )
    .await;
    if result.success {
        show_status("Connection created successfully!", StatusType::Success);
    } else {
        show_status(&format!("Failed: {}", result.error.unwrap_or_default()), StatusType::Error);
    }
    pause_async().await;
}

async fn handle_add_device_code_connection(provider: &ProviderDef) {
    clear_screen();
    show_status("Requesting device code...", StatusType::Info);
    let device_result = api_client::get_oauth_device_code(provider.id).await;
    if !device_result.success {
        show_status(&format!("Failed: {}", device_result.error.unwrap_or_default()), StatusType::Error);
        pause_async().await;
        return;
    }
    let device_data = device_result.data.clone();
    let device_code = str_field(&device_data, "device_code");
    if device_code.is_empty() {
        show_status("Failed: No device code received", StatusType::Error);
        pause_async().await;
        return;
    }
    let user_code = str_field(&device_data, "user_code");
    let verification_uri = str_field(&device_data, "verification_uri");
    let verification_complete = str_field(&device_data, "verification_uri_complete");
    let code_verifier = str_field(&device_data, "codeVerifier");
    let extra_data = device_data.get("extraData").cloned().unwrap_or_else(|| device_data.clone());
    let device_url = if !verification_complete.is_empty() { verification_complete } else { verification_uri };

    clear_screen();
    show_header("📱 Device Login", Some(&format!("Providers > {} > Add Connection", provider.name)));
    println!("  {BOLD}{CYAN}1.{RESET} Open: {DIM}{device_url}{RESET}");
    if crate::clipboard::copy_to_clipboard(&device_url) {
        println!("     \x1b[32m✓ Link copied to clipboard!\x1b[0m");
    }
    println!();
    if device_url.is_empty() {
        // verification_uri_complete kosong; tampilkan user_code bila ada.
    }
    if !user_code.is_empty() {
        println!("  {BOLD}{CYAN}2.{RESET} Enter code: {BOLD}{user_code}{RESET}");
        println!();
    }
    println!("  {DIM}Waiting for authorization...{RESET}");
    println!();

    for _ in 0..60 {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        let poll = api_client::poll_oauth_token(
            provider.id,
            json!({
                "deviceCode": device_code,
                "codeVerifier": code_verifier,
                "extraData": extra_data,
            }),
        )
        .await;
        if poll.success {
            show_status("\nConnection created successfully!", StatusType::Success);
            pause_async().await;
            return;
        }
        let err = poll.error.clone().unwrap_or_default();
        let pending = poll.data.get("pending").and_then(Value::as_bool).unwrap_or(false)
            || err == "authorization_pending"
            || err == "slow_down";
        if !pending {
            show_status(
                &format!("\nFailed: {}", if err.is_empty() { "Unknown error".to_string() } else { err }),
                StatusType::Error,
            );
            pause_async().await;
            return;
        }
        print!(".");
        use std::io::Write as _;
        let _ = std::io::stdout().flush();
    }
    show_status("\nTimeout waiting for authorization", StatusType::Error);
    pause_async().await;
}

async fn handle_add_connection(provider: &ProviderDef) {
    if provider.auth_type == "apikey" {
        handle_add_api_key_connection(provider).await;
    } else if DEVICE_CODE_PROVIDERS.contains(&provider.id) {
        handle_add_device_code_connection(provider).await;
    } else {
        handle_add_oauth_connection(provider).await;
    }
}

async fn show_connection_actions(conn: &mut Value) {
    loop {
        let name = conn_name(conn);
        let status = match str_field(conn, "testStatus").as_str() {
            "active" => "✓ Active",
            "error" => "✗ Error",
            _ => "? Unknown",
        };
        println!("\n🔌 {name}");
        println!("Connection: {name}");
        println!("Status: {status}");
        println!("\n  1. Rename Connection");
        println!("  2. Test Connection");
        println!("  3. Delete Connection");
        println!("  0. ← Back");

        match prompt("\nSelect option: ").trim() {
            "1" => {
                let new_name = prompt(&format!("New name (current: {name}): "));
                let trimmed = new_name.trim();
                if !trimmed.is_empty() {
                    show_status("Renaming connection...", StatusType::Info);
                    let result = api_client::update_connection(&str_field(conn, "id"), json!({ "name": trimmed })).await;
                    if result.success {
                        show_status("Connection renamed!", StatusType::Success);
                        if let Some(obj) = conn.as_object_mut() {
                            obj.insert("name".to_string(), json!(trimmed));
                        }
                    } else {
                        show_status(&format!("Rename failed: {}", result.error.unwrap_or_default()), StatusType::Error);
                    }
                    pause_async().await;
                }
            }
            "2" => {
                show_status("Testing connection...", StatusType::Info);
                let result = api_client::test_connection(&str_field(conn, "id")).await;
                if result.success {
                    show_status("Connection is working!", StatusType::Success);
                } else {
                    show_status(&format!("Test failed: {}", result.error.unwrap_or_default()), StatusType::Error);
                }
                pause_async().await;
            }
            "3" => {
                if confirm_async(&format!("Delete connection \"{name}\"?")).await {
                    let result = api_client::delete_connection(&str_field(conn, "id")).await;
                    if result.success {
                        show_status("Connection deleted!", StatusType::Success);
                    } else {
                        show_status(&format!("Delete failed: {}", result.error.unwrap_or_default()), StatusType::Error);
                    }
                    pause_async().await;
                    return;
                }
            }
            "0" | "" => return,
            _ => {
                show_status("Invalid option", StatusType::Error);
                pause_async().await;
            }
        }
    }
}

async fn show_provider_detail(provider: &ProviderDef) {
    loop {
        let connections = match load_connections().await {
            Ok(c) => c
                .into_iter()
                .filter(|conn| provider_of(conn) == provider.id)
                .collect::<Vec<_>>(),
            Err(e) => {
                show_status(&format!("Failed to fetch providers: {e}"), StatusType::Error);
                pause_async().await;
                return;
            }
        };

        println!("\n🔌 {} ({})", provider.name, provider.auth_type.to_uppercase());
        println!("{}", provider_header(provider.id));
        if connections.is_empty() {
            println!("  No connections yet.");
        } else {
            for (i, conn) in connections.iter().enumerate() {
                println!("  {}. {} ({})", i + 1, conn_name(conn), conn_status(conn));
            }
        }
        println!("\n  1. Add New Connection");
        println!("  0. ← Back to Providers");

        let choice = prompt("\nSelect option (number to open a connection): ");
        let trimmed = choice.trim();
        match trimmed {
            "0" | "" => return,
            "1" => handle_add_connection(provider).await,
            _ => match trimmed.parse::<usize>() {
                Ok(n) if n >= 1 && n <= connections.len() => {
                    let mut conn = connections[n - 1].clone();
                    show_connection_actions(&mut conn).await;
                }
                _ => {
                    show_status("Invalid option", StatusType::Error);
                    pause_async().await;
                }
            },
        }
    }
}

async fn handle_add_custom_node_connection(node: &Value) {
    clear_screen();
    println!("\n➕ Add Connection to {}\n", str_field(node, "name"));

    let name = prompt("Connection Name: ");
    if name.is_empty() {
        show_status("Cancelled", StatusType::Warning);
        pause_async().await;
        return;
    }
    let api_key = prompt("API Key: ");
    if api_key.is_empty() {
        show_status("Cancelled", StatusType::Warning);
        pause_async().await;
        return;
    }

    show_status("Creating connection...", StatusType::Info);
    let res = api_client::create_api_key_provider(json!({
        "provider": str_field(node, "id"),
        "name": name,
        "apiKey": api_key,
    }))
    .await;
    let msg = if res.success {
        "✓ Connection created!".to_string()
    } else {
        format!("✗ Failed: {}", res.error.unwrap_or_default())
    };
    show_status(
        &msg,
        if res.success { StatusType::Success } else { StatusType::Error },
    );
    pause_async().await;
}

async fn handle_add_custom_node() {
    clear_screen();
    println!("\n➕ Add Custom Provider\n");

    for (i, t) in CUSTOM_NODE_TYPES.iter().enumerate() {
        println!("  {}. {}", i + 1, t);
    }
    let type_input = prompt("\nType (1/2): ");
    let type_idx = type_input.trim().parse::<usize>().unwrap_or(0);
    let Some(node_type) = type_idx.checked_sub(1).and_then(|i| CUSTOM_NODE_TYPES.get(i)) else {
        show_status("Cancelled", StatusType::Warning);
        pause_async().await;
        return;
    };

    let name = prompt("Name: ");
    if name.is_empty() {
        show_status("Cancelled", StatusType::Warning);
        pause_async().await;
        return;
    }
    let prefix = prompt("Prefix (used in model IDs, e.g. myapi): ");
    if prefix.is_empty() {
        show_status("Cancelled", StatusType::Warning);
        pause_async().await;
        return;
    }
    let base_url = prompt("Base URL (e.g. https://api.example.com/v1): ");
    if base_url.is_empty() {
        show_status("Cancelled", StatusType::Warning);
        pause_async().await;
        return;
    }

    let mut body = json!({
        "name": name,
        "prefix": prefix,
        "baseUrl": base_url,
        "type": node_type,
    });
    if *node_type == "openai-compatible" {
        for (i, t) in OPENAI_API_TYPES.iter().enumerate() {
            println!("  {}. {}", i + 1, t);
        }
        let api_type_input = prompt("\nAPI Type (1/2, default 1): ");
        let idx = api_type_input.trim().parse::<usize>().unwrap_or(1);
        let api_type = OPENAI_API_TYPES.get(idx.saturating_sub(1)).copied().unwrap_or("chat");
        body.as_object_mut().unwrap().insert("apiType".to_string(), json!(api_type));
    }

    show_status("Creating provider node...", StatusType::Info);
    let res = api_client::create_provider_node(body).await;
    let msg = if res.success {
        "✓ Provider created!".to_string()
    } else {
        format!("✗ Failed: {}", res.error.unwrap_or_default())
    };
    show_status(
        &msg,
        if res.success { StatusType::Success } else { StatusType::Error },
    );
    pause_async().await;
}

async fn handle_edit_custom_node(node: &mut Value) {
    clear_screen();
    println!("\n✏️  Edit {}\n", str_field(node, "name"));
    println!("{DIM}Leave blank to keep current value{RESET}\n");

    let name = prompt(&format!("Name ({}): ", str_field(node, "name")));
    let base_url = prompt(&format!("Base URL ({}): ", str_field(node, "baseUrl")));
    let prefix = prompt(&format!("Prefix ({}): ", str_field(node, "prefix")));

    let mut updates = serde_json::Map::new();
    if !name.trim().is_empty() {
        updates.insert("name".to_string(), json!(name.trim()));
    }
    if !base_url.trim().is_empty() {
        updates.insert("baseUrl".to_string(), json!(base_url.trim()));
    }
    if !prefix.trim().is_empty() {
        updates.insert("prefix".to_string(), json!(prefix.trim()));
    }
    if updates.is_empty() {
        show_status("No changes", StatusType::Warning);
        pause_async().await;
        return;
    }

    show_status("Updating...", StatusType::Info);
    let res = api_client::update_provider_node(&str_field(node, "id"), Value::Object(updates.clone())).await;
    if res.success {
        if let Some(obj) = node.as_object_mut() {
            for (k, v) in updates {
                obj.insert(k, v);
            }
        }
        show_status("✓ Updated!", StatusType::Success);
    } else {
        show_status(&format!("✗ Failed: {}", res.error.unwrap_or_default()), StatusType::Error);
    }
    pause_async().await;
}

async fn show_custom_node_connections(node: &Value) {
    loop {
        let all = match load_connections().await {
            Ok(c) => c,
            Err(_) => Vec::new(),
        };
        let node_id = str_field(node, "id");
        let items: Vec<Value> = all.into_iter().filter(|c| provider_of(c) == node_id).collect();

        println!("\n🔌 {} – Connections", str_field(node, "name"));
        if items.is_empty() {
            println!("  No connections yet.");
        } else {
            for (i, conn) in items.iter().enumerate() {
                println!("  {}. {} ({})", i + 1, conn_name(conn), conn_status(conn));
            }
        }
        println!("\n  1. Add API Key Connection");
        println!("  0. ← Back");

        let choice = prompt("\nSelect option (number to open a connection): ");
        let trimmed = choice.trim();
        match trimmed {
            "0" | "" => return,
            "1" => handle_add_custom_node_connection(node).await,
            _ => match trimmed.parse::<usize>() {
                Ok(n) if n >= 1 && n <= items.len() => {
                    let mut conn = items[n - 1].clone();
                    show_connection_actions(&mut conn).await;
                }
                _ => {
                    show_status("Invalid option", StatusType::Error);
                    pause_async().await;
                }
            },
        }
    }
}

async fn show_custom_node_detail(node: &mut Value) {
    loop {
        println!("\n🔧 {}", str_field(node, "name"));
        println!("Type: {}", str_field(node, "type"));
        println!("Prefix: {CYAN}{}{RESET}", str_field(node, "prefix"));
        println!("Base URL: {DIM}{}{RESET}", str_field(node, "baseUrl"));
        println!("\n  1. Connections");
        println!("  2. Edit Node");
        println!("  3. Delete Node");
        println!("  0. ← Back");

        match prompt("\nSelect option: ").trim() {
            "1" => show_custom_node_connections(node).await,
            "2" => handle_edit_custom_node(node).await,
            "3" => {
                if confirm_async(&format!("Delete \"{}\" and all its connections?", str_field(node, "name"))).await {
                    let res = api_client::delete_provider_node(&str_field(node, "id")).await;
                    if res.success {
                        show_status("Node deleted!", StatusType::Success);
                    } else {
                        show_status(&format!("Delete failed: {}", res.error.unwrap_or_default()), StatusType::Error);
                    }
                    pause_async().await;
                    return;
                }
            }
            "0" | "" => return,
            _ => {
                show_status("Invalid option", StatusType::Error);
                pause_async().await;
            }
        }
    }
}

async fn show_custom_providers_menu() {
    loop {
        let nodes = load_nodes().await;
        println!("\n🔧 Custom Providers");
        if nodes.is_empty() {
            println!("  No custom providers yet.");
        } else {
            for (i, node) in nodes.iter().enumerate() {
                println!(
                    "  {}. [{}] {} ({})",
                    i + 1,
                    str_field(node, "prefix"),
                    str_field(node, "name"),
                    str_field(node, "type")
                );
            }
        }
        println!("\n  1. ➕ Add Custom Provider");
        println!("  0. ← Back to Providers");

        let choice = prompt("\nSelect option (number to open a node): ");
        let trimmed = choice.trim();
        match trimmed {
            "0" | "" => return,
            "1" => handle_add_custom_node().await,
            _ => match trimmed.parse::<usize>() {
                Ok(n) if n >= 1 && n <= nodes.len() => {
                    let mut node = nodes[n - 1].clone();
                    show_custom_node_detail(&mut node).await;
                }
                _ => {
                    show_status("Invalid option", StatusType::Error);
                    pause_async().await;
                }
            },
        }
    }
}

/// Main providers menu — padanan `showProvidersMenu(breadcrumb)`.
pub async fn show_providers_menu() {
    loop {
        let (prov_res, node_res) = tokio::join!(api_client::get_providers(), api_client::get_provider_nodes());
        if !prov_res.success {
            show_status(
                &format!("Failed to fetch providers: {}", prov_res.error.unwrap_or_default()),
                StatusType::Error,
            );
            pause_async().await;
            return;
        }
        let connections: Vec<Value> = prov_res
            .data
            .get("connections")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let counts = count_by_provider(&connections);
        let node_count = if node_res.success {
            match node_res.data.get("nodes").and_then(Value::as_array) {
                Some(n) => n.len(),
                None => node_res.data.as_array().map(|a| a.len()).unwrap_or(0),
            }
        } else {
            0
        };

        println!("\n🔌 Providers Management");
        let mut entries: Vec<ProviderDef> = Vec::new();
        for provider in all_providers() {
            let idx = entries.len() + 1;
            let kind = if provider.auth_type == "oauth" { "OAuth" } else { "API" };
            let count = counts.get(provider.id).copied().unwrap_or(0);
            println!("  {}. {} ({}) - {} Connected", idx, provider.name, kind, count);
            entries.push(provider);
        }
        println!("  {}. ── Custom Providers ──", entries.len() + 1);
        println!("  {}. Custom Providers - {} Configured", entries.len() + 2, node_count);
        println!("  0. ← Back");

        let choice = prompt("\nSelect option: ");
        let trimmed = choice.trim();
        match trimmed {
            "0" | "" => return,
            _ => match trimmed.parse::<usize>() {
                Ok(n) if n >= 1 && n <= entries.len() => {
                    show_provider_detail(&entries[n - 1]).await;
                }
                Ok(n) if n == entries.len() + 2 => {
                    show_custom_providers_menu().await;
                }
                Ok(n) if n == entries.len() + 1 => {
                    // Separator — no-op seperti upstream.
                }
                _ => {
                    show_status("Invalid option", StatusType::Error);
                    pause_async().await;
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_alias() {
        let conns = vec![
            json!({"provider": "claude"}),
            json!({"providerId": "claude"}),
            json!({"provider": "codex"}),
        ];
        let counts = count_by_provider(&conns);
        assert_eq!(counts.get("claude").copied(), Some(2));
        assert_eq!(counts.get("codex").copied(), Some(1));
        assert_eq!(lookup_alias("claude").0, "cc");
        assert_eq!(lookup_alias("kiro").0, "kr");
        let _ = find_provider("claude");
    }
}
