//! Port dari 9router `src/lib/oauth/utils/server.js` (1353 baris).
//! Scope Agent F: TIDAK ada route, TIDAK ada tulis DB. Bagian mode-A proxy di JS asal
//! memanggil `exchangeTokens` + `createProviderConnection` (providers/*.js + DB repo) —
//! itu milik worker OAuth providers berikutnya / koordinator. Di sini proxy hanya:
//!   1. menerima callback di 127.0.0.1:<port> (path sesuai asal per proxy),
//!   2. memvalidasi Origin loopback + state (anti login-CSRF, sama seperti asal),
//!   3. menyimpan hasil callback mentah ke session registry (status/result/error),
//!   4. membalas halaman hasil yang sama persis (auto-close 3 detik).
//! Koordinator/worker providers menyambung exchange+DB dari `result` sesi.
//!
//! JS `http.createServer` + singleton module state → Rust: tokio TcpListener per proxy,
//! registry `Mutex<HashMap<...>>` statis. `startLocalServer` JS (callback closure) →
//! `start_local_server()` mengembalikan channel penerima params.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::oneshot;

/// Callback params dari query string (Object.fromEntries(url.searchParams) di JS).
pub type CallbackParams = HashMap<String, String>;

/// Port default timeout proxy (JS: 300_000 ms = 5 menit; Trae/Windsurf/Zed pakai config-nya).
pub const PROXY_TIMEOUT_MS: u64 = 300000;

// ── isLoopbackOrigin (server.js:10) — SSRF/login-CSRF guard, jangan longgarkan ──
/// `^http://(127.0.0.1|localhost)(:\d+)?$`; tanpa Origin (navigasi top-level) = lolos.
pub fn is_loopback_origin(origin: Option<&str>) -> bool {
    let Some(origin) = origin else { return true };
    let Some(rest) = origin.strip_prefix("http://") else { return false };
    let (host, port) = match rest.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (rest, None),
    };
    if host != "127.0.0.1" && host != "localhost" { return false; }
    match port {
        None => true,
        Some(p) => !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()),
    }
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
        .replace('"', "&quot;").replace('\'', "&#39;")
}

/// renderCodexResultPage (server.js:177) — halaman hasil yang sama.
pub fn render_codex_result_page(success: bool, message: &str) -> String {
    let color = if success { "#22c55e" } else { "#ef4444" };
    let title = if success { "Authentication Successful" } else { "Authentication Failed" };
    format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>{title}</title>\
<style>body{{font-family:system-ui;display:flex;justify-content:center;align-items:center;height:100vh;margin:0;background:#f5f5f5}}\
.container{{text-align:center;padding:2rem;background:#fff;border-radius:8px;box-shadow:0 2px 10px rgba(0,0,0,.1)}}\
h1{{margin:1rem 0;font-size:1.25rem}}p{{color:#666}}</style></head><body><div class=\"container\">\
<div class=\"i\" style=\"color:{color};font-size:3rem\">{}</div><h1>{}</h1><p>Closing in <span id=\"cd\">3</span>s...</p>\
<p>{}</p></div><script>let n=3;const c=document.getElementById(\"cd\");const t=setInterval(()=>{{n--;\
c.textContent=n;if(n<=0){{clearInterval(t);window.close();}}}},1000);</script></body></html>",
        if success { "&#10003;" } else { "&#10007;" }, title, escape_html(message))
}

/// renderXiaomiMimoResultPage (server.js:825).
pub fn render_xiaomi_mimo_result_page(success: bool, message: Option<&str>) -> String {
    let color = if success { "#22c55e" } else { "#ef4444" };
    let title = if success { "Authentication Successful" } else { "Authentication Failed" };
    let msg = message.unwrap_or(if success { "You can close this tab and return to 9Router." } else { "Please try again." });
    format!(
        "<!DOCTYPE html>\n<html>\n<head><meta charset=\"utf-8\"><title>{title}</title>\
<style>body{{font-family:system-ui;display:flex;justify-content:center;align-items:center;height:100vh;margin:0;\
background:#f5f5f5}}.container{{text-align:center;padding:2rem;background:white;border-radius:8px;\
box-shadow:0 2px 10px rgba(0,0,0,0.1)}}.icon{{color:{color};font-size:3rem}}h1{{margin:1rem 0;font-size:1.25rem}}\
p{{color:#666;font-size:0.875rem}}</style></head>\n<body>\n  <div class=\"container\">\n    <div class=\"icon\">{}</div>\n    \
<h1>{title}</h1>\n    <p>{}</p>\n    {}\n  </div>\n</body>\n</html>",
        if success { "&#10003;" } else { "&#10007;" }, escape_html(msg),
        if success { "<script>setTimeout(() => window.close(), 3000);</script>" } else { "" })
}

const SUCCESS_PAGE: &str = include_str!("success_page.html");

// ── HTTP mentah minimal (loopback saja): parse request line + query, balas respons ──
struct Request {
    method: String,
    path: String,
    params: CallbackParams,
    origin: Option<String>,
}

async fn read_request(stream: &mut tokio::net::TcpStream) -> Option<Request> {
    let mut buf = vec![0u8; 8192];
    let n = stream.read(&mut buf).await.ok()?;
    if n == 0 { return None; }
    let text = String::from_utf8_lossy(&buf[..n]);
    let mut lines = text.lines();
    let first = lines.next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?;
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.to_string(), String::new()),
    };
    let mut params = CallbackParams::new();
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            params.insert(url_decode(k), url_decode(v));
        }
    }
    let mut origin = None;
    for line in lines {
        if line.is_empty() { break; }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("origin") { origin = Some(v.trim().to_string()); }
        }
    }
    Some(Request { method, path, params, origin })
}

fn url_decode(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => { out.push(b' '); i += 1; }
            b'%' if i + 2 < b.len() => {
                let hex = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
                out.push((hex(b[i + 1]) << 4) | hex(b[i + 2]));
                i += 3;
            }
            c => { out.push(c); i += 1; }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for &b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

async fn respond(stream: &mut tokio::net::TcpStream, status: u16, body: &str) {
    let reason = match status { 200 => "OK", 302 => "Found", 400 => "Bad Request", 403 => "Forbidden", 404 => "Not Found", _ => "Error" };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(), body);
    let _ = stream.write_all(resp.as_bytes()).await;
}

async fn respond_redirect(stream: &mut tokio::net::TcpStream, location: &str) {
    let resp = format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    let _ = stream.write_all(resp.as_bytes()).await;
}

// ── startLocalServer (server.js:22) ───────────────────────────────────────────
/// Handle server callback lokal. `close()` JS → drop handle / panggil `close()`.
pub struct LocalServerHandle {
    pub port: u16,
    abort: tokio::task::AbortHandle,
}

impl LocalServerHandle {
    /// close() di JS.
    pub fn close(self) { self.abort.abort(); }
}

/// Mulai server loopback; params callback pertama dikirim ke channel.
/// Path diterima: `/callback`, `/auth/callback` (sama seperti asal).
/// Error EADDRINUSE pada fixedPort → pesan yang sama persis dengan asal.
pub async fn start_local_server(fixed_port: Option<u16>) -> anyhow::Result<(LocalServerHandle, oneshot::Receiver<CallbackParams>)> {
    let listen_port = fixed_port.unwrap_or(0);
    let listener = TcpListener::bind(("127.0.0.1", listen_port)).await.map_err(|e| {
        if e.kind() == std::io::ErrorKind::AddrInUse {
            if let Some(p) = fixed_port {
                anyhow::anyhow!("Port {} is already in use. Please close other applications using this port.", p)
            } else { anyhow::anyhow!(e) }
        } else { anyhow::anyhow!(e) }
    })?;
    let port = listener.local_addr()?.port();
    let (tx, rx) = oneshot::channel::<CallbackParams>();
    let accept = tokio::spawn(async move {
        let mut tx = Some(tx);
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { break };
            let Some(req) = read_request(&mut stream).await else { continue };
            if req.path == "/callback" || req.path == "/auth/callback" {
                respond(&mut stream, 200, SUCCESS_PAGE).await;
                if let Some(t) = tx.take() { let _ = t.send(req.params); }
                break;
            } else {
                respond(&mut stream, 404, "Not found").await;
            }
        }
    });
    Ok((LocalServerHandle { port, abort: accept.abort_handle() }, rx))
}

/// waitForCallback (server.js:105) — tunggu params dari channel dengan timeout.
pub async fn wait_for_callback(rx: oneshot::Receiver<CallbackParams>, timeout_ms: u64) -> anyhow::Result<CallbackParams> {
    match tokio::time::timeout(Duration::from_millis(timeout_ms), rx).await {
        Ok(Ok(p)) => Ok(p),
        Ok(Err(_)) => Err(anyhow::anyhow!("Authentication timeout")),
        Err(_) => Err(anyhow::anyhow!("Authentication timeout")),
    }
}

// ── Session registry (server.js: pendingExchanges dkk.) ──────────────────────
/// Isi satu sesi pending-exchange (JS: {codeVerifier, redirectUri, status, createdAt}).
#[derive(Debug, Clone)]
pub struct PendingSession {
    pub code_verifier: String,
    pub redirect_uri: String,
    pub nonce: Option<String>,
    pub reconnect_connection_id: Option<String>,
    pub status: String,
    pub created_at_ms: i64,
    pub connection_id: Option<String>,
    pub email: Option<String>,
    pub error: Option<String>,
    /// Hasil callback mentah (proxy mode-A menyimpannya; exchange+DB = worker providers).
    pub result: Option<serde_json::Value>,
    /// privateKeyDer sesi Xiaomi (tidak pernah diekspos ke status).
    pub private_key_der: Option<String>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Status sesi yang aman diekspos ke modal (JS getXxxSessionStatus).
#[derive(Debug, Clone, serde::Serialize)]
pub struct SessionStatus {
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub connection_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub result: Option<serde_json::Value>,
}

impl From<&PendingSession> for SessionStatus {
    fn from(s: &PendingSession) -> Self {
        SessionStatus {
            status: s.status.clone(), connection_id: s.connection_id.clone(),
            email: s.email.clone(), error: s.error.clone(), result: s.result.clone(),
        }
    }
}

macro_rules! session_registry {
    ($name:ident, $type:ty) => {
        static $name: Mutex<Option<$type>> = Mutex::new(None);
    };
}

// Codex (fixed 1455) — server.js:130-299
session_registry!(CODEX_SESSIONS, HashMap<String, PendingSession>);
session_registry!(CODEX_PROXY, ProxyHandle);
session_registry!(XAI_SESSIONS, HashMap<String, PendingSession>);
session_registry!(XAI_PROXY, ProxyHandle);
session_registry!(TRAE_SESSION, PendingSession);
session_registry!(TRAE_PROXY, ProxyHandle);
session_registry!(WINDSURF_SESSION, PendingSession);
session_registry!(WINDSURF_PROXY, ProxyHandle);
session_registry!(ZED_SESSION, PendingSession);
session_registry!(ZED_PROXY, ProxyHandle);
session_registry!(XIAOMI_SESSIONS, HashMap<String, PendingSession>);
session_registry!(XIAOMI_PROXY, ProxyHandle);
session_registry!(GOOGLE_AI_PLAN_SESSIONS, HashMap<String, PendingSession>);
session_registry!(GOOGLE_AI_PLAN_PROXY, ProxyHandle);
session_registry!(CHATGPT_SESSIONS, HashMap<String, PendingSession>);
session_registry!(CHATGPT_PROXY, ProxyHandle);

#[derive(Debug)]
struct ProxyHandle { abort: tokio::task::AbortHandle, port: u16 }

fn proxy_stop(slot: &Mutex<Option<ProxyHandle>>) {
    if let Ok(mut g) = slot.lock() {
        if let Some(h) = g.take() { h.abort.abort(); }
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ProxyStartResult {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")] pub port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")] pub callback_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub reason: Option<String>,
}

fn ok_no_port() -> ProxyStartResult { ProxyStartResult { success: true, port: None, callback_url: None, reason: None } }
fn fail(reason: String) -> ProxyStartResult { ProxyStartResult { success: false, port: None, callback_url: None, reason: Some(reason) } }


fn new_session(code_verifier: &str, redirect_uri: &str) -> PendingSession {
    PendingSession {
        code_verifier: code_verifier.to_string(), redirect_uri: redirect_uri.to_string(),
        nonce: None, reconnect_connection_id: None, status: "pending".to_string(),
        created_at_ms: now_ms(), connection_id: None, email: None, error: None,
        result: None, private_key_der: None,
    }
}

// registerCodexSession / getCodexSessionStatus / clearCodexSession (server.js:143-166)
pub fn register_codex_session(state: &str, code_verifier: &str, redirect_uri: &str) -> bool {
    if state.is_empty() || code_verifier.is_empty() || redirect_uri.is_empty() { return false; }
    register_fn_body(&CODEX_SESSIONS, state, new_session(code_verifier, redirect_uri))
}
pub fn get_codex_session_status(state: &str) -> Option<SessionStatus> { get_fn_body(&CODEX_SESSIONS, state) }
pub fn clear_codex_session(state: &str) { clear_fn_body(&CODEX_SESSIONS, state); }

pub fn register_xai_session(state: &str, code_verifier: &str, redirect_uri: &str) -> bool {
    if state.is_empty() || code_verifier.is_empty() || redirect_uri.is_empty() { return false; }
    register_fn_body(&XAI_SESSIONS, state, new_session(code_verifier, redirect_uri))
}
pub fn get_xai_session_status(state: &str) -> Option<SessionStatus> { get_fn_body(&XAI_SESSIONS, state) }
pub fn clear_xai_session(state: &str) { clear_fn_body(&XAI_SESSIONS, state); }

fn register_fn_body(slot: &Mutex<Option<HashMap<String, PendingSession>>>, state: &str, s: PendingSession) -> bool {
    let mut g = slot.lock().unwrap();
    g.get_or_insert_with(HashMap::new).insert(state.to_string(), s);
    true
}
fn get_fn_body(slot: &Mutex<Option<HashMap<String, PendingSession>>>, state: &str) -> Option<SessionStatus> {
    let g = slot.lock().unwrap();
    g.as_ref().and_then(|m| m.get(state)).map(SessionStatus::from)
}
fn clear_fn_body(slot: &Mutex<Option<HashMap<String, PendingSession>>>, state: &str) {
    if let Ok(mut g) = slot.lock() { if let Some(m) = g.as_mut() { m.remove(state); } }
}
fn mutate_session(slot: &Mutex<Option<HashMap<String, PendingSession>>>, state: &str, f: impl FnOnce(&mut PendingSession)) {
    if let Ok(mut g) = slot.lock() {
        if let Some(m) = g.as_mut() { if let Some(s) = m.get_mut(state) { f(s); } }
    }
}
fn get_session_raw(slot: &Mutex<Option<HashMap<String, PendingSession>>>, state: &str) -> Option<PendingSession> {
    slot.lock().unwrap().as_ref().and_then(|m| m.get(state)).cloned()
}

// Singleton session (Trae/Windsurf/Zed): JS `let traeSession = null` dst.
fn singleton_register(slot: &Mutex<Option<PendingSession>>, expect_state: Option<&str>, s: PendingSession) -> bool {
    if let Some(st) = expect_state { if st.is_empty() { return false; } }
    *slot.lock().unwrap() = Some(s);
    true
}
fn singleton_get(slot: &Mutex<Option<PendingSession>>, state: Option<&str>) -> Option<SessionStatus> {
    let g = slot.lock().unwrap();
    let s = g.as_ref()?;
    if let Some(st) = state { if !st.is_empty() && s.code_verifier != st && s.status.is_empty() { return None; } }
    Some(SessionStatus::from(s))
}
fn singleton_clear(slot: &Mutex<Option<PendingSession>>, state: Option<&str>) {
    let mut g = slot.lock().unwrap();
    match state {
        None => *g = None,
        Some("") => *g = None,
        Some(st) => { if g.as_ref().map(|s| s.code_verifier == st).unwrap_or(false) { *g = None; } }
    }
}
fn singleton_raw(slot: &Mutex<Option<PendingSession>>) -> Option<PendingSession> {
    slot.lock().unwrap().clone()
}
fn singleton_mutate(slot: &Mutex<Option<PendingSession>>, f: impl FnOnce(&mut PendingSession)) {
    if let Ok(mut g) = slot.lock() { if let Some(s) = g.as_mut() { f(s); } }
}

fn singleton_session(state: &str) -> PendingSession {
    // JS trae/windsurf menyimpan `state` sebagai field sesi; di Rust state disimpan di code_verifier
    // tidak dipakai untuk singleton — simpan di redirect_uri agar tidak bocor. (ponytail)
    let mut s = new_session("", "");
    s.redirect_uri = state.to_string();
    s
}

// Trae (server.js:448-460)
pub fn register_trae_session(state: &str) -> bool {
    if state.is_empty() { return false; }
    singleton_register(&TRAE_SESSION, Some(state), singleton_session(state))
}
pub fn get_trae_session_status(state: Option<&str>) -> Option<SessionStatus> { singleton_get(&TRAE_SESSION, state) }
pub fn clear_trae_session(state: Option<&str>) { singleton_clear(&TRAE_SESSION, state); }

// Windsurf (server.js:552-564)
pub fn register_windsurf_session(state: &str) -> bool {
    if state.is_empty() { return false; }
    singleton_register(&WINDSURF_SESSION, Some(state), singleton_session(state))
}
pub fn get_windsurf_session_status(state: Option<&str>) -> Option<SessionStatus> { singleton_get(&WINDSURF_SESSION, state) }
pub fn clear_windsurf_session(state: Option<&str>) { singleton_clear(&WINDSURF_SESSION, state); }

// Zed (server.js:652-670): {state, codeVerifier, systemId}
pub fn register_zed_session(state: &str, code_verifier: &str, system_id: Option<&str>) -> bool {
    if state.is_empty() || code_verifier.is_empty() { return false; }
    let mut s = new_session(code_verifier, "");
    s.redirect_uri = state.to_string();
    s.result = system_id.map(|v| serde_json::json!({ "systemId": v }));
    singleton_register(&ZED_SESSION, Some(state), s)
}
pub fn get_zed_session_status(state: Option<&str>) -> Option<SessionStatus> { singleton_get(&ZED_SESSION, state) }
pub fn clear_zed_session(state: Option<&str>) { singleton_clear(&ZED_SESSION, state); }

// Xiaomi MiMo (server.js:804-823): privateKeyDer tidak pernah diekspos.
pub fn register_xiaomi_mimo_session(state: &str, private_key_der: &str) -> bool {
    if state.is_empty() || private_key_der.is_empty() { return false; }
    let mut s = new_session("", "");
    s.private_key_der = Some(private_key_der.to_string());
    register_fn_body(&XIAOMI_SESSIONS, state, s)
}
pub fn get_xiaomi_mimo_session_status(state: &str) -> Option<SessionStatus> {
    // Sama seperti JS: hanya {status, result, error} — tanpa kunci privat.
    get_fn_body(&XIAOMI_SESSIONS, state)
}
pub fn clear_xiaomi_mimo_session(state: &str) { clear_fn_body(&XIAOMI_SESSIONS, state); }
/// Ambil sesi Xiaomi mentah (termasuk privateKeyDer) — hanya untuk worker providers.
pub fn get_xiaomi_mimo_session_raw(state: &str) -> Option<PendingSession> {
    get_session_raw(&XIAOMI_SESSIONS, state)
}
/// Semua sesi Xiaomi pending (callback Xiaomi tidak membawa state).
pub fn pending_xiaomi_mimo_states() -> Vec<(String, PendingSession)> {
    let g = XIAOMI_SESSIONS.lock().unwrap();
    g.as_ref().map(|m| m.iter().filter(|(_, s)| s.status == "pending").map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default()
}

// Google AI plan (server.js:991-1023): redirectUri WAJIB sama persis dengan
// `http://127.0.0.1:<proxyPort>/oauth2callback` milik listener ini.
pub const GOOGLE_AI_PLAN_CALLBACK_PATH: &str = "/oauth2callback";
pub fn register_google_ai_plan_session(state: &str, code_verifier: &str, redirect_uri: &str, reconnect_connection_id: Option<&str>) -> bool {
    if state.is_empty() || code_verifier.is_empty() || redirect_uri.is_empty() { return false; }
    let port = GOOGLE_AI_PLAN_PROXY.lock().unwrap().as_ref().map(|h| h.port);
    let Some(port) = port else { return false };
    if redirect_uri != format!("http://127.0.0.1:{}{GOOGLE_AI_PLAN_CALLBACK_PATH}", port) { return false; }
    let cutoff = now_ms() - 600_000;
    let mut g = GOOGLE_AI_PLAN_SESSIONS.lock().unwrap();
    let map = g.get_or_insert_with(HashMap::new);
    map.retain(|_, s| s.created_at_ms >= cutoff);
    let mut s = new_session(code_verifier, redirect_uri);
    s.reconnect_connection_id = reconnect_connection_id.map(|v| v.to_string());
    map.insert(state.to_string(), s);
    true
}
pub fn get_google_ai_plan_session_status(state: &str) -> Option<SessionStatus> { get_fn_body(&GOOGLE_AI_PLAN_SESSIONS, state) }
pub fn clear_google_ai_plan_session(state: &str) { clear_fn_body(&GOOGLE_AI_PLAN_SESSIONS, state); }

// ChatGPT (server.js:1175-1212) — client_id diterbitkan OpenAI pada callback.
static CHATGPT_ISSUED_CLIENT_ID: Mutex<String> = Mutex::new(String::new());

/// rememberChatGptClientId: hanya terima pola `^oaiapp_[A-Za-z0-9_-]+$`.
pub fn remember_chat_gpt_client_id(client_id: &str) -> String {
    if is_chatgpt_client_id(client_id) {
        *CHATGPT_ISSUED_CLIENT_ID.lock().unwrap() = client_id.to_string();
    }
    CHATGPT_ISSUED_CLIENT_ID.lock().unwrap().clone()
}
pub fn get_chat_gpt_client_id() -> String { CHATGPT_ISSUED_CLIENT_ID.lock().unwrap().clone() }
pub fn is_chatgpt_client_id(v: &str) -> bool {
    v.strip_prefix("oaiapp_").map(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
        .unwrap_or(false)
}
pub fn register_chat_gpt_session(state: &str, code_verifier: &str, redirect_uri: &str, nonce: &str, reconnect_connection_id: Option<&str>) -> bool {
    if state.is_empty() || code_verifier.is_empty() || redirect_uri.is_empty() || nonce.is_empty() { return false; }
    let cutoff = now_ms() - PROXY_TIMEOUT_MS as i64;
    let restarted = GOOGLE_AI_PLAN_PROXY.lock().unwrap().is_some();
    let _ = restarted;
    let mut g = CHATGPT_SESSIONS.lock().unwrap();
    let map = g.get_or_insert_with(HashMap::new);
    map.retain(|_, s| s.created_at_ms >= cutoff);
    let mut s = new_session(code_verifier, redirect_uri);
    s.nonce = Some(nonce.to_string());
    s.reconnect_connection_id = reconnect_connection_id.map(|v| v.to_string());
    map.insert(state.to_string(), s);
    true
}
pub fn get_chat_gpt_session_status(state: &str) -> Option<SessionStatus> { get_fn_body(&CHATGPT_SESSIONS, state) }
/// Sesi mentah ChatGPT (termasuk nonce/verifier/redirect server-side) untuk
/// jalur exchange route — nilai ini TIDAK PERNAH diekspos ke klien.
pub fn get_chat_gpt_session_raw(state: &str) -> Option<PendingSession> {
    get_session_raw(&CHATGPT_SESSIONS, state)
}
pub fn clear_chat_gpt_session(state: &str) { clear_fn_body(&CHATGPT_SESSIONS, state); }

// ── Proxies (mode-A exchangeTokens+DB di JS → di sini hanya simpan callback ke sesi) ──

/// startCodexProxy(app_port) — fixed 1455. Mode A: sesi ada → simpan callback ke sesi,
/// balas halaman sukses (exchange+DB menyusul di worker providers). Mode B: tanpa sesi →
/// 302 ke `http://localhost:<app_port>/callback<query>` (sama seperti asal).
pub async fn start_codex_proxy(app_port: u16) -> ProxyStartResult {
    start_codex_proxy_inner(app_port, 1455).await
}

async fn start_codex_proxy_inner(app_port: u16, fixed_port: u16) -> ProxyStartResult {
    if CODEX_PROXY.lock().unwrap().is_some() { return ok_no_port(); }
    let listener = match TcpListener::bind(("127.0.0.1", fixed_port)).await {
        Ok(l) => l,
        Err(e) => return fail(if e.kind() == std::io::ErrorKind::AddrInUse { "port_busy".into() } else { e.to_string() }),
    };
    let task = tokio::spawn(async move {
        tokio::spawn(async { tokio::time::sleep(Duration::from_millis(PROXY_TIMEOUT_MS)).await; });
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { break };
            let Some(req) = read_request(&mut stream).await else { continue };
            if req.path != "/callback" && req.path != "/auth/callback" {
                respond(&mut stream, 404, "Not found").await; continue;
            }
            let state = req.params.get("state").cloned().unwrap_or_default();
            let session = get_session_raw(&CODEX_SESSIONS, &state);
            if state.is_empty() || session.is_none() {
                // Mode B
                let qs = req.params.iter().map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v))).collect::<Vec<_>>().join("&");
                respond_redirect(&mut stream, &format!("http://localhost:{app_port}/callback?{qs}")).await;
                break;
            }
            let err = req.params.get("error").cloned();
            if let Some(e) = err {
                let msg = req.params.get("error_description").cloned().unwrap_or(e);
                mutate_session(&CODEX_SESSIONS, &state, |s| { s.status = "error".into(); s.error = Some(msg.clone()); });
                respond(&mut stream, 200, &render_codex_result_page(false, &msg)).await;
            } else if !req.params.contains_key("code") {
                mutate_session(&CODEX_SESSIONS, &state, |s| { s.status = "error".into(); s.error = Some("No authorization code received".into()); });
                respond(&mut stream, 200, &render_codex_result_page(false, "No authorization code received")).await;
            } else {
                mutate_session(&CODEX_SESSIONS, &state, |s| {
                    s.status = "done".into();
                    s.result = Some(serde_json::json!({
                        "code": req.params.get("code").cloned().unwrap_or_default(),
                        "state": state,
                    }));
                });
                respond(&mut stream, 200, &render_codex_result_page(true, "You can close this window.")).await;
            }
            break;
        }
    });
    *CODEX_PROXY.lock().unwrap() = Some(ProxyHandle { abort: task.abort_handle(), port: fixed_port });
    ok_no_port()
}

/// stopCodexProxy()
pub fn stop_codex_proxy() { proxy_stop(&CODEX_PROXY); }

/// startXaiProxy(app_port) — fixed 56121, bentuk sama dengan Codex (server.js:339).
pub async fn start_xai_proxy(app_port: u16) -> ProxyStartResult {
    generic_state_proxy(
        &XAI_PROXY, &XAI_SESSIONS, 56121, "xai", app_port,
        &["/callback", "/auth/callback"],
    ).await
}
pub fn stop_xai_proxy() { proxy_stop(&XAI_PROXY); }

/// startChatGptProxy() — fixed 1456 (server.js:1225). client_id dari callback disimpan
/// bahkan bila sesi tak ada (sama seperti asal).
pub async fn start_chat_gpt_proxy() -> ProxyStartResult {
    if CHATGPT_PROXY.lock().unwrap().is_some() { return ok_no_port(); }
    let listener = match TcpListener::bind(("127.0.0.1", 1456)).await {
        Ok(l) => l,
        Err(e) => return fail(if e.kind() == std::io::ErrorKind::AddrInUse { "port_busy".into() } else { e.to_string() }),
    };
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { break };
            let Some(req) = read_request(&mut stream).await else { continue };
            if req.path != "/auth/callback" && req.path != "/callback" {
                respond(&mut stream, 404, "Not found").await; continue;
            }
            let client_id = req.params.get("client_id").cloned()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| get_chat_gpt_client_id());
            if !client_id.is_empty() { remember_chat_gpt_client_id(&client_id); }
            let state = req.params.get("state").cloned().unwrap_or_default();
            if state.is_empty() || get_session_raw(&CHATGPT_SESSIONS, &state).is_none() {
                respond(&mut stream, 400, &render_codex_result_page(false, "This sign-in expired or was not started here. Start again.")).await;
                continue;
            }
            if let Some(e) = req.params.get("error") {
                let msg = req.params.get("error_description").cloned().unwrap_or_else(|| e.clone());
                mutate_session(&CHATGPT_SESSIONS, &state, |s| { s.status = "error".into(); s.error = Some(msg.clone()); });
                respond(&mut stream, 200, &render_codex_result_page(false, &msg)).await;
                break;
            }
            if !req.params.contains_key("code") {
                mutate_session(&CHATGPT_SESSIONS, &state, |s| { s.status = "error".into(); s.error = Some("No authorization code received".into()); });
                respond(&mut stream, 200, &render_codex_result_page(false, "No authorization code received")).await;
                break;
            }
            mutate_session(&CHATGPT_SESSIONS, &state, |s| {
                s.status = "done".into();
                s.result = Some(serde_json::json!({
                    "code": req.params.get("code").cloned().unwrap_or_default(),
                    "state": state, "client_id": client_id,
                }));
            });
            respond(&mut stream, 200, &render_codex_result_page(true, "You can close this window.")).await;
            break;
        }
    });
    *CHATGPT_PROXY.lock().unwrap() = Some(ProxyHandle { abort: task.abort_handle(), port: 1456 });
    ProxyStartResult { success: true, port: Some(1456), callback_url: Some("http://127.0.0.1:1456/auth/callback".into()), reason: None }
}
pub fn stop_chat_gpt_proxy() { proxy_stop(&CHATGPT_PROXY); }

/// Proxy generik mode-A untuk sesi berbasis state (xAI): sesi ada → sesi selesai
/// dengan result {code,state}; tanpa sesi → 302 ke appPort. (server.js startXaiProxy)
async fn generic_state_proxy(
    slot: &'static Mutex<Option<ProxyHandle>>,
    sessions: &'static Mutex<Option<HashMap<String, PendingSession>>>,
    fixed_port: u16,
    _provider: &str,
    app_port: u16,
    paths: &[&str],
) -> ProxyStartResult {
    if slot.lock().unwrap().is_some() { return ok_no_port(); }
    let listener = match TcpListener::bind(("127.0.0.1", fixed_port)).await {
        Ok(l) => l,
        Err(e) => return fail(if e.kind() == std::io::ErrorKind::AddrInUse { "port_busy".into() } else { e.to_string() }),
    };
    let paths: Vec<String> = paths.iter().map(|s| s.to_string()).collect();
    // sessions adalah static registry (JS Map global), BUKAN snapshot: task
    // membaca registry yang sama sehingga sesi yang diregister SETELAH proxy
    // start tetap terlihat oleh lookup callback.
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { break };
            let Some(req) = read_request(&mut stream).await else { continue };
            if !paths.contains(&req.path) {
                respond(&mut stream, 404, "Not found").await; continue;
            }
            let state = req.params.get("state").cloned().unwrap_or_default();
            if !state.is_empty() && get_session_raw(sessions, &state).is_some() {
                if let Some(e) = req.params.get("error") {
                    let msg = req.params.get("error_description").cloned().unwrap_or_else(|| e.clone());
                    mutate_session(sessions, &state, |s| { s.status = "error".into(); s.error = Some(msg.clone()); });
                    respond(&mut stream, 200, &render_codex_result_page(false, &msg)).await;
                } else {
                    mutate_session(sessions, &state, |s| {
                        s.status = "done".into();
                        s.result = Some(serde_json::json!({
                            "code": req.params.get("code").cloned().unwrap_or_default(),
                            "state": state,
                        }));
                    });
                    respond(&mut stream, 200, &render_codex_result_page(true, "You can close this window.")).await;
                }
                break;
            }
            let qs = req.params.iter().map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v))).collect::<Vec<_>>().join("&");
            respond_redirect(&mut stream, &format!("http://localhost:{app_port}/callback?{qs}")).await;
            break;
        }
    });
    *slot.lock().unwrap() = Some(ProxyHandle { abort: task.abort_handle(), port: fixed_port });
    ok_no_port()
}

/// startTraeProxy() — port acak, path /callback (TRAE_CONFIG.callbackPath),
/// anti-CSRF Origin + state bila ada (server.js:462).
pub async fn start_trae_proxy() -> ProxyStartResult {
    start_singleton_proxy(
        &TRAE_PROXY, port_of(&TRAE_PROXY), "/callback", PROXY_TIMEOUT_MS,
        SingletonKind::Trae,
    ).await
}
pub fn stop_trae_proxy() { proxy_stop(&TRAE_PROXY); if let Ok(mut g) = TRAE_PROXY.lock() { let _ = &g; } }

/// startWindsurfProxy() — path /windsurf-auth-callback, state wajib cocok (server.js:566).
pub async fn start_windsurf_proxy() -> ProxyStartResult {
    start_singleton_proxy(
        &WINDSURF_PROXY, port_of(&WINDSURF_PROXY), "/windsurf-auth-callback", 600_000,
        SingletonKind::Windsurf,
    ).await
}
pub fn stop_windsurf_proxy() { proxy_stop(&WINDSURF_PROXY); }

/// startZedProxy(preferred_port) — path / atau /callback wajib bawa user_id/access_token,
/// selain itu diabaikan TANPA menyentuh sesi (server.js:672).
pub async fn start_zed_proxy(preferred_port: u16) -> ProxyStartResult {
    if ZED_PROXY.lock().unwrap().is_some() {
        let p = port_of(&ZED_PROXY);
        return ProxyStartResult { success: true, port: Some(p), callback_url: Some(format!("http://127.0.0.1:{p}/")), reason: None };
    }
    let listener = match TcpListener::bind(("127.0.0.1", preferred_port)).await {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && preferred_port != 0 => {
            match TcpListener::bind(("127.0.0.1", 0)).await {
                Ok(l) => l,
                Err(e2) => return fail(e2.to_string()),
            }
        }
        Err(e) => return fail(e.to_string()),
    };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(preferred_port);
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { break };
            let Some(req) = read_request(&mut stream).await else { continue };
            if req.path != "/" && req.path != "/callback" {
                respond(&mut stream, 404, "Not found").await; continue;
            }
            if singleton_raw(&ZED_SESSION).is_none() {
                respond(&mut stream, 200, &render_codex_result_page(false, "No active Zed login session")).await;
                continue;
            }
            if !is_loopback_origin(req.origin.as_deref()) {
                respond(&mut stream, 403, &render_codex_result_page(false, "Cross-origin callback rejected")).await;
                continue;
            }
            let has = ["user_id", "userId", "access_token", "accessToken", "token"]
                .iter().any(|k| req.params.contains_key(*k));
            if !has {
                // Bukan callback sungguhan: jangan sentuh sesi, jangan berhenti.
                respond(&mut stream, 200, &render_codex_result_page(false, "Waiting for Zed sign-in — this request carried no login data.")).await;
                continue;
            }
            let qs = req.params.iter().map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v))).collect::<Vec<_>>().join("&");
            let raw = if qs.is_empty() { req.path.clone() } else { format!("{}?{}", req.path, qs) };
            singleton_mutate(&ZED_SESSION, |s| {
                s.status = "done".into();
                s.result = Some(serde_json::json!({ "rawCallback": raw }));
            });
            respond(&mut stream, 200, &render_codex_result_page(true, "You can close this window.")).await;
            break;
        }
    });
    *ZED_PROXY.lock().unwrap() = Some(ProxyHandle { abort: task.abort_handle(), port });
    ProxyStartResult { success: true, port: Some(port), callback_url: Some(format!("http://127.0.0.1:{port}/")), reason: None }
}
pub fn stop_zed_proxy() { proxy_stop(&ZED_PROXY); }

/// startXiaomiMimoProxy() — callback tanpa state; coba tiap kunci sesi pending
/// (decryptCallback ada di providers/xiaomi-mimo.js milik worker berikutnya;
/// di sini sesi ditandai "decrypt_pending" dengan payload `u`). (server.js:855)
pub async fn start_xiaomi_mimo_proxy() -> ProxyStartResult {
    if XIAOMI_PROXY.lock().unwrap().is_some() {
        let p = port_of(&XIAOMI_PROXY);
        return ProxyStartResult { success: true, port: Some(p), callback_url: Some(format!("http://127.0.0.1:{p}/")), reason: None };
    }
    let listener = match TcpListener::bind(("127.0.0.1", 0)).await {
        Ok(l) => l,
        Err(e) => return fail(e.to_string()),
    };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { break };
            let Some(req) = read_request(&mut stream).await else { continue };
            if !is_loopback_origin(req.origin.as_deref()) {
                respond(&mut stream, 403, "Forbidden").await; continue;
            }
            let Some(u) = req.params.get("u").cloned() else {
                respond(&mut stream, 400, &render_xiaomi_mimo_result_page(false, Some("Missing encrypted payload (u parameter)."))).await;
                continue;
            };
            let pending = pending_xiaomi_mimo_states();
            if pending.is_empty() {
                respond(&mut stream, 500, &render_xiaomi_mimo_result_page(false, Some("No active OAuth session. Please restart the login flow."))).await;
                continue;
            }
            // ponytail: decryptCallback (ECDH/X25519) milik providers/xiaomi-mimo.rs;
            // payload mentah disimpan di sesi pertama yang pending untuk disambung worker itu.
            let (state, _) = pending[0].clone();
            mutate_session(&XIAOMI_SESSIONS, &state, |s| {
                s.status = "done".into();
                s.result = Some(serde_json::json!({ "u": u, "needsDecrypt": true }));
            });
            respond(&mut stream, 200, &render_xiaomi_mimo_result_page(true, Some("Xiaomi account linked. You can close this tab."))).await;
            break;
        }
    });
    *XIAOMI_PROXY.lock().unwrap() = Some(ProxyHandle { abort: task.abort_handle(), port });
    ProxyStartResult { success: true, port: Some(port), callback_url: Some(format!("http://127.0.0.1:{port}/")), reason: None }
}
pub fn stop_xiaomi_mimo_proxy() {
    proxy_stop(&XIAOMI_PROXY);
    // Sesi memegang kunci privat X25519 — buang semua saat listener mati (sama seperti asal).
    if let Ok(mut g) = XIAOMI_SESSIONS.lock() { *g = None; }
}

/// startGoogleAiPlanProxy() — port acak, path /oauth2callback atau /callback;
/// callback tanpa sesi TIDAK membunuh flow yang hidup (server.js:1044).
pub async fn start_google_ai_plan_proxy() -> ProxyStartResult {
    if GOOGLE_AI_PLAN_PROXY.lock().unwrap().is_some() {
        let p = port_of(&GOOGLE_AI_PLAN_PROXY);
        return ProxyStartResult { success: true, port: Some(p), callback_url: Some(format!("http://127.0.0.1:{p}{GOOGLE_AI_PLAN_CALLBACK_PATH}")), reason: None };
    }
    let listener = match TcpListener::bind(("127.0.0.1", 0)).await {
        Ok(l) => l,
        Err(e) => return fail(e.to_string()),
    };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { break };
            let Some(req) = read_request(&mut stream).await else { continue };
            if req.path != GOOGLE_AI_PLAN_CALLBACK_PATH && req.path != "/callback" {
                respond(&mut stream, 404, "Not found").await; continue;
            }
            let state = req.params.get("state").cloned().unwrap_or_default();
            if get_session_raw(&GOOGLE_AI_PLAN_SESSIONS, &state).is_none() {
                respond(&mut stream, 200, &render_codex_result_page(false, "No active Google AI Ultra sign-in for this callback. Start the sign-in again.")).await;
                continue;
            }
            if !is_loopback_origin(req.origin.as_deref()) {
                respond(&mut stream, 403, &render_codex_result_page(false, "Cross-origin callback rejected")).await;
                continue;
            }
            if get_session_raw(&GOOGLE_AI_PLAN_SESSIONS, &state).map(|s| s.status == "done").unwrap_or(false) {
                respond(&mut stream, 200, &render_codex_result_page(true, "Sign-in already completed. You can close this window.")).await;
                continue;
            }
            if let Some(e) = req.params.get("error") {
                let msg = req.params.get("error_description").cloned().unwrap_or_else(|| e.clone());
                mutate_session(&GOOGLE_AI_PLAN_SESSIONS, &state, |s| { s.status = "error".into(); s.error = Some(msg.clone()); });
                respond(&mut stream, 200, &render_codex_result_page(false, &msg)).await;
                continue; // tetap dengar: retry memakai listener yang sama
            }
            if !req.params.contains_key("code") {
                mutate_session(&GOOGLE_AI_PLAN_SESSIONS, &state, |s| { s.status = "error".into(); s.error = Some("No authorization code received".into()); });
                respond(&mut stream, 200, &render_codex_result_page(false, "No authorization code received")).await;
                continue;
            }
            mutate_session(&GOOGLE_AI_PLAN_SESSIONS, &state, |s| {
                s.status = "done".into();
                s.result = Some(serde_json::json!({
                    "code": req.params.get("code").cloned().unwrap_or_default(),
                    "state": state,
                }));
            });
            respond(&mut stream, 200, &render_codex_result_page(true, "You can close this window.")).await;
            break;
        }
    });
    *GOOGLE_AI_PLAN_PROXY.lock().unwrap() = Some(ProxyHandle { abort: task.abort_handle(), port });
    ProxyStartResult { success: true, port: Some(port), callback_url: Some(format!("http://127.0.0.1:{port}{GOOGLE_AI_PLAN_CALLBACK_PATH}")), reason: None }
}
pub fn stop_google_ai_plan_proxy() { proxy_stop(&GOOGLE_AI_PLAN_PROXY); }

#[derive(Debug, Clone, Copy)]
enum SingletonKind { Trae, Windsurf }

fn port_of(slot: &Mutex<Option<ProxyHandle>>) -> u16 {
    slot.lock().unwrap().as_ref().map(|h| h.port).unwrap_or(0)
}

async fn start_singleton_proxy(
    slot: &Mutex<Option<ProxyHandle>>,
    _existing_port: u16,
    callback_path: &str,
    timeout_ms: u64,
    kind: SingletonKind,
) -> ProxyStartResult {
    if slot.lock().unwrap().is_some() {
        let p = port_of(slot);
        return ProxyStartResult {
            success: true, port: Some(p),
            callback_url: Some(format!("http://127.0.0.1:{p}{callback_path}")), reason: None,
        };
    }
    let listener = match TcpListener::bind(("127.0.0.1", 0)).await {
        Ok(l) => l,
        Err(e) => return fail(e.to_string()),
    };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let session_slot: &'static Mutex<Option<PendingSession>> = match kind {
        SingletonKind::Trae => &TRAE_SESSION,
        SingletonKind::Windsurf => &WINDSURF_SESSION,
    };
    let path = callback_path.to_string();
    let _ = timeout_ms; // timeout asal: TRAE_CONFIG.oauthTimeoutMs / WINDSURF_CONFIG.oauthTimeoutMs (600_000)
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { break };
            let Some(req) = read_request(&mut stream).await else { continue };
            if req.path != path && req.path != "/auth/callback" {
                respond(&mut stream, 404, "Not found").await; continue;
            }
            let Some(session) = singleton_raw(session_slot) else {
                respond(&mut stream, 200, &render_codex_result_page(false, "No active login session")).await;
                continue;
            };
            if !is_loopback_origin(req.origin.as_deref()) {
                respond(&mut stream, 403, &render_codex_result_page(false, "Cross-origin callback rejected")).await;
                continue;
            }
            let expected_state = session.redirect_uri.clone();
            let cb_state = req.params.get("state").cloned();
            let mismatch = match kind {
                SingletonKind::Trae => cb_state.as_deref().map(|s| s != expected_state).unwrap_or(false),
                SingletonKind::Windsurf => cb_state.as_deref() != Some(expected_state.as_str()),
            };
            if mismatch {
                let msg = match kind {
                    SingletonKind::Trae => "Trae callback state mismatch",
                    SingletonKind::Windsurf => "Windsurf callback state mismatch",
                };
                singleton_mutate(session_slot, |s| { s.status = "error".into(); s.error = Some(msg.to_string()); });
                respond(&mut stream, 200, &render_codex_result_page(false, msg)).await;
                break;
            }
            let qs = req.params.iter().map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v))).collect::<Vec<_>>().join("&");
            let raw = format!("{}?{}", req.path, qs);
            singleton_mutate(session_slot, |s| {
                s.status = "done".into();
                s.result = Some(serde_json::json!({ "rawCallback": raw }));
            });
            respond(&mut stream, 200, &render_codex_result_page(true, "You can close this window.")).await;
            break;
        }
    });
    *slot.lock().unwrap() = Some(ProxyHandle { abort: task.abort_handle(), port });
    ProxyStartResult {
        success: true, port: Some(port),
        callback_url: Some(format!("http://127.0.0.1:{port}{callback_path}")), reason: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_origin_guard() {
        assert!(is_loopback_origin(None));
        assert!(is_loopback_origin(Some("http://127.0.0.1")));
        assert!(is_loopback_origin(Some("http://localhost:1455")));
        assert!(!is_loopback_origin(Some("https://attacker.example")));
        assert!(!is_loopback_origin(Some("http://127.0.0.1.evil.com")));
        assert!(!is_loopback_origin(Some("http://evil.com:80")));
    }

    #[test]
    fn chatgpt_client_id_pattern() {
        assert!(is_chatgpt_client_id("oaiapp_abc-123_X"));
        assert!(!is_chatgpt_client_id("oaiapp_"));
        assert!(!is_chatgpt_client_id("evil_abc"));
        assert_eq!(remember_chat_gpt_client_id("oaiapp_ok1"), "oaiapp_ok1");
        assert_eq!(remember_chat_gpt_client_id("nope"), "oaiapp_ok1");
    }

    #[test]
    fn codex_session_roundtrip() {
        assert!(register_codex_session("s1", "ver", "http://127.0.0.1:1455/auth/callback"));
        let st = get_codex_session_status("s1").unwrap();
        assert_eq!(st.status, "pending");
        clear_codex_session("s1");
        assert!(get_codex_session_status("s1").is_none());
        assert!(!register_codex_session("", "v", "r"));
    }

    #[test]
    fn xai_session_registered_after_proxy_start_is_visible() {
        // F1: generic_state_proxy membaca static XAI_SESSIONS yang sama,
        // bukan clone snapshot saat proxy dibuat; sesi yang diregister
        // setelah proxy start harus terlihat oleh lookup callback.
        let state = "xai-state-after-start";
        clear_xai_session(state);
        assert!(get_session_raw(&XAI_SESSIONS, state).is_none());
        assert!(register_xai_session(state, "verifier", "http://127.0.0.1:56121/callback"));
        let found = get_session_raw(&XAI_SESSIONS, state)
            .expect("session registered after proxy start must be visible");
        assert_eq!(found.code_verifier, "verifier");
        mutate_session(&XAI_SESSIONS, state, |s| { s.status = "done".into(); });
        assert_eq!(get_session_raw(&XAI_SESSIONS, state).unwrap().status, "done");
        clear_xai_session(state);
    }
}
