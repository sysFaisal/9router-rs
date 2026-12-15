//! Port dari 9router `open-sse/shared/mimoAccount.js` (331 baris).
//!
//! Helper sesi akun Xiaomi MiMo (kuota mingguan): tukar passToken dengan
//! service-session cookie mimo-server lewat SSO 2 fase `account.xiaomi.com`
//! (padanan MiMo Desktop ServiceTokenManager):
//! - PHASE 1: `GET /pass/serviceLogin?...&sid=<clusterSid>` dengan Cookie
//!   `{userId, passToken, cUserId}` -> `{code, location, ssecurity, nonce}`;
//!   `code !== 0` selalu gagal (tidak pernah diam-diam sukses).
//! - PHASE 2: `GET {location}&clientSign=sha1(nonce&ssecurity)` (base64 lalu
//!   `encodeURIComponent`), TANPA header Cookie apa pun, absorb Set-Cookie
//!   -> `serviceToken` (atau `{sid}_serviceToken`).
//!
//! Cache sesi per passToken+cluster (sha256 hex dari `{apiBase}|{passToken}`,
//! TTL 30 menit) + dedup inflight per kunci agar burst request tidak
//! menjalankan handshake SSO berulang.
//!
//! Keamanan:
//! - passToken/cookie tidak pernah masuk log/tracing/error text. Log hanya
//!   sid, status HTTP, code, keberadaan field, dan NAMA cookie (bukan nilai).
//!   Snippet body fase 1 asal sengaja tidak di-log (body bisa memuat data
//!   sensitif) — hanya field aman yang dipertahankan.
//! - ponytail (desktop cookie DB): tidak ada pembaca SQLite cookie Chromium
//!   lintas-proses lain di tree selain `sqlx` (sudah di Cargo.toml, dipakai
//!   db repos). Baca dilakukan persis mekanisme asal yang aman: COPY file
//!   byte-copy ke temp (0600 di unix, nama acak `getrandom`) lalu query
//!   READ-ONLY terparameterisasi pada COPY, file copy dihapus di semua jalur.
//!   DB asli tidak pernah dibuka/di-lock. Copy gagal/torn/sqlite error ->
//!   `None` (fail-closed, tanpa fallback karangan).
//! - ponytail (redirect fase 2): `proxy_aware_fetch` final tidak punya
//!   permukaan redirect manual (`redirect: "manual"` JS), jadi fase 2
//!   memakai client reqwest lokal `redirect(Policy::none())` dengan proxy
//!   dari `resolve_proxy_url` (resolusi sama seperti `proxy_aware_fetch`:
//!   connection proxy lalu env) lalu mengikuti redirect manual ≤8 hop
//!   sambil absorb Set-Cookie per hop — persis JS. Relay Vercel/TLS-fallback
//!   `proxy_aware_fetch` tidak berlaku di fase 2 (client langsung, pola
//!   sama seperti `login_fetch` di `mimoLoginSession.rs`).
//! - SHA-1 diimplementasikan lokal (crate `sha1` tidak ada di Cargo.toml;
//!   dependency baru dilarang).
//!
//! Deklarasi: modul ini dideklarasikan SATU tempat di tree-root executors
//! (`open-sse/executors/index.rs` sebagai `mimo_account`) — ponytail
//! koordinator: hoist ke deklarasi crate root bila pemakai lain masuk.

#![allow(dead_code)]

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Map, Value as JsonValue};
use sha2::{Digest, Sha256};
use sqlx::Row;
use tokio::sync::Notify;

use crate::open_sse_executors::base::Headers;
use crate::open_sse_utils_proxy_fetch::{
    proxy_aware_fetch, resolve_proxy_url, ProxyAwareFetchOptions, ProxyOptions,
};

/// `API_BASE_BY_REGION` (mimoAccount.js) — host akun per cluster.
pub const API_BASE_BY_REGION: &[(&str, &str)] = &[
    ("cn", "https://mimo-server-cn.xiaomimimo.com"),
    ("sgp", "https://mimo-server-sgp.xiaomimimo.com"),
    ("ams", "https://mimo-server-ams.xiaomimimo.com"),
    ("ru", "https://mimo-server-ru.xiaomimimo.com"),
    ("in", "https://mimo-server-in.xiaomimimo.com"),
];
/// `DEFAULT_API_BASE = API_BASE_BY_REGION.sgp`.
pub const DEFAULT_API_BASE: &str = "https://mimo-server-sgp.xiaomimimo.com";
/// `SID_BY_REGION` — sid per cluster `mimo<code>`.
pub const SID_BY_REGION: &[(&str, &str)] = &[
    ("cn", "mimopc"),
    ("sgp", "mimosgp"),
    ("ams", "mimoams"),
    ("ru", "mimoru"),
    ("in", "mimoin"),
];
/// `ACCOUNT_HOST`.
pub const ACCOUNT_HOST: &str = "account.xiaomi.com";
/// `API_UA` / `MIMO_API_UA`.
pub const API_UA: &str =
    "miNative PC/Normal Windows_NT/10.0.19045 SDKV/1.0.0 DEVT/PC DEVS/Windows APP/miaccount_desktop APPV/0.1.0";
/// `MIMO_API_UA`.
pub const MIMO_API_UA: &str = API_UA;
/// `SSO_UA`.
pub const SSO_UA: &str = "MiClaw/1.0";
/// `MIMO_API_BASE`.
pub const MIMO_API_BASE: &str = DEFAULT_API_BASE;
/// `COOKIE_TTL_MS`.
pub const COOKIE_TTL_MS: i64 = 30 * 60 * 1000;

/// `sidForRegion(region)`: region tak dikenal/kosong -> SGP.
pub fn sid_for_region(region: &str) -> &'static str {
    let r = region.to_lowercase();
    SID_BY_REGION
        .iter()
        .find(|(code, _)| *code == r)
        .map(|(_, sid)| *sid)
        .unwrap_or("mimosgp")
}

/// Base mimo-server untuk region (internal; lihat [`resolve_mimo_server_base`]).
pub fn api_base_for_region(region: &str) -> &'static str {
    let r = region.to_lowercase();
    API_BASE_BY_REGION
        .iter()
        .find(|(code, _)| *code == r)
        .map(|(_, base)| *base)
        .unwrap_or(DEFAULT_API_BASE)
}

/// `resolveMimoServerBase(providerSpecificData)`: `region` huruf kecil,
/// tak dikenal/kosong -> SGP (default internasional).
pub fn resolve_mimo_server_base(provider_specific_data: Option<&JsonValue>) -> &'static str {
    let region = provider_specific_data
        .and_then(|d| d.get("region"))
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_lowercase();
    api_base_for_region(&region)
}

/// Urutan jar dipertahankan (object JS): set menimpa nilai di posisi pertama.
pub type Jar = Vec<(String, String)>;

fn jar_get<'a>(jar: &'a Jar, name: &str) -> Option<&'a str> {
    jar.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

fn jar_set(jar: &mut Jar, name: &str, value: &str) {
    if let Some((_, v)) = jar.iter_mut().find(|(k, _)| k == name) {
        *v = value.to_string();
    } else {
        jar.push((name.to_string(), value.to_string()));
    }
}

/// `cookieHeader(jar)`: hanya entri non-kosong, gabung `; `.
pub fn cookie_header(jar: &Jar) -> String {
    jar.iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// `absorbSetCookie(jar, res)`: regex asal `/^([^=]+)=([^;]*)/` atas
/// nilai ter-trim; hanya nilai non-kosong yang masuk jar.
fn absorb_set_cookie(jar: &mut Jar, headers: &reqwest::header::HeaderMap) {
    for value in headers.get_all(reqwest::header::SET_COOKIE) {
        let Ok(text) = value.to_str() else { continue };
        let trimmed = text.trim();
        let Some(eq) = trimmed.find('=') else { continue };
        if eq == 0 {
            continue;
        }
        let name = &trimmed[..eq];
        let rest = &trimmed[eq + 1..];
        let val = rest.split(';').next().unwrap_or("");
        if !val.is_empty() {
            jar_set(jar, name, val);
        }
    }
}

/// `encodeURIComponent` (JS): semua kecuali `A-Z a-z 0-9 - _ . ! ~ * ' ( )`.
pub fn encode_uri_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        let unescaped = matches!(
            byte,
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
        );
        if unescaped {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// SHA-1 lokal (FIPS 180-1). Digest 20 byte. Crate `sha1` tidak ada di
/// Cargo.toml dan dependency baru dilarang.
pub fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k): (u32, u32) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let tmp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = tmp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// `signatureClientSign(nonce, ssecurity)`:
/// `encodeURIComponent(base64(sha1("nonce=<nonce>[&<ssecurity>]")))`.
/// ssecurity ditambah persis apa adanya bila `trim()`-nya non-kosong
/// (semantik string asal dipertahankan).
pub fn signature_client_sign(nonce: &str, ssecurity: &str) -> String {
    let mut input = format!("nonce={nonce}");
    if !ssecurity.trim().is_empty() {
        input.push('&');
        input.push_str(ssecurity);
    }
    encode_uri_component(&STANDARD.encode(sha1_digest(input.as_bytes())))
}

/// Kunci cache sesi: sha256 hex dari `{apiBase}|{passToken}` — passToken
/// mentah tidak pernah menjadi kunci maupun muncul di log/error.
pub fn mimo_cache_key(pass_token: &str, api_base: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(format!("{api_base}|{pass_token}").as_bytes());
    let mut out = String::with_capacity(64);
    for b in hasher.finalize() {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// `desktopCookiePath()`: profil Electron MiMo Desktop per platform.
/// Home dari env `HOME`/`USERPROFILE` (tanpa crate baru).
pub fn desktop_cookie_path() -> PathBuf {
    let home = std::env::var("HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("USERPROFILE").ok().filter(|s| !s.is_empty()))
        .unwrap_or_default();
    let mut path = PathBuf::from(home);
    let segments: &[&str] = match std::env::consts::OS {
        "windows" => &[
            "AppData",
            "Roaming",
            "Xiaomi MiMo",
            "Partitions",
            "xiaomi-account",
            "Network",
            "Cookies",
        ],
        "macos" => &[
            "Library",
            "Application Support",
            "Xiaomi MiMo",
            "Partitions",
            "xiaomi-account",
            "Network",
            "Cookies",
        ],
        _ => &[
            ".config",
            "Xiaomi MiMo",
            "Partitions",
            "xiaomi-account",
            "Network",
            "Cookies",
        ],
    };
    for segment in segments {
        path.push(segment);
    }
    path
}

/// Copy cookie DB ke temp 0600 (unix) dengan `create_new` — tidak pernah
/// mengikuti symlink/temp yang sudah ada. Gagal semua percobaan -> `None`.
/// ponytail: copy bisa torn saat Desktop menulis bersamaan; pembacaan
/// sqlite atas copy torn gagal tertutup menjadi `None` (perilaku asal sama).
fn copy_cookie_db(src: &Path) -> Option<PathBuf> {
    for _ in 0..8 {
        let mut rand = [0u8; 4];
        if getrandom::fill(&mut rand).is_err() {
            return None;
        }
        let suffix: String = rand.iter().map(|b| format!("{b:02x}")).collect();
        let tmp = std::env::temp_dir().join(format!("9r-mimo-cookies-{}-{suffix}.db", std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut dest = match options.open(&tmp) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        };
        let copied = std::fs::File::open(src)
            .and_then(|mut source| std::io::copy(&mut source, &mut dest).map(|_| ()))
            .and_then(|()| dest.flush());
        if copied.is_ok() {
            return Some(tmp);
        }
        let _ = std::fs::remove_file(&tmp);
        return None;
    }
    None
}

/// Baca jar dari COPY cookie DB: koneksi read-only `sqlx` atas copy saja,
/// query terparameterisasi persis asal. Semua kegagalan -> `None`.
async fn read_cookie_jar(copy_path: &Path) -> Option<Jar> {
    use sqlx::ConnectOptions;
    // `filename` biasa tetap bisa membuat sidecar wal/shm pada copy;
    // URI `mode=ro` menolak segala tulis dan sidecar (defense in depth:
    // ini copy sekali pakai, tapi cookie DB tidak pernah disentuh tulis).
    // Path temp kami hanya [a-z0-9/._-] dari temp_dir absolut + pid — aman
    // sebagai URI tanpa encoding bila temp_dir tidak eksotik; path lain
    // gagal parse -> None (fail-closed).
    let uri = format!("sqlite://{}?mode=ro", copy_path.display());
    let options = match uri.parse::<sqlx::sqlite::SqliteConnectOptions>() {
        Ok(parsed) => parsed,
        Err(_) => return None,
    };
    let mut conn = options.connect().await.ok()?;
    let host_key = format!(".{ACCOUNT_HOST}");
    let rows = sqlx::query("SELECT name, value FROM cookies WHERE host_key = ?")
        .bind(host_key)
        .fetch_all(&mut conn)
        .await
        .ok()?;
    drop(conn);
    let mut jar: Jar = Vec::new();
    for row in &rows {
        let name: Option<String> = row.try_get("name").ok()?;
        let value: Option<String> = row.try_get("value").ok()?;
        if let (Some(name), Some(value)) = (name, value) {
            jar_set(&mut jar, &name, &value);
        }
    }
    Some(jar)
}

/// `readDesktopAccountCookies()`: copy-then-read-only (lihat header modul);
/// `None` bila file tidak ada, copy gagal (terkunci Desktop), atau jar
/// tidak memuat passToken truthy.
pub async fn read_desktop_account_cookies() -> Option<Jar> {
    let src = desktop_cookie_path();
    if !src.exists() {
        return None;
    }
    let tmp = copy_cookie_db(&src)?;
    let jar = read_cookie_jar(&tmp).await;
    let _ = std::fs::remove_file(&tmp);
    jar.filter(|j| jar_get(j, "passToken").is_some_and(|v| !v.is_empty()))
}

/// Hasil `readDesktopPassToken()` (field camelCase asal -> snake_case).
#[derive(Debug, Clone)]
pub struct DesktopPassToken {
    pub pass_token: String,
    pub user_id: Option<String>,
    pub c_user_id: Option<String>,
}

/// `readDesktopPassToken()`: passToken + identitas dari profil Desktop.
pub async fn read_desktop_pass_token() -> Option<DesktopPassToken> {
    let jar = read_desktop_account_cookies().await?;
    let pass_token = jar_get(&jar, "passToken")?.to_string();
    let pick = |key: &str| {
        jar_get(&jar, key)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    Some(DesktopPassToken {
        pass_token,
        user_id: pick("userId"),
        c_user_id: pick("cUserId"),
    })
}

// --- cache + inflight dedup ---

struct CacheEntry {
    cookie: String,
    at_ms: i64,
}

fn cookie_cache() -> &'static Mutex<HashMap<String, CacheEntry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, CacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock_cache() -> std::sync::MutexGuard<'static, HashMap<String, CacheEntry>> {
    cookie_cache().lock().unwrap_or_else(|e| e.into_inner())
}

fn cache_get_fresh(key: &str) -> Option<String> {
    let guard = lock_cache();
    let entry = guard.get(key)?;
    if now_ms() - entry.at_ms < COOKIE_TTL_MS {
        Some(entry.cookie.clone())
    } else {
        None
    }
}

/// Sel inflight bersama: leader menulis hasil final (sukses/gagal) di sini
/// lalu `notify_waiters`; waiter membaca state, bukan permit, sehingga
/// tidak ada missed-wakeup. Semantik promise asal: selalu resolve
/// (gagal = `None`), tidak pernah reject.
struct InflightCell {
    state: Mutex<InflightState>,
    notify: Notify,
}

struct InflightState {
    done: bool,
    result: Option<String>,
}

impl InflightCell {
    fn new() -> Self {
        InflightCell {
            state: Mutex::new(InflightState {
                done: false,
                result: None,
            }),
            notify: Notify::new(),
        }
    }

    async fn wait_result(&self) -> Option<String> {
        loop {
            {
                let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if guard.done {
                    return guard.result.clone();
                }
            }
            self.notify.notified().await;
        }
    }

    fn finish(&self, result: Option<String>) {
        {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.done = true;
            guard.result = result;
        }
        self.notify.notify_waiters();
    }
}

fn inflight_map() -> &'static Mutex<HashMap<String, Arc<InflightCell>>> {
    static INFLIGHT: OnceLock<Mutex<HashMap<String, Arc<InflightCell>>>> = OnceLock::new();
    INFLIGHT.get_or_init(|| Mutex::new(HashMap::new()))
}

// --- akuisisi sesi ---

/// Ekstrak literal nonce mentah: regex asal `/"nonce"\s*:\s*(\d+)/`.
/// Nonce > 2^53 kehilangan presisi di JSON.parse, jadi tanda tangan memakai
/// literal teks ini.
fn extract_raw_nonce(clean: &str) -> Option<String> {
    let start = clean.find("\"nonce\"")? + "\"nonce\"".len();
    let rest = &clean[start..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        Some(digits)
    }
}

fn nonce_string(value: &JsonValue) -> Option<String> {
    match value {
        JsonValue::String(s) if !s.is_empty() => Some(s.clone()),
        JsonValue::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// GET fase 2 dengan redirect manual (`redirect: "manual"` JS): client
/// reqwest lokal `Policy::none()`, proxy dari [`resolve_proxy_url`]
/// (connection proxy -> env, sama seperti `proxy_aware_fetch`), TANPA
/// header Cookie apa pun (spek kritis Desktop). Client dibangun per hop
/// (≤8, hanya jalur login) agar resolusi proxy per-host tetap benar.
/// Kegagalan apa pun -> `None` (asal: throw lalu ditangkap caller).
async fn fetch_manual_redirect_get(
    url: &str,
    proxy_options: Option<&ProxyOptions>,
) -> Option<reqwest::Response> {
    let mut builder = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none());
    match resolve_proxy_url(url, proxy_options) {
        Some(proxy_url) => {
            builder = builder.proxy(reqwest::Proxy::all(&proxy_url).ok()?);
        }
        None => {
            builder = builder.no_proxy();
        }
    }
    let client = builder.build().ok()?;
    client.get(url).header("User-Agent", SSO_UA).send().await.ok()
}

/// `acquireViaDesktopPhases(passJar, proxyOptions, apiBase, sid)` —
/// `api_base` tidak dipakai asal (hanya diteruskan); dipertahankan di
/// signature untuk paritas. Mengembalikan cookie header sesi atau `None`.
///
/// Kegagalan jaringan dipertahankan sebagai degrade `None` (asal: throw
/// lalu ditangkap caller); pesan error jaringan TIDAK di-log.
async fn acquire_via_desktop_phases(
    pass_jar: &Jar,
    proxy_options: Option<&ProxyOptions>,
    _api_base: &str,
    sid: &str,
) -> Option<String> {
    let mut jar = pass_jar.clone();

    // PHASE 1 — satu panggilan serviceLogin dengan sid TARGET.
    // Desktop hanya mengirim userId/passToken/cUserId (cookie lain tidak).
    let mut p1_jar: Jar = Vec::new();
    for key in ["userId", "passToken", "cUserId"] {
        if let Some(v) = jar_get(&jar, key) {
            if !v.is_empty() {
                p1_jar.push((key.to_string(), v.to_string()));
            }
        }
    }
    let p1_url = format!(
        "https://{ACCOUNT_HOST}/pass/serviceLogin?_locale=zh_CN&_snsNone=true&sid={}&_json=true",
        encode_uri_component(sid)
    );
    let mut p1_headers = Headers::new();
    p1_headers.set("Cookie", &cookie_header(&p1_jar));
    p1_headers.set("User-Agent", SSO_UA);
    p1_headers.set("Accept", "application/json");
    let p1_options = ProxyAwareFetchOptions {
        method: None,
        headers: p1_headers,
        body: None,
        ..Default::default()
    };
    let p1 = match proxy_aware_fetch(&p1_url, &p1_options, proxy_options).await {
        Ok(response) => response,
        Err(_) => {
            tracing::debug!(target: "mimoAccount", "desktopPhase fail: phase1 sid={sid} fetch-error");
            return None;
        }
    };
    let p1_status = p1.status().as_u16();
    // Header dibaca sebelum body dikonsumsi (respons reqwest sekali pakai).
    let p1_resp_headers = p1.headers().clone();
    let raw = p1.text().await.unwrap_or_default();
    let clean = raw.strip_prefix("&&&START&&&").unwrap_or(raw.as_str());
    let raw_nonce = extract_raw_nonce(clean);
    let mut parsed: Option<JsonValue> = serde_json::from_str(clean).ok();
    // Asal: `if (rawNonce && j) j.nonce = rawNonce;`
    if let (Some(nonce), Some(obj)) = (&raw_nonce, parsed.as_mut().and_then(JsonValue::as_object_mut)) {
        obj.insert("nonce".to_string(), JsonValue::String(nonce.clone()));
    }

    let code_label = |j: &Option<JsonValue>| -> String {
        match j.as_ref().and_then(|v| v.get("code")).and_then(JsonValue::as_f64) {
            Some(c) if c.fract() == 0.0 => (c as i64).to_string(),
            Some(c) => c.to_string(),
            None => "?".to_string(),
        }
    };
    let code_is_zero = parsed
        .as_ref()
        .and_then(|j| j.get("code"))
        .and_then(JsonValue::as_f64)
        .is_some_and(|c| c == 0.0);
    let location = parsed
        .as_ref()
        .and_then(|j| j.get("location"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let nonce_value = raw_nonce
        .clone()
        .or_else(|| parsed.as_ref().and_then(|j| j.get("nonce")).and_then(nonce_string));
    let ssecurity = parsed
        .as_ref()
        .and_then(|j| j.get("ssecurity"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if !code_is_zero || location.is_none() || nonce_value.is_none() || ssecurity.is_none() {
        // Tanpa snippet body asal: hanya field aman (sid/status/code/flag).
        let second_validation = match parsed.as_ref().and_then(|j| j.get("bSecondValidation")) {
            Some(JsonValue::Bool(b)) => b.to_string(),
            Some(JsonValue::Number(n)) => n.to_string(),
            _ => "?".to_string(),
        };
        let notification = match parsed.as_ref().and_then(|j| j.get("notificationUrl")) {
            Some(JsonValue::Null) | None => "no",
            _ => "present",
        };
        tracing::debug!(
            target: "mimoAccount",
            "desktopPhase fail: phase1 sid={sid} http={p1_status} code={} hasLoc={} secondValidation={second_validation} notificationUrl={notification}",
            code_label(&parsed),
            location.is_some()
        );
        return None;
    }
    let location = location.unwrap_or_default();
    let ssecurity = ssecurity.unwrap_or_default();
    absorb_set_cookie(&mut jar, &p1_resp_headers);

    // PHASE 2 — clientSign redirect. KRITIS (app.asar/SSO_curl.cpp):
    // TIDAK boleh mengirim Cookie header apa pun di fase ini.
    let sep = if location.contains('?') { "&" } else { "?" };
    let sign_nonce = raw_nonce.clone().or(nonce_value).unwrap_or_default();
    let mut current = format!(
        "{location}{sep}clientSign={}",
        signature_client_sign(&sign_nonce, &ssecurity)
    );

    for _hop in 0..8 {
        // `redirect: "manual"` JS: jangan ikuti redirect otomatis — Set-Cookie
        // hop antara (serviceToken) hilang bila redirect diikuti reqwest.
        // Error fetch/URL invalid: asal throw -> caller menangkap -> None.
        // URL tujuan (memuat clientSign) tidak pernah di-log.
        let Some(res) = fetch_manual_redirect_get(&current, proxy_options).await else {
            tracing::debug!(target: "mimoAccount", "desktopPhase fail: phase2 sid={sid} fetch-error");
            return None;
        };
        absorb_set_cookie(&mut jar, res.headers());
        let status = res.status().as_u16();
        if (300..400).contains(&status) {
            let next_loc = res
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            match next_loc {
                Some(loc) => match reqwest::Url::parse(&current).and_then(|u| u.join(&loc)) {
                    Ok(joined) => {
                        current = joined.to_string();
                        continue;
                    }
                    Err(_) => {
                        tracing::debug!(target: "mimoAccount", "desktopPhase fail: phase2 sid={sid} bad-redirect");
                        return None;
                    }
                },
                None => break,
            }
        }
        break;
    }

    let sid_key = format!("{sid}_serviceToken");
    if jar_get(&jar, "serviceToken").is_none() {
        if let Some(v) = jar_get(&jar, &sid_key).map(str::to_string) {
            jar_set(&mut jar, "serviceToken", &v);
        }
    }

    if jar_get(&jar, "serviceToken").is_none() {
        // Hanya NAMA cookie (asal sama); nilai tidak pernah di-log.
        let names: Vec<&str> = jar.iter().map(|(k, _)| k.as_str()).collect();
        tracing::debug!(
            target: "mimoAccount",
            "desktopPhase fail: phase2 no serviceToken sid={sid} jar=[{}]",
            names.join(",")
        );
        return None;
    }
    let mut out: Jar = Vec::new();
    for (k, v) in &jar {
        if v.is_empty() {
            continue;
        }
        // Asal: `k === "serviceToken" || k === "userId" || /_(ph|slh)$/.test(k)`
        if k == "serviceToken" || k == "userId" || k.ends_with("_ph") || k.ends_with("_slh") {
            out.push((k.clone(), v.clone()));
        }
    }
    Some(cookie_header(&out))
}

/// `acquireServiceCookie(passJar, proxyOptions, apiBase, region)`:
/// CN selalu direct (proxy diabaikan), sid per cluster.
async fn acquire_service_cookie(
    pass_jar: &Jar,
    proxy_options: Option<&ProxyOptions>,
    api_base: &str,
    region: &str,
) -> Option<String> {
    let r = region.to_lowercase();
    let effective_proxy: Option<&ProxyOptions> = if r == "cn" { None } else { proxy_options };
    let sid = sid_for_region(&r);
    let via_desktop = acquire_via_desktop_phases(pass_jar, effective_proxy, api_base, sid).await;
    if via_desktop.is_some() {
        tracing::debug!(target: "mimoAccount", "desktop 2-phase OK (sid={sid})");
    }
    via_desktop
}

/// `getServiceCookie(providerSpecificData, proxyOptions)`:
/// jar dari `mimoPassToken` override atau cookie DB desktop (copy-read),
/// cache per passToken+cluster, dedup inflight. Mengembalikan
/// `(cookie, reason)` dengan reason `no-pass-token`/`sso-failed` persis asal.
async fn get_service_cookie(
    provider_specific_data: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> (Option<String>, Option<&'static str>) {
    let api_base = resolve_mimo_server_base(provider_specific_data);
    let pass_jar: Jar = match provider_specific_data
        .and_then(|d| d.get("mimoPassToken"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
    {
        Some(pass_token) => {
            let mut jar: Jar = vec![("passToken".to_string(), pass_token.to_string())];
            if let Some(user_id) = provider_specific_data
                .and_then(|d| d.get("mimoUserId"))
                .and_then(JsonValue::as_str)
            {
                jar.push(("userId".to_string(), user_id.to_string()));
            }
            if let Some(c_user_id) = provider_specific_data
                .and_then(|d| d.get("mimoCUserId"))
                .and_then(JsonValue::as_str)
            {
                jar.push(("cUserId".to_string(), c_user_id.to_string()));
            }
            jar
        }
        None => match read_desktop_account_cookies().await {
            Some(jar) => jar,
            None => return (None, Some("no-pass-token")),
        },
    };

    let pass_token = jar_get(&pass_jar, "passToken").unwrap_or("").to_string();
    if pass_token.is_empty() {
        return (None, Some("no-pass-token"));
    }
    let key = mimo_cache_key(&pass_token, api_base);

    if let Some(cookie) = cache_get_fresh(&key) {
        return (Some(cookie), None);
    }

    let (cell, is_leader) = {
        let mut map = inflight_map().lock().unwrap_or_else(|e| e.into_inner());
        match map.get(&key) {
            Some(existing) => (existing.clone(), false),
            None => {
                let cell = Arc::new(InflightCell::new());
                map.insert(key.clone(), cell.clone());
                (cell, true)
            }
        }
    };

    if !is_leader {
        return match cell.wait_result().await {
            Some(cookie) => (Some(cookie), None),
            None => match cache_get_fresh(&key) {
                Some(cookie) => (Some(cookie), None),
                None => (None, Some("sso-failed")),
            },
        };
    }

    let region = provider_specific_data
        .and_then(|d| d.get("region"))
        .and_then(JsonValue::as_str)
        .unwrap_or("sgp");
    let cookie = acquire_service_cookie(&pass_jar, proxy_options, api_base, region).await;

    if let Some(cookie) = &cookie {
        lock_cache().insert(
            key.clone(),
            CacheEntry {
                cookie: cookie.clone(),
                at_ms: now_ms(),
            },
        );
    }
    cell.finish(cookie.clone());
    {
        let mut map = inflight_map().lock().unwrap_or_else(|e| e.into_inner());
        map.remove(&key);
    }

    match cookie {
        Some(cookie) => (Some(cookie), None),
        None => (None, Some("sso-failed")),
    }
}

/// `invalidateMimoAccountCookieCache()`: buang semua sesi ter-cache
/// (handshake inflight yang berjalan tidak dibatalkan — semantik asal).
pub fn invalidate_mimo_account_cookie_cache() {
    lock_cache().clear();
}

/// `getMimoAccountCookie(providerSpecificData, proxyOptions)`:
/// cookie sesi mimo-server untuk panggilan upstream `/api/route/*`,
/// atau `None` bila tidak tersedia. Tidak pernah melempar (fail-open
/// ke jalur cloud oleh pemanggil).
pub async fn get_mimo_account_cookie(
    provider_specific_data: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> Option<String> {
    let (cookie, _) = get_service_cookie(provider_specific_data, proxy_options).await;
    cookie
}

/// Bangun `providerSpecificData` untuk panggilan
/// `getMimoAccountCookie({region, mimoPassToken, mimoUserId, mimoCUserId}, …)`
/// persis `ensureServiceSession` JS (`src/lib/mimoLoginSession.js`):
/// `region` hanya bila non-kosong; identitas hanya bila `Some` non-kosong
/// (JS `null`/undefined diabaikan hilir). Nilai tidak pernah di-log.
pub fn build_pass_token_psd(
    region: &str,
    pass_token: &str,
    user_id: Option<&str>,
    c_user_id: Option<&str>,
) -> JsonValue {
    let mut psd = Map::new();
    if !region.is_empty() {
        psd.insert("region".to_string(), JsonValue::String(region.to_string()));
    }
    psd.insert(
        "mimoPassToken".to_string(),
        JsonValue::String(pass_token.to_string()),
    );
    if let Some(v) = user_id.filter(|s| !s.is_empty()) {
        psd.insert("mimoUserId".to_string(), JsonValue::String(v.to_string()));
    }
    if let Some(v) = c_user_id.filter(|s| !s.is_empty()) {
        psd.insert("mimoCUserId".to_string(), JsonValue::String(v.to_string()));
    }
    JsonValue::Object(psd)
}

/// Tukar passToken yang ditangkap sesi login web dengan cookie sesi
/// mimo-server — padanan panggilan dynamic-import di `ensureServiceSession`
/// JS ke `getMimoAccountCookie(psd, proxyOptions)`:
/// `proxyOptions = proxyUrl ? {enabled:true, url} : null` (di sini
/// `ProxyOptions::default()`; CN tetap selalu direct di hilir).
/// Mengembalikan `None` pada kegagalan apa pun (tidak pernah sukses palsu);
/// passToken/cookie tidak pernah masuk log.
pub async fn exchange_pass_token_for_service_cookie(
    region: &str,
    pass_token: &str,
    user_id: Option<&str>,
    c_user_id: Option<&str>,
    proxy_url: Option<&str>,
) -> Option<String> {
    let psd = build_pass_token_psd(region, pass_token, user_id, c_user_id);
    let proxy_options = match proxy_url.filter(|u| !u.trim().is_empty()) {
        Some(u) => ProxyOptions {
            enabled: true,
            url: Some(u.to_string()),
            ..Default::default()
        },
        None => ProxyOptions::default(),
    };
    get_mimo_account_cookie(Some(&psd), Some(&proxy_options)).await
}

/// `getMimoAccountUsage(providerSpecificData, proxyOptions)`:
/// kuota mingguan dari account service. Bentuk asal dipertahankan:
/// `{error}` atau `{percent?, resetDate?, resetAt?}` (field absen bila
/// tidak ada di respons). Timeout 10s persis asal (`AbortSignal.timeout`).
pub async fn get_mimo_account_usage(
    provider_specific_data: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    let (cookie, reason) = get_service_cookie(provider_specific_data, proxy_options).await;
    let Some(cookie) = cookie else {
        return json!({
            "error": if reason == Some("no-pass-token") { "no-session" } else { "session-failed" }
        });
    };
    let url = format!(
        "{}/api/user/usage",
        resolve_mimo_server_base(provider_specific_data)
    );
    let mut headers = Headers::new();
    headers.set("User-Agent", API_UA);
    headers.set("Cookie", &cookie);
    headers.set("Accept", "application/json");
    let options = ProxyAwareFetchOptions {
        method: None,
        headers,
        body: None,
        ..Default::default()
    };
    let response = match tokio::time::timeout(
        Duration::from_secs(10),
        proxy_aware_fetch(&url, &options, proxy_options),
    )
    .await
    {
        Ok(Ok(response)) => response,
        Ok(Err(e)) => return json!({ "error": e }),
        Err(_) => return json!({ "error": "The operation was aborted due to timeout" }),
    };
    if !response.status().is_success() {
        return json!({ "error": format!("http-{}", response.status().as_u16()) });
    }
    let data: Option<JsonValue> = response.json().await.ok();
    let Some(data) = data else {
        return json!({ "error": "bad-response" });
    };
    let code_ok = data.get("code").and_then(JsonValue::as_f64).is_some_and(|c| c == 0.0);
    let inner = data
        .get("data")
        .filter(|d| !matches!(d, JsonValue::Null | JsonValue::Bool(false)));
    match inner {
        Some(inner) if code_ok => {
            let mut out = Map::new();
            for field in ["percent", "resetDate", "resetAt"] {
                if let Some(value) = inner.get(field) {
                    out.insert(field.to_string(), value.clone());
                }
            }
            JsonValue::Object(out)
        }
        _ => json!({ "error": "bad-response" }),
    }
}

pub fn module_name() -> &'static str {
    "open-sse/shared/mimoAccount.js"
}
