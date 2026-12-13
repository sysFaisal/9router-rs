//! Port dari 9router `src/lib/oauth/constants/xai.js`.
//! XAI_CLIENT_ID = PROVIDERS["xai"]?.clientId — clientId dari transport registry xai.js.

#![allow(non_snake_case)]

/// XAI_CLIENT_ID (registry xai transport.clientId, sama dengan grok-cli).
pub const XAI_CLIENT_ID: &str = "b1a00492-073a-47ea-816f-4c329264a828";
pub const XAI_ISSUER: &str = "https://auth.x.ai";
pub const XAI_AUTH_ENDPOINT_PATH: &str = "/oauth2/authorize";
pub const XAI_TOKEN_ENDPOINT_PATH: &str = "/oauth2/token";
pub const XAI_DISCOVERY_PATH: &str = "/.well-known/openid-configuration";
pub const XAI_SCOPE: &str = "openid profile email offline_access grok-cli:access api:access";
pub const XAI_API_BASE: &str = "https://api.x.ai/v1";
pub const XAI_LOOPBACK_PORT: u16 = 56121;
pub const XAI_CALLBACK_PATH: &str = "/callback";
pub const XAI_PKCE_VERIFIER_BYTES: usize = 96;
pub const XAI_REFRESH_LEAD_SECONDS: i64 = 300;
pub const XAI_USER_AGENT: &str = "grok-cli/9router";

/// XAI_REDIRECT_URI = `http://127.0.0.1:56121/callback`
pub fn xai_redirect_uri() -> String {
    format!("http://127.0.0.1:{}{}", XAI_LOOPBACK_PORT, XAI_CALLBACK_PATH)
}

/// XAI_CONFIG (agregat; discovery menimpa authorizeUrl/tokenUrl saat runtime).
#[derive(Debug, Clone)]
pub struct XaiConfig {
    pub clientId: String,
    pub issuer: String,
    pub authEndpointPath: String,
    pub tokenEndpointPath: String,
    pub discoveryPath: String,
    pub authorizeUrl: String,
    pub tokenUrl: String,
    pub discoveryUrl: String,
    pub scope: String,
    pub apiBaseUrl: String,
    pub redirectUri: String,
    pub loopbackPort: u16,
    pub callbackPath: String,
    pub pkceVerifierBytes: usize,
    pub refreshLeadSeconds: i64,
    pub userAgent: String,
    pub codeChallengeMethod: String,
}

pub fn xai_config() -> XaiConfig {
    XaiConfig {
        clientId: XAI_CLIENT_ID.to_string(),
        issuer: XAI_ISSUER.to_string(),
        authEndpointPath: XAI_AUTH_ENDPOINT_PATH.to_string(),
        tokenEndpointPath: XAI_TOKEN_ENDPOINT_PATH.to_string(),
        discoveryPath: XAI_DISCOVERY_PATH.to_string(),
        authorizeUrl: format!("{}{}", XAI_ISSUER, XAI_AUTH_ENDPOINT_PATH),
        tokenUrl: format!("{}{}", XAI_ISSUER, XAI_TOKEN_ENDPOINT_PATH),
        discoveryUrl: format!("{}{}", XAI_ISSUER, XAI_DISCOVERY_PATH),
        scope: XAI_SCOPE.to_string(),
        apiBaseUrl: XAI_API_BASE.to_string(),
        redirectUri: xai_redirect_uri(),
        loopbackPort: XAI_LOOPBACK_PORT,
        callbackPath: XAI_CALLBACK_PATH.to_string(),
        pkceVerifierBytes: XAI_PKCE_VERIFIER_BYTES,
        refreshLeadSeconds: XAI_REFRESH_LEAD_SECONDS,
        userAgent: XAI_USER_AGENT.to_string(),
        codeChallengeMethod: "S256".to_string(),
    }
}
