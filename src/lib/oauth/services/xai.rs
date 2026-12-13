//! Port dari 9router `src/lib/oauth/services/xai.js` — XaiService + discovery.
//! Mapping: validateOAuthEndpoint→validate_oauth_endpoint, discoverEndpoints→discover_endpoints,
//! decodeIdTokenEmail→decode_id_token_email, buildXaiAuthUrl→build_xai_auth_url,
//! exchangeXaiCode→exchange_xai_code, refreshAccessToken→refresh_access_token.
//! Cache discovery process-wide (Mutex), sama seperti `cachedDiscovery` JS.

#![allow(non_snake_case)]

use anyhow::{anyhow, Result};
use std::sync::Mutex;

use crate::oauth::constants::xai::{xai_config, XAI_PKCE_VERIFIER_BYTES};
use crate::oauth::providerHelpers::{decode_xai_id_token_email, validate_xai_oauth_endpoint};
use crate::oauth::services::http::{encode_query, post_form};
use crate::oauth::utils::pkce::{generate_code_challenge, generate_code_verifier, generate_state};
use crate::oauth::utils::server::{start_local_server, wait_for_callback};
use crate::oauth::utils::ui::spinner;

static CACHED_DISCOVERY: Mutex<Option<(String, String)>> = Mutex::new(None);

/// Pasangan endpoint dari discovery: (authorizeUrl, tokenUrl).
pub type XaiEndpoints = (String, String);

/// validateOAuthEndpoint(rawUrl, field) — https + host x.ai (dipakai juga providerHelpers).
pub fn validate_oauth_endpoint(raw_url: &str, field: &str) -> Result<String> {
    validate_xai_oauth_endpoint(raw_url, field).map_err(|e| anyhow!("{}", e))
}

/// discoverEndpoints() — cache; gagal discovery → fallback statis XAI_CONFIG.
pub async fn discover_endpoints() -> XaiEndpoints {
    if let Some(c) = CACHED_DISCOVERY.lock().unwrap().clone() {
        return c;
    }
    let cfg = xai_config();
    let fallback = (cfg.authorizeUrl.clone(), cfg.tokenUrl.clone());
    let discovered = async {
        let resp = reqwest::Client::new().get(&cfg.discoveryUrl)
            .header("Accept", "application/json").send().await.ok()?;
        if !resp.status().is_success() { return None; }
        let data: serde_json::Value = resp.json().await.ok()?;
        let auth = data.get("authorization_endpoint").and_then(|v| v.as_str()).unwrap_or("");
        let tok = data.get("token_endpoint").and_then(|v| v.as_str()).unwrap_or("");
        Some((
            validate_oauth_endpoint(auth, "authorization_endpoint").ok()?,
            validate_oauth_endpoint(tok, "token_endpoint").ok()?,
        ))
    }.await;
    let result = discovered.unwrap_or(fallback);
    *CACHED_DISCOVERY.lock().unwrap() = Some(result.clone());
    result
}

/// decodeIdTokenEmail(idToken)
pub fn decode_id_token_email(id_token: &str) -> Option<String> {
    decode_xai_id_token_email(id_token)
}

/// nonce hex 16 byte acak (crypto.randomBytes(16).toString("hex") JS).
fn random_hex_nonce() -> String {
    let mut buf = [0u8; 16];
    getrandom::fill(&mut buf).expect("getrandom");
    buf.iter().map(|b| format!("{:02x}", b)).collect()
}

#[derive(Debug, Clone)]
pub struct XaiService;

impl XaiService {
    pub fn new() -> Self { XaiService }

    /// buildXaiAuthUrl(redirectUri, state, codeChallenge, authorizeUrl)
    pub fn build_xai_auth_url(&self, redirect_uri: &str, state: &str, code_challenge: &str, authorize_url: &str) -> String {
        let cfg = xai_config();
        let nonce = random_hex_nonce();
        let params: Vec<(&str, String)> = vec![
            ("response_type", "code".into()),
            ("client_id", cfg.clientId.clone()),
            ("redirect_uri", redirect_uri.to_string()),
            ("scope", cfg.scope.clone()),
            ("code_challenge", code_challenge.to_string()),
            ("code_challenge_method", cfg.codeChallengeMethod.clone()),
            ("state", state.to_string()),
            ("nonce", nonce),
            ("plan", "generic".into()),
            ("referrer", "cli-proxy-api".into()),
        ];
        format!("{}?{}", authorize_url, encode_query(&params))
    }

    /// exchangeXaiCode({tokenUrl, code, redirectUri, codeVerifier}) — publik, tanpa secret.
    pub async fn exchange_xai_code(
        &self, token_url: &str, code: &str, redirect_uri: &str, code_verifier: &str,
    ) -> Result<serde_json::Value> {
        let cfg = xai_config();
        post_form(token_url, &[
            ("grant_type", "authorization_code".into()),
            ("client_id", cfg.clientId.clone()),
            ("code", code.to_string()),
            ("redirect_uri", redirect_uri.to_string()),
            ("code_verifier", code_verifier.to_string()),
        ], &[])
        .await.map_err(|e| anyhow!("xAI token exchange failed: {}", e))
    }

    /// refreshAccessToken(refreshToken)
    pub async fn refresh_access_token(&self, refresh_token: &str) -> Result<serde_json::Value> {
        let (_auth, token_url) = discover_endpoints().await;
        let cfg = xai_config();
        post_form(&token_url, &[
            ("grant_type", "refresh_token".into()),
            ("client_id", cfg.clientId.clone()),
            ("refresh_token", refresh_token.to_string()),
        ], &[])
        .await.map_err(|e| anyhow!("xAI token refresh failed: {}", e))
    }

    /// connect() — discovery → fixed-port 56121 → PKCE 96-byte → exchange.
    /// Mengembalikan (tokens, email) mentah; penyimpanan token = koordinator/DB layer.
    pub async fn connect(&self) -> Result<(serde_json::Value, Option<String>)> {
        let mut spin = spinner("Starting xAI OAuth...").start(None);
        let res: Result<(serde_json::Value, Option<String>)> = async {
            spin.set_text("Discovering xAI endpoints...");
            let (authorize_url, token_url) = discover_endpoints().await;
            let cfg = xai_config();
            spin.set_text(&format!("Starting local server on port {}...", cfg.loopbackPort));
            let (handle, rx) = start_local_server(Some(cfg.loopbackPort)).await?;
            let redirect_uri = format!("http://127.0.0.1:{}{}", handle.port, cfg.callbackPath);
            spin.succeed(&format!("Local server started on port {}", handle.port));
            let code_verifier = generate_code_verifier(XAI_PKCE_VERIFIER_BYTES);
            let code_challenge = generate_code_challenge(&code_verifier);
            let state = generate_state();
            let auth_url = self.build_xai_auth_url(&redirect_uri, &state, &code_challenge, &authorize_url);
            println!("\nOpening browser for xAI authentication...");
            println!("If browser doesn't open, visit:\n{}\n", auth_url);
            spin.set_text("Waiting for xAI authorization...");
            let params = wait_for_callback(rx, 300_000).await
                .map_err(|_| anyhow!("Authentication timeout (5 minutes)"))?;
            handle.close();
            if let Some(e) = params.get("error") {
                anyhow::bail!("{}", params.get("error_description").cloned().unwrap_or_else(|| e.clone()));
            }
            let code = params.get("code").cloned()
                .ok_or_else(|| anyhow!("No authorization code received"))?;
            if params.get("state").map(|s| s.as_str()) != Some(state.as_str()) {
                anyhow::bail!("Invalid state parameter");
            }
            spin.set_text("Exchanging code for tokens...");
            let tokens = self.exchange_xai_code(&token_url, &code, &redirect_uri, &code_verifier).await?;
            let email = tokens.get("id_token").and_then(|v| v.as_str())
                .and_then(decode_id_token_email);
            spin.succeed("xAI connected successfully!");
            Ok((tokens, email))
        }.await;
        if let Err(e) = &res { spin.fail(&format!("Failed: {}", e)); }
        res
    }
}

impl Default for XaiService { fn default() -> Self { Self::new() } }
