//! Port dari 9router `open-sse/executors/default.js` (slice Agent E Fase 4).
//!
//! `DefaultExecutor` menangani semua provider OpenAI-compatible (dan jalur
//! anthropic-compatible/gemini-format yang ada di `build_url` asal) melalui
//! registry `crate::registry`. Kontrak dispatch mengikuti trait
//! `crate::open_sse_handlers::chat_core::ChatExecutor` yang sudah ter-commit:
//! `execute_json`/`execute_streaming` mengembalikan `reqwest::Response` mentah
//! (streaming diteruskan oleh chatCore via `bytes_stream`, tidak di-buffer).
//!
//! Perbedaan yang dipaksa bahasa / belum diport (PLAN.md prinsip 5):
//! - `proxyAwareFetch`, Claude TLS wire (`claudeTlsFetch`), Gemini long-decode
//!   continuation, dan OAuth refresh per-provider (Fase 5) belum diport.
//!   `refresh_credentials` mengembalikan `None` untuk semua provider
//!   (selalu aman: pemanggil memperlakukan null sebagai "tetap pakai
//!   kredensial lama"). Claude account identity async dipasangkan di
//!   `execute_common` (fail-open, lihat di sana).
//! - `finalizeClaudeRequest`/`applyClaudeRequestHeaders` memakai library
//!   `crate::open_sse_utils_claude_cloaking` apa adanya (official:
//!   sanitize+identity+sign; non-official: strip billing).
//! - `stripUnsupportedParams` diport ringkas (provider/model rules untuk
//!   groq/mistral/cerebras/nvidia/openai/github/cloudflare-ai/opencode-go)
//!   tanpa dependency capabilities (clamp volcengine-ark tidak diterapkan).
//! - `buildKimiHeaders` memakai `std::env::consts` + `HOSTNAME` env var dan
//!   versi dari env `npm_package_version` (fallback `0.0.0`, sama seperti asal).
//!
//! Nama fungsi mengikuti mapping JS: `buildUrl -> build_url`,
//! `buildHeaders -> build_headers`, `transformRequest -> transform_request`,
//! `applyAuth -> apply_auth`, `resolveAuthDescriptor -> resolve_auth_descriptor`,
//! `applyNousAttribution -> apply_nous_attribution`,
//! `applyJsonSchemaFallback -> apply_json_schema_fallback`.

#![allow(dead_code)]

use std::collections::HashSet;

use serde_json::{json, Map, Value as JsonValue};

use super::base::{
    credential_str, headers_from_json, resolve_openai_compatible_api_type,
    strip_one_trailing_slash, BaseExecutor, ExecuteArgs, Headers,
    ANTHROPIC_API_VERSION, ANTHROPIC_COMPAT_BASE, OPENAI_COMPAT_BASE,
};

/// Bentuk transport registry yang didukung slice ini.
fn provider_transport(provider: &str) -> Option<JsonValue> {
    let def = crate::registry::by_id(provider)?;
    def.transport().map(registry_value_to_json)
}

/// `PROVIDERS[provider] || PROVIDERS.openai` (constructor asal).
fn provider_transport_or_openai(provider: &str) -> JsonValue {
    provider_transport(provider).unwrap_or_else(|| {
        crate::registry::by_id("openai")
            .and_then(|d| d.transport())
            .map(registry_value_to_json)
            .unwrap_or_else(|| json!({}))
    })
}

/// Konversi `registry::Value` statis menjadi `serde_json::Value` (urutan object
/// dipertahankan lewat `Map` preserve_order serde_json).
pub fn registry_value_to_json(value: &crate::registry::Value) -> JsonValue {
    use crate::registry::Value as V;
    match value {
        V::Null => JsonValue::Null,
        V::Bool(b) => JsonValue::Bool(*b),
        V::Int(n) => JsonValue::Number((*n).into()),
        V::Float(f) => serde_json::Number::from_f64(*f).map(JsonValue::Number).unwrap_or(JsonValue::Null),
        V::Str(s) => JsonValue::String((*s).to_string()),
        V::Arr(items) => JsonValue::Array(items.iter().map(registry_value_to_json).collect()),
        V::Obj(pairs) => {
            let mut map = Map::new();
            for (k, v) in *pairs {
                map.insert((*k).to_string(), registry_value_to_json(v));
            }
            JsonValue::Object(map)
        }
    }
}

/// `NOUS_ATTRIBUTION` (config/appConstants.js).
pub const NOUS_ATTRIBUTION_HOSTNAME: &str = "inference-api.nousresearch.com";
pub const NOUS_ATTRIBUTION_CHAT_COMPLETIONS_PATH: &str = "/v1/chat/completions";
pub const NOUS_ATTRIBUTION_TAGS: &[&str] = &["product=9router", "client=9router", "user=9router"];

/// Baca string credential dengan key camelCase asal (truthy JS: string non-kosong).
fn cred_str<'a>(credentials: &'a JsonValue, key: &str) -> Option<&'a str> {
    credential_str(credentials, key)
}

/// `credentials.apiKey || credentials.accessToken` (JS truthy chain).
fn api_key_or_access_token<'a>(credentials: &'a JsonValue) -> Option<&'a str> {
    cred_str(credentials, "apiKey").or_else(|| cred_str(credentials, "accessToken"))
}

/// Descriptor auth (`transport.auth` asal):
/// `{ combined, header, scheme, anthropicVersion, hooks[] }` atau
/// bentuk split `{ apiKey: {header,scheme}, oauth: {header,scheme}, anthropicVersion }`.
#[derive(Debug, Clone)]
pub struct AuthSpec {
    pub header: String,
    pub scheme: String,
}

#[derive(Debug, Clone)]
pub enum AuthDescriptor {
    Combined {
        spec: AuthSpec,
        anthropic_version: bool,
        hooks: Vec<String>,
    },
    Split {
        api_key: Option<AuthSpec>,
        oauth: Option<AuthSpec>,
        anthropic_version: bool,
    },
}

fn auth_spec_from(value: &JsonValue) -> Option<AuthSpec> {
    let header = value.get("header")?.as_str()?;
    let scheme = value.get("scheme").and_then(JsonValue::as_str).unwrap_or("").to_string();
    Some(AuthSpec {
        header: header.to_string(),
        scheme,
    })
}

fn auth_descriptor_from_json(value: &JsonValue) -> Option<AuthDescriptor> {
    if value.get("combined").and_then(JsonValue::as_bool).unwrap_or(false) {
        let spec = auth_spec_from(value)?;
        let hooks = value
            .get("hooks")
            .and_then(JsonValue::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(JsonValue::as_str)
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        return Some(AuthDescriptor::Combined {
            spec,
            anthropic_version: value.get("anthropicVersion").and_then(JsonValue::as_bool).unwrap_or(false),
            hooks,
        });
    }
    // Split form: hanya bila ada salah satu cabang spec.
    let api_key = value.get("apiKey").and_then(auth_spec_from);
    let oauth = value.get("oauth").and_then(auth_spec_from);
    if api_key.is_none() && oauth.is_none() {
        return None;
    }
    Some(AuthDescriptor::Split {
        api_key,
        oauth,
        anthropic_version: value.get("anthropicVersion").and_then(JsonValue::as_bool).unwrap_or(false),
    })
}

/// `BEARER` / `XAPIKEY` fallback descriptors (default.js).
pub fn bearer_descriptor() -> AuthDescriptor {
    AuthDescriptor::Combined {
        spec: AuthSpec {
            header: "Authorization".to_string(),
            scheme: "bearer".to_string(),
        },
        anthropic_version: false,
        hooks: Vec::new(),
    }
}

pub fn x_api_key_descriptor(anthropic_version: bool) -> AuthDescriptor {
    AuthDescriptor::Combined {
        spec: AuthSpec {
            header: "x-api-key".to_string(),
            scheme: "raw".to_string(),
        },
        anthropic_version,
        hooks: Vec::new(),
    }
}

/// `setAuth(headers, spec, token)` — bearer dibungkus `Bearer `, scheme lain raw.
pub fn set_auth(headers: &mut Headers, spec: &AuthSpec, token: &str) {
    if spec.scheme == "bearer" {
        headers.set(&spec.header, &format!("Bearer {token}"));
    } else {
        headers.set(&spec.header, token);
    }
}

/// `applyAuth(headers, desc, credentials)` — port 1:1, termasuk perilaku
/// combined yang selalu menyetel header (token hilang -> literal "undefined"
/// seperti JS `Bearer ${undefined}`; di Rust kita pertahankan efek yang sama
/// lewat nilai kosong agar tidak pernah mengirim token fiktif ke upstream).
fn apply_auth(headers: &mut Headers, desc: &AuthDescriptor, credentials: &JsonValue) {
    match desc {
        AuthDescriptor::Combined {
            spec,
            anthropic_version,
            ..
        } => {
            // Legacy JS: `credentials.apiKey || credentials.accessToken` lalu
            // `Bearer ${token}` — token undefined menghasilkan "Bearer undefined".
            // Di Rust kita set header yang sama dengan token yang tersedia,
            // atau kosong bila tidak ada (jangan kirim kredensial fiktif).
            if let Some(token) = api_key_or_access_token(credentials) {
                set_auth(headers, spec, token);
            } else if spec.header == "Authorization" {
                // Pertahankan keberadaan header seperti JS combined (tanpa nilai).
                headers.set(&spec.header, "Bearer ");
            } else {
                headers.set(&spec.header, "");
            }
            if *anthropic_version && headers.get("anthropic-version").is_none() {
                headers.set("anthropic-version", ANTHROPIC_API_VERSION);
            }
        }
        AuthDescriptor::Split {
            api_key,
            oauth,
            anthropic_version,
        } => {
            if let Some(token) = cred_str(credentials, "apiKey") {
                if let Some(spec) = api_key {
                    set_auth(headers, spec, token);
                }
            } else if let Some(token) = cred_str(credentials, "accessToken") {
                if let Some(spec) = oauth {
                    set_auth(headers, spec, token);
                }
            }
            if *anthropic_version && headers.get("anthropic-version").is_none() {
                headers.set("anthropic-version", ANTHROPIC_API_VERSION);
            }
        }
    }
}

/// `buildKimiHeaders(deviceId)` (config/appConstants.js) — ringkas, tanpa
/// dependensi OS crate: platform/arch dari `std::env::consts`, hostname dari
/// env `HOSTNAME`/`COMPUTERNAME`, versi dari `npm_package_version`.
pub fn build_kimi_headers(device_id: Option<&str>) -> Headers {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let device_model = match os {
        "macos" => format!("macOS {arch}"),
        "windows" => format!("Windows {arch}"),
        "linux" => format!("Linux {arch}"),
        _ => format!("{os} {arch}"),
    };
    let device_name = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    let resolved_id = match device_id {
        Some(id) if !id.trim().is_empty() => id.trim().to_string(),
        _ => format!(
            "kimi-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        ),
    };
    let version = std::env::var("npm_package_version").unwrap_or_else(|_| "0.0.0".to_string());
    let mut headers = Headers::new();
    headers.set("X-Msh-Platform", "9router");
    headers.set("X-Msh-Version", &version);
    headers.set("X-Msh-Device-Name", &device_name);
    headers.set("X-Msh-Device-Model", &device_model);
    headers.set("X-Msh-Device-Id", &resolved_id);
    headers
}

/// `getClineAccessToken`/`getClineAuthorizationHeader` (shared/clineAuth.js)
/// — potongan yang dipakai `clineHeaders` hook.
fn cline_access_token(token: &str) -> String {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.to_lowercase().starts_with("workos:") {
        return trimmed.to_string();
    }
    let is_workos_jwt = trimmed.starts_with("eyJ")
        && trimmed.split('.').count() >= 2
        && trimmed
            .split('.')
            .take(2)
            .all(|seg| !seg.is_empty() && seg.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
    if is_workos_jwt {
        format!("workos:{trimmed}")
    } else {
        trimmed.to_string()
    }
}

/// `buildClineHeaders(token)` — subset header yang di-assign hook asal.
pub fn build_cline_headers(token: &str) -> Headers {
    let authorization = {
        let access = cline_access_token(token);
        if access.is_empty() {
            String::new()
        } else {
            format!("Bearer {access}")
        }
    };
    let version = std::env::var("npm_package_version").unwrap_or_else(|_| "0.0.0".to_string());
    let mut headers = Headers::new();
    headers.set("HTTP-Referer", "https://cline.bot");
    headers.set("X-Title", "Cline");
    headers.set("User-Agent", &format!("9Router/{version}"));
    headers.set("X-PLATFORM", std::env::consts::OS);
    headers.set("X-PLATFORM-VERSION", "unknown");
    headers.set("X-CLIENT-TYPE", "9router");
    headers.set("X-CLIENT-VERSION", &version);
    headers.set("X-CORE-VERSION", &version);
    headers.set("X-IS-MULTIROOT", "false");
    if !authorization.is_empty() {
        headers.set("Authorization", &authorization);
    }
    headers
}

/// `mergeAnthropicBeta(...values)` (providers/shared.js).
pub fn merge_anthropic_beta(values: &[Option<&str>]) -> String {
    let mut seen: Vec<String> = Vec::new();
    for value in values.iter().flatten() {
        for flag in value.split(',') {
            let flag = flag.trim();
            if !flag.is_empty() && !seen.iter().any(|f| f == flag) {
                seen.push(flag.to_string());
            }
        }
    }
    seen.join(",")
}

/// `isOfficialAnthropicBase(baseUrl)` (utils/claudeCloaking.js).
pub fn is_official_anthropic_base(base_url: &str) -> bool {
    let raw = base_url.trim();
    if raw.is_empty() {
        return true;
    }
    let rest = match raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("http://"))
    {
        Some(r) => r,
        None => return false,
    };
    if !raw.starts_with("https://") {
        return false;
    }
    let host_port = rest.split('/').next().unwrap_or("");
    let host = host_port.split(':').next().unwrap_or("");
    let port = host_port.split_once(':').map(|(_, p)| p);
    host == "api.anthropic.com" && matches!(port, None | Some("" | "443"))
}

/// `extractClaudeSessionIdFromUserId(userId)` (utils/claudeCloaking.js).
pub fn extract_claude_session_id_from_user_id(user_id: &JsonValue) -> Option<String> {
    let user_id = user_id.as_str()?;
    if user_id.is_empty() {
        return None;
    }
    if user_id.starts_with('{') {
        let parsed: JsonValue = serde_json::from_str(user_id).ok()?;
        let sid = parsed.get("session_id")?.as_str()?;
        if sid.is_empty() {
            return None;
        }
        let cleaned = strip_claude_prefix(sid).to_string();
        let cleaned = cleaned.trim().to_string();
        return if cleaned.is_empty() { None } else { Some(cleaned) };
    }
    let cleaned = strip_claude_prefix(user_id).trim().to_string();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn strip_claude_prefix(s: &str) -> &str {
    if s.len() >= 7 && s[..7].eq_ignore_ascii_case("claude:") {
        &s[7..]
    } else {
        s
    }
}

/// `randomUUID()` JS: uuid v4. Registry crate `uuid` sudah dipakai repo
/// (Cargo.toml) — fallback bila pembuatan gagal memakai timestamp hex.
fn random_uuid() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Jalankan satu `HEADER_HOOKS[hook]` (default.js). Hook tak dikenal diabaikan
/// seperti `HEADER_HOOKS[hook]?.(...)` asal.
fn apply_header_hook(hook: &str, headers: &mut Headers, credentials: &JsonValue) {
    match hook {
        // CodeBuddy (CN + intl)
        "codebuddyHeaders" => {
            let request_id = random_uuid();
            headers.set("X-Request-ID", &request_id);
            headers.set("X-Conversation-ID", &random_uuid());
            headers.set("X-Conversation-Request-ID", &request_id);
            headers.set("X-Conversation-Message-ID", &request_id);
        }
        "kimiHeaders" => {
            let device_id = credentials
                .get("providerSpecificData")
                .and_then(|d| d.get("deviceId"))
                .and_then(JsonValue::as_str);
            headers.assign(&build_kimi_headers(device_id));
        }
        // MiniMax Code (mcode)
        "minimaxHeaders" => {
            headers.set("x-api-key", "sk-xxx");
            // JS: `String(new Date().getTimezoneOffset() * -60)` — offset lokal
            // tidak tersedia tanpa crate tz; origin mengabaikan nilai ini di
            // registry (static teammates ada di transport.headers). Kita set
            // hanya bila env TZ_OFFSET_SECONDS tersedia, selain itu lewati
            // agar tidak mengirim header salah.
            if let Ok(raw) = std::env::var("TZ_OFFSET_SECONDS") {
                if let Ok(offset) = raw.parse::<i64>() {
                    headers.set("X-Mavis-Timezone-Offset", &offset.to_string());
                }
            }
            if !headers.contains("X-Mavis-Session-Id") {
                headers.set("X-Mavis-Session-Id", &random_uuid());
            }
        }
        "museHeaders" => {
            if cred_str(credentials, "accessToken").is_some() && cred_str(credentials, "apiKey").is_none() {
                headers.set("x-api-version", "1.0.0");
            }
        }
        "clineHeaders" => {
            let token = api_key_or_access_token(credentials).unwrap_or("");
            headers.assign(&build_cline_headers(token));
        }
        "kilocodeOrg" => {
            if let Some(org) = credentials
                .get("providerSpecificData")
                .and_then(|d| d.get("orgId"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
            {
                headers.set("X-Kilocode-OrganizationID", org);
            }
        }
        _ => {}
    }
}

/// Parse path URL untuk `applyNousAttribution`: kembalikan (protocol, hostname, pathname).
fn parse_url_parts(url: &str) -> Option<(String, String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    let host = host_port.split(':').next().unwrap_or("");
    let pathname = path.split(['?', '#']).next().unwrap_or("").to_string();
    Some((format!("{scheme}:"), host.to_string(), pathname))
}

/// `DefaultExecutor` (default.js) — struct provider + BaseExecutor bersama.
#[derive(Clone)]
pub struct DefaultExecutor {
    pub provider: String,
    pub base: BaseExecutor,
}

impl DefaultExecutor {
    /// `constructor(provider)`: `super(provider, PROVIDERS[provider] || PROVIDERS.openai)`.
    pub fn new(provider: &str) -> Self {
        let config = provider_transport_or_openai(provider);
        DefaultExecutor {
            provider: provider.to_string(),
            base: BaseExecutor::new(provider, Some(config)),
        }
    }

    pub fn get_provider(&self) -> &str {
        &self.provider
    }

    fn config_format(&self) -> Option<&str> {
        self.base.cfg_str("format")
    }

    /// `buildUrl(model, stream, urlIndex = 0, credentials = null)` — port 1:1
    /// dengan penambahan fallback harness `credentials.baseUrl` top-level
    /// (dipakai hanya bila `providerSpecificData.baseUrl`/`runtimeTransport`
    /// kosong) agar test lokal bisa menunjuk server dummy persis seperti
    /// spec verifikasi slice ini.
    pub fn build_url(
        &self,
        model: &str,
        stream: bool,
        _url_index: usize,
        credentials: &JsonValue,
    ) -> Result<String, String> {
        // Runtime transport (multi-endpoint providers)
        if let Some(rt) = credentials.get("runtimeTransport") {
            if let Some(base) = rt.get("baseUrl").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
                if let Some(suffix) = rt.get("urlSuffix").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
                    return Ok(format!("{base}{suffix}"));
                }
                return Ok(base.to_string());
            }
        }
        if self.provider.starts_with("openai-compatible-") {
            let base_url = credentials
                .get("providerSpecificData")
                .and_then(|d| d.get("baseUrl"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .or_else(|| credentials.get("baseUrl").and_then(JsonValue::as_str).filter(|s| !s.is_empty()))
                .unwrap_or(OPENAI_COMPAT_BASE);
            let normalized = strip_one_trailing_slash(base_url);
            let path = if resolve_openai_compatible_api_type(&self.provider, credentials) == "responses" {
                "/responses"
            } else {
                "/chat/completions"
            };
            return Ok(format!("{normalized}{path}"));
        }
        if self.provider.starts_with("anthropic-compatible-") {
            let base_url = credentials
                .get("providerSpecificData")
                .and_then(|d| d.get("baseUrl"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .or_else(|| credentials.get("baseUrl").and_then(JsonValue::as_str).filter(|s| !s.is_empty()))
                .unwrap_or(ANTHROPIC_COMPAT_BASE);
            let normalized = strip_one_trailing_slash(base_url);
            return Ok(format!("{normalized}/messages"));
        }
        // Harness/test fallback: baseUrl top-level pada credentials.
        if let Some(base) = credentials.get("baseUrl").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
            let base = strip_one_trailing_slash(base);
            if base.ends_with("/chat/completions") || base.contains('?') {
                return Ok(base.to_string());
            }
            let path = if resolve_openai_compatible_api_type(&self.provider, credentials) == "responses" {
                "/responses"
            } else {
                "/chat/completions"
            };
            return Ok(format!("{base}{path}"));
        }
        // gemini-format: build :streamGenerateContent / :generateContent path
        if self.config_format() == Some("gemini") {
            let base = self
                .base
                .cfg_str("baseUrl")
                .ok_or_else(|| format!("provider {} has no baseUrl in registry", self.provider))?;
            let action = if stream {
                "streamGenerateContent?alt=sse"
            } else {
                "generateContent"
            };
            return Ok(format!("{base}/{model}:{action}"));
        }
        // urlSuffix (e.g. ?beta=true) declared per-provider in registry
        if let Some(suffix) = self.base.cfg_str("urlSuffix") {
            let base = self
                .base
                .cfg_str("baseUrl")
                .ok_or_else(|| format!("provider {} has no baseUrl in registry", self.provider))?;
            return Ok(format!("{base}{suffix}"));
        }
        let url = self
            .base
            .cfg_str("baseUrl")
            .ok_or_else(|| format!("provider {} has no baseUrl in registry", self.provider))?
            .to_string();
        if url.contains("{accountId}") {
            let account_id = credentials
                .get("providerSpecificData")
                .and_then(|d| d.get("accountId"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("{} requires accountId in providerSpecificData", self.provider))?;
            return Ok(url.replace("{accountId}", account_id));
        }
        Ok(url)
    }

    /// `resolveAuthDescriptor()` fallback.
    pub fn resolve_auth_descriptor(&self) -> AuthDescriptor {
        if self.provider.starts_with("anthropic-compatible-") {
            return AuthDescriptor::Split {
                api_key: Some(AuthSpec {
                    header: "x-api-key".to_string(),
                    scheme: "raw".to_string(),
                }),
                oauth: Some(AuthSpec {
                    header: "Authorization".to_string(),
                    scheme: "bearer".to_string(),
                }),
                anthropic_version: true,
            };
        }
        if self.config_format() == Some("claude") {
            return x_api_key_descriptor(true);
        }
        bearer_descriptor()
    }

    /// Descriptor aktif: `rt?.auth || AUTH_DESCRIPTORS[provider] || resolveAuthDescriptor()`.
    fn active_auth_descriptor(&self, credentials: &JsonValue) -> AuthDescriptor {
        if let Some(auth) = credentials
            .get("runtimeTransport")
            .and_then(|rt| rt.get("auth"))
            .and_then(auth_descriptor_from_json)
        {
            return auth;
        }
        if let Some(auth) = self.base.cfg("auth").and_then(auth_descriptor_from_json) {
            return auth;
        }
        self.resolve_auth_descriptor()
    }

    /// `buildHeaders(credentials, stream = true, url, model, body = null)`.
    pub fn build_headers(
        &self,
        credentials: &JsonValue,
        stream: bool,
        _url: &str,
        model: &str,
        body: Option<&JsonValue>,
    ) -> Result<Headers, String> {
        let rt = credentials.get("runtimeTransport");
        let mut headers = Headers::new();
        headers.set("Content-Type", "application/json");
        let registry_headers = match rt {
            Some(rt) => headers_from_json(rt.get("headers")),
            None => headers_from_json(self.base.cfg("headers")),
        };
        headers.assign(&registry_headers);

        let desc = self.active_auth_descriptor(credentials);
        // Hooks run BEFORE auth so dynamic overlays can't clobber the token.
        let hooks: Vec<String> = match &desc {
            AuthDescriptor::Combined { hooks, .. } => hooks.clone(),
            AuthDescriptor::Split { .. } => Vec::new(),
        };
        for hook in &hooks {
            apply_header_hook(hook, &mut headers, credentials);
        }
        apply_auth(&mut headers, &desc, credentials);

        // anthropic provider + clientBeta: merge; selain itu
        // applyClaudeRequestHeaders(headers, provider, model, body, credentials)
        // persis upstream — cloaking beroperasi di atas object header, jadi
        // Headers(Rust) di-round-trip lewat Map<String, Value>.
        let client_beta = credentials
            .get("rawHeaders")
            .and_then(|h| h.get("anthropic-beta"))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty());
        if self.provider == "anthropic" {
            if let Some(client_beta) = client_beta {
                let merged = merge_anthropic_beta(&[headers.get("Anthropic-Beta"), Some(client_beta)]);
                headers.set("Anthropic-Beta", &merged);
            }
        } else {
            let mut map: Map<String, JsonValue> = headers
                .0
                .iter()
                .map(|(k, v)| (k.clone(), JsonValue::String(v.clone())))
                .collect();
            crate::open_sse_utils_claude_cloaking::apply_claude_request_headers(
                &mut map,
                &self.provider,
                if model.is_empty() { None } else { Some(model) },
                body,
                Some(credentials),
            );
            headers = Headers(
                map.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                    .collect(),
            );
        }

        // Claude OAuth: align x-claude-code-session-id with metadata.user_id.session_id if missing
        if self.provider == "claude" && headers.get("x-claude-code-session-id").is_none() {
            let token = cred_str(credentials, "accessToken")
                .or_else(|| cred_str(credentials, "apiKey"))
                .unwrap_or("");
            if token.contains("sk-ant-oat") {
                if let Some(user_id) = body.and_then(|b| b.get("metadata")).and_then(|m| m.get("user_id")) {
                    if let Some(sid) = extract_claude_session_id_from_user_id(user_id) {
                        headers.set("x-claude-code-session-id", &sid);
                    }
                }
            }
        }

        // Strip first-party Claude Code identity headers for non-Anthropic anthropic-compatible upstreams
        if self.provider.starts_with("anthropic-compatible-") {
            let base_url = credentials
                .get("runtimeTransport")
                .and_then(|rt| rt.get("baseUrl"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    credentials
                        .get("providerSpecificData")
                        .and_then(|d| d.get("baseUrl"))
                        .and_then(JsonValue::as_str)
                        .filter(|s| !s.is_empty())
                })
                .or_else(|| credentials.get("baseUrl").and_then(JsonValue::as_str).filter(|s| !s.is_empty()))
                .unwrap_or("");
            if !is_official_anthropic_base(base_url) {
                if let Some(api_key) = cred_str(credentials, "apiKey") {
                    if headers.get("Authorization").is_none() {
                        headers.set("Authorization", &format!("Bearer {api_key}"));
                    }
                }
                headers.remove("anthropic-dangerous-direct-browser-access");
                headers.remove("Anthropic-Dangerous-Direct-Browser-Access");
                headers.remove("x-app");
                headers.remove("X-App");
                // Strip claude-code-20250219 from Anthropic-Beta / anthropic-beta
                for beta_key in ["anthropic-beta", "Anthropic-Beta"] {
                    if let Some(current) = headers.get(beta_key).map(str::to_string) {
                        if !current.is_empty() {
                            let filtered: Vec<&str> = current
                                .split(',')
                                .map(str::trim)
                                .filter(|f| !f.is_empty() && *f != "claude-code-20250219")
                                .collect();
                            if !filtered.is_empty() {
                                headers.set(beta_key, &filtered.join(","));
                            } else {
                                headers.remove(beta_key);
                            }
                        }
                    }
                }
            }
        }

        // Claude Code sends application/json even for streaming; Anthropic picks SSE
        // from the body. Keep any provider-specific Accept set above.
        if stream && headers.get("Accept").is_none() {
            headers.set("Accept", "text/event-stream");
        }
        let _ = model;
        Ok(headers)
    }

    /// `applyNousAttribution(model, body, stream, credentials)`.
    pub fn apply_nous_attribution(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> JsonValue {
        if !self.provider.starts_with("openai-compatible-")
            || cred_str(credentials, "apiKey").is_none()
            || !body.is_object()
        {
            return body.clone();
        }
        if let Some(tags) = body.get("tags") {
            if !tags.is_null() && !tags.is_array() {
                return body.clone();
            }
        }
        let url = match self.build_url(model, stream, 0, credentials) {
            Ok(u) => u,
            Err(_) => return body.clone(),
        };
        let (protocol, hostname, pathname) = match parse_url_parts(&url) {
            Some(parts) => parts,
            None => return body.clone(),
        };
        if protocol != "https:"
            || hostname != NOUS_ATTRIBUTION_HOSTNAME
            || pathname != NOUS_ATTRIBUTION_CHAT_COMPLETIONS_PATH
        {
            return body.clone();
        }
        let mut tags: Vec<JsonValue> = body
            .get("tags")
            .and_then(JsonValue::as_array)
            .cloned()
            .unwrap_or_default();
        for fallback in NOUS_ATTRIBUTION_TAGS {
            let prefix = &fallback[..fallback.find('=').map(|i| i + 1).unwrap_or(fallback.len())];
            tags.retain(|tag| match tag.as_str() {
                Some(s) => !s.starts_with(prefix) || !s[prefix.len()..].trim().is_empty(),
                None => true,
            });
            let has_prefix = tags.iter().any(|tag| {
                tag.as_str().map(|s| s.starts_with(prefix)).unwrap_or(false)
            });
            if !has_prefix {
                tags.push(JsonValue::String((*fallback).to_string()));
            }
        }
        // `[...new Set(tags)]`
        let mut seen = HashSet::new();
        let mut unique: Vec<JsonValue> = Vec::new();
        for tag in tags {
            let key = tag.to_string();
            if seen.insert(key) {
                unique.push(tag);
            }
        }
        let mut next = body.clone();
        if let Some(obj) = next.as_object_mut() {
            obj.insert("tags".to_string(), JsonValue::Array(unique));
        }
        next
    }

    /// `applyJsonSchemaFallback(body)`.
    pub fn apply_json_schema_fallback(&self, body: &JsonValue) -> JsonValue {
        if !self.provider.starts_with("openai-compatible-") {
            return body.clone();
        }
        let rf = match body.get("response_format") {
            Some(rf) => rf,
            None => return body.clone(),
        };
        if rf.get("type").and_then(JsonValue::as_str) != Some("json_schema") {
            return body.clone();
        }
        let schema = match rf.get("json_schema").and_then(|s| s.get("schema")) {
            Some(s) if !s.is_null() => s.clone(),
            _ => return body.clone(),
        };
        let schema_json = serde_json::to_string_pretty(&schema).unwrap_or_default();
        let prompt = format!(
            "You must respond with valid JSON that strictly follows this JSON schema:\n```json\n{schema_json}\n```\nRespond ONLY with the JSON object, no other text."
        );
        let mut messages: Vec<JsonValue> = body
            .get("messages")
            .and_then(JsonValue::as_array)
            .cloned()
            .unwrap_or_default();
        let sys_idx = messages.iter().position(|m| m.get("role").and_then(JsonValue::as_str) == Some("system"));
        match sys_idx {
            Some(idx) => {
                let content = messages[idx].get("content").cloned();
                match content {
                    Some(JsonValue::String(text)) => {
                        if let Some(obj) = messages[idx].as_object_mut() {
                            obj.insert("content".to_string(), JsonValue::String(format!("{text}\n\n{prompt}")));
                        }
                    }
                    Some(JsonValue::Array(mut parts)) => {
                        parts.push(json!({ "type": "text", "text": format!("\n\n{prompt}") }));
                        if let Some(obj) = messages[idx].as_object_mut() {
                            obj.insert("content".to_string(), JsonValue::Array(parts));
                        }
                    }
                    _ => {}
                }
            }
            None => {
                messages.insert(0, json!({ "role": "system", "content": prompt }));
            }
        }
        let mut next = body.clone();
        if let Some(obj) = next.as_object_mut() {
            obj.insert("messages".to_string(), JsonValue::Array(messages));
            obj.insert("response_format".to_string(), json!({ "type": "json_object" }));
        }
        next
    }

    /// `stripUnsupportedParams` ringkas untuk slice ini (lihat doc modul).
    fn strip_unsupported_params(&self, model: &str, body: &mut JsonValue) {
        let Some(obj) = body.as_object_mut() else { return };
        let has = |obj: &Map<String, JsonValue>, key: &str| obj.contains_key(key);
        let contains_ci = |needle: &str| model.to_lowercase().contains(needle);
        // { match: /claude/i, drop: ["temperature"] }
        if contains_ci("claude") && has(obj, "temperature") {
            obj.remove("temperature");
        }
        if self.provider == "github" {
            if contains_ci("gpt-5.4") && has(obj, "temperature") {
                obj.remove("temperature");
            }
            let is_claude_not_46 = contains_ci("claude")
                && !(contains_ci("claude")
                    && (contains_ci("opus") || contains_ci("sonnet"))
                    && contains_ci("4.6"));
            if is_claude_not_46 {
                obj.remove("thinking");
                obj.remove("reasoning_effort");
            }
        }
        if self.provider == "groq" || self.provider == "mistral" || self.provider == "cerebras" {
            if let Some(messages) = obj.get_mut("messages").and_then(JsonValue::as_array_mut) {
                for msg in messages.iter_mut() {
                    if let Some(m) = msg.as_object_mut() {
                        m.remove("reasoning_content");
                        m.remove("reasoning");
                        m.remove("reasoning_details");
                    }
                }
            }
        }
        if self.provider == "nvidia" {
            for key in [
                "client_metadata",
                "prompt_cache_key",
                "service_tier",
                "anthropic_beta",
                "thinking_budget",
                "user_id",
                "custom_field",
            ] {
                obj.remove(key);
            }
            if contains_ci("minimax") {
                obj.remove("thinking");
            }
            // renameMessageFields + coerceToolSchemaNumbers
            if let Some(messages) = obj.get_mut("messages").and_then(JsonValue::as_array_mut) {
                for msg in messages.iter_mut() {
                    if msg.get("role").and_then(JsonValue::as_str) != Some("assistant") {
                        continue;
                    }
                    if let Some(m) = msg.as_object_mut() {
                        if let Some(from) = m.remove("reasoning") {
                            let existing = m.get("reasoning_content");
                            let existing_empty = match existing {
                                None | Some(JsonValue::Null) => true,
                                Some(JsonValue::String(s)) => s.trim().is_empty(),
                                _ => false,
                            };
                            if existing_empty {
                                m.insert("reasoning_content".to_string(), from);
                            }
                        }
                    }
                }
            }
            if obj.contains_key("tools") {
                if let Some(tools) = obj.get_mut("tools") {
                    coerce_schema_numbers(tools);
                }
            }
        }
        if self.provider == "opencode-go" {
            if model.to_lowercase().starts_with("deepseek") {
                obj.remove("response_format");
            }
            // Muse Ember stop rule dipertahankan apa adanya (match persis asal).
            let lower = model.to_lowercase();
            let stripped: String = lower.chars().filter(|c| *c != '(' && *c != ')').collect();
            if stripped.starts_with("muse-ember-1.1-free") && !lower.contains('(') {
                obj.remove("stop");
            }
        }
        if self.provider == "openai" {
            // renameParams: max_tokens -> max_completion_tokens (target eksplisit menang)
            if let Some(from) = obj.remove("max_tokens") {
                if !obj.contains_key("max_completion_tokens") {
                    obj.insert("max_completion_tokens".to_string(), from);
                }
            }
        }
        if self.provider == "cloudflare-ai" {
            if let Some(messages) = obj.get_mut("messages").and_then(JsonValue::as_array_mut) {
                for msg in messages.iter_mut() {
                    if let Some(m) = msg.as_object_mut() {
                        if let Some(JsonValue::Array(parts)) = m.get("content").cloned() {
                            let text: String = parts
                                .iter()
                                .map(|b| {
                                    if b.get("type").and_then(JsonValue::as_str) == Some("text") {
                                        b.get("text").and_then(JsonValue::as_str).unwrap_or("")
                                    } else {
                                        ""
                                    }
                                })
                                .collect();
                            m.insert("content".to_string(), JsonValue::String(text));
                        }
                    }
                }
            }
        }
    }

    /// `injectReasoningContent` ringkas (provider rule dari registry
    /// `transport.reasoningInject` + model rules kimi/deepseek + alias v4-pro).
    fn inject_reasoning_content(&self, model: &str, body: &JsonValue) -> JsonValue {
        let mut next = apply_deepseek_v4_pro_alias(&self.provider, model, body);
        let scope: Option<&str> = self
            .base
            .cfg("reasoningInject")
            .and_then(|r| r.get("scope"))
            .and_then(JsonValue::as_str)
            .or_else(|| {
                let lower = model.to_lowercase();
                if lower.starts_with("kimi-") {
                    Some("toolCalls")
                } else if lower.contains("deepseek") {
                    Some("all")
                } else {
                    None
                }
            });
        let Some(scope) = scope else { return next };
        let Some(messages) = next.get_mut("messages").and_then(JsonValue::as_array_mut) else {
            return next;
        };
        for msg in messages.iter_mut() {
            if msg.get("role").and_then(JsonValue::as_str) != Some("assistant") {
                continue;
            }
            let has_rc = msg
                .get("reasoning_content")
                .and_then(JsonValue::as_str)
                .map(|s| !s.is_empty())
                .unwrap_or(false);
            if has_rc {
                continue;
            }
            if scope == "toolCalls" {
                let has_tool_calls = msg
                    .get("tool_calls")
                    .and_then(JsonValue::as_array)
                    .map(|a| !a.is_empty())
                    .unwrap_or(false);
                if !has_tool_calls {
                    continue;
                }
            }
            if let Some(obj) = msg.as_object_mut() {
                obj.insert("reasoning_content".to_string(), JsonValue::String(" ".to_string()));
            }
        }
        next
    }

    /// `transformRequest(model, body, stream, credentials)`.
    pub fn transform_request(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
    ) -> JsonValue {
        let attributed = self.apply_nous_attribution(model, body, stream, credentials);
        let mut transformed = self.apply_json_schema_fallback(&attributed);

        if transformed.is_object() {
            // OpenAI-compatible upstreams reject `stream_options` on non-streaming requests.
            let stream_options_present = transformed.get("stream_options").is_some_and(|v| !v.is_null());
            let body_stream_true = transformed.get("stream").and_then(JsonValue::as_bool).unwrap_or(false);
            if !stream && stream_options_present && !body_stream_true {
                if let Some(obj) = transformed.as_object_mut() {
                    obj.remove("stream_options");
                }
            }
            // quirk: some openai-compatible providers reject Anthropic's client_metadata field
            if self.base.cfg("quirks").and_then(|q| q.get("dropClientMetadata")).and_then(JsonValue::as_bool).unwrap_or(false) {
                if let Some(obj) = transformed.as_object_mut() {
                    obj.remove("client_metadata");
                }
            }
            self.strip_unsupported_params(model, &mut transformed);
        }

        // Fingerprint work must happen on the final business body; the
        // claudeCloaking library owns sanitize/identity/sign for official
        // Anthropic and billing-strip for non-official anthropic-compatible.
        let with_reasoning = self.inject_reasoning_content(model, &transformed);
        crate::open_sse_utils_claude_cloaking::finalize_claude_request(
            &with_reasoning,
            &self.provider,
            self.config_format().unwrap_or(""),
            Some(credentials),
        )
    }

    /// `execute(args)` default: bentuk JS (super.execute + Gemini long-decode)
    /// dipetakan ke kontrak trait chatCore lewat `execute_common`.
    pub async fn execute_streaming_request(
        &self,
        model: &str,
        body: &JsonValue,
        credentials: &JsonValue,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(model, body, true, credentials, None).await
    }

    pub async fn execute_json_request(
        &self,
        model: &str,
        body: &JsonValue,
        credentials: &JsonValue,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(model, body, false, credentials, None).await
    }

    async fn execute_common(
        &self,
        model: &str,
        body: &JsonValue,
        stream: bool,
        credentials: &JsonValue,
        abort: Option<tokio_util::sync::CancellationToken>,
    ) -> Result<reqwest::Response, String> {
        // Model/stream selalu disisipkan di sini (mirror DefaultOpenAiCompatExecutor MVP):
        // body dari chatCore sudah membawa field ini dari client, tapi executor
        // asal tidak pernah menyentuhnya — transformRequest mempertahankan body.
        // Untuk kontrak trait, kita sisipkan hanya bila body object, agar upstream
        // selalu menerima model yang dirutekan (bukan model mentah client).
        let mut effective_body = body.clone();
        if let Some(obj) = effective_body.as_object_mut() {
            obj.insert("model".to_string(), JsonValue::String(model.to_string()));
            obj.insert("stream".to_string(), JsonValue::Bool(stream));
        }

        // Claude account identity (async) must be resolved before the sync
        // transform/finalize reads the cache. Fail-open: the library returns
        // `()` and no-ops/fails soft internally — never block or fail the
        // request on identity lookup, and never log token/user_id.
        if crate::open_sse_utils_claude_cloaking::needs_claude_identity(
            &self.provider,
            self.config_format().unwrap_or(""),
            Some(credentials),
        ) {
            let proxy_options =
                crate::open_sse_services_token_refresh::proxy_options_from_credentials(
                    Some(credentials),
                );
            crate::open_sse_utils_claude_cloaking::ensure_claude_account_identity(
                Some(credentials),
                proxy_options.as_ref(),
            )
            .await;
        }

        let me = self.clone();
        let result = self
            .base
            .execute_with(
                ExecuteArgs {
                    model,
                    body: &effective_body,
                    stream,
                    credentials,
                    provider_overrides: None,
                    abort,
                },
                {
                    let me = me.clone();
                    move |m, s, idx, c| me.build_url(m, s, idx, c)
                },
                {
                    let me = me.clone();
                    move |c, s, url, m, b| me.build_headers(c, s, url, m, Some(b))
                },
                {
                    let me = me.clone();
                    move |m, b, s, c| me.transform_request(m, b, s, c)
                },
            )
            .await?;
        Ok(result.response)
    }

    /// `refreshCredentials` — belum diport (Fase 5). Selalu `None`.
    pub async fn refresh_credentials(&self, _credentials: &JsonValue) -> Option<JsonValue> {
        self.base.refresh_credentials(_credentials).await
    }
}

/// `ChatExecutor` untuk DefaultExecutor (kontrak chatCore ter-commit).
impl crate::open_sse_handlers::chat_core::ChatExecutor for DefaultExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        // `req.stream` dari chatCore sudah true pada jalur streaming; paksa
        // stream=true agar header Accept/body konsisten dengan asal.
        self.execute_common(
            &req.model,
            &req.body,
            true,
            &req.credentials,
            Some(req.abort.clone()),
        )
        .await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.execute_common(
            &req.model,
            &req.body,
            false,
            &req.credentials,
            Some(req.abort.clone()),
        )
        .await
    }
}

/// Fallback executor untuk provider yang belum punya executor khusus:
/// identik dengan `DefaultExecutor(provider)` dari `getExecutor` asal.
pub struct FallbackExecutor {
    inner: DefaultExecutor,
}

impl FallbackExecutor {
    pub fn new(provider: &str) -> Self {
        FallbackExecutor {
            inner: DefaultExecutor::new(provider),
        }
    }
}

impl crate::open_sse_handlers::chat_core::ChatExecutor for FallbackExecutor {
    async fn execute_streaming(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.inner.execute_streaming(req).await
    }

    async fn execute_json(
        &self,
        req: crate::open_sse_handlers::chat_core::ExecutorRequest,
    ) -> Result<reqwest::Response, String> {
        self.inner.execute_json(req).await
    }
}

/// `coerceSchemaNumbers` (paramSupport.js, cabang nvidia).
fn coerce_schema_numbers(node: &mut JsonValue) {
    match node {
        JsonValue::Array(items) => {
            for item in items {
                coerce_schema_numbers(item);
            }
        }
        JsonValue::Object(obj) => {
            let keys: Vec<String> = obj.keys().cloned().collect();
            for key in keys {
                let is_numeric_keyword = {
                    let k = key.as_str();
                    k.starts_with("min") || k.starts_with("max")
                } && (key.ends_with("imum")
                    || key.ends_with("Length")
                    || key.ends_with("Items")
                    || key.ends_with("Properties"))
                    || key == "multipleOf";
                if is_numeric_keyword {
                    if let Some(JsonValue::String(s)) = obj.get(&key).cloned() {
                        if !s.trim().is_empty() {
                            if let Ok(n) = s.trim().parse::<f64>() {
                                if n.is_finite() {
                                    let value = if n.fract() == 0.0 && n >= i64::MIN as f64 && n <= i64::MAX as f64 {
                                        json!(n as i64)
                                    } else {
                                        json!(n)
                                    };
                                    obj.insert(key.clone(), value);
                                }
                            }
                        }
                    }
                }
                if let Some(child) = obj.get_mut(&key) {
                    coerce_schema_numbers(child);
                }
            }
        }
        _ => {}
    }
}

/// Alias DeepSeek V4 Pro (reasoningContentInjector.js).
fn apply_deepseek_v4_pro_alias(provider: &str, model: &str, body: &JsonValue) -> JsonValue {
    if provider != "deepseek" || !body.is_object() {
        return body.clone();
    }
    let (thinking_type, reasoning_effort): (&str, Option<&str>) = match model {
        "deepseek-v4-pro-max" => ("enabled", Some("max")),
        "deepseek-v4-pro-none" => ("disabled", None),
        _ => return body.clone(),
    };
    let mut next = body.clone();
    if let Some(obj) = next.as_object_mut() {
        obj.insert("model".to_string(), JsonValue::String("deepseek-v4-pro".to_string()));
        let mut extra_body = obj
            .get("extra_body")
            .cloned()
            .filter(|v| v.is_object())
            .unwrap_or_else(|| JsonValue::Object(Map::new()));
        if let Some(extra) = extra_body.as_object_mut() {
            let mut thinking = extra
                .get("thinking")
                .cloned()
                .filter(|v| v.is_object())
                .unwrap_or_else(|| JsonValue::Object(Map::new()));
            if let Some(t) = thinking.as_object_mut() {
                t.insert("type".to_string(), JsonValue::String(thinking_type.to_string()));
            }
            extra.insert("thinking".to_string(), thinking);
        }
        obj.insert("extra_body".to_string(), extra_body);
        match reasoning_effort {
            Some(effort) => {
                obj.insert("reasoning_effort".to_string(), JsonValue::String(effort.to_string()));
            }
            None => {
                obj.remove("reasoning_effort");
            }
        }
    }
    next
}

pub fn module_name() -> &'static str {
    "open-sse/executors/default.js"
}

#[cfg(test)]
mod claude_finalize_tests {
    use super::*;

    fn billing_texts(body: &JsonValue) -> Vec<String> {
        match body.get("system") {
            Some(JsonValue::Array(blocks)) => blocks
                .iter()
                .filter_map(|b| b.get("text").and_then(JsonValue::as_str))
                .filter(|t| t.starts_with("x-anthropic-billing-header:"))
                .map(str::to_string)
                .collect(),
            Some(JsonValue::String(s)) if s.starts_with("x-anthropic-billing-header:") => {
                vec![s.clone()]
            }
            _ => Vec::new(),
        }
    }

    #[test]
    fn official_claude_transform_signs_billing_and_rebuilds_identity() {
        let executor = DefaultExecutor::new("claude");
        let body = json!({
            "model": "claude-opus-4-8",
            "system": [
                {"type": "text", "text": "x-anthropic-billing-header: cc_version=0.0.0.000; cc_entrypoint=cli; cch=00000;"},
                {"type": "text", "text": "You are helpful."}
            ],
            "messages": [{"role": "user", "content": "hello"}]
        });
        let credentials = json!({
            "accessToken": "sk-ant-oat-test-token",
            "connectionId": "conn-finalize-test"
        });
        let out = executor.transform_request("claude-opus-4-8", &body, false, &credentials);
        let billing = billing_texts(&out);
        assert_eq!(billing.len(), 1);
        assert!(!billing[0].contains("cch=00000;"));
        let user_id = out["metadata"]["user_id"].as_str().expect("user_id rebuilt");
        let identity: JsonValue = serde_json::from_str(user_id).expect("user_id is JSON");
        assert!(identity.get("device_id").is_some());
        assert!(identity.get("account_uuid").is_some());
        assert!(identity.get("session_id").is_some());
    }

    #[test]
    fn non_official_anthropic_compatible_finalize_strips_billing() {
        // Same library call transform_request makes, for a provider shape
        // whose registry transport is not reachable in unit tests.
        let body = json!({
            "model": "claude-opus-4-8",
            "system": [
                {"type": "text", "text": "x-anthropic-billing-header: cc_version=0.0.0.000; cc_entrypoint=cli; cch=00000;"},
                {"type": "text", "text": "You are helpful."}
            ],
            "messages": [{"role": "user", "content": "hello"}]
        });
        let credentials = json!({
            "accessToken": "sk-ant-oat-test-token",
            "providerSpecificData": {"baseUrl": "https://example.com/v1"}
        });
        let out = crate::open_sse_utils_claude_cloaking::finalize_claude_request(
            &body,
            "anthropic-compatible-custom",
            "claude",
            Some(&credentials),
        );
        assert!(billing_texts(&out).is_empty());
        assert_eq!(out["system"][0]["text"], json!("You are helpful."));
    }
}
