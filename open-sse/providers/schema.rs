//! Port dari 9router `open-sse/providers/schema.js` (86 baris).
//!
//! Kontrak `RegistryEntry` (typedef panjang di asal dipertahankan sebagai
//! dokumentasi di bawah), `PROVIDER_DEFAULTS`, `ENDPOINT_DEFAULTS`, dan
//! `resolveProvider` (deep-merge defensif atas transport yang hilang).
//!
//! Nilai statis registry memakai `registry::Value`; file ini bekerja pada
//! `serde_json::Value` agar merge generik, sama seperti JS bekerja pada
//! object bebas. `DEFAULT_RETRY_CONFIG`/`FETCH_CONNECT_TIMEOUT_MS` asal
//! diimpor dari `config/runtimeConfig.js` — file Rust-nya
//! (`open-sse/config/runtimeConfig.rs`) saat ini hanya memport sebagian
//! (MEMORY_CONFIG/HTTP_STATUS); nilai default asal dinyatakan di sini
//! lewat konstanta sesuai proses `envMs` asal (lihat `runtimeConfig.js`).
//!
//! ponytail: `timeout_ms` dihitung per panggilan dari env persis `envMs`
//! asal; bila `config/runtimeConfig.rs` dilengkapi konstanta bersama,
//! impor dari sana dan hapus salinan lokal ini.

// #![allow(dead_code)] — file ini di-include sebagai modul daun; atribut
// inner tidak valid di luar crate root, jadi penekanan dipindah ke
// pemanggil (lihat pola `db/index.rs`).

use serde_json::{Map, Value};

/// `envMs("FETCH_CONNECT_TIMEOUT_MS", 60_000)` asal.
pub fn fetch_connect_timeout_ms() -> u64 {
    match std::env::var("FETCH_CONNECT_TIMEOUT_MS") {
        Ok(raw) if !raw.is_empty() => raw
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|n| *n > 0)
            .map(|n| n as u64)
            .unwrap_or(60_000),
        _ => 60_000,
    }
}

/// `DEFAULT_RETRY_CONFIG` asal (runtimeConfig.js).
pub fn default_retry_config() -> Value {
    serde_json::json!({
        "429": {"attempts": 0, "delayMs": 0},
        "502": {"attempts": 3, "delayMs": 3000},
        "503": {"attempts": 3, "delayMs": 2000},
        "504": {"attempts": 2, "delayMs": 3000},
    })
}

/// `PROVIDER_DEFAULTS` asal — shared transport defaults.
pub fn provider_defaults() -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("baseUrl".to_string(), Value::String(String::new()));
    m.insert("format".to_string(), Value::String("openai".to_string()));
    m.insert("headers".to_string(), Value::Object(Map::new()));
    m.insert(
        "auth".to_string(),
        serde_json::json!({
            "header": "Authorization",
            "scheme": "bearer",
            "source": ["accessToken", "apiKey"],
        }),
    );
    m.insert("forceStream".to_string(), Value::Bool(false));
    m.insert("urlSuffix".to_string(), Value::String(String::new()));
    m.insert("quirks".to_string(), Value::Object(Map::new()));
    m.insert("passthroughModels".to_string(), Value::Bool(false));
    m.insert("retry".to_string(), default_retry_config());
    m.insert(
        "timeoutMs".to_string(),
        Value::from(fetch_connect_timeout_ms()),
    );
    m.insert("executor".to_string(), Value::String("default".to_string()));
    m
}

/// Default endpoint per format (`ENDPOINT_DEFAULTS` asal):
/// `openai`/`claude`/`gemini` → `{chat, test, models, countTokens?}`.
pub fn endpoint_defaults(format: &str) -> Option<Map<String, Value>> {
    let entries: &[(&str, &str)] = match format {
        "openai" => &[
            ("chat", "/chat/completions"),
            ("test", "/models"),
            ("models", "/models"),
        ],
        "claude" => &[
            ("chat", "/messages"),
            ("test", "/models"),
            ("countTokens", "/messages/count_tokens"),
        ],
        "gemini" => &[
            ("chat", "/{model}:streamGenerateContent"),
            ("models", "/models"),
            ("test", "/models"),
        ],
        _ => return None,
    };
    let mut m = Map::new();
    for (k, v) in entries {
        m.insert(k.to_string(), Value::String(v.to_string()));
    }
    Some(m)
}

// ---------------------------------------------------------------------------
// RegistryEntry (typedef) — dokumentasi kontrak, dipertahankan dari asal
// ---------------------------------------------------------------------------
//
// RegistryEntry shape — full contract for registry/{id}.js. See
// REGISTRY_TEMPLATE.rs for a worked example. Only `id` + `category` are
// strictly required; everything else is optional/derived.
//
//   id            Unique provider id (kebab-case). REQUIRED.
//   alias         Short key for PROVIDER_MODELS (defaults to id).
//   aliases       Extra lookup tokens resolving to this provider.
//   uiAlias       Token shown in UI badges.
//   category      "apikey"|"oauth"|"freeTier"|... drives UI grouping. REQUIRED.
//   authType      "apikey"|"oauth" auth hint.
//   authModes     Allowed auth modes when provider supports both.
//   hasOAuth      Provider exposes an OAuth flow.
//   noAuth        Provider needs no credentials (local/free).
//   display       UI: {name,icon,color,textIcon,website,notice,deprecated,
//                 deprecationNotice,kindNotice,mediaPriority}.
//   transport     Runtime HTTP config → Builds PROVIDERS[id].
//   oauth         OAuth flow config → Builds PROVIDER_OAUTH[id].
//   media         Non-LLM services → Builds PROVIDER_MEDIA[id].
//   models        Model list; omit = no model key, [] = explicit empty.
//   features      Feature flags, e.g. {usage:true}.
//   thinkingConfig Reasoning UI: {options:[...],defaultMode}.
//   passthroughModels Forward client model id untouched.
//
// TransportConfig: { baseUrl, format, headers, auth, forceStream, urlSuffix,
//   quirks, retry, timeoutMs, executor, clientId, clientSecret, tokenUrl,
//   refreshUrl, usage, cliVersion, apiClient, regions, defaultRegion,
//   modelsFetcher, validateUrl, responsesUrl } — clientId/clientSecret/
//   tokenUrl are injected from `oauth` automatically (single source).
//
// OAuthConfig: { clientId, authorizeUrl, tokenUrl, deviceCodeUrl, refreshUrl,
//   scope|scopes, redirectUri, callbackPath, fixedPort, codeChallengeMethod,
//   extraParams, refresh:{encoding,scope}, refreshLeadMs, userInfoUrl }.
//
// MediaConfig: { serviceKinds:[...], ttsConfig, sttConfig, embeddingConfig,
//   imageConfig, searchViaChat:{defaultModel,pricingUrl}, hiddenKinds }.
//
// imageConfig.modelMap (optional): maps a client-facing model id to a
//   provider-resolved id (HuggingFace example in origin).
// ---------------------------------------------------------------------------

fn as_object(value: Option<&Value>) -> Map<String, Value> {
    value
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default()
}

/// `resolveProvider(entry)` asal — deep-merge provider entry over
/// `PROVIDER_DEFAULTS` (defensive for missing transport). `headers`,
/// `auth`, `quirks`, `retry` di-merge per-key; sisanya ditimpa. Catatan
/// asal: runtime hanya re-applies `format`; fungsi ini (skeleton, not
/// wired) tidak mengubah PROVIDERS.
pub fn resolve_provider(entry: Option<&Value>) -> Value {
    let transport = entry
        .and_then(|e| e.get("transport"))
        .and_then(|t| t.as_object())
        .cloned()
        .unwrap_or_default();
    let defaults = provider_defaults();

    let mut out: Map<String, Value> = defaults.clone();
    for (k, v) in &transport {
        out.insert(k.clone(), v.clone());
    }
    for key in ["headers", "auth", "quirks", "retry"] {
        let mut merged = as_object(defaults.get(key));
        for (k, v) in as_object(transport.get(key)) {
            merged.insert(k, v);
        }
        out.insert(key.to_string(), Value::Object(merged));
    }
    Value::Object(out)
}

pub fn module_name() -> &'static str {
    "open-sse/providers/schema.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_and_resolve() {
        let d = provider_defaults();
        assert_eq!(d["format"], "openai");
        assert_eq!(d["executor"], "default");
        assert_eq!(d["retry"]["429"]["attempts"], 0);
        assert_eq!(d["retry"]["503"]["delayMs"], 2000);

        let resolved = resolve_provider(Some(&json!({
            "transport": {
                "baseUrl": "https://api.example.com",
                "headers": {"X-Trace": "1"},
                "auth": {"header": "x-api-key"},
            }
        })));
        assert_eq!(resolved["baseUrl"], "https://api.example.com");
        assert_eq!(resolved["format"], "openai");
        assert_eq!(resolved["headers"]["X-Trace"], "1");
        assert_eq!(resolved["auth"]["header"], "x-api-key");
        // default auth fields survive partial override
        assert_eq!(resolved["auth"]["scheme"], "bearer");

        let empty = resolve_provider(None);
        assert_eq!(empty["format"], "openai");
    }

    #[test]
    fn endpoint_defaults_per_format() {
        assert_eq!(
            endpoint_defaults("openai").unwrap()["chat"],
            "/chat/completions"
        );
        assert_eq!(
            endpoint_defaults("claude").unwrap()["countTokens"],
            "/messages/count_tokens"
        );
        assert_eq!(
            endpoint_defaults("gemini").unwrap()["chat"],
            "/{model}:streamGenerateContent"
        );
        assert!(endpoint_defaults("unknown").is_none());
    }
}
