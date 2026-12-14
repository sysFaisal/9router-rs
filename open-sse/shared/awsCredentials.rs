//! Port subset dari 9router `open-sse/shared/awsCredentials.js` (309 baris).
//!
//! CAKUPAN (progress 1:1 terhadap yang FAKTA dipakai `executors/bedrock.js`
//! asal): `resolveAwsCredentials` (hanya mode `static`) dan `resolveRegion`.
//! Mode `profile`/SSO tidak diport di slice ini: asal memuat
//! `@aws-sdk/credential-providers` secara lazy (npm package JS, tidak ada
//! padanan crate Rust — dilarang dependency baru). Perilakunya di sini adalah
//! fail-closed dengan pesan yang sama arahnya (lihat
//! [`resolve_aws_credentials`]).
//!
//! ponytail: tambah mode profile bila resolver ini / crate kredensial AWS
//! tersedia di tree Rust; sampai saat itu koneksi profile ditolak dengan
//! pesan actionable, bukan diam-diam salah-sign.
//!
//! Mapping nama: `detectCredentialMode -> detect_credential_mode`,
//! `resolveRegion -> resolve_region`, `resolveAwsCredentials ->
//! resolve_aws_credentials`, `readStaticCredentials ->
//! read_static_credentials`, `present -> present`.
//!
//! Secret access key dan session token TIDAK pernah masuk log/tracing dari
//! modul ini (asal pun hanya log nama profil + expiry).

#![allow(dead_code)]

use serde_json::Value as JsonValue;

use crate::open_sse_config_aws_constants::{
    AWS_CREDENTIAL_MODE, AWS_CREDENTIAL_PROVIDERS_MODULE, BEDROCK,
};

/// `credentials.providerSpecificData || {}` (truthy JS: object).
fn psd(credentials: &JsonValue) -> &JsonValue {
    static NULL: JsonValue = JsonValue::Null;
    credentials
        .get("providerSpecificData")
        .filter(|v| v.is_object())
        .unwrap_or(&NULL)
}

/// String truthy JS dari `providerSpecificData[key]` (kosong = tidak ada).
fn psd_str<'a>(credentials: &'a JsonValue, key: &str) -> Option<&'a str> {
    psd(credentials)
        .get(key)
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
}

/// `typeof region === "string" && AWS_REGION_PATTERN.test(region)` —
/// padan manual pola `/^[a-z0-9][a-z0-9-]{0,30}$/` (tanpa crate regex).
pub fn region_is_valid(region: &str) -> bool {
    let bytes = region.as_bytes();
    if bytes.is_empty() || bytes.len() > 31 {
        return false;
    }
    (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

/// `typeof profile === "string" && AWS_PROFILE_PATTERN.test(profile)` —
/// padan manual `/^[\w@+.%: -]{1,64}$/` (`\w` = `[A-Za-z0-9_]`).
pub fn profile_is_valid(profile: &str) -> bool {
    let chars: Vec<char> = profile.chars().collect();
    if chars.is_empty() || chars.len() > 64 {
        return false;
    }
    chars.iter().all(|c| {
        c.is_ascii_alphanumeric() || matches!(c, '_' | '@' | '+' | '.' | '%' | ':' | ' ' | '-')
    })
}

/// `detectCredentialMode(credentials)`: profil bernama menang atas static.
pub fn detect_credential_mode(credentials: &JsonValue) -> &'static str {
    if psd_str(credentials, "profile").is_some() {
        AWS_CREDENTIAL_MODE.PROFILE
    } else {
        AWS_CREDENTIAL_MODE.STATIC
    }
}

/// `resolveRegion(credentials, env)`: providerSpecificData.region >
/// AWS_REGION > AWS_DEFAULT_REGION > default Bedrock; nilai divalidasi
/// karena masuk hostname. Env dibaca dari parameter (asal `process.env`)
/// agar test deterministik.
pub fn resolve_region(credentials: &JsonValue, env: &dyn Fn(&str) -> Option<String>) -> Result<String, String> {
    let candidates: [(Option<String>, &'static str); 4] = [
        (
            psd_str(credentials, "region").map(str::to_string),
            "providerSpecificData.region",
        ),
        (env("AWS_REGION"), "the AWS_REGION environment variable"),
        (
            env("AWS_DEFAULT_REGION"),
            "the AWS_DEFAULT_REGION environment variable",
        ),
        (
            Some(BEDROCK.default_region.to_string()),
            "the built-in default",
        ),
    ];
    let (raw_region, source) = candidates
        .into_iter()
        .find(|(value, _)| value.as_deref().is_some_and(|s| !s.is_empty()))
        .expect("built-in default always present");

    // Trim dulu: region hasil paste dengan spasi di ujung adalah typo
    // untuk diserap, bukan alasan gagal semua request (asal).
    let region = raw_region.as_deref().unwrap_or("").trim().to_string();

    if !region_is_valid(&region) {
        return Err(format!(
            "Invalid AWS region {} from {}. A region looks like \"us-east-1\": lowercase letters, digits and hyphens only. It is used to build the Bedrock hostname, so anything else is rejected rather than sent to an unintended host.",
            js_json_string_opt(raw_region.as_deref()),
            source
        ));
    }
    Ok(region)
}

/// `JSON.stringify(rawRegion)` untuk pesan error (nilai mentah, bukan yang
/// sudah di-trim — sama seperti asal).
fn js_json_string_opt(raw: Option<&str>) -> String {
    match raw {
        Some(s) => serde_json::to_string(s).unwrap_or_else(|_| "null".to_string()),
        None => "undefined".to_string(),
    }
}

/// Kredensial ter-resolve internal (`{accessKeyId, secretAccessKey,
/// sessionToken, expiration}` asal).
#[derive(Debug, Clone)]
pub struct ResolvedAwsSecret {
    pub access_key_id: String,
    pub secret_access_key: String,
    pub session_token: Option<String>,
    /// Epoch ms; `None` untuk static (asal `expiration: null`).
    pub expiration: Option<i64>,
}

/// `readStaticCredentials(credentials)` — port 1:1.
pub fn read_static_credentials(credentials: &JsonValue) -> Result<ResolvedAwsSecret, String> {
    let access_key_id = psd_str(credentials, "accessKeyId").map(str::to_string);
    let secret_access_key = credentials
        .get("apiKey")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let (access_key_id, secret_access_key) = match (access_key_id, secret_access_key) {
        (Some(a), Some(s)) => (a, s),
        _ => {
            return Err(
                "Bedrock static credentials are incomplete. Set the AWS secret access key as the provider API key and providerSpecificData.accessKeyId to the AWS access key id, or set providerSpecificData.profile to use a local AWS profile instead."
                    .to_string(),
            )
        }
    };

    // Kunci temporer ASIA… tanpa session token tidak berguna; tangkap di
    // sini agar berubah menjadi pesan yang bisa diperbaiki pengguna.
    let session_token = psd_str(credentials, "sessionToken").map(str::to_string);
    if access_key_id.starts_with("ASIA") && session_token.is_none() {
        return Err(
            "This looks like a temporary AWS access key (ASIA…) but no sessionToken was provided. Add providerSpecificData.sessionToken, or use providerSpecificData.profile so credentials are resolved and refreshed automatically."
                .to_string(),
        );
    }

    Ok(ResolvedAwsSecret {
        access_key_id,
        secret_access_key,
        session_token,
        expiration: None,
    })
}

/// `present(resolved, region, mode, expiresAt)` — bentuk publik hasil
/// resolve (tanpa field internal `expiration`).
#[derive(Debug, Clone)]
pub struct ResolvedAwsCredentials {
    pub access_key_id: String,
    pub secret_access_key: String,
    pub session_token: Option<String>,
    pub region: String,
    pub mode: &'static str,
    pub expires_at: Option<i64>,
}

fn present(
    resolved: &ResolvedAwsSecret,
    region: String,
    mode: &'static str,
    expires_at: Option<i64>,
) -> ResolvedAwsCredentials {
    ResolvedAwsCredentials {
        access_key_id: resolved.access_key_id.clone(),
        secret_access_key: resolved.secret_access_key.clone(),
        session_token: resolved.session_token.clone(),
        region,
        mode,
        expires_at,
    }
}

/// `resolveAwsCredentials(credentials, { log })` — subset static
/// (lihat header modul). Mode profile: divalidasi pola nama profilnya
/// persis asal, lalu fail-closed karena resolver SDK tidak tersedia.
pub fn resolve_aws_credentials(
    credentials: &JsonValue,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<ResolvedAwsCredentials, String> {
    let mode = detect_credential_mode(credentials);
    // Region per panggilan, tidak pernah di-cache (asal): dua koneksi pada
    // satu profil tidak boleh mewarisi region satu sama lain.
    let region = resolve_region(credentials, env)?;

    if mode == AWS_CREDENTIAL_MODE.STATIC {
        // Sengaja tanpa cache: tanpa I/O, cache hanya menyembunyikan
        // rotasi secret (alasan asal).
        let resolved = read_static_credentials(credentials)?;
        return Ok(present(&resolved, region, mode, None));
    }

    // Mode profile — ponytail fail-closed (lihat header modul).
    let profile = psd_str(credentials, "profile").unwrap_or("");
    if !profile_is_valid(profile) {
        return Err(format!(
            "Invalid AWS profile name {}. Use the profile's name as it appears in ~/.aws/config or ~/.aws/credentials: letters, digits, spaces and _ - @ + . % :, up to 64 characters.",
            js_json_string_opt(Some(profile))
        ));
    }
    Err(format!(
        "Bedrock profile mode needs the {} package, which is not available in this build. Install it, or switch this connection to static accessKeyId/secretAccessKey credentials.",
        AWS_CREDENTIAL_PROVIDERS_MODULE
    ))
}

pub fn module_name() -> &'static str {
    "open-sse/shared/awsCredentials.js"
}
