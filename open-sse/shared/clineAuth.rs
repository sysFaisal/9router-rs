//! Port 1:1 dari 9router `open-sse/shared/clineAuth.js` (44 baris).
//!
//! Mapping nama: `getClineAccessToken -> get_cline_access_token`,
//! `getClineAuthorizationHeader -> get_cline_authorization_header`,
//! `buildClineHeaders -> build_cline_headers`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `APP_VERSION` asal dibaca dari `../../package.json`; di sini memakai
//!   `crate::db::version::APP_VERSION` (nilai sama dari CARGO_PKG_VERSION — konstanta yang
//!   sudah ada untuk keperluan yang sama).
//! - `token` JS menerima non-string (ditolak jadi ""); di Rust `Option<&str>`.
//! - Header dikembalikan sebagai `crate::open_sse_executors::base::Headers`
//!   (pola `shared/commandCodeHeaders.rs`), bukan object polos.
//! - ponytail: `X-PLATFORM-VERSION` asal adalah `process.version` (versi Node,
//!   mis. "v22.x") — tidak ada padanan di Rust; diisi "unknown" sama seperti
//!   `executors/default.rs`. `X-PLATFORM` dipetakan manual ke string Node
//!   ("darwin"/"win32") agar tetap 1:1.
//!
//! Duplikasi: token logic yang sama ada di `executors/default.rs`
//! (`cline_access_token`/`build_cline_headers` subset) — laporkan ke
//! koordinator, jangan hapus dari sini.

#![allow(dead_code)]

use crate::db::version::APP_VERSION;
use crate::open_sse_executors::base::Headers;

/// `getClineAccessToken(token)` asal.
pub fn get_cline_access_token(token: Option<&str>) -> String {
    let Some(token) = token else {
        return String::new();
    };
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.to_ascii_lowercase().starts_with("workos:") {
        return trimmed.to_string();
    }
    // Cline OAuth access tokens are WorkOS JWTs (base64url `eyJ…` header).
    // ClinePass API keys (category "apikey", e.g. `clp_…`) are NOT JWTs and must
    // be sent verbatim — prefixing them with `workos:` makes the Cline API reject
    // the request with HTTP 401 ("Please make sure you're using the latest
    // version of Cline and re-authenticate your Cline account.").
    if is_workos_jwt(trimmed) {
        format!("workos:{trimmed}")
    } else {
        trimmed.to_string()
    }
}

/// Padanan manual regex asal `/^eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+/` (tanpa crate regex).
fn is_workos_jwt(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("eyJ") else {
        return false;
    };
    let is_b64url = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let mut chars = rest.chars();
    // [A-Za-z0-9_-]+ lalu '.'
    let mut saw_first = false;
    loop {
        match chars.next() {
            Some('.') => {
                if !saw_first {
                    return false;
                }
                break;
            }
            Some(c) if is_b64url(c) => saw_first = true,
            _ => return false,
        }
    }
    // [A-Za-z0-9_-]+ setelah titik (regex tidak berjangkar di akhir).
    matches!(chars.next(), Some(c) if is_b64url(c))
}

/// `getClineAuthorizationHeader(token)` asal.
pub fn get_cline_authorization_header(token: Option<&str>) -> String {
    let access_token = get_cline_access_token(token);
    if access_token.is_empty() {
        String::new()
    } else {
        format!("Bearer {access_token}")
    }
}

/// `process.platform` asal ("linux"/"darwin"/"win32") dari `std::env::consts::OS`.
fn node_platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    }
}

/// `buildClineHeaders(token, extraHeaders = {})` asal.
pub fn build_cline_headers(token: Option<&str>, extra_headers: Option<&Headers>) -> Headers {
    let authorization = get_cline_authorization_header(token);
    let mut headers = Headers::new();
    headers.set("HTTP-Referer", "https://cline.bot");
    headers.set("X-Title", "Cline");
    headers.set("User-Agent", &format!("9Router/{APP_VERSION}"));
    headers.set("X-PLATFORM", node_platform());
    // ponytail: `process.version` asal tidak ada padanannya (lihat header modul).
    headers.set("X-PLATFORM-VERSION", "unknown");
    headers.set("X-CLIENT-TYPE", "9router");
    headers.set("X-CLIENT-VERSION", APP_VERSION);
    headers.set("X-CORE-VERSION", APP_VERSION);
    headers.set("X-IS-MULTIROOT", "false");
    if let Some(extra) = extra_headers {
        headers.assign(extra);
    }
    if !authorization.is_empty() {
        headers.set("Authorization", &authorization);
    }
    headers
}

pub fn module_name() -> &'static str {
    "open-sse/shared/clineAuth.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workos_jwt_gets_prefix() {
        assert_eq!(
            get_cline_access_token(Some("eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.sig")),
            "workos:eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.sig"
        );
        assert_eq!(get_cline_authorization_header(Some("  eyJa.bb  ")), "Bearer workos:eyJa.bb");
    }

    #[test]
    fn prefixed_and_apikey_pass_verbatim() {
        assert_eq!(get_cline_access_token(Some("workos:abc.def")), "workos:abc.def");
        assert_eq!(get_cline_access_token(Some("WORKOS:abc")), "WORKOS:abc");
        assert_eq!(get_cline_access_token(Some("clp_live123")), "clp_live123");
    }

    #[test]
    fn empty_and_missing_are_empty() {
        assert_eq!(get_cline_access_token(None), "");
        assert_eq!(get_cline_access_token(Some("   ")), "");
        assert_eq!(get_cline_authorization_header(None), "");
    }

    #[test]
    fn headers_carry_auth_and_extras() {
        let mut extra = Headers::new();
        extra.set("X-Extra", "1");
        extra.set("Authorization", "Bearer stale");
        let h = build_cline_headers(Some("tok"), Some(&extra));
        assert_eq!(h.get("Authorization"), Some("Bearer tok"));
        assert_eq!(h.get("X-Extra"), Some("1"));
        assert_eq!(h.get("X-Title"), Some("Cline"));
        // Tanpa token: Authorization dari extra dipertahankan (assign), bukan ditimpa.
        let h2 = build_cline_headers(None, Some(&extra));
        assert_eq!(h2.get("Authorization"), Some("Bearer stale"));
    }
}
