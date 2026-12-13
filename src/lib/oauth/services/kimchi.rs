//! Port dari 9router `src/lib/oauth/services/kimchi.js` — KimchiService (browser login).
//! Token datang langsung di query callback (tanpa exchange/PKCE).
//! Mapping: buildKimchiAuthUrl→build_kimchi_auth_url, generateState→generate_state_hex,
//! getResolvedSession→get_resolved_session, startLogin→start_login,
//! _handleCallback→handle_callback, fetchProfile→fetch_profile, validateToken→validate_token.
//! Sesi in-flight di registry statis (JS `sessions` Map + TTL 5 menit setelah resolved).

#![allow(non_snake_case)]

use anyhow::{anyhow, Result};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use crate::oauth::constants::oauth::kimchi_config;
use crate::oauth::utils::server::{start_local_server, CallbackParams};
use crate::oauth::services::http::encode_query;

/// SESSION_TTL_MS (kimchi.js:20)
pub const SESSION_TTL_MS: u64 = 5 * 60 * 1000;

#[derive(Debug, Clone)]
pub struct KimchiSession {
    pub done: bool,
    pub resolved: Option<serde_json::Value>,
}

static KIMCHI_SESSIONS: Mutex<Option<HashMap<String, KimchiSession>>> = Mutex::new(None);

fn sessions_insert(state: &str, s: KimchiSession) {
    let mut g = KIMCHI_SESSIONS.lock().unwrap();
    g.get_or_insert_with(HashMap::new).insert(state.to_string(), s);
}
fn sessions_set_resolved(state: &str, v: serde_json::Value) {
    let mut g = KIMCHI_SESSIONS.lock().unwrap();
    if let Some(m) = g.as_mut() {
        if let Some(s) = m.get_mut(state) {
            s.done = true;
            s.resolved = Some(v);
        }
    }
}
fn sessions_remove(state: &str) {
    if let Ok(mut g) = KIMCHI_SESSIONS.lock() {
        if let Some(m) = g.as_mut() { m.remove(state); }
    }
}

/// buildKimchiAuthUrl(callbackUrl, state)
pub fn build_kimchi_auth_url(callback_url: &str, state: &str) -> String {
    let c = kimchi_config();
    format!("{}/cli-auth?{}", c.webAppUrl, encode_query(&[
        ("callback", callback_url.to_string()),
        ("state", state.to_string()),
    ]))
}

/// generateState() — hex dari 32 byte acak (module-local kimchi.js, bukan pkce.generateState).
pub fn generate_state_hex() -> String {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf).expect("getrandom");
    buf.iter().map(|b| format!("{:02x}", b)).collect()
}

/// getResolvedSession(state) — {token} bila selesai, None bila pending/tidak dikenal.
pub fn get_resolved_session(state: &str) -> Option<serde_json::Value> {
    let g = KIMCHI_SESSIONS.lock().unwrap();
    let s = g.as_ref().and_then(|m| m.get(state))?;
    if !s.done { return None; }
    s.resolved.clone()
}

#[derive(Debug, Clone)]
pub struct KimchiService;

/// Hasil startLogin(): {authUrl, port, state, result(rx), close-ish}
pub struct KimchiLoginStart {
    pub auth_url: String,
    pub port: u16,
    pub state: String,
    pub result_rx: tokio::sync::oneshot::Receiver<serde_json::Value>,
}

impl KimchiService {
    pub fn new() -> Self { KimchiService }

    /// handleCallback(params, expectedState) → {token} atau error (JS _handleCallback).
    pub async fn handle_callback(&self, params: &CallbackParams, expected_state: &str) -> Result<serde_json::Value> {
        if let Some(e) = params.get("error") {
            anyhow::bail!("{}", params.get("error_description").cloned().unwrap_or_else(|| e.clone()));
        }
        let candidate = params.get("state").cloned().unwrap_or_default();
        if candidate.is_empty() || candidate != expected_state {
            anyhow::bail!("This request isn't valid. Please restart the Kimchi login flow.");
        }
        let token = params.get("token").cloned().unwrap_or_default();
        if token.is_empty() {
            anyhow::bail!("No token was returned by the Kimchi authentication server");
        }
        let check = self.validate_token(&token).await;
        if !check.0 {
            anyhow::bail!("{}", check.1.unwrap_or_else(|| "Kimchi token validation failed".into()));
        }
        Ok(serde_json::json!({ "token": token }))
    }

    /// startLogin() — server lokal, sesi diregister, result menunggu callback/timeout.
    pub async fn start_login(&self) -> Result<KimchiLoginStart> {
        let c = kimchi_config();
        let state = generate_state_hex();
        let (handle, rx) = start_local_server(None).await?;
        let port = handle.port;
        let (tx, result_rx) = tokio::sync::oneshot::channel::<serde_json::Value>();
        sessions_insert(&state, KimchiSession { done: false, resolved: None });

        let timeout_ms = if c.callbackTimeoutMs > 0 { c.callbackTimeoutMs as u64 } else { 300_000 };
        let state_cb = state.clone();
        let service = self.clone();
        tokio::spawn(async move {
            let timeout_fut = tokio::time::sleep(Duration::from_millis(timeout_ms));
            tokio::pin!(timeout_fut);
            let params = tokio::select! {
                p = wait_params(rx) => p,
                () = &mut timeout_fut => None,
            };
            let result = match params {
                Some(params) => match service.handle_callback(&params, &state_cb).await {
                    Ok(v) => v,
                    Err(e) => serde_json::json!({ "error": e.to_string() }),
                },
                None => serde_json::json!({ "error": "Browser login timed out — please try again" }),
            };
            sessions_set_resolved(&state_cb, result.clone());
            let _ = tx.send(result);
            handle.close();
            // Reap sesi setelah TTL (JS setTimeout delete .unref()).
            let st = state_cb.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(SESSION_TTL_MS)).await;
                sessions_remove(&st);
            });
        });

        let callback_url = format!("http://127.0.0.1:{}{}", port, c.callbackPath);
        let auth_url = build_kimchi_auth_url(&callback_url, &state);
        Ok(KimchiLoginStart { auth_url, port, state, result_rx })
    }

    /// fetchProfile(token) — best-effort {} (displayName/email/username).
    pub async fn fetch_profile(&self, token: &str) -> serde_json::Value {
        let c = kimchi_config();
        let resp = reqwest::Client::new().get(&c.meUrl)
            .header("Authorization", format!("Bearer {}", token))
            .send().await;
        let Ok(resp) = resp else { return serde_json::json!({}) };
        if !resp.status().is_success() { return serde_json::json!({}) };
        let Ok(j) = resp.json::<serde_json::Value>().await else { return serde_json::json!({}) };
        serde_json::json!({
            "displayName": j.get("name"),
            "email": j.get("email"),
            "username": j.get("username"),
        })
    }

    /// validateToken(token) → (valid, error?) — 200 valid; 401/403 invalid; selain itu fail-open.
    pub async fn validate_token(&self, token: &str) -> (bool, Option<String>) {
        let c = kimchi_config();
        let fut = reqwest::Client::new().get(&c.validationUrl)
            .header("Authorization", format!("Bearer {}", token))
            .header("Accept", "application/json")
            .send();
        let resp = match tokio::time::timeout(Duration::from_millis(10_000), fut).await {
            Ok(Ok(r)) => r,
            _ => return (true, None), // network error/timeout → fail-open (sama seperti asal)
        };
        match resp.status().as_u16() {
            200 => (true, None),
            401 => (false, Some("Kimchi token invalid or expired".into())),
            403 => (false, Some("Kimchi token lacks required scope".into())),
            _ => (true, None),
        }
    }
}

async fn wait_params(rx: tokio::sync::oneshot::Receiver<CallbackParams>) -> Option<CallbackParams> {
    rx.await.ok()
}

impl Default for KimchiService { fn default() -> Self { Self::new() } }
