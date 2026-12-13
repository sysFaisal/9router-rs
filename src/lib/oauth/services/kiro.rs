//! Port dari 9router `src/lib/oauth/services/kiro.js` — KiroService.
//! Mapping: registerClient→register_client, startDeviceAuthorization→start_device_authorization,
//! pollDeviceToken→poll_device_token, buildSocialLoginUrl→build_social_login_url,
//! exchangeSocialCode→exchange_social_code, refreshToken→refresh_token,
//! validateImportToken→validate_import_token, listAvailableProfiles→list_available_profiles,
//! listAvailableApiKeyModels→list_available_api_key_models, validateApiKey→validate_api_key,
//! listAvailableModels→list_available_models, extractEmailFromJWT→extract_email_from_jwt.
//! region selalu lewat assert_valid_aws_region (SSRF guard, sama seperti asal).

#![allow(non_snake_case)]

use anyhow::{anyhow, Result};
use std::collections::HashMap;

use crate::oauth::constants::oauth::{assert_valid_aws_region, kiro_config};
use crate::oauth::providerHelpers::{build_kiro_identity_headers, decode_jwt_payload};
use crate::oauth::services::http::{encode_query, post_json_req};

/// KIRO_AUTH_SERVICE (kiro.js:13)
pub const KIRO_AUTH_SERVICE: &str = "https://prod.us-east-1.auth.desktop.kiro.dev";

fn region_or_default(region: Option<&str>) -> String {
    match region { Some(r) if !r.is_empty() => r.to_string(), _ => "us-east-1".into() }
}

/// providerSpecificData kiro (subset yang dipakai service ini).
pub type KiroProviderData = HashMap<String, String>;

#[derive(Debug, Clone)]
pub struct KiroService;

#[derive(Debug, Clone)]
pub struct RegisteredClient {
    pub client_id: String,
    pub client_secret: String,
    pub client_secret_expires_at: Option<serde_json::Value>,
}

#[derive(Debug, Clone)]
pub struct DeviceAuth {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: String,
    pub expires_in: i64,
    pub interval: i64,
}

#[derive(Debug, Clone)]
pub struct PollDeviceResult {
    pub success: bool,
    pub error: Option<String>,
    pub error_description: Option<String>,
    pub pending: bool,
    pub tokens: Option<KiroTokens>,
}

#[derive(Debug, Clone)]
pub struct KiroTokens {
    pub access_token: String,
    pub refresh_token: String,
    pub profile_arn: Option<String>,
    pub expires_in: i64,
}

impl KiroService {
    pub fn new() -> Self { KiroService }

    /// registerClient(region="us-east-1")
    pub async fn register_client(&self, region: Option<&str>) -> Result<RegisteredClient> {
        let region = region_or_default(region);
        assert_valid_aws_region(&region).map_err(|e| anyhow!("{}", e))?;
        let c = kiro_config();
        let data = post_json_req(
            &format!("https://oidc.{region}.amazonaws.com/client/register"),
            &serde_json::json!({
                "clientName": c.clientName,
                "clientType": c.clientType,
                "scopes": c.scopes,
                "grantTypes": c.grantTypes,
                "issuerUrl": c.issuerUrl,
            }), &[])
            .await.map_err(|e| anyhow!("Failed to register client: {}", e))?;
        Ok(RegisteredClient {
            client_id: data.get("clientId").and_then(|v| v.as_str()).unwrap_or_default().into(),
            client_secret: data.get("clientSecret").and_then(|v| v.as_str()).unwrap_or_default().into(),
            client_secret_expires_at: data.get("clientSecretExpiresAt").cloned(),
        })
    }

    /// startDeviceAuthorization(clientId, clientSecret, startUrl, region)
    pub async fn start_device_authorization(
        &self, client_id: &str, client_secret: &str, start_url: &str, region: Option<&str>,
    ) -> Result<DeviceAuth> {
        let region = region_or_default(region);
        assert_valid_aws_region(&region).map_err(|e| anyhow!("{}", e))?;
        let data = post_json_req(
            &format!("https://oidc.{region}.amazonaws.com/device_authorization"),
            &serde_json::json!({
                "clientId": client_id, "clientSecret": client_secret, "startUrl": start_url,
            }), &[])
            .await.map_err(|e| anyhow!("Failed to start device authorization: {}", e))?;
        Ok(DeviceAuth {
            device_code: data.get("deviceCode").and_then(|v| v.as_str()).unwrap_or_default().into(),
            user_code: data.get("userCode").and_then(|v| v.as_str()).unwrap_or_default().into(),
            verification_uri: data.get("verificationUri").and_then(|v| v.as_str()).unwrap_or_default().into(),
            verification_uri_complete: data.get("verificationUriComplete").and_then(|v| v.as_str()).unwrap_or_default().into(),
            expires_in: data.get("expiresIn").and_then(|v| v.as_i64()).unwrap_or(0),
            interval: data.get("interval").and_then(|v| v.as_i64()).unwrap_or(5),
        })
    }

    /// pollDeviceToken(clientId, clientSecret, deviceCode, region) — satu percobaan poll.
    pub async fn poll_device_token(
        &self, client_id: &str, client_secret: &str, device_code: &str, region: Option<&str>,
    ) -> Result<PollDeviceResult> {
        let region = region_or_default(region);
        assert_valid_aws_region(&region).map_err(|e| anyhow!("{}", e))?;
        let endpoint = format!("https://oidc.{region}.amazonaws.com/token");
        // Status HTTP ikut menentukan pending vs sukses (sama seperti asal: !ok || error).
        let resp = reqwest::Client::new().post(&endpoint)
            .header("Content-Type", "application/json")
            .json(&serde_json::json!({
                "clientId": client_id, "clientSecret": client_secret,
                "deviceCode": device_code,
                "grantType": "urn:ietf:params:oauth:grant-type:device_code",
            })).send().await?;
        let ok = resp.status().is_success();
        let data: serde_json::Value = resp.json().await.unwrap_or(serde_json::Value::Null);
        let err = data.get("error").and_then(|v| v.as_str()).map(|s| s.to_string());
        if !ok || err.is_some() {
            return Ok(PollDeviceResult {
                success: false,
                pending: matches!(err.as_deref(), Some("authorization_pending") | Some("slow_down")),
                error_description: data.get("error_description").and_then(|v| v.as_str()).map(|s| s.to_string()),
                error: err,
                tokens: None,
            });
        }
        Ok(PollDeviceResult {
            success: true, error: None, error_description: None, pending: false,
            tokens: Some(KiroTokens {
                access_token: data.get("accessToken").and_then(|v| v.as_str()).unwrap_or_default().into(),
                refresh_token: data.get("refreshToken").and_then(|v| v.as_str()).unwrap_or_default().into(),
                profile_arn: data.get("profileArn").and_then(|v| v.as_str()).map(|s| s.to_string()),
                expires_in: data.get("expiresIn").and_then(|v| v.as_i64()).unwrap_or(0),
            }),
        })
    }

    /// buildSocialLoginUrl(provider, codeChallenge, state)
    pub fn build_social_login_url(&self, provider: &str, code_challenge: &str, state: &str) -> String {
        let idp = if provider == "google" { "Google" } else { "Github" };
        let redirect_uri = "kiro://kiro.kiroAgent/authenticate-success";
        format!(
            "{}/login?idp={}&redirect_uri={}&code_challenge={}&code_challenge_method=S256&state={}&prompt=select_account",
            KIRO_AUTH_SERVICE, idp, crate::oauth::services::http::url_encode_component(redirect_uri),
            code_challenge, state)
    }

    /// exchangeSocialCode(code, codeVerifier)
    pub async fn exchange_social_code(&self, code: &str, code_verifier: &str) -> Result<KiroTokens> {
        let redirect_uri = "kiro://kiro.kiroAgent/authenticate-success";
        let data = post_json_req(&format!("{}/oauth/token", KIRO_AUTH_SERVICE),
            &serde_json::json!({
                "code": code, "code_verifier": code_verifier, "redirect_uri": redirect_uri,
            }), &[])
            .await.map_err(|e| anyhow!("Token exchange failed: {}", e))?;
        Ok(KiroTokens {
            access_token: data.get("accessToken").and_then(|v| v.as_str()).unwrap_or_default().into(),
            refresh_token: data.get("refreshToken").and_then(|v| v.as_str()).unwrap_or_default().into(),
            profile_arn: data.get("profileArn").and_then(|v| v.as_str()).map(|s| s.to_string()),
            expires_in: data.get("expiresIn").and_then(|v| v.as_i64()).unwrap_or(3600),
        })
    }

    /// refreshToken(refreshToken, providerSpecificData) — OIDC bila ada clientId+clientSecret,
    /// selain itu social refresh (sama seperti asal).
    pub async fn refresh_token(
        &self, refresh_token: &str, psd: &KiroProviderData,
    ) -> Result<KiroTokens> {
        let client_id = psd.get("clientId").cloned().unwrap_or_default();
        let client_secret = psd.get("clientSecret").cloned().unwrap_or_default();
        if !client_id.is_empty() && !client_secret.is_empty() {
            let region = {
                let r = psd.get("region").map(|s| s.as_str()).unwrap_or("");
                if r.is_empty() { "us-east-1".into() } else { r.to_string() }
            };
            assert_valid_aws_region(&region).map_err(|e| anyhow!("{}", e))?;
            let data = post_json_req(
                &format!("https://oidc.{region}.amazonaws.com/token"),
                &serde_json::json!({
                    "clientId": client_id, "clientSecret": client_secret,
                    "refreshToken": refresh_token, "grantType": "refresh_token",
                }), &[])
                .await.map_err(|e| anyhow!("Token refresh failed: {}", e))?;
            return Ok(KiroTokens {
                access_token: data.get("accessToken").and_then(|v| v.as_str()).unwrap_or_default().into(),
                refresh_token: {
                    let r = data.get("refreshToken").and_then(|v| v.as_str()).unwrap_or("");
                    if r.is_empty() { refresh_token.into() } else { r.into() }
                },
                profile_arn: data.get("profileArn").and_then(|v| v.as_str()).map(|s| s.to_string()),
                expires_in: data.get("expiresIn").and_then(|v| v.as_i64()).unwrap_or(0),
            });
        }
        let data = post_json_req(&format!("{}/refreshToken", KIRO_AUTH_SERVICE),
            &serde_json::json!({ "refreshToken": refresh_token }), &[])
            .await.map_err(|e| anyhow!("Token refresh failed: {}", e))?;
        Ok(KiroTokens {
            access_token: data.get("accessToken").and_then(|v| v.as_str()).unwrap_or_default().into(),
            refresh_token: {
                let r = data.get("refreshToken").and_then(|v| v.as_str()).unwrap_or("");
                if r.is_empty() { refresh_token.into() } else { r.into() }
            },
            profile_arn: data.get("profileArn").and_then(|v| v.as_str()).map(|s| s.to_string()),
            expires_in: data.get("expiresIn").and_then(|v| v.as_i64()).unwrap_or(3600),
        })
    }

    /// validateImportToken(refreshToken) — prefix `aorAAAAAG` lalu refresh sungguhan.
    pub async fn validate_import_token(&self, refresh_token: &str) -> Result<serde_json::Value> {
        if !refresh_token.starts_with("aorAAAAAG") {
            anyhow::bail!("Invalid token format. Token should start with aorAAAAAG...");
        }
        let result = self.refresh_token(refresh_token, &HashMap::new()).await
            .map_err(|e| anyhow!("Token validation failed: {}", e))?;
        Ok(serde_json::json!({
            "accessToken": result.access_token,
            "refreshToken": if result.refresh_token.is_empty() { refresh_token } else { &result.refresh_token },
            "profileArn": result.profile_arn,
            "expiresIn": result.expires_in,
            "authMethod": "imported",
        }))
    }

    /// listAvailableProfiles(accessToken, region) → profileArn cocok region, atau None.
    pub async fn list_available_profiles(&self, access_token: &str, region: Option<&str>) -> Result<Option<String>> {
        let region = region_or_default(region);
        assert_valid_aws_region(&region).map_err(|e| anyhow!("{}", e))?;
        let headers = build_kiro_identity_headers(access_token);
        let data = post_json_req(
            &format!("https://codewhisperer.{region}.amazonaws.com"),
            &serde_json::json!({ "maxResults": 10 }),
            &[
                ("Content-Type", "application/x-amz-json-1.0".into()),
                ("x-amz-target", "AmazonCodeWhispererService.ListAvailableProfiles".into()),
                ("Authorization", format!("Bearer {}", access_token)),
                ("User-Agent", headers.get("User-Agent").cloned().unwrap_or_default()),
                ("x-amz-user-agent", headers.get("x-amz-user-agent").cloned().unwrap_or_default()),
            ])
            .await.map_err(|e| anyhow!("Failed to list profiles: {}", e))?;
        let profiles = data.get("profiles").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let arn_of = |p: &serde_json::Value| -> Option<String> {
            p.get("arn").and_then(|v| v.as_str())
                .or_else(|| p.get("profileArn").and_then(|v| v.as_str()))
                .map(|s| s.to_string())
        };
        let matched = profiles.iter()
            .find(|p| arn_of(p).map(|a| a.split(':').nth(3) == Some(region.as_str())).unwrap_or(false))
            .or_else(|| profiles.first());
        Ok(matched.and_then(arn_of))
    }

    /// listAvailableApiKeyModels(apiKey, region) — GET katalog Amazon Q; kosong = error.
    pub async fn list_available_api_key_models(&self, api_key: &str, region: Option<&str>) -> Result<Vec<serde_json::Value>> {
        let region = region_or_default(region);
        assert_valid_aws_region(&region).map_err(|e| anyhow!("{}", e))?;
        let endpoint = format!(
            "https://q.{}.amazonaws.com/ListAvailableModels?{}",
            region, encode_query(&[("origin", "AI_EDITOR".into())]));
        let headers = build_kiro_identity_headers(api_key);
        let resp = reqwest::Client::new().get(&endpoint)
            .header("Authorization", format!("Bearer {}", api_key))
            .header("TokenType", "API_KEY")
            .header("Accept", "application/json")
            .header("User-Agent", headers.get("User-Agent").cloned().unwrap_or_default())
            .header("x-amz-user-agent", headers.get("x-amz-user-agent").cloned().unwrap_or_default())
            .send().await?;
        if !resp.status().is_success() {
            let t = resp.text().await.unwrap_or_default();
            anyhow::bail!("Failed to list API-key models: {}", t);
        }
        let data: serde_json::Value = resp.json().await.unwrap_or(serde_json::Value::Null);
        let models = data.get("models").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        if models.is_empty() {
            anyhow::bail!("API key returned no available models");
        }
        Ok(models)
    }

    /// validateApiKey(apiKey, region)
    pub async fn validate_api_key(&self, api_key: &str, region: Option<&str>) -> Result<serde_json::Value> {
        if api_key.trim().is_empty() {
            anyhow::bail!("API key is required");
        }
        let trimmed = api_key.trim();
        let region = region_or_default(region);
        self.list_available_api_key_models(trimmed, Some(&region)).await
            .map_err(|e| anyhow!("API key validation failed: {}", e))?;
        Ok(serde_json::json!({
            "accessToken": trimmed,
            "refreshToken": serde_json::Value::Null,
            "profileArn": serde_json::Value::Null,
            "region": region,
            "authMethod": "api_key",
        }))
    }

    /// listAvailableModels(accessToken, profileArn)
    pub async fn list_available_models(&self, access_token: &str, profile_arn: &str) -> Result<Vec<serde_json::Value>> {
        let headers = build_kiro_identity_headers(access_token);
        let data = post_json_req(
            "https://codewhisperer.us-east-1.amazonaws.com",
            &serde_json::json!({ "origin": "AI_EDITOR", "profileArn": profile_arn }),
            &[
                ("Content-Type", "application/x-amz-json-1.0".into()),
                ("x-amz-target", "AmazonCodeWhispererService.ListAvailableModels".into()),
                ("Authorization", format!("Bearer {}", access_token)),
                ("User-Agent", headers.get("User-Agent").cloned().unwrap_or_default()),
                ("x-amz-user-agent", headers.get("x-amz-user-agent").cloned().unwrap_or_default()),
            ])
            .await.map_err(|e| anyhow!("Failed to list models: {}", e))?;
        let models = data.get("models").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        Ok(models.iter().map(|m| serde_json::json!({
            "id": m.get("modelId"),
            "name": m.get("modelName").filter(|v| !v.is_null()).unwrap_or_else(|| m.get("modelId").unwrap_or(&serde_json::Value::Null)),
            "description": m.get("description"),
            "rateMultiplier": m.get("rateMultiplier"),
            "rateUnit": m.get("rateUnit"),
            "maxInputTokens": m.get("tokenLimits").and_then(|t| t.get("maxInputTokens")).cloned().unwrap_or(serde_json::json!(0)),
        })).collect())
    }

    /// extractEmailFromJWT(accessToken) — email/preferred_username/sub atau None.
    pub fn extract_email_from_jwt(&self, access_token: &str) -> Option<String> {
        let payload = decode_jwt_payload(access_token)?;
        payload.get("email").and_then(|v| v.as_str())
            .or_else(|| payload.get("preferred_username").and_then(|v| v.as_str()))
            .or_else(|| payload.get("sub").and_then(|v| v.as_str()))
            .map(|s| s.to_string())
    }
}

impl Default for KiroService { fn default() -> Self { Self::new() } }
