//! Port 1:1 dari 9router `cli/src/cli/api/client.js` (upstream v0.5.123)
//! untuk 9router-rs.
//!
//! Kontrak 9router-rs yang berbeda dari upstream:
//! - Port default project 20228 (upstream 20128); OAuth redirect default
//!   `http://localhost:20228/callback` (codex tetap `http://localhost:1455/auth/callback`).
//! - Data dir default `~/.9router-rs` (Windows `%APPDATA%/9router-rs`); env `DATA_DIR`
//!   selalu menang. `~/.9router` tidak dibaca sebagai default.
//!
//! Persis upstream/server 9router-rs: header `x-9r-cli-token` =
//! `sha256(rawMachineId + "9r-cli-auth" + cliSecret)[..16]` hex, raw id dari
//! `<data-dir>/machine-id`, secret dari `<data-dir>/auth/cli-secret`.
//!
//! Security: cli-secret tidak pernah di-log; file secret ditulis mode 0600 (unix).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use sha2::{Digest, Sha256};

/// Port default server 9router-rs/project: 20228.
pub const DEFAULT_PORT: u16 = 20228;
pub const DEFAULT_HOST: &str = "localhost";
pub const CLI_TOKEN_HEADER: &str = "x-9r-cli-token";
pub const CLI_TOKEN_SALT: &str = "9r-cli-auth";

const APP_NAME: &str = "9router-rs";

/// Hasil panggilan API, padanan objek JS `{ success, data|error, statusCode }`.
/// Seperti JS, error jaringan/parse tidak melempar: cek `success`/`error`.
#[derive(Debug, Clone, PartialEq)]
pub struct ApiResult {
    pub success: bool,
    pub data: serde_json::Value,
    pub error: Option<String>,
    pub status_code: Option<u16>,
}

impl ApiResult {
    pub fn ok(data: serde_json::Value, status_code: u16) -> Self {
        Self {
            success: true,
            data,
            error: None,
            status_code: Some(status_code),
        }
    }

    pub fn err(error: String, status_code: Option<u16>) -> Self {
        Self {
            success: false,
            data: serde_json::Value::Null,
            error: Some(error),
            status_code,
        }
    }

    pub fn is_success(&self) -> bool {
        self.success
    }
}

/// Konfigurasi client global. `protocol` disimpan bentuk JS (`"http:"`/`"https:"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientConfig {
    pub host: String,
    pub port: u16,
    pub protocol: String,
    /// Override penuh dari `configure({ base_url })`, mis. `"http://host:20228"`.
    /// Bila di-set, host/port/protocol di atas diselaraskan darinya.
    pub base_url: Option<String>,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            host: DEFAULT_HOST.to_string(),
            port: DEFAULT_PORT,
            protocol: "http:".to_string(),
            base_url: None,
        }
    }
}

impl ClientConfig {
    pub fn effective_base_url(&self) -> String {
        if let Some(base) = &self.base_url {
            return base.trim_end_matches('/').to_string();
        }
        let scheme = self.protocol.trim_end_matches(':');
        let scheme = if scheme.is_empty() { "http" } else { scheme };
        format!("{scheme}://{}:{}", self.host, self.port)
    }
}

fn client_config() -> &'static RwLock<ClientConfig> {
    static CONFIG: OnceLock<RwLock<ClientConfig>> = OnceLock::new();
    CONFIG.get_or_init(|| RwLock::new(ClientConfig::default()))
}

fn current_config() -> ClientConfig {
    match client_config().read() {
        Ok(guard) => (*guard).clone(),
        Err(_) => ClientConfig::default(),
    }
}

/// Set konfigurasi global, padanan `configure(options)` JS. Kunci yang dikenal:
/// `host` (string), `port` (number), `protocol` (`"http:"`/`"https:"`/`"https"`),
/// `base_url` / `baseUrl` (string, menang atas ketiganya).
pub fn configure(options: HashMap<String, serde_json::Value>) {
    let mut cfg = current_config();

    if let Some(v) = options
        .get("host")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        cfg.host = v.to_string();
    }
    if let Some(p) = options.get("port").and_then(|v| v.as_u64()) {
        if (1..=65535).contains(&p) {
            cfg.port = p as u16;
        }
    }
    if let Some(v) = options
        .get("protocol")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
    {
        cfg.protocol = normalize_protocol(v, cfg.port);
    }
    let base = options
        .get("base_url")
        .or_else(|| options.get("baseUrl"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty());
    if let Some(v) = base {
        let normalized = normalize_base_url(v);
        if let Some((protocol, host, port)) = parse_base_url(&normalized) {
            cfg.protocol = protocol;
            cfg.host = host;
            if let Some(p) = port {
                cfg.port = p;
            }
        }
        cfg.base_url = Some(normalized);
    }

    if let Ok(mut guard) = client_config().write() {
        *guard = cfg;
    }
}

fn normalize_protocol(value: &str, port: u16) -> String {
    let v = value.trim().to_ascii_lowercase();
    let scheme = v.split("://").next().unwrap_or("").trim_end_matches(':');
    if scheme == "https" {
        return "https:".to_string();
    }
    if scheme == "http" {
        return "http:".to_string();
    }
    if port == 443 {
        "https:".to_string()
    } else {
        "http:".to_string()
    }
}

fn normalize_base_url(value: &str) -> String {
    let trimmed = value.trim().trim_end_matches('/');
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    with_scheme.trim_end_matches('/').to_string()
}

/// Pecah base URL menjadi (protocol JS, host, port opsional). Path/query dibuang.
fn parse_base_url(base: &str) -> Option<(String, String, Option<u16>)> {
    let (scheme, rest) = base.split_once("://")?;
    let authority = rest.split('/').next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or(authority);

    let (host, port) = if let Some(stripped) = authority.strip_prefix('[') {
        let end = stripped.find(']')?;
        let host = &stripped[..end];
        let port = stripped[end + 1..]
            .strip_prefix(':')
            .and_then(|p| p.parse::<u16>().ok());
        (host.to_string(), port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        let host = if h.is_empty() { "localhost" } else { h };
        (host.to_string(), p.parse::<u16>().ok())
    } else {
        let host = if authority.is_empty() {
            "localhost"
        } else {
            authority
        };
        (host.to_string(), None)
    };

    let protocol = if scheme.eq_ignore_ascii_case("https") {
        "https:".to_string()
    } else {
        "http:".to_string()
    };
    Some((protocol, host, port))
}

fn get_client() -> reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new())
        })
        .clone()
}

fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for &b in value.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Padanan `makeRequest()` JS: tidak pernah gagal di level type — semua error
/// menjadi `ApiResult { success: false, error }`.
async fn make_request(method: &str, path: &str, body: Option<serde_json::Value>) -> ApiResult {
    let cfg = current_config();
    let url = format!("{}{path}", cfg.effective_base_url());
    let client = get_client();

    let mut builder = match method {
        "GET" => client.get(url.as_str()),
        "POST" => client.post(url.as_str()),
        "PUT" => client.put(url.as_str()),
        "DELETE" => client.delete(url.as_str()),
        "PATCH" => client.patch(url.as_str()),
        _ => client.request(
            reqwest::Method::from_bytes(method.as_bytes()).unwrap_or(reqwest::Method::GET),
            url.as_str(),
        ),
    };
    builder = builder
        .header("Content-Type", "application/json")
        .header(CLI_TOKEN_HEADER, cli_token());
    if let Some(b) = body {
        builder = builder.json(&b);
    }

    let response = match builder.send().await {
        Ok(r) => r,
        Err(e) => {
            let msg = if e.is_timeout() {
                "Request timeout".to_string()
            } else {
                format!("Network error: {e}")
            };
            return ApiResult::err(msg, None);
        }
    };
    let status = response.status();
    let status_code = status.as_u16();

    let text = match response.text().await {
        Ok(t) => t,
        Err(e) => {
            return ApiResult::err(format!("Failed to parse response: {e}"), Some(status_code))
        }
    };
    let parsed: serde_json::Value = if text.trim().is_empty() {
        serde_json::json!({})
    } else {
        match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                return ApiResult::err(format!("Failed to parse response: {e}"), Some(status_code))
            }
        }
    };

    let error_field = parsed
        .get("error")
        .filter(|v| !v.is_null())
        .map(|v| match v.as_str() {
            Some(s) => s.to_string(),
            None => v.to_string(),
        });
    if !status.is_success() || error_field.is_some() {
        let err = error_field.unwrap_or_else(|| format!("HTTP {status_code}"));
        return ApiResult::err(err, Some(status_code));
    }
    ApiResult::ok(parsed, status_code)
}

// ---------------------------------------------------------------------------
// Data dir, machine id, cli secret (padanan getDataDir/loadRawMachineId/
// loadCliSecret/getCliToken JS, tanpa dependency baru).
// ---------------------------------------------------------------------------

fn home_dir() -> PathBuf {
    std::env::var("HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn expand_home(path: &Path) -> PathBuf {
    if let Ok(rest) = path.strip_prefix("~") {
        return home_dir().join(rest);
    }
    path.to_path_buf()
}

fn data_dir() -> PathBuf {
    if let Ok(v) = std::env::var("DATA_DIR") {
        if !v.trim().is_empty() {
            return expand_home(Path::new(&v));
        }
    }
    if cfg!(windows) {
        if let Ok(appdata) = std::env::var("APPDATA") {
            if !appdata.is_empty() {
                return PathBuf::from(appdata).join(APP_NAME);
            }
        }
        return home_dir().join("AppData").join("Roaming").join(APP_NAME);
    }
    home_dir().join(format!(".{APP_NAME}"))
}

fn read_trimmed(path: &Path) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    let trimmed = content.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

#[cfg(unix)]
fn write_secret_file(path: &Path, content: &str) {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut file = match std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
    {
        Ok(f) => f,
        Err(_) => return,
    };
    let _ = file.write_all(content.as_bytes());
}

#[cfg(not(unix))]
fn write_secret_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, content);
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256_hex16(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    hex_encode(&digest[..8])
}

fn hostname() -> String {
    for key in ["HOSTNAME", "COMPUTERNAME"] {
        if let Ok(v) = std::env::var(key) {
            if !v.trim().is_empty() {
                return v;
            }
        }
    }
    "9router-rs-host".to_string()
}

/// Padanan `machineIdSync()` (node-machine-id) sebisa mungkin dengan std:
/// file OS langsung; macOS/Windows lewat perintah sistem standar.
fn os_machine_id() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        for candidate in ["/etc/machine-id", "/var/lib/dbus/machine-id"] {
            if let Some(v) = read_trimmed(Path::new(candidate)) {
                return Some(v);
            }
        }
        None
    }
    #[cfg(target_os = "macos")]
    {
        let output = std::process::Command::new("ioreg")
            .args(["-rd1", "-c", "IOPlatformUUID"])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        text.lines()
            .filter_map(|line| line.split('"').nth(3))
            .map(str::trim)
            .find(|v| !v.is_empty())
            .map(str::to_string)
    }
    #[cfg(target_os = "windows")]
    {
        let output = std::process::Command::new("reg")
            .args([
                "query",
                r"HKLM\SOFTWARE\Microsoft\Cryptography",
                "/v",
                "MachineGuid",
            ])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        text.lines().find_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            (parts.len() >= 3 && parts[0] == "MachineGuid").then(|| parts[2].to_string())
        })
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

fn fallback_generated_machine_id() -> String {
    // ponytail: tanpa crate machine-id/entropi — upgrade path: crate
    // `machine-uid`/`getrandom` bila ditambah ke Cargo.toml cli.
    let seed = format!("{APP_NAME}{}{}", hostname(), home_dir().display());
    hex_encode(&Sha256::digest(seed.as_bytes()))
}

/// Raw machine id: file `<data-dir>/machine-id` (ditulis server) menang agar
/// token cocok dengan server; lalu OS id; terakhir hash hostname+home.
fn load_raw_machine_id() -> String {
    if let Some(v) = read_trimmed(&data_dir().join("machine-id")) {
        return v;
    }
    if let Some(v) = os_machine_id() {
        return v;
    }
    fallback_generated_machine_id()
}

fn random_secret_hex() -> String {
    #[cfg(unix)]
    {
        use std::io::Read;
        let mut buf = [0u8; 32];
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            if f.read_exact(&mut buf).is_ok() {
                return hex_encode(&buf);
            }
        }
    }
    // ponytail: fallback non-unix tanpa crate entropi (lihat catatan di atas).
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seed = format!(
        "{APP_NAME}-cli-secret:{}:{}:{}:{}",
        hostname(),
        home_dir().display(),
        std::process::id(),
        nanos
    );
    let digest = Sha256::digest(seed.as_bytes());
    hex_encode(&digest)
}

fn load_cli_secret() -> String {
    let file = data_dir().join("auth").join("cli-secret");
    if let Some(v) = read_trimmed(&file) {
        return v;
    }
    let secret = random_secret_hex();
    write_secret_file(&file, &secret);
    secret
}

fn cli_token() -> String {
    static TOKEN: OnceLock<String> = OnceLock::new();
    TOKEN
        .get_or_init(|| {
            let raw = load_raw_machine_id();
            if raw.is_empty() {
                return String::new();
            }
            sha256_hex16(&format!("{raw}{CLI_TOKEN_SALT}{}", load_cli_secret()))
        })
        .clone()
}

/// Redirect URI OAuth default 9router-rs; codex wajib port tetap 1455 (upstream).
pub fn oauth_redirect_uri(provider: &str) -> String {
    if provider == "codex" {
        "http://localhost:1455/auth/callback".to_string()
    } else {
        format!("http://localhost:{DEFAULT_PORT}/callback")
    }
}

// ---------------------------------------------------------------------------
// Providers
// ---------------------------------------------------------------------------

pub async fn get_providers() -> ApiResult {
    make_request("GET", "/api/providers", None).await
}

pub async fn get_provider_by_id(id: &str) -> ApiResult {
    make_request(
        "GET",
        &format!("/api/providers/{}", encode_component(id)),
        None,
    )
    .await
}

pub async fn test_provider(id: &str) -> ApiResult {
    make_request(
        "POST",
        &format!("/api/providers/{}/test", encode_component(id)),
        None,
    )
    .await
}

pub async fn delete_provider(id: &str) -> ApiResult {
    make_request(
        "DELETE",
        &format!("/api/providers/{}", encode_component(id)),
        None,
    )
    .await
}

pub async fn get_provider_models(id: &str) -> ApiResult {
    make_request(
        "GET",
        &format!("/api/providers/{}/models", encode_component(id)),
        None,
    )
    .await
}

/// Alias upstream: `testConnection === testProvider`.
pub async fn test_connection(id: &str) -> ApiResult {
    test_provider(id).await
}

/// Alias upstream: `deleteConnection === deleteProvider`.
pub async fn delete_connection(id: &str) -> ApiResult {
    delete_provider(id).await
}

/// Body: `{ name?, priority?, defaultModel?, isActive? }` (upstream).
pub async fn update_connection(id: &str, data: serde_json::Value) -> ApiResult {
    make_request(
        "PUT",
        &format!("/api/providers/{}", encode_component(id)),
        Some(data),
    )
    .await
}

// ---------------------------------------------------------------------------
// OAuth
// ---------------------------------------------------------------------------

pub async fn get_oauth_auth_url(provider: &str) -> ApiResult {
    let redirect_uri = oauth_redirect_uri(provider);
    make_request(
        "GET",
        &format!(
            "/api/oauth/{}/authorize?redirect_uri={}",
            encode_component(provider),
            encode_component(&redirect_uri)
        ),
        None,
    )
    .await
}

/// Body: `{ code, redirectUri, codeVerifier, state }` (upstream).
pub async fn exchange_oauth_code(provider: &str, data: serde_json::Value) -> ApiResult {
    make_request(
        "POST",
        &format!("/api/oauth/{}/exchange", encode_component(provider)),
        Some(data),
    )
    .await
}

pub async fn get_oauth_device_code(provider: &str) -> ApiResult {
    make_request(
        "GET",
        &format!("/api/oauth/{}/device-code", encode_component(provider)),
        None,
    )
    .await
}

/// Body: `{ deviceCode, codeVerifier, extraData }` (upstream).
pub async fn poll_oauth_token(provider: &str, data: serde_json::Value) -> ApiResult {
    make_request(
        "POST",
        &format!("/api/oauth/{}/poll", encode_component(provider)),
        Some(data),
    )
    .await
}

/// Body: `{ provider, name, apiKey }` (upstream). Endpoint sama dengan create provider.
pub async fn create_api_key_provider(data: serde_json::Value) -> ApiResult {
    make_request("POST", "/api/providers", Some(data)).await
}

// ---------------------------------------------------------------------------
// API keys
// ---------------------------------------------------------------------------

pub async fn get_api_keys() -> ApiResult {
    make_request("GET", "/api/keys", None).await
}

pub async fn create_api_key(name: &str) -> ApiResult {
    make_request(
        "POST",
        "/api/keys",
        Some(serde_json::json!({ "name": name })),
    )
    .await
}

pub async fn delete_api_key(id: &str) -> ApiResult {
    make_request(
        "DELETE",
        &format!("/api/keys/{}", encode_component(id)),
        None,
    )
    .await
}

// ---------------------------------------------------------------------------
// Combos
// ---------------------------------------------------------------------------

pub async fn get_combos() -> ApiResult {
    make_request("GET", "/api/combos", None).await
}

pub async fn get_combo_by_id(id: &str) -> ApiResult {
    make_request(
        "GET",
        &format!("/api/combos/{}", encode_component(id)),
        None,
    )
    .await
}

/// Body: `{ name, models, ... }` (upstream).
pub async fn create_combo(data: serde_json::Value) -> ApiResult {
    make_request("POST", "/api/combos", Some(data)).await
}

/// Body: `{ name?, models?, ... }` (upstream).
pub async fn update_combo(id: &str, data: serde_json::Value) -> ApiResult {
    make_request(
        "PUT",
        &format!("/api/combos/{}", encode_component(id)),
        Some(data),
    )
    .await
}

pub async fn delete_combo(id: &str) -> ApiResult {
    make_request(
        "DELETE",
        &format!("/api/combos/{}", encode_component(id)),
        None,
    )
    .await
}

// ---------------------------------------------------------------------------
// CLI tools
// ---------------------------------------------------------------------------

pub async fn get_cli_tool_settings(tool: &str, profile: Option<&str>) -> ApiResult {
    let qs = profile
        .filter(|p| !p.is_empty())
        .map(|p| format!("?profile={}", encode_component(p)))
        .unwrap_or_default();
    make_request("GET", &format!("/api/cli-tools/{tool}-settings{qs}"), None).await
}

/// Body bergantung tool (upstream).
pub async fn apply_cli_tool_settings(tool: &str, body: serde_json::Value) -> ApiResult {
    make_request(
        "POST",
        &format!("/api/cli-tools/{tool}-settings"),
        Some(body),
    )
    .await
}

pub async fn reset_cli_tool_settings(tool: &str, profile: Option<&str>) -> ApiResult {
    let qs = profile
        .filter(|p| !p.is_empty())
        .map(|p| format!("?profile={}", encode_component(p)))
        .unwrap_or_default();
    make_request(
        "DELETE",
        &format!("/api/cli-tools/{tool}-settings{qs}"),
        None,
    )
    .await
}

pub async fn list_hermes_profiles() -> ApiResult {
    make_request("GET", "/api/cli-tools/hermes-profiles", None).await
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

pub async fn get_settings() -> ApiResult {
    make_request("GET", "/api/settings", None).await
}

pub async fn update_settings(data: serde_json::Value) -> ApiResult {
    make_request("PATCH", "/api/settings", Some(data)).await
}

/// Reset password dashboard ke default di sisi server (upstream).
pub async fn reset_password() -> ApiResult {
    make_request("POST", "/api/auth/reset-password", None).await
}

// ---------------------------------------------------------------------------
// Tunnel
// ---------------------------------------------------------------------------

pub async fn get_tunnel_status() -> ApiResult {
    make_request("GET", "/api/tunnel/status", None).await
}

pub async fn enable_tunnel() -> ApiResult {
    make_request("POST", "/api/tunnel/enable", None).await
}

pub async fn disable_tunnel() -> ApiResult {
    make_request("POST", "/api/tunnel/disable", None).await
}

// ---------------------------------------------------------------------------
// Models
// ---------------------------------------------------------------------------

pub async fn get_models() -> ApiResult {
    make_request("GET", "/api/models", None).await
}

pub async fn get_available_models() -> ApiResult {
    make_request("GET", "/v1/models", None).await
}

// ---------------------------------------------------------------------------
// Provider nodes (custom providers)
// ---------------------------------------------------------------------------

pub async fn get_provider_nodes() -> ApiResult {
    make_request("GET", "/api/provider-nodes", None).await
}

pub async fn create_provider_node(data: serde_json::Value) -> ApiResult {
    make_request("POST", "/api/provider-nodes", Some(data)).await
}

pub async fn update_provider_node(id: &str, data: serde_json::Value) -> ApiResult {
    make_request(
        "PUT",
        &format!("/api/provider-nodes/{}", encode_component(id)),
        Some(data),
    )
    .await
}

pub async fn delete_provider_node(id: &str) -> ApiResult {
    make_request(
        "DELETE",
        &format!("/api/provider-nodes/{}", encode_component(id)),
        None,
    )
    .await
}

pub async fn validate_provider_node(data: serde_json::Value) -> ApiResult {
    make_request("POST", "/api/provider-nodes/validate", Some(data)).await
}

pub fn module_name() -> &'static str {
    "cli/src/cli/api/client.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_uses_20228() {
        let cfg = ClientConfig::default();
        assert_eq!(cfg.port, 20228);
        assert_eq!(cfg.effective_base_url(), "http://localhost:20228");
    }

    #[test]
    fn base_url_override_wins_and_strips_trailing_slash() {
        let cfg = ClientConfig {
            base_url: Some("https://example.com:8443/".to_string()),
            ..ClientConfig::default()
        };
        assert_eq!(cfg.effective_base_url(), "https://example.com:8443");
        assert_eq!(
            normalize_base_url("127.0.0.1:20228/"),
            "http://127.0.0.1:20228"
        );
    }

    #[test]
    fn parse_base_url_extracts_parts() {
        let (protocol, host, port) = parse_base_url("https://user@h.test:8443/x").unwrap();
        assert_eq!(protocol, "https:");
        assert_eq!(host, "h.test");
        assert_eq!(port, Some(8443));
        let (protocol, host, port) = parse_base_url("http://localhost").unwrap();
        assert_eq!(protocol, "http:");
        assert_eq!(host, "localhost");
        assert_eq!(port, None);
    }

    #[test]
    fn normalize_protocol_cases() {
        assert_eq!(normalize_protocol("https", 20228), "https:");
        assert_eq!(normalize_protocol("http:", 20228), "http:");
        assert_eq!(normalize_protocol("HTTPS://x.test", 20228), "https:");
        assert_eq!(normalize_protocol("", 443), "https:");
        assert_eq!(normalize_protocol("", 20228), "http:");
    }

    #[test]
    fn cli_token_hash_matches_upstream_formula() {
        // sha256("test-machine-id" + "9r-cli-auth" + "test-secret")[..16]
        let input = format!("test-machine-id{CLI_TOKEN_SALT}test-secret");
        assert_eq!(sha256_hex16(&input), "e8d50f61740e1876");
    }

    #[test]
    fn oauth_redirect_defaults_to_20228_except_codex() {
        assert_eq!(
            oauth_redirect_uri("claude"),
            "http://localhost:20228/callback"
        );
        assert_eq!(
            oauth_redirect_uri("codex"),
            "http://localhost:1455/auth/callback"
        );
    }

    #[test]
    fn configure_merges_host_port_protocol() {
        let mut opts = HashMap::new();
        opts.insert("host".to_string(), serde_json::json!("127.0.0.1"));
        opts.insert("port".to_string(), serde_json::json!(9999));
        opts.insert("protocol".to_string(), serde_json::json!("https"));
        configure(opts);
        let cfg = current_config();
        assert_eq!(cfg.host, "127.0.0.1");
        assert_eq!(cfg.port, 9999);
        assert_eq!(cfg.effective_base_url(), "https://127.0.0.1:9999");

        // Kembalikan default agar test lain tidak terpengaruh urutan eksekusi.
        let defaults = ClientConfig::default();
        let mut reset = HashMap::new();
        reset.insert("host".to_string(), serde_json::json!(defaults.host));
        reset.insert("port".to_string(), serde_json::json!(defaults.port));
        reset.insert("base_url".to_string(), serde_json::json!(defaults.base_url));
        configure(reset);
    }

    #[test]
    fn api_result_helpers() {
        let ok = ApiResult::ok(serde_json::json!({ "a": 1 }), 200);
        assert!(ok.is_success());
        assert_eq!(ok.status_code, Some(200));
        let err = ApiResult::err("boom".to_string(), None);
        assert!(!err.is_success());
        assert_eq!(err.error.as_deref(), Some("boom"));
    }

    #[test]
    fn module_name_unchanged() {
        assert_eq!(module_name(), "cli/src/cli/api/client.js");
    }
}
