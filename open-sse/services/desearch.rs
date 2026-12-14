//! Port 1:1 dari 9router `open-sse/services/desearch.js` (19 baris).
//!
//! Mapping nama: `probeDesearchApiKey -> probe_desearch_api_key`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - Parameter `fetcher = fetch` asal tidak dibawa: di Rust fetch dibaca
//!   lewat `reqwest` langsung (pola `tokenRefresh.rs`/`googleAiPlanAuth.rs`
//!   di repo ini); pemanggil yang butuh injeksi fetcher harus membungkus
//!   sendiri. Timeout 8s asal (`AbortSignal.timeout(8000)`) dipetakan ke
//!   timeout client reqwest; `redirect: "error"` dipetakan ke
//!   `Policy::none()` (redirect diperlakukan sebagai respons non-ok biasa,
//!   sama seperti `fetch` dengan `redirect:"error"` yang melempar — di sini
//!   status redirect jatuh ke cabang "Unable to verify ... (status)";
//!   beda kecil ini disengaja agar tidak ada panic/throw keluar).
//! - URL/method dibaca dari registry `crate::registry["desearch"].searchConfig`
//!   (sumber asal `../providers/registry/desearch.js`), bukan hardcode baru.
//! - Hasil dikembalikan sebagai `serde_json::Value` persis bentuk object asal
//!   `{valid, error}` (error `null` -> `Value::Null`).

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

/// `desearch.searchConfig` asal (registry desearch).
fn search_config() -> Option<(String, String)> {
    let def = crate::registry::by_id("desearch")?;
    let validate_url = def
        .jget(&["searchConfig", "validateUrl"])
        .and_then(|v| v.as_str())?
        .to_string();
    let method = def
        .jget(&["searchConfig", "method"])
        .and_then(|v| v.as_str())
        .unwrap_or("GET")
        .to_string();
    Some((validate_url, method))
}

/// `probeDesearchApiKey(apiKey, fetcher)` asal.
pub async fn probe_desearch_api_key(api_key: &str) -> JsonValue {
    let Some((validate_url, method)) = search_config() else {
        return json!({
            "valid": false,
            "error": "Unable to reach Desearch to verify API key",
        });
    };
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(8000))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    {
        Ok(c) => c,
        Err(_) => {
            return json!({
                "valid": false,
                "error": "Unable to reach Desearch to verify API key",
            })
        }
    };
    let request = match method.to_ascii_uppercase().as_str() {
        "POST" => client.post(&validate_url),
        _ => client.get(&validate_url),
    };
    match request.header("Authorization", api_key).send().await {
        Ok(response) => {
            if response.status().is_success() {
                json!({ "valid": true, "error": null })
            } else if response.status().as_u16() == 401 || response.status().as_u16() == 403 {
                json!({ "valid": false, "error": "Invalid API key" })
            } else {
                json!({
                    "valid": false,
                    "error": format!(
                        "Unable to verify API key (Desearch returned {})",
                        response.status().as_u16()
                    ),
                })
            }
        }
        Err(_) => json!({
            "valid": false,
            "error": "Unable to reach Desearch to verify API key",
        }),
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/desearch.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_search_config_present() {
        let (url, method) = search_config().expect("desearch registry");
        assert_eq!(url, "https://api.desearch.ai/desearch/balance");
        assert_eq!(method, "GET");
    }
}
