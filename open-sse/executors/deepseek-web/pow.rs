//! Port dari 9router `open-sse/executors/deepseek-web/pow.js` (34 baris).
//!
//! `requestDeepSeekPowChallenge -> request_deepseek_pow_challenge`.
//! `isSafeInt -> is_safe_int` (lokal persis asal).
//!
//! ponytail: `fetch` JS dipetakan ke `reqwest::Client` langsung (asal
//! memakai `fetch` global, bukan `proxyAwareFetch` — lihat header asal).
//! `options.signal` (AbortSignal) tidak dibawa (konvensi port: pemanggil
//! membatalkan lewat futurenya sendiri). `options.headers` adalah object
//! JS asal (`FAKE_HEADERS` pemanggil); dipetakan ke daftar pasangan header
//! terurut yang diteruskan apa adanya urutannya.
//!
//! Keamanan: `accessToken` hanya masuk header `Authorization` — tidak
//! pernah masuk log/tracing/error text. Pesan error persis asal:
//! `create_pow_challenge HTTP ${status}` dan `Invalid DeepSeek PoW challenge`.

#![allow(dead_code)]

use serde_json::Value as JsonValue;

/// `isSafeInt(value, {min, max})` asal: `Number.isSafeInteger(v) &&
/// v >= min && v <= max` — default min/max = ±MAX_SAFE_INTEGER.
fn is_safe_int(value: Option<&JsonValue>, min: i64, max: i64) -> bool {
    // JS `Number.isSafeInteger`: number integer dengan |v| <= 2^53-1.
    const MAX_SAFE: i64 = 9_007_199_254_740_991;
    let Some(v) = value else { return false };
    match v {
        JsonValue::Number(n) => {
            let Some(f) = n.as_f64() else { return false };
            // is_integer: tidak ada bagian pecahan (Number.isInteger pada f64
            // finite; NaN/Infinity bukan integer di JS).
            if !f.is_finite() || f.fract() != 0.0 {
                return false;
            }
            if f.abs() > MAX_SAFE as f64 {
                return false;
            }
            let iv = f as i64;
            iv >= min.max(-MAX_SAFE) && iv <= max.min(MAX_SAFE)
        }
        _ => false,
    }
}

/// Argumen `requestDeepSeekPowChallenge(options)` asal:
/// `{ headers, accessToken, targetPath, signal? }`.
#[derive(Debug, Clone)]
pub struct PowChallengeOptions {
    /// `options.headers` — object header asal (urutan sisip dipertahankan).
    pub headers: Vec<(String, String)>,
    /// `options.accessToken` — hanya untuk header Authorization.
    pub access_token: String,
    /// `options.targetPath`.
    pub target_path: String,
}

/// Hasil valid: `{ ...challenge, target_path }` asal — object challenge
/// dengan `target_path` kita yang menang (spread `{...challenge,
/// target_path}` di JS menimpa).
pub type PowChallenge = JsonValue;

/// `requestDeepSeekPowChallenge(options)` asal — minta challenge PoW
/// DeepSeekHashV1 untuk `targetPath`.
///
/// Error persis asal: `create_pow_challenge HTTP {status}` bila !ok;
/// `Invalid DeepSeek PoW challenge` bila kandidat gagal validasi.
/// kegagalan network/fetch diteruskan sebagai pesan error reqwest
/// (asal: promise reject dengan error fetch apa adanya).
pub async fn request_deepseek_pow_challenge(
    options: &PowChallengeOptions,
) -> Result<PowChallenge, String> {
    let client = reqwest::Client::new();
    let mut request = client
        .post("https://chat.deepseek.com/api/v0/chat/create_pow_challenge");
    for (k, v) in &options.headers {
        request = request.header(k.as_str(), v.as_str());
    }
    request = request
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {}", options.access_token));
    let body = serde_json::json!({ "target_path": options.target_path });
    let response = request
        .body(body.to_string())
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!(
            "create_pow_challenge HTTP {}",
            response.status().as_u16()
        ));
    }
    let json: JsonValue = response
        .json()
        .await
        .map_err(|e| e.to_string())
        .unwrap_or(JsonValue::Null);
    let challenge = json
        .get("data")
        .and_then(|d| d.get("biz_data"))
        .and_then(|b| b.get("challenge"))
        .or_else(|| {
            json.get("biz_data")
                .and_then(|b| b.get("challenge"))
        })
        .cloned();
    // candidate = { ...challenge, target_path: options.targetPath }
    let mut candidate = match challenge {
        Some(JsonValue::Object(map)) => JsonValue::Object(map),
        Some(other) => {
            // Spread non-object di JS menghasilkan {} + target_path; validasi
            // di bawah pasti gagal dengan pesan yang sama.
            let _ = other;
            JsonValue::Object(serde_json::Map::new())
        }
        None => JsonValue::Object(serde_json::Map::new()),
    };
    if let JsonValue::Object(map) = &mut candidate {
        map.insert(
            "target_path".to_string(),
            JsonValue::String(options.target_path.clone()),
        );
    }
    let valid = candidate.get("algorithm").is_some_and(|v| v.is_string())
        && candidate.get("challenge").is_some_and(|v| v.is_string())
        && candidate.get("salt").is_some_and(|v| v.is_string())
        && candidate.get("signature").is_some_and(|v| v.is_string())
        && is_safe_int(candidate.get("difficulty"), 1, i64::MAX)
        && is_safe_int(candidate.get("expire_at"), 0, i64::MAX)
        && candidate
            .get("target_path")
            .is_some_and(|v| v.is_string());
    if !valid {
        return Err("Invalid DeepSeek PoW challenge".to_string());
    }
    Ok(candidate)
}

pub fn module_name() -> &'static str {
    "open-sse/executors/deepseek-web/pow.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_int_bounds() {
        assert!(is_safe_int(Some(&serde_json::json!(3)), 1, i64::MAX));
        assert!(!is_safe_int(Some(&serde_json::json!(0)), 1, i64::MAX));
        assert!(!is_safe_int(Some(&serde_json::json!(1.5)), 1, i64::MAX));
        assert!(!is_safe_int(Some(&serde_json::json!("3")), 1, i64::MAX));
        assert!(!is_safe_int(None, 1, i64::MAX));
        assert!(is_safe_int(Some(&serde_json::json!(0)), 0, i64::MAX));
    }
}
