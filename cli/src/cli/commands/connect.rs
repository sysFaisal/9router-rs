//! Port dari 9router `cli/src/cli/commands/connect.js` v0.5.123.
//!
//! Deviasi yang disengaja: prompt interaktif Enquirer diganti baca stdin
//! sederhana (tanpa crate baru). Password dibaca satu baris, tidak pernah
//! dicetak atau di-log. Di terminal Unix echo dimatikan lewat `stty` bila
//! tersedia. Endpoint yang dipakai hanya endpoint nyata main9:
//! `/api/auth/login`, `/api/keys`, `/api/cli-tools/<tool>-settings`, `/v1/models`.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

use reqwest::header::{HeaderMap, ACCEPT, AUTHORIZATION, COOKIE, SET_COOKIE};
use reqwest::{Client, Method};
use serde_json::{json, Value};
use url::Url;

use super::connect_tools::{
    apply_tool, reset_tool, resolve_tools, server_model, tool_paths, CLAUDE_MODELS, TOOL_IDS,
    TOOL_INFOS,
};

pub fn module_name() -> &'static str {
    "cli/src/cli/commands/connect.js"
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConnectArgs {
    pub url: Option<String>,
    pub tools: Option<Vec<String>>,
    pub password: Option<String>,
    pub key_name: String,
    pub api_key: Option<String>,
    pub model: Option<String>,
    pub models: BTreeMap<String, String>,
    pub save: bool,
    pub print_env: bool,
    pub reset: bool,
    pub help: bool,
}

#[derive(Debug)]
enum ConnectError {
    Message(String),
    Cancelled,
}

impl From<String> for ConnectError {
    fn from(value: String) -> Self {
        ConnectError::Message(value)
    }
}
impl From<&str> for ConnectError {
    fn from(value: &str) -> Self {
        ConnectError::Message(value.to_string())
    }
}
type Result<T> = std::result::Result<T, ConnectError>;

fn help_text() -> String {
    format!(
        "\nUsage: 9router-rs connect <server-url> [options]\n\nConfigure CLI tools on THIS machine to use a remote 9router-rs server.\nNo local server is started. Run without installing:\n\n  npx 9router-rs connect http://<server-host>:20228\n  npx 9router-rs connect http://<server-host>:20228 --tools claude,codex,opencode\n\nOptions:\n  --tools <list>         Comma-separated tools to configure (prompted if omitted\n                         in a terminal; default: claude). Supported:\n                         {}, all\n  --password <pw>        Dashboard password (or env NINE_ROUTER_PASSWORD;\n                         prompted if omitted — preferred, keeps it out of shell history)\n  --save                 After a successful login, save the password for this server\n                         to ~/.9router-rs/connect.env (plain text, mode 600) so later\n                         runs skip the prompt. Delete that file to forget it.\n  --key-name <name>      API key name to reuse/create (default: cli-<hostname>)\n  --api-key <key>        Use this API key, skip login + key lookup\n  --model <model>        Model for all non-Claude tools (default: each tool's own\n                         model on the server, else the server's OpenCode model;\n                         omp needs none — it discovers every server model)\n  --fable|--opus|--sonnet|--haiku <model>\n                         Override a Claude Code tier (default: the server's value)\n  --print-env            Also print OpenAI-compatible env vars for other CLIs\n  --reset                Remove 9router settings from the selected tools and exit\n  -h, --help             Show this help\n\nModels come from the server's own CLI-tools config (set on its dashboard).\nNothing is hardcoded: a Claude tier the server leaves unset is left unset,\nand a non-Claude tool with no model anywhere is skipped. Flags override:\n\n  npx 9router-rs connect http://<server-host>:20228 --tools claude --sonnet cc/claude-sonnet-5-5\n  npx 9router-rs connect http://<server-host>:20228 --tools codex,opencode --model ocg/deepseek-flash\n",
        TOOL_IDS.join(", ")
    )
}

fn hostname() -> String {
    std::env::var("HOSTNAME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            std::env::var("COMPUTERNAME")
                .ok()
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or_default()
}

pub fn parse_args(argv: &[String]) -> std::result::Result<ConnectArgs, String> {
    let mut opts = ConnectArgs {
        password: std::env::var("NINE_ROUTER_PASSWORD")
            .ok()
            .filter(|s| !s.is_empty()),
        key_name: format!("cli-{}", hostname()).chars().take(64).collect(),
        ..Default::default()
    };
    let mut i = 0;
    while i < argv.len() {
        let a = argv[i].clone();
        let next = |i: &mut usize| -> std::result::Result<String, String> {
            let value = argv
                .get(*i + 1)
                .cloned()
                .ok_or_else(|| format!("Missing value for {a}"))?;
            *i += 1;
            Ok(value)
        };
        match a.as_str() {
            "--password" => opts.password = Some(next(&mut i)?),
            "--key-name" => opts.key_name = next(&mut i)?,
            "--api-key" => opts.api_key = Some(next(&mut i)?),
            "--tools" => opts.tools = Some(next(&mut i)?.split(',').map(str::to_string).collect()),
            "--model" => opts.model = Some(next(&mut i)?),
            "--save" => opts.save = true,
            "--print-env" => opts.print_env = true,
            "--reset" => opts.reset = true,
            "-h" | "--help" => opts.help = true,
            _ if a.starts_with("--")
                && CLAUDE_MODELS.iter().any(|m| a == format!("--{}", m.flag)) =>
            {
                let flag = a[2..].to_string();
                let value = next(&mut i)?;
                opts.models.insert(flag, value);
            }
            _ if !a.starts_with('-') && opts.url.is_none() => opts.url = Some(a),
            _ => return Err(format!("Unknown option: {a}")),
        }
        i += 1;
    }
    Ok(opts)
}

pub fn normalize_server_url(input: &str) -> std::result::Result<String, String> {
    let trimmed = input.trim();
    let lower = trimmed.to_ascii_lowercase();
    let raw = if lower.starts_with("http://") || lower.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    let url = Url::parse(&raw).map_err(|e| format!("Invalid server URL \"{input}\": {e}"))?;
    Ok(url.origin().ascii_serialization())
}

pub fn mask_key(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() < 12 {
        return "****".to_string();
    }
    let head: String = chars.iter().take(6).collect();
    let tail: String = chars.iter().skip(chars.len() - 4).collect();
    format!("{head}…{tail}")
}

pub fn saved_env_path() -> PathBuf {
    if let Some(dir) = std::env::var("DATA_DIR").ok().filter(|s| !s.trim().is_empty()) {
        return PathBuf::from(dir).join("connect.env");
    }
    let base = if cfg!(windows) {
        std::env::var("APPDATA")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                crate::home_dir()
                    .join("AppData")
                    .join("Roaming")
                    .join("9router-rs")
            })
    } else {
        crate::home_dir().join(".9router-rs")
    };
    base.join("connect.env")
}

fn parse_saved_password_text(text: &str, server: &str) -> Option<String> {
    let mut saved_server: Option<String> = None;
    let mut saved_password: Option<String> = None;
    for line in text.lines() {
        let Some((key, raw_value)) = line.split_once('=') else {
            continue;
        };
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_uppercase() || c == '_') {
            continue;
        }
        let value =
            serde_json::from_str::<String>(raw_value).unwrap_or_else(|_| raw_value.to_string());
        match key {
            "NINE_ROUTER_SERVER" => saved_server = Some(value),
            "NINE_ROUTER_PASSWORD" => saved_password = Some(value),
            _ => {}
        }
    }
    if saved_server.as_deref() == Some(server) {
        saved_password.filter(|s| !s.is_empty())
    } else {
        None
    }
}

pub fn load_saved_password(server: &str) -> Option<String> {
    let text = fs::read_to_string(saved_env_path()).ok()?;
    parse_saved_password_text(&text, server)
}

fn save_password(server: &str, password: &str) -> Result<PathBuf> {
    let file = saved_env_path();
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let body = format!(
        "NINE_ROUTER_SERVER={}\nNINE_ROUTER_PASSWORD={}\n",
        serde_json::to_string(server).map_err(|e| e.to_string())?,
        serde_json::to_string(password).map_err(|e| e.to_string())?
    );
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut handle = options.open(&file).map_err(|e| e.to_string())?;
    handle
        .write_all(body.as_bytes())
        .map_err(|e| e.to_string())?;
    set_secret_mode(&file);
    Ok(file)
}

fn set_secret_mode(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

#[cfg(unix)]
fn set_stty_echo(enabled: bool) {
    let _ = std::process::Command::new("stty")
        .arg(if enabled { "echo" } else { "-echo" })
        .stdin(std::process::Stdio::inherit())
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .status();
}

fn read_line_from_stdin() -> Result<Option<String>> {
    let stdin = io::stdin();
    let mut line = String::new();
    let count = stdin
        .lock()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    if count == 0 {
        return Ok(None);
    }
    while line.ends_with('\n') || line.ends_with('\r') {
        line.pop();
    }
    Ok(Some(line))
}

async fn prompt_password() -> Result<String> {
    let is_tty = io::stdin().is_terminal();
    eprint!("9router-rs dashboard password: ");
    let _ = io::stderr().flush();
    #[cfg(unix)]
    if is_tty {
        set_stty_echo(false);
    }
    let read = read_line_from_stdin();
    #[cfg(unix)]
    if is_tty {
        set_stty_echo(true);
        eprintln!();
    }
    match read? {
        Some(password) => Ok(password),
        None if is_tty => Err(ConnectError::Cancelled),
        None => Err(ConnectError::Message(
            "Password required: pass --password or set NINE_ROUTER_PASSWORD".into(),
        )),
    }
}

fn prompt_tools_terminal() -> Result<Vec<String>> {
    println!("Select CLI tools to configure (comma-separated ids or numbers, empty = claude):");
    for (index, info) in TOOL_INFOS.iter().enumerate() {
        let hint = tool_paths(info.id)
            .first()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        println!("  {}. {} — {} ({hint})", index + 1, info.id, info.name);
    }
    print!("Tools: ");
    let _ = io::stdout().flush();
    let Some(line) = read_line_from_stdin()? else {
        return Err(ConnectError::Cancelled);
    };
    if line.trim().is_empty() {
        return resolve_tools(&["claude".to_string()]).map_err(ConnectError::Message);
    }
    let mut names = Vec::new();
    for token in line
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
    {
        if let Ok(number) = token.parse::<usize>() {
            if (1..=TOOL_IDS.len()).contains(&number) {
                names.push(TOOL_IDS[number - 1].to_string());
            } else {
                names.push(token.to_string());
            }
        } else {
            names.push(token.to_string());
        }
    }
    resolve_tools(&names).map_err(ConnectError::Message)
}

struct ApiResponse {
    status: u16,
    headers: HeaderMap,
    data: Value,
}

fn strip_control_chars(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

async fn request(
    client: &Client,
    url: &str,
    method: Method,
    body: Option<Value>,
    cookie: Option<&str>,
    api_key: Option<&str>,
) -> Result<ApiResponse> {
    let mut builder = client
        .request(method, url)
        .header(ACCEPT, "application/json");
    if body.is_some() {
        builder = builder.header(reqwest::header::CONTENT_TYPE, "application/json");
    }
    if let Some(cookie) = cookie {
        builder = builder.header(COOKIE, cookie);
    }
    if let Some(api_key) = api_key {
        builder = builder.header(AUTHORIZATION, format!("Bearer {api_key}"));
    }
    if let Some(body) = body {
        builder = builder.json(&body);
    }
    let response = builder.send().await.map_err(|e| {
        let origin = Url::parse(url)
            .map(|u| u.origin().ascii_serialization())
            .unwrap_or_else(|_| url.to_string());
        ConnectError::Message(format!("Cannot reach {origin}: {e}"))
    })?;
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    let text = response.text().await.unwrap_or_default();
    let mut data: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if let Some(error_value) = data.get_mut("error") {
        if let Some(error_text) = error_value.as_str().map(ToOwned::to_owned) {
            *error_value = json!(strip_control_chars(&error_text));
        }
    }
    Ok(ApiResponse {
        status,
        headers,
        data,
    })
}

fn auth_token_value(cookie: &str) -> Option<String> {
    let mut from = 0;
    while let Some(relative) = cookie[from..].find("auth_token=") {
        let start = from + relative;
        let boundary_ok = start == 0
            || cookie[..start].ends_with(", ")
            || cookie.as_bytes()[start - 1] == b','
            || cookie.as_bytes()[start - 1] == b' ';
        if boundary_ok {
            let after = &cookie[start + "auth_token=".len()..];
            let value = after.split([';', ',']).next().unwrap_or("");
            if !value.is_empty() && !value.chars().any(char::is_whitespace) {
                return Some(value.to_string());
            }
        }
        from = start + "auth_token=".len();
    }
    None
}

pub fn extract_auth_cookie(headers: &HeaderMap) -> Option<String> {
    for value in headers.get_all(SET_COOKIE) {
        if let Ok(text) = value.to_str() {
            if let Some(token) = auth_token_value(text) {
                return Some(format!("auth_token={token}"));
            }
        }
    }
    None
}

async fn login(client: &Client, server: &str, password: &str) -> Result<String> {
    let res = request(
        client,
        &format!("{server}/api/auth/login"),
        Method::POST,
        Some(json!({"password": password})),
        None,
        None,
    )
    .await?;
    if res.status == 200 && res.data.get("success").and_then(Value::as_bool) == Some(true) {
        return extract_auth_cookie(&res.headers).ok_or_else(|| {
            ConnectError::Message("Login succeeded but server returned no session cookie".into())
        });
    }
    let message = res
        .data
        .get("error")
        .and_then(Value::as_str)
        .unwrap_or("unknown error");
    Err(ConnectError::Message(format!(
        "Login failed ({}): {message}",
        res.status
    )))
}

async fn get_or_create_api_key(
    client: &Client,
    server: &str,
    cookie: &str,
    key_name: &str,
) -> Result<(String, bool)> {
    let list = request(
        client,
        &format!("{server}/api/keys"),
        Method::GET,
        None,
        Some(cookie),
        None,
    )
    .await?;
    if list.status == 401 {
        return Err(ConnectError::Message(
            "Unauthorized listing API keys — wrong password or session rejected".into(),
        ));
    }
    if list.status != 200 {
        let message = list.data.get("error").and_then(Value::as_str).unwrap_or("");
        return Err(ConnectError::Message(format!(
            "Failed to list API keys ({}): {message}",
            list.status
        )));
    }
    let keys = list
        .data
        .get("keys")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for key in keys
        .iter()
        .filter(|k| k.get("isActive") != Some(&Value::Bool(false)))
    {
        if key.get("name").and_then(Value::as_str) == Some(key_name) {
            let value = key.get("key").and_then(Value::as_str).ok_or_else(|| {
                ConnectError::Message("Existing API key returned no key value".into())
            })?;
            return Ok((value.to_string(), false));
        }
    }
    let created = request(
        client,
        &format!("{server}/api/keys"),
        Method::POST,
        Some(json!({"name": key_name})),
        Some(cookie),
        None,
    )
    .await?;
    match created.data.get("key").and_then(Value::as_str) {
        Some(key) if created.status == 201 => Ok((key.to_string(), true)),
        _ => {
            let message = created
                .data
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("");
            Err(ConnectError::Message(format!(
                "Failed to create API key ({}): {message}",
                created.status
            )))
        }
    }
}

#[derive(Default)]
struct ServerModels {
    claude: BTreeMap<String, String>,
    by_tool: BTreeMap<String, String>,
    shared: Option<String>,
}

fn tool_info(id: &str) -> Option<&'static super::connect_tools::ToolInfo> {
    TOOL_INFOS.iter().find(|t| t.id == id)
}
fn needs_model(id: &str) -> bool {
    tool_info(id).is_some_and(|t| t.id != "claude" && t.needs_model)
}

async fn get_server_json(
    client: &Client,
    server: &str,
    cookie: &str,
    route: &str,
) -> Option<Value> {
    match request(
        client,
        &format!("{server}/api/cli-tools/{route}"),
        Method::GET,
        None,
        Some(cookie),
        None,
    )
    .await
    {
        Ok(res) if res.status == 200 => Some(res.data),
        _ => None,
    }
}

async fn fetch_server_models(
    client: &Client,
    server: &str,
    cookie: Option<&str>,
    tools: &[String],
) -> ServerModels {
    let mut out = ServerModels::default();
    let Some(cookie) = cookie else { return out };
    if tools.iter().any(|id| id == "claude") {
        if let Some(data) = get_server_json(client, server, cookie, "claude-settings").await {
            if let Some(env) = data.get("settings").and_then(|s| s.get("env")) {
                for spec in CLAUDE_MODELS {
                    if let Some(model) = env
                        .get(spec.env_key)
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        out.claude.insert(spec.flag.to_string(), model.to_string());
                    }
                }
            }
        }
    }
    let mut wanted: Vec<String> = tools
        .iter()
        .filter(|id| tool_info(id).and_then(|t| t.route).is_some())
        .cloned()
        .collect();
    if !wanted.iter().any(|id| id == "opencode") && tools.iter().any(|id| needs_model(id)) {
        wanted.push("opencode".to_string());
    }
    for id in wanted {
        let Some(route) = tool_info(&id).and_then(|t| t.route) else {
            continue;
        };
        let Some(data) = get_server_json(client, server, cookie, route).await else {
            continue;
        };
        if let Some(model) = server_model(&id, &data) {
            out.by_tool.insert(id, model);
        }
    }
    out.shared = out.by_tool.get("opencode").cloned();
    out
}

async fn list_models(
    client: &Client,
    server: &str,
    api_key: &str,
) -> Result<Option<HashSet<String>>> {
    let res = request(
        client,
        &format!("{server}/v1/models"),
        Method::GET,
        None,
        None,
        Some(api_key),
    )
    .await?;
    if res.status == 401 {
        return Err(ConnectError::Message(
            "API key rejected by server (/v1/models returned 401)".into(),
        ));
    }
    if res.status != 200 {
        return Ok(None);
    }
    let ids = res
        .data
        .get("data")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|m| m.get("id").and_then(Value::as_str))
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Ok(Some(ids))
}

fn warn_missing(available: &Option<HashSet<String>>, label: &str, model: &str, flag: &str) {
    if let Some(set) = available {
        let id = model.strip_suffix("[1m]").unwrap_or(model);
        if !set.contains(id) {
            println!("\u{1b}[33m⚠ {label}: \"{model}\" not listed by server — override with {flag} <model>\u{1b}[0m");
        }
    }
}

async fn select_tools(opts: &ConnectArgs) -> Result<Vec<String>> {
    if let Some(tools) = &opts.tools {
        return resolve_tools(tools).map_err(ConnectError::Message);
    }
    if io::stdin().is_terminal() {
        prompt_tools_terminal()
    } else {
        resolve_tools(&["claude".to_string()]).map_err(ConnectError::Message)
    }
}

async fn run_inner(argv: &[String]) -> Result<i32> {
    let opts = parse_args(argv).map_err(ConnectError::Message)?;
    if opts.help {
        print!("{}", help_text());
        return Ok(0);
    }
    if !opts.reset && opts.url.is_none() {
        print!("{}", help_text());
        return Ok(1);
    }
    let tools = select_tools(&opts).await?;

    if opts.reset {
        let mut failed = 0;
        for id in &tools {
            let name = tool_info(id).map(|t| t.name).unwrap_or(id);
            match reset_tool(id) {
                Ok(files) => {
                    let list: Vec<String> = files.iter().map(|p| p.display().to_string()).collect();
                    if list.is_empty() {
                        println!("• {name}: nothing to reset");
                    } else {
                        println!("✅ {name}: removed 9router settings ({})", list.join(", "));
                    }
                }
                Err(e) => {
                    failed += 1;
                    println!("❌ {name}: {e}");
                }
            }
        }
        return Ok(if failed > 0 { 1 } else { 0 });
    }

    let server = normalize_server_url(opts.url.as_deref().unwrap_or_default())
        .map_err(ConnectError::Message)?;
    let is_remote_http = server.starts_with("http://")
        && !server.starts_with("http://localhost")
        && !server.starts_with("http://127.0.0.1")
        && !server.starts_with("http://[::1]");
    // Pertahankan pemeriksaan upstream: host lokal tepat (localhost/127.0.0.1/[::1] diikuti ':' atau akhir).
    let local_http = ["http://localhost", "http://127.0.0.1", "http://[::1]"]
        .iter()
        .any(|prefix| {
            server
                .strip_prefix(prefix)
                .is_none_or(|rest| rest.is_empty() || rest.starts_with(':'))
        });
    if is_remote_http && !local_http {
        println!("\u{1b}[33m⚠ Plain HTTP: password and API key travel unencrypted. Use only on a trusted LAN/VPN.\u{1b}[0m");
    }

    let client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| ConnectError::Message(e.to_string()))?;
    let mut cookie: Option<String> = None;
    let api_key: String;
    if let Some(provided) = &opts.api_key {
        println!("• Using provided API key");
        api_key = provided.clone();
    } else {
        let saved = if opts.password.is_some() {
            None
        } else {
            load_saved_password(&server)
        };
        if saved.is_some() {
            println!("• Using saved password ({})", saved_env_path().display());
        }
        let password = match (&opts.password, &saved) {
            (Some(p), _) => p.clone(),
            (_, Some(p)) => p.clone(),
            _ => prompt_password().await?,
        };
        println!("• Logging in to {server}");
        cookie = Some(
            login(&client, &server, &password)
                .await
                .map_err(|e| match e {
                    ConnectError::Message(message) if saved.is_some() => {
                        ConnectError::Message(format!(
                            "{message} — saved password may be stale; delete {} or pass --password",
                            saved_env_path().display()
                        ))
                    }
                    other => other,
                })?,
        );
        if opts.save && saved.as_deref() != Some(password.as_str()) {
            let path = save_password(&server, &password)?;
            println!(
                "• Saved password to {} (plain text, mode 600)",
                path.display()
            );
        }
        let (key, created) = get_or_create_api_key(
            &client,
            &server,
            cookie.as_deref().unwrap_or_default(),
            &opts.key_name,
        )
        .await?;
        api_key = key;
        println!(
            "• {} API key \"{}\" ({})",
            if created { "Created" } else { "Reusing" },
            opts.key_name,
            mask_key(&api_key)
        );
    }

    let server_models = fetch_server_models(&client, &server, cookie.as_deref(), &tools).await;
    if cookie.is_none() {
        println!("• --api-key given: can't read the server's models (needs a dashboard login) — pass model flags");
    }
    let available = list_models(&client, &server, &api_key).await?;

    let mut claude_models: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut claude_unset: Vec<&str> = Vec::new();
    if tools.iter().any(|id| id == "claude") {
        for spec in CLAUDE_MODELS {
            let model = opts
                .models
                .get(spec.flag)
                .cloned()
                .or_else(|| server_models.claude.get(spec.flag).cloned());
            if let Some(model) = &model {
                warn_missing(
                    &available,
                    &format!("claude {}", spec.flag),
                    model,
                    &format!("--{}", spec.flag),
                );
            } else {
                claude_unset.push(spec.flag);
            }
            claude_models.insert(spec.env_key.to_string(), model);
        }
    }

    let mut tool_models: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut from_opencode: Vec<String> = Vec::new();
    for id in &tools {
        if !needs_model(id) {
            continue;
        }
        let own = server_models.by_tool.get(id).cloned();
        let model = opts
            .model
            .clone()
            .or_else(|| own.clone())
            .or_else(|| server_models.shared.clone());
        if opts.model.is_none() && own.is_none() && server_models.shared.is_some() {
            from_opencode.push(id.clone());
        }
        tool_models.insert(id.clone(), model);
    }
    let mut warned: HashSet<String> = HashSet::new();
    for id in &tools {
        if let Some(Some(model)) = tool_models.get(id) {
            if warned.insert(model.clone()) {
                warn_missing(&available, "model", model, "--model");
            }
        }
    }
    if !from_opencode.is_empty() {
        println!(
            "• {}: no own model on the server — using its OpenCode model",
            from_opencode.join(", ")
        );
    }

    let mut failed = 0;
    let mut skipped = 0;
    for id in &tools {
        let name = tool_info(id).map(|t| t.name).unwrap_or(id);
        if needs_model(id) && tool_models.get(id).is_none_or(|m| m.is_none()) {
            skipped += 1;
            println!(
                "⏭  {name}: no model configured on the server — skipped (pass --model <model>)"
            );
            continue;
        }
        let mut ctx = super::connect_tools::ToolContext::new(&server, &api_key);
        ctx.model = tool_models.get(id).cloned().unwrap_or(None);
        ctx.claude_models = claude_models.clone();
        match apply_tool(id, &ctx) {
            Ok(files) => {
                let list: Vec<String> = files.iter().map(|p| p.display().to_string()).collect();
                println!("✅ {name} → {}", list.join(", "));
            }
            Err(e) => {
                failed += 1;
                println!("❌ {name}: {e}");
            }
        }
    }

    println!("   Base URL: {server}/v1");
    if tools.iter().any(|id| id == "claude") {
        for spec in CLAUDE_MODELS {
            if let Some(Some(model)) = claude_models.get(spec.env_key) {
                println!("   {}={model}", spec.env_key);
            }
        }
        if !claude_unset.is_empty() {
            println!("   Claude {}: not set on the server — Claude Code's own default applies (or pass --{} <model>)", claude_unset.join(", "), claude_unset[0]);
        }
    }
    for id in &tools {
        if let Some(Some(model)) = tool_models.get(id) {
            println!("   {id} model: {model}");
        }
    }
    if tools.iter().any(|id| id == "omp") {
        println!("   omp models: every server model, listed under 9router in /model");
    }
    println!(
        "   Restart the tools to apply. Undo: 9router-rs connect --reset --tools {}",
        tools.join(",")
    );

    if opts.print_env {
        println!("\nOpenAI-compatible CLIs (codex, opencode, aider, …):");
        println!("   OPENAI_BASE_URL={server}/v1");
        println!("   OPENAI_API_KEY={api_key}");
    }
    Ok(if failed > 0 || skipped > 0 { 1 } else { 0 })
}

pub async fn run(argv: &[String]) -> i32 {
    match run_inner(argv).await {
        Ok(code) => code,
        Err(ConnectError::Cancelled) => {
            println!("Cancelled.");
            130
        }
        Err(ConnectError::Message(message)) => {
            eprintln!("❌ {message}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    #[test]
    fn parse_args_flags_and_positional() {
        let args = parse_args(&[
            "http://host:20228".into(),
            "--tools".into(),
            "claude,codex".into(),
            "--password".into(),
            "secret".into(),
            "--sonnet".into(),
            "cc/sonnet".into(),
            "--save".into(),
            "--print-env".into(),
        ])
        .unwrap();
        assert_eq!(args.url.as_deref(), Some("http://host:20228"));
        assert_eq!(args.tools.unwrap(), vec!["claude", "codex"]);
        assert_eq!(args.password.as_deref(), Some("secret"));
        assert_eq!(
            args.models.get("sonnet").map(String::as_str),
            Some("cc/sonnet")
        );
        assert!(args.save && args.print_env);
        assert!(parse_args(&["--wat".into()]).is_err());
        assert!(parse_args(&["--password".into()]).is_err());
    }

    #[test]
    fn normalize_url_keeps_only_origin() {
        assert_eq!(
            normalize_server_url("example.com:20228/dashboard/x?y=1").unwrap(),
            "http://example.com:20228"
        );
        assert_eq!(
            normalize_server_url(" https://EXAMPLE.com:443/a ").unwrap(),
            "https://example.com"
        );
        assert_eq!(
            normalize_server_url("http://[::1]:20228/v1").unwrap(),
            "http://[::1]:20228"
        );
        assert!(normalize_server_url("http://").is_err());
    }

    #[test]
    fn masks_short_and_long_keys() {
        assert_eq!(mask_key("short"), "****");
        assert_eq!(mask_key("123456789012"), "123456…9012");
        assert_eq!(mask_key("sk-1234567890abcdef"), "sk-123…cdef");
    }

    #[test]
    fn extracts_auth_cookie_from_multiple_headers() {
        let mut headers = HeaderMap::new();
        headers.append(SET_COOKIE, HeaderValue::from_static("other=1; Path=/"));
        headers.append(
            SET_COOKIE,
            HeaderValue::from_static("auth_token=abc123; HttpOnly; Path=/, second=2"),
        );
        assert_eq!(
            extract_auth_cookie(&headers).as_deref(),
            Some("auth_token=abc123")
        );
        assert_eq!(
            auth_token_value("x=1, auth_token=tok; Secure").as_deref(),
            Some("tok")
        );
    }

    #[test]
    fn parses_saved_password_text() {
        let text = "NINE_ROUTER_SERVER=\"http://h:20228\"\nNINE_ROUTER_PASSWORD=\"p\\\"w\"\n";
        assert_eq!(
            parse_saved_password_text(text, "http://h:20228").as_deref(),
            Some("p\"w")
        );
        assert_eq!(parse_saved_password_text(text, "http://other"), None);
        let bare = "NINE_ROUTER_SERVER=http://h\nNINE_ROUTER_PASSWORD=bare\n";
        assert_eq!(
            parse_saved_password_text(bare, "http://h").as_deref(),
            Some("bare")
        );
    }
}
