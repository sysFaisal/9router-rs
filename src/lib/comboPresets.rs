//! Port 1:1 dari 9router `src/lib/comboPresets.js` (121 baris).
//!
//! Mapping nama: `isValidComboPresetName -> is_valid_combo_preset_name`,
//! `buildCursorPresetItems -> build_cursor_preset_items`,
//! `buildClaudePresetItems -> build_claude_preset_items`,
//! `buildPresetItems -> build_preset_items`.
//! Konstanta: `VALID_COMBO_NAME_REGEX` (`/^[a-zA-Z0-9_.\-]+$/`) ->
//! `is_valid_combo_preset_name`; `PRESET_SOURCES = {"cursor","claude"}` sama.
//!
//! ponytail SEAM: `getProviderModels` asal membaca `PROVIDER_MODELS` dari
//! `open-sse/config/providerModels.js` (key = `alias || id`). File Rust
//! `open-sse/config/providerModels.rs` existing hanya mengekspor
//! `get_model_upstream_id` (slice grok-cli) — seam di sini membaca registry
//! crate-root `crate::registry` dengan kunci yang sama (`alias || id`,
//! fallback `id`), persis definisi `PROVIDER_MODELS` di `providers/index.js`.
//! `CLI_TOOLS.claude` asal (`src/shared/constants/cliTools.js`) 5 baris stub
//! belum terport — entri `defaultModels`/`modelAliases` Claude Code ditranskripsikan
//! verbatim dari file JS asal di bawah (sumber sama, bukan tebak). Wiring
//! koordinator: saat `cliTools.rs` terdaftar, sumber berpindah ke sana
//! (perilaku identik). `build_preset_items` menerima opts eksplisit
//! (live_models, existing_names) seperti JS.

#![allow(dead_code)]

use std::collections::HashSet;

pub const PRESET_SOURCES: &[&str] = &["cursor", "claude"];

const CURSOR_ALIAS: &str = "cu";
const CLAUDE_ALIAS: &str = "cc";

/// Extra Claude Code aliases not listed in defaultModels.
const CLAUDE_EXTRA_ALIAS_TARGETS: &[(&str, &str)] = &[
    ("default", "cc/claude-sonnet-5"),
    ("opusplan", "cc/claude-opus-5"),
];

/// Transkripsi `CLI_TOOLS.claude` dari `src/shared/constants/cliTools.js` asal:
/// defaultModels[{alias, defaultValue}] + modelAliases.
const CLAUDE_TOOL_DEFAULT_MODELS: &[(&str, &str)] = &[
    ("fable", "cc/claude-fable-5"),
    ("opus", "cc/claude-opus-5"),
    ("sonnet", "cc/claude-sonnet-5"),
    ("haiku", "cc/claude-haiku-4-5-20251001"),
];
const CLAUDE_TOOL_MODEL_ALIASES: &[&str] = &["default", "sonnet", "opus", "fable", "haiku", "opusplan"];

/// `isValidComboPresetName(name)`: `/^[a-zA-Z0-9_.\-]+$/` + non-empty string.
pub fn is_valid_combo_preset_name(name: Option<&str>) -> bool {
    match name {
        Some(n) => {
            !n.is_empty()
                && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
        }
        None => false,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PresetItem {
    pub name: String,
    pub models: Vec<String>,
    pub exists: bool,
}

fn push_item(name: &str, models: serde_json::Value, seen: &mut HashSet<String>) -> Option<PresetItem> {
    if !is_valid_combo_preset_name(Some(name)) {
        return None;
    }
    if seen.contains(name) {
        return None;
    }
    let models: Vec<String> = match models {
        serde_json::Value::Array(arr) => arr
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.to_string()))
            .collect(),
        _ => Vec::new(),
    };
    if models.is_empty() {
        return None;
    }
    seen.insert(name.to_string());
    Some(PresetItem { name: name.to_string(), models, exists: false })
}

/// `itemsFromProviderModels(modelList, providerAlias, seen)` — modelList
/// berisi `Value` registry (objek dengan `id`) atau string id.
fn items_from_provider_models(
    model_list: &[serde_json::Value],
    provider_alias: &str,
    seen: &mut HashSet<String>,
) -> Vec<PresetItem> {
    let mut out = Vec::new();
    for entry in model_list {
        let id: Option<String> = match entry {
            serde_json::Value::String(s) => Some(s.clone()),
            _ => entry.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()),
        };
        let Some(id) = id.filter(|s| !s.is_empty()) else { continue };
        let models = serde_json::json!([format!("{provider_alias}/{id}")]);
        if let Some(item) = push_item(&id, models, seen) {
            out.push(item);
        }
    }
    out
}

/// `getProviderModels(aliasOrId)` — registry crate-root, kunci `alias || id`
/// (persis `PROVIDER_MODELS` asal; lihat header). Mengembalikan daftar id.
fn provider_model_ids(alias_or_id: &str) -> Vec<String> {
    let Some(def) = crate::registry::all().iter().find(|p| {
        p.alias().unwrap_or(p.id) == alias_or_id || p.id == alias_or_id
    }) else {
        return Vec::new();
    };
    let Some(models) = def.models() else { return Vec::new() };
    let mut ids = Vec::new();
    for m in models {
        if let Some(id) = m.get("id").and_then(|v| v.as_str()) {
            ids.push(id.to_string());
        }
    }
    ids
}

/// Build Cursor default presets. Prefer live catalog when provided; otherwise static cu registry.
pub fn build_cursor_preset_items(live_models: Option<&[serde_json::Value]>) -> Vec<PresetItem> {
    let mut seen: HashSet<String> = HashSet::new();
    if let Some(live) = live_models {
        if !live.is_empty() {
            return items_from_provider_models(live, CURSOR_ALIAS, &mut seen);
        }
    }
    let ids = provider_model_ids(CURSOR_ALIAS);
    let list: Vec<serde_json::Value> = ids.iter().map(|id| serde_json::Value::String(id.clone())).collect();
    items_from_provider_models(&list, CURSOR_ALIAS, &mut seen)
}

/// Build Claude default presets from cc registry + Claude Code aliases.
pub fn build_claude_preset_items() -> Vec<PresetItem> {
    let mut seen: HashSet<String> = HashSet::new();
    let ids = provider_model_ids(CLAUDE_ALIAS);
    let list: Vec<serde_json::Value> = ids.iter().map(|id| serde_json::Value::String(id.clone())).collect();
    let mut out = items_from_provider_models(&list, CLAUDE_ALIAS, &mut seen);

    for (alias, target) in CLAUDE_TOOL_DEFAULT_MODELS {
        if alias.is_empty() || target.is_empty() {
            continue;
        }
        if let Some(item) = push_item(alias, serde_json::json!([target]), &mut seen) {
            out.push(item);
        }
    }

    for alias in CLAUDE_TOOL_MODEL_ALIASES {
        if seen.contains(*alias) {
            continue;
        }
        let Some(target) = CLAUDE_EXTRA_ALIAS_TARGETS.iter().find(|(k, _)| k == alias).map(|(_, v)| *v) else {
            continue;
        };
        if let Some(item) = push_item(alias, serde_json::json!([target]), &mut seen) {
            out.push(item);
        }
    }

    out
}

pub struct PresetOpts {
    pub live_models: Option<Vec<serde_json::Value>>,
    pub existing_names: Vec<String>,
}

/// `buildPresetItems(source, opts)` asal.
pub fn build_preset_items(source: &str, opts: &PresetOpts) -> Vec<PresetItem> {
    if !PRESET_SOURCES.contains(&source) {
        return Vec::new();
    }
    let mut items = if source == "cursor" {
        build_cursor_preset_items(opts.live_models.as_deref())
    } else {
        build_claude_preset_items()
    };
    let existing: HashSet<&str> = opts.existing_names.iter().map(|s| s.as_str()).collect();
    for item in &mut items {
        item.exists = existing.contains(item.name.as_str());
    }
    items
}

pub fn module_name() -> &'static str {
    "src/lib/comboPresets.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn valid_name_regex() {
        assert!(is_valid_combo_preset_name(Some("claude-sonnet-5")));
        assert!(is_valid_combo_preset_name(Some("a.b_c-1")));
        assert!(!is_valid_combo_preset_name(Some("")));
        assert!(!is_valid_combo_preset_name(Some("has space")));
        assert!(!is_valid_combo_preset_name(Some("a/b")));
        assert!(!is_valid_combo_preset_name(None));
    }

    #[test]
    fn cursor_live_models_win() {
        let live = vec![json!({"id": "gpt-5"}), json!("claude-sonnet-5"), json!({"id": "gpt-5"}), json!({})];
        let items = build_cursor_preset_items(Some(&live));
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].name, "gpt-5");
        assert_eq!(items[0].models, vec!["cu/gpt-5"]);
        assert_eq!(items[1].models, vec!["cu/claude-sonnet-5"]);
    }

    #[test]
    fn claude_presets_include_tool_aliases_and_dedupe() {
        let items = build_claude_preset_items();
        // Minimal: alias eksta + tool default models selalu ada (registry cc mungkin kosong di test).
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert!(names.contains(&"default"));
        assert!(names.contains(&"opusplan"));
        assert!(names.contains(&"fable"));
        let default_item = items.iter().find(|i| i.name == "default").unwrap();
        assert_eq!(default_item.models, vec!["cc/claude-sonnet-5"]);
        // Tidak ada duplikat nama.
        let mut sorted = names.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len());
    }

    #[test]
    fn build_items_unknown_source_empty_and_exists_flag() {
        let opts = PresetOpts { live_models: None, existing_names: vec!["default".into()] };
        assert!(build_preset_items("bogus", &opts).is_empty());
        let items = build_preset_items("claude", &opts);
        let d = items.iter().find(|i| i.name == "default").unwrap();
        assert!(d.exists);
        let other = items.iter().find(|i| i.name == "fable").unwrap();
        assert!(!other.exists);
    }
}
