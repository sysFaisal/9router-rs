//! Port dari 9router `src/lib/auth/saml.js`.
//!
//! Bagian murni-deskriptif terporting penuh: format sertifikat X.509,
//! `isSamlConfigured`, `getSamlBaseUrl`, `pickSamlEmail`, `pickSamlDisplayName`,
//! `generateSamlMetadata` (template SP metadata sama seperti yang dihasilkan
//! `@node-saml/node-saml` untuk konfigurasi default kita).
//!
//! `buildSamlAuthorizeUrl` / `validateSamlResponse`: TODO terstruktur —
//! AuthnRequest XML + HTTP-Redirect binding (deflate+base64) dan validasi
//! signature assertion butuh XML parser + crypto yang belum ada di Fase 0.
//! Fungsi mengembalikan error eksplisit; handler start/acs menerjemahkannya
//! ke redirect error seperti path catch JS asalnya. Jangan dianggap SSO
//! berfungsi sampai fungsi ini terisi.

use serde_json::Value;

const DUMMY_FALLBACK_CERT: &str =
    "-----BEGIN CERTIFICATE-----\nMIIC...DUMMY...\n-----END CERTIFICATE-----";

fn trim_trailing_slashes(s: &str) -> String {
    s.trim_end_matches('/').to_string()
}

fn settings_str(settings: &Value, key: &str) -> String {
    settings
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// `formatX509Certificate(certStr)` — strip PEM header/footer dan semua
/// karakter di luar base64, lalu bungkus ulang per 64 karakter.
pub fn format_x509_certificate(cert_str: &str) -> String {
    if cert_str.is_empty() {
        return String::new();
    }
    // JS: .replace(/-----BEGIN CERTIFICATE-----/gi, "") — header di-strip
    // case-insensitively; isi base64 TIDAK diubah casing-nya (base64 peka case).
    // Strip per-baris kasar: baris yang (setelah trim & uppercase) sama dengan
    // marker dibuang; baris lain dipertahankan apa adanya lalu difilter.
    let mut stripped = String::with_capacity(cert_str.len());
    for line in cert_str.lines() {
        let t = line.trim();
        let u = t.to_uppercase();
        if u == "-----BEGIN CERTIFICATE-----" || u == "-----END CERTIFICATE-----" {
            continue;
        }
        stripped.push_str(line);
    }
    let cleaned: String = stripped
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '+' || *c == '/' || *c == '=')
        .collect();
    if cleaned.is_empty() {
        return String::new();
    }
    let mut lines = Vec::new();
    let mut i = 0;
    while i < cleaned.len() {
        let end = (i + 64).min(cleaned.len());
        lines.push(&cleaned[i..end]);
        i = end;
    }
    format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----",
        lines.join("\n")
    )
}

/// `isSamlConfigured(settings)`.
pub fn is_saml_configured(settings: &Value) -> bool {
    !settings_str(settings, "samlEntryPoint").is_empty()
        && !settings_str(settings, "samlCert").is_empty()
}

/// `getSamlBaseUrl(request, settings)` — baseUrl settings → BASE_URL env →
/// NEXT_PUBLIC_BASE_URL env → forwarded proto/host → origin URL.
/// ponytail: fallback terakhir di JS `http://localhost:20128`; port default project 9road adalah 20228
/// memakai 20228 (lihat PLAN.md: port aktif 20228).
pub fn get_saml_base_url(
    headers: &axum::http::HeaderMap,
    request_url: &str,
    settings: &Value,
) -> String {
    let configured = {
        let s = settings_str(settings, "baseUrl");
        if !s.trim().is_empty() {
            s.trim().to_string()
        } else if let Ok(v) = std::env::var("BASE_URL") {
            if !v.trim().is_empty() {
                v
            } else {
                std::env::var("NEXT_PUBLIC_BASE_URL").unwrap_or_default()
            }
        } else {
            std::env::var("NEXT_PUBLIC_BASE_URL").unwrap_or_default()
        }
    };
    if !configured.trim().is_empty() {
        return trim_trailing_slashes(configured.trim());
    }
    let forwarded_proto = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let forwarded_host = headers
        .get("x-forwarded-host")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let host = if !forwarded_host.is_empty() {
        forwarded_host.to_string()
    } else {
        headers
            .get("host")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string()
    };
    if !host.is_empty() {
        let protocol = if !forwarded_proto.is_empty() {
            forwarded_proto.trim_end_matches(':')
        } else if let Some((proto, _)) = request_url.split_once("://") {
            proto
        } else {
            "http"
        };
        return format!("{protocol}://{host}").trim_end_matches('/').to_string();
    }
    if let Some((proto, rest)) = request_url.split_once("://") {
        let authority = rest.split('/').next().unwrap_or("");
        if !authority.is_empty() {
            return format!("{proto}://{authority}").trim_end_matches('/').to_string();
        }
    }
    "http://localhost:20228".to_string()
}

/// Konfigurasi instance SAML (port dari opsi `new SAML({...})` JS).
/// Certificate yang dipakai di sini diformat ulang seperti JS
/// (`formatX509Certificate` dengan dummy fallback bila kosong).
#[derive(Debug, Clone)]
pub struct SamlInstanceConfig {
    pub entry_point: String,
    pub issuer: String,
    pub cert_pem: String,
    pub callback_url: String,
    pub accepted_clock_skew_ms: i64,
    pub want_assertions_signed: bool,
    pub validate_in_response_to: &'static str,
    pub request_id_expiration_ms: i64,
}

/// `createSamlInstance(settings, origin)` — mengembalikan config (pengganti
/// objek SAML JS) supaya pemanggil di Rust bisa membaca entryPoint/issuer/cert.
pub fn create_saml_instance(settings: &Value, origin: &str) -> SamlInstanceConfig {
    let formatted = format_x509_certificate(&settings_str(settings, "samlCert"));
    let cert = if formatted.is_empty() {
        DUMMY_FALLBACK_CERT.to_string()
    } else {
        formatted
    };
    SamlInstanceConfig {
        entry_point: {
            let v = settings_str(settings, "samlEntryPoint");
            if v.is_empty() {
                "https://example.com/sso".to_string()
            } else {
                v
            }
        },
        issuer: {
            let v = settings_str(settings, "samlIssuer");
            if v.is_empty() {
                "urn:9router:sp".to_string()
            } else {
                v
            }
        },
        cert_pem: cert,
        callback_url: format!("{}/api/auth/saml/acs", trim_trailing_slashes(origin)),
        accepted_clock_skew_ms: 60000,
        want_assertions_signed: true,
        validate_in_response_to: "never",
        request_id_expiration_ms: 28800000, // 8 hours
    }
}

/// `buildSamlAuthorizeUrl(request, settings)` — TODO: generate AuthnRequest
/// XML + HTTP-Redirect binding. Mengembalikan error eksplisit sampai terisi.
pub async fn build_saml_authorize_url(
    _headers: &axum::http::HeaderMap,
    _request_url: &str,
    _settings: &Value,
) -> Result<(String, String), String> {
    Err("SAML AuthnRequest generation is not implemented yet (Fase 1B follow-up)".to_string())
}

/// `validateSamlResponse(request, body, expectedRequestId, settings)` — TODO:
/// validasi signature + InResponseTo replay protection belum terporting.
pub async fn validate_saml_response(
    _headers: &axum::http::HeaderMap,
    _request_url: &str,
    _saml_response: &str,
    _expected_request_id: &str,
    _settings: &Value,
) -> Result<Value, String> {
    Err("SAML response validation is not implemented yet (Fase 1B follow-up)".to_string())
}

/// `generateSamlMetadata(origin, settings)` — SP metadata XML mengikuti
/// template `@node-saml/node-saml` untuk konfigurasi kita (entityID = issuer,
/// ACS URL = `{origin}/api/auth/saml/acs`, binding HTTP-POST, signed
/// AuthnRequests/AuthnResponses bila wantAssertionsSigned).
pub fn generate_saml_metadata(origin: &str, settings: &Value) -> String {
    let cfg = create_saml_instance(settings, origin);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<md:EntityDescriptor xmlns:md="urn:oasis:names:tc:SAML:2.0:metadata" entityID="{issuer}">
  <md:SPSSODescriptor protocolSupportEnumeration="urn:oasis:names:tc:SAML:2.0:protocol" AuthnRequestsSigned="{want_signed}">
    <md:NameIDFormat>urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress</md:NameIDFormat>
    <md:SingleLogoutService Binding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-Redirect" Location="{origin}/api/auth/saml/acs"/>
    <md:AssertionConsumerService Binding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST" Location="{acs}" index="0" isDefault="true"/>
  </md:SPSSODescriptor>
</md:EntityDescriptor>"#,
        issuer = cfg.issuer,
        want_signed = cfg.want_assertions_signed,
        origin = trim_trailing_slashes(origin),
        acs = cfg.callback_url,
    )
}

fn profile_string(profile: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        match profile.get(*key) {
            Some(Value::String(s)) if !s.is_empty() => return Some(s.clone()),
            Some(Value::Array(arr)) => {
                if let Some(Value::String(s)) = arr.first() {
                    if !s.is_empty() {
                        return Some(s.clone());
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// `pickSamlEmail(profile, settings)`.
pub fn pick_saml_email(profile: &Value, settings: &Value) -> String {
    let custom = settings_str(settings, "samlAttributeEmail");
    if !custom.is_empty() {
        if let Some(v) = profile_string(profile, &[&custom]) {
            return v;
        }
    }
    const EMAIL_KEYS: &[&str] = &[
        "email",
        "emailAddress",
        "mail",
        "nameID",
        "nameId",
        "upn",
        "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/emailaddress",
        "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/nameidentifier",
        "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/upn",
    ];
    if let Some(v) = profile_string(profile, EMAIL_KEYS) {
        return v;
    }
    if let Some(attrs) = profile.get("attributes") {
        if let Some(v) = profile_string(attrs, EMAIL_KEYS) {
            return v;
        }
    }
    String::new()
}

/// `pickSamlDisplayName(profile, settings)`.
pub fn pick_saml_display_name(profile: &Value, settings: &Value) -> String {
    let custom = settings_str(settings, "samlAttributeName");
    if !custom.is_empty() {
        if let Some(v) = profile_string(profile, &[&custom]) {
            return v;
        }
    }
    const NAME_KEYS: &[&str] = &[
        "displayName",
        "name",
        "cn",
        "commonName",
        "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/name",
        "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/givenname",
    ];
    if let Some(v) = profile_string(profile, NAME_KEYS) {
        return v;
    }
    let given = profile
        .get("givenName")
        .and_then(Value::as_str)
        .unwrap_or("");
    let surname = profile
        .get("sn")
        .and_then(Value::as_str)
        .or_else(|| profile.get("surname").and_then(Value::as_str))
        .unwrap_or("");
    let combined = format!("{given} {surname}").trim().to_string();
    if !combined.is_empty() {
        return combined;
    }
    pick_saml_email(profile, settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cert_format_and_picks() {
        // Cert acak dengan header/footer + whitespace
        let raw = "-----BEGIN CERTIFICATE-----\nQUJD REVG\nR0hJ\n-----END CERTIFICATE-----";
        let out = format_x509_certificate(raw);
        // JS: strip header/footer (case-insensitive) lalu filter
        // [^A-Za-z0-9+/=] → "QUJDREVGR0hJ" utuh dalam satu baris.
        assert!(out.starts_with("-----BEGIN CERTIFICATE-----\nQUJDREVGR0hJ"), "got: {out:?}");
        assert!(out.ends_with("-----END CERTIFICATE-----"));
        assert_eq!(format_x509_certificate(""), "");
        assert_eq!(format_x509_certificate("   "), "");

        let settings = json!({ "samlAttributeEmail": "mail", "samlAttributeName": "displayName" });
        let profile = json!({ "mail": "x@y.z", "displayName": "X Y" });
        assert_eq!(pick_saml_email(&profile, &settings), "x@y.z");
        assert_eq!(pick_saml_display_name(&profile, &settings), "X Y");

        let profile2 = json!({ "givenName": "Jane", "sn": "Doe" });
        assert_eq!(pick_saml_display_name(&profile2, &json!({})), "Jane Doe");
        let profile3 = json!({ "attributes": { "email": "attr@e.mail" } });
        assert_eq!(pick_saml_email(&profile3, &json!({})), "attr@e.mail");
        assert_eq!(pick_saml_email(&json!({}), &json!({})), "");
    }

    #[test]
    fn config_and_metadata() {
        let settings = json!({
            "samlEntryPoint": "https://idp.example.com/sso",
            "samlIssuer": "urn:9router:sp",
            "samlCert": "QUJD",
        });
        assert!(is_saml_configured(&settings));
        assert!(!is_saml_configured(&json!({ "samlCert": "QUJD" })));

        let cfg = create_saml_instance(&settings, "http://localhost:20228/");
        assert_eq!(cfg.entry_point, "https://idp.example.com/sso");
        assert_eq!(cfg.callback_url, "http://localhost:20228/api/auth/saml/acs");
        assert_eq!(cfg.accepted_clock_skew_ms, 60000);
        assert!(cfg.want_assertions_signed);

        let md = generate_saml_metadata("http://localhost:20228", &settings);
        assert!(md.contains("urn:9router:sp"));
        assert!(md.contains("http://localhost:20228/api/auth/saml/acs"));
        assert!(md.contains("AssertionConsumerService"));
    }
}
