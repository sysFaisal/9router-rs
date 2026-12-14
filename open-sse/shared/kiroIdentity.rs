//! Port 1:1 dari 9router `open-sse/shared/kiroIdentity.js` (41 baris).
//!
//! Mapping nama: `buildKiroIdentityHeaders -> build_kiro_identity_headers`.
//!
//! Konstanta versi (`KIRO_IDE_VERSION` dst.) asal diimpor dari
//! `config/kiroClient.js`; di tree Rust file itu masih stub, jadi nilainya
//! di-hardcode di sini persis sama (1.4.154 / 1.0.0 / windows / 10.0.26200 /
//! 22.21.1; streaming => api `codewhispererstreaming` metrics `E`, runtime =>
//! `codewhispererruntime` metrics `N,E`) — sama seperti yang sudah dilakukan
//! `src/lib/oauth/providerHelpers.rs::build_kiro_identity_headers`.
//! ponytail: bila `config/kiroClient.rs` terport, pindahkan konstanta ke sana
//! dan impor dari sana (satu sumber kebenaran); sampai saat itu duplikasi nilai
//! ini disengaja agar port tetap kompilasi tanpa edit file di luar scope.
//!
//! DUPLIKASI (dilaporkan, tidak dihapus): implementasi ekuivalen parsial sudah
//! ada di `src/lib/oauth/providerHelpers.rs::build_kiro_identity_headers(seed)`
//! — bedanya ia selalu memakai client `runtime`, tidak menerima credentials
//! object, dan seed dipilih pemanggil. Fungsi di sini adalah padanan 1:1 asal
//! (seed chain + pilihan client). Koordinator: konsolidasi pemanggil ke sini
//! bila diinginkan; providerHelpers tetap dibiarkan.

#![allow(dead_code)]

use std::collections::HashMap;

use serde_json::Value as JsonValue;
use sha2::{Digest, Sha256};

// Nilai dari `open-sse/config/kiroClient.js` asal (lihat header modul).
const KIRO_IDE_VERSION: &str = "1.4.154";
const KIRO_SDK_VERSION: &str = "1.0.0";
const KIRO_AGENT_OS: &str = "windows";
const KIRO_AGENT_OS_VERSION: &str = "10.0.26200";
const KIRO_NODE_VERSION: &str = "22.21.1";

/// `KIRO_SDK_CLIENTS[client]` asal; client tak dikenal jatuh ke `runtime`.
fn sdk_client(client: &str) -> (&'static str, &'static str) {
    match client {
        "streaming" => ("codewhispererstreaming", "E"),
        _ => ("codewhispererruntime", "N,E"),
    }
}

/// String truthy JS dari field (kosong/absen/non-string = tidak ada).
fn cred_str<'a>(credentials: &'a JsonValue, key: &str) -> Option<&'a str> {
    credentials
        .get(key)
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
}

/// The User-Agent pair the Kiro IDE sends, shared by every Kiro / Amazon Q call so
/// no caller can fall below Kiro's client-version gate on its own (#5613).
///
/// The machine id is a sha256 of the account's most stable identifier: a rotating
/// access token keeps the same id, and no raw credential reaches the header.
///
/// - `credentials`: { accessToken, refreshToken, apiKey, providerSpecificData }
/// - `client`: "streaming" | "runtime" (default asal: "runtime"; None = default,
///   nilai tak dikenal juga jatuh ke runtime sama seperti map lookup JS)
pub fn build_kiro_identity_headers(
    credentials: Option<&JsonValue>,
    client: Option<&str>,
) -> HashMap<String, String> {
    let credentials = credentials.cloned().unwrap_or(JsonValue::Null);
    let seed = credentials
        .get("providerSpecificData")
        .and_then(|psd| psd.get("clientId"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| cred_str(&credentials, "refreshToken"))
        .or_else(|| {
            credentials
                .get("providerSpecificData")
                .and_then(|psd| psd.get("profileArn"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
        })
        .or_else(|| cred_str(&credentials, "apiKey"))
        .or_else(|| cred_str(&credentials, "accessToken"))
        .unwrap_or("kiro-anonymous");
    let machine_id = hex(&Sha256::digest(seed.as_bytes()));
    let (api, metrics) = sdk_client(client.unwrap_or("runtime"));
    let identity = format!("KiroIDE-{KIRO_IDE_VERSION}-{machine_id}");

    HashMap::from([
        (
            "User-Agent".to_string(),
            format!(
                "aws-sdk-js/{KIRO_SDK_VERSION} ua/2.1 os/{KIRO_AGENT_OS}#{KIRO_AGENT_OS_VERSION} lang/js md/nodejs#{KIRO_NODE_VERSION} api/{api}#{KIRO_SDK_VERSION} m/{metrics} {identity}"
            ),
        ),
        (
            "x-amz-user-agent".to_string(),
            format!("aws-sdk-js/{KIRO_SDK_VERSION} {identity}"),
        ),
    ])
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn module_name() -> &'static str {
    "open-sse/shared/kiroIdentity.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn seed_chain_and_clients() {
        // clientId menang atas semua field lain.
        let creds = json!({
            "providerSpecificData": {"clientId": "cid", "profileArn": "arn"},
            "refreshToken": "rt", "apiKey": "ak", "accessToken": "at"
        });
        let h = build_kiro_identity_headers(Some(&creds), None);
        let cid = hex(&Sha256::digest(b"cid"));
        assert_eq!(
            h["User-Agent"],
            format!("aws-sdk-js/1.0.0 ua/2.1 os/windows#10.0.26200 lang/js md/nodejs#22.21.1 api/codewhispererruntime#1.0.0 m/N,E KiroIDE-1.4.154-{cid}")
        );
        assert_eq!(h["x-amz-user-agent"], format!("aws-sdk-js/1.0.0 KiroIDE-1.4.154-{cid}"));

        let hs = build_kiro_identity_headers(Some(&creds), Some("streaming"));
        assert!(hs["User-Agent"].contains("api/codewhispererstreaming#1.0.0 m/E "));
        // Client tak dikenal -> runtime (map fallback JS).
        let hx = build_kiro_identity_headers(Some(&creds), Some("bogus"));
        assert_eq!(hx["User-Agent"], h["User-Agent"]);
    }

    #[test]
    fn anonymous_and_next_seed_fallbacks() {
        let anon = hex(&Sha256::digest(b"kiro-anonymous"));
        let h = build_kiro_identity_headers(None, None);
        assert!(h["User-Agent"].contains(&format!("KiroIDE-1.4.154-{anon}")));
        assert_eq!(h.len(), 2);

        // accessToken terakhir dalam rantai.
        let creds = json!({"accessToken": "at-only"});
        let at = hex(&Sha256::digest(b"at-only"));
        assert!(build_kiro_identity_headers(Some(&creds), None)["User-Agent"].contains(&at));
        // String kosong dilompati (truthiness JS).
        let creds = json!({"refreshToken": "", "apiKey": "ak2"});
        let ak = hex(&Sha256::digest(b"ak2"));
        assert!(build_kiro_identity_headers(Some(&creds), None)["User-Agent"].contains(&ak));
    }
}
