//! Port dari 9router `src/lib/oauth/services/oauth.js` — OAuthService generik.
//! Mapping: buildAuthUrl→build_auth_url, startAuthFlow→start_auth_flow,
//! exchangeCode→exchange_code, authenticate→authenticate.
//! Browser `open()` JS tidak ada padanannya: URL authorize dicetak (pengguna buka manual).

#![allow(non_snake_case)]

use anyhow::{anyhow, Result};
use std::collections::HashMap;

use crate::oauth::constants::oauth::{provider_oauth_entry, OAUTH_TIMEOUT};
use crate::oauth::utils::pkce::generate_pkce;
use crate::oauth::utils::server::{start_local_server, wait_for_callback};
use crate::oauth::utils::ui::spinner;
use crate::oauth::services::http::{encode_query, post_form, post_json_req};

/// Hasil authenticate(): { code, state, codeVerifier, redirectUri }
#[derive(Debug, Clone)]
pub struct AuthResult {
    pub code: String,
    pub state: String,
    pub code_verifier: String,
    pub redirect_uri: String,
}

/// OAuthService (base class JS). `config` = satu blok OAuthConfig.
#[derive(Debug, Clone)]
pub struct OAuthService {
    pub config: crate::oauth::constants::oauth::OAuthConfig,
}

impl OAuthService {
    pub fn new(config: crate::oauth::constants::oauth::OAuthConfig) -> Self {
        OAuthService { config }
    }

    /// buildAuthUrl(redirectUri, state, codeChallenge, extraParams={})
    pub fn build_auth_url(
        &self,
        redirect_uri: &str,
        state: &str,
        code_challenge: &str,
        extra_params: &[(&str, String)],
    ) -> String {
        let mut params: Vec<(&str, String)> = vec![
            ("client_id", self.config.clientId.clone()),
            ("response_type", "code".into()),
            ("redirect_uri", redirect_uri.to_string()),
            ("state", state.to_string()),
            ("code_challenge", code_challenge.to_string()),
            ("code_challenge_method", self.config.codeChallengeMethod.clone()),
        ];
        params.extend(extra_params.iter().map(|(k, v)| (*k, v.clone())));
        format!("{}?{}", self.config.authorizeUrl, encode_query(&params))
    }

    /// Mulai server lokal + siapkan tunggu callback. Mengembalikan redirectUri dan
    /// future penerima params (JS: objek {redirectUri, port, close, waitForCallback}).
    pub async fn start_auth_flow(
        &self,
        provider_name: &str,
    ) -> Result<(String, u16, tokio::sync::oneshot::Receiver<HashMap<String, String>>)> {
        let mut spin = spinner("Starting local server...").start(None);
        let (handle, rx) = start_local_server(None).await?;
        let redirect_uri = format!("http://localhost:{}/callback", handle.port);
        spin.succeed(&format!("Local server started on port {}", handle.port));
        let _ = provider_name;
        Ok((redirect_uri, handle.port, rx))
    }

    /// exchangeCode(code, redirectUri, codeVerifier, contentType)
    pub async fn exchange_code(
        &self,
        code: &str,
        redirect_uri: &str,
        code_verifier: &str,
        content_type: &str,
    ) -> Result<serde_json::Value> {
        if content_type == "application/json" {
            post_json_req(&self.config.tokenUrl, &serde_json::json!({
                "grant_type": "authorization_code",
                "client_id": self.config.clientId,
                "code": code,
                "redirect_uri": redirect_uri,
                "code_verifier": code_verifier,
            }), &[])
            .await
            .map_err(|e| anyhow!("Token exchange failed: {}", e))
        } else {
            post_form(&self.config.tokenUrl, &[
                ("grant_type", "authorization_code".into()),
                ("client_id", self.config.clientId.clone()),
                ("code", code.to_string()),
                ("redirect_uri", redirect_uri.to_string()),
                ("code_verifier", code_verifier.to_string()),
            ], &[])
            .await
            .map_err(|e| anyhow!("Token exchange failed: {}", e))
        }
    }

    /// authenticate(providerName, buildAuthUrlFn) — PKCE + server lokal + validasi state.
    /// `build_auth_url_fn(redirect_uri, state, code_challenge) -> String`
    pub async fn authenticate<F>(&self, provider_name: &str, build_auth_url_fn: F) -> Result<AuthResult>
    where F: FnOnce(&str, &str, &str) -> String {
        let pkce = generate_pkce(32);
        let (redirect_uri, _port, rx) = self.start_auth_flow(provider_name).await?;
        let auth_url = build_auth_url_fn(&redirect_uri, &pkce.state, &pkce.code_challenge);
        println!("\nOpening browser for {} authentication...", provider_name);
        println!("If browser doesn't open, visit:\n{}\n", auth_url);
        // ponytail: browser-open (npm `open`) tidak diport; URL di atas untuk dibuka manual.
        let mut spin = spinner(&format!("Waiting for {} authorization...", provider_name)).start(None);
        let params = wait_for_callback(rx, OAUTH_TIMEOUT as u64).await
            .map_err(|_| anyhow!("Authentication timeout (5 minutes)"))?;
        spin.stop();
        if let Some(e) = params.get("error") {
            anyhow::bail!("{}", params.get("error_description").cloned().unwrap_or_else(|| e.clone()));
        }
        let code = params.get("code").cloned()
            .ok_or_else(|| anyhow!("No authorization code received"))?;
        if params.get("state").map(|s| s.as_str()) != Some(pkce.state.as_str()) {
            anyhow::bail!("Invalid state parameter");
        }
        Ok(AuthResult {
            code,
            state: pkce.state.clone(),
            code_verifier: pkce.code_verifier.clone(),
            redirect_uri,
        })
    }
}

/// Konstruktor util: OAuthService dari PROVIDER_OAUTH[id] (config registry).
pub fn service_for(provider_id: &str) -> OAuthService {
    OAuthService::new(provider_oauth_entry(provider_id))
}
