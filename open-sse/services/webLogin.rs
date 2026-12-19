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
//! persis asal dan diuji tanpa browser. Session hidup di `Mutex<HashMap>`.
//! Runner nyata [`CdpWebLoginRunner`] mengemudikan Chrome headed via
//! Chrome DevTools Protocol (hand-rolled di atas tokio-tungstenite);
//! [`FailClosedWebLoginRunner`] dipertahankan untuk test/fallback.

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
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};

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

/// --- CDP runner sungguhan (pengganti Playwright `launchPersistentContext`) ---
///
/// ponytail: Chrome headed dibuka sebagai proses anak dengan
/// `--remote-debugging-port=0`; endpoint ditemukan dari berkas
/// `DevToolsActivePort` di profile dir. Satu target dibuat via
/// `Target.createTarget {url}` lalu di-attach flattened; halaman http(s)
/// tambahan (popup OAuth) di-attach malas untuk localStorage. Langganan
/// hanya poll + harvest seperti asal — tidak ada injeksi input/kilik;
/// pengguna berinteraksi langsung di jendela Chrome. Upgrade path: bila
/// provider butuh klik programatik, kirim `Input.dispatchMouseEvent` lewat
/// sesi yang sama.
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

const DEVTOOLS_WAIT_MS: u64 = 30_000;
const CDP_CALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

pub struct CdpWebLoginRunner;

/// Isi `DevToolsActivePort`: baris 1 port, baris 2 path WS browser.
pub(crate) fn parse_devtools_active_port(content: &str) -> Option<(u16, String)> {
    let mut lines = content.lines();
    let port: u16 = lines.next()?.trim().parse().ok()?;
    let path = lines.next()?.trim().to_string();
    if port == 0 || path.is_empty() {
        None
    } else {
        Some((port, path))
    }
}

/// Argumen Chrome headed (tanpa `--headless`, persis asal). `--no-sandbox`
/// hanya root (Chrome menolak jalan sebagai root tanpanya; Playwright asal
/// juga menonaktifkan sandbox secara default).
fn chrome_args(profile_dir: &Path, is_root: bool) -> Vec<String> {
    // URL login dibawa `Target.createTarget`, bukan argumen launch.
    let mut args = vec![
        "--remote-debugging-port=0".to_string(),
        "--remote-debugging-address=127.0.0.1".to_string(),
        format!("--user-data-dir={}", profile_dir.display()),
        "--no-first-run".to_string(),
        "--no-default-browser-check".to_string(),
        "--disable-blink-features=AutomationControlled".to_string(),
    ];
    if is_root {
        args.push("--no-sandbox".to_string());
    }
    args
}

pub(crate) fn effective_uid_zero(status_text: &str) -> bool {
    status_text
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|v| v.split_whitespace().next())
        .map(|uid| uid == "0")
        .unwrap_or(false)
}

fn set_session_error(provider_id: &str, message: String) {
    let mut guard = login_state().lock().unwrap();
    if let Some(session) = guard.sessions.get_mut(provider_id) {
        if session.status == "running" {
            session.status = "error".to_string();
            session.error = Some(message);
        }
    }
}

pub(crate) type WsStream =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

pub(crate) struct CdpConn {
    pub(crate) ws: WsStream,
    pub(crate) next_id: u64,
}

impl CdpConn {
    /// Plain `ws://127.0.0.1` connect for loopback DevTools endpoints;
    /// error text carries no URL (loopback only, no credentials).
    pub(crate) async fn connect(url: &str) -> Result<Self, String> {
        let (ws, _) = tokio_tungstenite::connect_async(url)
            .await
            .map_err(|e| format!("Failed to connect to Chrome DevTools: {e}"))?;
        Ok(Self { ws, next_id: 0 })
    }

    pub(crate) async fn call(
        &mut self,
        method: &str,
        params: Value,
        session: Option<&str>,
    ) -> Result<Value, String> {
        match tokio::time::timeout(
            CDP_CALL_TIMEOUT,
            self.call_inner(method, params, session),
        )
        .await
        {
            Ok(result) => result,
            Err(_) => Err(format!("CDP call {method} timed out")),
        }
    }

    async fn call_inner(
        &mut self,
        method: &str,
        params: Value,
        session: Option<&str>,
    ) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        let mut msg = serde_json::json!({"id": id, "method": method, "params": params});
        if let Some(s) = session {
            msg["sessionId"] = serde_json::json!(s);
        }
        self.ws
            .send(Message::Text(msg.to_string().into()))
            .await
            .map_err(|e| format!("CDP send {method}: {e}"))?;
        loop {
            match self.ws.next().await {
                Some(Ok(Message::Text(text))) => {
                    let Ok(value) = serde_json::from_str::<Value>(text.as_str()) else {
                        continue;
                    };
                    if value.get("id").and_then(Value::as_u64) != Some(id) {
                        continue; // event atau balasan sesi lain
                    }
                    if let Some(err) = value.get("error") {
                        return Err(err
                            .get("message")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .unwrap_or_else(|| err.to_string()));
                    }
                    return Ok(value.get("result").cloned().unwrap_or(Value::Null));
                }
                Some(Ok(Message::Ping(p))) => {
                    let _ = self.ws.send(Message::Pong(p)).await;
                    continue;
                }
                Some(Ok(_)) => continue,
                Some(Err(e)) => return Err(format!("CDP recv {method}: {e}")),
                None => return Err(format!("CDP connection closed during {method}")),
            }
        }
    }
}

#[derive(Clone)]
struct CdpBrowser {
    inner: Arc<CdpBrowserInner>,
}

struct CdpBrowserInner {
    conn: tokio::sync::Mutex<CdpConn>,
    sessions: Mutex<Vec<(String, String)>>, // (targetId, sessionId)
    ls_names: Vec<String>,
    fatal: Mutex<Option<String>>,
}

impl CdpBrowserInner {
    fn record_fatal(&self, message: &str) {
        let mut slot = self.fatal.lock().unwrap();
        if slot.is_none() {
            *slot = Some(message.to_string());
        }
    }

    fn first_session(&self) -> Option<String> {
        self.sessions.lock().unwrap().first().map(|(_, s)| s.clone())
    }
}

impl WebLoginBrowser for CdpBrowser {
    fn cookies(&self) -> Pin<Box<dyn Future<Output = Vec<BrowserCookie>> + Send + '_>> {
        let inner = self.inner.clone();
        Box::pin(async move {
            let Some(session) = inner.first_session() else {
                inner.record_fatal("Chrome DevTools session unavailable while reading cookies");
                return Vec::new();
            };
            let mut conn = inner.conn.lock().await;
            let result = match conn
                .call("Network.getCookies", serde_json::json!({}), Some(&session))
                .await
            {
                Ok(v) => Ok(v),
                // Fallback setara: domain Storage browser-wide (tanpa sesi).
                Err(_) => conn.call("Storage.getCookies", serde_json::json!({}), None).await,
            };
            let result = match result {
                Ok(v) => v,
                Err(_) => {
                    inner.record_fatal(
                        "Chrome DevTools connection lost while reading cookies",
                    );
                    return Vec::new();
                }
            };
            let jar: Vec<BrowserCookie> = result
                .get("cookies")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|c| {
                            Some(BrowserCookie {
                                name: c.get("name")?.as_str()?.to_string(),
                                value: c
                                    .get("value")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default()
                                    .to_string(),
                                domain: c
                                    .get("domain")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default()
                                    .to_string(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            // Nilai cookie tidak pernah di-log; hanya jumlah.
            tracing::debug!("[webLogin] {} cookies in browser jar", jar.len());
            jar
        })
    }

    fn pages_local_storage(
        &self,
    ) -> Pin<Box<dyn Future<Output = Vec<HashMap<String, String>>> + Send + '_>> {
        let inner = self.inner.clone();
        Box::pin(async move {
            if inner.ls_names.is_empty() {
                return Vec::new();
            }
            let mut conn = inner.conn.lock().await;
            // Attach malas halaman http(s) baru (popup OAuth) — padanan
            // `context.pages()` asal.
            match conn.call("Target.getTargets", serde_json::json!({}), None).await {
                Ok(targets) => {
                    let infos = targets
                        .get("targetInfos")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    let current_ids: HashSet<String> = infos
                        .iter()
                        .filter_map(|t| t.get("targetId").and_then(Value::as_str).map(str::to_string))
                        .collect();
                    inner
                        .sessions
                        .lock()
                        .unwrap()
                        .retain(|(target_id, _)| current_ids.contains(target_id));
                    for info in &infos {
                        if info.get("type").and_then(Value::as_str) != Some("page") {
                            continue;
                        }
                        let url = info.get("url").and_then(Value::as_str).unwrap_or("");
                        if !(url.starts_with("http://") || url.starts_with("https://")) {
                            continue;
                        }
                        let Some(target_id) =
                            info.get("targetId").and_then(Value::as_str).map(str::to_string)
                        else {
                            continue;
                        };
                        let known = inner
                            .sessions
                            .lock()
                            .unwrap()
                            .iter()
                            .any(|(t, _)| *t == target_id);
                        if known {
                            continue;
                        }
                        if let Ok(attached) = conn
                            .call(
                                "Target.attachToTarget",
                                serde_json::json!({"targetId": target_id, "flatten": true}),
                                None,
                            )
                            .await
                        {
                            if let Some(session_id) =
                                attached.get("sessionId").and_then(Value::as_str)
                            {
                                let _ = conn
                                    .call(
                                        "Runtime.enable",
                                        serde_json::json!({}),
                                        Some(session_id),
                                    )
                                    .await;
                                inner
                                    .sessions
                                    .lock()
                                    .unwrap()
                                    .push((target_id, session_id.to_string()));
                            }
                        }
                    }
                }
                Err(_) => inner.record_fatal("Chrome DevTools connection lost while listing pages"),
            }
            let names = serde_json::to_string(&inner.ls_names).unwrap_or_else(|_| "[]".into());
            let expression = format!(
                "(()=>{{const o={{}};for(const n of {names}){{try{{const v=window.localStorage&&window.localStorage.getItem(n);if(v)o[n]=v;}}catch(e){{}}}}return o;}})()"
            );
            let sessions: Vec<String> = inner
                .sessions
                .lock()
                .unwrap()
                .iter()
                .map(|(_, s)| s.clone())
                .collect();
            let mut pages = Vec::new();
            for session in &sessions {
                let mut values = HashMap::new();
                if let Ok(res) = conn
                    .call(
                        "Runtime.evaluate",
                        serde_json::json!({"expression": expression, "returnByValue": true}),
                        Some(session),
                    )
                    .await
                {
                    if let Some(obj) = res
                        .get("result")
                        .and_then(|r| r.get("value"))
                        .and_then(Value::as_object)
                    {
                        for (k, v) in obj {
                            if let Some(s) = v.as_str() {
                                if !s.is_empty() {
                                    values.insert(k.clone(), s.to_string());
                                }
                            }
                        }
                    }
                }
                pages.push(values);
            }
            pages
        })
    }
}

impl WebLoginRunner for CdpWebLoginRunner {
    fn run_login(
        &self,
        provider_id: &str,
        profile: &str,
        config: &'static WebLoginConfig,
    ) -> RunFuture {
        let provider_id = provider_id.to_string();
        let profile = profile.to_string();
        Box::pin(async move { run_cdp_login(provider_id, profile, config).await })
    }
}

async fn stop_chrome(child: &mut tokio::process::Child) {
    if child.try_wait().ok().flatten().is_some() {
        return;
    }
    let waited = tokio::time::timeout(std::time::Duration::from_secs(5), child.wait()).await;
    if waited.is_err() {
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
}

/// Padanan `runLogin` asal dengan CDP: luncurkan Chrome headed persisten,
/// navigasi via `Target.createTarget`, poll `harvest` sampai token siap /
/// timeout / cancel, lalu tutup browser + bersihkan profil (cabang
/// `finally` asal). Nilai cookie tidak pernah dicatat ke log.
async fn run_cdp_login(
    provider_id: String,
    profile: String,
    config: &'static WebLoginConfig,
) {
    let Some(executable) =
        crate::open_sse_executors::browser_executable_check::resolve_system_chrome_executable()
    else {
        set_session_error(
            &provider_id,
            "No Chrome/Chromium executable found — set CHROME_PATH or install Google Chrome"
                .to_string(),
        );
        return;
    };
    let dir = profile_dir(&profile);
    if let Err(e) = std::fs::create_dir_all(&dir) {
        set_session_error(
            &provider_id,
            format!("Failed to create browser profile dir: {e}"),
        );
        return;
    }
    clear_stale_singleton_locks(&dir);
    let active_port_file = dir.join("DevToolsActivePort");
    let _ = std::fs::remove_file(&active_port_file); // berkas lama = port mati
    let is_root = std::fs::read_to_string("/proc/self/status")
        .map(|s| effective_uid_zero(&s))
        .unwrap_or(false);
    let mut child = match tokio::process::Command::new(&executable)
        .args(chrome_args(&dir, is_root))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            set_session_error(&provider_id, format!("Failed to launch Chrome: {e}"));
            return;
        }
    };

    // Tunggu endpoint DevTools (berkas ditulis Chrome saat debugging aktif).
    let (endpoint, launch_error): (Option<(u16, String)>, Option<String>) = {
        let deadline = now_ms() + DEVTOOLS_WAIT_MS;
        let mut found: Option<(u16, String)> = None;
        let mut launch_error: Option<String> = None;
        while now_ms() < deadline {
            if let Ok(Some(status)) = child.try_wait() {
                launch_error = Some(format!(
                    "Chrome exited (status {status}) before its DevTools endpoint was ready"
                ));
                break;
            }
            if let Ok(content) = std::fs::read_to_string(&active_port_file) {
                if let Some(parsed) = parse_devtools_active_port(&content) {
                    found = Some(parsed);
                    break;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        (found, launch_error)
    };
    let Some((port, ws_path)) = endpoint else {
        stop_chrome(&mut child).await;
        finish_profile_cleanup(&profile);
        set_session_error(
            &provider_id,
            launch_error.unwrap_or_else(|| {
                "Timed out waiting for the Chrome DevTools endpoint".to_string()
            }),
        );
        return;
    };

    // Sambung WS browser lalu buat + attach target login.
    let browser: CdpBrowser = {
        let url = format!("ws://127.0.0.1:{port}{ws_path}");
        let setup = async {
            let (ws, _) = tokio_tungstenite::connect_async(url.as_str())
                .await
                .map_err(|e| format!("Failed to connect to Chrome DevTools: {e}"))?;
            let mut conn = CdpConn { ws, next_id: 0 };
            let target = conn
                .call(
                    "Target.createTarget",
                    serde_json::json!({"url": config.login_url, "background": false}),
                    None,
                )
                .await?;
            let target_id = target
                .get("targetId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let attached = conn
                .call(
                    "Target.attachToTarget",
                    serde_json::json!({"targetId": target_id, "flatten": true}),
                    None,
                )
                .await?;
            let session_id = attached
                .get("sessionId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            for domain in ["Page.enable", "Network.enable", "Runtime.enable"] {
                let _ = conn
                    .call(domain, serde_json::json!({}), Some(&session_id))
                    .await;
            }
            Ok::<CdpBrowser, String>(CdpBrowser {
                inner: Arc::new(CdpBrowserInner {
                    conn: tokio::sync::Mutex::new(conn),
                    sessions: Mutex::new(vec![(target_id, session_id)]),
                    ls_names: config
                        .token_sources
                        .iter()
                        .filter(|s| s.source_type == TokenSourceType::LocalStorage)
                        .map(|s| s.name.to_string())
                        .collect(),
                    fatal: Mutex::new(None),
                }),
            })
        };
        match setup.await {
            Ok(b) => b,
            Err(e) => {
                stop_chrome(&mut child).await;
                finish_profile_cleanup(&profile);
                set_session_error(&provider_id, e);
                return;
            }
        }
    };

    let browser_for_poll = browser.clone();
    let harvest_once = move || -> Pin<Box<dyn Future<Output = HarvestResult> + Send>> {
        let b = browser_for_poll.clone();
        Box::pin(async move { harvest(&b, config).await })
    };
    poll_login_until_done(&provider_id, config, harvest_once).await;

    // Koneksi CDP yang mati di tengah meniru timeout senyap; surface-kan
    // sebagai error agar pengguna tidak menunggu pesan yang salah.
    if let Some(fatal) = browser.inner.fatal.lock().unwrap().clone() {
        let mut guard = login_state().lock().unwrap();
        if let Some(session) = guard.sessions.get_mut(&provider_id) {
            if session.status == "timeout" {
                session.status = "error".to_string();
                session.error = Some(fatal);
            }
        }
    }

    // finally asal: tutup browser → clear locks → prune cache profil.
    {
        let mut conn = browser.inner.conn.lock().await;
        let _ = conn.call("Browser.close", serde_json::json!({}), None).await;
    }
    stop_chrome(&mut child).await;
    finish_profile_cleanup(&profile);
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
                // Status bukan "running" (mis. error dari runner): berhenti
                // apa adanya, jangan ditimpa timeout/cancel.
                if session.status != "running" {
                    return session.clone();
                }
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

    #[test]
    fn devtools_active_port_parsing() {
        assert_eq!(
            parse_devtools_active_port("9222\n/devtools/browser/abc-123\n"),
            Some((9222, "/devtools/browser/abc-123".to_string()))
        );
        assert_eq!(parse_devtools_active_port(""), None);
        assert_eq!(parse_devtools_active_port("9222\n"), None);
        assert_eq!(parse_devtools_active_port("bukan-port\n/devtools/browser/x\n"), None);
        assert_eq!(parse_devtools_active_port("0\n/devtools/browser/x\n"), None);
    }

    #[test]
    fn chrome_args_headed_and_root_sandbox() {
        let dir = Path::new("/tmp/profile");
        let args = chrome_args(dir, false);
        assert!(args.iter().any(|a| a == "--remote-debugging-port=0"));
        assert!(args.iter().any(|a| a == "--user-data-dir=/tmp/profile"));
        assert!(args.iter().any(|a| a == "--no-first-run"));
        assert!(args.iter().any(|a| a == "--disable-blink-features=AutomationControlled"));
        assert!(!args.iter().any(|a| a == "--no-sandbox"));
        // Headed seperti asal: tidak ada --headless. URL login dibuka via
        // Target.createTarget, bukan argumen launch.
        assert!(!args.iter().any(|a| a.starts_with("--headless")));
        assert!(!args.iter().any(|a| a.starts_with("http")));

        let root_args = chrome_args(dir, true);
        assert!(root_args.iter().any(|a| a == "--no-sandbox"));
    }

    #[test]
    fn effective_uid_zero_parsing() {
        assert!(effective_uid_zero("Name:\t9router-rs\nUid:\t0\t0\t0\t0\n"));
        assert!(!effective_uid_zero("Name:\t9router-rs\nUid:\t1000\t1000\t1000\t1000\n"));
        assert!(!effective_uid_zero("Name:\t9router-rs\n"));
    }
}
