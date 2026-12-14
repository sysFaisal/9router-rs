//! Port dari 9router `open-sse/utils/dpop.js` (51 baris) — RFC 9449 DPoP
//! proofs untuk OAuth token endpoint yang mengikat refresh token ke device key.
//!
//! Batas DPoP (eksplisit, jangan mengarang):
//! - `sha256Base64Url` dan `randomJti` dip port penuh: `sha2` + `base64`
//!   (NO_PAD) sudah ada di Cargo.toml; `getrandom` untuk 24 byte acak.
//! - `isDpopPrivateJwk` dip port sebagai validasi shape JWK murni persis asal
//!   (`kty EC` + `crv P-256` + `x`/`y`/`d` string) — menerima `&JsonValue`.
//! - `generateDpopKey` tidak dip port: butuh WebCrypto `generateKey` (ES256).
//! - `signDpopProof` FAIL-CLOSED eksplisit: tidak ada crate signing ES256 di
//!   Cargo.toml (tidak ada `p256`/`ecdsa`/`ring`/`openssl`), dan dependency
//!   baru dilarang. Fungsi ini selalu mengembalikan error actionable,
//!   TIDAK PERNAH signature palsu — titik yang butuh proof (code exchange /
//!   refresh di `googleAiPlanAuth`) dengan demikian gagal dengan jelas.
//!   Upgrade path: tambah crate P-256 signing, lalu implementasikan header
//!   `{typ:JWK publik saja}`, claims `{jti, htm:"POST", htu:origin+pathname,
//!   iat, nonce?}` dan tanda tangan ES256 R||S persis asal.
//! - Kunci privat (`d`) tidak pernah masuk log/error/tracing.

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

/// Pesan error fail-closed `signDpopProof`. Tidak memuat key material atau
/// nilai claim; cukup actionable bagi koordinator/operator.
pub const SIGN_DPOP_PROOF_UNAVAILABLE: &str =
    "DPoP ES256 signing unavailable: no P-256 signing crate in Cargo.toml (dependency baru dilarang); \
     google-ai-plan token exchange/refresh membutuhkan crate signing ES256 — lihat header modul open-sse/utils/dpop.rs";

/// `signDpopProof({key, url, jti, iat, nonce})` asal — FAIL-CLOSED di port ini.
///
/// ponytail: selalu Err([`SIGN_DPOP_PROOF_UNAVAILABLE`]). Tidak ada signature
/// palsu/hampa yang dikembalikan. Upgrade path: implementasikan ES256 persis
/// asal setelah crate signing ditambahkan oleh koordinator.
pub fn sign_dpop_proof(
    _key: Option<&JsonValue>,
    _url: &str,
    _jti: &str,
    _iat: i64,
    _nonce: Option<&str>,
) -> Result<String, String> {
    Err(SIGN_DPOP_PROOF_UNAVAILABLE.to_string())
}

pub fn module_name() -> &'static str {
    "open-sse/utils/dpop.js"
}
