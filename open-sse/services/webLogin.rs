//! ponytail: port dari 9router `open-sse/services/webLogin.js`
//!
//! Interactive web login capture for web-cookie providers. Opens a
//! persistent HEADED Chrome window at the provider's login page using a
//! per-provider profile under `<DATA_DIR>/browser-profiles/web-login/`,
//! poll until every required token is present, then serialize the cookie
//! jar as a paste-equivalent credential.
//!
//! ponytail: Playwright persistent context tidak punya padanan Rust di
//! binary ini (`load_runtime_dep` selalu gagal). Interaksi browser
//! diport sebagai seam [`WebLoginBrowser`] async; logika murni
//! (sanitize nama profil, domain match, chunk cookie NextAuth, harvest
//! readiness, busy-profile guard, daftar profil, status/cancel session)
//! persis asal dan diuji tanpa browser. Session hidup di `Mutex<HashMap>`;
//! browser default fail-closed dengan pesan `load_runtime_dep` asal.
//! Upgrade path: implementasikan seam dengan runtime browser eksternal.

use crate::open_sse_services_browser_profile_cache::{format_bytes, prune_profile_caches};
use crate::open_sse_services_web_login_config::{
    get_web_login_config, validate_cookie_value, validate_deepseek_token, CredentialFrom,
    TokenSourceType, ValidateCookieKind, ValidateTokenKind, WebLoginConfig,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Mutex, OnceLock};

pub const POLL_INTERVAL_MS: u64 = 1500;
pub const LOGIN_TIMEOUT_MS: u64 = 300000;

/// Seluruh representasi session asal: `{ status, startedAt, credential?, error? }`
/// plus `providerId`/`profile`/`cancelled` internal.
#[derive(Debug, Clone, PartialEq)]
pub struct WebLoginSession {
    pub provider_id: String,
    pub profile: String,
    pub status: String, // "running" | "success" | "error" | "cancelled" | "timeout"
    pub started_at: u64,
    pub cancelled: bool,
    pub credential: Option<String>,
    pub error: Option<String>,
}

#[derive(Default)]
struct LoginState {
    sessions: HashMap<String, WebLoginSession>,
    busy_profiles: HashMap<String, String>,
}

fn login_state() -> &'static Mutex<LoginState> {
    static STATE: OnceLock<Mutex<LoginState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(LoginState::default()))
}

/// `profileDir(profileName)` asal: `<DATA_DIR>/browser-profiles/<sanitized>`.
/// DATA_DIR dari `writable_data_dir` lokal (padanan `getWritableDataDir`).
pub fn profile_dir(profile_name: &str) -> PathBuf {
    crate::open_sse_services_lazy_runtime::writable_data_dir()
        .join("browser-profiles")
        .join(sanitize_profile_name(profile_name))
}

fn sanitize_profile_name(name: &str) -> String {
    // String(name || "").trim().replace(/[^a-zA-Z0-9_-]/g, "-").slice(0, 40)
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .take(40)
        .collect();
    if cleaned.is_empty() {
        "default".to_string()
    } else {
        cleaned
    }
}

/// `matchesDomain(cookieDomain, cookie)` asal.
pub fn matches_domain(cookie_domain: &str, cookie_domain_value: &str) -> bool {
    let want = cookie_domain.trim_start_matches('.').to_lowercase();
    let host = cookie_domain_value.trim_start_matches('.').to_lowercase();
    want.is_empty() || host == want || host.ends_with(&format!(".{want}"))
}

/// Satu cookie dari context browser (padanan `context.cookies()` Playwright).
#[derive(Debug, Clone, PartialEq)]
pub struct BrowserCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
}

/// Hasil `harvest` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct HarvestResult {
    pub ready: bool,
    pub cookie_header: String,
    pub local_storage_values: HashMap<String, String>,
}

/// Seam browser context (padanan Playwright BrowserContext).
pub trait WebLoginBrowser: Send + Sync {
    fn cookies(&self) -> Pin<Box<dyn Future<Output = Vec<BrowserCookie>> + Send + '_>>;
    fn pages_local_storage(
        &self,
    ) -> Pin<Box<dyn Future<Output = Vec<HashMap<String, String>>> + Send + '_>>;
}

/// `findCookieValue(jar, source)` asal: nilai langsung atau gabungan chunk
/// `.0/.1/…` berurutan (NextAuth/Supabase split large values).
pub fn find_cookie_value(
    jar: &HashMap<String, String>,
    source_name: &str,
    extra_names: &[&str],
) -> Option<String> {
    for name in std::iter::once(&source_name).chain(extra_names.iter()) {
        if name.is_empty() {
            continue;
        }
        if let Some(direct) = jar.get(*name) {
            if !direct.is_empty() {
                return Some(direct.clone());
            }
        }
        let mut chunks: HashMap<usize, String> = HashMap::new();
        for (cookie_name, value) in jar {
            let Some(rest) = cookie_name.strip_prefix(&format!("{name}.")) else {
                continue;
            };
            if let Ok(idx) = rest.parse::<usize>() {
                chunks.insert(idx, value.clone());
            }
        }
        let mut joined = String::new();
        let mut i = 0usize;
        while let Some(value) = chunks.get(&i) {
            joined.push_str(value);
            i += 1;
        }
        if !joined.is_empty() {
            return Some(joined);
        }
    }
    None
}

/// Read the required tokens from a live browser context (seam version of
/// `harvest`). Exported so the login flow can be exercised without a real
/// browser.
pub async fn harvest(
    browser: &dyn WebLoginBrowser,
    config: &WebLoginConfig,
) -> HarvestResult {
    let cookies: Vec<BrowserCookie> = browser
        .cookies()
        .await
        .into_iter()
        .filter(|cookie| matches_domain(config.cookie_domain, &cookie.domain))
        .collect();
    let mut jar: HashMap<String, String> = HashMap::new();
    for cookie in &cookies {
        jar.insert(cookie.name.clone(), cookie.value.clone());
    }

    let mut local_storage_values: HashMap<String, String> = HashMap::new();
    let ls_names: Vec<&str> = config
        .token_sources
        .iter()
        .filter(|s| s.source_type == TokenSourceType::LocalStorage)
        .map(|s| s.name)
        .collect();
    for page_values in browser.pages_local_storage().await {
        if let Some(first) = config.token_sources.first() {
            if local_storage_values.contains_key(first.name) {
                break;
            }
        }
        for name in &ls_names {
            if let Some(value) = page_values.get(*name) {
                local_storage_values.insert(name.to_string(), value.clone());
            }
        }
    }

    let ready = config.token_sources.iter().all(|source| {
        let value = match source.source_type {
            TokenSourceType::Cookie => find_cookie_value(&jar, source.name, &[]),
            TokenSourceType::LocalStorage => local_storage_values.get(source.name).cloned(),
        };
        // Optional sources enrich the credential without gating completion.
        if source.optional {
            return true;
        }
        let Some(value) = value.filter(|v| !v.is_empty()) else {
            return false;
        };
        if source.validate_cookie_kind != ValidateCookieKind::None {
            return validate_cookie_value(source.validate_cookie_kind, &value);
        }
        if config.validate_token != ValidateTokenKind::None {
            return validate_deepseek_token(&value);
        }
        true
    });

    let mut sorted: Vec<&BrowserCookie> =
        cookies.iter().filter(|c| !c.value.is_empty()).collect();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    let cookie_header = sorted
        .iter()
        .map(|c| format!("{}={}", c.name, c.value))
        .collect::<Vec<_>>()
        .join("; ");

    HarvestResult {
        ready,
        cookie_header,
        local_storage_values,
    }
}

/// `getWebLoginStatus(providerId)` asal.
pub fn get_web_login_status(provider_id: &str) -> Option<WebLoginSession> {
    login_state().lock().unwrap().sessions.get(provider_id).cloned()
}

/// Existing browser profiles the user can pick from (shared across providers).
pub fn list_web_login_profiles() -> Vec<String> {
    let root = crate::open_sse_services_lazy_runtime::writable_data_dir().join("browser-profiles");
    let Ok(entries) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|entry| {
            entry.file_type().map(|t| t.is_dir()).unwrap_or(false)
                && entry.file_name().to_string_lossy() != "web-login"
        })
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    names
}

/// `cancelWebLogin(providerId)` asal.
pub fn cancel_web_login(provider_id: &str) -> bool {
    let mut guard = login_state().lock().unwrap();
    match guard.sessions.get_mut(provider_id) {
        Some(session) if session.status == "running" => {
            session.cancelled = true;
            true
        }
        _ => false,
    }
}

type RunFuture = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Seam menjalankan login penuh (padanan `runLogin` + Playwright).
pub trait WebLoginRunner: Send + Sync + 'static {
    fn run_login(&self, provider_id: &str, profile: &str, config: &'static WebLoginConfig) -> RunFuture;
}

/// Runner default: fail-closed persis cabang `loadRuntimeDep` asal.
pub struct FailClosedWebLoginRunner;

impl WebLoginRunner for FailClosedWebLoginRunner {
    fn run_login(&self, provider_id: &str, _profile: &str, _config: &'static WebLoginConfig) -> RunFuture {
        let provider_id = provider_id.to_string();
        Box::pin(async move {
            let message = crate::open_sse_services_lazy_runtime::load_runtime_dep("playwright-core")
                .err()
                .unwrap_or_else(|| "playwright-core unavailable".to_string());
            let mut guard = login_state().lock().unwrap();
            if let Some(session) = guard.sessions.get_mut(&provider_id) {
                session.status = "error".to_string();
                session.error = Some(message);
            }
        })
    }
}

/// `startWebLogin(providerId, profileName)` asal. Runner dipasang pemanggil
/// agar test dapat menyuntikkan browser palsu; fire-and-forget seperti asal:
/// pemanggil mem-poll [`get_web_login_status`].
pub fn start_web_login(
    provider_id: &str,
    profile_name: Option<&str>,
    runner: &'static dyn WebLoginRunner,
) -> Result<WebLoginSession, String> {
    let config = get_web_login_config(provider_id)
        .ok_or_else(|| format!("No web-login config for provider \"{provider_id}\""))?;
    let profile = sanitize_profile_name(profile_name.unwrap_or("default"));

    {
        let mut guard = login_state().lock().unwrap();
        if let Some(existing) = guard.sessions.get(provider_id) {
            if existing.status == "running" {
                return Ok(existing.clone());
            }
        }
        if let Some(owner) = guard.busy_profiles.get(&profile) {
            return Err(format!(
                "Profile \"{profile}\" is already open for {owner} — finish that login first or pick another profile"
            ));
        }
        let session = WebLoginSession {
            provider_id: provider_id.to_string(),
            profile: profile.clone(),
            status: "running".to_string(),
            started_at: now_ms(),
            cancelled: false,
            credential: None,
            error: None,
        };
        guard.sessions.insert(provider_id.to_string(), session.clone());
        guard.busy_profiles.insert(profile.clone(), provider_id.to_string());
        let _ = config;
        // Spawn fire-and-forget dijalankan pemanggil async lewat
        // `spawn_web_login` bila tersedia; mulai sinkron di sini cukup
        // untuk guard state. Runner async dipanggil oleh pem住所.
        drop(guard);
        let provider_owned = provider_id.to_string();
        let profile_owned = profile.clone();
        let config_ref = config;
        let runner_ref: &dyn WebLoginRunner = runner;
        // Fire-and-forget: task terpisah membersihkan busy profile di akhir.
        tokio::spawn(async move {
            runner_ref.run_login(&provider_owned, &profile_owned, config_ref).await;
            login_state().lock().unwrap().busy_profiles.remove(&profile_owned);
        });
        return Ok(session);
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// `clearStaleSingletonLocks(dir)` asal (best-effort).
pub fn clear_stale_singleton_locks(dir: &Path) {
    for name in ["SingletonLock", "SingletonSocket", "SingletonCookie"] {
        let _ = std::fs::remove_file(dir.join(name));
    }
}

/// Credential akhir dari hasil harvest (logika `runLogin` asal tanpa browser):
/// `localStorageValue` → nilai mentah token pertama (JSON `value` dibuka bila
/// ada), selain itu cookie header penuh.
pub fn credential_from_harvest(config: &WebLoginConfig, found: &HarvestResult) -> String {
    match config.credential_from {
        CredentialFrom::LocalStorageValue => {
            let source = &config.token_sources[0];
            let mut val = found
                .local_storage_values
                .get(source.name)
                .cloned()
                .unwrap_or_default();
            if let Ok(parsed) = serde_json::from_str::<Value>(&val) {
                if let Some(inner) = parsed.get("value").and_then(|v| v.as_str()) {
                    val = inner.to_string();
                }
            }
            val
        }
        CredentialFrom::CookieHeader => found.cookie_header.clone(),
    }
}

/// Poll loop murni (tanpa browser): dipakai runner sungguhan dan test.
/// Mengembalikan status akhir session apa adanya.
pub async fn poll_login_until_done<F>(
    provider_id: &str,
    config: &WebLoginConfig,
    mut harvest_once: F,
) -> WebLoginSession
where
    F: FnMut() -> Pin<Box<dyn Future<Output = HarvestResult> + Send>>,
{
    let deadline = now_ms() + LOGIN_TIMEOUT_MS;
    loop {
        {
            let guard = login_state().lock().unwrap();
            if let Some(session) = guard.sessions.get(provider_id) {
                if session.cancelled {
                    let mut guard = login_state().lock().unwrap();
                    if let Some(session) = guard.sessions.get_mut(provider_id) {
                        session.status = "cancelled".to_string();
                    }
                    return guard.sessions.get(provider_id).cloned().unwrap();
                }
            }
        }
        if now_ms() >= deadline {
            let mut guard = login_state().lock().unwrap();
            if let Some(session) = guard.sessions.get_mut(provider_id) {
                session.status = "timeout".to_string();
                session.error = Some("Login window timed out after 5 minutes — try again".to_string());
            }
            return guard.sessions.get(provider_id).cloned().unwrap();
        }
        tokio::time::sleep(std::time::Duration::from_millis(POLL_INTERVAL_MS)).await;
        let found = harvest_once().await;
        if !found.ready {
            continue;
        }
        let credential = credential_from_harvest(config, &found);
        let mut guard = login_state().lock().unwrap();
        if let Some(session) = guard.sessions.get_mut(provider_id) {
            session.credential = Some(credential);
            session.status = "success".to_string();
        }
        return guard.sessions.get(provider_id).cloned().unwrap();
    }
}

/// Prune profil setelah browser tutup (dipakai runner sungguhan; persis
/// cabang `finally` asal: close → clear locks → prune bila freedBytes > 0).
pub fn finish_profile_cleanup(profile: &str) {
    let dir = profile_dir(profile);
    clear_stale_singleton_locks(&dir);
    let pruned = prune_profile_caches(&dir);
    if pruned.freed_bytes > 0 {
        tracing::info!("[webLogin] pruned {} from profile {}", format_bytes(pruned.freed_bytes), profile);
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/webLogin.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeBrowser {
        cookies: Vec<BrowserCookie>,
        pages: Vec<HashMap<String, String>>,
    }

    impl WebLoginBrowser for FakeBrowser {
        fn cookies(&self) -> Pin<Box<dyn Future<Output = Vec<BrowserCookie>> + Send + '_>> {
            let cookies = self.cookies.clone();
            Box::pin(async move { cookies })
        }
        fn pages_local_storage(
            &self,
        ) -> Pin<Box<dyn Future<Output = Vec<HashMap<String, String>>> + Send + '_>> {
            let pages = self.pages.clone();
            Box::pin(async move { pages })
        }
    }

    #[tokio::test]
    async fn harvest_and_guards() {
        let grok = get_web_login_config("grok-web").unwrap();
        let browser = FakeBrowser {
            cookies: vec![
                BrowserCookie {
                    name: "sso".to_string(),
                    value: "tok123".to_string(),
                    domain: ".grok.com".to_string(),
                },
                BrowserCookie {
                    name: "other".to_string(),
                    value: "x".to_string(),
                    domain: ".example.com".to_string(),
                },
            ],
            pages: vec![],
        };
        let found = harvest(&browser, grok).await;
        assert!(found.ready);
        assert_eq!(found.cookie_header, "sso=tok123");

        // Chunked NextAuth cookie.
        let chatgpt = get_web_login_config("chatgpt-web").unwrap();
        let browser2 = FakeBrowser {
            cookies: vec![
                BrowserCookie {
                    name: "__Secure-next-auth.session-token.0".to_string(),
                    value: "part1".to_string(),
                    domain: ".chatgpt.com".to_string(),
                },
                BrowserCookie {
                    name: "__Secure-next-auth.session-token.1".to_string(),
                    value: "part2".to_string(),
                    domain: ".chatgpt.com".to_string(),
                },
            ],
            pages: vec![],
        };
        let found2 = harvest(&browser2, chatgpt).await;
        assert!(found2.ready);

        // deepseek localStorage + validateToken.
        let deepseek = get_web_login_config("deepseek-web").unwrap();
        let browser3 = FakeBrowser {
            cookies: vec![],
            pages: vec![HashMap::from([(
                "userToken".to_string(),
                "{\"value\":\"12345678901234567890\"}".to_string(),
            )])],
        };
        let found3 = harvest(&browser3, deepseek).await;
        assert!(found3.ready);
        assert_eq!(
            credential_from_harvest(deepseek, &found3),
            "12345678901234567890"
        );

        assert_eq!(sanitize_profile_name("  My Profile!  "), "My-Profile-");
        assert_eq!(sanitize_profile_name(""), "default");
        assert!(matches_domain(".grok.com", ".grok.com"));
        assert!(matches_domain(".grok.com", "api.grok.com"));
        assert!(!matches_domain(".grok.com", "evil-grok.com"));

        // Busy profile guard + unknown provider.
        assert!(start_web_login("tidak-ada", None, &FailClosedWebLoginRunner).is_err());
        let session = start_web_login("grok-web", Some("default"), &FailClosedWebLoginRunner).unwrap();
        assert_eq!(session.status, "running");
        // Profil yang sama untuk provider lain ditolak saat masih running.
        let second = start_web_login("chatgpt-web", Some("default"), &FailClosedWebLoginRunner);
        assert!(second.is_err());
        assert!(cancel_web_login("grok-web"));
        assert!(!cancel_web_login("tidak-ada"));
        login_state().lock().unwrap().sessions.clear();
        login_state().lock().unwrap().busy_profiles.clear();
    }
}
