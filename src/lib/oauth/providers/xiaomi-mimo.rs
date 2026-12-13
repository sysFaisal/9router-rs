//! port dari 9router src/lib/oauth/providers/xiaomi-mimo.js
//!
//! Xiaomi MiMo OAuth: alur ECDH X25519 + AES-256-GCM terenkripsi pada
//! callback (BUKAN OAuth2 standar). Cabang kripto yang TIDAK diport di sini:
//! - `generateKeyPair` / `decryptCallback` butuh X25519 DH + AES-GCM yang
//!   tidak tersedia sebagai crate di workspace ini (Cargo.toml di luar
//!   scope worker; reqwest-rustls tidak membawa primitif itu). Kedua fungsi
//!   membalas Err eksplisit sampai crate kripto tersedia — bukan stub diam.
//! - `buildAuthorizeUrl` / `getKeyName` diport penuh (murni string/hash).

#![allow(non_snake_case)]

use ::anyhow::Result;

fn s_field(v: &serde_json::Value, k: &str) -> String { v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string() }
fn opt_s(v: &serde_json::Value, k: &str) -> Option<String> { let s = v.get(k).and_then(|x| x.as_str())?; if s.trim().is_empty() { None } else { Some(s.to_string()) } }
fn n_field(v: &serde_json::Value, k: &str) -> Option<i64> { v.get(k).and_then(|x| x.as_i64()) }
fn clone_or_null(v: &serde_json::Value, k: &str) -> serde_json::Value { v.get(k).cloned().unwrap_or(serde_json::Value::Null) }
async fn fetch_json_text(resp: reqwest::Response) -> (bool, u16, serde_json::Value, String) {
    let ok = resp.status().is_success(); let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();
    let json = serde_json::from_str::<serde_json::Value>(&text).unwrap_or(serde_json::Value::Null);
    (ok, status, json, text)
}

use crate::oauth::constants::oauth::xiaomi_mimo_config;
use crate::oauth::services::http::encode_query;
use crate::oauth::utils::pkce::sha256;

/// flowType efektif: callback terenkripsi, tanpa PKCE standar.
pub const FLOW_TYPE: &str = "authorization_code";

const ERR_CRYPTO_UNAVAILABLE: &str = "xiaomi-mimo: X25519 + AES-256-GCM belum terport (crate kripto tidak tersedia di workspace); tambahkan x25519-dalek + aes-gcm lalu aktifkan generate_key_pair/decrypt_callback";

/// generateKeyPair() — Err eksplisit (lihat doc module).
pub fn generate_key_pair() -> Result<serde_json::Value> {
    anyhow::bail!("{}", ERR_CRYPTO_UNAVAILABLE)
}

/// decryptCallback(privateKeyDer, encryptedB64) — Err eksplisit (lihat doc module).
pub fn decrypt_callback(_private_key_der: &[u8], _encrypted_b64: &str) -> Result<serde_json::Value> {
    anyhow::bail!("{}", ERR_CRYPTO_UNAVAILABLE)
}

/// buildAuthorizeUrl(publicKey, redirectUri, keyName)
pub fn build_authorize_url(public_key: &str, redirect_uri: &str, key_name: Option<&str>) -> String {
    let cfg = xiaomi_mimo_config();
    let platform_url = if cfg.authorizeUrl.is_empty() { "https://platform.xiaomimimo.com".to_string() } else { cfg.authorizeUrl.trim_end_matches('/').to_string() };
    let kn = if cfg.platform.is_empty() { "mimocode".to_string() } else { cfg.platform.clone() };
    let mut params: Vec<(&str, String)> = vec![
        ("pk", public_key.to_string()),
        ("redirect_uri", redirect_uri.to_string()),
        ("kn", kn),
    ];
    if let Some(k) = key_name { params.push(("key_name", k.to_string())); }
    format!("{}/authorize?{}", platform_url, encode_query(&params))
}

/// buildAuthUrl(config, redirectUri, state) — bentuk registry: state diabaikan,
/// pk kosong sampai generateKeyPair tersedia (lihat doc module).
pub fn build_auth_url(_cfg: &crate::oauth::constants::oauth::OAuthConfig, redirect_uri: &str, _state: &str) -> String {
    build_authorize_url("", redirect_uri, None)
}

/// getKeyName() — nama kunci stabil per mesin (hash 8 hex pertama).
pub fn get_key_name() -> String {
    let host = std::env::var("COMPUTERNAME").ok().filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("HOSTNAME").ok().filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| "unknown".to_string());
    let os = std::env::consts::OS;
    let digest = sha256(format!("{}-{}", os, host).as_bytes());
    let hex: String = digest.iter().map(|b| format!("{:02x}", b)).collect();
    format!("9router-xmd-{}", &hex[..8])
}

/// config provider (XIAOMI_MIMO_CONFIG).
pub fn config() -> crate::oauth::constants::oauth::OAuthConfig { xiaomi_mimo_config() }

/// exchangeToken — Err eksplisit sampai kripto tersedia (lihat doc module).
pub async fn exchange_token(_code: &str, _redirect_uri: &str) -> Result<serde_json::Value> {
    anyhow::bail!("{}", ERR_CRYPTO_UNAVAILABLE)
}

/// mapTokens(tokens) — asal file ini tidak mendefinisikan mapTokens registry;
/// bentuk di bawah menampung hasil decryptCallback ({uid, sk, url}).
pub fn map_tokens(tokens: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "accessToken": clone_or_null(tokens, "sk"),
        "refreshToken": serde_json::Value::Null,
        "providerSpecificData": {
            "authMethod": "oauth",
            "uid": clone_or_null(tokens, "uid"),
            "baseUrl": clone_or_null(tokens, "url"),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorize_url_and_key_name() {
        let u = build_authorize_url("PKB64", "http://localhost:1/", Some("name1"));
        assert!(u.starts_with("https://platform.xiaomimimo.com/authorize?"), "{u}");
        assert!(u.contains("pk=PKB64"), "{u}");
        assert!(u.contains("key_name=name1"), "{u}");
        let k = get_key_name();
        assert!(k.starts_with("9router-xmd-"), "{k}");
        assert_eq!(k.len(), "9router-xmd-".len() + 8);
    }
}
