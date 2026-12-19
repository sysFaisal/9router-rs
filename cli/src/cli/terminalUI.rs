//! Port dari 9router `cli/src/cli/terminalUI.js` v0.5.123 untuk 9router-rs.
//!
//! ponytail: menu interaktif enquirer/readline upstream diganti input teks
//! bernomor via stdin (`crate::input`) — tanpa dependency baru. Upgrade
//! path: `crate::menu_helper` + raw-mode `select_menu` bila TUI panah
//! diinginkan.

use std::collections::HashMap;

use serde_json::Value;

use crate::api_client;
use crate::display::{clear_screen, show_status, StatusType};
use crate::input::{pause_async, prompt};

pub fn module_name() -> &'static str {
    "cli/src/cli/terminalUI.js"
}

const RESET: &str = "\x1b[0m";
const GREEN: &str = "\x1b[32m";
const RED: &str = "\x1b[31m";
const DIM: &str = "\x1b[2m";
const CYAN: &str = "\x1b[36m";

/// Server main9 membungkus status tunnel sebagai `{ tunnel, tailscale }`
/// sedangkan upstream mengharap objek tunnel langsung; terima keduanya.
fn tunnel_view(data: &Value) -> Value {
    match data.get("tunnel") {
        Some(t) if t.is_object() => t.clone(),
        _ => data.clone(),
    }
}

fn render_header(port: u16, keys: &[Value], tunnel: &Value) -> String {
    let tunnel_enabled = tunnel.get("enabled").and_then(Value::as_bool).unwrap_or(false);
    let public_url = tunnel.get("publicUrl").and_then(Value::as_str).unwrap_or("");
    let mut lines: Vec<String> = Vec::new();
    if tunnel_enabled && !public_url.is_empty() {
        let short_id = tunnel.get("shortId").and_then(Value::as_str).unwrap_or("");
        lines.push(format!("Endpoint: {GREEN}{public_url}/v1{RESET}"));
        lines.push(format!("Tunnel:   {GREEN}ON{RESET} {DIM}({short_id}){RESET}"));
    } else {
        lines.push(format!("Endpoint: http://localhost:{port}/v1"));
        lines.push(format!("Tunnel:   {RED}OFF{RESET} {DIM}(local only){RESET}"));
    }
    if keys.is_empty() {
        lines.push(format!("Key:      {DIM}No API keys yet{RESET}"));
    } else {
        keys.iter().enumerate().for_each(|(i, k)| {
            let key = k.get("key").and_then(Value::as_str).unwrap_or("");
            if i == 0 {
                lines.push(format!("Key:      {CYAN}{key}{RESET}"));
            } else {
                lines.push(format!("          {CYAN}{key}{RESET}"));
            }
        });
    }
    lines.join("\n")
}

async fn fetch_header(port: u16) -> String {
    let (keys_result, tunnel_result) = tokio::join!(
        api_client::get_api_keys(),
        api_client::get_tunnel_status()
    );
    let keys: Vec<Value> = if keys_result.success {
        keys_result
            .data
            .get("keys")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let tunnel = if tunnel_result.success {
        tunnel_view(&tunnel_result.data)
    } else {
        Value::Null
    };
    render_header(port, &keys, &tunnel)
}

/// Start Terminal UI — padanan `startTerminalUI(port)` upstream.
pub async fn start_terminal_ui(port: u16) {
    let mut opts: HashMap<String, Value> = HashMap::new();
    opts.insert("port".to_string(), serde_json::json!(port));
    api_client::configure(opts);

    loop {
        clear_screen();
        println!("📡 9Router Terminal UI");
        println!("{}", fetch_header(port).await);
        println!("\n  1. Providers");
        println!("  2. API Keys");
        println!("  3. Combos");
        println!("  4. CLI Tools");
        println!("  5. Settings");
        println!("  0. ← Back to Interface Menu");

        match prompt("\nSelect option: ").trim() {
            "1" => crate::menu_providers::show_providers_menu().await,
            "2" => crate::menu_api_keys::show_api_keys_menu().await,
            "3" => crate::menu_combos::show_combos_menu().await,
            "4" => crate::menu_cli_tools::show_cli_tools_menu().await,
            "5" => crate::menu_settings::show_settings_menu().await,
            "0" | "" => break,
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
    fn header_local_without_keys() {
        let h = render_header(20228, &[], &Value::Null);
        assert!(h.contains("http://localhost:20228/v1"));
        assert!(h.contains("No API keys yet"));
    }

    #[test]
    fn header_tunnel_on_with_keys() {
        let tunnel = serde_json::json!({"enabled": true, "publicUrl": "https://t.example", "shortId": "ab12"});
        let keys = vec![serde_json::json!({"key": "sk-router-1"}), serde_json::json!({"key": "sk-router-2"})];
        let h = render_header(20228, &keys, &tunnel);
        assert!(h.contains("https://t.example/v1"));
        assert!(h.contains("sk-router-1"));
        assert!(h.contains("sk-router-2"));
    }

    #[test]
    fn tunnel_view_unwraps_main9_shape() {
        let v = serde_json::json!({"tunnel": {"enabled": true}, "tailscale": {}});
        assert_eq!(tunnel_view(&v).get("enabled").and_then(Value::as_bool), Some(true));
        let flat = serde_json::json!({"enabled": false});
        assert_eq!(tunnel_view(&flat).get("enabled").and_then(Value::as_bool), Some(false));
    }
}
