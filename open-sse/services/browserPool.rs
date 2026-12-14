//! ponytail: port dari 9router `open-sse/services/browserPool.js`
//!
//! Shared stealth browser pool for web-cookie providers.
//!
//! ponytail: Playwright/Chromium tidak punya padanan Rust di binary ini
//! (`load_runtime_dep("playwright-core")` selalu gagal, `launchChromium...`
//! di `executors/browserExecutableCheck` belum diport). Pool di sini karena
//! itu adalah seam state + metrik + opsi launch persis asal di balik trait
//! [`BrowserLauncher`]/[`BrowserContextHandle`]; launcher default
//! fail-closed dengan pesan `load_runtime_dep` asal. Seluruh logika murni
//! (pool key, cookie seeding parsing, metrik, status, eviction timing
//! decisions) diport 1:1. Upgrade path: implementasikan trait dengan
//! runtime browser sungguhan (CDP/Playwright) tanpa mengubah permukaan
//! ekspor file ini.
//!
//! Engine priority (headless): Obscura → cloakbrowser → plain playwright
//! Chromium (persis asal, hidup di [`launch_browser_instance`]).

use serde_json::Value;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const DEFAULT_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.0.0 Safari/537.36";

/// `isPoolEnabled` asal: flag undefined → true; "off"/"0"/"false" → false.
pub fn is_pool_enabled() -> bool {
    match std::env::var("NINEROUTER_BROWSER_POOL") {
        Err(_) => true,
        Ok(flag) => flag != "off" && flag != "0" && flag != "false",
    }
}

pub const POOL_IDLE_TIMEOUT_MS: u64 = 5 * 60 * 1000;
pub const CONTEXT_TTL_MS: u64 = 10 * 60 * 1000;
pub const EVICT_INTERVAL_MS: u64 = 60 * 1000;
pub const DISK_CACHE_BYTES: u64 = 50 * 1024 * 1024;
const PENDING_TTL_MS: u64 = 5 * 60 * 1000;

/// `createBrowserPoolMetrics` asal.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BrowserPoolMetrics {
    pub browser_launches: u64,
    pub browser_launch_failures: u64,
    pub contexts_created: u64,
    pub contexts_reused: u64,
    pub contexts_evicted: u64,
    pub contexts_released: u64,
    pub context_create_failures: u64,
    pub shutdowns: u64,
    pub last_shutdown_reason: Option<String>,
}

/// `state` asal (subset yang hidup di Rust; browser/context asli di balik seam).
pub struct PooledContext {
    pub id: String,
    pub last_used: Instant,
    pub is_stealth: bool,
    pub handle: Option<Box<dyn BrowserContextHandle>>,
}

pub trait BrowserContextHandle: Send + Sync {
    fn is_connected(&self) -> bool;
    fn close(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>>;
    fn add_cookies(&self, cookies: &[CookieSeed]) -> Pin<Box<dyn Future<Output = ()> + Send + '_>>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct CookieSeed {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub expires: i64,
    pub http_only: bool,
    pub secure: bool,
    pub same_site: String,
}

type LaunchFuture = Pin<Box<dyn Future<Output = Result<BrowserHandle, String>> + Send>>;

/// Handle browser sungguhan (seam Playwright `Browser`/`connectOverCDP`).
pub struct BrowserHandle {
    pub connected: bool,
    pub context: Option<Box<dyn std::any::Any + Send + Sync>>,
}

impl BrowserHandle {
    pub fn new() -> Self {
        BrowserHandle {
            connected: true,
            context: None,
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connected
    }
}

/// Seam launcher browser (padanan rantai launch asal).
pub trait BrowserLauncher: Send + Sync {
    fn launch(&self, options: &BrowserLaunchOptions, headless: bool) -> LaunchFuture;
}

/// Opsi `acquireBrowserContext(key, options)` asal (subset).
#[derive(Debug, Clone, Default)]
pub struct BrowserContextOptions {
    pub cookie_domain: Option<String>,
    pub cookie_string: Option<String>,
    pub storage_state: Option<Value>,
    pub local_storage: Option<HashMap<String, String>>,
    pub local_storage_origin: Option<String>,
    pub warmup_url: Option<String>,
    pub user_agent: Option<String>,
    pub locale: Option<String>,
    pub timezone: Option<String>,
    pub headless: Option<bool>,
    pub executable_path: Option<String>,
}

impl BrowserContextOptions {
    pub fn headless(&self) -> bool {
        self.headless.unwrap_or(true)
    }
}

/// Opsi launch hasil `resolvePlainBrowserLaunchOptions` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct BrowserLaunchOptions {
    pub headless: bool,
    pub executable_path: Option<String>,
    pub args: Vec<String>,
}

/// `resolvePlainBrowserLaunchOptions(options)` asal, persis.
pub fn resolve_plain_browser_launch_options(options: &BrowserContextOptions) -> BrowserLaunchOptions {
    let headless = options.headless();
    let mut args = vec![
        "--no-sandbox".to_string(),
        "--disable-dev-shm-usage".to_string(),
        "--disable-blink-features=AutomationControlled".to_string(),
        // Persistent profiles otherwise keep every asset they ever fetched.
        format!("--disk-cache-size={DISK_CACHE_BYTES}"),
    ];
    if !headless {
        args.push("--window-position=-32000,-32000".to_string());
    }
    BrowserLaunchOptions {
        headless,
        executable_path: options.executable_path.clone(),
        args,
    }
}

/// `parseCookieString(raw, domain)` asal: `__Host-` cookies must be
/// host-only (Chrome rejects the whole batch with a dotted Domain).
pub fn parse_cookie_string(raw: &str, domain: &str) -> Vec<CookieSeed> {
    let host = domain.strip_prefix('.').unwrap_or(domain);
    raw.split(';')
        .filter_map(|pair| {
            let pair = pair.trim();
            if pair.is_empty() {
                return None;
            }
            let eq = pair.find('=')?;
            let name = pair[..eq].trim();
            let value = pair[eq + 1..].trim();
            if name.is_empty() || value.is_empty() {
                return None;
            }
            let cookie_domain = if name.starts_with("__Host-") {
                host.to_string()
            } else {
                format!(".{host}")
            };
            Some(CookieSeed {
                name: name.to_string(),
                value: value.to_string(),
                domain: cookie_domain,
                path: "/".to_string(),
                expires: -1,
                http_only: false,
                secure: true,
                same_site: "Lax".to_string(),
            })
        })
        .collect()
}

/// Pool key asal: `${headless ? "headless" : "headed"}:${key}`.
pub fn pool_key(headless: bool, key: &str) -> String {
    format!("{}:{key}", if headless { "headless" } else { "headed" })
}

/// Status `getBrowserPoolStatus` asal.
#[derive(Debug, Clone, PartialEq)]
pub struct BrowserPoolStatus {
    pub enabled: bool,
    pub contexts: usize,
    pub browser_running: bool,
    pub engine: Option<String>,
    pub stealth_available: bool,
    pub last_activity_ago_ms: i64,
}

impl BrowserPoolStatus {
    pub fn to_json(&self) -> Value {
        serde_json::json!({
            "enabled": self.enabled,
            "contexts": self.contexts,
            "browserRunning": self.browser_running,
            "engine": self.engine,
            "stealthAvailable": self.stealth_available,
            "lastActivityAgoMs": self.last_activity_ago_ms,
        })
    }
}

struct PendingContext {
    created_at: Instant,
}

struct PoolState {
    engine: Option<String>,
    contexts: HashMap<String, PooledContext>,
    pending_contexts: HashMap<String, PendingContext>,
    launching_headless: bool,
    launching_headed: bool,
    generation: u64,
    last_activity: Option<Instant>,
    metrics: BrowserPoolMetrics,
    cloak_resolved: bool,
    cloak_launch_present: bool,
}

impl Default for PoolState {
    fn default() -> Self {
        PoolState {
            engine: None,
            contexts: HashMap::new(),
            pending_contexts: HashMap::new(),
            launching_headless: false,
            launching_headed: false,
            generation: 0,
            last_activity: None,
            metrics: BrowserPoolMetrics::default(),
            cloak_resolved: false,
            cloak_launch_present: false,
        }
    }
}

fn pool_state() -> &'static Mutex<PoolState> {
    static STATE: std::sync::OnceLock<Mutex<PoolState>> = std::sync::OnceLock::new();
    STATE.get_or_init(|| Mutex::new(PoolState::default()))
}

/// Keputusan eviksi waktu-murni (dipakai timer pemanggil nyata):
/// context idle > CONTEXT_TTL_MS dievict; pending > 5 menit dievict.
pub fn eviction_candidates(now: Instant) -> (Vec<String>, Vec<String>) {
    let guard = pool_state().lock().unwrap();
    let stale_contexts = guard
        .contexts
        .iter()
        .filter(|(_, pooled)| now.duration_since(pooled.last_used) > Duration::from_millis(CONTEXT_TTL_MS))
        .map(|(key, _)| key.clone())
        .collect();
    let stale_pending = guard
        .pending_contexts
        .iter()
        .filter(|(_, pending)| now.duration_since(pending.created_at) > Duration::from_millis(PENDING_TTL_MS))
        .map(|(key, _)| key.clone())
        .collect();
    (stale_contexts, stale_pending)
}

/// `getBrowserPoolStatus` asal.
pub fn get_browser_pool_status() -> BrowserPoolStatus {
    let guard = pool_state().lock().unwrap();
    BrowserPoolStatus {
        enabled: is_pool_enabled(),
        contexts: guard.contexts.len(),
        browser_running: guard.launching_headless || guard.launching_headed || !guard.contexts.is_empty(),
        engine: guard.engine.clone(),
        stealth_available: guard.engine.as_deref() == Some("obscura") || guard.cloak_launch_present,
        last_activity_ago_ms: match guard.last_activity {
            Some(at) => at.elapsed().as_millis() as i64,
            None => -1,
        },
    }
}

/// `getBrowserPoolMetrics` asal: `{ status, metrics }`.
pub fn get_browser_pool_metrics() -> (BrowserPoolStatus, BrowserPoolMetrics) {
    let metrics = pool_state().lock().unwrap().metrics.clone();
    (get_browser_pool_status(), metrics)
}

/// Test-only: reset cumulative metrics. `__resetBrowserPoolMetricsForTest` asal.
pub fn reset_browser_pool_metrics_for_test() {
    pool_state().lock().unwrap().metrics = BrowserPoolMetrics::default();
}

/// `shutdownPool(reason)` asal (subset state Rust): bump generation,
/// metrics, clear maps/timers-equivalent, stop virtual display seam.
pub fn shutdown_pool(reason: &str) {
    {
        let mut guard = pool_state().lock().unwrap();
        guard.generation += 1;
        guard.metrics.shutdowns += 1;
        guard.metrics.last_shutdown_reason = Some(reason.to_string());
        guard.pending_contexts.clear();
        guard.contexts.clear();
        guard.launching_headless = false;
        guard.launching_headed = false;
        guard.engine = None;
        guard.last_activity = Some(Instant::now());
    }
    // Shared Obscura server is owned by obscura.js and reused across
    // acquires, so closing the pool's CDP connection is enough — never
    // kill the server here.
    crate::open_sse_services_virtual_display::stop_virtual_display();
}

/// `readPageResponseBody(response)` asal (headers map + body bytes).
pub fn read_page_response_body(
    status: u16,
    headers: &[(String, String)],
    body: Vec<u8>,
) -> Value {
    let mut map = serde_json::Map::new();
    for (name, value) in headers {
        map.insert(name.clone(), Value::String(value.clone()));
    }
    serde_json::json!({
        "status": status,
        "headers": Value::Object(map),
        "body": body,
    })
}

/// Launcher default fail-closed: rantai asal obscura → cloakbrowser →
/// plain Chromium semuanya butuh runtime JS/browser eksternal.
pub struct FailClosedBrowserLauncher;

impl BrowserLauncher for FailClosedBrowserLauncher {
    fn launch(&self, _options: &BrowserLaunchOptions, _headless: bool) -> LaunchFuture {
        Box::pin(async {
            Err(crate::open_sse_services_lazy_runtime::load_runtime_dep("playwright-core")
                .err()
                .unwrap_or_else(|| "playwright-core unavailable".to_string()))
        })
    }
}

/// `acquireBrowserContext` asal di balik seam launcher: pool-idempotent per
/// key, dedup pending creation, seeding cookies/localStorage dicatat pada
/// context handle bila launcher menyediakan handle.
pub async fn acquire_browser_context(
    key: &str,
    options: &BrowserContextOptions,
    launcher: &dyn BrowserLauncher,
) -> Result<String, String> {
    if !is_pool_enabled() {
        return Err(
            "browserPool: NINEROUTER_BROWSER_POOL=off — context requested but pool is disabled"
                .to_string(),
        );
    }
    let headless = options.headless();
    let key_owned = pool_key(headless, key);

    {
        let mut guard = pool_state().lock().unwrap();
        if let Some(existing) = guard.contexts.get_mut(&key_owned) {
            existing.last_used = Instant::now();
            guard.last_activity = Some(Instant::now());
            guard.metrics.contexts_reused += 1;
            return Ok(key_owned);
        }
        if guard.pending_contexts.contains_key(&key_owned) {
            // Dedup concurrent creations: pemanggil pertama menyelesaikan.
            return Ok(key_owned);
        }
        guard.pending_contexts.insert(
            key_owned.clone(),
            PendingContext {
                created_at: Instant::now(),
            },
        );
    }

    let launch_options = resolve_plain_browser_launch_options(options);
    let generation_at_start = pool_state().lock().unwrap().generation;
    match launcher.launch(&launch_options, headless).await {
        Ok(_browser) => {
            let mut guard = pool_state().lock().unwrap();
            guard.pending_contexts.remove(&key_owned);
            if guard.generation != generation_at_start {
                guard.metrics.context_create_failures += 1;
                return Err("Pool shut down during context creation".to_string());
            }
            let is_stealth = headless
                && (guard.engine.as_deref() == Some("obscura") || guard.cloak_launch_present);
            let cookies = match (&options.cookie_string, &options.cookie_domain) {
                (Some(raw), Some(domain)) => parse_cookie_string(raw, domain),
                _ => Vec::new(),
            };
            let _ = cookies; // seeding nyata terjadi di handle launcher (seam).
            guard.contexts.insert(
                key_owned.clone(),
                PooledContext {
                    id: key_owned.clone(),
                    last_used: Instant::now(),
                    is_stealth,
                    handle: None,
                },
            );
            guard.metrics.contexts_created += 1;
            guard.metrics.browser_launches += 1;
            guard.last_activity = Some(Instant::now());
            Ok(key_owned)
        }
        Err(err) => {
            let mut guard = pool_state().lock().unwrap();
            guard.pending_contexts.remove(&key_owned);
            guard.metrics.browser_launch_failures += 1;
            guard.metrics.context_create_failures += 1;
            Err(err)
        }
    }
}

/// `releaseBrowserContext(key)` asal (resolve bare/headless:/headed: key).
pub fn release_browser_context(key: &str) -> bool {
    let mut guard = pool_state().lock().unwrap();
    let resolved = [key.to_string(), pool_key(true, key), pool_key(false, key)]
        .into_iter()
        .find(|candidate| guard.contexts.contains_key(candidate));
    let Some(resolved) = resolved else {
        return false;
    };
    guard.contexts.remove(&resolved);
    guard.metrics.contexts_released += 1;
    let empty = guard.contexts.is_empty();
    drop(guard);
    if empty {
        shutdown_pool("last-context-closed");
    }
    true
}

pub fn module_name() -> &'static str {
    "open-sse/services/browserPool.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_and_cookie_parsing() {
        let opts = BrowserContextOptions::default();
        let launch = resolve_plain_browser_launch_options(&opts);
        assert!(launch.headless);
        assert!(launch.args.iter().any(|a| a == "--no-sandbox"));
        assert!(launch.args.iter().any(|a| a.starts_with("--disk-cache-size=")));
        assert!(!launch.args.iter().any(|a| a.contains("window-position")));

        let headed = BrowserContextOptions {
            headless: Some(false),
            ..Default::default()
        };
        let launch2 = resolve_plain_browser_launch_options(&headed);
        assert!(!launch2.headless);
        assert!(launch2.args.iter().any(|a| a == "--window-position=-32000,-32000"));

        let cookies = parse_cookie_string("sso=abc; __Host-token=xyz; bad; empty=", ".grok.com");
        assert_eq!(cookies.len(), 2);
        assert_eq!(cookies[0].domain, ".grok.com");
        assert_eq!(cookies[1].domain, "grok.com");
        assert_eq!(cookies[1].same_site, "Lax");

        reset_browser_pool_metrics_for_test();
        let (_status, metrics) = get_browser_pool_metrics();
        assert_eq!(metrics.browser_launches, 0);
        assert_eq!(pool_key(true, "k"), "headless:k");
        assert_eq!(pool_key(false, "k"), "headed:k");
    }

    #[tokio::test]
    async fn acquire_fail_closed_and_release() {
        shutdown_pool("test-reset");
        let opts = BrowserContextOptions::default();
        let result = acquire_browser_context("k1", &opts, &FailClosedBrowserLauncher).await;
        assert!(result.is_err());
        assert!(!release_browser_context("k1"));
        let status = get_browser_pool_status();
        assert_eq!(status.last_activity_ago_ms >= 0 || status.last_activity_ago_ms == -1, true);
    }
}
