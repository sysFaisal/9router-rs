//! Port dari 9router `cli/src/cli/commands/connectTools.js` v0.5.123.
//!
//! Format tool tidak diubah: `"9router"` tetap kontrak provider eksternal
//! `config.toml` Codex, OpenCode, Crush, Pi, dan Oh My Pi, sama seperti asal.
//! Parser lokal upstream `confbox` diganti crate `toml`/`yaml_serde` yang
//! sudah terdaftar di `cli/Cargo.toml`; tidak ada crate baru.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

pub fn module_name() -> &'static str {
    "cli/src/cli/commands/connectTools.js"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClaudeModelSpec {
    pub flag: &'static str,
    pub env_key: &'static str,
}

pub const CLAUDE_MODELS: &[ClaudeModelSpec] = &[
    ClaudeModelSpec {
        flag: "fable",
        env_key: "ANTHROPIC_DEFAULT_FABLE_MODEL",
    },
    ClaudeModelSpec {
        flag: "opus",
        env_key: "ANTHROPIC_DEFAULT_OPUS_MODEL",
    },
    ClaudeModelSpec {
        flag: "sonnet",
        env_key: "ANTHROPIC_DEFAULT_SONNET_MODEL",
    },
    ClaudeModelSpec {
        flag: "haiku",
        env_key: "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub route: Option<&'static str>,
    pub needs_model: bool,
}

pub const TOOL_IDS: &[&str] = &[
    "claude", "codex", "opencode", "droid", "crush", "kilo", "cline", "pi", "omp",
];
pub const TOOL_INFOS: &[ToolInfo] = &[
    ToolInfo {
        id: "claude",
        name: "Claude Code",
        route: None,
        needs_model: false,
    },
    ToolInfo {
        id: "codex",
        name: "OpenAI Codex CLI",
        route: Some("codex-settings"),
        needs_model: true,
    },
    ToolInfo {
        id: "opencode",
        name: "OpenCode",
        route: Some("opencode-settings"),
        needs_model: true,
    },
    ToolInfo {
        id: "droid",
        name: "Factory Droid",
        route: Some("droid-settings"),
        needs_model: true,
    },
    ToolInfo {
        id: "crush",
        name: "Crush",
        route: Some("crush-settings"),
        needs_model: true,
    },
    ToolInfo {
        id: "kilo",
        name: "Kilo Code CLI",
        route: None,
        needs_model: true,
    },
    ToolInfo {
        id: "cline",
        name: "Cline CLI",
        route: Some("cline-settings"),
        needs_model: true,
    },
    ToolInfo {
        id: "pi",
        name: "Pi",
        route: Some("pi-settings"),
        needs_model: true,
    },
    ToolInfo {
        id: "omp",
        name: "Oh My Pi",
        route: None,
        needs_model: false,
    },
];

pub fn tool_ids() -> Vec<&'static str> {
    TOOL_IDS.to_vec()
}

#[derive(Debug, Clone, Default)]
pub struct ToolContext {
    pub base_url: String,
    pub api_key: String,
    pub model: Option<String>,
    pub claude_models: BTreeMap<String, Option<String>>,
}

impl ToolContext {
    pub fn new(base_url: &str, api_key: &str) -> Self {
        Self {
            base_url: base_url.to_string(),
            api_key: api_key.to_string(),
            model: None,
            claude_models: BTreeMap::new(),
        }
    }
    pub fn claude_model(&self, env_key: &str) -> Option<&str> {
        self.claude_models.get(env_key).and_then(|v| v.as_deref())
    }
}

#[derive(Debug, Clone, Default)]
pub struct ShowResult {
    pub base_url: Option<String>,
    pub api_key: Option<String>,
    pub models: Vec<(String, String)>,
    pub active: Option<bool>,
}

impl ShowResult {
    pub fn new(
        base_url: Option<String>,
        api_key: Option<String>,
        models: Vec<(String, String)>,
    ) -> Self {
        Self {
            base_url,
            api_key,
            models,
            active: None,
        }
    }
}

const SECRET_MODE: u32 = 0o600;

fn set_secret_mode(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(SECRET_MODE));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

fn home() -> PathBuf {
    if let Ok(v) = std::env::var("HOME") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    #[cfg(windows)]
    if let Ok(v) = std::env::var("USERPROFILE") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    PathBuf::from(".")
}

fn v1(base_url: &str) -> String {
    if base_url.ends_with("/v1") {
        base_url.to_string()
    } else {
        format!("{base_url}/v1")
    }
}

fn is_str(value: &Value) -> bool {
    value.as_str().is_some_and(|s| !s.is_empty())
}
fn get_str<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}
fn get_obj<'a>(value: &'a mut Value, key: &str) -> &'a mut Map<String, Value> {
    if !value.get(key).is_some_and(|v| v.is_object()) {
        value
            .as_object_mut()
            .expect("object")
            .insert(key.to_string(), json!({}));
    }
    value
        .get_mut(key)
        .and_then(Value::as_object_mut)
        .expect("object")
}
fn get_models_str(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    if let Some(s) = item.as_str().filter(|s| !s.is_empty()) {
                        Some(s.to_string())
                    } else {
                        get_str(item, "id").map(ToOwned::to_owned)
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}
fn is_droid_9r(value: &Value) -> bool {
    value
        .get("id")
        .and_then(Value::as_str)
        .is_some_and(|id| id.starts_with("custom:9Router"))
}

fn write_file(file: &Path, content: &str, backup: bool) -> Result<(), String> {
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    if backup && file.exists() {
        let backup_path = PathBuf::from(format!("{}.bak-9router", file.display()));
        if !backup_path.exists() {
            fs::copy(file, &backup_path).map_err(|e| e.to_string())?;
            set_secret_mode(&backup_path);
        }
    }
    fs::write(file, content).map_err(|e| e.to_string())?;
    set_secret_mode(file);
    Ok(())
}
fn rewrite_file(file: &Path, content: &str) -> Result<(), String> {
    fs::write(file, content).map_err(|e| e.to_string())?;
    set_secret_mode(file);
    Ok(())
}
fn write_json(file: &Path, value: &Value) -> Result<(), String> {
    let body = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    write_file(file, &body, true)
}

pub fn strip_trailing_commas(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            out.push(c);
            while let Some(ch) = chars.next() {
                out.push(ch);
                if ch == '\\' {
                    if let Some(escaped) = chars.next() {
                        out.push(escaped);
                    }
                } else if ch == '"' {
                    break;
                }
            }
        } else if c == ',' {
            let mut lookahead = chars.clone();
            let mut tail = String::new();
            let mut trailing = false;
            while let Some(next) = lookahead.next() {
                if next.is_whitespace() {
                    tail.push(next);
                } else if next == '}' || next == ']' {
                    tail.push(next);
                    trailing = true;
                    break;
                } else {
                    break;
                }
            }
            if trailing {
                out.push_str(&tail);
                chars.by_ref().take(tail.chars().count()).for_each(drop);
            } else {
                out.push(c);
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn read_json(file: &Path) -> Result<Option<Value>, String> {
    match fs::read_to_string(file) {
        Ok(text) => serde_json::from_str(&strip_trailing_commas(&text))
            .map(Some)
            .map_err(|e| format!("Cannot parse {}: {e}", file.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
fn read_json_or_empty(file: &Path) -> Result<Value, String> {
    Ok(read_json(file)?.unwrap_or_else(|| json!({})))
}
fn read_text(file: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(file) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn claude_path() -> PathBuf {
    home().join(".claude").join("settings.json")
}
fn codex_path() -> PathBuf {
    home().join(".codex").join("config.toml")
}
fn opencode_path() -> PathBuf {
    home()
        .join(".config")
        .join("opencode")
        .join("opencode.json")
}
fn droid_path() -> PathBuf {
    home().join(".factory").join("settings.json")
}
fn crush_path() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"));
    base.join("crush").join("crush.json")
}
fn kilo_path() -> PathBuf {
    home()
        .join(".local")
        .join("share")
        .join("kilo")
        .join("auth.json")
}
fn cline_state_path() -> PathBuf {
    home().join(".cline").join("data").join("globalState.json")
}
fn cline_secrets_path() -> PathBuf {
    home().join(".cline").join("data").join("secrets.json")
}
fn pi_path() -> PathBuf {
    let agent = home().join(".pi").join("agent").join("models.json");
    let root = home().join(".pi").join("models.json");
    if !agent.exists() && root.exists() {
        root
    } else {
        agent
    }
}
fn omp_path() -> PathBuf {
    home().join(".omp").join("agent").join("models.yml")
}

pub fn tool_paths(id: &str) -> Vec<PathBuf> {
    match id {
        "claude" => vec![claude_path()],
        "codex" => vec![codex_path()],
        "opencode" => vec![opencode_path()],
        "droid" => vec![droid_path()],
        "crush" => vec![crush_path()],
        "kilo" => vec![kilo_path()],
        "cline" => vec![cline_state_path(), cline_secrets_path()],
        "pi" => vec![pi_path()],
        "omp" => vec![omp_path()],
        _ => Vec::new(),
    }
}

fn tool_by_id(id: &str) -> Option<&'static ToolInfo> {
    TOOL_INFOS.iter().find(|t| t.id == id)
}

fn resolve_alias(id: &str) -> &'static str {
    match id {
        "claude-code" | "claudecode" => "claude",
        "factory" => "droid",
        "kilocode" => "kilo",
        "pi-coding-agent" => "pi",
        "oh-my-pi" => "omp",
        _ => TOOL_IDS
            .iter()
            .copied()
            .find(|candidate| *candidate == id)
            .unwrap_or(""),
    }
}

pub fn resolve_tools(names: &[String]) -> Result<Vec<String>, String> {
    let mut selected = HashSet::new();
    for raw in names {
        let id = raw.trim().to_lowercase();
        if id.is_empty() {
            continue;
        }
        if id == "all" {
            for tool_id in TOOL_IDS {
                selected.insert(*tool_id);
            }
            continue;
        }
        let real = resolve_alias(&id);
        if real.is_empty() {
            return Err(format!(
                "Unknown tool \"{raw}\". Supported: {}, all",
                TOOL_IDS.join(", ")
            ));
        }
        selected.insert(real);
    }
    Ok(TOOL_IDS
        .iter()
        .copied()
        .filter(|id| selected.contains(id))
        .map(ToOwned::to_owned)
        .collect())
}

pub fn server_model(id: &str, data: &Value) -> Option<String> {
    match id {
        "codex" => {
            let text = data.get("config").and_then(Value::as_str)?;
            let cfg: toml::Value = toml::from_str(text).ok()?;
            if cfg.get("model_provider").and_then(toml::Value::as_str) == Some("9router") {
                cfg.get("model")
                    .and_then(toml::Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
            } else {
                None
            }
        }
        "opencode" => {
            let model = data.get("config")?.get("model").and_then(Value::as_str)?;
            model
                .strip_prefix("9router/")
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
        }
        "droid" => {
            let item = data
                .get("settings")?
                .get("customModels")?
                .as_array()?
                .iter()
                .find(|m| is_droid_9r(m))?;
            get_str(item, "model").map(ToOwned::to_owned)
        }
        "crush" => {
            let model = data
                .get("config")?
                .get("providers")?
                .get("9router")?
                .get("models")?
                .get(0)?;
            get_str(model, "id").map(ToOwned::to_owned)
        }
        "cline" => {
            let settings = data.get("settings")?;
            if settings.get("actModeApiProvider").and_then(Value::as_str) == Some("openai") {
                get_str(settings, "openAiModelId").map(ToOwned::to_owned)
            } else {
                None
            }
        }
        "pi" => {
            let model = data
                .get("config")?
                .get("providers")?
                .get("9router")?
                .get("models")?
                .get(0)?;
            if let Some(s) = model.as_str().filter(|s| !s.is_empty()) {
                Some(s.to_string())
            } else {
                get_str(model, "id").map(ToOwned::to_owned)
            }
        }
        _ => None,
    }
}

fn apply_claude(ctx: &ToolContext) -> Result<Vec<PathBuf>, String> {
    let file = claude_path();
    let mut cur = read_json_or_empty(&file)?;
    if !cur.is_object() {
        cur = json!({});
    }
    cur.as_object_mut()
        .expect("object")
        .insert("hasCompletedOnboarding".into(), Value::Bool(true));
    let env = get_obj(&mut cur, "env");
    env.insert("ANTHROPIC_BASE_URL".into(), json!(v1(&ctx.base_url)));
    env.insert("ANTHROPIC_AUTH_TOKEN".into(), json!(ctx.api_key));
    for spec in CLAUDE_MODELS {
        if let Some(model) = ctx.claude_model(spec.env_key) {
            env.insert(spec.env_key.into(), json!(model));
        } else {
            env.remove(spec.env_key);
        }
    }
    write_json(&file, &cur)?;
    Ok(vec![file])
}
fn apply_codex(ctx: &ToolContext) -> Result<Vec<PathBuf>, String> {
    let file = codex_path();
    let mut cfg: toml::Table = match read_text(&file)? {
        Some(text) => {
            toml::from_str(&text).map_err(|e| format!("Cannot parse {}: {e}", file.display()))?
        }
        None => toml::Table::new(),
    };
    let model = ctx.model.clone().unwrap_or_default();
    cfg.insert("model".into(), toml::Value::String(model.clone()));
    cfg.insert(
        "model_provider".into(),
        toml::Value::String("9router".into()),
    );
    let mut providers = match cfg.remove("model_providers") {
        Some(toml::Value::Table(table)) => table,
        _ => toml::Table::new(),
    };
    let mut provider = toml::Table::new();
    provider.insert("name".into(), toml::Value::String("9Router".into()));
    provider.insert("base_url".into(), toml::Value::String(v1(&ctx.base_url)));
    provider.insert("wire_api".into(), toml::Value::String("responses".into()));
    let mut headers = toml::Table::new();
    headers.insert(
        "Authorization".into(),
        toml::Value::String(format!("Bearer {}", ctx.api_key)),
    );
    provider.insert("http_headers".into(), toml::Value::Table(headers));
    providers.insert("9router".into(), toml::Value::Table(provider));
    cfg.insert("model_providers".into(), toml::Value::Table(providers));
    let mut agents = match cfg.remove("agents") {
        Some(toml::Value::Table(table)) => table,
        _ => toml::Table::new(),
    };
    agents.remove("subagent");
    agents.insert("default_subagent_model".into(), toml::Value::String(model));
    cfg.insert("agents".into(), toml::Value::Table(agents));
    let text = toml::to_string(&toml::Value::Table(cfg)).map_err(|e| e.to_string())?;
    write_file(&file, &text, true)?;
    Ok(vec![file])
}
fn apply_opencode(ctx: &ToolContext) -> Result<Vec<PathBuf>, String> {
    let file = opencode_path();
    let mut cfg = read_json_or_empty(&file)?;
    if !cfg.is_object() {
        cfg = json!({});
    }
    let model = ctx.model.clone().unwrap_or_default();
    let providers = get_obj(&mut cfg, "provider");
    if !providers.get("9router").is_some_and(Value::is_object) {
        providers.insert(
            "9router".into(),
            json!({"npm": "@ai-sdk/openai-compatible", "options": {}, "models": {}}),
        );
    }
    let provider = providers
        .get_mut("9router")
        .and_then(Value::as_object_mut)
        .expect("object");
    let mut options = match provider.remove("options") {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    };
    options.insert("baseURL".into(), json!(v1(&ctx.base_url)));
    options.insert("apiKey".into(), json!(ctx.api_key));
    provider.insert("options".into(), Value::Object(options));
    let mut models = match provider.remove("models") {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    };
    models.insert(
        model.clone(),
        json!({"name": model, "modalities": {"input": ["text", "image"], "output": ["text"]}}),
    );
    provider.insert("models".into(), Value::Object(models));
    cfg.as_object_mut()
        .expect("object")
        .insert("model".into(), json!(format!("9router/{model}")));
    let agent = get_obj(&mut cfg, "agent");
    agent.insert(
        "explorer".into(),
        json!({
            "description": "Fast explorer subagent for codebase exploration",
            "mode": "subagent",
            "model": format!("9router/{model}")
        }),
    );
    write_json(&file, &cfg)?;
    Ok(vec![file])
}
fn apply_droid(ctx: &ToolContext) -> Result<Vec<PathBuf>, String> {
    let file = droid_path();
    let mut cfg = read_json_or_empty(&file)?;
    if !cfg.is_object() {
        cfg = json!({});
    }
    let model = ctx.model.clone().unwrap_or_default();
    let mut others = cfg
        .get("customModels")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    others.retain(|item| !is_droid_9r(item));
    let mut models = vec![json!({
        "model": model, "id": "custom:9Router-0", "index": 0,
        "baseUrl": v1(&ctx.base_url), "apiKey": ctx.api_key,
        "displayName": model, "maxOutputTokens": 131072,
        "noImageSupport": false, "provider": "openai"
    })];
    models.extend(others);
    for (i, item) in models.iter_mut().enumerate() {
        if let Some(obj) = item.as_object_mut() {
            obj.insert("index".into(), json!(i));
        }
    }
    cfg.as_object_mut()
        .expect("object")
        .insert("customModels".into(), Value::Array(models));
    write_json(&file, &cfg)?;
    Ok(vec![file])
}
fn apply_crush(ctx: &ToolContext) -> Result<Vec<PathBuf>, String> {
    let file = crush_path();
    let mut cfg = read_json_or_empty(&file)?;
    if !cfg.is_object() {
        cfg = json!({});
    }
    let model = ctx.model.clone().unwrap_or_default();
    let providers = get_obj(&mut cfg, "providers");
    providers.insert(
        "9router".into(),
        json!({
            "type": "openai-compat", "base_url": v1(&ctx.base_url), "api_key": ctx.api_key,
            "models": [{"id": model, "name": model, "context_window": 128000}]
        }),
    );
    write_json(&file, &cfg)?;
    Ok(vec![file])
}
fn apply_kilo(ctx: &ToolContext) -> Result<Vec<PathBuf>, String> {
    let file = kilo_path();
    let mut auth = read_json_or_empty(&file)?;
    if !auth.is_object() {
        auth = json!({});
    }
    auth.as_object_mut().expect("object").insert(
        "openai-compatible".into(),
        json!({
            "type": "api-key", "apiKey": ctx.api_key,
            "baseUrl": v1(&ctx.base_url), "model": ctx.model.clone().unwrap_or_default()
        }),
    );
    write_json(&file, &auth)?;
    Ok(vec![file])
}
fn apply_cline(ctx: &ToolContext) -> Result<Vec<PathBuf>, String> {
    let model = ctx.model.clone().unwrap_or_default();
    let state_file = cline_state_path();
    let mut state = read_json_or_empty(&state_file)?;
    if !state.is_object() {
        state = json!({});
    }
    let obj = state.as_object_mut().expect("object");
    obj.insert("actModeApiProvider".into(), json!("openai"));
    obj.insert("planModeApiProvider".into(), json!("openai"));
    obj.insert("openAiBaseUrl".into(), json!(ctx.base_url));
    obj.insert("openAiModelId".into(), json!(model.clone()));
    obj.insert("planModeOpenAiModelId".into(), json!(model));
    write_json(&state_file, &state)?;
    let secrets_file = cline_secrets_path();
    let mut secrets = read_json_or_empty(&secrets_file)?;
    if !secrets.is_object() {
        secrets = json!({});
    }
    secrets
        .as_object_mut()
        .expect("object")
        .insert("openAiApiKey".into(), json!(ctx.api_key));
    write_json(&secrets_file, &secrets)?;
    Ok(vec![state_file, secrets_file])
}
fn apply_pi(ctx: &ToolContext) -> Result<Vec<PathBuf>, String> {
    let file = pi_path();
    let mut cfg = read_json_or_empty(&file)?;
    if !cfg.is_object() {
        cfg = json!({});
    }
    let model = ctx.model.clone().unwrap_or_default();
    let providers = get_obj(&mut cfg, "providers");
    let mut provider = match providers.remove("9router") {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    };
    provider.insert("baseUrl".into(), json!(v1(&ctx.base_url)));
    provider.insert("apiKey".into(), json!(ctx.api_key));
    provider.insert("api".into(), json!("openai-completions"));
    provider.insert(
        "models".into(),
        json!([{"id": model, "name": model, "contextWindow": 128000, "maxTokens": 16384}]),
    );
    providers.insert("9router".into(), Value::Object(provider));
    write_json(&file, &cfg)?;
    Ok(vec![file])
}
fn read_yaml_mapping(file: &Path) -> Result<Option<yaml_serde::Mapping>, String> {
    match fs::read_to_string(file) {
        Ok(text) => {
            if text.trim().is_empty() {
                return Ok(Some(yaml_serde::Mapping::new()));
            }
            match yaml_serde::from_str::<yaml_serde::Value>(&text) {
                Ok(yaml_serde::Value::Mapping(map)) => Ok(Some(map)),
                Ok(_) => Ok(Some(yaml_serde::Mapping::new())),
                Err(e) => Err(format!("Cannot parse {}: {e}", file.display())),
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
fn yv(text: &str) -> yaml_serde::Value {
    yaml_serde::Value::String(text.to_string())
}
fn apply_omp(ctx: &ToolContext) -> Result<Vec<PathBuf>, String> {
    let file = omp_path();
    let mut cfg = read_yaml_mapping(&file)?.unwrap_or_default();
    let providers_key = yv("providers");
    let mut providers = match cfg.remove(&providers_key) {
        Some(yaml_serde::Value::Mapping(map)) => map,
        _ => yaml_serde::Mapping::new(),
    };
    let mut provider = yaml_serde::Mapping::new();
    provider.insert(yv("baseUrl"), yv(&v1(&ctx.base_url)));
    provider.insert(yv("apiKey"), yv(&ctx.api_key));
    provider.insert(yv("api"), yv("openai-completions"));
    provider.insert(yv("authHeader"), yaml_serde::Value::Bool(true));
    provider.insert(yv("disableStrictTools"), yaml_serde::Value::Bool(true));
    let mut discovery = yaml_serde::Mapping::new();
    discovery.insert(yv("type"), yv("proxy"));
    provider.insert(yv("discovery"), yaml_serde::Value::Mapping(discovery));
    providers.insert(yv("9router"), yaml_serde::Value::Mapping(provider));
    cfg.insert(providers_key, yaml_serde::Value::Mapping(providers));
    let text =
        yaml_serde::to_string(&yaml_serde::Value::Mapping(cfg)).map_err(|e| e.to_string())?;
    write_file(&file, &text, true)?;
    Ok(vec![file])
}

pub fn apply_tool(id: &str, ctx: &ToolContext) -> Result<Vec<PathBuf>, String> {
    match id {
        "claude" => apply_claude(ctx),
        "codex" => apply_codex(ctx),
        "opencode" => apply_opencode(ctx),
        "droid" => apply_droid(ctx),
        "crush" => apply_crush(ctx),
        "kilo" => apply_kilo(ctx),
        "cline" => apply_cline(ctx),
        "pi" => apply_pi(ctx),
        "omp" => apply_omp(ctx),
        _ => Err(format!("Unknown tool \"{id}\"")),
    }
}

fn reset_claude() -> Result<Vec<PathBuf>, String> {
    let file = claude_path();
    let Some(mut cur) = read_json(&file)? else {
        return Ok(Vec::new());
    };
    if let Some(env) = cur.get_mut("env").and_then(Value::as_object_mut) {
        env.remove("ANTHROPIC_BASE_URL");
        env.remove("ANTHROPIC_AUTH_TOKEN");
        for spec in CLAUDE_MODELS {
            env.remove(spec.env_key);
        }
        if env.is_empty() {
            cur.as_object_mut().expect("object").remove("env");
        }
    }
    rewrite_file(
        &file,
        &serde_json::to_string_pretty(&cur).map_err(|e| e.to_string())?,
    )?;
    Ok(vec![file])
}
fn reset_codex() -> Result<Vec<PathBuf>, String> {
    let file = codex_path();
    let Some(text) = read_text(&file)? else {
        return Ok(Vec::new());
    };
    let mut cfg: toml::Table =
        toml::from_str(&text).map_err(|e| format!("Cannot parse {}: {e}", file.display()))?;
    if cfg.get("model_provider").and_then(toml::Value::as_str) == Some("9router") {
        cfg.remove("model");
        cfg.remove("model_provider");
    }
    if let Some(toml::Value::Table(providers)) = cfg.get_mut("model_providers") {
        providers.remove("9router");
    }
    if let Some(toml::Value::Table(agents)) = cfg.get_mut("agents") {
        agents.remove("default_subagent_model");
        agents.remove("subagent");
    }
    for key in ["model_providers", "agents"] {
        let empty = cfg
            .get(key)
            .and_then(toml::Value::as_table)
            .is_some_and(|t| t.is_empty());
        if empty {
            cfg.remove(key);
        }
    }
    let text = toml::to_string(&toml::Value::Table(cfg)).map_err(|e| e.to_string())?;
    rewrite_file(&file, &text)?;
    Ok(vec![file])
}
fn reset_opencode() -> Result<Vec<PathBuf>, String> {
    let file = opencode_path();
    let Some(mut cfg) = read_json(&file)? else {
        return Ok(Vec::new());
    };
    if let Some(providers) = cfg.get_mut("provider").and_then(Value::as_object_mut) {
        providers.remove("9router");
    }
    if cfg
        .get("model")
        .and_then(Value::as_str)
        .is_some_and(|m| m.starts_with("9router/"))
    {
        cfg.as_object_mut().expect("object").remove("model");
    }
    let remove_explorer = cfg
        .get("agent")
        .and_then(|a| a.get("explorer"))
        .and_then(|e| e.get("model"))
        .and_then(Value::as_str)
        .is_some_and(|m| m.starts_with("9router/"));
    if remove_explorer {
        if let Some(agent) = cfg.get_mut("agent").and_then(Value::as_object_mut) {
            agent.remove("explorer");
            if agent.is_empty() {
                cfg.as_object_mut().expect("object").remove("agent");
            }
        }
    }
    rewrite_file(
        &file,
        &serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?,
    )?;
    Ok(vec![file])
}
fn reset_droid() -> Result<Vec<PathBuf>, String> {
    let file = droid_path();
    let Some(mut cfg) = read_json(&file)? else {
        return Ok(Vec::new());
    };
    if let Some(models) = cfg.get("customModels").and_then(Value::as_array) {
        let kept: Vec<Value> = models.iter().filter(|m| !is_droid_9r(m)).cloned().collect();
        let obj = cfg.as_object_mut().expect("object");
        if kept.is_empty() {
            obj.remove("customModels");
        } else {
            obj.insert("customModels".into(), Value::Array(kept));
        }
    }
    rewrite_file(
        &file,
        &serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?,
    )?;
    Ok(vec![file])
}
fn reset_crush() -> Result<Vec<PathBuf>, String> {
    let file = crush_path();
    let Some(mut cfg) = read_json(&file)? else {
        return Ok(Vec::new());
    };
    if cfg
        .get("providers")
        .and_then(|p| p.get("9router"))
        .is_none()
    {
        return Ok(Vec::new());
    }
    if let Some(providers) = cfg.get_mut("providers").and_then(Value::as_object_mut) {
        providers.remove("9router");
        if providers.is_empty() {
            cfg.as_object_mut().expect("object").remove("providers");
        }
    }
    rewrite_file(
        &file,
        &serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?,
    )?;
    Ok(vec![file])
}
fn reset_kilo() -> Result<Vec<PathBuf>, String> {
    let file = kilo_path();
    let Some(mut auth) = read_json(&file)? else {
        return Ok(Vec::new());
    };
    if let Some(obj) = auth.as_object_mut() {
        obj.remove("openai-compatible");
        obj.remove("9router");
    }
    rewrite_file(
        &file,
        &serde_json::to_string_pretty(&auth).map_err(|e| e.to_string())?,
    )?;
    Ok(vec![file])
}
fn reset_cline() -> Result<Vec<PathBuf>, String> {
    let state_file = cline_state_path();
    let Some(mut state) = read_json(&state_file)? else {
        return Ok(Vec::new());
    };
    if state.get("actModeApiProvider").and_then(Value::as_str) == Some("openai") {
        let obj = state.as_object_mut().expect("object");
        obj.remove("openAiBaseUrl");
        obj.remove("openAiModelId");
        obj.remove("planModeOpenAiModelId");
        obj.insert("actModeApiProvider".into(), json!("cline"));
        obj.insert("planModeApiProvider".into(), json!("cline"));
    }
    rewrite_file(
        &state_file,
        &serde_json::to_string_pretty(&state).map_err(|e| e.to_string())?,
    )?;
    let mut touched = vec![state_file];
    let secrets_file = cline_secrets_path();
    if let Some(mut secrets) = read_json(&secrets_file)? {
        if let Some(obj) = secrets.as_object_mut() {
            obj.remove("openAiApiKey");
        }
        rewrite_file(
            &secrets_file,
            &serde_json::to_string_pretty(&secrets).map_err(|e| e.to_string())?,
        )?;
        touched.push(secrets_file);
    }
    Ok(touched)
}
fn reset_pi() -> Result<Vec<PathBuf>, String> {
    let file = pi_path();
    let Some(mut cfg) = read_json(&file)? else {
        return Ok(Vec::new());
    };
    if cfg
        .get("providers")
        .and_then(|p| p.get("9router"))
        .is_none()
    {
        return Ok(Vec::new());
    }
    if let Some(providers) = cfg.get_mut("providers").and_then(Value::as_object_mut) {
        providers.remove("9router");
        if providers.is_empty() {
            cfg.as_object_mut().expect("object").remove("providers");
        }
    }
    rewrite_file(
        &file,
        &serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?,
    )?;
    Ok(vec![file])
}
fn reset_omp() -> Result<Vec<PathBuf>, String> {
    let file = omp_path();
    let Some(mut cfg) = read_yaml_mapping(&file)? else {
        return Ok(Vec::new());
    };
    let providers_key = yv("providers");
    let has = cfg
        .get(&providers_key)
        .and_then(|p| {
            if let yaml_serde::Value::Mapping(m) = p {
                m.get(&yv("9router"))
            } else {
                None
            }
        })
        .is_some();
    if !has {
        return Ok(Vec::new());
    }
    if let Some(yaml_serde::Value::Mapping(providers)) = cfg.get_mut(&providers_key) {
        providers.remove(&yv("9router"));
    }
    let empty_providers = cfg
        .get(&providers_key)
        .and_then(|p| {
            if let yaml_serde::Value::Mapping(m) = p {
                Some(m.is_empty())
            } else {
                None
            }
        })
        .unwrap_or(false);
    if empty_providers {
        cfg.remove(&providers_key);
    }
    let text = if cfg.is_empty() {
        String::new()
    } else {
        yaml_serde::to_string(&yaml_serde::Value::Mapping(cfg)).map_err(|e| e.to_string())?
    };
    rewrite_file(&file, &text)?;
    Ok(vec![file])
}

pub fn reset_tool(id: &str) -> Result<Vec<PathBuf>, String> {
    match id {
        "claude" => reset_claude(),
        "codex" => reset_codex(),
        "opencode" => reset_opencode(),
        "droid" => reset_droid(),
        "crush" => reset_crush(),
        "kilo" => reset_kilo(),
        "cline" => reset_cline(),
        "pi" => reset_pi(),
        "omp" => reset_omp(),
        _ => Err(format!("Unknown tool \"{id}\"")),
    }
}

fn str_opt(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn show_claude() -> Result<ShowResult, String> {
    let env = read_json_or_empty(&claude_path())?
        .get("env")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let mut models = Vec::new();
    if let Some(model) = get_str(&env, "ANTHROPIC_MODEL") {
        models.push(("main".into(), model.into()));
    }
    for spec in CLAUDE_MODELS {
        if let Some(model) = get_str(&env, spec.env_key) {
            models.push((spec.flag.into(), model.into()));
        }
    }
    Ok(ShowResult::new(
        get_str(&env, "ANTHROPIC_BASE_URL").map(ToOwned::to_owned),
        get_str(&env, "ANTHROPIC_AUTH_TOKEN").map(ToOwned::to_owned),
        models,
    ))
}
fn show_codex() -> Result<ShowResult, String> {
    let file = codex_path();
    let Some(text) = read_text(&file)? else {
        return Ok(ShowResult::default());
    };
    let cfg: toml::Table =
        toml::from_str(&text).map_err(|e| format!("Cannot parse {}: {e}", file.display()))?;
    fn tget<'a>(table: &'a toml::Table, key: &str) -> Option<&'a str> {
        table
            .get(key)
            .and_then(toml::Value::as_str)
            .filter(|s| !s.is_empty())
    }
    let provider = cfg
        .get("model_providers")
        .and_then(toml::Value::as_table)
        .and_then(|p| p.get("9router"))
        .and_then(toml::Value::as_table);
    let auth = provider
        .and_then(|p| p.get("http_headers"))
        .and_then(toml::Value::as_table)
        .and_then(|h| tget(h, "Authorization"));
    let api_key = auth.map(|s| {
        let trimmed = s.trim_start();
        if trimmed
            .get(..6)
            .is_some_and(|p| p.eq_ignore_ascii_case("bearer"))
        {
            trimmed[6..].trim_start().to_string()
        } else {
            s.to_string()
        }
    });
    let mut models = Vec::new();
    if let Some(model) = tget(&cfg, "model") {
        models.push(("main".into(), model.into()));
    }
    if let Some(model) = cfg
        .get("agents")
        .and_then(toml::Value::as_table)
        .and_then(|a| tget(a, "default_subagent_model"))
    {
        models.push(("subagent".into(), model.into()));
    }
    let mut result = ShowResult::new(
        provider
            .and_then(|p| tget(p, "base_url"))
            .map(ToOwned::to_owned),
        api_key,
        models,
    );
    result.active = Some(tget(&cfg, "model_provider") == Some("9router"));
    Ok(result)
}
fn show_opencode() -> Result<ShowResult, String> {
    let cfg = read_json_or_empty(&opencode_path())?;
    let provider = cfg.get("provider").and_then(|p| p.get("9router"));
    let mut models = Vec::new();
    if let Some(model) = get_str(&cfg, "model") {
        models.push(("main".into(), model.into()));
    }
    if let Some(model) = cfg
        .get("agent")
        .and_then(|a| a.get("explorer"))
        .and_then(|e| e.get("model"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        models.push(("explorer".into(), model.into()));
    }
    let listed: Vec<String> = provider
        .and_then(|p| p.get("models"))
        .and_then(Value::as_object)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    if !listed.is_empty() {
        models.push(("available".into(), listed.join(", ")));
    }
    let mut result = ShowResult::new(
        provider
            .and_then(|p| p.get("options"))
            .and_then(|o| get_str(o, "baseURL"))
            .map(ToOwned::to_owned),
        provider
            .and_then(|p| p.get("options"))
            .and_then(|o| get_str(o, "apiKey"))
            .map(ToOwned::to_owned),
        models,
    );
    result.active = Some(get_str(&cfg, "model").is_some_and(|m| m.starts_with("9router/")));
    Ok(result)
}
fn show_droid() -> Result<ShowResult, String> {
    let ours: Vec<Value> = read_json_or_empty(&droid_path())?
        .get("customModels")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter(|m| is_droid_9r(m)).cloned().collect())
        .unwrap_or_default();
    let mut models = Vec::new();
    if let Some(first) = ours.first() {
        if let Some(model) = get_str(first, "model") {
            models.push(("main".into(), model.into()));
        }
        if ours.len() > 1 {
            let available: Vec<String> = ours
                .iter()
                .filter_map(|m| get_str(m, "model"))
                .map(ToOwned::to_owned)
                .collect();
            models.push(("available".into(), available.join(", ")));
        }
    }
    Ok(ShowResult::new(
        ours.first()
            .and_then(|m| get_str(m, "baseUrl"))
            .map(ToOwned::to_owned),
        ours.first()
            .and_then(|m| get_str(m, "apiKey"))
            .map(ToOwned::to_owned),
        models,
    ))
}
fn show_crush() -> Result<ShowResult, String> {
    let cfg = read_json_or_empty(&crush_path())?;
    let provider = cfg
        .get("providers")
        .and_then(|p| p.get("9router"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    let ids = provider
        .get("models")
        .map(get_models_str)
        .unwrap_or_default();
    let models = ids
        .first()
        .map(|id| vec![("main".to_string(), id.clone())])
        .unwrap_or_default();
    Ok(ShowResult::new(
        get_str(&provider, "base_url").map(ToOwned::to_owned),
        get_str(&provider, "api_key").map(ToOwned::to_owned),
        models,
    ))
}
fn show_kilo() -> Result<ShowResult, String> {
    let cfg = read_json_or_empty(&kilo_path())?;
    let item = cfg
        .get("openai-compatible")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let models = get_str(&item, "model")
        .map(|m| vec![("main".to_string(), m.to_string())])
        .unwrap_or_default();
    Ok(ShowResult::new(
        get_str(&item, "baseUrl").map(ToOwned::to_owned),
        get_str(&item, "apiKey").map(ToOwned::to_owned),
        models,
    ))
}
fn show_cline() -> Result<ShowResult, String> {
    let state = read_json_or_empty(&cline_state_path())?;
    let mut models = Vec::new();
    if let Some(model) = get_str(&state, "openAiModelId") {
        models.push(("act".into(), model.into()));
    }
    if let Some(model) = get_str(&state, "planModeOpenAiModelId") {
        models.push(("plan".into(), model.into()));
    }
    let secrets = read_json_or_empty(&cline_secrets_path())?;
    let mut result = ShowResult::new(
        get_str(&state, "openAiBaseUrl").map(ToOwned::to_owned),
        secrets
            .get("openAiApiKey")
            .cloned()
            .map(|v| str_opt(&v))
            .unwrap_or(None),
        models,
    );
    result.active = Some(state.get("actModeApiProvider").and_then(Value::as_str) == Some("openai"));
    Ok(result)
}
fn show_pi() -> Result<ShowResult, String> {
    let cfg = read_json_or_empty(&pi_path())?;
    let provider = cfg
        .get("providers")
        .and_then(|p| p.get("9router"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    let ids = provider
        .get("models")
        .map(get_models_str)
        .unwrap_or_default();
    let mut models = Vec::new();
    if let Some(first) = ids.first() {
        models.push(("main".into(), first.clone()));
    }
    if ids.len() > 1 {
        models.push(("available".into(), ids.join(", ")));
    }
    Ok(ShowResult::new(
        get_str(&provider, "baseUrl").map(ToOwned::to_owned),
        get_str(&provider, "apiKey").map(ToOwned::to_owned),
        models,
    ))
}
fn show_omp() -> Result<ShowResult, String> {
    let cfg = read_yaml_mapping(&omp_path())?.unwrap_or_default();
    let provider = cfg.get(&yv("providers")).and_then(|p| {
        if let yaml_serde::Value::Mapping(m) = p {
            m.get(&yv("9router"))
        } else {
            None
        }
    });
    let get = |key: &str| {
        provider
            .and_then(|p| {
                if let yaml_serde::Value::Mapping(m) = p {
                    m.get(&yv(key))
                } else {
                    None
                }
            })
            .and_then(|v| {
                if let yaml_serde::Value::String(s) = v {
                    Some(s.clone())
                } else {
                    None
                }
            })
    };
    let discovery = provider.and_then(|p| {
        if let yaml_serde::Value::Mapping(m) = p {
            m.get(&yv("discovery"))
        } else {
            None
        }
    });
    let is_proxy = discovery
        .and_then(|d| {
            if let yaml_serde::Value::Mapping(m) = d {
                m.get(&yv("type"))
            } else {
                None
            }
        })
        .and_then(|v| {
            if let yaml_serde::Value::String(s) = v {
                Some(s.as_str() == "proxy")
            } else {
                None
            }
        })
        .unwrap_or(false);
    let models = if is_proxy {
        vec![(
            "main".to_string(),
            "(all server models, via discovery)".to_string(),
        )]
    } else {
        Vec::new()
    };
    Ok(ShowResult::new(get("baseUrl"), get("apiKey"), models))
}

pub fn show_tool(id: &str) -> Result<ShowResult, String> {
    match id {
        "claude" => show_claude(),
        "codex" => show_codex(),
        "opencode" => show_opencode(),
        "droid" => show_droid(),
        "crush" => show_crush(),
        "kilo" => show_kilo(),
        "cline" => show_cline(),
        "pi" => show_pi(),
        "omp" => show_omp(),
        _ => Err(format!("Unknown tool \"{id}\"")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_aliases_all_and_dedupes() {
        assert_eq!(
            resolve_tools(&["claude-code".into(), "CLAUDE".into()]).unwrap(),
            vec!["claude"]
        );
        assert_eq!(resolve_tools(&["all".into()]).unwrap().len(), 9);
        assert_eq!(
            resolve_tools(&["factory".into(), "kilocode".into()]).unwrap(),
            vec!["droid", "kilo"]
        );
        assert!(resolve_tools(&["nope".into()]).is_err());
    }

    #[test]
    fn strips_trailing_commas_outside_strings() {
        assert_eq!(strip_trailing_commas("{\"a\":\"x,}\",}"), "{\"a\":\"x,}\"}");
        assert_eq!(strip_trailing_commas("[1,]"), "[1]");
    }

    #[test]
    fn server_models_follow_upstream_rules() {
        let codex = json!({"config": "model = \"m\"\nmodel_provider = \"9router\"\n"});
        assert_eq!(server_model("codex", &codex).as_deref(), Some("m"));
        let opencode = json!({"config": {"model": "9router/oc/m"}});
        assert_eq!(server_model("opencode", &opencode).as_deref(), Some("oc/m"));
        let droid =
            json!({"settings": {"customModels": [{"id": "custom:9Router-0", "model": "d"}]}});
        assert_eq!(server_model("droid", &droid).as_deref(), Some("d"));
        let crush = json!({"config": {"providers": {"9router": {"models": [{"id": "c"}]}}}});
        assert_eq!(server_model("crush", &crush).as_deref(), Some("c"));
        let cline = json!({"settings": {"actModeApiProvider": "openai", "openAiModelId": "cl"}});
        assert_eq!(server_model("cline", &cline).as_deref(), Some("cl"));
        let pi = json!({"config": {"providers": {"9router": {"models": ["p"]}}}});
        assert_eq!(server_model("pi", &pi).as_deref(), Some("p"));
        assert!(tool_by_id("omp").is_some_and(|t| !t.needs_model));
    }
}
