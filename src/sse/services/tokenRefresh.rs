//! Port dari 9router `src/sse/services/tokenRefresh.js` (wrapper lokal di atas
//! `open-sse/services/tokenRefresh.js` + `oauthCredentialManager.js`).
//! JS name mapping: refreshAccessToken -> refresh_access_token,
//! refreshClaudeOAuthToken -> refresh_claude_oauth_token,
//! refreshGoogleToken -> refresh_google_token,
//! refreshCodexToken -> refresh_codex_token,
//! refreshIflowToken -> refresh_iflow_token,
//! refreshGitHubToken -> refresh_github_token,
//! refreshCopilotToken -> refresh_copilot_token,
//! refreshKiroToken -> refresh_kiro_token, refreshNousToken -> refresh_nous_token,
//! getAccessToken -> get_access_token, refreshTokenByProvider ->
//! refresh_token_by_provider, formatProviderCredentials ->
//! format_provider_credentials, getAllAccessTokens -> get_all_access_tokens,
//! shouldRefreshCredentials -> should_refresh_credentials,
//! releaseConnection -> release_connection,
//! updateProviderCredentials -> update_provider_credentials,
//! checkAndRefreshToken -> check_and_refresh_token,
//! refreshGitHubAndCopilotTokens -> refresh_github_and_copilot_tokens.
//!
//! Seam DB: fungsi-fungsi ini butuh `&DbPool` (JS memakai `getProviderConnectionById`
//! / `updateProviderConnection` lokal) — parameter db ditambahkan ke signature
//! wrapper asal (pola `chat.rs`/`auth.rs`).
//!
//! `check_and_refresh_token` terport 1:1 dari `checkAndRefreshToken` asal:
//! fallback `connectionId` dari `id`, adopt token terbaru dari DB bila
//! `lastRefreshAt` DB lebih baru, refresh proaktif (di balik single-flight
//! lock per koneksi) + persist + merge psd,
//! `_refreshProjectId` non-blocking, cabang Copilot untuk `github`.
//! `_refreshProjectId` hanya fetch bila `EAGER_PROJECT_ID_REFRESH=true`
//! persis asal (lazy di non-eager).
//!
//! Proxy: auth selection menulis `connectionProxy*`/`strictProxy` hasil
//! resolve ke `providerSpecificData`; psd itu (atau
//! `_connection.providerSpecificData` bila psd atas absen) dibawa ke
//! refresh, dan bila refresh benar-benar jalan, pool di-resolve ulang dari
//! DB (`resolve_connection_proxy_config`) lalu field hasil resolve ditulis
//! ke psd in-memory sebelum downstream dipanggil.
//! ponytail: kini SEMUA fn jaringan di
//! `open-sse/services/tokenRefresh/providers.rs` menerima
//! `proxy_options: Option<&ProxyOptions>` eksplisit, jadi dispatcher di
//! bawah meneruskan proxy hasil resolve psd ke semua cabang jaringan:
//! google (gemini-cli/antigravity/gemini), claude/iflow/github/kimi via
//! generic, codex, xai/grok-cli/gcli, codebuddy(-intl), trae, cline/
//! clinepass, nous, chatgpt, minimax-code(-global), opencode-go/zen, dan
//! vertex/vertex-partner (`refresh_vertex_token` di open-sse slice).
//! Pool-only + strict gagal tertutup di `proxy_aware_fetch` (tidak
//! downgrade ke direct). Pengecualian tanpa jaringan/proxy: `zed` +
//! `windsurf` (selalu null; windsurf menerima param tapi tidak memakainya),
//! dan `google-ai-plan` (handler executor di luar cakupan file ini, belum
//! menerima proxyOptions — tetap direct, lihat laporan). Convenience
//! wrapper publik di file ini (`refresh_google_token` dst.) sengaja tetap
//! tanpa param proxy (pemanggil lama tanpa credentials, mis. testUtils):
//! mereka memanggil providers dengan `None`; jalur ber-proxy selalu lewat
//! dispatcher yang memanggil `providers::*` langsung.

#![allow(dead_code)]

use anyhow::Result;
use serde_json::{json, Map, Value};

use crate::db::driver::DbPool;
use crate::db::repos::connectionsRepo;
use crate::open_sse_services_oauth_credential_manager as oauth_mgr;
use crate::open_sse_services_project_id as project_id_mod;
use crate::open_sse_services_token_refresh_providers as providers;
use crate::open_sse_utils_proxy_fetch::ProxyOptions;

pub use oauth_mgr::TOKEN_EXPIRY_BUFFER_MS;

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn to_expires_at(expires_in: i64) -> String {
    chrono::DateTime::from_timestamp_millis(now_ms() + expires_in * 1000)
        .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .unwrap_or_default()
}

fn normalize_expires_at(expires_at: Option<&Value>) -> Option<String> {
    // JS: `if (!expiresAt) return null; new Date(expiresAt)` — falsy/kosong
    // ditolak; format yang diterima Date.parse ditangani `parse_ms`.
    if !js_truthy(expires_at) {
        return None;
    }
    let ms = parse_ms(expires_at)?;
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

fn needs_project_id(provider: &str) -> bool {
    provider == "antigravity" || provider == "gemini-cli"
}

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// Truthiness JS untuk nilai JSON (`!value` asal): null/absen/false/""/0 falsy.
fn js_truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0 && f.is_finite()).unwrap_or(false),
        Some(_) => true,
    }
}

/// Nilai truthy pertama dari daftar (`a || b || c` asal).
fn first_truthy<'a>(vals: &[Option<&'a Value>]) -> Option<&'a Value> {
    vals.iter().copied().flatten().find(|v| js_truthy(Some(*v)))
}

/// psd efektif credentials: `providerSpecificData` atas bila object, else
/// `_connection.providerSpecificData` (bentuk auth-selection mentah).
fn psd_of<'a>(credentials: &'a Value) -> Option<&'a Value> {
    credentials
        .get("providerSpecificData")
        .filter(|v| v.is_object())
        .or_else(|| credentials.get("_connection").and_then(|c| c.get("providerSpecificData")).filter(|v| v.is_object()))
}

/// `if (!creds.connectionId && creds.id) creds.connectionId = creds.id;` asal.
fn ensure_connection_id(creds: &mut Value) {
    if js_truthy(creds.get("connectionId")) {
        return;
    }
    if let Some(id) = creds.get("id").filter(|v| js_truthy(Some(v))).cloned() {
        if let Some(obj) = creds.as_object_mut() {
            obj.insert("connectionId".to_string(), id);
        }
    }
}

/// Bawa psd dari `_connection` ke atas bila psd atas absen/bukan object,
/// supaya jalur refresh downstream (kiro/copilot/proxy) menerima psd yang sama.
fn ensure_psd_carried(creds: &mut Value) {
    if creds.get("providerSpecificData").filter(|v| v.is_object()).is_some() {
        return;
    }
    if let Some(psd) = creds.get("_connection").and_then(|c| c.get("providerSpecificData")).filter(|v| v.is_object()).cloned() {
        if let Some(obj) = creds.as_object_mut() {
            obj.insert("providerSpecificData".to_string(), psd);
        }
    }
}

fn psd_str<'a>(psd: &'a Value, key: &str) -> Option<&'a str> {
    psd.get(key).and_then(Value::as_str).filter(|s| !s.trim().is_empty())
}

/// Proxy dimaksudkan pada psd mentah/resolve (cermin `is_proxy_intended`
/// + vercel relay di ProxyOptions): pool id (dua nama key), enabled
/// (dua nama), atau url (dua nama).
fn psd_proxy_intended(psd: &Value) -> bool {
    psd_str(psd, "proxyPoolId").is_some()
        || psd_str(psd, "connectionProxyPoolId").is_some()
        || psd.get("enabled").and_then(Value::as_bool) == Some(true)
        || psd.get("connectionProxyEnabled").and_then(Value::as_bool) == Some(true)
        || psd_str(psd, "url").is_some()
        || psd_str(psd, "connectionProxyUrl").is_some()
        || psd_str(psd, "vercelRelayUrl").is_some()
}

/// `ProxyOptions` dari psd credentials untuk downstream yang menerima
/// `Option<&ProxyOptions>`. `connectionProxyPoolId` (tulisan auth) dipetakan
/// ke `proxy_pool_id` karena `ProxyOptions::from_json` hanya membaca
/// `proxyPoolId`. None bila proxy tidak dimaksudkan (jalur direct dipertahankan).
fn proxy_options_from_credentials(credentials: Option<&Value>) -> Option<ProxyOptions> {
    let psd = credentials.and_then(|c| psd_of(c))?;
    if !psd_proxy_intended(psd) {
        return None;
    }
    let mut opts = ProxyOptions::from_json(Some(psd));
    if opts.proxy_pool_id.is_none() {
        opts.proxy_pool_id = psd_str(psd, "connectionProxyPoolId").map(str::to_string);
    }
    Some(opts)
}

/// Bentuk JSON `proxyOptions` mentah untuk downstream yang menerima
/// `Option<&JsonValue>` (kiro/copilot): psd apa adanya plus alias
/// `proxyPoolId` dari `connectionProxyPoolId` bila belum ada.
/// None bila proxy tidak dimaksudkan.
fn proxy_json_from_psd(psd: Option<&Value>) -> Option<Value> {
    let psd = psd.filter(|v| v.is_object())?;
    if !psd_proxy_intended(psd) {
        return None;
    }
    let mut obj = psd.as_object()?.clone();
    if !obj.contains_key("proxyPoolId") {
        if let Some(pool) = psd_str(psd, "connectionProxyPoolId") {
            obj.insert("proxyPoolId".to_string(), Value::String(pool.to_string()));
        }
    }
    Some(Value::Object(obj))
}

/// `dbIsNewer` asal: `Date.parse(latest.lastRefreshAt)` finite dan
/// (creds tidak finite atau latest > creds).
fn db_is_newer(latest_last_refresh: Option<&Value>, creds_last_refresh: Option<&Value>) -> bool {
    match parse_ms(latest_last_refresh) {
        Some(latest_ms) => parse_ms(creds_last_refresh).map(|creds_ms| latest_ms > creds_ms).unwrap_or(true),
        None => false,
    }
}

/// Cabang Copilot asal: token absen/kosong, atau
/// `copilotTokenExpiresAt * 1000 - now < TOKEN_EXPIRY_BUFFER_MS`.
/// String numerik ikut ter-coerce seperti perkalian JS.
fn copilot_needs_refresh(psd: Option<&Value>, now: i64) -> bool {
    let token = psd.and_then(|p| p.get("copilotToken"));
    if !js_truthy(token) {
        return true;
    }
    let expires_ms = psd
        .and_then(|p| p.get("copilotTokenExpiresAt"))
        .and_then(|v| match v {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        })
        .map(|secs| (secs * 1000.0) as i64)
        .unwrap_or(0);
    expires_ms - now < TOKEN_EXPIRY_BUFFER_MS
}

/// Adopt token DB terbaru ke `creds` (murni, tanpa DB): hanya bila DB lebih
/// baru (`db_is_newer`) dan refreshToken berubah; `refreshToken/accessToken/
/// expiresAt/lastRefreshAt` diadopt dengan fallback truthiness JS
/// (`latest.x || creds.x`, `expiresAt` termasuk `tokenExpiresAt`).
/// Mengembalikan true bila adopt terjadi.
fn adopt_latest_db_tokens(creds: &mut Value, latest: &Value) -> bool {
    let latest_rt = latest.get("refreshToken");
    if !db_is_newer(latest.get("lastRefreshAt"), creds.get("lastRefreshAt"))
        || !js_truthy(latest_rt)
        || latest_rt == creds.get("refreshToken")
    {
        return false;
    }
    let adopted = [
        ("refreshToken", latest_rt.cloned().unwrap_or(Value::Null)),
        ("accessToken", first_truthy(&[latest.get("accessToken"), creds.get("accessToken")]).cloned().unwrap_or(Value::Null)),
        ("expiresAt", first_truthy(&[latest.get("expiresAt"), latest.get("tokenExpiresAt"), creds.get("expiresAt")]).cloned().unwrap_or(Value::Null)),
        ("lastRefreshAt", first_truthy(&[latest.get("lastRefreshAt"), creds.get("lastRefreshAt")]).cloned().unwrap_or(Value::Null)),
    ];
    if let Some(obj) = creds.as_object_mut() {
        for (key, value) in adopted {
            obj.insert(key.to_string(), value);
        }
    }
    true
}

/// `getRefreshLockKey(provider, credentials)` asal: stable id dari
/// connectionId/id/email/name, fallback 16 char terakhir refreshToken,
/// lalu `"default"`. Key hanya untuk map in-memory — tidak pernah di-log.
fn refresh_lock_key(provider: &str, credentials: &Value) -> String {
    let stable_id = ["connectionId", "id", "email", "name"]
        .iter()
        .find_map(|k| credentials.get(*k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string))
        .or_else(|| {
            credentials.get("refreshToken").and_then(Value::as_str).and_then(|s| {
                let chars: Vec<char> = s.chars().collect();
                let start = chars.len().saturating_sub(16);
                let suffix: String = chars[start..].iter().collect();
                (!suffix.is_empty()).then_some(suffix)
            })
        })
        .unwrap_or_else(|| "default".to_string());
    format!("{provider}:{stable_id}")
}

/// Sel satu refresh in-flight per lock key: `None` = pemimpin sedang jalan,
/// `Some(hasil)` = selesai (hasil pemimpin dibaca waiter yang sudah
/// memegang Arc yang sama).
type RefreshLockCell = std::sync::Arc<tokio::sync::Mutex<Option<Option<Value>>>>;

fn refresh_lock_cells() -> &'static std::sync::Mutex<std::collections::HashMap<String, RefreshLockCell>> {
    static CELLS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, RefreshLockCell>>> =
        std::sync::OnceLock::new();
    CELLS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn refresh_lock_cell(key: &str) -> RefreshLockCell {
    let mut guard = refresh_lock_cells().lock().unwrap_or_else(|e| e.into_inner());
    guard
        .entry(key.to_string())
        .or_insert_with(|| std::sync::Arc::new(tokio::sync::Mutex::new(None)))
        .clone()
}

fn remove_refresh_lock_cell(key: &str, cell: &RefreshLockCell) {
    let mut guard = refresh_lock_cells().lock().unwrap_or_else(|e| e.into_inner());
    if guard.get(key).is_some_and(|c| std::sync::Arc::ptr_eq(c, cell)) {
        guard.remove(key);
    }
}

async fn refresh_provider_credentials_local(provider: &str, credentials: &Value) -> Option<Value> {
    // `withCredentialRefreshLock(provider, credentials, ...)` asal: satu
    // refresh in-flight per lock key, waiter berbagi hasil pemimpin.
    // Diimplementasikan lokal karena helper open-sse hanya dedup hasil yang
    // sudah selesai (OnceCell), bukan promise in-flight asal.
    let key = refresh_lock_key(provider, credentials);
    let cell = refresh_lock_cell(&key);
    let mut guard = cell.lock().await;
    if let Some(done) = guard.as_ref() {
        return done.clone();
    }
    let refreshed = refresh_token_by_provider(provider, credentials).await;
    let result = oauth_mgr::merge_refreshed_credentials(provider, Some(credentials), refreshed.as_ref(), None);
    *guard = Some(result.clone());
    drop(guard);
    remove_refresh_lock_cell(&key, &cell);
    result
}

/// `refreshAccessToken(provider, refreshToken, credentials, log)` asal.
pub async fn refresh_access_token(
    provider: &str,
    refresh_token: &str,
    credentials: Option<&Value>,
) -> Option<Value> {
    let proxy_options = proxy_options_from_credentials(credentials);
    providers::refresh_access_token(provider, refresh_token, credentials, proxy_options.as_ref()).await
}

pub async fn refresh_claude_oauth_token(refresh_token: &str) -> Option<Value> {
    providers::refresh_claude_oauth_token(refresh_token, None).await
}

pub async fn refresh_google_token(
    refresh_token: &str,
    client_id: &str,
    client_secret: &str,
) -> Option<Value> {
    providers::refresh_google_token(refresh_token, client_id, client_secret, None).await
}

pub async fn refresh_codex_token(refresh_token: &str) -> Option<Value> {
    providers::refresh_codex_token(refresh_token, None).await
}

pub async fn refresh_iflow_token(refresh_token: &str) -> Option<Value> {
    providers::refresh_iflow_token(refresh_token, None).await
}

pub async fn refresh_github_token(refresh_token: &str) -> Option<Value> {
    providers::refresh_github_token(refresh_token, None).await
}

pub async fn refresh_copilot_token(github_access_token: &str) -> Option<Value> {
    providers::refresh_copilot_token(github_access_token, None).await
}

pub async fn refresh_kiro_token(refresh_token: &str, psd: Option<&Value>) -> Option<Value> {
    let proxy_options = proxy_json_from_psd(psd);
    providers::refresh_kiro_token(refresh_token, psd, proxy_options.as_ref()).await
}

pub async fn refresh_nous_token(refresh_token: &str) -> Option<Value> {
    providers::refresh_nous_token(refresh_token, None).await
}

pub fn should_refresh_credentials(provider: &str, credentials: Option<&Value>) -> bool {
    oauth_mgr::should_refresh_credentials(provider, credentials, None)
}

/// `getRefreshLeadMs(provider)` asal (re-export dari oauthCredentialManager).
pub fn get_refresh_lead_ms(provider: &str) -> i64 {
    oauth_mgr::get_refresh_lead_ms(provider)
}

fn oauth_client(provider: &str, key: &str) -> String {
    // Registry menaruh clientId/clientSecret provider Google (antigravity,
    // gemini-cli) di `transport`, bukan `oauth` — baca transport dulu,
    // fallback oauth. Tanpa fallback ini refresh mengirim keduanya kosong
    // dan Google membalas 400 invalid_client.
    let def = crate::registry::by_id(provider);
    let transport_val = def
        .and_then(|d| d.transport())
        .and_then(|t| t.get(key))
        .and_then(crate::registry::Value::as_str);
    if let Some(v) = transport_val.filter(|s| !s.is_empty()) {
        return v.to_string();
    }
    def.and_then(|d| d.oauth())
        .and_then(|o| o.get(key))
        .and_then(crate::registry::Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// `refreshTokenByProvider(provider, credentials)` asal, tanpa log.
pub async fn refresh_token_by_provider(provider: &str, credentials: &Value) -> Option<Value> {
    let refresh_token = str_field(credentials, "refreshToken")?;
    // Proxy dari psd credentials (hasil resolve `ensure_resolved_proxy_psd`
    // di pemanggil, atau tulisan auth selection): diteruskan ke semua
    // cabang jaringan di match bawah (lihat header modul). Signature
    // dispatcher ini sengaja tetap `(provider, credentials)` — pemanggil
    // luar (videoCore/chatgpt/grok-cli executors) tidak berubah; proxy
    // dibaca dari psd di sini, bukan param baru.
    let proxy_options = proxy_options_from_credentials(Some(credentials));
    let psd = psd_of(credentials);
    let proxy_json = proxy_json_from_psd(psd);
    match provider {
        "gemini-cli" | "antigravity" => providers::refresh_google_token(
            refresh_token,
            &oauth_client(provider, "clientId"),
            &oauth_client(provider, "clientSecret"),
            proxy_options.as_ref(),
        )
        .await,
        // claude/iflow/github asal mendelegasi ke refreshAccessToken generik;
        // dipanggil langsung di sini supaya proxy dari psd ikut terkirim
        // (convenience wrapper-nya tidak menerima proxy/credentials).
        "claude" => providers::refresh_access_token("claude", refresh_token, Some(credentials), proxy_options.as_ref()).await,
        "codex" => providers::refresh_codex_token(refresh_token, proxy_options.as_ref()).await,
        "iflow" => providers::refresh_access_token("iflow", refresh_token, Some(credentials), proxy_options.as_ref()).await,
        "github" => providers::refresh_access_token("github", refresh_token, Some(credentials), proxy_options.as_ref()).await,
        "kiro" => providers::refresh_kiro_token(refresh_token, psd, proxy_json.as_ref()).await,
        "xai" | "grok-cli" | "gcli" => providers::refresh_xai_token(refresh_token, proxy_options.as_ref()).await,
        "codebuddy-cn" => providers::refresh_codebuddy_token(refresh_token, proxy_options.as_ref()).await,
        "codebuddy-intl" => providers::refresh_codebuddy_intl_token(refresh_token, proxy_options.as_ref()).await,
        "trae" => providers::refresh_trae_token(refresh_token, proxy_options.as_ref()).await,
        "cline" | "clinepass" => providers::refresh_cline_token(refresh_token, proxy_options.as_ref()).await,
        "kimi" | "kimi-coding" => providers::refresh_kimi_token(refresh_token, Some(credentials), proxy_options.as_ref()).await,
        "nous" => providers::refresh_nous_token(refresh_token, proxy_options.as_ref()).await,
        "chatgpt" => providers::refresh_chatgpt_token(Some(credentials), proxy_options.as_ref()).await,
        // DPoP-bound grant: proof key di psd.dpopJwk; handler menerima credentials penuh.
        // ponytail: handler executor ini di luar cakupan — belum menerima
        // proxyOptions, jadi cabang ini tetap direct sampai executornya
        // ditambah param proxy (upgrade path: tambah param di sana, teruskan
        // `proxy_options.as_ref()` dari sini).
        "google-ai-plan" => crate::open_sse_executors::open_sse_services_google_ai_plan_auth::refresh_google_ai_plan_token(credentials).await.ok().flatten(),
        // Service-account JSON di apiKey (handler asal); bentuk hasil {accessToken, expiresAt(ms)}.
        "vertex" | "vertex-partner" => async {
            match str_field(credentials, "apiKey").and_then(crate::open_sse_services_token_refresh::parse_vertex_sa_json) {
                Some(sa) => crate::open_sse_services_token_refresh::refresh_vertex_token(&sa, proxy_options.as_ref()).await.map(|(token, expires_at)| json!({"accessToken": token, "expiresAt": expires_at})),
                None => None,
            }
        }
        .await,
        "minimax-code" | "minimax-code-global" => providers::refresh_minimax_code_token(provider, refresh_token, proxy_options.as_ref()).await,
        "opencode-go" | "opencode-zen" => providers::refresh_opencode_token(refresh_token, proxy_options.as_ref()).await,
        "zed" => providers::refresh_zed_token(),
        "windsurf" => providers::refresh_windsurf_token(proxy_options.as_ref()).await,
        _ => refresh_access_token(provider, refresh_token, Some(credentials)).await,
    }
}

/// `_getAccessTokenInternal(provider, credentials)` asal (tanpa cabang gemini
/// khusus di sini — `get_access_token` di bawah menangani `gemini`).
async fn get_access_token_internal(provider: &str, credentials: &Value) -> Option<Value> {
    if provider == "gemini" {
        let rt = str_field(credentials, "refreshToken")?;
        let proxy_options = proxy_options_from_credentials(Some(credentials));
        return providers::refresh_google_token(rt, &oauth_client("gemini", "clientId"), &oauth_client("gemini", "clientSecret"), proxy_options.as_ref()).await;
    }
    match provider {
        "gemini-cli" | "antigravity" | "claude" | "codex" | "iflow" | "github" | "kiro"
        | "xai" | "grok-cli" | "gcli" | "codebuddy-cn" | "codebuddy-intl" | "trae"
        | "cline" | "clinepass" | "kimi" | "kimi-coding" | "nous" | "chatgpt"
        | "google-ai-plan" | "vertex" | "vertex-partner"
        | "minimax-code" | "minimax-code-global" | "opencode-go" | "opencode-zen"
        | "zed" | "windsurf" => {
            refresh_token_by_provider(provider, credentials).await
        }
        _ => None,
    }
}

/// `getAccessToken(provider, credentials)` asal.
pub async fn get_access_token(provider: &str, credentials: Option<&Value>) -> Option<Value> {
    let credentials = credentials?;
    if str_field(credentials, "refreshToken").is_none() {
        tracing::warn!(target: "TOKEN_REFRESH", "No valid refresh token available for provider: {provider}");
        return None;
    }
    get_access_token_internal(provider, credentials).await
}

/// `formatProviderCredentials(provider, credentials)` asal.
pub fn format_provider_credentials(provider: &str, credentials: &Value) -> Option<Value> {
    let known = crate::registry::by_id(provider).is_some();
    if !known {
        tracing::warn!(target: "TOKEN_REFRESH", "No configuration found for provider: {provider}");
        return None;
    }
    let get = |k: &str| credentials.get(k).cloned().unwrap_or(Value::Null);
    Some(match provider {
        "gemini" => json!({
            "apiKey": get("apiKey"),
            "accessToken": get("accessToken"),
            "projectId": get("projectId"),
        }),
        "claude" => json!({
            "apiKey": get("apiKey"),
            "accessToken": get("accessToken"),
        }),
        "codex" | "iflow" | "openai" | "openrouter" | "xai" | "grok-cli" => json!({
            "apiKey": get("apiKey"),
            "accessToken": get("accessToken"),
        }),
        "antigravity" | "gemini-cli" => json!({
            "accessToken": get("accessToken"),
            "refreshToken": get("refreshToken"),
            "projectId": get("projectId"),
        }),
        _ => json!({
            "apiKey": get("apiKey"),
            "accessToken": get("accessToken"),
            "refreshToken": get("refreshToken"),
        }),
    })
}

/// `getAllAccessTokens(userInfo)` asal: token per provider dari connections aktif.
pub async fn get_all_access_tokens(user_info: &Value) -> Map<String, Value> {
    let mut results = Map::new();
    if let Some(connections) = user_info.get("connections").and_then(Value::as_array) {
        for connection in connections {
            let active = connection.get("isActive").and_then(Value::as_bool) == Some(true);
            let Some(provider) = connection.get("provider").and_then(Value::as_str) else {
                continue;
            };
            if active {
                let creds = json!({ "refreshToken": connection.get("refreshToken").cloned().unwrap_or(Value::Null) });
                if let Some(token) = get_access_token(provider, Some(&creds)).await {
                    results.insert(provider.to_string(), token);
                }
            }
        }
    }
    results
}

/// `releaseConnection(connectionId)` asal.
pub fn release_connection(connection_id: &str) {
    if connection_id.is_empty() {
        return;
    }
    project_id_mod::remove_connection(Some(connection_id));
    tracing::debug!(target: "TOKEN_REFRESH", "Released connection resources [connectionId={connection_id}]");
}

/// Resolve proxy pool dari DB untuk psd credentials, lalu tulis field hasil
/// resolve (`connectionProxy*`, `strictProxy`, pool id) ke psd in-memory
/// `creds` agar refresh downstream memakai proxy yang sama dengan jalur
/// request (auth selection sudah menulis hasil resolve yang sama, tapi
/// pemanggil jalur background/quota membawa psd DB mentah dengan pool id
/// saja). Hanya dipanggil bila refresh benar-benar akan jalan. Field yang
/// absen di hasil resolve tidak menimpa nilai psd yang ada; `strictProxy`
/// psd asal tidak pernah diturunkan.
async fn ensure_resolved_proxy_psd(db: &DbPool, creds: &mut Value) {
    let Some(psd) = psd_of(creds).cloned() else {
        return;
    };
    if !psd_proxy_intended(&psd) {
        return;
    }
    // Resolver hanya membaca `proxyPoolId`; psd hasil auth menulis alias
    // `connectionProxyPoolId` — samakan sebelum resolve.
    let mut psd_for_resolve = psd.clone();
    if let Some(obj) = psd_for_resolve.as_object_mut() {
        if !obj.contains_key("proxyPoolId") {
            if let Some(pool) = psd_str(&psd, "connectionProxyPoolId") {
                obj.insert("proxyPoolId".to_string(), Value::String(pool.to_string()));
            }
        }
    }
    let resolved = crate::stub_lib_network_connectionProxy::resolve_connection_proxy_config(db, &psd_for_resolve).await;
    ensure_psd_carried(creds);
    let strict_was = psd.get("strictProxy").and_then(Value::as_bool) == Some(true);
    let mut merged = creds.get("providerSpecificData").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    for key in ["connectionProxyEnabled", "connectionProxyUrl", "connectionNoProxy", "vercelRelayUrl", "strictProxy", "proxyPoolId", "connectionProxyPoolId"] {
        if let Some(v) = resolved.get(key).filter(|v| !v.is_null()) {
            merged.insert(key.to_string(), v.clone());
        }
    }
    if let Some(pool) = resolved.get("proxyPoolId").filter(|v| !v.is_null()) {
        merged.insert("connectionProxyPoolId".to_string(), pool.clone());
    }
    if strict_was {
        merged.insert("strictProxy".to_string(), json!(true));
    }
    if let Some(obj) = creds.as_object_mut() {
        obj.insert("providerSpecificData".to_string(), Value::Object(merged));
    }
}

/// `_refreshProjectId(provider, connectionId, accessToken)` asal: invalidate
/// cache, lalu (hanya bila `EAGER_PROJECT_ID_REFRESH=true`) fetch projectId
/// secara non-blocking dan persist. Di sini fetch+persist di-spawn supaya
/// checkAndRefreshToken tidak tertahan persis asal; mode lazy (asal default)
/// tetap hanya invalidate.
fn refresh_project_id_nonblocking(
    db: &DbPool,
    provider: &str,
    connection_id: &str,
    access_token: &str,
) {
    if !needs_project_id(provider) || connection_id.is_empty() || access_token.is_empty() {
        return;
    }
    project_id_mod::invalidate_project_id(connection_id);
    if std::env::var("EAGER_PROJECT_ID_REFRESH").ok().as_deref() != Some("true") {
        return;
    }
    let db = db.clone();
    let provider = provider.to_string();
    let connection_id = connection_id.to_string();
    let access_token = access_token.to_string();
    tokio::spawn(async move {
        if let Some(project_id) = project_id_mod::get_project_id_for_connection_http(Some(&connection_id), Some(&access_token), &provider).await {
            if let Err(e) = update_provider_credentials(&db, &connection_id, &json!({ "projectId": project_id })).await {
                tracing::debug!(target: "TOKEN_REFRESH", "Failed to persist refreshed projectId [connectionId={connection_id}]: {e}");
            }
        }
    });
}

/// `updateProviderCredentials(connectionId, newCredentials)` asal: hanya field
/// yang hadir yang ditulis; `expiresIn` -> `expiresAt`, `expiresAt` dinormalisasi,
/// `providerSpecificData` digabung dangkal.
pub async fn update_provider_credentials(
    db: &DbPool,
    connection_id: &str,
    new_credentials: &Value,
) -> Result<bool> {
    let mut updates = Map::new();
    let present = |k: &str| new_credentials.get(k).filter(|v| !v.is_null());

    for key in ["accessToken", "refreshToken", "apiKey", "idToken", "lastRefreshAt", "expiresAt"] {
        if let Some(v) = present(key) {
            updates.insert(key.to_string(), v.clone());
        }
    }
    if let Some(exp_in) = new_credentials.get("expiresIn").filter(|v| js_truthy(Some(v))).and_then(Value::as_i64).or_else(|| new_credentials.get("expiresIn").filter(|v| js_truthy(Some(v))).and_then(Value::as_f64).map(|f| f as i64)) {
        updates.insert("expiresAt".to_string(), Value::String(to_expires_at(exp_in)));
        updates.insert("expiresIn".to_string(), json!(exp_in));
    } else if let Some(raw) = present("expiresAt") {
        if let Some(expires_at) = normalize_expires_at(Some(raw)) {
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&expires_at) {
                let secs = ((dt.timestamp_millis() - now_ms()) / 1000).max(1);
                updates.insert("expiresAt".to_string(), Value::String(expires_at));
                updates.insert("expiresIn".to_string(), json!(secs));
            }
        }
    }
    if let Some(psd) = present("providerSpecificData") {
        let mut merged = new_credentials
            .get("existingProviderSpecificData")
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        if let Some(o) = psd.as_object() {
            for (k, v) in o {
                merged.insert(k.clone(), v.clone());
            }
        }
        updates.insert("providerSpecificData".to_string(), Value::Object(merged));
    }
    let copilot = present("copilotToken");
    let copilot_exp = present("copilotTokenExpiresAt");
    if copilot.is_some() || copilot_exp.is_some() {
        let mut merged = updates
            .get("providerSpecificData")
            .and_then(|v| v.as_object())
            .cloned()
            .or_else(|| new_credentials.get("existingProviderSpecificData").and_then(|v| v.as_object()).cloned())
            .unwrap_or_default();
        if let Some(v) = copilot {
            merged.insert("copilotToken".to_string(), v.clone());
        }
        if let Some(v) = copilot_exp {
            merged.insert("copilotTokenExpiresAt".to_string(), v.clone());
        }
        updates.insert("providerSpecificData".to_string(), Value::Object(merged));
    }
    if let Some(v) = present("projectId") {
        updates.insert("projectId".to_string(), v.clone());
    }

    let result = connectionsRepo::update_provider_connection(db, connection_id, &Value::Object(updates)).await;
    match result {
        Ok(opt) => {
            tracing::info!(target: "TOKEN_REFRESH", "Credentials updated in localDb [connectionId={connection_id} success={}]", opt.is_some());
            Ok(opt.is_some())
        }
        Err(e) => {
            tracing::error!(target: "TOKEN_REFRESH", "Error updating credentials in localDb [connectionId={connection_id}]: {e}");
            Ok(false)
        }
    }
}

/// `checkAndRefreshToken(provider, credentials, options)` asal.
/// `options.force` = true melewati lead check (dipakai background scheduler).
pub async fn check_and_refresh_token(
    db: &DbPool,
    provider: &str,
    credentials: &Value,
    force: bool,
) -> Value {
    let mut creds = credentials.clone();
    // (a) connectionId dari id; psd dari _connection ikut dibawa ke atas.
    ensure_connection_id(&mut creds);
    ensure_psd_carried(&mut creds);

    // (b) Adopt latest DB tokens: refresh token berotasi tiap refresh;
    // memakai snapshot basi bisa mencabut sesi. Persis blok asal: hanya
    // bila DB lebih baru (`db_is_newer`) dan refreshToken berubah, field
    // `refreshToken/accessToken/expiresAt/lastRefreshAt` diadopt dengan
    // fallback truthiness JS (`latest.x || creds.x`).
    if let Some(conn_id) = creds.get("connectionId").and_then(Value::as_str).map(str::to_string) {
        if let Ok(Some(latest)) = connectionsRepo::get_provider_connection_by_id(db, &conn_id).await {
            adopt_latest_db_tokens(&mut creds, &latest);
        }
    }

    if force || should_refresh_credentials(provider, Some(&creds)) {
        let expires_ms = parse_ms(creds.get("expiresAt"));
        let remaining = expires_ms.map(|e| e - now_ms());
        let refresh_lead = get_refresh_lead_ms(provider);
        tracing::info!(
            target: "TOKEN_REFRESH",
            "Refreshing provider credentials proactively [provider={provider} expiresIn={} refreshLeadMs={} lastRefreshAt={}]",
            remaining.map(|r| (((r as f64) / 1000.0).round() as i64).to_string()).unwrap_or_else(|| "null".to_string()),
            refresh_lead,
            creds.get("lastRefreshAt").and_then(serde_json::Value::as_str).unwrap_or("null"),
        );
        // (c) Refresh benar-benar jalan: resolve proxy pool dari DB ke psd
        // dulu (hanya bila psd mengindikasikan proxy) supaya downstream
        // proxy-aware memakai proxy koneksi ini, bukan direct.
        ensure_resolved_proxy_psd(db, &mut creds).await;
        let refreshed_creds = refresh_provider_credentials_local(provider, &creds).await;
        if refreshed_creds.is_none() {
            // Tanpa log ini kegagalan refresh diam: upstream membalas 401 dan
            // UI hanya melihat invalid credentials tanpa sebab.
            tracing::warn!(target: "TOKEN_REFRESH", "Token refresh failed, keeping stored credentials [provider={provider}]");
        }
        if let Some(new_creds) = refreshed_creds {
            let has_token = ["accessToken", "apiKey", "copilotToken"].iter()
                .any(|k| js_truthy(new_creds.get(k)));
            if !has_token {
                tracing::warn!(target: "TOKEN_REFRESH", "Token refresh returned no access token [provider={provider}]");
            }
            if has_token {
                let mut merged = new_creds.clone();
                if let Some(obj) = merged.as_object_mut() {
                    obj.insert("existingProviderSpecificData".to_string(), creds.get("providerSpecificData").cloned().unwrap_or(Value::Null));
                }
                let conn_id = creds.get("connectionId").and_then(Value::as_str).unwrap_or("").to_string();
                let _ = update_provider_credentials(db, &conn_id, &merged).await;
                // Fallback expiresAt/psd memakai nilai pra-merge, persis
                // evaluasi RHS object literal asal (`|| creds.expiresAt`).
                let old_expires_at = creds.get("expiresAt").cloned();
                let old_psd = creds.get("providerSpecificData").cloned();
                if let (Some(obj), Some(nobj)) = (creds.as_object_mut(), new_creds.as_object()) {
                    for (k, v) in nobj {
                        obj.insert(k.clone(), v.clone());
                    }
                }
                // `expiresIn ? toExpiresAt : normalize(expiresAt) || expiresAt || creds.expiresAt` asal.
                let expires_at = new_creds
                    .get("expiresIn")
                    .filter(|v| js_truthy(Some(v)))
                    .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
                    .map(|s| Value::String(to_expires_at(s)))
                    .or_else(|| normalize_expires_at(new_creds.get("expiresAt")).map(Value::String))
                    .or_else(|| first_truthy(&[new_creds.get("expiresAt"), old_expires_at.as_ref()]).cloned())
                    .unwrap_or(Value::Null);
                if let Some(obj) = creds.as_object_mut() {
                    obj.insert("expiresAt".to_string(), expires_at);
                }
                if let Some(new_psd) = new_creds.get("providerSpecificData").and_then(|v| v.as_object()) {
                    let mut base = old_psd.as_ref().and_then(|v| v.as_object()).cloned().unwrap_or_default();
                    for (k, v) in new_psd {
                        base.insert(k.clone(), v.clone());
                    }
                    if let Some(obj) = creds.as_object_mut() {
                        obj.insert("providerSpecificData".to_string(), Value::Object(base));
                    }
                }
                let token = creds.get("accessToken").and_then(Value::as_str).unwrap_or("").to_string();
                // (d) Non-blocking persis asal: fetch+persist di-spawn.
                refresh_project_id_nonblocking(db, provider, &conn_id, &token);
            }
        }
    }

    // (e) GitHub Copilot token.
    if provider == "github" {
        let psd = creds.get("providerSpecificData").cloned().unwrap_or(Value::Null);
        if copilot_needs_refresh(Some(&psd), now_ms()) {
            let has_token = js_truthy(psd.get("copilotToken"));
            let expires_ms = psd.get("copilotTokenExpiresAt")
                .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64).or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()).map(|f| f as i64))))
                .map(|s| s * 1000)
                .unwrap_or(0);
            tracing::info!(
                target: "TOKEN_REFRESH",
                "Copilot token expiring soon or missing, refreshing proactively [provider={provider} expiresIn={}]",
                if has_token { ((expires_ms - now_ms()) / 1000).to_string() } else { "missing".to_string() },
            );
            if let Some(access) = creds.get("accessToken").and_then(Value::as_str).map(str::to_string) {
                // Resolve proxy pool ke psd dulu (bila diindikasikan), lalu
                // teruskan sebagai proxyOptions mentah ke hilir copilot.
                ensure_resolved_proxy_psd(db, &mut creds).await;
                let psd = creds.get("providerSpecificData").cloned().unwrap_or(Value::Null);
                let proxy_json = proxy_json_from_psd(Some(&psd));
                if let Some(result) = providers::refresh_copilot_token(&access, proxy_json.as_ref()).await {
                    let mut updated_psd = psd.as_object().cloned().unwrap_or_default();
                    updated_psd.insert("copilotToken".to_string(), result.get("token").cloned().unwrap_or(Value::Null));
                    updated_psd.insert("copilotTokenExpiresAt".to_string(), result.get("expiresAt").cloned().unwrap_or(Value::Null));
                    let conn_id = creds.get("connectionId").and_then(Value::as_str).unwrap_or("").to_string();
                    let _ = update_provider_credentials(db, &conn_id, &json!({ "providerSpecificData": Value::Object(updated_psd.clone()) })).await;
                    if let Some(obj) = creds.as_object_mut() {
                        obj.insert("providerSpecificData".to_string(), Value::Object(updated_psd));
                        obj.insert("copilotToken".to_string(), result.get("token").cloned().unwrap_or(Value::Null));
                    }
                }
            }
        }
    }

    creds
}

fn parse_ms(v: Option<&Value>) -> Option<i64> {
    // Nilai numerik: epoch detik (<1e12) -> ms, sisanya ms apa adanya —
    // konvensi `parseTimeMs` oauthCredentialManager (DB menulis ISO string,
    // pemanggil lain kadang membawa angka).
    if let Some(n) = v.and_then(Value::as_i64).or_else(|| v.and_then(Value::as_f64).map(|f| f as i64)) {
        return Some(if n < 1_000_000_000_000 { n * 1000 } else { n });
    }
    let s = v?.as_str()?;
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
        return Some(dt.timestamp_millis());
    }
    // Date.parse asal juga menerima datetime/tanggal tanpa timezone.
    for fmt in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%d %H:%M:%S"] {
        if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(s, fmt) {
            return Some(dt.and_utc().timestamp_millis());
        }
    }
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok().and_then(|d| d.and_hms_opt(0, 0, 0)).map(|dt| dt.and_utc().timestamp_millis())
}

/// `refreshGitHubAndCopilotTokens(credentials)` asal.
pub async fn refresh_github_and_copilot_tokens(credentials: &Value) -> Option<Value> {
    let rt = str_field(credentials, "refreshToken")?;
    let proxy_options = proxy_options_from_credentials(Some(credentials));
    let proxy_json = proxy_json_from_psd(psd_of(credentials));
    let new_creds = providers::refresh_access_token("github", rt, Some(credentials), proxy_options.as_ref()).await?;
    if new_creds.get("accessToken").and_then(Value::as_str).map(|s| s.is_empty()).unwrap_or(true) {
        return Some(new_creds);
    }
    let access = new_creds.get("accessToken")?.as_str()?.to_string();
    let Some(copilot) = providers::refresh_copilot_token(&access, proxy_json.as_ref()).await else {
        return Some(new_creds);
    };
    let mut out = new_creds.as_object()?.clone();
    out.insert("providerSpecificData".to_string(), json!({
        "copilotToken": copilot.get("token").cloned().unwrap_or(Value::Null),
        "copilotTokenExpiresAt": copilot.get("expiresAt").cloned().unwrap_or(Value::Null),
    }));
    Some(Value::Object(out))
}

pub fn module_name() -> &'static str {
    "src/sse/services/tokenRefresh.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_known() {
        let creds = json!({"apiKey":"k","accessToken":"a","refreshToken":"r","projectId":"p"});
        let f = format_provider_credentials("gemini", &creds).unwrap();
        assert_eq!(f.get("projectId").unwrap(), "p");
        assert!(format_provider_credentials("nope-xyz", &creds).is_none());
    }

    #[test]
    fn db_is_newer_cases() {
        let older = json!("2026-01-01T00:00:00.000Z");
        let newer = json!("2026-01-02T00:00:00.000Z");
        let bad = json!("bukan-tanggal");
        assert!(db_is_newer(Some(&newer), Some(&older)));
        assert!(!db_is_newer(Some(&older), Some(&newer)));
        assert!(!db_is_newer(Some(&older), Some(&older)));
        assert!(db_is_newer(Some(&newer), Some(&bad)));
        assert!(db_is_newer(Some(&newer), None));
        assert!(!db_is_newer(Some(&bad), Some(&older)));
        assert!(!db_is_newer(None, None));
        // Date.parse menerima tanggal saja.
        assert!(db_is_newer(Some(&json!("2026-01-02")), Some(&older)));
    }

    #[test]
    fn adopt_latest_db_tokens_cases() {
        // DB lebih baru + refreshToken berubah: adopt dengan fallback
        // truthiness (accessToken kosong -> lama, expiresAt absen -> tokenExpiresAt).
        let mut creds = json!({
            "refreshToken":"old","accessToken":"a-old",
            "expiresAt":"2026-01-01T00:00:00.000Z","lastRefreshAt":"2026-01-01T00:00:00.000Z"
        });
        let latest = json!({
            "refreshToken":"new","accessToken":"",
            "tokenExpiresAt":"2026-02-01T00:00:00.000Z","lastRefreshAt":"2026-01-02T00:00:00.000Z"
        });
        assert!(adopt_latest_db_tokens(&mut creds, &latest));
        assert_eq!(creds.get("refreshToken").and_then(Value::as_str), Some("new"));
        assert_eq!(creds.get("accessToken").and_then(Value::as_str), Some("a-old"));
        assert_eq!(creds.get("expiresAt").and_then(Value::as_str), Some("2026-02-01T00:00:00.000Z"));
        assert_eq!(creds.get("lastRefreshAt").and_then(Value::as_str), Some("2026-01-02T00:00:00.000Z"));

        // RefreshToken sama: tidak adopt walau DB lebih baru.
        let mut creds2 = json!({
            "refreshToken":"new","accessToken":"a",
            "expiresAt":"2026-01-01T00:00:00.000Z","lastRefreshAt":"2026-01-01T00:00:00.000Z"
        });
        assert!(!adopt_latest_db_tokens(&mut creds2, &latest));
        assert_eq!(creds2.get("accessToken").and_then(Value::as_str), Some("a"));

        // DB tidak lebih baru: tidak adopt.
        let mut creds3 = json!({
            "refreshToken":"old","accessToken":"a",
            "expiresAt":"2026-01-01T00:00:00.000Z","lastRefreshAt":"2026-03-01T00:00:00.000Z"
        });
        assert!(!adopt_latest_db_tokens(&mut creds3, &latest));
    }

    #[test]
    fn connection_id_and_psd_carried() {
        let mut creds = json!({"id":"conn-1","_connection":{"providerSpecificData":{"region":"us"}}});
        ensure_connection_id(&mut creds);
        ensure_psd_carried(&mut creds);
        assert_eq!(creds.get("connectionId").and_then(Value::as_str), Some("conn-1"));
        assert_eq!(creds.pointer("/providerSpecificData/region").and_then(Value::as_str), Some("us"));

        // connectionId kosong + id kosong: tidak diisi (truthiness JS).
        let mut creds = json!({"connectionId":"","id":""});
        ensure_connection_id(&mut creds);
        assert_eq!(creds.get("connectionId").and_then(Value::as_str), Some(""));

        // psd atas yang sudah ada tidak ditimpa _connection.
        let mut creds = json!({
            "providerSpecificData":{"connectionProxyUrl":"http://proxy:8080"},
            "_connection":{"providerSpecificData":{"connectionProxyUrl":"http://lama:1"}}
        });
        ensure_psd_carried(&mut creds);
        assert_eq!(creds.pointer("/providerSpecificData/connectionProxyUrl").and_then(Value::as_str), Some("http://proxy:8080"));
    }

    #[test]
    fn proxy_from_psd() {
        // psd hasil resolve auth: enabled+url+strict+pool alias.
        let creds = json!({"providerSpecificData":{
            "connectionProxyEnabled":true,
            "connectionProxyUrl":"http://proxy:8080",
            "strictProxy":true,
            "connectionProxyPoolId":"pool-1"
        }});
        let opts = proxy_options_from_credentials(Some(&creds)).expect("proxy intended");
        assert!(opts.is_enabled());
        assert_eq!(opts.raw_url(), Some("http://proxy:8080"));
        assert!(opts.strict_proxy);
        assert_eq!(opts.proxy_pool_id.as_deref(), Some("pool-1"));

        let pj = proxy_json_from_psd(psd_of(&creds)).expect("proxy json");
        assert_eq!(pj.get("proxyPoolId").and_then(Value::as_str), Some("pool-1"));

        // Tanpa indikasi proxy: None (jalur direct downstream dipertahankan).
        assert!(proxy_options_from_credentials(Some(&json!({"providerSpecificData":{"region":"us"}}))).is_none());
        assert!(proxy_options_from_credentials(None).is_none());
        assert!(proxy_json_from_psd(None).is_none());
        assert!(proxy_json_from_psd(Some(&json!({"connectionProxyEnabled":false}))).is_none());
    }

    #[test]
    fn copilot_needs_refresh_cases() {
        let now = 1_700_000_000_000_i64;
        let far = now / 1000 + 3600;
        // Token absen/kosong selalu refresh walau expiry jauh.
        assert!(copilot_needs_refresh(Some(&json!({"copilotTokenExpiresAt":far})), now));
        assert!(copilot_needs_refresh(Some(&json!({"copilotToken":"","copilotTokenExpiresAt":far})), now));
        assert!(copilot_needs_refresh(None, now));
        // Token ada + expiry jauh (angka atau string numerik): tidak refresh.
        assert!(!copilot_needs_refresh(Some(&json!({"copilotToken":"t","copilotTokenExpiresAt":far})), now));
        assert!(!copilot_needs_refresh(Some(&json!({"copilotToken":"t","copilotTokenExpiresAt":far.to_string()})), now));
        // Kedaluwarsa dalam buffer: refresh.
        assert!(copilot_needs_refresh(Some(&json!({"copilotToken":"t","copilotTokenExpiresAt":now / 1000 + 60})), now));
    }

    #[test]
    fn adopt_latest_db_tokens_rotation() {
        // DB lebih baru: adopt dengan fallback JS `latest.x || creds.x`.
        let mut creds = json!({
            "refreshToken": "rt-old", "accessToken": "at-old",
            "expiresAt": "2024-01-01T00:00:00.000Z", "lastRefreshAt": "2024-01-01T00:00:00.000Z",
        });
        let latest = json!({
            "refreshToken": "rt-new", "accessToken": "",
            "tokenExpiresAt": "2025-01-01T00:00:00.000Z", "lastRefreshAt": "2024-06-01T00:00:00.000Z",
        });
        assert!(adopt_latest_db_tokens(&mut creds, &latest));
        assert_eq!(creds.get("refreshToken").unwrap(), "rt-new");
        // accessToken DB kosong (falsy) -> token snapshot dipertahankan.
        assert_eq!(creds.get("accessToken").unwrap(), "at-old");
        // expiresAt DB absen -> tokenExpiresAt DB menang atas snapshot.
        assert_eq!(creds.get("expiresAt").unwrap(), "2025-01-01T00:00:00.000Z");
        assert_eq!(creds.get("lastRefreshAt").unwrap(), "2024-06-01T00:00:00.000Z");

        // DB tidak lebih baru -> tidak adopt.
        let mut creds = json!({"refreshToken": "rt-old", "lastRefreshAt": "2024-06-01T00:00:00.000Z"});
        let latest = json!({"refreshToken": "rt-new", "lastRefreshAt": "2024-01-01T00:00:00.000Z"});
        assert!(!adopt_latest_db_tokens(&mut creds, &latest));
        assert_eq!(creds.get("refreshToken").unwrap(), "rt-old");

        // refreshToken sama -> tidak adopt walau DB lebih baru.
        let mut creds = json!({"refreshToken": "rt-same", "lastRefreshAt": "2024-01-01T00:00:00.000Z"});
        let latest = json!({"refreshToken": "rt-same", "accessToken": "at-x", "lastRefreshAt": "2024-06-01T00:00:00.000Z"});
        assert!(!adopt_latest_db_tokens(&mut creds, &latest));
        assert!(creds.get("accessToken").is_none());

        // creds tanpa lastRefreshAt + DB punya -> adopt (sisi creds NaN).
        let mut creds = json!({"refreshToken": "rt-old"});
        let latest = json!({"refreshToken": "rt-new", "lastRefreshAt": "2024-06-01T00:00:00.000Z"});
        assert!(adopt_latest_db_tokens(&mut creds, &latest));
        assert_eq!(creds.get("refreshToken").unwrap(), "rt-new");
    }

    #[test]
    fn parse_ms_formats() {
        assert_eq!(parse_ms(Some(&json!("2024-01-01T00:00:00.000Z"))), Some(1704067200000));
        assert_eq!(parse_ms(Some(&json!("2024-06-01T12:00:00"))), Some(1717243200000));
        assert_eq!(parse_ms(Some(&json!("2024-01-01"))), Some(1704067200000));
        // Numerik: detik (<1e12) -> ms; ms (>=1e12) apa adanya.
        assert_eq!(parse_ms(Some(&json!(1700000000))), Some(1700000000000));
        assert_eq!(parse_ms(Some(&json!(1700000000000u64))), Some(1700000000000));
        assert_eq!(parse_ms(Some(&json!("bukan-tanggal"))), None);
        assert_eq!(parse_ms(Some(&json!(""))), None);
        assert_eq!(parse_ms(None), None);
    }

    #[test]
    fn refresh_lock_key_cases() {
        // Precedence asal: connectionId > id > email > name > suffix refreshToken.
        assert_eq!(refresh_lock_key("codex", &json!({"connectionId":"c1","id":"i1","email":"e@x","name":"n","refreshToken":"abcdefghijklmnopqrstuvwxyz"})), "codex:c1");
        assert_eq!(refresh_lock_key("codex", &json!({"id":"i1","email":"e@x"})), "codex:i1");
        assert_eq!(refresh_lock_key("codex", &json!({"email":"e@x","name":"n"})), "codex:e@x");
        assert_eq!(refresh_lock_key("codex", &json!({"connectionId":"","id":"i1"})), "codex:i1");
        // Fallback: 16 char terakhir refreshToken.
        assert_eq!(refresh_lock_key("codex", &json!({"refreshToken":"abcdefghijklmnopqrstuvwxyz"})), "codex:klmnopqrstuvwxyz");
        assert_eq!(refresh_lock_key("codex", &json!({})), "codex:default");
    }
}
