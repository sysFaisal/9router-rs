//! Port dari 9router `src/lib/oauth/kiroExternalIdp.js`.
//! Importer auth CLIProxyAPI berkunci authMethod=external_idp (token endpoint Microsoft).
//! decodeJwtPayload memakai implementasi providerHelpers (perilaku identik).

#![allow(non_snake_case)]

use std::collections::HashMap;

use crate::oauth::providerHelpers::{decode_jwt_payload, url_hostname};

const MICROSOFT_TOKEN_ENDPOINT_HOSTS: [&str; 3] = [
    "login.microsoftonline.com",
    "login.microsoft.com",
    "login.windows.net",
];
const DEFAULT_REGION: &str = "us-east-1";
const DEFAULT_EXPIRES_IN: i64 = 3600;

fn normalize_string(v: Option<&serde_json::Value>) -> String {
    v.and_then(|x| x.as_str()).map(|s| s.trim().to_string()).unwrap_or_default()
}

fn field<'a>(obj: &'a serde_json::Value, snake: &str, camel: &str) -> String {
    let s = normalize_string(obj.get(snake));
    if !s.is_empty() { return s; }
    normalize_string(obj.get(camel))
}

/// validateMicrosoftTokenEndpoint(rawEndpoint) — URL https + host Microsoft login.
pub fn validate_microsoft_token_endpoint(raw_endpoint: &str) -> Result<String, String> {
    let token_endpoint = raw_endpoint.trim();
    if token_endpoint.is_empty() { return Err("token_endpoint is required".into()); }
    let rest = token_endpoint.strip_prefix("https://")
        .ok_or("token_endpoint must use https")?;
    // SECURITY: hostname dibaca setelah '@' terakhir (userinfo) — tanpa itu
    // `https://login.microsoftonline.com@evil.com/` lolos allowlist.
    let host = url_hostname(rest);
    if !MICROSOFT_TOKEN_ENDPOINT_HOSTS.contains(&host.as_str()) {
        return Err("token_endpoint must be a Microsoft login endpoint".into());
    }
    // JS mengembalikan parsed.toString() (URL ternormalisasi); di Rust string asal.
    Ok(token_endpoint.to_string())
}

/// normalizeScope(scopes) — array → join spasi; string → trim; lainnya "".
pub fn normalize_scope(scopes: &serde_json::Value) -> String {
    match scopes {
        serde_json::Value::Array(a) => a.iter()
            .filter_map(|v| v.as_str()).map(|s| s.trim())
            .filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" "),
        serde_json::Value::String(s) => s.trim().to_string(),
        _ => String::new(),
    }
}

fn resolve_expires_at(input: &serde_json::Value) -> String {
    let explicit = ["expired", "expires_at", "expiresAt"].iter()
        .find_map(|k| input.get(*k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()));
    if let Some(e) = explicit {
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(e) {
            return dt.to_utc().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        }
    }
    let expires_in = ["expires_in", "expiresIn"].iter()
        .find_map(|k| input.get(*k))
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
        .unwrap_or(0);
    if expires_in > 0 {
        let dt = chrono::Utc::now() + chrono::Duration::seconds(expires_in);
        return dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    }
    let token = field(input, "access_token", "accessToken");
    if let Some(payload) = decode_jwt_payload(&token) {
        if let Some(exp) = payload.get("exp").and_then(|v| v.as_i64()) {
            if let Some(dt) = chrono::DateTime::<chrono::Utc>::from_timestamp(exp, 0) {
                return dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            }
        }
    }
    (chrono::Utc::now() + chrono::Duration::seconds(DEFAULT_EXPIRES_IN))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// normalizeKiroExternalIdpAuth(rawAuth) — hasil {accessToken, refreshToken, expiresAt, email, providerSpecificData}.
#[derive(Debug, Clone)]
pub struct KiroExternalIdpAuth {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: String,
    pub email: Option<String>,
    pub provider_specific_data: HashMap<String, String>,
}

/// Map input JS (objek) — argumen menerima serde_json::Value objek (atau string JSON).
pub fn normalize_kiro_external_idp_auth(raw_auth: &serde_json::Value) -> Result<KiroExternalIdpAuth, String> {
    let input_owned;
    let input: &serde_json::Value = match raw_auth {
        serde_json::Value::String(s) => {
            input_owned = serde_json::from_str::<serde_json::Value>(s)
                .map_err(|_| "CLIProxyAPI auth JSON is invalid".to_string())?;
            &input_owned
        }
        v => v,
    };
    if !input.is_object() {
        return Err("CLIProxyAPI auth JSON is required".into());
    }
    let auth_method = field(input, "auth_method", "authMethod");
    if !auth_method.is_empty() && auth_method != "external_idp" {
        return Err("Only external_idp Kiro auth is supported by this importer".into());
    }
    let access_token = field(input, "access_token", "accessToken");
    let refresh_token = field(input, "refresh_token", "refreshToken");
    let client_id = field(input, "client_id", "clientId");
    let token_endpoint = validate_microsoft_token_endpoint(
        &field(input, "token_endpoint", "tokenEndpoint"))?;
    let profile_arn = field(input, "profile_arn", "profileArn");
    let region_raw = normalize_string(input.get("region"));
    let region = if region_raw.is_empty() { DEFAULT_REGION.to_string() } else { region_raw };
    let scope_val = input.get("scopes").cloned().unwrap_or_else(|| input.get("scope").cloned().unwrap_or(serde_json::Value::Null));
    let scope = normalize_scope(&scope_val);

    if access_token.is_empty() { return Err("access_token is required".into()); }
    if refresh_token.is_empty() { return Err("refresh_token is required".into()); }
    if client_id.is_empty() { return Err("client_id is required".into()); }
    if scope.is_empty() { return Err("scopes is required".into()); }
    if profile_arn.is_empty() { return Err("profile_arn is required".into()); }

    let payload = decode_jwt_payload(&access_token);
    let email = input.get("email").and_then(|v| v.as_str()).map(|s| s.to_string())
        .or_else(|| payload.as_ref().and_then(|p| p.get("email")).and_then(|v| v.as_str()).map(|s| s.to_string()))
        .or_else(|| payload.as_ref().and_then(|p| p.get("preferred_username")).and_then(|v| v.as_str()).map(|s| s.to_string()))
        .or_else(|| payload.as_ref().and_then(|p| p.get("upn")).and_then(|v| v.as_str()).map(|s| s.to_string()))
        .or_else(|| payload.as_ref().and_then(|p| p.get("sub")).and_then(|v| v.as_str()).map(|s| s.to_string()));

    let mut psd = HashMap::new();
    psd.insert("profileArn".into(), profile_arn);
    psd.insert("region".into(), region);
    psd.insert("authMethod".into(), "external_idp".into());
    psd.insert("provider".into(), "CLIProxyAPI".into());
    psd.insert("clientId".into(), client_id);
    psd.insert("tokenEndpoint".into(), token_endpoint);
    psd.insert("scope".into(), scope);

    Ok(KiroExternalIdpAuth {
        access_token, refresh_token,
        expires_at: resolve_expires_at(input),
        email, provider_specific_data: psd,
    })
}

/// buildExternalIdpRefreshParams(refreshToken, providerSpecificData)
/// → {tokenEndpoint, body (form), providerSpecificData}
#[derive(Debug, Clone)]
pub struct ExternalIdpRefreshParams {
    pub token_endpoint: String,
    pub body: Vec<(String, String)>,
    pub provider_specific_data: HashMap<String, String>,
}

pub fn build_external_idp_refresh_params(
    refresh_token: &str,
    provider_specific_data: &HashMap<String, String>,
) -> Result<ExternalIdpRefreshParams, String> {
    let get = |k: &str| provider_specific_data.get(k).cloned().unwrap_or_default();
    let client_id = {
        let v = get("clientId");
        if v.trim().is_empty() { get("client_id") } else { v }
    };
    let token_endpoint = validate_microsoft_token_endpoint(
        &{ let v = get("tokenEndpoint"); if v.trim().is_empty() { get("token_endpoint") } else { v } })?;
    let scope = {
        let v = get("scope");
        if v.trim().is_empty() { get("scopes") } else { v }
    };
    if refresh_token.trim().is_empty() { return Err("refresh token is required".into()); }
    if client_id.trim().is_empty() { return Err("clientId is required for external_idp refresh".into()); }
    if scope.trim().is_empty() { return Err("scope is required for external_idp refresh".into()); }

    let mut psd = provider_specific_data.clone();
    psd.insert("authMethod".into(), "external_idp".into());
    psd.insert("clientId".into(), client_id.clone());
    psd.insert("tokenEndpoint".into(), token_endpoint.clone());
    psd.insert("scope".into(), scope.clone());

    Ok(ExternalIdpRefreshParams {
        token_endpoint,
        body: vec![
            ("grant_type".into(), "refresh_token".into()),
            ("client_id".into(), client_id),
            ("refresh_token".into(), refresh_token.to_string()),
            ("scope".into(), scope),
        ],
        provider_specific_data: psd,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn microsoft_endpoint_guard() {
        assert!(validate_microsoft_token_endpoint("https://login.microsoftonline.com/common/oauth2/v2.0/token").is_ok());
        assert!(validate_microsoft_token_endpoint("http://login.microsoftonline.com/x").is_err());
        assert!(validate_microsoft_token_endpoint("https://evil.com/x").is_err());
        assert!(validate_microsoft_token_endpoint("").is_err());
        // SECURITY regression (review FAIL-A): userinfo "@" bypass.
        assert!(validate_microsoft_token_endpoint("https://login.microsoftonline.com@evil.com/").is_err());
        assert!(validate_microsoft_token_endpoint("https://login.microsoftonline.com@evil.com:443/").is_err());
    }

    #[test]
    fn microsoft_endpoint_rejects_userinfo_bypass() {
        // Regresi SSRF userinfo: host allowlist di userinfo TIDAK boleh lolos.
        assert!(validate_microsoft_token_endpoint("https://login.microsoftonline.com@evil.com/").is_err());
        assert!(validate_microsoft_token_endpoint("https://login.microsoftonline.com@evil.com:443/").is_err());
        assert!(validate_microsoft_token_endpoint("https://user:pass@login.microsoftonline.com@evil.com/").is_err());
        assert!(validate_microsoft_token_endpoint("https://login.microsoftonline.com@/x").is_err());
        assert!(validate_microsoft_token_endpoint("HTTPS://login.microsoftonline.com/common/oauth2/v2.0/token").is_err());
        assert!(validate_microsoft_token_endpoint("https://login.microsoftonline.com/common/oauth2/v2.0/token").is_ok());
        assert!(validate_microsoft_token_endpoint("https://login.microsoft.com/common/oauth2/v2.0/token").is_ok());
        assert!(validate_microsoft_token_endpoint("https://login.windows.net/common/oauth2/v2.0/token").is_ok());
        // Regresi SSRF backslash (re-review FAIL): '\\' terminator authority,
        // jadi host sebenarnya adalah evil.com, bukan yang setelah '@'.
        assert!(validate_microsoft_token_endpoint("https://evil.com\\@login.microsoftonline.com/").is_err());
        assert!(validate_microsoft_token_endpoint("https://evil.com\\login.microsoftonline.com/").is_err());
    }

    #[test]
    fn normalize_requires_fields() {
        let v = serde_json::json!({});
        assert!(normalize_kiro_external_idp_auth(&v).is_err());
    }
}
