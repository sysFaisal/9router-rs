//! Port dari 9router `open-sse/utils/dpop.js` — RFC 9449 DPoP proofs untuk
//! OAuth token endpoint yang mengikat refresh token ke device key.
//!
//! Implementasi penuh ES256 (`p256`/`ecdsa` sudah ada di Cargo.toml):
//! - `generateDpopKey`: kunci P-256 baru, JWK privat `{kty,crv,x,y,d}`.
//! - `signDpopProof`: header `{typ:"dpop+jwt", alg:"ES256", jwk:publik}`,
//!   claims `{jti, htm:"POST", htu:origin+pathname, iat, nonce?}`,
//!   signature ES256 R||S base64url. Kunci privat tidak pernah masuk
//!   header/log/error.
//! - ZZZ: google-ai-plan lokal (`sign_dpop_proof_local`) adalah wrapper
//!   atas fungsi ini.

#![allow(dead_code)]

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde_json::Value as JsonValue;
use sha2::{Digest, Sha256};

/// `isDpopPrivateJwk(jwk)` asal: `kty EC` + `crv P-256` + `x`/`y`/`d` string.
/// Murni validasi shape — tidak memeriksa isi koordinat dan tidak pernah
/// me-log isi JWK. Nilai bukan object/single-member juga ditolak persis asal.
pub fn is_dpop_private_jwk(jwk: Option<&JsonValue>) -> bool {
    let Some(jwk) = jwk else { return false };
    jwk.get("kty").and_then(JsonValue::as_str) == Some("EC")
        && jwk.get("crv").and_then(JsonValue::as_str) == Some("P-256")
        && jwk.get("x").map(JsonValue::is_string).unwrap_or(false)
        && jwk.get("y").map(JsonValue::is_string).unwrap_or(false)
        && jwk.get("d").map(JsonValue::is_string).unwrap_or(false)
}

/// `sha256Base64Url(text)` asal: SHA-256 atas UTF-8, base64url tanpa padding
/// (sama dengan `Buffer.toString("base64url")`).
pub fn sha256_base64_url(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

/// `randomJti()` asal: 24 byte acak base64url. Kegagalan RNG tidak pernah
/// boleh menghasilkan jti lemah diam-diam: kembalikan string kosong agar
/// pemanggil gagal (jti kosong selalu di-reject server; module Google AI Plan
/// saat ini tetap fail-closed karena `signDpopProof` sendiri yang menolak).
fn random_bytes24() -> Vec<u8> {
    let mut buf = [0u8; 24];
    match getrandom::fill(&mut buf) {
        Ok(()) => buf.to_vec(),
        Err(_) => Vec::new(),
    }
}

pub fn random_jti() -> String {
    let bytes = random_bytes24();
    if bytes.is_empty() {
        return String::new();
    }
    URL_SAFE_NO_PAD.encode(bytes)
}

struct GetRandomRng;
impl rand_core::RngCore for GetRandomRng {
    fn next_u32(&mut self) -> u32 {
        let mut b = [0u8; 4];
        let _ = self.fill_bytes(&mut b);
        u32::from_le_bytes(b)
    }
    fn next_u64(&mut self) -> u64 {
        let mut b = [0u8; 8];
        let _ = self.fill_bytes(&mut b);
        u64::from_le_bytes(b)
    }
    fn fill_bytes(&mut self, dest: &mut [u8]) {
        let _ = getrandom::fill(dest);
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand_core::Error> {
        getrandom::fill(dest).map_err(|_| rand_core::Error::new(std::io::Error::new(std::io::ErrorKind::Other, "getrandom failed")))
    }
}
impl rand_core::CryptoRng for GetRandomRng {}

fn b64url(data: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(data)
}

/// `generateDpopKey()` asal: kunci ES256 baru sebagai JWK privat.
pub fn generate_dpop_key() -> Result<JsonValue, String> {
    use ecdsa::signature::Keypair;
    let signing = p256::ecdsa::SigningKey::random(&mut GetRandomRng);
    let enc = signing.verifying_key().to_encoded_point(false);
    let x = enc.x().ok_or_else(|| "DPoP: bad P-256 point".to_string())?;
    let y = enc.y().ok_or_else(|| "DPoP: bad P-256 point".to_string())?;
    Ok(serde_json::json!({
        "kty": "EC", "crv": "P-256",
        "x": b64url(x.as_slice()), "y": b64url(y.as_slice()),
        "d": b64url(signing.to_bytes().as_slice()),
    }))
}

/// Normalisasi `htu`: origin+pathname (idempoten untuk URL yang sudah
/// dinormalisasi pemanggil, mis. google-ai-plan exchange memakai [`dpop_htu`]).
fn normalize_htu(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(u) => {
            let origin = u.origin().ascii_serialization();
            if origin == "null" { url.to_string() } else { format!("{origin}{}", u.path()) }
        }
        Err(_) => url.to_string(),
    }
}

/// `signDpopProof({key, url, jti, iat, nonce})` asal: ES256 RFC 9449.
///
/// ponytail: deviasi dari `sign_dpop_proof_local` lama hanya pada
/// normalisasi `htu` (lokal mengasumsikan URL sudah ternormalisasi;
/// pemanggil lama seperti googleAiPlanAuth/cursorSession meneruskan
/// tokenUrl mentah, jadi normalisasi dilakukan di sini dan idempoten).
pub fn sign_dpop_proof(
    key: Option<&JsonValue>,
    url: &str,
    jti: &str,
    iat: i64,
    nonce: Option<&str>,
) -> Result<String, String> {
    use ecdsa::signature::Signer as _;
    let key = key.ok_or_else(|| "DPoP: private JWK required".to_string())?;
    if !is_dpop_private_jwk(Some(key)) {
        return Err("DPoP: invalid private JWK".to_string());
    }
    if jti.is_empty() {
        return Err("DPoP: jti required".to_string());
    }
    let dec = |k: &str| -> Result<Vec<u8>, String> {
        let s = key.get(k).and_then(JsonValue::as_str).unwrap_or("");
        URL_SAFE_NO_PAD
            .decode(s)
            .map_err(|_| format!("DPoP: bad JWK field {k}"))
    };
    let d_bytes = dec("d")?;
    let signing = p256::ecdsa::SigningKey::from_slice(&d_bytes)
        .map_err(|e| format!("DPoP: bad P-256 scalar: {e}"))?;
    let header = serde_json::json!({
        "typ": "dpop+jwt", "alg": "ES256",
        "jwk": { "kty": "EC", "crv": "P-256", "x": key["x"].clone(), "y": key["y"].clone() },
    });
    let mut claims = serde_json::json!({
        "jti": jti, "htm": "POST", "htu": normalize_htu(url), "iat": iat,
    });
    if let Some(n) = nonce.filter(|s| !s.is_empty()) {
        claims["nonce"] = serde_json::json!(n);
    }
    let input = format!(
        "{}.{}",
        b64url(header.to_string().as_bytes()),
        b64url(claims.to_string().as_bytes())
    );
    let sig: p256::ecdsa::Signature = signing.sign(input.as_bytes());
    Ok(format!("{input}.{}", b64url(sig.to_bytes().as_slice())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpop_proof_roundtrip() {
        let key = generate_dpop_key().unwrap();
        assert!(is_dpop_private_jwk(Some(&key)));
        let proof = sign_dpop_proof(Some(&key), "https://oauth2.googleapis.com/token?x=1", "jti-1", 1700000000, Some("n-1")).unwrap();
        let parts: Vec<&str> = proof.split('.').collect();
        assert_eq!(parts.len(), 3);
        let dec = |s: &str| URL_SAFE_NO_PAD.decode(s).unwrap();
        let header: JsonValue = serde_json::from_slice(&dec(parts[0])).unwrap();
        assert_eq!(header["typ"], "dpop+jwt");
        assert_eq!(header["alg"], "ES256");
        assert!(header["jwk"].get("d").is_none());
        let claims: JsonValue = serde_json::from_slice(&dec(parts[1])).unwrap();
        assert_eq!(claims["htu"], "https://oauth2.googleapis.com/token");
        assert_eq!(claims["jti"], "jti-1");
        assert_eq!(dec(parts[2]).len(), 64);
        // fail-closed tanpa key/JWK invalid
        assert!(sign_dpop_proof(None, "https://x/token", "j", 1, None).is_err());
        assert!(sign_dpop_proof(Some(&serde_json::json!({"kty":"RSA"})), "https://x/token", "j", 1, None).is_err());
        assert!(sign_dpop_proof(Some(&key), "https://x/token", "", 1, None).is_err());
    }
}

pub fn module_name() -> &'static str {
    "open-sse/utils/dpop.js"
}
