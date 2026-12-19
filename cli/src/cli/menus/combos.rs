//! Port dari 9router `cli/src/cli/menus/combos.js` v0.5.123 untuk 9router-rs.
//!
//! Input teks bernomor via stdin (bukan enquirer upstream). Endpoint naik
//! lewat `crate::api_client`: GET/POST `/api/combos`, GET/PUT/DELETE
//! `/api/combos/{id}`, GET `/api/models`.
//!
//! ponytail: util `modelSelector` masih stub, jadi pemilihan model memakai
//! daftar bernomor dari `/api/models` + entri manual di file ini — bukan
//! grouping provider/search upstream. Upgrade: panggil
//! `crate::model_selector::select_model_from_list` bila sudah diport.

use serde_json::{json, Value};

use crate::api_client;
use crate::combo_model_id::combo_model_id_from_ref;
use crate::display::{clear_screen, show_status, StatusType};
use crate::format::{format_date, DateInput};
use crate::input::{confirm_async, pause_async, prompt};

pub fn module_name() -> &'static str {
    "cli/src/cli/menus/combos.js"
}

fn str_field(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn created_label(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::String(s)) if !s.is_empty() => format_date(DateInput::Iso(s.as_str())),
        Some(Value::Number(n)) => match n.as_i64() {
            Some(ms) => format_date(DateInput::EpochMs(ms)),
            None => "Invalid Date".to_string(),
        },
        _ => "Invalid Date".to_string(),
    }
}

fn format_model(model: &Value) -> String {
    match model {
        Value::String(s) => s.clone(),
        Value::Object(_) => {
            let id = str_field(model, "id");
            if !id.is_empty() {
                return id;
            }
            let name = str_field(model, "name");
            if !name.is_empty() {
                return name;
            }
            let joined = format!("{}/{}", str_field(model, "provider"), str_field(model, "model"));
            if joined != "/" {
                return joined;
            }
            model.to_string()
        }
        _ => model.to_string(),
    }
}

fn models_chain(combo: &Value) -> String {
    match combo.get("models").and_then(Value::as_array) {
        Some(list) => list.iter().map(format_model).collect::<Vec<_>>().join(" → "),
        None => String::new(),
    }
}

fn format_combo_label(combo: &Value, max_len: usize) -> String {
    let chain = models_chain(combo);
    let display = if chain.chars().count() > max_len {
        let head: String = chain.chars().take(max_len.saturating_sub(3)).collect();
        format!("{head}...")
    } else {
        chain
    };
    format!("{}: {}", str_field(combo, "name"), display)
}

async fn load_models() -> Vec<Value> {
    let result = api_client::get_models().await;
    if !result.success {
        return Vec::new();
    }
    result
        .data
        .get("models")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn model_label(model: &Value) -> String {
    let full = str_field(model, "fullModel");
    if !full.is_empty() {
        return full;
    }
    format!("{}/{}", str_field(model, "provider"), str_field(model, "model"))
}

fn combo_model_id(model: &Value) -> Option<String> {
    match model {
        Value::String(s) => Some(s.clone()),
        Value::Object(_) => combo_model_id_from_ref(&crate::combo_model_id::ComboModelRef {
            full_model: model.get("fullModel").and_then(Value::as_str),
            provider: model.get("provider").and_then(Value::as_str),
            model: model.get("model").and_then(Value::as_str),
        }),
        _ => None,
    }
}

/// Pilih rantai model lewat daftar bernomor; `done`/`cancel` sebagai teks.
async fn select_model_chain(title: &str) -> Option<Vec<String>> {
    let available = load_models().await;
    let mut selected: Vec<String> = Vec::new();

    if available.is_empty() {
        clear_screen();
        println!("\n🎯 {title}");
        println!("{}", "=".repeat(50));
        println!("\n  No models available. Please add providers first.");
        println!("  m. ✍️  Enter custom model ID");
        println!("  0. Cancel");
        let act = prompt("\nSelect option (m/0): ");
        if act.trim().eq_ignore_ascii_case("m") {
            let custom = prompt("Enter custom model ID: ");
            let custom = custom.trim().to_string();
            if custom.is_empty() {
                return None;
            }
            return Some(vec![custom]);
        }
        return None;
    }

    loop {
        clear_screen();
        println!("\n🎯 {title}");
        println!("{}", "=".repeat(50));
        println!("Selected models ({}):", selected.len());
        if selected.is_empty() {
            println!("  (none)");
        } else {
            for (i, m) in selected.iter().enumerate() {
                println!("  {}. {m}", i + 1);
            }
        }
        println!("\nAvailable models:");
        for (i, m) in available.iter().enumerate() {
            println!("  {}. {}", i + 1, model_label(m));
        }
        println!("\nActions:");
        println!("  - Enter number to add model");
        println!("  - Type 'done' to finish (min 2 models)");
        println!("  - Type 'cancel' to abort");
        println!("  m. ✍️  Enter custom model ID");

        let input = prompt("\nAction: ");
        let trimmed = input.trim();
        let lower = trimmed.to_lowercase();
        if lower == "cancel" {
            show_status("Cancelled", StatusType::Warning);
            pause_async().await;
            return None;
        }
        if lower == "done" {
            if selected.len() < 2 {
                show_status("Please select at least 2 models", StatusType::Error);
                pause_async().await;
                continue;
            }
            return Some(selected);
        }
        if lower == "m" {
            let custom = prompt("Enter custom model ID: ");
            let custom = custom.trim().to_string();
            if custom.is_empty() {
                continue;
            }
            selected.push(custom);
            continue;
        }
        match trimmed.parse::<usize>() {
            Ok(n) if n >= 1 && n <= available.len() => {
                match combo_model_id(&available[n - 1]) {
                    Some(id) => selected.push(id),
                    None => {
                        show_status("Selected model has no valid identifier", StatusType::Error);
                        pause_async().await;
                    }
                }
            }
            _ => {
                show_status("Invalid model number", StatusType::Error);
                pause_async().await;
            }
        }
    }
}

async fn handle_create_combo() {
    clear_screen();
    show_status("Create New Combo", StatusType::Info);
    println!();

    let name = prompt("Combo name: ");
    if name.is_empty() {
        show_status("Combo name is required", StatusType::Error);
        pause_async().await;
        return;
    }

    show_status("Loading available models...", StatusType::Info);
    let models_result = api_client::get_models().await;
    if !models_result.success {
        show_status(
            &format!("Failed to load models: {}", models_result.error.unwrap_or_default()),
            StatusType::Error,
        );
        pause_async().await;
        return;
    }
    if models_result
        .data
        .get("models")
        .and_then(Value::as_array)
        .map(|a| a.is_empty())
        .unwrap_or(true)
    {
        show_status("No models available. Please add providers first.", StatusType::Warning);
        pause_async().await;
        return;
    }

    show_status("Select models for the chain (minimum 2)", StatusType::Info);
    let Some(models) = select_model_chain("Create New Combo").await else {
        return;
    };

    let create_result = api_client::create_combo(json!({ "name": name, "models": models })).await;
    if !create_result.success {
        show_status(
            &format!("Failed to create combo: {}", create_result.error.unwrap_or_default()),
            StatusType::Error,
        );
        pause_async().await;
        return;
    }
    show_status(&format!("Combo \"{name}\" created successfully!"), StatusType::Success);
    pause_async().await;
}

async fn edit_single(combo: &Value) {
    clear_screen();
    println!("\n✏️  Edit Combo: {}\n", str_field(combo, "name"));

    let name_input = prompt(&format!(
        "New name (current: {}, press Enter to keep): ",
        str_field(combo, "name")
    ));
    let edit_models = confirm_async("Edit model chain?").await;

    let mut update: serde_json::Map<String, Value> = serde_json::Map::new();
    if !name_input.trim().is_empty() {
        update.insert("name".to_string(), json!(name_input.trim()));
    }
    if edit_models {
        match select_model_chain("Edit Combo").await {
            Some(models) => {
                update.insert("models".to_string(), json!(models));
            }
            None => return,
        }
    }
    if update.is_empty() {
        show_status("No changes made", StatusType::Warning);
        pause_async().await;
        return;
    }

    let result = api_client::update_combo(&str_field(combo, "id"), Value::Object(update)).await;
    if result.success {
        show_status("Combo updated successfully!", StatusType::Success);
    } else {
        show_status(
            &format!("Failed to update combo: {}", result.error.unwrap_or_default()),
            StatusType::Error,
        );
    }
    pause_async().await;
}

async fn delete_single(combo: &Value) {
    if !confirm_async(&format!("Delete combo \"{}\"?", str_field(combo, "name"))).await {
        show_status("Cancelled", StatusType::Info);
        pause_async().await;
        return;
    }
    let result = api_client::delete_combo(&str_field(combo, "id")).await;
    if result.success {
        show_status("Combo deleted successfully!", StatusType::Success);
    } else {
        show_status(
            &format!("Failed to delete combo: {}", result.error.unwrap_or_default()),
            StatusType::Error,
        );
    }
    pause_async().await;
}

async fn show_combo_actions(combo: &Value) {
    loop {
        println!("\n🔀 {}", str_field(combo, "name"));
        println!("Name: {}", str_field(combo, "name"));
        println!("Models: {}", models_chain(combo));
        println!("\n  1. Edit Combo");
        println!("  2. Delete Combo");
        println!("  0. ← Back");

        match prompt("\nSelect option: ").trim() {
            "1" => {
                edit_single(combo).await;
            }
            "2" => {
                delete_single(combo).await;
                return;
            }
            "0" | "" => return,
            _ => {
                show_status("Invalid option", StatusType::Error);
                pause_async().await;
            }
        }
    }
}

async fn show_combo_detail(combo_id: &str) {
    clear_screen();
    let result = api_client::get_combo_by_id(combo_id).await;
    if !result.success {
        show_status(
            &format!("Failed to load combo: {}", result.error.unwrap_or_default()),
            StatusType::Error,
        );
        pause_async().await;
        return;
    }
    let combo = &result.data;
    println!("┌─────────────────────────────────────────────────────────┐");
    println!("│  🔀 Combo: {:<46} │", str_field(combo, "name"));
    println!("├─────────────────────────────────────────────────────────┤");
    println!("│                                                          │");
    println!("│  ID: {:<51} │", str_field(combo, "id"));
    println!("│  Created: {:<46} │", created_label(combo, "createdAt"));
    println!("│  Updated: {:<46} │", created_label(combo, "updatedAt"));
    println!("│                                                          │");
    println!("│  Model Chain:                                           │");
    if let Some(models) = combo.get("models").and_then(Value::as_array) {
        for (i, m) in models.iter().enumerate() {
            let arrow = if i + 1 < models.len() { " →" } else { "  " };
            println!("│    {}. {}{} │", i + 1, format_model(m), arrow);
        }
    }
    println!("│                                                          │");
    println!("└─────────────────────────────────────────────────────────┘");
    pause_async().await;
}

/// Main combos menu — padanan `showCombosMenu(breadcrumb)`.
pub async fn show_combos_menu() {
    loop {
        let result = api_client::get_combos().await;
        if !result.success {
            clear_screen();
            show_status(
                &format!("Failed to load combos: {}", result.error.unwrap_or_default()),
                StatusType::Error,
            );
            pause_async().await;
            return;
        }
        let combos: Vec<Value> = result
            .data
            .get("combos")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        println!("\n🔀 Combos Management");
        if combos.is_empty() {
            println!("  No combos found.");
        } else {
            for (i, combo) in combos.iter().enumerate() {
                println!("  {}. {}", i + 1, format_combo_label(combo, 35));
            }
        }
        println!("\n  1. Create New Combo");
        println!("  0. ← Back");

        let choice = prompt("\nSelect option (number to open a combo): ");
        let trimmed = choice.trim();
        match trimmed {
            "0" | "" => return,
            "1" => handle_create_combo().await,
            _ => match trimmed.parse::<usize>() {
                Ok(n) if n >= 1 && n <= combos.len() => {
                    let combo = &combos[n - 1];
                    show_combo_detail(&str_field(combo, "id")).await;
                    show_combo_actions(combo).await;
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
    fn format_model_variants() {
        assert_eq!(format_model(&json!("cc/x")), "cc/x");
        assert_eq!(format_model(&json!({"id": "a/b"})), "a/b");
        assert_eq!(format_model(&json!({"provider": "cx", "model": "gpt-5"})), "cx/gpt-5");
    }

    #[test]
    fn label_truncates_long_chain() {
        let combo = json!({"name": "big", "models": ["aaaaaaaaaaaaaaaaaaaa", "bbbbbbbbbbbbbbbbbbbb", "cccccccc"]});
        let label = format_combo_label(&combo, 35);
        assert!(label.starts_with("big: "));
        assert!(label.ends_with("..."));
    }
}
