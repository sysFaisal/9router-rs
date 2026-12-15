//! Port dari 9router `cli/src/cli/utils/modelSelector.js` v0.5.123.
//!
//! JS `getAvailableModelsGrouped()` memanggil API client
//! (`getAvailableModels` + `getProviders`) lalu mengelompokkan model
//! per provider aktif + combos. Client Rust masih stub terpisah;
//! di sini fungsi itu diport sebagai logika murni atas JSON mentah
//! ([`group_models`]) plus versi HTTP langsung best-effort
//! ([`get_available_models_grouped`]) ke `127.0.0.1:<port>`.
//!
//! `selectModelFromList` diport sinkron 1:1 (urutan branch sama):
//! tanpa model -> prompt m/0; search view; kategori tunggal langsung
//! ke daftar; banyak kategori -> pilih kategori -> pilih model.
//! Varian async [`select_model_from_list_async`] untuk pemanggil `.await`.

use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use super::display::clear_screen;
use super::input::prompt;

pub fn module_name() -> &'static str {
    "cli/src/cli/utils/modelSelector.js"
}

/// Urutan alias provider JS: OAuth dulu, lalu Free, lalu API Key.
pub const PROVIDER_ALIAS_ORDER: [&str; 16] = [
    "cc", "ag", "cx", "if", "qw", "gc", "gh", "kr", "oc", "openrouter", "glm", "kimi",
    "minimax", "openai", "anthropic", "gemini",
];

pub fn provider_alias_names() -> Vec<(&'static str, &'static str)> {
    vec![
        ("cc", "Claude Code"),
        ("ag", "Antigravity"),
        ("cx", "OpenAI Codex"),
        ("if", "iFlow AI"),
        ("qw", "Qwen Code"),
        ("gc", "Gemini CLI"),
        ("gh", "GitHub Copilot"),
        ("kr", "Kiro AI"),
        ("oc", "OpenCode Free"),
        ("opencode", "OpenCode Free"),
        ("openrouter", "OpenRouter"),
        ("glm", "Zai GLM Coding"),
        ("kimi", "Kimi Coding"),
        ("minimax", "Minimax Coding"),
        ("openai", "OpenAI"),
        ("anthropic", "Anthropic"),
        ("gemini", "Gemini"),
    ]
}

pub fn provider_id_to_alias() -> Vec<(&'static str, &'static str)> {
    vec![
        ("claude", "cc"),
        ("codex", "cx"),
        ("gemini-cli", "gc"),
        ("github", "gh"),
        ("antigravity", "ag"),
        ("iflow", "if"),
        ("qwen", "qw"),
        ("kiro", "kr"),
        ("cursor", "cu"),
        ("cline", "cline"),
        ("clinepass", "clinepass"),
        ("qoder", "qd"),
        ("qoder-cn", "qd"),
        ("gitlab", "gitlab"),
        ("codebuddy-cn", "cb"),
        ("codebuddy-intl", "cbai"),
        ("kimchi", "kimchi"),
        ("grok-cli", "grok-cli"),
        ("trae", "trae"),
        ("windsurf", "windsurf"),
        ("zed", "zed"),
        ("opencode", "oc"),
        ("opencode-go", "ocg"),
        ("opencode-zen", "ocz"),
    ]
}

/// Provider yang bisa dipakai tanpa kredensial tersimpan (JS `Set`).
pub const NO_AUTH_PROVIDERS: [&str; 2] = ["opencode", "oc"];

fn alias_for_provider_id(provider: &str) -> String {
    for (id, alias) in provider_id_to_alias() {
        if id == provider {
            return alias.to_string();
        }
    }
    provider.to_string()
}

fn display_name_for_alias(alias: &str) -> String {
    for (a, name) in provider_alias_names() {
        if a == alias {
            return name.to_string();
        }
    }
    alias.to_string()
}

fn alias_order_index(alias: &str) -> usize {
    PROVIDER_ALIAS_ORDER.iter().position(|a| *a == alias).unwrap_or(999)
}

/// Hasil JS `{ combos: string[], groups: { [provider]: string[] } }`.
/// `groups` memakai BTreeMap agar urutan deterministik; urutan tampil
/// akhir tetap lewat [`categories_sorted`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupedModels {
    pub combos: Vec<String>,
    pub groups: BTreeMap<String, Vec<String>>,
}

impl GroupedModels {
    pub fn total(&self) -> usize {
        self.combos.len() + self.groups.values().map(|v| v.len()).sum::<usize>()
    }

    pub fn all_models(&self) -> Vec<String> {
        let mut out = self.combos.clone();
        for v in self.groups.values() {
            out.extend(v.iter().cloned());
        }
        out
    }
}

/// Port logika pengelompokan JS atas JSON API mentah:
/// - `models_json`: isi `data` dari `GET /api/models` -> `{ data: [...] }`
///   (JS membaca `modelsResult.data?.data`), atau array langsung.
/// - `providers_json`: isi `data` dari `GET /api/providers` ->
///   `{ connections: [...] }`, atau `None` (JS: `[]` bila gagal).
pub fn group_models(
    models_json: &serde_json::Value,
    providers_json: Option<&serde_json::Value>,
) -> GroupedModels {
    let mut active_aliases: HashSet<String> = NO_AUTH_PROVIDERS.iter().map(|s| s.to_string()).collect();

    let connections: Vec<serde_json::Value> = providers_json
        .and_then(|v| v.get("connections"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    for conn in &connections {
        if conn.get("isActive").and_then(|v| v.as_bool()) == Some(false) {
            continue;
        }
        let Some(provider) = conn.get("provider").and_then(|v| v.as_str()) else {
            continue;
        };
        if provider.is_empty() {
            continue;
        }
        active_aliases.insert(provider.to_string());
        let alias = conn
            .get("providerSpecificData")
            .and_then(|d| d.get("prefix"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| alias_for_provider_id(provider));
        active_aliases.insert(alias);
    }

    let models: Vec<serde_json::Value> = models_json
        .get("data")
        .and_then(|v| v.as_array())
        .cloned()
        .or_else(|| models_json.as_array().cloned())
        .unwrap_or_default();

    let mut combos: Vec<String> = Vec::new();
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for m in &models {
        let Some(id) = m.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let owned_by = m.get("owned_by").and_then(|v| v.as_str()).unwrap_or("");
        if owned_by == "combo" {
            combos.push(id.to_string());
        } else {
            if !active_aliases.contains(owned_by) {
                continue;
            }
            groups.entry(owned_by.to_string()).or_default().push(id.to_string());
        }
    }
    GroupedModels { combos, groups }
}

fn http_get_json(port: u16, path: &str) -> Option<serde_json::Value> {
    // ponytail: probe HTTP mentah best-effort (tanpa token CLI);
    // ganti dengan api_client bila modul itu selesai diport.
    let addr = ("127.0.0.1", port).to_socket_addrs().ok()?.next()?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(800)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1200)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).ok()?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).ok()?;
    let text = String::from_utf8_lossy(&raw);
    let start = text.find("\r\n\r\n")? + 4;
    let mut body = text[start..].to_string();
    if text.to_lowercase().contains("transfer-encoding: chunked") {
        body = decode_chunked(&body);
    }
    serde_json::from_str(&body).ok()
}

fn decode_chunked(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    loop {
        let Some(nl) = rest.find("\r\n") else { break };
        let Ok(size) = usize::from_str_radix(rest[..nl].trim(), 16) else {
            break;
        };
        if size == 0 {
            break;
        }
        let s = nl + 2;
        let e = (s + size).min(rest.len());
        out.push_str(&rest[s..e]);
        rest = &rest[e..];
        if let Some(stripped) = rest.strip_prefix("\r\n") {
            rest = stripped;
        }
    }
    out
}

/// Port sinkron `getAvailableModelsGrouped()` dengan port eksplisit.
/// Gagal total (models tidak terbaca) -> `{ combos: [], groups: {} }` (JS).
pub fn get_available_models_grouped(port: u16) -> GroupedModels {
    let models_json = http_get_json(port, "/api/models");
    let providers_json = http_get_json(port, "/api/providers");
    match models_json {
        Some(m) => group_models(&m, providers_json.as_ref()),
        None => GroupedModels::default(),
    }
}

/// Port async `getAvailableModelsGrouped()`.
pub async fn get_available_models_grouped_async(port: u16) -> GroupedModels {
    tokio::task::spawn_blocking(move || get_available_models_grouped(port))
        .await
        .unwrap_or_default()
}

/// Opsi JS `{ excludeCombos?: boolean }`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SelectModelOptions {
    pub exclude_combos: bool,
}

#[derive(Debug, Clone)]
struct Category {
    name: String,
    models: Vec<String>,
}

fn categories_sorted(combos: &[String], groups: &BTreeMap<String, Vec<String>>) -> Vec<Category> {
    let mut categories = Vec::new();
    if !combos.is_empty() {
        categories.push(Category { name: "[Combos]".to_string(), models: combos.to_vec() });
    }
    let mut providers: Vec<String> = groups.keys().cloned().collect();
    providers.sort_by_key(|p| alias_order_index(p));
    for provider in providers {
        let models = groups.get(&provider).cloned().unwrap_or_default();
        categories.push(Category { name: display_name_for_alias(&provider), models });
    }
    categories
}

fn print_model_list(models: &[String]) {
    for (i, m) in models.iter().enumerate() {
        println!("  {}. {}", i + 1, m);
    }
}

/// Port sinkron `selectModelFromList(title, currentValue = "", options = {})`.
/// Mengembalikan model ID terpilih atau `None` bila batal.
pub fn select_model_from_list(
    title: &str,
    current_value: &str,
    options: SelectModelOptions,
    grouped: &GroupedModels,
) -> Option<String> {
    let combos: Vec<String> = if options.exclude_combos {
        Vec::new()
    } else {
        grouped.combos.clone()
    };
    let groups = grouped.groups.clone();
    let total: usize = combos.len() + groups.values().map(|v| v.len()).sum::<usize>();

    if total == 0 {
        clear_screen();
        println!("\n🎯 {title}");
        println!("{}", "=".repeat(50));
        println!("\n  No connected providers found.");
        println!("  Please connect a provider in Providers menu first.\n");
        println!("  m. ✍️  Enter custom model ID");
        println!("  0. Cancel\n");
        let act = prompt("Select option (m/0): ");
        if act.trim().to_lowercase() == "m" {
            let custom = prompt("Enter custom model ID: ");
            let custom = custom.trim();
            return if custom.is_empty() { None } else { Some(custom.to_string()) };
        }
        return None;
    }

    let mut all_models_list: Vec<String> = combos.clone();
    for v in groups.values() {
        all_models_list.extend(v.iter().cloned());
    }

    let categories = categories_sorted(&combos, &groups);
    let mut filter_query: Option<String> = None;

    loop {
        clear_screen();
        println!("\n🎯 {title}");
        println!("{}", "=".repeat(50));
        if !current_value.is_empty() {
            println!("Current: {current_value}\n");
        } else {
            println!();
        }

        // Pandangan hasil pencarian aktif.
        if let Some(query) = &filter_query {
            let q = query.to_lowercase().trim().to_string();
            let matched: Vec<String> = all_models_list
                .iter()
                .filter(|m| m.to_lowercase().contains(&q))
                .cloned()
                .collect();
            println!("🔍 Search results for \"{query}\": ({} found)\n", matched.len());
            if matched.is_empty() {
                println!("  No matching models found.\n");
                println!("  0. ← Back to providers");
                println!("  s. Search again\n");
                let act = prompt("Select option: ");
                if act.to_lowercase() == "s" {
                    let new_q = prompt("Enter search keyword: ");
                    let new_q = new_q.trim().to_string();
                    filter_query = if new_q.is_empty() { None } else { Some(new_q) };
                } else {
                    filter_query = None;
                }
                continue;
            }
            print_model_list(&matched);
            println!("\n  0. ← Back to providers");
            println!("  s. Search again\n");
            let input = prompt("Enter number to select (or 0/s): ");
            if input.to_lowercase() == "s" {
                let new_q = prompt("Enter search keyword: ");
                let new_q = new_q.trim().to_string();
                filter_query = if new_q.is_empty() { None } else { Some(new_q) };
                continue;
            }
            match input.trim().parse::<i64>() {
                Err(_) => {
                    filter_query = None;
                    continue;
                }
                Ok(0) => {
                    filter_query = None;
                    continue;
                }
                Ok(num) if num > 0 && (num as usize) <= matched.len() => {
                    return Some(matched[(num - 1) as usize].clone());
                }
                Ok(_) => continue,
            }
        }

        // Hanya satu kategori: langsung ke daftar modelnya.
        if categories.len() == 1 {
            let single = &categories[0];
            println!("[{}]", single.name);
            print_model_list(&single.models);
            println!();
            println!("  s. 🔍 Search models");
            println!("  m. ✍️  Enter custom model ID");
            println!("  0. Cancel\n");
            let input = prompt("Enter choice (number / s / m / 0): ");
            let trimmed = input.trim().to_string();
            if trimmed.is_empty() || trimmed == "0" {
                return None;
            }
            let lower = trimmed.to_lowercase();
            if lower == "s" {
                let q = prompt("Enter search keyword: ");
                if !q.trim().is_empty() {
                    filter_query = Some(q.trim().to_string());
                }
                continue;
            }
            if lower == "m" {
                let custom = prompt("Enter custom model ID: ");
                if !custom.trim().is_empty() {
                    return Some(custom.trim().to_string());
                }
                continue;
            }
            if let Ok(num) = trimmed.parse::<i64>() {
                if num > 0 && (num as usize) <= single.models.len() {
                    return Some(single.models[(num - 1) as usize].clone());
                }
            }
            filter_query = Some(trimmed);
            continue;
        }

        // Banyak kategori.
        println!("[Providers & Groups]");
        for (i, cat) in categories.iter().enumerate() {
            println!("  {}. {} ({} models)", i + 1, cat.name, cat.models.len());
        }
        println!();
        println!("  s. 🔍 Search models");
        println!("  m. ✍️  Enter custom model ID");
        println!("  0. Cancel\n");
        let input = prompt("Enter choice (number / keyword / s / m): ");
        let trimmed = input.trim().to_string();
        if trimmed.is_empty() || trimmed == "0" {
            return None;
        }
        let lower = trimmed.to_lowercase();
        if lower == "s" {
            let q = prompt("Enter search keyword: ");
            if !q.trim().is_empty() {
                filter_query = Some(q.trim().to_string());
            }
            continue;
        }
        if lower == "m" {
            let custom = prompt("Enter custom model ID: ");
            if !custom.trim().is_empty() {
                return Some(custom.trim().to_string());
            }
            continue;
        }

        if let Ok(num) = trimmed.parse::<i64>() {
            if num > 0 && (num as usize) <= categories.len() {
                let selected_category = categories[(num - 1) as usize].clone();
                loop {
                    clear_screen();
                    println!("\n🎯 {title} > {}", selected_category.name);
                    println!("{}", "=".repeat(50));
                    if !current_value.is_empty() {
                        println!("Current: {current_value}\n");
                    } else {
                        println!();
                    }
                    print_model_list(&selected_category.models);
                    println!("\n  0. ← Back\n");
                    let choice = prompt("Enter number to select (0 to back): ");
                    let Ok(model_num) = choice.trim().parse::<i64>() else {
                        break;
                    };
                    if model_num == 0 {
                        break;
                    }
                    if model_num > 0 && (model_num as usize) <= selected_category.models.len() {
                        return Some(selected_category.models[(model_num - 1) as usize].clone());
                    }
                }
                continue;
            }
        }

        // Teks bebas -> query pencarian (JS).
        filter_query = Some(trimmed);
    }
}

/// Port `selectModelFromList` versi fetch-dulu (JS melakukan fetch di dalam).
pub fn select_model_from_list_with_port(
    port: u16,
    title: &str,
    current_value: &str,
    options: SelectModelOptions,
) -> Option<String> {
    let grouped = get_available_models_grouped(port);
    select_model_from_list(title, current_value, options, &grouped)
}

/// Port async `selectModelFromList`.
pub async fn select_model_from_list_async(
    port: u16,
    title: &str,
    current_value: &str,
    options: SelectModelOptions,
) -> Option<String> {
    let grouped = get_available_models_grouped_async(port).await;
    let title = title.to_string();
    let current = current_value.to_string();
    tokio::task::spawn_blocking(move || select_model_from_list(&title, &current, options, &grouped))
        .await
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_filter_inactive_and_unconnected() {
        let models = serde_json::json!({
            "data": [
                {"id": "combo-a", "owned_by": "combo"},
                {"id": "cc/opus", "owned_by": "cc"},
                {"id": "oc/free", "owned_by": "oc"},
                {"id": "zz/unknown", "owned_by": "zz"},
                {"id": "kr/off", "owned_by": "kr"},
            ]
        });
        let providers = serde_json::json!({
            "connections": [
                {"provider": "claude", "isActive": true, "providerSpecificData": {"prefix": "cc"}},
                {"provider": "kiro", "isActive": false},
            ]
        });
        let g = group_models(&models, Some(&providers));
        assert_eq!(g.combos, vec!["combo-a"]);
        assert_eq!(g.groups.get("cc").map(|v| v.len()), Some(1));
        assert_eq!(g.groups.get("oc").map(|v| v.len()), Some(1));
        assert!(!g.groups.contains_key("zz"));
        assert!(!g.groups.contains_key("kr"));
        assert_eq!(g.total(), 3);
    }

    #[test]
    fn alias_resolution_via_provider_id_table() {
        assert_eq!(alias_for_provider_id("claude"), "cc");
        assert_eq!(alias_for_provider_id("opencode"), "oc");
        assert_eq!(alias_for_provider_id("tidak-ada"), "tidak-ada");
        assert_eq!(display_name_for_alias("cc"), "Claude Code");
        assert_eq!(alias_order_index("cc"), 0);
        assert_eq!(alias_order_index("tidak-ada"), 999);
    }

    #[test]
    fn categories_put_combos_first_then_oauth_order() {
        let mut groups = BTreeMap::new();
        groups.insert("gemini".to_string(), vec!["gemini/x".to_string()]);
        groups.insert("cc".to_string(), vec!["cc/y".to_string()]);
        let cats = categories_sorted(&["combo-a".to_string()], &groups);
        assert_eq!(cats[0].name, "[Combos]");
        assert_eq!(cats[1].name, "Claude Code");
        assert_eq!(cats[2].name, "Gemini");
    }
}
