//! Port dari 9router `cli/src/cli/menus/apiKeys.js` v0.5.123 untuk 9router-rs.
//!
//! Input teks bernomor via stdin (bukan enquirer upstream). Endpoint naik
//! lewat `crate::api_client`: GET/POST `/api/keys`, DELETE `/api/keys/{id}`.
//! Endpoint publik diturunkan dari status tunnel (`crate::endpoint`).

use serde_json::Value;

use crate::api_client;
use crate::clipboard::copy_to_clipboard;
use crate::display::{show_status, StatusType};
use crate::format::{format_date, get_relative_time, mask_key, DateInput};
use crate::input::{confirm_async, pause_async, prompt};

pub fn module_name() -> &'static str {
    "cli/src/cli/menus/apiKeys.js"
}

fn str_field(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn date_input<'a>(v: &'a Value, key: &str) -> Option<DateInput<'a>> {
    match v.get(key) {
        Some(Value::String(s)) if !s.is_empty() => Some(DateInput::Iso(s.as_str())),
        Some(Value::Number(n)) => n.as_i64().map(DateInput::EpochMs),
        _ => None,
    }
}

fn created_label(key: &Value) -> String {
    match date_input(key, "createdAt") {
        Some(d) => format_date(d),
        None => "Invalid Date".to_string(),
    }
}

fn last_used_label(key: &Value) -> String {
    match date_input(key, "lastUsedAt") {
        Some(d) => get_relative_time(d),
        None => "Never".to_string(),
    }
}

async fn handle_create_key() {
    println!("\n📝 Create New API Key");
    println!("{}", "─".repeat(30));

    let name = prompt("Enter key name: ");
    if name.is_empty() {
        show_status("Key name cannot be empty", StatusType::Error);
        pause_async().await;
        return;
    }

    let result = api_client::create_api_key(&name).await;
    if !result.success {
        show_status(
            &format!("Failed to create key: {}", result.error.unwrap_or_default()),
            StatusType::Error,
        );
        pause_async().await;
        return;
    }

    println!("\n✅ API Key created successfully!");
    println!("\n⚠️  IMPORTANT: Save this key now. You won't be able to see it again!");
    println!("\nKey: {}", str_field(&result.data, "key"));
    println!("Name: {}", str_field(&result.data, "name"));
    println!("ID: {}", str_field(&result.data, "id"));

    if confirm_async("\nCopy key to clipboard?").await {
        if copy_to_clipboard(&str_field(&result.data, "key")) {
            show_status("Key copied to clipboard!", StatusType::Success);
        } else {
            show_status("Failed to copy to clipboard", StatusType::Error);
        }
    }

    pause_async().await;
}

async fn handle_copy_key(key: &Value) {
    let name = str_field(key, "name");
    let raw = str_field(key, "key");
    if copy_to_clipboard(&raw) {
        show_status(&format!("Key \"{name}\" copied to clipboard!"), StatusType::Success);
    } else {
        show_status("Failed to copy to clipboard", StatusType::Error);
    }
    pause_async().await;
}

async fn handle_delete_key(key: &Value) -> bool {
    println!("\n⚠️  Delete API Key: {}", str_field(key, "name"));
    println!("{}", "─".repeat(30));
    println!("Key: {}", mask_key(&str_field(key, "key")));
    println!("Created: {}", created_label(key));

    if !confirm_async("\nAre you sure you want to delete this key?").await {
        show_status("Deletion cancelled", StatusType::Info);
        pause_async().await;
        return false;
    }

    let result = api_client::delete_api_key(&str_field(key, "id")).await;
    if !result.success {
        show_status(
            &format!("Failed to delete key: {}", result.error.unwrap_or_default()),
            StatusType::Error,
        );
        pause_async().await;
        return false;
    }

    show_status("API key deleted successfully", StatusType::Success);
    pause_async().await;
    true
}

async fn show_key_actions(key: &Value) {
    loop {
        println!("\n🔑 {}", str_field(key, "name"));
        println!("Name: {}", str_field(key, "name"));
        println!("Key: {}", str_field(key, "key"));
        println!("Created: {}", created_label(key));
        println!("Last used: {}", last_used_label(key));
        println!("\n  1. Copy to Clipboard");
        println!("  2. Delete Key");
        println!("  0. ← Back");

        match prompt("\nSelect option: ").trim() {
            "1" => handle_copy_key(key).await,
            "2" => {
                let deleted = handle_delete_key(key).await;
                if deleted {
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

/// Main API Keys menu — padanan `showApiKeysMenu(port, breadcrumb)`.
pub async fn show_api_keys_menu() {
    loop {
        let result = api_client::get_api_keys().await;
        if !result.success {
            show_status(
                &format!("Failed to fetch API keys: {}", result.error.unwrap_or_default()),
                StatusType::Error,
            );
            pause_async().await;
            return;
        }

        let keys: Vec<Value> = result
            .data
            .get("keys")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        // Endpoint publik dari status tunnel; server main9 membungkusnya
        // sebagai `{ tunnel, ... }`, upstream mengharap objek langsung.
        let endpoint = match api_client::get_tunnel_status().await {
            r if r.success => {
                let data = r.data.get("tunnel").cloned().unwrap_or_else(|| r.data.clone());
                let enabled = data.get("enabled").and_then(Value::as_bool).unwrap_or(false);
                let public = data.get("publicUrl").and_then(Value::as_str).unwrap_or("").trim_end_matches('/');
                if enabled && !public.is_empty() {
                    format!("{public}/v1")
                } else {
                    // ponytail: tanpa port dari configure(), default 20228.
                    "http://localhost:20228/v1".to_string()
                }
            }
            _ => "http://localhost:20228/v1".to_string(),
        };
        println!("\n🔑 API Keys Management");
        println!("Endpoint: {endpoint}");
        if keys.is_empty() {
            println!("  No API keys found.");
        } else {
            println!("  Your API Keys ({}):", keys.len());
            for (i, key) in keys.iter().enumerate() {
                println!(
                    "  {}. {} ({}) — Created: {} · Last used: {}",
                    i + 1,
                    str_field(key, "name"),
                    mask_key(&str_field(key, "key")),
                    created_label(key),
                    last_used_label(key)
                );
            }
        }
        println!("\n  1. Create New API Key");
        println!("  0. ← Back to Main Menu");

        let choice = prompt("\nSelect option (number to open a key): ");
        let trimmed = choice.trim();
        match trimmed {
            "0" | "" => return,
            "1" => handle_create_key().await,
            _ => match trimmed.parse::<usize>() {
                Ok(n) if n >= 1 && n <= keys.len() => {
                    show_key_actions(&keys[n - 1]).await;
                }
                _ => {
                    show_status("Invalid option", StatusType::Error);
                    pause_async().await;
                }
            },
        }
    }
}
