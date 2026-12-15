//! Port dari 9router `cli/src/cli/commands/show.js` v0.5.123.
//! Read-only, offline: hanya membaca file config lokal, tidak pernah mencetak key penuh.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::connect::mask_key;
use super::connect_tools::{show_tool, tool_paths, TOOL_IDS, TOOL_INFOS};

pub fn module_name() -> &'static str {
    "cli/src/cli/commands/show.js"
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShowArgs {
    pub tools: Vec<String>,
    pub json: bool,
    pub help: bool,
}

pub fn parse_args(argv: &[String]) -> Result<ShowArgs, String> {
    let mut opts = ShowArgs::default();
    let mut i = 0;
    while i < argv.len() {
        let a = &argv[i];
        match a.as_str() {
            "--tools" => {
                let value = argv
                    .get(i + 1)
                    .ok_or_else(|| "Missing value for --tools".to_string())?;
                opts.tools.extend(value.split(',').map(str::to_string));
                i += 2;
            }
            "--json" => {
                opts.json = true;
                i += 1;
            }
            "-h" | "--help" => {
                opts.help = true;
                i += 1;
            }
            _ if !a.starts_with('-') => {
                opts.tools.push(a.clone());
                i += 1;
            }
            _ => return Err(format!("Unknown option: {a}")),
        }
    }
    Ok(opts)
}

#[derive(Debug, Clone)]
pub struct ShowRecord {
    pub id: String,
    pub name: String,
    pub files: Vec<String>,
    pub configured: bool,
    pub base_url: Option<String>,
    pub api_key_masked: Option<String>,
    pub models: Vec<(String, String)>,
    pub active: Option<bool>,
    pub error: Option<String>,
}

pub fn inspect(id: &str) -> ShowRecord {
    let info = TOOL_INFOS.iter().find(|t| t.id == id);
    let name = info.map(|t| t.name).unwrap_or(id).to_string();
    let files: Vec<String> = tool_paths(id)
        .iter()
        .map(|p| p.display().to_string())
        .collect();
    let mut record = ShowRecord {
        id: id.to_string(),
        name,
        files,
        configured: false,
        base_url: None,
        api_key_masked: None,
        models: Vec::new(),
        active: None,
        error: None,
    };
    match show_tool(id) {
        Ok(result) => {
            record.configured =
                result.base_url.is_some() || result.api_key.is_some() || !result.models.is_empty();
            record.base_url = result.base_url;
            record.api_key_masked = result.api_key.as_deref().map(mask_key);
            record.models = result.models;
            record.active = result.active;
        }
        Err(e) => record.error = Some(e),
    }
    record
}

fn record_json(record: &ShowRecord) -> Value {
    let mut obj = serde_json::Map::new();
    obj.insert("id".into(), json!(record.id));
    obj.insert("name".into(), json!(record.name));
    obj.insert("files".into(), json!(record.files));
    if let Some(error) = &record.error {
        obj.insert("error".into(), json!(error));
        return Value::Object(obj);
    }
    obj.insert("configured".into(), json!(record.configured));
    obj.insert("baseUrl".into(), json!(record.base_url));
    obj.insert("apiKey".into(), json!(record.api_key_masked));
    let models: BTreeMap<String, String> = record.models.iter().cloned().collect();
    obj.insert("models".into(), json!(models));
    if let Some(active) = record.active {
        obj.insert("active".into(), json!(active));
    }
    Value::Object(obj)
}

fn print_record(record: &ShowRecord) {
    if let Some(error) = &record.error {
        println!("❌ {}: {error}", record.name);
        return;
    }
    if !record.configured {
        println!(
            "• {}: not configured for 9router ({})",
            record.name,
            record.files.first().map(String::as_str).unwrap_or("")
        );
        return;
    }
    let inactive = if record.active == Some(false) {
        "  \u{1b}[33m(9router present but not the active provider)\u{1b}[0m"
    } else {
        ""
    };
    println!("✅ {}{inactive}", record.name);
    println!("   File:     {}", record.files.join(", "));
    println!(
        "   Base URL: {}",
        record.base_url.as_deref().unwrap_or("(none)")
    );
    println!(
        "   API key:  {}",
        record.api_key_masked.as_deref().unwrap_or("(none)")
    );
    if record.models.is_empty() {
        println!("   Models:   (none set — the tool's own default applies)");
    } else {
        let width = record
            .models
            .iter()
            .map(|(k, _)| k.len())
            .max()
            .unwrap_or(0);
        println!("   Models:");
        for (key, value) in &record.models {
            println!("     {:width$}  {value}", key, width = width);
        }
    }
}

fn help_text() -> String {
    format!(
        "\nUsage: 9router show [tool…] [options]\n\nShow the 9router settings each CLI tool on THIS machine is currently using.\nRead-only: reads local config files, contacts no server.\n\n  9router show                 # every supported tool\n  9router show claude          # one tool\n  9router show claude codex    # several (or: --tools claude,codex)\n\nTools: {}, all\n\nOptions:\n  --tools <list>   Comma-separated tools (same as positional names)\n  --json           Machine-readable output (API key still masked)\n  -h, --help       Show this help\n",
        TOOL_IDS.join(", ")
    )
}

pub async fn run(argv: &[String]) -> i32 {
    let opts = match parse_args(argv) {
        Ok(opts) => opts,
        Err(e) => {
            eprintln!("❌ {e}");
            return 1;
        }
    };
    if opts.help {
        println!("{}", help_text());
        return 0;
    }
    let ids: Vec<String> = if opts.tools.is_empty() {
        TOOL_IDS.iter().map(|id| id.to_string()).collect()
    } else {
        match super::connect_tools::resolve_tools(&opts.tools) {
            Ok(ids) => ids,
            Err(e) => {
                eprintln!("❌ {e}");
                return 1;
            }
        }
    };
    let records: Vec<ShowRecord> = ids.iter().map(|id| inspect(id)).collect();
    if opts.json {
        let values: Vec<Value> = records.iter().map(record_json).collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&Value::Array(values)).unwrap_or_else(|_| "[]".into())
        );
    } else {
        for (i, record) in records.iter().enumerate() {
            if i > 0 {
                println!();
            }
            print_record(record);
        }
    }
    if records.iter().any(|r| r.error.is_some()) {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_positional_tools_and_json() {
        let opts = parse_args(&["claude".into(), "codex".into(), "--json".into()]).unwrap();
        assert_eq!(opts.tools, vec!["claude", "codex"]);
        assert!(opts.json);
        let opts = parse_args(&["--tools".into(), "claude,codex".into()]).unwrap();
        assert_eq!(opts.tools, vec!["claude", "codex"]);
        assert!(parse_args(&["--tools".into()]).is_err());
        assert!(parse_args(&["--bogus".into()]).is_err());
    }

    #[test]
    fn inspect_unknown_uses_id_as_name_and_masks() {
        let record = inspect("unknown-tool");
        assert_eq!(record.name, "unknown-tool");
        assert!(record.error.is_some());
        let masked = mask_key("sk-1234567890abcdef");
        assert!(masked.contains('…'));
        assert!(!masked.contains("1234567890"));
    }
}
