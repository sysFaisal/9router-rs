//! ponytail: port dari 9router `open-sse/services/projectId.js`
//!
//! Project ID Service — fetch and cache real Project IDs from Google Cloud
//! Code API instead of generating random ones.
//!
//! ponytail: fetch JS (`AbortSignal`, per-connection AbortController,
//! dedup promise) diport sebagai seam [`ProjectIdFetcher`] async + cache
//! `Mutex<HashMap>`; single-flight didedup lewat `tokio::sync::OnceCell`
//! per connectionId. Fetcher default menjalankan HTTP sungguhan dengan
//! timeout per attempt (padanan AbortController lokal JS) dan abort
//! eksternal diteruskan sebagai token check antar-attempt. Thread cleanup
//! periodik 10 menit memakai `std::thread` + flag stop (bukan
//! `setInterval.unref` JS). Konstanta endpoint/header/metadata berasal dari
//! `config/appConstants.js` asal — direplikasi sebagai konstanta lokal
//! terverifikasi di file ini karena crate `open_sse_config_app_constants`
//! yang terdaftar hanya membawa konstanta Antigravity prompt, bukan
//! CLOUD_CODE_API (gap wiring dicatat di worker_done).

use serde_json::{json, Value};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// How long a cached project ID is considered fresh (1 hour). `CACHE_TTL_MS` asal.
pub const CACHE_TTL_MS: u64 = 60 * 60 * 1000;
pub const DISCOVERY_BACKOFF_MS: u64 = 5 * 60 * 1000;
/// Abort and evict a pending fetch running longer than this (2 min). `PENDING_TTL_MS` asal.
pub const PENDING_TTL_MS: u64 = 2 * 60 * 1000;
/// Background sweep interval (10 min). `CLEANUP_INTERVAL_MS` asal.
pub const CLEANUP_INTERVAL_MS: u64 = 10 * 60 * 1000;

/// `CLOUD_CODE_API` asal (appConstants.js): loadCodeAssist/onboardUser per provider.
#[derive(Debug, Clone, Copy)]
pub struct CloudCodeEndpoints {
    pub load_code_assist: &'static str,
    pub onboard_user: &'static str,
}

pub fn cloud_code_api(provider: &str) -> CloudCodeEndpoints {
    match provider {
        // Project discovery stays on PROD — the daily host rejects these calls.
        "antigravity" => CloudCodeEndpoints {
            load_code_assist: "https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist",
            onboard_user: "https://cloudcode-pa.googleapis.com/v1internal:onboardUser",
        },
        _ => CloudCodeEndpoints {
            load_code_assist: "https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist",
            onboard_user: "https://cloudcode-pa.googleapis.com/v1internal:onboardUser",
        },
    }
}

/// `PLATFORM` / `PLUGIN_TYPE` / `IDE_TYPE` asal (appConstants.js) untuk
/// `CLIENT_METADATA` = `LOAD_CODE_ASSIST_METADATA`.
pub mod platform_enum {
    pub const UNSPECIFIED: i64 = 0;
    pub const DARWIN_AMD64: i64 = 1;
    pub const DARWIN_ARM64: i64 = 2;
    pub const LINUX_AMD64: i64 = 3;
    pub const LINUX_ARM64: i64 = 4;
    pub const WINDOWS_AMD64: i64 = 5;
}

pub mod ide_type {
    pub const UNSPECIFIED: i64 = 0;
    pub const JETSKI: i64 = 10;
    pub const ANTIGRAVITY: i64 = 9;
    pub const PLUGINS: i64 = 7;
}

pub mod plugin_type {
    pub const UNSPECIFIED: i64 = 0;
    pub const CLOUD_CODE: i64 = 1;
    pub const GEMINI: i64 = 2;
}

/// `getPlatformEnum()` asal.
pub fn get_platform_enum() -> i64 {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => platform_enum::DARWIN_ARM64,
        ("macos", _) => platform_enum::DARWIN_AMD64,
        ("linux", "aarch64") => platform_enum::LINUX_ARM64,
        ("linux", _) => platform_enum::LINUX_AMD64,
        ("windows", _) => platform_enum::WINDOWS_AMD64,
        _ => platform_enum::UNSPECIFIED,
    }
}

/// `LOAD_CODE_ASSIST_METADATA` asal / `CLIENT_METADATA` asal.
pub fn load_code_assist_metadata() -> Value {
    json!({
        "ideType": ide_type::ANTIGRAVITY,
        "platform": get_platform_enum(),
        "pluginType": plugin_type::GEMINI,
    })
}

/// `LOAD_CODE_ASSIST_HEADERS` asal.
pub fn load_code_assist_headers() -> Vec<(String, String)> {
    vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("User-Agent".to_string(), "google-api-nodejs-client/9.15.1".to_string()),
        (
            "X-Goog-Api-Client".to_string(),
            "google-cloud-sdk vscode_cloudshelleditor/0.1".to_string(),
        ),
        (
            "Client-Metadata".to_string(),
            serde_json::to_string(&load_code_assist_metadata()).unwrap_or_default(),
        ),
    ]
}

/// `ANTIGRAVITY_LOAD_CODE_ASSIST_HEADERS` asal.
pub fn antigravity_load_code_assist_headers() -> Vec<(String, String)> {
    vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        (
            "User-Agent".to_string(),
            "antigravity/hub/2.33.0 darwin/arm64".to_string(),
        ),
    ]
}

fn headers_for_provider(provider: &str) -> Vec<(String, String)> {
    if provider == "antigravity" {
        antigravity_load_code_assist_headers()
    } else {
        load_code_assist_headers()
    }
}

pub const ANTIGRAVITY_ONBOARD_ATTEMPTS: u32 = 5;
pub const ANTIGRAVITY_ONBOARD_POLL_MS: u64 = 2000;
pub const ANTIGRAVITY_ONBOARD_TIMEOUT_MS: u64 = 15000;

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
struct CacheEntry {
    project_id: String,
    fetched_at: u64,
}

#[derive(Default)]
struct ProjectIdState {
    cache: HashMap<String, CacheEntry>,
    discovery_backoff: HashMap<String, u64>,
    pending: HashMap<String, PendingFetch>,
    cleanup_started: bool,
    cleanup_stop: Arc<AtomicBool>,
}

struct PendingFetch {
    cell: Arc<tokio::sync::OnceCell<Option<String>>>,
    aborted: Arc<AtomicBool>,
    started_at: u64,
}

fn state() -> &'static Mutex<ProjectIdState> {
    static STATE: OnceLock<Mutex<ProjectIdState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(ProjectIdState::default()))
}

/// Run one sweep immediately: evict stale cache entries and abort orphaned
/// pending fetches. `cleanupNow` asal.
pub fn cleanup_now() {
    let now = now_ms();
    let mut guard = state().lock().unwrap();
    guard
        .cache
        .retain(|_, entry| now.saturating_sub(entry.fetched_at) < CACHE_TTL_MS);
    let mut stale: Vec<String> = Vec::new();
    for (id, item) in guard.pending.iter() {
        if now.saturating_sub(item.started_at) > PENDING_TTL_MS {
            item.aborted.store(true, Ordering::SeqCst);
            stale.push(id.clone());
        }
    }
    for id in stale {
        guard.pending.remove(&id);
    }
    guard.discovery_backoff.retain(|_, until| *until > now);
}

/// Start the periodic background cleanup (idempotent). Cleanup thread
/// berhenti lewat [`stop_cache_cleanup`].
pub fn start_cache_cleanup() {
    let stop = {
        let mut guard = state().lock().unwrap();
        if guard.cleanup_started {
            return;
        }
        guard.cleanup_started = true;
        guard.cleanup_stop.clone()
    };
    stop.store(false, Ordering::SeqCst);
    std::thread::spawn(move || {
        while !stop.load(Ordering::SeqCst) {
            // Tidur dalam irisan kecil agar stop_cache_cleanup responsif.
            let mut slept = 0u64;
            while slept < CLEANUP_INTERVAL_MS && !stop.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(100));
                slept += 100;
            }
            if stop.load(Ordering::SeqCst) {
                break;
            }
            cleanup_now();
        }
    });
}

/// Stop the periodic background cleanup.
pub fn stop_cache_cleanup() {
    let mut guard = state().lock().unwrap();
    guard.cleanup_started = false;
    guard.cleanup_stop.store(true, Ordering::SeqCst);
}

type FetchFuture = Pin<Box<dyn Future<Output = Option<String>> + Send>>;

/// Seam HTTP `fetchProjectId` asal. `cancelled` = signal abort eksternal.
pub trait ProjectIdFetcher: Send + Sync {
    fn fetch_project_id(
        &self,
        access_token: &str,
        provider: &str,
        cancelled: Arc<AtomicBool>,
    ) -> FetchFuture;
}

/// Fetcher HTTP sungguhan (reqwest) persis urutan `fetchProjectId` +
/// `onboardUser` asal; timeout per-attempt memakai `reqwest::Client`
/// timeout per-request.
#[derive(Debug, Default)]
pub struct HttpProjectIdFetcher;

impl ProjectIdFetcher for HttpProjectIdFetcher {
    fn fetch_project_id(
        &self,
        access_token: &str,
        provider: &str,
        cancelled: Arc<AtomicBool>,
    ) -> FetchFuture {
        let access_token = access_token.to_string();
        let provider = provider.to_string();
        Box::pin(async move {
            fetch_project_id_http(&access_token, &provider, &cancelled).await
        })
    }
}

async fn fetch_project_id_http(
    access_token: &str,
    provider: &str,
    cancelled: &AtomicBool,
) -> Option<String> {
    let endpoints = cloud_code_api(provider);
    let headers = headers_for_provider(provider);
    let client = reqwest::Client::new();
    let mut tier_id = "legacy-tier".to_string();

    let load_ok = !cancelled.load(Ordering::SeqCst);
    if load_ok {
        let mut req = client
            .post(endpoints.load_code_assist)
            .json(&json!({ "metadata": load_code_assist_metadata() }));
        for (k, v) in &headers {
            req = req.header(k.as_str(), v.as_str());
        }
        req = req.bearer_auth(access_token);
        match req.send().await {
            Ok(res) if res.status().is_success() => {
                if let Ok(data) = res.json::<Value>().await {
                    if let Some(project_id) = extract_project_id(&data) {
                        return Some(project_id);
                    }
                    if let Some(tiers) = data.get("allowedTiers").and_then(|v| v.as_array()) {
                        for tier in tiers {
                            if tier.get("isDefault").and_then(|v| v.as_bool()) == Some(true) {
                                if let Some(id) = tier.get("id").and_then(|v| v.as_str()) {
                                    if !id.trim().is_empty() {
                                        tier_id = id.trim().to_string();
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Ok(res) => {
                let status = res.status();
                let text = res.text().await.unwrap_or_default();
                tracing::warn!(
                    "[ProjectId] loadCodeAssist HTTP {status} {} — trying onboarding",
                    &text[..text.len().min(200)]
                );
            }
            Err(err) => {
                if cancelled.load(Ordering::SeqCst) {
                    return None;
                }
                tracing::warn!("[ProjectId] loadCodeAssist failed: {err} — trying onboarding");
            }
        }
    }

    onboard_user_http(access_token, &tier_id, provider, &endpoints, cancelled).await
}

async fn onboard_user_http(
    access_token: &str,
    tier_id: &str,
    provider: &str,
    endpoints: &CloudCodeEndpoints,
    cancelled: &AtomicBool,
) -> Option<String> {
    let headers = headers_for_provider(provider);
    let max_attempts: u32 = std::env::var("ONBOARD_MAX_ATTEMPTS")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|n| *n > 0)
        .unwrap_or(ANTIGRAVITY_ONBOARD_ATTEMPTS);
    let base_delay_ms: u64 = std::env::var("ONBOARD_RETRY_DELAY_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|n| *n > 0)
        .unwrap_or(ANTIGRAVITY_ONBOARD_POLL_MS);
    let attempt_timeout_ms: u64 = std::env::var("ONBOARD_TIMEOUT_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|n| *n > 0)
        .unwrap_or(ANTIGRAVITY_ONBOARD_TIMEOUT_MS);

    let req_body = json!({ "tier_id": tier_id, "metadata": load_code_assist_metadata() });
    let client = reqwest::Client::new();

    for attempt in 1..=max_attempts {
        if cancelled.load(Ordering::SeqCst) {
            return None;
        }

        let mut req = client
            .post(endpoints.onboard_user)
            .timeout(Duration::from_millis(attempt_timeout_ms))
            .json(&req_body);
        for (k, v) in &headers {
            req = req.header(k.as_str(), v.as_str());
        }
        req = req.bearer_auth(access_token);

        match req.send().await {
            Ok(res) if res.status().is_success() => {
                let data = match res.json::<Value>().await {
                    Ok(data) => data,
                    Err(_) => {
                        if attempt == max_attempts {
                            return None;
                        }
                        tokio::time::sleep(Duration::from_millis(base_delay_ms + jitter_ms())).await;
                        continue;
                    }
                };
                if data.get("done").and_then(|v| v.as_bool()) == Some(true) {
                    if let Some(project_id) = extract_project_id_from_onboard(&data) {
                        tracing::info!("[ProjectId] Successfully onboarded, project ID: {project_id}");
                        return Some(project_id);
                    }
                    // "onboardUser done but no project_id in response" → throw asal,
                    // lalu retry dengan jitter sampai attempts habis.
                    if attempt == max_attempts {
                        tracing::warn!("[ProjectId] onboardUser failed after {max_attempts} attempts: onboardUser done but no project_id in response");
                        return None;
                    }
                    tokio::time::sleep(Duration::from_millis(base_delay_ms + jitter_ms())).await;
                    continue;
                }
                tokio::time::sleep(Duration::from_millis(base_delay_ms + jitter_ms())).await;
            }
            Ok(res) => {
                let status = res.status();
                let text = res.text().await.unwrap_or_default();
                let message = format!("onboardUser HTTP {status}: {text}");
                if attempt == max_attempts {
                    tracing::warn!("[ProjectId] onboardUser failed after {max_attempts} attempts: {message}");
                    return None;
                }
                tokio::time::sleep(Duration::from_millis(base_delay_ms + jitter_ms())).await;
            }
            Err(err) => {
                if cancelled.load(Ordering::SeqCst) {
                    return None;
                }
                if err.is_timeout() {
                    // Timed-out attempt still needs the pause (asal).
                    if attempt < max_attempts {
                        tokio::time::sleep(Duration::from_millis(base_delay_ms)).await;
                    }
                    continue;
                }
                if attempt == max_attempts {
                    tracing::warn!("[ProjectId] onboardUser failed after {max_attempts} attempts: {err}");
                    return None;
                }
                tokio::time::sleep(Duration::from_millis(base_delay_ms + jitter_ms())).await;
            }
        }
    }
    None
}

fn jitter_ms() -> u64 {
    // Math.floor(Math.random() * 5000) asal.
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    nanos % 5000
}

/// Get the Project ID for a connection, with caching. Returns null on
/// failure (callers should fall back to random generation).
pub async fn get_project_id_for_connection(
    connection_id: Option<&str>,
    access_token: Option<&str>,
    provider: &str,
    fetcher: &dyn ProjectIdFetcher,
) -> Option<String> {
    let connection_id = connection_id?;
    let access_token = access_token?;
    if connection_id.is_empty() || access_token.is_empty() {
        return None;
    }

    let (cell, cancelled) = {
        let mut guard = state().lock().unwrap();
        if let Some(cached) = guard.cache.get(connection_id) {
            if now_ms().saturating_sub(cached.fetched_at) < CACHE_TTL_MS {
                return Some(cached.project_id.clone());
            }
        }
        if guard
            .discovery_backoff
            .get(connection_id)
            .map(|until| *until > now_ms())
            .unwrap_or(false)
        {
            return None;
        }
        if let Some(pending) = guard.pending.get(connection_id) {
            (pending.cell.clone(), pending.aborted.clone())
        } else {
            let cell = Arc::new(tokio::sync::OnceCell::new());
            let cancelled = Arc::new(AtomicBool::new(false));
            guard.pending.insert(
                connection_id.to_string(),
                PendingFetch {
                    cell: cell.clone(),
                    aborted: cancelled.clone(),
                    started_at: now_ms(),
                },
            );
            (cell, cancelled)
        }
    };

    if let Some(existing) = cell.get() {
        return existing.clone();
    }

    let project_id = fetcher
        .fetch_project_id(access_token, provider, cancelled)
        .await;

    {
        let mut guard = state().lock().unwrap();
        guard.pending.remove(connection_id);
        match &project_id {
            Some(id) => {
                guard.cache.insert(
                    connection_id.to_string(),
                    CacheEntry {
                        project_id: id.clone(),
                        fetched_at: now_ms(),
                    },
                );
                guard.discovery_backoff.remove(connection_id);
            }
            None => {
                guard.discovery_backoff.insert(
                    connection_id.to_string(),
                    now_ms() + DISCOVERY_BACKOFF_MS,
                );
                tracing::warn!(
                    "[ProjectId] could not fetch projectId for connection {}",
                    &connection_id[..connection_id.len().min(8)]
                );
            }
        }
    }
    let _ = cell.set(project_id.clone());
    project_id
}

/// Convenience: fetcher HTTP sungguhan.
pub async fn get_project_id_for_connection_http(
    connection_id: Option<&str>,
    access_token: Option<&str>,
    provider: &str,
) -> Option<String> {
    get_project_id_for_connection(connection_id, access_token, provider, &HttpProjectIdFetcher).await
}

/// Invalidate the cached project ID for a connection.
pub fn invalidate_project_id(connection_id: &str) {
    let mut guard = state().lock().unwrap();
    guard.cache.remove(connection_id);
    guard.discovery_backoff.remove(connection_id);
}

/// Fully remove a connection: abort any in-flight fetch and delete its
/// cached project ID.
pub fn remove_connection(connection_id: Option<&str>) {
    let Some(connection_id) = connection_id.filter(|s| !s.is_empty()) else {
        return;
    };
    let mut guard = state().lock().unwrap();
    guard.cache.remove(connection_id);
    guard.discovery_backoff.remove(connection_id);
    if let Some(pending) = guard.pending.remove(connection_id) {
        pending.aborted.store(true, Ordering::SeqCst);
    }
}

/// Extract project ID from loadCodeAssist response. `extractProjectId` asal.
pub fn extract_project_id(data: &Value) -> Option<String> {
    match data.get("cloudaicompanionProject") {
        Some(Value::String(id)) => {
            let trimmed = id.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Some(obj) => {
            let id = obj.get("id").and_then(|v| v.as_str())?;
            let trimmed = id.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        None => None,
    }
}

/// Extract project ID from onboardUser response. `extractProjectIdFromOnboard` asal.
pub fn extract_project_id_from_onboard(data: &Value) -> Option<String> {
    let project = data.get("response")?.get("cloudaicompanionProject")?;
    match project {
        Value::String(id) => {
            let trimmed = id.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        obj => {
            let id = obj.get("id").and_then(|v| v.as_str())?;
            let trimmed = id.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/projectId.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StaticFetcher(Option<String>);

    impl ProjectIdFetcher for StaticFetcher {
        fn fetch_project_id(
            &self,
            _access_token: &str,
            _provider: &str,
            _cancelled: Arc<AtomicBool>,
        ) -> FetchFuture {
            let value = self.0.clone();
            Box::pin(async move { value })
        }
    }

    #[test]
    fn extractors() {
        assert_eq!(
            extract_project_id(&json!({"cloudaicompanionProject": " proj-1 "})),
            Some("proj-1".to_string())
        );
        assert_eq!(
            extract_project_id(&json!({"cloudaicompanionProject": {"id": "proj-2"}})),
            Some("proj-2".to_string())
        );
        assert_eq!(extract_project_id(&json!({})), None);
        assert_eq!(
            extract_project_id_from_onboard(&json!({"response": {"cloudaicompanionProject": "proj-3"}})),
            Some("proj-3".to_string())
        );
        assert_eq!(extract_project_id_from_onboard(&json!({})), None);
        assert_eq!(cloud_code_api("antigravity").load_code_assist, cloud_code_api("gemini-cli").load_code_assist);
        assert_eq!(load_code_assist_metadata().get("ideType"), Some(&json!(9)));
        assert_eq!(load_code_assist_metadata().get("pluginType"), Some(&json!(2)));
    }

    #[tokio::test]
    async fn cache_and_backoff() {
        let fetcher = StaticFetcher(Some("proj-x".to_string()));
        let id = get_project_id_for_connection(Some("conn-test-1"), Some("tok"), "gemini-cli", &fetcher).await;
        assert_eq!(id.as_deref(), Some("proj-x"));
        // Second call hits cache (fetcher tidak dipanggil ulang untuk hasil sama).
        let id2 = get_project_id_for_connection(Some("conn-test-1"), Some("tok"), "gemini-cli", &fetcher).await;
        assert_eq!(id2.as_deref(), Some("proj-x"));

        let none_fetcher = StaticFetcher(None);
        assert_eq!(
            get_project_id_for_connection(Some("conn-test-2"), Some("tok"), "gemini-cli", &none_fetcher).await,
            None
        );
        // Discovery backoff: panggilan berikutnya langsung None tanpa fetch.
        assert_eq!(
            get_project_id_for_connection(Some("conn-test-2"), Some("tok"), "gemini-cli", &fetcher).await,
            None
        );

        invalidate_project_id("conn-test-1");
        remove_connection(Some("conn-test-2"));
        assert_eq!(
            get_project_id_for_connection(Some(""), Some("tok"), "gemini-cli", &fetcher).await,
            None
        );
    }
}
