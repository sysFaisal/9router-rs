//! ponytail: port dari 9router `open-sse/services/webLoginConfig.js`
//!
//! Per-provider login-capture configs for web-cookie providers. Each entry
//! describes how to log the user in through a real (headed) browser window
//! and what to harvest afterwards.

/// `TokenSource` asal: `{ type: "cookie" | "localStorage", name, optional? }`
/// plus validator opsional per-source (`validateCookie` uc-web).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TokenSource {
    pub source_type: TokenSourceType,
    pub name: &'static str,
    pub optional: bool,
    /// `validateCookie` per-source asal (hanya uc-web `__client_uat`).
    pub validate_cookie_kind: ValidateCookieKind,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TokenSourceType {
    Cookie,
    LocalStorage,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ValidateCookieKind {
    None,
    /// `Number(value) > 0`.
    PositiveNumber,
}

impl TokenSource {
    pub const fn cookie(name: &'static str) -> Self {
        TokenSource {
            source_type: TokenSourceType::Cookie,
            name,
            optional: false,
            validate_cookie_kind: ValidateCookieKind::None,
        }
    }

    pub const fn cookie_optional(name: &'static str) -> Self {
        TokenSource {
            source_type: TokenSourceType::Cookie,
            name,
            optional: true,
            validate_cookie_kind: ValidateCookieKind::None,
        }
    }

    pub const fn local_storage(name: &'static str) -> Self {
        TokenSource {
            source_type: TokenSourceType::LocalStorage,
            name,
            optional: false,
            validate_cookie_kind: ValidateCookieKind::None,
        }
    }
}

/// `credentialFrom` asal; hanya deepseek-web memakai `localStorageValue`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CredentialFrom {
    CookieHeader,
    LocalStorageValue,
}

/// `validateToken` asal (enum terbatas, perilaku persis fungsi JS).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ValidateTokenKind {
    None,
    /// `(value) => { if (typeof value !== "string" || !value.trim()) return false;
    ///   try { parsed = JSON.parse(value); token = parsed?.value ?? value }
    ///   return token.length >= 20 }` (deepseek-web).
    DeepseekWeb,
}

/// Satu entri `WEB_LOGIN_CONFIGS` asal.
#[derive(Debug, Clone, Copy)]
pub struct WebLoginConfig {
    pub login_url: &'static str,
    pub cookie_domain: &'static str,
    pub token_sources: &'static [TokenSource],
    pub credential_from: CredentialFrom,
    pub validate_token: ValidateTokenKind,
}

const GROK_SOURCES: &[TokenSource] = &[TokenSource::cookie("sso")];
const CHATGPT_SOURCES: &[TokenSource] = &[TokenSource::cookie("__Secure-next-auth.session-token")];
const GEMINI_SOURCES: &[TokenSource] = &[
    TokenSource::cookie("__Secure-1PSID"),
    TokenSource::cookie_optional("__Secure-1PSIDTS"),
];
const MUSE_SOURCES: &[TokenSource] = &[
    TokenSource::cookie("hatch_sess"),
    TokenSource::cookie_optional("hatch_gw"),
    TokenSource::cookie_optional("hatch_vml"),
    TokenSource::cookie_optional("hatch_native_auth_device"),
];
const DEEPSEEK_SOURCES: &[TokenSource] = &[TokenSource::local_storage("userToken")];
const UC_SOURCES: &[TokenSource] = &[
    TokenSource::cookie("__client"),
    TokenSource {
        source_type: TokenSourceType::Cookie,
        name: "__client_uat",
        optional: false,
        validate_cookie_kind: ValidateCookieKind::PositiveNumber,
    },
];

/// `WEB_LOGIN_CONFIGS` asal, urutan entri sama persis.
pub const WEB_LOGIN_CONFIGS: &[(&str, WebLoginConfig)] = &[
    (
        "grok-web",
        WebLoginConfig {
            login_url: "https://grok.com/",
            cookie_domain: ".grok.com",
            // sso appears on login; sso-rw follows. cf_clearance/__cf_bm ride
            // along when Cloudflare challenges the fresh profile.
            token_sources: GROK_SOURCES,
            credential_from: CredentialFrom::CookieHeader,
            validate_token: ValidateTokenKind::None,
        },
    ),
    (
        "chatgpt-web",
        WebLoginConfig {
            login_url: "https://chatgpt.com/",
            cookie_domain: ".chatgpt.com",
            // NextAuth splits large session tokens into `.0`, `.1`, … chunks.
            token_sources: CHATGPT_SOURCES,
            credential_from: CredentialFrom::CookieHeader,
            validate_token: ValidateTokenKind::None,
        },
    ),
    (
        "gemini-web",
        WebLoginConfig {
            login_url: "https://gemini.google.com/",
            cookie_domain: ".google.com",
            // PSID alone identifies the session; PSIDTS rotates and is often absent.
            token_sources: GEMINI_SOURCES,
            credential_from: CredentialFrom::CookieHeader,
            validate_token: ValidateTokenKind::None,
        },
    ),
    (
        "muse-web",
        WebLoginConfig {
            login_url: "https://muse.ai/",
            cookie_domain: ".muse.ai",
            // hatch_sess identifies the login; the rest rotate and only enrich the jar.
            token_sources: MUSE_SOURCES,
            credential_from: CredentialFrom::CookieHeader,
            validate_token: ValidateTokenKind::None,
        },
    ),
    (
        "deepseek-web",
        WebLoginConfig {
            login_url: "https://chat.deepseek.com/sign_in",
            cookie_domain: ".deepseek.com",
            // deepseek-web stores its credential in localStorage, not a cookie.
            // Stored as JSON {"value":"<base64-token>","__version":"0"} or raw token.
            token_sources: DEEPSEEK_SOURCES,
            // The executor expects the raw token value, not a cookie header.
            credential_from: CredentialFrom::LocalStorageValue,
            validate_token: ValidateTokenKind::DeepseekWeb,
        },
    ),
    (
        "uc-web",
        WebLoginConfig {
            login_url: "https://uncensored.com/",
            cookie_domain: ".uncensored.com",
            // Clerk hands every anonymous visitor a `__client` cookie, so its
            // presence alone would end the capture before the browser window
            // even paints. `__client_uat` only becomes a real timestamp once
            // a session exists.
            token_sources: UC_SOURCES,
            credential_from: CredentialFrom::CookieHeader,
            validate_token: ValidateTokenKind::None,
        },
    ),
];

/// `getWebLoginConfig(providerId)` asal.
pub fn get_web_login_config(provider_id: &str) -> Option<&'static WebLoginConfig> {
    WEB_LOGIN_CONFIGS
        .iter()
        .find(|(id, _)| *id == provider_id)
        .map(|(_, config)| config)
}

/// `listWebLoginProviders()` asal.
pub fn list_web_login_providers() -> Vec<&'static str> {
    WEB_LOGIN_CONFIGS.iter().map(|(id, _)| *id).collect()
}

/// Validator per-source `validateCookie` asal (dipakai `webLogin::harvest`).
pub fn validate_cookie_value(kind: ValidateCookieKind, value: &str) -> bool {
    match kind {
        ValidateCookieKind::None => true,
        ValidateCookieKind::PositiveNumber => {
            // JS `Number(value) > 0`: string kosong → 0, non-numerik → NaN.
            value.trim().parse::<f64>().map(|n| n > 0.0).unwrap_or(false)
        }
    }
}

/// `validateToken` deepseek-web asal, persis.
pub fn validate_deepseek_token(value: &str) -> bool {
    if value.trim().is_empty() {
        return false;
    }
    match serde_json::from_str::<serde_json::Value>(value) {
        Ok(parsed) => {
            let token = parsed
                .get("value")
                .and_then(|v| v.as_str())
                .unwrap_or(value);
            token.chars().count() >= 20
        }
        Err(_) => value.chars().count() >= 20,
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/webLoginConfig.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configs_match_origin() {
        assert_eq!(
            list_web_login_providers(),
            vec!["grok-web", "chatgpt-web", "gemini-web", "muse-web", "deepseek-web", "uc-web"]
        );
        let deepseek = get_web_login_config("deepseek-web").unwrap();
        assert_eq!(deepseek.credential_from, CredentialFrom::LocalStorageValue);
        assert!(validate_deepseek_token("12345678901234567890"));
        assert!(!validate_deepseek_token("short"));
        assert!(validate_deepseek_token("{\"value\":\"12345678901234567890\"}"));
        assert!(!validate_deepseek_token("{\"value\":\"short\"}"));
        assert!(!validate_deepseek_token("   "));
        assert!(validate_cookie_value(ValidateCookieKind::PositiveNumber, "1700000000"));
        assert!(!validate_cookie_value(ValidateCookieKind::PositiveNumber, "0"));
        assert!(!validate_cookie_value(ValidateCookieKind::PositiveNumber, "abc"));
        let uc = get_web_login_config("uc-web").unwrap();
        assert_eq!(uc.token_sources[1].validate_cookie_kind, ValidateCookieKind::PositiveNumber);
        assert!(get_web_login_config("nope").is_none());
    }
}
