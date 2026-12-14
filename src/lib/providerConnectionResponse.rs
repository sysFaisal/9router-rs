//! Port 1:1 dari 9router `src/lib/providerConnectionResponse.js` (21 baris).
//!
//! Mapping nama: `usesAwsCredentialForm -> uses_aws_credential_form`,
//! `toProviderConnectionResponse -> to_provider_connection_response`.
//!
//! ponytail: `AI_PROVIDERS` asal belum terport — seam-nya registry
//! crate-root (sumber yang sama, lihat providerNormalization.rs header).
//! `credential_form_of` menerima fungsi lookup eksplisit agar perilaku bisa
//! diuji; varian `to_provider_connection_response_from_registry` memakai
//! registry crate-root. Wiring koordinator: ganti lookup ke modul
//! `src/shared/constants/providers.rs` saat modul itu terdaftar (perilaku
//! identik — providers.js membangun tabel dari registry yang sama).

use serde_json::{Map, Value};

fn remove_keys(map: &mut Map<String, Value>, keys: &[&str]) {
    for k in keys {
        map.remove(*k);
    }
}

/// `AI_PROVIDERS[provider]?.credentialForm === "aws"`.
pub fn uses_aws_credential_form(
    provider: Option<&str>,
    credential_form_of: &dyn Fn(&str) -> Option<String>,
) -> bool {
    match provider {
        Some(p) => credential_form_of(p).as_deref() == Some("aws"),
        None => false,
    }
}

/// `toProviderConnectionResponse(connection)` asal.
/// `credential_form_of(provider)` mengembalikan `credentialForm` provider
/// (None bila provider tak dikenal / field tak ada).
pub fn to_provider_connection_response<F: Fn(&str) -> Option<String>>(
    connection: &Value,
    credential_form_of: F,
) -> Value {
    let mut safe = match connection {
        Value::Object(m) => m.clone(),
        _ => return connection.clone(),
    };
    remove_keys(&mut safe, &["apiKey", "accessToken", "refreshToken", "idToken"]);

    let psd = match connection.get("providerSpecificData") {
        Some(v) if !v.is_null() => v.clone(),
        _ => return Value::Object(safe),
    };

    let mut psd_map = match &psd {
        Value::Object(m) => m.clone(),
        _ => return Value::Object(safe),
    };
    let opendesign_was_present = psd_map.contains_key("opendesignControlKey");
    let dpop_was_present = psd_map.contains_key("dpopJwk");
    let opendesign_val = psd_map.get("opendesignControlKey").cloned();
    let dpop_val = psd_map.get("dpopJwk").cloned();
    remove_keys(&mut psd_map, &["sessionToken", "opendesignControlKey", "dpopJwk"]);

    let provider = connection.get("provider").and_then(Value::as_str);
    let uses_aws = uses_aws_credential_form(provider, &credential_form_of);
    // JS: `!usesAws && opendesignControlKey === undefined && dpopJwk === undefined`
    // — `undefined` berarti key tidak ada ATAU nilainya undefined. Di JSON
    // Rust key hadir dengan null != undefined, jadi cek kehadiran key.
    if !uses_aws && !opendesign_was_present && !dpop_was_present {
        let _ = (opendesign_val, dpop_val);
        return Value::Object(safe);
    }

    safe.insert("providerSpecificData".to_string(), Value::Object(psd_map));
    Value::Object(safe)
}

/// Varian registry crate-root (lihat header).
pub fn to_provider_connection_response_from_registry(connection: &Value) -> Value {
    to_provider_connection_response(connection, |provider| {
        crate::registry::by_id(provider)
            .and_then(|p| p.get("credentialForm"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    })
}

pub fn module_name() -> &'static str {
    "src/lib/providerConnectionResponse.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cf(provider: &str) -> Option<String> {
        match provider {
            "bedrock" => Some("aws".to_string()),
            _ => None,
        }
    }

    #[test]
    fn strips_top_level_secrets_always() {
        let c = json!({"id":"1","provider":"openai","apiKey":"sk-x","accessToken":"t","refreshToken":"r","idToken":"i","name":"n"});
        let out = to_provider_connection_response(&c, cf);
        assert_eq!(out, json!({"id":"1","provider":"openai","name":"n"}));
    }

    #[test]
    fn psd_unchanged_when_not_aws_and_no_sensitive_keys() {
        let c = json!({"provider":"openai","apiKey":"k","providerSpecificData":{"baseUrl":"http://x","sessionToken":"s"}});
        let out = to_provider_connection_response(&c, cf);
        // sessionToken tetap ada persis JS (early-return mengembalikan `safe` utuh).
        assert_eq!(out["providerSpecificData"]["sessionToken"], "s");
    }

    #[test]
    fn psd_stripped_for_aws_provider() {
        let c = json!({"provider":"bedrock","apiKey":"k","providerSpecificData":{"baseUrl":"http://x","sessionToken":"s","opendesignControlKey":"o","dpopJwk":"d"}});
        let out = to_provider_connection_response(&c, cf);
        assert_eq!(out["providerSpecificData"], json!({"baseUrl":"http://x"}));
    }

    #[test]
    fn psd_stripped_when_dpop_present_even_non_aws() {
        let c = json!({"provider":"openai","providerSpecificData":{"dpopJwk":"d","a":1}});
        let out = to_provider_connection_response(&c, cf);
        assert_eq!(out["providerSpecificData"], json!({"a":1}));
    }
}
