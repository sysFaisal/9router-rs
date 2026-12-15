//! port dari 9router src/lib/oauth/providers/xiaomi-mimo.js
//!
//! Xiaomi MiMo OAuth: alur ECDH X25519 + AES-256-GCM terenkripsi pada
//! callback (BUKAN OAuth2 standar).
//! - `generateKeyPair` / `decryptCallback` diport penuh per upstream
//!   (`xiaomi-mimo.js`): X25519 `StaticSecret`, SPKI/PKCS8 DER dengan prefix
//!   44/48 byte yang sama seperti Node, SHA256(shared) → AES-256-GCM.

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

// SPKI prefix untuk X25519 (44 byte total, raw key 32 byte di akhir) dan
// PKCS8 prefix (48 byte total) — sama persis dengan output Node crypto.
const SPKI_PREFIX: [u8; 12] = [0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x6e, 0x03, 0x21, 0x00];
const PKCS8_PREFIX: [u8; 16] = [
    0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x6e, 0x04, 0x22, 0x04, 0x20,
];

fn b64_std(data: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(data)
}

fn b64_std_decode(s: &str) -> Result<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(s.trim())
        .map_err(|e| anyhow::anyhow!("xiaomi-mimo: invalid base64 payload: {e}"))
}

/// generateKeyPair() — X25519 keypair per upstream: publicKey base64 SPKI,
/// privateKeyDer base64 PKCS8 (caller rute authorize menyimpan string ini).
pub fn generate_key_pair() -> Result<serde_json::Value> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|e| anyhow::anyhow!("xiaomi-mimo: getrandom failed: {e}"))?;
    let secret = x25519_dalek::StaticSecret::from(seed);
    let public = x25519_dalek::PublicKey::from(&secret);
    let mut spki = SPKI_PREFIX.to_vec();
    spki.extend_from_slice(public.as_bytes());
    let mut pkcs8 = PKCS8_PREFIX.to_vec();
    pkcs8.extend_from_slice(secret.to_bytes().as_ref());
    Ok(serde_json::json!({
        "publicKey": b64_std(&spki),
        "privateKeyDer": b64_std(&pkcs8),
    }))
}

fn private_key_bytes_from_der(private_key_der: &[u8]) -> Result<[u8; 32]> {
    // Accept raw 32-byte seed or full PKCS8 DER (44+ byte: prefix + seed at end).
    if private_key_der.len() == 32 {
        let mut seed = [0u8; 32];
        seed.copy_from_slice(private_key_der);
        return Ok(seed);
    }
    if private_key_der.len() >= 48 && private_key_der.starts_with(&PKCS8_PREFIX) {
        let mut seed = [0u8; 32];
        seed.copy_from_slice(&private_key_der[private_key_der.len() - 32..]);
        return Ok(seed);
    }
    // Terima juga string base64 PKCS8 (bentuk yang disimpan rute authorize).
    let decoded = b64_std_decode(&String::from_utf8_lossy(private_key_der))?;
    if decoded.len() >= 48 && decoded.starts_with(&PKCS8_PREFIX) {
        let mut seed = [0u8; 32];
        seed.copy_from_slice(&decoded[decoded.len() - 32..]);
        return Ok(seed);
    }
    anyhow::bail!("xiaomi-mimo: private key DER tidak dikenali (bukan PKCS8 X25519)");
}

/// decryptCallback(privateKeyDer, encryptedB64) — wire format upstream:
/// nonce(12) || ephemeralPub(32) || ciphertext || tag(16); key=SHA256(ECDH).
pub fn decrypt_callback(private_key_der: &[u8], encrypted_b64: &str) -> Result<serde_json::Value> {
    use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
    use aes_gcm::aead::{Aead, Payload};
    let raw = b64_std_decode(encrypted_b64)?;
    if raw.len() < 12 + 32 + 16 + 1 {
        anyhow::bail!("Encrypted payload too short: {} bytes", raw.len());
    }
    let (nonce_bytes, rest) = raw.split_at(12);
    let (ephemeral_pub, ciphertext_and_tag) = rest.split_at(32);
    let secret = x25519_dalek::StaticSecret::from(private_key_bytes_from_der(private_key_der)?);
    let ephemeral = x25519_dalek::PublicKey::from(*array_ref(ephemeral_pub));
    let shared = secret.diffie_hellman(&ephemeral);
    let derived = sha256(shared.as_bytes());
    let cipher = Aes256Gcm::new_from_slice(&derived)
        .map_err(|e| anyhow::anyhow!("xiaomi-mimo: AES key init failed: {e}"))?;
    let plain = cipher
        .decrypt(
            Nonce::from_slice(nonce_bytes),
            Payload { msg: ciphertext_and_tag, aad: b"" },
        )
        .map_err(|e| anyhow::anyhow!("xiaomi-mimo: AES-256-GCM decrypt failed: {e}"))?;
    let parsed: serde_json::Value = serde_json::from_slice(&plain)
        .map_err(|e| anyhow::anyhow!("xiaomi-mimo: decrypted payload is not JSON: {e}"))?;
    if !parsed.is_object() {
        anyhow::bail!("Decrypted payload is not a valid object");
    }
    let cfg = xiaomi_mimo_config();
    let url_val = clone_or_null(&parsed, "url");
    let url_val = if url_val.is_null() {
        if cfg.baseUrl.is_empty() {
            serde_json::json!("https://api.xiaomimimo.com/v1")
        } else {
            serde_json::json!(cfg.baseUrl.as_str())
        }
    } else {
        url_val
    };
    Ok(serde_json::json!({
        "uid": clone_or_null(&parsed, "uid"),
        "sk": clone_or_null(&parsed, "sk"),
        "url": url_val,
    }))
}

fn array_ref(b: &[u8]) -> &[u8; 32] {
    <&[u8; 32]>::try_from(b).expect("32-byte slice")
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

/// exchangeToken(code, redirectUri) — bentuk registry upstream memakai
/// decryptCallback atas parameter `u` dari callback. Di Rust panggilan ini
/// menerima `code` sebagai payload terenkripsi base64 (param `u`) dan
/// `redirect_uri` sebagai privateKeyDer base64 PKCS8 yang tersimpan sesi
/// (rute authorize); tanpa keduanya gagal eksplisit, bukan sukses palsu.
pub async fn exchange_token(code: &str, redirect_uri: &str) -> Result<serde_json::Value> {
    if code.trim().is_empty() || redirect_uri.trim().is_empty() {
        anyhow::bail!("xiaomi-mimo exchangeToken: butuh encrypted callback (u) + privateKeyDer sesi");
    }
    let decrypted = decrypt_callback(redirect_uri.as_bytes(), code)?;
    Ok(map_tokens(&decrypted))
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
    fn x25519_aes_round_trip() {
        use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
        use aes_gcm::aead::{Aead, Payload};
        use base64::Engine;
        // generateKeyPair shapes: SPKI 44 bytes, PKCS8 48 bytes.
        let kp = generate_key_pair().expect("keypair");
        let pub_b64 = kp["publicKey"].as_str().unwrap();
        let priv_b64 = kp["privateKeyDer"].as_str().unwrap();
        let spki = base64::engine::general_purpose::STANDARD.decode(pub_b64).unwrap();
        let pkcs8 = base64::engine::general_purpose::STANDARD.decode(priv_b64).unwrap();
        assert_eq!(spki.len(), 44);
        assert_eq!(pkcs8.len(), 48);
        assert_eq!(&spki[..12], &SPKI_PREFIX);
        assert_eq!(&pkcs8[..16], &PKCS8_PREFIX);

        // Encrypt like upstream platform: ephemeral X25519 + SHA256(ECDH) key.
        let mut eseed = [0u8; 32];
        getrandom::fill(&mut eseed).unwrap();
        let eph = x25519_dalek::StaticSecret::from(eseed);
        let recip_raw: [u8; 32] = spki[12..].try_into().unwrap();
        let recip = x25519_dalek::PublicKey::from(recip_raw);
        let shared = eph.diffie_hellman(&recip);
        let derived = sha256(shared.as_bytes());
        let nonce = [7u8; 12];
        let cipher = Aes256Gcm::new_from_slice(&derived).unwrap();
        let payload = serde_json::json!({"uid": "42", "sk": "secret-key", "url": "https://api.xiaomimimo.com/v1"});
        let ct = cipher
            .encrypt(Nonce::from_slice(&nonce), Payload { msg: payload.to_string().as_bytes(), aad: b"" })
            .unwrap();
        let mut wire = nonce.to_vec();
        wire.extend_from_slice(x25519_dalek::PublicKey::from(&eph).as_bytes());
        wire.extend_from_slice(&ct);
        let enc_b64 = base64::engine::general_purpose::STANDARD.encode(&wire);
        let out = decrypt_callback(priv_b64.as_bytes(), &enc_b64).expect("round-trip decrypt");
        assert_eq!(out["uid"], "42");
        assert_eq!(out["sk"], "secret-key");
        assert_eq!(out["url"], "https://api.xiaomimimo.com/v1");
        // Tampered ciphertext must fail (GCM tag).
        let mut bad = wire.clone();
        let last = bad.len() - 1;
        bad[last] ^= 0xFF;
        assert!(decrypt_callback(priv_b64.as_bytes(), &base64::engine::general_purpose::STANDARD.encode(&bad)).is_err());
        assert!(decrypt_callback(priv_b64.as_bytes(), "AAAA").is_err());
    }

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
