//! Port dari 9router `cli/src/cli/menus/settings.js` v0.5.123 untuk 9router-rs.
//!
//! Input teks bernomor via stdin (bukan enquirer upstream). Endpoint naik
//! lewat `crate::api_client`: GET `/api/tunnel/status`, GET/PATCH
//! `/api/settings`, POST `/api/tunnel/enable|disable`,
//! POST `/api/auth/reset-password` (gate CLI token di server).

use serde_json::Value;

use crate::api_client;
use crate::display::{show_status, StatusType};
use crate::input::{confirm_async, pause_async, prompt};

pub fn module_name() -> &'static str {
    "cli/src/cli/menus/settings.js"
}

const RESET: &str = "\x1b[0m";
const GREEN: &str = "\x1b[32m";
const RED: &str = "\x1b[31m";
const YELLOW: &str = "\x1b[33m";
const DIM: &str = "\x1b[2m";
const DEFAULT_PASSWORD: &str = "123456";
const DEFAULT_PORT_TEXT: &str = "20228";

fn tunnel_view(data: &Value) -> Value {
    match data.get("tunnel") {
        Some(t) if t.is_object() => t.clone(),
        _ => data.clone(),
    }
}

fn header(tunnel: &Value, settings: &Value) -> String {
    let mut lines: Vec<String> = Vec::new();
    let enabled = tunnel.get("enabled").and_then(Value::as_bool).unwrap_or(false);
    let public_url = tunnel.get("publicUrl").and_then(Value::as_str).unwrap_or("");
    if enabled && !public_url.is_empty() {
        let short_id = tunnel.get("shortId").and_then(Value::as_str).unwrap_or("");
        lines.push(format!("  Endpoint: {GREEN}{public_url}/v1{RESET}"));
        lines.push(format!("  Tunnel:   {GREEN}ON{RESET} {DIM}({short_id}){RESET}"));
    } else {
        lines.push(format!("  Endpoint: http://localhost:{DEFAULT_PORT_TEXT}/v1"));
        lines.push(format!("  Tunnel:   {RED}OFF{RESET} {DIM}(local only){RESET}"));
    }

    let rtk_on = settings.get("rtkEnabled").and_then(Value::as_bool) != Some(false);
    lines.push(format!(
        "  RTK:      {} {DIM}(Token Saver){RESET}",
        if rtk_on { format!("{GREEN}ON{RESET}") } else { format!("{RED}OFF{RESET}") }
    ));
    let headroom_on = settings.get("headroomEnabled").and_then(Value::as_bool) == Some(true);
    let headroom_url = settings
        .get("headroomUrl")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("http://localhost:8787");
    lines.push(format!(
        "  Headroom: {} {DIM}({headroom_url}){RESET}",
        if headroom_on { format!("{GREEN}ON{RESET}") } else { format!("{RED}OFF{RESET}") }
    ));

    let auth_mode = settings.get("authMode").and_then(Value::as_str).unwrap_or("password");
    let auth_color = if auth_mode == "password" { GREEN } else { YELLOW };
    lines.push(format!(
        "  Auth:     {auth_color}{}{RESET} {DIM}(login mode){RESET}",
        auth_mode.to_uppercase()
    ));
    lines.join("\n")
}

async fn enable_tunnel() {
    show_status("Creating tunnel...", StatusType::Info);
    let result = api_client::enable_tunnel().await;
    if result.success {
        let public_url = result
            .data
            .get("tunnelUrl")
            .or_else(|| result.data.get("publicUrl"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let short_id = result.data.get("shortId").and_then(Value::as_str).unwrap_or("");
        let already = result.data.get("alreadyRunning").and_then(Value::as_bool).unwrap_or(false);
        if already {
            show_status(&format!("Tunnel already running: {public_url}"), StatusType::Success);
        } else {
            show_status(
                &format!("Tunnel enabled: {public_url} ({short_id})"),
                StatusType::Success,
            );
        }
    } else {
        show_status(
            &format!("Failed: {}", result.error.unwrap_or_default()),
            StatusType::Error,
        );
    }
    pause_async().await;
}

async fn disable_tunnel() {
    let result = api_client::disable_tunnel().await;
    if result.success {
        show_status("Tunnel disabled", StatusType::Success);
    } else {
        show_status(
            &format!("Failed: {}", result.error.unwrap_or_default()),
            StatusType::Error,
        );
    }
    pause_async().await;
}

async fn toggle_setting(key: &str, currently_on: bool, label: &str) {
    let next = !currently_on;
    let result = api_client::update_settings(serde_json::json!({ key: next })).await;
    if result.success {
        show_status(
            &format!("{label} {}", if next { "enabled" } else { "disabled" }),
            StatusType::Success,
        );
    } else {
        show_status(
            &format!("Failed: {}", result.error.unwrap_or_default()),
            StatusType::Error,
        );
    }
    pause_async().await;
}

async fn reset_password() {
    if !confirm_async(&format!("Reset dashboard password to default \"{DEFAULT_PASSWORD}\"?")).await {
        show_status("Cancelled", StatusType::Info);
        pause_async().await;
        return;
    }
    let result = api_client::reset_password().await;
    if result.success {
        show_status(
            &format!("Password reset. Default: {DEFAULT_PASSWORD}"),
            StatusType::Success,
        );
    } else {
        show_status(
            &format!("Failed to reset password: {}", result.error.unwrap_or_default()),
            StatusType::Error,
        );
    }
    pause_async().await;
}

async fn reset_auth_mode(current_mode: &str) {
    if !confirm_async("Reset auth mode to PASSWORD (disable OIDC)?").await {
        show_status("Cancelled", StatusType::Info);
        pause_async().await;
        return;
    }
    let _ = current_mode;
    let result = api_client::update_settings(serde_json::json!({ "authMode": "password" })).await;
    if result.success {
        show_status("Auth mode reset to password. OIDC disabled.", StatusType::Success);
    } else {
        show_status(
            &format!("Failed: {}", result.error.unwrap_or_default()),
            StatusType::Error,
        );
    }
    pause_async().await;
}

/// Main settings menu — padanan `showSettingsMenu(breadcrumb)`.
pub async fn show_settings_menu() {
    loop {
        let (tunnel_res, settings_res) = tokio::join!(
            api_client::get_tunnel_status(),
            api_client::get_settings()
        );
        let tunnel = if tunnel_res.success {
            tunnel_view(&tunnel_res.data)
        } else {
            Value::Null
        };
        let settings = if settings_res.success {
            settings_res.data.clone()
        } else {
            Value::Null
        };

        println!("\n⚙️  Settings");
        println!("{}", header(&tunnel, &settings));

        let rtk_on = settings.get("rtkEnabled").and_then(Value::as_bool) != Some(false);
        let headroom_on = settings.get("headroomEnabled").and_then(Value::as_bool) == Some(true);
        let auth_mode = settings.get("authMode").and_then(Value::as_str).unwrap_or("password").to_string();

        println!("\n  1. Tunnel ON");
        println!("  2. Tunnel OFF");
        println!("  3. Token Saver (RTK): {} → toggle", if rtk_on { "ON" } else { "OFF" });
        println!(
            "  4. Token Saver (Headroom): {} → toggle",
            if headroom_on { "ON" } else { "OFF" }
        );
        println!("  5. 🔑 Reset Password to Default");
        if auth_mode == "password" {
            println!("  6. 🔓 Reset Auth Mode (already password)");
        } else {
            println!("  6. 🔓 Reset Auth Mode to Password (current: {auth_mode})");
        }
        println!("  0. ← Back");

        match prompt("\nSelect option: ").trim() {
            "1" => enable_tunnel().await,
            "2" => disable_tunnel().await,
            "3" => toggle_setting("rtkEnabled", rtk_on, "Token Saver").await,
            "4" => toggle_setting("headroomEnabled", headroom_on, "Headroom").await,
            "5" => reset_password().await,
            "6" => reset_auth_mode(&auth_mode).await,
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
    fn header_defaults() {
        let h = header(&Value::Null, &Value::Null);
        assert!(h.contains("http://localhost:20228/v1"));
        assert!(h.contains("RTK:"));
        assert!(h.contains("Auth:"));
    }
}
