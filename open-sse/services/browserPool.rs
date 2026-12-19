//! ponytail: port dari 9router `open-sse/services/browserPool.js`
//!
//! Shared stealth browser pool for web-cookie providers.
//!
//! ponytail: tier plain Chromium kini nyata sebagai [`CdpBrowserLauncher`]
//! (spawn Chrome sistem, kendali CDP hand-rolled yang dipakai ulang dari
//! `webLogin`); [`FailClosedBrowserLauncher`] dipertahankan untuk
//! test/fallback. Seluruh logika murni (pool key, cookie seeding parsing,
//! metrik, status, eviction timing decisions) diport 1:1.
//!
//! Engine priority (headless): Obscura → cloakbrowser → plain Chromium
//! (persis asal). Tier plain kini CDP sungguhan ([`CdpBrowserLauncher`]);
//! obscura/cloakbrowser tetap degrade ke plain — asal hanya mencuba
//! keduanya bila binary/modulnya terpasang, jadi bila keduanya absen
//! paritasnya penuh, bila terpasang asal memilih engine stealth sedangkan
//! di sini selalu plain Chromium (lebih mudah terdeteksi anti-bot).
//!
//! ponytail: satu proses Chrome per acquire di seam ini, bukan satu browser
//! bersama dengan banyak context Playwright seperti asal. Upgrade path:
//! pertahankan satu proses per (headless/headed) dan buat target/context
//! CDP di atasnya. Nilai cookie tidak pernah di-log (hanya jumlah).
//! Private 0700 profile dirs per launch, shared pending completion for
//! concurrent acquires of the same key, and a lazy 60s evictor started on
//! first acquire. Still no production caller yet.
//!
//! ponytail: `open_page_for_key` mengembalikan target utama sesi (satu-
//! satunya target dalam model per-proses ini, sekaligus target warmup
//! bila terpasang), bukan page baru per panggilan seperti `newPage`
//! asal; `close_page` karenanya mengakhiri sesi page context. Upgrade
//! path shared-browser (satu proses, banyak target) tidak berubah.

use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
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
    /// Padanan `warmupPage != null` asal: dalam model per-proses ini
    /// page warmup ADALAH target utama sesi (sudah dinavigasi ke
    /// `warmupUrl` saat seeding), jadi flag ini menandai "target utama
    /// sudah jadi page warmup yang termuat", bukan page terpisah.
    pub warmup_page_attached: bool,
    /// Handle CDP konkret untuk page seam (`open_page_for_key`); clone
    /// berbagi koneksi/proses dengan `handle` ter-boxed. `None` untuk
    /// launcher non-CDP (trait object tidak bisa di-downcast).
    pub cdp_handle: Option<Arc<CdpContextHandle>>,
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
    pub engine: Option<String>,
    pub context: Option<Box<dyn std::any::Any + Send + Sync>>,
}

impl BrowserHandle {
    pub fn new() -> Self {
        BrowserHandle {
            connected: true,
            engine: None,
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

#[derive(Clone)]
struct PendingCompletion {
    state: Arc<Mutex<Option<Result<String, String>>>>,
    notify: Arc<tokio::sync::Notify>,
}

impl PendingCompletion {
    fn new() -> Self {
        PendingCompletion {
            state: Arc::new(Mutex::new(None)),
            notify: Arc::new(tokio::sync::Notify::new()),
        }
    }
}

struct PendingContext {
    created_at: Instant,
    completion: PendingCompletion,
}

fn settle_pending(key: &str, completion: &PendingCompletion, result: Result<String, String>) {
    {
        let mut s = completion.state.lock().unwrap();
        if s.is_none() {
            *s = Some(result.clone());
        }
    }
    completion.notify.notify_waiters();
    let _ = pool_state().lock().unwrap().pending_contexts.remove(key);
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
    let (drained, pending) = {
        let mut guard = pool_state().lock().unwrap();
        guard.generation += 1;
        guard.metrics.shutdowns += 1;
        guard.metrics.last_shutdown_reason = Some(reason.to_string());
        let drained = std::mem::take(&mut guard.contexts);
        let pending: Vec<(String, PendingCompletion)> = guard
            .pending_contexts
            .drain()
            .map(|(key, pending)| (key, pending.completion))
            .collect();
        guard.launching_headless = false;
        guard.launching_headed = false;
        guard.engine = None;
        guard.last_activity = Some(Instant::now());
        (drained, pending)
    };
    drop(drained);
    // Pemanggil yang menunggu pembuatan context tidak boleh menggantung:
    // settle semua pending dengan error shutdown (creator yang masih jalan
    // akan gagal di generasi dan settle-nya no-op karena set-once).
    for (key, completion) in pending {
        settle_pending(
            &key,
            &completion,
            Err(format!("pool shut down ({reason})")),
        );
    }
    // Shared Obscura server is owned by obscura.js and reused across
    // acquires, so closing the pool's CDP connection is enough — never
    // kill the server here.
    crate::open_sse_services_virtual_display::stop_virtual_display();
}

/// Evict idle contexts/pending entries; handles drop outside the pool lock.
pub fn evict_idle_contexts() -> usize {
    let (stale_contexts, stale_pending) = eviction_candidates(Instant::now());
    let (removed_contexts, pending_completions): (
        Vec<PooledContext>,
        Vec<(String, PendingCompletion)>,
    ) = {
        let mut guard = pool_state().lock().unwrap();
        let mut removed: Vec<PooledContext> = Vec::new();
        for key in &stale_contexts {
            if let Some(ctx) = guard.contexts.remove(key) {
                removed.push(ctx);
            }
        }
        guard.metrics.contexts_evicted += removed.len() as u64;
        let mut pend: Vec<(String, PendingCompletion)> = Vec::new();
        for key in &stale_pending {
            if let Some(pending) = guard.pending_contexts.remove(key) {
                pend.push((key.clone(), pending.completion));
            }
        }
        (removed, pend)
    };
    let count = removed_contexts.len();
    drop(removed_contexts);
    for (key, completion) in &pending_completions {
        settle_pending(
            key,
            completion,
            Err("pool evicted pending context (idle timeout)".to_string()),
        );
    }
    count
}

static EVICTOR_STARTED: AtomicBool = AtomicBool::new(false);

fn ensure_evictor() {
    // Spawn dulu, flag belakangan: spawn yang panik (konteks runtime tidak
    // ada) tidak boleh membuat flag macet true dan evictor tak pernah mulai.
    // Dua acquire konkuren bisa spawn ganda sesaat; evict idempotent, aman.
    if !EVICTOR_STARTED.load(Ordering::SeqCst) {
        let _ = tokio::spawn(async {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                evict_idle_contexts();
            }
        });
        EVICTOR_STARTED.store(true, Ordering::SeqCst);
    }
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

/// Timeout call dispatcher untuk method pendek (padanan
/// `CDP_CALL_TIMEOUT` webLogin untuk `CdpConn::call` lama).
const CDP_DISPATCH_TIMEOUT: Duration = Duration::from_secs(10);
const CDP_DISPATCH_INIT_ERR: &str = "CDP dispatcher initialization failed";

/// Alias tipe conn lama yang dipertahankan apa adanya di struct publik
/// (konstruktor test di browserLease mengandalkan tipe ini).
type CdpConnShared = tokio::sync::Mutex<crate::open_sse_services_web_login::CdpConn>;
type CdpPending =
    HashMap<u64, (String, tokio::sync::oneshot::Sender<Result<Value, String>>)>;

/// Dispatcher per koneksi CDP: satu reader task memiliki setengah baca WS
/// dan merutekan balasan berdasarkan `id` ke oneshot receiver pemanggil;
/// pemanggil hanya memegang lock writer selama pengiriman satu frame.
/// Dengan begitu `Runtime.evaluate` yang sedang menunggu `awaitPromise`
/// (turn) tidak menghalangi frame abort dari task lain — keduanya masuk
/// lewat id yang berbeda pada WS yang sama.
///
/// ponytail: dispatcher disimpan di registry statis per alamat
/// `Arc<Mutex<CdpConn>>` (diverifikasi via `Weak::ptr_eq`, jadi alamat
/// yang ter-reuse setelah free tidak salah cocok), dan WS asli di-swap
/// keluar dari `CdpConn` sekali saat init (diganti dummy loopback yang
/// tidak pernah dipakai). `CdpConn` di webLogin tidak diubah sama sekali
/// — runner-nya memakai instan conn-nya sendiri. Upgrade path: ubah tipe
/// field `conn` menjadi dispatcher ini langsung bila konstruktor test di
/// browserLease boleh diubah.
struct CdpDispatcher {
    writer: Arc<
        tokio::sync::Mutex<
            futures_util::stream::SplitSink<
                crate::open_sse_services_web_login::WsStream,
                tokio_tungstenite::tungstenite::Message,
            >,
        >,
    >,
    pending: Arc<Mutex<CdpPending>>,
    next_id: AtomicU64,
    closed: Arc<AtomicBool>,
}

/// Rutekan satu pesan masuk ke pending berdasarkan `id`. Mengembalikan
/// `true` bila pesan adalah balasan untuk call yang sedang menunggu.
/// Event tanpa `id` dan balasan untuk id tak dikenal (mis. call yang
/// sudah timeout) dibuang — sama seperti loop baca `call_inner` lama.
fn route_cdp_reply(pending: &mut CdpPending, value: &Value) -> bool {
    let Some(id) = value.get("id").and_then(Value::as_u64) else {
        return false;
    };
    let Some((_method, tx)) = pending.remove(&id) else {
        return false;
    };
    if let Some(err) = value.get("error") {
        let _ = tx.send(Err(err
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| err.to_string())));
    } else {
        let _ = tx.send(Ok(value.get("result").cloned().unwrap_or(Value::Null)));
    }
    true
}

fn fail_all_cdp_pending(
    pending: &Arc<Mutex<CdpPending>>,
    make_err: impl Fn(&str) -> String,
) {
    let mut guard = pending.lock().unwrap();
    for (_id, (method, tx)) in guard.drain() {
        let _ = tx.send(Err(make_err(&method)));
    }
}

/// RAII guard entri `pending` satu call CDP: future `call_timed` yang
/// di-drop (mis. kalah race abort `select!`) menghapus `id`-nya sendiri
/// dari `pending`, termasuk oneshot sender di dalamnya. `id` unik per
/// call (`next_id.fetch_add` monoton), jadi remove ini tidak pernah
/// menyentuh entri call lain; remove atas id yang sudah terhapus jalur
/// reply/timeout/close adalah no-op.
/// SECURITY: `Drop` tidak panic — lock poison dipulihkan via `into_inner`.
struct PendingGuard {
    pending: Arc<Mutex<CdpPending>>,
    id: u64,
    completed: bool,
}

impl Drop for PendingGuard {
    fn drop(&mut self) {
        if !self.completed {
            self.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&self.id);
        }
    }
}

impl CdpDispatcher {
    /// Padanan `CdpConn::call` lama (timeout 10s, format error sama).
    async fn call(
        &self,
        method: &str,
        params: Value,
        session: Option<&str>,
    ) -> Result<Value, String> {
        self.call_timed(method, params, session, Some(CDP_DISPATCH_TIMEOUT))
            .await
    }

    /// Tanpa timeout transport: untuk `Runtime.evaluate` yang bisa
    /// berjalan selama turn in-page (deadline in-page + timeout sesi
    /// pemanggil yang membatasinya, bukan cap 10s ini).
    async fn call_untimed(
        &self,
        method: &str,
        params: Value,
        session: Option<&str>,
    ) -> Result<Value, String> {
        self.call_timed(method, params, session, None).await
    }

    async fn call_timed(
        &self,
        method: &str,
        params: Value,
        session: Option<&str>,
        timeout: Option<Duration>,
    ) -> Result<Value, String> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(format!("CDP connection closed during {method}"));
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst) + 1;
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.pending
            .lock()
            .unwrap()
            .insert(id, (method.to_string(), tx));
        let mut guard = PendingGuard {
            pending: self.pending.clone(),
            id,
            completed: false,
        };
        let mut msg = serde_json::json!({"id": id, "method": method, "params": params});
        if let Some(s) = session {
            msg["sessionId"] = serde_json::json!(s);
        }
        let send_result = {
            let mut writer = self.writer.lock().await;
            writer
                .send(tokio_tungstenite::tungstenite::Message::Text(
                    msg.to_string().into(),
                ))
                .await
        };
        if let Err(e) = send_result {
            self.pending.lock().unwrap().remove(&id);
            guard.completed = true;
            return Err(format!("CDP send {method}: {e}"));
        }
        // Lock writer sudah lepas di sini: menunggu balasan berdasarkan
        // id tidak menghalangi frame dari call konkuren lain.
        let result = match timeout {
            Some(limit) => match tokio::time::timeout(limit, rx).await {
                Ok(Ok(result)) => result,
                Ok(Err(_)) => Err(format!("CDP connection closed during {method}")),
                Err(_) => {
                    self.pending.lock().unwrap().remove(&id);
                    Err(format!("CDP call {method} timed out"))
                }
            },
            None => match rx.await {
                Ok(result) => result,
                Err(_) => Err(format!("CDP connection closed during {method}")),
            },
        };
        // Semua jalur selesai-normal sudah menghapus entri (reply routing,
        // timeout di atas, atau close yang menguras `pending`).
        guard.completed = true;
        result
    }
}

/// WS loopback sekali-pakai untuk mengisi `CdpConn.ws` setelah WS asli
/// diambil alih dispatcher. Tidak pernah dipakai membaca/menulis lagi
/// (semua jalur browserPool bermigrasi ke dispatcher); hanya perlu
/// menjadi `WsStream` yang valid agar swap-out berhasil.
async fn dummy_ws_stream() -> Result<crate::open_sse_services_web_login::WsStream, String> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|_| CDP_DISPATCH_INIT_ERR.to_string())?;
    let addr = listener
        .local_addr()
        .map_err(|_| CDP_DISPATCH_INIT_ERR.to_string())?;
    tokio::spawn(async move {
        if let Ok((stream, _)) = listener.accept().await {
            // Handshake lalu drop: sisi klien dummy melihat EOF, tidak
            // pernah dibaca pemanggil mana pun.
            let _ws = tokio_tungstenite::accept_async(stream).await;
        }
    });
    let (ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/"))
        .await
        .map_err(|_| CDP_DISPATCH_INIT_ERR.to_string())?;
    Ok(ws)
}

/// Ambil WS asli dari `CdpConn`, split, dan spawn reader task.
async fn spawn_cdp_dispatcher(conn: &Arc<CdpConnShared>) -> Result<Arc<CdpDispatcher>, String> {
    let dummy = dummy_ws_stream().await?;
    let (ws, seed) = {
        let mut guard = conn.lock().await;
        let ws = std::mem::replace(&mut guard.ws, dummy);
        let seed = guard.next_id;
        guard.next_id = 0;
        (ws, seed)
    };
    let (writer_half, mut reader_half) = ws.split();
    let dispatcher = Arc::new(CdpDispatcher {
        writer: Arc::new(tokio::sync::Mutex::new(writer_half)),
        pending: Arc::new(Mutex::new(HashMap::new())),
        next_id: AtomicU64::new(seed),
        closed: Arc::new(AtomicBool::new(false)),
    });
    let pending = dispatcher.pending.clone();
    let writer = dispatcher.writer.clone();
    let closed = dispatcher.closed.clone();
    tokio::spawn(async move {
        use tokio_tungstenite::tungstenite::Message;
        loop {
            match reader_half.next().await {
                Some(Ok(Message::Text(text))) => {
                    if let Ok(value) = serde_json::from_str::<Value>(text.as_str()) {
                        let mut guard = pending.lock().unwrap();
                        route_cdp_reply(&mut guard, &value);
                    }
                }
                Some(Ok(Message::Ping(payload))) => {
                    let mut writer = writer.lock().await;
                    let _ = writer.send(Message::Pong(payload)).await;
                }
                Some(Ok(_)) => continue,
                Some(Err(e)) => {
                    closed.store(true, Ordering::SeqCst);
                    fail_all_cdp_pending(&pending, |method| {
                        format!("CDP recv {method}: {e}")
                    });
                    break;
                }
                None => {
                    closed.store(true, Ordering::SeqCst);
                    fail_all_cdp_pending(&pending, |method| {
                        format!("CDP connection closed during {method}")
                    });
                    break;
                }
            }
        }
    });
    Ok(dispatcher)
}

struct CdpDispatcherEntry {
    conn: Weak<CdpConnShared>,
    dispatcher: Arc<CdpDispatcher>,
}

fn cdp_dispatcher_registry() -> &'static Mutex<HashMap<usize, CdpDispatcherEntry>> {
    static REGISTRY: std::sync::OnceLock<Mutex<HashMap<usize, CdpDispatcherEntry>>> =
        std::sync::OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cdp_dispatcher_init_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn cdp_dispatcher_lookup(
    key: usize,
    conn: &Arc<CdpConnShared>,
) -> Option<Arc<CdpDispatcher>> {
    let registry = cdp_dispatcher_registry().lock().unwrap();
    let entry = registry.get(&key)?;
    // Identitas alokasi, bukan sekadar alamat: alamat yang ter-reuse
    // setelah conn lama free tidak akan lolos `ptr_eq` terhadap Weak-nya.
    let upgraded = entry.conn.upgrade()?;
    if Arc::ptr_eq(&upgraded, conn) {
        return Some(entry.dispatcher.clone());
    }
    None
}

/// Handle satu context CDP: proses Chrome anak + koneksi WS flattened +
/// satu target page. Cookie values tidak pernah di-log (hanya jumlah).
///
/// `Clone` berbagi conn/child/`closed` (semua `Arc`): boxed handle di
/// pool dan `PooledContext::cdp_handle` adalah clone yang berbagi
/// instance yang sama, bukan pemilik proses terpisah.
#[derive(Clone)]
pub struct CdpContextHandle {
    pub conn: Arc<tokio::sync::Mutex<crate::open_sse_services_web_login::CdpConn>>,
    pub session_id: String,
    pub target_id: String,
    pub browser_context_id: Option<String>,
    pub child: Arc<Mutex<Option<tokio::process::Child>>>,
    pub profile_dir: PathBuf,
    pub closed: Arc<AtomicBool>,
}

impl CdpContextHandle {
    /// Dispatcher multiplexing untuk koneksi ini, dibuat malas sekali
    /// (init diserialkan lock khusus; pemanggil konkuren menunggu init
    /// lalu berbagi dispatcher yang sama).
    async fn dispatcher(&self) -> Result<Arc<CdpDispatcher>, String> {
        let key = Arc::as_ptr(&self.conn) as usize;
        if let Some(existing) = cdp_dispatcher_lookup(key, &self.conn) {
            return Ok(existing);
        }
        let _guard = cdp_dispatcher_init_lock().lock().await;
        if let Some(existing) = cdp_dispatcher_lookup(key, &self.conn) {
            return Ok(existing);
        }
        let dispatcher = spawn_cdp_dispatcher(&self.conn).await?;
        cdp_dispatcher_registry().lock().unwrap().insert(
            key,
            CdpDispatcherEntry {
                conn: Arc::downgrade(&self.conn),
                dispatcher: dispatcher.clone(),
            },
        );
        Ok(dispatcher)
    }

    /// Emulation padanan `browser.newContext({userAgent, locale,
    /// timezoneId, viewport})` asal. Error dipropagasi.
    pub async fn apply_emulation(&self, options: &BrowserContextOptions) -> Result<(), String> {
        let locale = options.locale.as_deref().unwrap_or("en-US");
        let dispatcher = self.dispatcher().await?;
        dispatcher
            .call(
                "Emulation.setUserAgentOverride",
                serde_json::json!({
                    "userAgent": options.user_agent.as_deref().unwrap_or(DEFAULT_USER_AGENT),
                    "acceptLanguage": locale,
                }),
                Some(&self.session_id),
            )
            .await?;
        dispatcher
            .call(
                "Emulation.setLocaleOverride",
                serde_json::json!({"locale": locale}),
                Some(&self.session_id),
            )
            .await?;
        dispatcher
            .call(
                "Emulation.setTimezoneOverride",
                serde_json::json!({"timezoneId": options.timezone.as_deref().unwrap_or("America/New_York")}),
                Some(&self.session_id),
            )
            .await?;
        dispatcher
            .call(
                "Emulation.setDeviceMetricsOverride",
                serde_json::json!({"width": 1280, "height": 800, "deviceScaleFactor": 1, "mobile": false}),
                Some(&self.session_id),
            )
            .await?;
        Ok(())
    }

    /// Konkret `Network.setCookies` per [`CookieSeed`] (versi trait menelan
    /// error): name/value/domain/path selalu; `expires` hanya bila > 0
    /// (expires=0 would fail the whole batch); httpOnly/secure selalu;
    /// `sameSite` hanya nilai dikenal CDP.
    pub async fn add_cookies(&self, cookies: &[CookieSeed]) -> Result<(), String> {
        if cookies.is_empty() {
            return Ok(());
        }
        let params_cookies: Vec<Value> = cookies
            .iter()
            .map(|c| {
                let mut obj = serde_json::Map::new();
                obj.insert("name".to_string(), Value::String(c.name.clone()));
                obj.insert("value".to_string(), Value::String(c.value.clone()));
                obj.insert("domain".to_string(), Value::String(c.domain.clone()));
                obj.insert("path".to_string(), Value::String(c.path.clone()));
                if c.expires > 0 {
                    obj.insert("expires".to_string(), serde_json::json!(c.expires));
                }
                obj.insert("httpOnly".to_string(), Value::Bool(c.http_only));
                obj.insert("secure".to_string(), Value::Bool(c.secure));
                if matches!(c.same_site.as_str(), "Lax" | "Strict" | "None") {
                    obj.insert("sameSite".to_string(), Value::String(c.same_site.clone()));
                }
                Value::Object(obj)
            })
            .collect();
        let dispatcher = self.dispatcher().await?;
        dispatcher
            .call(
                "Network.setCookies",
                serde_json::json!({"cookies": params_cookies}),
                Some(&self.session_id),
            )
            .await?;
        tracing::debug!("[browserPool] seeded {} cookies", cookies.len());
        Ok(())
    }

    /// Padanan `context.addInitScript` asal: skrip ter-guard origin
    /// didaftarkan via `Page.addScriptToEvaluateOnNewDocument` (berlaku di
    /// navigasi berikutnya, mis. warmup). Kegagalan registrasi init-script
    /// menggagalkan seeding, persis `addInitScript` asal yang melempar.
    pub async fn seed_local_storage(
        &self,
        origin: &str,
        entries: &[(String, String)],
    ) -> Result<(), String> {
        if entries.is_empty() {
            return Ok(());
        }
        let origin_json = serde_json::to_string(origin).unwrap_or_else(|_| "\"\"".to_string());
        let mut entries_map = serde_json::Map::new();
        for (k, v) in entries {
            entries_map.insert(k.clone(), Value::String(v.clone()));
        }
        let entries_json = serde_json::to_string(&Value::Object(entries_map))
            .map_err(|e| e.to_string())?;
        let mut source = String::from("if(window.location.origin===");
        source.push_str(&origin_json);
        source.push_str("){for(const [k,v] of Object.entries(");
        source.push_str(&entries_json);
        source.push_str(")){try{window.localStorage.setItem(k,v)}catch{}}}");
        let dispatcher = self.dispatcher().await?;
        dispatcher
            .call(
                "Page.addScriptToEvaluateOnNewDocument",
                serde_json::json!({"source": source}),
                Some(&self.session_id),
            )
            .await?;
        Ok(())
    }

    /// Navigasi warmup best-effort (padanan `createWarmupPage`: kegagalan
    /// navigasi ditelan, tidak pernah menggagalkan pembuatan context).
    pub async fn navigate_warmup(&self, url: &str) {
        if let Ok(dispatcher) = self.dispatcher().await {
            let _ = dispatcher
                .call(
                    "Page.navigate",
                    serde_json::json!({"url": url}),
                    Some(&self.session_id),
                )
                .await;
        }
        tokio::time::sleep(Duration::from_millis(1500)).await;
    }

    /// Inti `Runtime.evaluate` untuk page seam: `awaitPromise` +
    /// `returnByValue` + `userGesture` pada sesi target utama.
    /// Error `exceptionDetails` SELALU generik konstan: deskripsi
    /// exception dikendalikan halaman (bisa memuat nilai prompt,
    /// localStorage, atau materi sesi) dan string error mengalir ke
    /// respons API klien — truncation bukan sanitasi. Expression/arg
    /// juga tidak pernah disertakan. Error transport generik tanpa nilai.
    ///
    /// Lewat dispatcher: lock writer hanya dipegang selama pengiriman
    /// frame, lalu respons ditunggu berdasarkan `id` tanpa lock apa pun
    /// — evaluate abort konkuren bisa menyela di tengah turn. Tanpa
    /// timeout transport (turn dibatasi deadline in-page + timeout sesi
    /// pemanggil; cap 10s `CdpConn::call` lama akan membunuh turn
    /// panjang sebelum deadline in-pagenya tercapai).
    async fn evaluate_inner(&self, expression: &str) -> Result<Value, String> {
        let dispatcher = self
            .dispatcher()
            .await
            .map_err(|_| "Runtime.evaluate failed".to_string())?;
        let res = dispatcher
            .call_untimed(
                "Runtime.evaluate",
                serde_json::json!({
                    "expression": expression,
                    "awaitPromise": true,
                    "returnByValue": true,
                    "userGesture": true,
                }),
                Some(&self.session_id),
            )
            .await
            .map_err(|_| "Runtime.evaluate failed".to_string())?;
        if res.get("exceptionDetails").is_some() {
            return Err("Runtime.evaluate failed".to_string());
        }
        Ok(res
            .get("result")
            .and_then(|r| r.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }

    /// Evaluasi expression arbitrer di page utama (bridge `firstParty`
    /// adapter). Lihat [`Self::evaluate_inner`] untuk sanitasi error.
    pub async fn evaluate(&self, expression: String) -> Result<Value, String> {
        self.evaluate_inner(&expression).await
    }

    /// Panggil fungsi JS `fn_source` (sumber fungsi dari pemanggil)
    /// dengan satu argumen yang di-embed sebagai JSON: `(fn)(arg_json)`.
    /// Lihat [`Self::evaluate_inner`] untuk sanitasi error.
    pub async fn evaluate_with_arg(&self, fn_source: String, arg: Value) -> Result<Value, String> {
        let arg_json =
            serde_json::to_string(&arg).map_err(|_| "Runtime.evaluate failed".to_string())?;
        let expression = format!("({fn_source})({arg_json})");
        self.evaluate_inner(&expression).await
    }

    /// Jalur abort eksplisit: panggil `abort_fn_source` dengan satu arg
    /// JSON sama seperti [`Self::evaluate_with_arg`], tetapi dimaksudkan
    /// dipanggil dari task lain saat turn evaluate masih in-flight.
    /// Sejak dispatcher, frame abort tidak menunggu turn selesai — ia
    /// terkirim sesegera lock writer bebas (hanya selama satu frame
    /// lain) dan di eksekusi page saat main thread menerima giliran
    /// antar-`await` driver turn. Lihat [`Self::evaluate_inner`] untuk
    /// sanitasi error.
    pub async fn evaluate_abort(
        &self,
        abort_fn_source: String,
        arg: Value,
    ) -> Result<Value, String> {
        let arg_json =
            serde_json::to_string(&arg).map_err(|_| "Runtime.evaluate failed".to_string())?;
        let expression = format!("({abort_fn_source})({arg_json})");
        self.evaluate_inner(&expression).await
    }

    /// Evaluate expression abort arbitrer; callable konkuren dengan
    /// evaluate turn mana pun pada handle yang sama (lihat
    /// [`Self::evaluate_abort`]). Lihat [`Self::evaluate_inner`] untuk
    /// sanitasi error.
    pub async fn abort_evaluate(&self, expression: String) -> Result<Value, String> {
        self.evaluate_inner(&expression).await
    }

    /// URL page utama saat ini (`window.location.href`). Semua
    /// kegagalan menjadi Err generik values-free.
    pub async fn page_url(&self) -> Result<String, String> {
        let value = self
            .evaluate_inner("window.location.href")
            .await
            .map_err(|_| "page_url: failed to read current page URL".to_string())?;
        value
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| "page_url: failed to read current page URL".to_string())
    }

    /// Padanan `page.goto(url)` Playwright: `Page.navigate` lalu poll
    /// `document.readyState` sampai "interactive"/"complete" (100ms).
    /// Kegagalan navigate diteruskan sebagai Err (tidak ditelan seperti
    /// [`Self::navigate_warmup`]); pesan generik tanpa URL/nilai — URL
    /// di sini URL page publik, tetap tidak di-echo.
    pub async fn goto(&self, url: &str, timeout_ms: u64) -> Result<(), String> {
        {
            let dispatcher = self
                .dispatcher()
                .await
                .map_err(|_| "page navigation failed".to_string())?;
            let res = dispatcher
                .call(
                    "Page.navigate",
                    serde_json::json!({"url": url}),
                    Some(&self.session_id),
                )
                .await
                .map_err(|_| "page navigation failed".to_string())?;
            let failed = res
                .get("errorText")
                .and_then(Value::as_str)
                .is_some_and(|t| !t.is_empty());
            if failed {
                return Err("page navigation failed".to_string());
            }
        }
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        loop {
            if let Ok(state) = self.evaluate_inner("document.readyState").await {
                if matches!(state.as_str(), Some("interactive") | Some("complete")) {
                    return Ok(());
                }
            }
            if Instant::now() >= deadline {
                return Err("page navigation timed out".to_string());
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Tutup page via `Target.closeTarget` pada koneksi parent (tanpa
    /// sesi), best-effort: semua error ditelan.
    ///
    /// ponytail: model per-proses kita hanya punya satu target (target
    /// utama sesi ini), jadi menutupnya pada dasarnya mengakhiri sesi
    /// page context ini; flag `closed` sengaja tidak disentuh —
    /// pembersihan proses/profil tetap milik `close_inner`/`Drop`.
    /// Upgrade path: target page terpisah per `openPage` di atas satu
    /// proses bersama.
    pub async fn close_page(&self) {
        if let Ok(dispatcher) = self.dispatcher().await {
            let _ = dispatcher
                .call(
                    "Target.closeTarget",
                    serde_json::json!({"targetId": self.target_id}),
                    None,
                )
                .await;
        }
    }

    /// Padanan `page.isClosed()`: flag closed atau proses anak mati
    /// (logika `is_connected` yang sama, dinegasikan).
    pub fn is_closed_page(&self) -> bool {
        !<Self as BrowserContextHandle>::is_connected(self)
    }

    async fn close_inner(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Ok(dispatcher) = self.dispatcher().await {
            let _ = dispatcher
                .call("Browser.close", serde_json::json!({}), None)
                .await;
        }
        // Ambil Child keluar dari lock dulu: guard tidak boleh hidup
        // melewati await wait() (future harus Send).
        let owned_child = match self.child.lock() {
            Ok(mut guard) => guard.take(),
            Err(_) => None,
        };
        if let Some(mut child) = owned_child {
            let _ = child.start_kill();
            let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
        }
        let _ = std::fs::remove_dir_all(&self.profile_dir);
    }
}

impl Drop for CdpContextHandle {
    /// Jalur pool sinkron (release/shutdown/evict) melepas handle tanpa
    /// sempat `close()` async: bunuh proses + hapus profil temp di sini.
    ///
    /// Clone berbagi `closed` (`Arc<AtomicBool>`): bila `close_inner`
    /// sudah swap true (dan membunuh proses), Drop clone mana pun
    /// sesudahnya no-op — benar. Bila TIDAK ada `close_inner`, Drop
    /// PERTAMA yang membunuh proses + menghapus profil walau clone
    /// lain masih hidup — risiko yang sama seperti model single-owner
    /// sebelumnya; pemegang clone harus menganggap sesi mati setelah
    /// drop pertama (mis. pool melepas context yang page-nya masih
    /// dipegang adapter).
    fn drop(&mut self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Ok(mut child) = self.child.try_lock() {
            if let Some(child) = child.as_mut() {
                let _ = child.start_kill();
            }
        }
        let _ = std::fs::remove_dir_all(&self.profile_dir);
    }
}

impl BrowserContextHandle for CdpContextHandle {
    fn is_connected(&self) -> bool {
        if self.closed.load(Ordering::SeqCst) {
            return false;
        }
        match self.child.lock() {
            Ok(mut child) => match child.as_mut() {
                Some(child) => matches!(child.try_wait(), Ok(None)),
                None => false,
            },
            Err(_) => false,
        }
    }

    fn close(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async move { self.close_inner().await })
    }

    fn add_cookies(&self, cookies: &[CookieSeed]) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        let cookies = cookies.to_vec();
        Box::pin(async move {
            let count = cookies.len();
            if let Err(e) = self.add_cookies(&cookies).await {
                tracing::warn!("[browserPool] failed to seed {count} cookies: {e}");
            }
        })
    }
}

/// Argumen spawn tier plain: flag debugging + profil temp + `options.args`
/// + `--headless=new` bila headless + `--no-sandbox` bila root.
pub(crate) fn cdp_spawn_args(
    options: &BrowserLaunchOptions,
    profile: &Path,
    headless: bool,
    is_root: bool,
) -> Vec<String> {
    let mut args = vec![
        "--remote-debugging-port=0".to_string(),
        "--remote-debugging-address=127.0.0.1".to_string(),
        format!("--user-data-dir={}", profile.display()),
        "--no-first-run".to_string(),
        "--no-default-browser-check".to_string(),
    ];
    args.extend(options.args.iter().cloned());
    if headless {
        args.push("--headless=new".to_string());
    }
    if is_root && !args.iter().any(|a| a == "--no-sandbox") {
        args.push("--no-sandbox".to_string());
    }
    args
}

static PROFILE_COUNTER: AtomicU64 = AtomicU64::new(0);

fn profile_seed(counter: u64) -> u64 {
    use std::io::Read;
    let mut buf = [0u8; 8];
    if let Ok(mut file) = std::fs::File::open("/dev/urandom") {
        if file.read_exact(&mut buf).is_ok() {
            return u64::from_le_bytes(buf) ^ counter;
        }
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    nanos ^ ((std::process::id() as u64) << 32) ^ PROFILE_COUNTER.load(Ordering::SeqCst)
}

fn create_private_profile_dir() -> Result<PathBuf, String> {
    for _attempt in 0..16 {
        let counter = PROFILE_COUNTER.fetch_add(1, Ordering::SeqCst);
        let seed = profile_seed(counter);
        let path = std::env::temp_dir().join(format!(
            "9router-rs-browserpool-{}-{counter}-{seed:016x}",
            std::process::id()
        ));
        #[cfg(unix)]
        let result = {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new().mode(0o700).create(&path)
        };
        #[cfg(not(unix))]
        let result = std::fs::create_dir(&path);
        match result {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Failed to create browser profile dir: {e}")),
        }
    }
    Err("Failed to create browser profile dir: exhausted retries".to_string())
}

/// Origin (`scheme://host[:port]`) dari URL via `url::Url` origin
/// ascii_serialization, untuk guard init-script localStorage.
/// `None` bila parse gagal atau origin opaque (`"null"`, mis. `about:blank`).
pub(crate) fn origin_of(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let origin = parsed.origin().ascii_serialization();
    if origin == "null" || origin.is_empty() {
        None
    } else {
        Some(origin)
    }
}

/// Cookie dari Playwright `storageState` (`{cookies:[...]}`): entri tanpa
/// name/value/domain di-skip; `expires` default -1, path default "/".
pub(crate) fn storage_state_cookies(state: &Value) -> Vec<CookieSeed> {
    let Some(cookies) = state.get("cookies").and_then(Value::as_array) else {
        return Vec::new();
    };
    cookies
        .iter()
        .filter_map(|c| {
            Some(CookieSeed {
                name: c.get("name")?.as_str()?.to_string(),
                value: c.get("value")?.as_str()?.to_string(),
                domain: c.get("domain")?.as_str()?.to_string(),
                path: c
                    .get("path")
                    .and_then(Value::as_str)
                    .unwrap_or("/")
                    .to_string(),
                expires: c
                    .get("expires")
                    .and_then(Value::as_i64)
                    .or_else(|| c.get("expires").and_then(Value::as_f64).map(|f| f as i64))
                    .unwrap_or(-1),
                http_only: c.get("httpOnly").and_then(Value::as_bool).unwrap_or(false),
                secure: c.get("secure").and_then(Value::as_bool).unwrap_or(false),
                same_site: c
                    .get("sameSite")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect()
}

/// Entry localStorage dari Playwright `storageState`
/// (`{origins:[{origin, localStorage:[{name,value}]}]}`) sebagai
/// `(origin, name, value)`; entri tanpa origin/name/value di-skip.
pub(crate) fn storage_state_local_storage(state: &Value) -> Vec<(String, String, String)> {
    let Some(origins) = state.get("origins").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in origins {
        let Some(origin) = entry.get("origin").and_then(Value::as_str) else {
            continue;
        };
        let Some(items) = entry.get("localStorage").and_then(Value::as_array) else {
            continue;
        };
        for item in items {
            if let (Some(name), Some(value)) = (
                item.get("name").and_then(Value::as_str),
                item.get("value").and_then(Value::as_str),
            ) {
                out.push((origin.to_string(), name.to_string(), value.to_string()));
            }
        }
    }
    out
}

/// Launcher tier plain: spawn Chrome/Chromium sistem dan kendalikan via CDP.
pub struct CdpBrowserLauncher;

pub fn default_browser_launcher() -> CdpBrowserLauncher {
    CdpBrowserLauncher
}

impl BrowserLauncher for CdpBrowserLauncher {
    fn launch(&self, options: &BrowserLaunchOptions, headless: bool) -> LaunchFuture {
        let options = options.clone();
        Box::pin(async move {
            use crate::open_sse_services_web_login::{effective_uid_zero, parse_devtools_active_port, CdpConn};
            let executable: PathBuf = match options
                .executable_path
                .as_deref()
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
            {
                Some(p) => p,
                None => match crate::open_sse_executors::browser_executable_check::resolve_system_chrome_executable() {
                    Some(p) => p,
                    None => {
                        return Err("chromium.launch: Executable doesn't exist — \
                            install a system Chrome/Chromium or run playwright install"
                            .to_string())
                    }
                },
            };
            let profile_dir = create_private_profile_dir()?;
            let active_port_file = profile_dir.join("DevToolsActivePort");
            let is_root = std::fs::read_to_string("/proc/self/status")
                .map(|s| effective_uid_zero(&s))
                .unwrap_or(false);
            // Headed tanpa X server (Docker/VPS polos): Xvfb privat seperti
            // asal (`ensureVirtualDisplay`); errornya menggagalkan launch.
            let display: Option<String> = if headless {
                None
            } else {
                let vd_deps =
                    crate::open_sse_services_virtual_display::EnsureVirtualDisplayDeps::new();
                match crate::open_sse_services_virtual_display::ensure_virtual_display(&vd_deps)
                    .await
                {
                    Ok(d) => d,
                    Err(e) => {
                        let _ = std::fs::remove_dir_all(&profile_dir);
                        return Err(e.to_string());
                    }
                }
            };
            let mut command = tokio::process::Command::new(&executable);
            command
                .args(cdp_spawn_args(&options, &profile_dir, headless, is_root))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true);
            if let Some(d) = display {
                command.env("DISPLAY", d);
            }
            let mut child = match command.spawn() {
                Ok(c) => c,
                Err(e) => {
                    let _ = std::fs::remove_dir_all(&profile_dir);
                    return Err(format!("Failed to launch Chrome: {e}"));
                }
            };

            // Poll endpoint DevTools ≤30s (250ms), keluar awal bila proses mati.
            let endpoint: (u16, String) = {
                let deadline = Instant::now() + Duration::from_millis(30_000);
                let mut found: Option<(u16, String)> = None;
                while found.is_none() {
                    if let Ok(Some(status)) = child.try_wait() {
                        let _ = std::fs::remove_dir_all(&profile_dir);
                        return Err(format!(
                            "Chromium exited before DevToolsActivePort appeared (status {status})"
                        ));
                    }
                    if let Ok(content) = std::fs::read_to_string(&active_port_file) {
                        found = parse_devtools_active_port(&content);
                    }
                    if found.is_some() {
                        break;
                    }
                    if Instant::now() >= deadline {
                        let _ = child.kill().await;
                        let _ = child.wait().await;
                        let _ = std::fs::remove_dir_all(&profile_dir);
                        return Err("Timed out waiting for the Chrome DevTools endpoint".to_string());
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
                found.unwrap()
            };
            let (port, ws_path) = endpoint;

            let setup = async {
                let url = format!("ws://127.0.0.1:{port}{ws_path}");
                let mut conn = CdpConn::connect(&url).await?;
                // BrowserContext terisolasi bila didukung; fallback ke
                // target browser default bila pembuatan context gagal.
                let browser_context_id = match conn
                    .call(
                        "Target.createBrowserContext",
                        serde_json::json!({"disposeOnDetach": true}),
                        None,
                    )
                    .await
                {
                    Ok(v) => v
                        .get("browserContextId")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    Err(_) => None,
                };
                let mut target_params = serde_json::json!({"url": "about:blank", "background": true});
                if let Some(ctx) = &browser_context_id {
                    target_params["browserContextId"] = serde_json::json!(ctx);
                }
                let target = conn.call("Target.createTarget", target_params, None).await?;
                let target_id = target
                    .get("targetId")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "CDP Target.createTarget returned no targetId".to_string())?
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
                    .ok_or_else(|| "CDP Target.attachToTarget returned no sessionId".to_string())?
                    .to_string();
                conn.call("Page.enable", serde_json::json!({}), Some(&session_id)).await?;
                conn.call("Network.enable", serde_json::json!({}), Some(&session_id)).await?;
                let _ = conn
                    .call("Runtime.enable", serde_json::json!({}), Some(&session_id))
                    .await;
                Ok::<(CdpConn, String, String, Option<String>), String>((
                    conn,
                    session_id,
                    target_id,
                    browser_context_id,
                ))
            };
            let (conn, session_id, target_id, browser_context_id) = match setup.await {
                Ok(pair) => pair,
                Err(e) => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    let _ = std::fs::remove_dir_all(&profile_dir);
                    return Err(e);
                }
            };

            let handle = CdpContextHandle {
                conn: Arc::new(tokio::sync::Mutex::new(conn)),
                session_id,
                target_id,
                browser_context_id,
                child: Arc::new(Mutex::new(Some(child))),
                profile_dir,
                closed: Arc::new(AtomicBool::new(false)),
            };
            Ok(BrowserHandle {
                connected: true,
                engine: Some("chromium".to_string()),
                context: Some(Box::new(handle) as Box<dyn std::any::Any + Send + Sync>),
            })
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
    ensure_evictor();
    let headless = options.headless();
    let key_owned = pool_key(headless, key);

    // Jalur waiter dibaca di dalam lock lalu ditunggu DI LUAR scope lock:
    // MutexGuard PoolState tidak Send dan tidak boleh hidup melewati await.
    let waiter_completion: Option<PendingCompletion> = {
        let mut guard = pool_state().lock().unwrap();
        if let Some(existing) = guard.contexts.get_mut(&key_owned) {
            existing.last_used = Instant::now();
            guard.last_activity = Some(Instant::now());
            guard.metrics.contexts_reused += 1;
            return Ok(key_owned);
        }
        match guard.pending_contexts.get(&key_owned) {
            // Dedup concurrent creations: pemanggil pertama menyelesaikan;
            // waiters share its completion instead of returning a key whose
            // context may not exist yet.
            Some(pending) => Some(pending.completion.clone()),
            None => None,
        }
    };
    if let Some(pending_completion) = waiter_completion {
        loop {
            let notified = pending_completion.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if let Some(r) = pending_completion.state.lock().unwrap().clone() {
                return r;
            }
            notified.await;
        }
    }
    let completion = PendingCompletion::new();
    enum CreatorOrWaiter {
        Creator,
        Waiter(PendingCompletion),
    }
    let creator_or_waiter = {
        let mut guard = pool_state().lock().unwrap();
        // Cek ulang di bawah lock kedua: creator lain mungkin menang lomba
        // antara pembacaan waiter dan insert ini.
        if let Some(existing) = guard.contexts.get_mut(&key_owned) {
            existing.last_used = Instant::now();
            guard.last_activity = Some(Instant::now());
            guard.metrics.contexts_reused += 1;
            return Ok(key_owned);
        }
        match guard.pending_contexts.get(&key_owned) {
            Some(pending) => CreatorOrWaiter::Waiter(pending.completion.clone()),
            None => {
                guard.pending_contexts.insert(
                    key_owned.clone(),
                    PendingContext {
                        created_at: Instant::now(),
                        completion: completion.clone(),
                    },
                );
                CreatorOrWaiter::Creator
            }
        }
    };
    if let CreatorOrWaiter::Waiter(pending_completion) = creator_or_waiter {
        loop {
            let notified = pending_completion.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if let Some(r) = pending_completion.state.lock().unwrap().clone() {
                return r;
            }
            notified.await;
        }
    }

    let launch_options = resolve_plain_browser_launch_options(options);
    let generation_at_start = pool_state().lock().unwrap().generation;
    match launcher.launch(&launch_options, headless).await {
        Ok(mut browser) => {
            // Context CDP keluar dari BrowserHandle bila launcher menyediakannya;
            // launcher lain (context None / tipe lain) mempertahankan insert
            // handle-None seperti sebelumnya.
            let cdp_handle = browser
                .context
                .take()
                .and_then(|boxed| boxed.downcast::<CdpContextHandle>().ok())
                .map(|boxed| *boxed);
            // Launch berhasil: hitung sekarang (persis `launchBrowser`
            // asal), bukan saat insert — seeding yang gagal tetap sudah
            // meluncurkan browser.
            {
                let mut guard = pool_state().lock().unwrap();
                guard.metrics.browser_launches += 1;
                if let Some(engine) = &browser.engine {
                    guard.engine = Some(engine.clone());
                }
            }
            // Seeding CDP tanpa memegang lock pool, urutan asal
            // (`newContext` emulation → `seedContextSession` →
            // `createWarmupPage`): emulation → cookies → localStorage →
            // warmup. Kegagalan menggagalkan pembuatan context (persis
            // createPromise asal → contextCreateFailures).
            // Seam: launcher non-CDP (handle None) tidak di-seed.
            if let Some(handle) = &cdp_handle {
                let seeding = async {
                    handle.apply_emulation(options).await?;
                    let mut cookies = options
                        .storage_state
                        .as_ref()
                        .map(storage_state_cookies)
                        .unwrap_or_default();
                    if let (Some(raw), Some(domain)) =
                        (&options.cookie_string, &options.cookie_domain)
                    {
                        cookies.extend(parse_cookie_string(raw, domain));
                    }
                    if !cookies.is_empty() {
                        handle.add_cookies(&cookies).await?;
                    }
                    let expected_origin = options
                        .local_storage_origin
                        .as_deref()
                        .or(options.warmup_url.as_deref())
                        .and_then(origin_of);
                    let options_entries: HashMap<String, String> =
                        options.local_storage.clone().unwrap_or_default();
                    // Asal melempar di `new URL("")` bila origin kosong/
                    // invalid; cerminkan sebagai kegagalan context, before
                    // seeding any origin (cookies already seeded above).
                    if !options_entries.is_empty() && expected_origin.is_none() {
                        Err::<(), String>("Invalid URL".to_string())?;
                    }
                    // Upstream: newContext storageState seeds all origins;
                    // the init script localStorage runs at boot and
                    // overwrites same keys for the expected origin.
                    let mut grouped: BTreeMap<String, Vec<(String, String)>> =
                        BTreeMap::new();
                    if let Some(state) = &options.storage_state {
                        for (origin, name, value) in storage_state_local_storage(state) {
                            let normalized =
                                origin_of(&origin).unwrap_or_else(|| origin.clone());
                            grouped
                                .entry(normalized)
                                .or_default()
                                .push((name, value));
                        }
                    }
                    for (origin, storage_entries) in &grouped {
                        let mut map: BTreeMap<String, String> = BTreeMap::new();
                        for (k, v) in storage_entries {
                            map.insert(k.clone(), v.clone());
                        }
                        if expected_origin.as_deref() == Some(origin.as_str()) {
                            for (k, v) in &options_entries {
                                map.insert(k.clone(), v.clone());
                            }
                        }
                        if !map.is_empty() {
                            let entries: Vec<(String, String)> =
                                map.into_iter().collect();
                            handle.seed_local_storage(origin, &entries).await?;
                        }
                    }
                    if let Some(expected) = &expected_origin {
                        if !grouped.contains_key(expected) && !options_entries.is_empty() {
                            let mut map: BTreeMap<String, String> = BTreeMap::new();
                            for (k, v) in &options_entries {
                                map.insert(k.clone(), v.clone());
                            }
                            let entries: Vec<(String, String)> =
                                map.into_iter().collect();
                            handle.seed_local_storage(expected, &entries).await?;
                        }
                    }
                    if let Some(url) = options.warmup_url.as_deref().filter(|u| !u.is_empty()) {
                        handle.navigate_warmup(url).await;
                    }
                    Ok::<(), String>(())
                }
                .await;
                if let Err(err) = seeding {
                    handle.close_inner().await;
                    {
                        let mut guard = pool_state().lock().unwrap();
                        guard.metrics.context_create_failures += 1;
                    }
                    let result = Err(err);
                    settle_pending(&key_owned, &completion, result.clone());
                    return result;
                }
            }
            let generation_changed = {
                pool_state().lock().unwrap().generation != generation_at_start
            };
            if generation_changed {
                if let Some(handle) = &cdp_handle {
                    handle.close_inner().await;
                }
                {
                    let mut guard = pool_state().lock().unwrap();
                    guard.metrics.context_create_failures += 1;
                }
                let result = Err("Pool shut down during context creation".to_string());
                settle_pending(&key_owned, &completion, result.clone());
                return result;
            }
            {
                let mut guard = pool_state().lock().unwrap();
                let is_stealth = headless
                    && (guard.engine.as_deref() == Some("obscura") || guard.cloak_launch_present);
                // Seeding sampai insert berarti warmup_url terisi sudah
                // dinavigasikan ke target utama sesi ini (`navigate_warmup`
                // di blok seeding di atas): page warmup ADALAH target
                // utama dalam model per-proses ini (padanan `warmupPage`
                // asal yang kini satu target).
                let warmup_page_attached = cdp_handle.is_some()
                    && options
                        .warmup_url
                        .as_deref()
                        .map(|u| !u.is_empty())
                        .unwrap_or(false);
                guard.contexts.insert(
                    key_owned.clone(),
                    PooledContext {
                        id: key_owned.clone(),
                        last_used: Instant::now(),
                        is_stealth,
                        // Clone berbagi conn/child/`closed` dengan
                        // `cdp_handle` di bawah: `close_inner` pertama
                        // menang, Drop clone lain no-op (lihat Drop).
                        handle: cdp_handle
                            .as_ref()
                            .map(|h| Box::new(h.clone()) as Box<dyn BrowserContextHandle>),
                        cdp_handle: cdp_handle.map(Arc::new),
                        warmup_page_attached,
                    },
                );
                guard.metrics.contexts_created += 1;
                guard.last_activity = Some(Instant::now());
            }
            let result = Ok(key_owned.clone());
            settle_pending(&key_owned, &completion, result.clone());
            result
        }
        Err(err) => {
            {
                let mut guard = pool_state().lock().unwrap();
                guard.metrics.browser_launch_failures += 1;
                guard.metrics.context_create_failures += 1;
            }
            let result = Err(err);
            settle_pending(&key_owned, &completion, result.clone());
            result
        }
    }
}

/// Padanan `openPage(pooled)` asal untuk adapter chatgpt-web: kembalikan
/// handle CDP context ter-pool untuk `key` (kunci `pool_key(headless, key)`).
///
/// ponytail: model per-proses kita — TIDAK ada page baru per panggilan
/// seperti `context.newPage()` asal; yang dikembalikan adalah target
/// utama (satu-satunya) sesi context ini, yang juga target warmup bila
/// `warmup_page_attached`. Tidak menghitung `contexts_reused` (asal
/// `openPage` juga tidak; yang menghitung adalah `acquire`). Flag pool
/// enabled tidak diperiksa: context yang absen cukup menjadi Err.
/// Upgrade path: page/target CDP terpisah per panggilan di atas satu
/// proses bersama.
pub async fn open_page_for_key(key: &str, headless: bool) -> Result<Arc<CdpContextHandle>, String> {
    const NOT_FOUND: &str = "browserPool: pooled context not found or not a CDP context";
    let pooled_key = pool_key(headless, key);
    let mut guard = pool_state().lock().unwrap();
    let Some(ctx) = guard.contexts.get_mut(&pooled_key) else {
        return Err(NOT_FOUND.to_string());
    };
    let Some(handle) = ctx.cdp_handle.clone() else {
        return Err(NOT_FOUND.to_string());
    };
    if !<CdpContextHandle as BrowserContextHandle>::is_connected(&handle) {
        return Err(NOT_FOUND.to_string());
    }
    ctx.last_used = Instant::now();
    Ok(handle)
}

/// Tandai page ter-pool sebagai page warmup yang dipakai (padanan
/// `pooled.warmupPage = page` asal di adapter). Mengembalikan `false`
/// bila context tidak ada di pool.
pub fn mark_warmup_page_used(key: &str, headless: bool) -> bool {
    let pooled_key = pool_key(headless, key);
    let mut guard = pool_state().lock().unwrap();
    match guard.contexts.get_mut(&pooled_key) {
        Some(ctx) => {
            ctx.warmup_page_attached = true;
            true
        }
        None => false,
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
    let ctx = guard.contexts.remove(&resolved);
    guard.metrics.contexts_released += 1;
    let empty = guard.contexts.is_empty();
    drop(guard);
    drop(ctx);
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

    #[tokio::test]
    async fn open_page_for_key_miss_is_err() {
        shutdown_pool("test-open-page-miss");
        // Pool kosong / key absen: Err generik (tanpa memeriksa flag
        // enabled), dan mark warmup pada key absen = false.
        let err = open_page_for_key("nonexistent", true)
            .await
            .err()
            .expect("open_page_for_key on empty pool must be Err");
        assert_eq!(
            err,
            "browserPool: pooled context not found or not a CDP context"
        );
        assert!(!mark_warmup_page_used("nonexistent", true));
    }

    #[test]
    fn cdp_spawn_args_headless_headed_and_root() {
        let profile = Path::new("/tmp/9router-rs-profile");
        let bare_headless = BrowserLaunchOptions {
            headless: true,
            executable_path: None,
            args: vec![],
        };
        let args = cdp_spawn_args(&bare_headless, profile, true, false);
        assert!(args.iter().any(|a| a == "--remote-debugging-port=0"));
        assert!(args.iter().any(|a| a == "--remote-debugging-address=127.0.0.1"));
        assert!(args.iter().any(|a| a == "--user-data-dir=/tmp/9router-rs-profile"));
        assert!(args.iter().any(|a| a == "--no-first-run"));
        assert!(args.iter().any(|a| a == "--no-default-browser-check"));
        assert!(args.iter().any(|a| a == "--headless=new"));
        assert!(!args.iter().any(|a| a == "--no-sandbox"));

        // options.args asal diteruskan apa adanya.
        let bare_headed = BrowserLaunchOptions {
            headless: false,
            executable_path: None,
            args: vec!["--disable-dev-shm-usage".to_string()],
        };
        let headed = cdp_spawn_args(&bare_headed, profile, false, false);
        assert!(headed.iter().any(|a| a == "--disable-dev-shm-usage"));
        assert!(!headed.iter().any(|a| a.starts_with("--headless")));

        let headed_root = cdp_spawn_args(&bare_headed, profile, false, true);
        assert!(headed_root.iter().any(|a| a == "--no-sandbox"));
        assert!(!headed_root.iter().any(|a| a.starts_with("--headless")));

        assert_eq!(origin_of("https://x.com:8443/path?q=1"), Some("https://x.com:8443".to_string()));
        assert_eq!(origin_of("https://user@x.com/path"), Some("https://x.com".to_string()));
        assert_eq!(origin_of("about:blank"), None);
        assert_eq!(origin_of(""), None);

        // Root + `--no-sandbox` sudah di options.args (resolvePlain selalu
        // menambahkannya): tidak boleh dobel.
        let with_sandbox = BrowserLaunchOptions {
            headless: true,
            executable_path: None,
            args: vec!["--no-sandbox".to_string()],
        };
        let deduped = cdp_spawn_args(&with_sandbox, profile, true, true);
        assert_eq!(deduped.iter().filter(|a| *a == "--no-sandbox").count(), 1);
    }

    #[test]
    fn storage_state_parsing_and_origin() {
        let state = serde_json::json!({
            "cookies": [
                {"name": "sso", "value": "abc", "domain": ".grok.com", "path": "/",
                 "expires": 1893456000, "httpOnly": true, "secure": true, "sameSite": "Lax"},
                {"name": "bare", "value": "v", "domain": "grok.com"},
                {"name": "no-domain", "value": "v"},
                {"value": "v", "domain": "grok.com"},
                {"name": "no-value", "domain": "grok.com"},
            ],
            "origins": [
                {"origin": "https://grok.com", "localStorage": [
                    {"name": "tok", "value": "xyz"},
                    {"name": "no-value"},
                ]},
                {"localStorage": [{"name": "tok", "value": "xyz"}]},
            ],
        });
        let cookies = storage_state_cookies(&state);
        assert_eq!(cookies.len(), 2);
        assert_eq!(cookies[0].name, "sso");
        assert_eq!(cookies[0].domain, ".grok.com");
        assert_eq!(cookies[0].path, "/");
        assert_eq!(cookies[0].expires, 1893456000);
        assert!(cookies[0].http_only);
        assert!(cookies[0].secure);
        assert_eq!(cookies[0].same_site, "Lax");
        assert_eq!(cookies[1].path, "/");
        assert_eq!(cookies[1].expires, -1);
        assert!(!cookies[1].http_only);
        assert!(!cookies[1].secure);
        assert_eq!(cookies[1].same_site, "");

        let entries = storage_state_local_storage(&state);
        assert_eq!(
            entries,
            vec![("https://grok.com".to_string(), "tok".to_string(), "xyz".to_string())]
        );

        assert_eq!(origin_of("https://grok.com/path"), Some("https://grok.com".to_string()));
        assert_eq!(origin_of("bukan-url"), None);
        assert_eq!(storage_state_cookies(&Value::Null), Vec::new());
        assert_eq!(storage_state_local_storage(&Value::Null), Vec::new());
    }

    #[tokio::test]
    async fn cdp_dispatcher_routes_replies_by_id_out_of_order() {
        // Tanpa Chrome hidup: pending map + route message saja. Balasan
        // abort (id 2) boleh tiba sebelum balasan turn (id 1); event
        // tanpa id dan id tak dikenal dibuang persis loop baca lama.
        let mut pending: CdpPending = HashMap::new();
        let (tx_turn, rx_turn) = tokio::sync::oneshot::channel();
        pending.insert(1, ("Runtime.evaluate".to_string(), tx_turn));
        let (tx_abort, rx_abort) = tokio::sync::oneshot::channel();
        pending.insert(2, ("Runtime.evaluate".to_string(), tx_abort));

        assert!(route_cdp_reply(
            &mut pending,
            &serde_json::json!({"id": 2, "result": {"value": true}})
        ));
        assert!(!route_cdp_reply(
            &mut pending,
            &serde_json::json!({"method": "Runtime.executionContextCreated", "params": {}})
        ));
        assert!(!route_cdp_reply(
            &mut pending,
            &serde_json::json!({"id": 99, "result": {}})
        ));
        assert!(route_cdp_reply(
            &mut pending,
            &serde_json::json!({"id": 1, "error": {"message": "boom"}})
        ));
        assert!(pending.is_empty());

        assert_eq!(
            rx_abort.await.unwrap().unwrap(),
            serde_json::json!({"value": true})
        );
        assert_eq!(rx_turn.await.unwrap().unwrap_err(), "boom");
    }

    /// Live CDP smoke: launch Chromium sistem nyata, seeding, evaluate.
    /// Jalankan manual: `cargo test --bin 9router-rs live_cdp -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore = "requires a system Chrome/Chromium binary"]
    async fn live_cdp_launcher_roundtrip() {
        let exe = crate::open_sse_executors::browser_executable_check::resolve_system_chrome_executable()
            .expect("system Chrome/Chromium required for live CDP smoke");
        let state = serde_json::json!({
            "cookies": [{"name": "smoke", "value": "1", "domain": ".example.com",
                         "path": "/", "expires": -1, "httpOnly": false,
                         "secure": true, "sameSite": "Lax"}],
            "origins": []
        });
        let options = BrowserContextOptions {
            storage_state: Some(state),
            headless: Some(true),
            executable_path: Some(exe.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let key = format!("live-cdp-smoke-{}", std::process::id());
        acquire_browser_context(&key, &options, &default_browser_launcher())
            .await
            .expect("acquire must launch real Chromium and seed");
        let page = open_page_for_key(&key, true).await.expect("pooled page handle");
        assert!(page.is_connected());
        let url = page.page_url().await.expect("page_url via CDP");
        assert!(url.starts_with("about:blank") || url.starts_with("data:"), "url={url}");
        let value = page
            .evaluate("1+1".to_string())
            .await
            .expect("Runtime.evaluate 1+1");
        // evaluate W1 mengembalikan RemoteObject.value langsung.
        assert_eq!(value.as_i64(), Some(2), "value={value}");
        assert!(release_browser_context(&key));
    }
}
