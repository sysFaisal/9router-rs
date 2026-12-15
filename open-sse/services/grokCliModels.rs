//! Port 1:1 dari 9router `open-sse/services/grokCliModels.js` (127 baris).
//!
//! Mapping nama: `parseGrokCliModels -> parse_grok_cli_models`,
//! `resolveGrokCliModels -> resolve_grok_cli_models`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - Konstanta grokCli (`GROK_CLI_*`) dibaca dari
//!   `crate::open_sse_executors::grok_cli_config` (file yang sama dengan
//!   yang dipakai executor grok-cli; koordinator hoist ke crate root) —
//!   nilai sama dengan `config/grokCli.js` asal.
//! - `proxyAwareFetch` asal dipetakan ke
//!   `crate::open_sse_utils_proxy_fetch::proxy_aware_fetch` (sudah terport
//!   di repo ini) bila modul itu terdaftar; panggilan retry-refresh lewat
//!   refreshCredentials grok-cli nyata (merge manager) pada 401/403
//!   bila `refreshToken` ada — persis asal. Callback
//!   `onCredentialsRefreshed` tidak dibawa (tidak ada seam persist di
//!   pemanggil Rust; upstream hanya best-effort warn).
//! - `credentials`/`options` JS menjadi `serde_json::Value` + parameter
//!   terpisah (`proxy_options`); hasil `{models, warning?}` persis object asal.

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_executors::base::Headers;
use crate::open_sse_executors::grok_cli_config::{
    grok_cli_user_agent, GROK_CLI_BASE_URL, GROK_CLI_CLIENT_IDENTIFIER, GROK_CLI_MODEL,
    GROK_CLI_VERSION,
};

/// `MODELS_URL` asal = `${GROK_CLI_BASE_URL}/models`.
fn models_url() -> String {
    format!("{GROK_CLI_BASE_URL}/models")
}

/// `modelEntries(data)` asal: pasangan (key|null, item).
fn model_entries(data: Option<&JsonValue>) -> Vec<(Option<String>, JsonValue)> {
    let value = match data {
        Some(JsonValue::Array(list)) => JsonValue::Array(list.clone()),
        Some(d) => d
            .get("data")
            .filter(|v| !v.is_null())
            .cloned()
            .or_else(|| d.get("models").cloned())
            .or_else(|| d.get("results").cloned())
            .unwrap_or_else(|| JsonValue::Array(Vec::new())),
        None => JsonValue::Array(Vec::new()),
    };
    match value {
        JsonValue::Array(list) => {
            list.into_iter().map(|item| (None, item)).collect()
        }
        JsonValue::Object(obj) => obj
            .into_iter()
            .map(|(k, v)| (Some(k), v))
            .collect::<Vec<_>>(),
        _ => Vec::new(),
    }
}

/// `Number(x)` JS untuk field konteks (string numerik ikut).
fn js_number(v: Option<&JsonValue>) -> f64 {
    match v {
        Some(JsonValue::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(JsonValue::String(s)) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
        Some(JsonValue::Bool(b)) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        _ => f64::NAN,
    }
}

/// `String(item[k] ?? ...)` asal: nilai non-null pertama, stringified JS-ish.
fn first_stringified<'a>(item: &'a JsonValue, keys: &[&str], fallback: Option<&'a str>) -> String {
    for k in keys {
        if let Some(v) = item.get(k).filter(|v| !v.is_null()) {
            return match v {
                JsonValue::String(s) => s.clone(),
                JsonValue::Number(n) => n.to_string(),
                JsonValue::Bool(b) => b.to_string(),
                _ => v.to_string(),
            };
        }
    }
    fallback.unwrap_or("").to_string()
}

/// `parseGrokCliModels(data)` asal.
pub fn parse_grok_cli_models(data: Option<&JsonValue>) -> Vec<JsonValue> {
    let mut seen: Vec<String> = Vec::new();
    let mut models: Vec<JsonValue> = Vec::new();
    for (key, raw) in model_entries(data) {
        let item = match &raw {
            JsonValue::String(s) => json!({ "id": s }),
            JsonValue::Object(_) => raw.clone(),
            _ => continue,
        };
        let id_raw = first_stringified(
            &item,
            &["id", "model_id", "modelId", "model", "slug"],
            key.as_deref(),
        );
        let id = {
            let direct = {
                // `?? item.name` terakhir sebelum ""
                let from_name = item
                    .get("name")
                    .filter(|v| !v.is_null())
                    .map(|v| match v {
                        JsonValue::String(s) => s.clone(),
                        other => other.to_string(),
                    });
                if id_raw.is_empty() {
                    from_name.unwrap_or_default()
                } else {
                    id_raw
                }
            };
            direct.trim().to_string()
        };
        if id.is_empty() || seen.contains(&id) {
            continue;
        }
        seen.push(id.clone());

        let mut model: Map<String, JsonValue> = item.as_object().cloned().unwrap_or_default();
        // {...item, id, name} — name ditimpa setelah spread asal.
        model.insert("id".to_string(), json!(id));
        let name = ["display_name", "displayName", "name"]
            .iter()
            .find_map(|k| item.get(k).filter(|v| !v.is_null()))
            .cloned()
            .unwrap_or_else(|| json!(id));
        model.insert("name".to_string(), name);

        let context = js_number(
            item.get("context_length")
                .or_else(|| item.get("contextLength"))
                .or_else(|| item.get("context_window"))
                .or_else(|| item.get("contextWindow")),
        );
        let max_out = js_number(
            item.get("max_output_tokens")
                .or_else(|| item.get("maxOutputTokens")),
        );
        if context.is_finite() && context > 0.0 {
            model.insert("contextLength".to_string(), json!(context));
        }
        if max_out.is_finite() && max_out > 0.0 {
            model.insert("maxOutputTokens".to_string(), json!(max_out));
        }
        if id == GROK_CLI_MODEL {
            if !context.is_finite() || context <= 0.0 {
                model.insert("contextLength".to_string(), json!(500000));
            }
            if !max_out.is_finite() || max_out <= 0.0 {
                model.insert("maxOutputTokens".to_string(), json!(64000));
            }
        }
        models.push(JsonValue::Object(model));
    }
    models
}

/// `buildHeaders(accessToken, providerSpecificData)` asal.
fn build_headers(access_token: &str, psd: Option<&JsonValue>) -> Headers {
    let mut headers = Headers::new();
    headers.set("Authorization", &format!("Bearer {access_token}"));
    headers.set("Accept", "application/json");
    headers.set("User-Agent", &grok_cli_user_agent());
    headers.set("x-xai-token-auth", "xai-grok-cli");
    headers.set("x-grok-client-version", GROK_CLI_VERSION);
    headers.set("x-grok-client-identifier", GROK_CLI_CLIENT_IDENTIFIER);
    headers.set("x-grok-client-mode", "headless");
    if let Some(email) = psd.and_then(|d| d.get("email")).and_then(JsonValue::as_str) {
        if !email.is_empty() {
            headers.set("x-email", email);
        }
    }
    let user_id = psd
        .and_then(|d| d.get("userId"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            psd.and_then(|d| d.get("principalId"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
        });
    if let Some(uid) = user_id {
        headers.set("x-userid", uid);
    }
    headers
}

/// Hasil `resolveGrokCliModels` asal adalah object, bukan null opsional.
pub async fn resolve_grok_cli_models(
    credentials: Option<&JsonValue>,
    proxy_options: Option<&JsonValue>,
) -> JsonValue {
    let access_token = credentials
        .and_then(|c| c.get("accessToken"))
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    if access_token.is_empty() {
        return json!({
            "models": [],
            "warning": "Grok CLI access token is missing.",
        });
    }
    let psd = credentials.and_then(|c| c.get("providerSpecificData")).cloned();
    let url = models_url();
    let resolved_proxy = proxy_options
        .map(|v| crate::open_sse_utils_proxy_fetch::ProxyOptions::from_json(Some(v)));
    // ponytail: timeout/signal JS tidak dibawa (batas proxy_aware_fetch).
    let request = async |token: &str, rproxy: Option<&crate::open_sse_utils_proxy_fetch::ProxyOptions>| {
        crate::open_sse_utils_proxy_fetch::proxy_aware_fetch(
            &url,
            &crate::open_sse_utils_proxy_fetch::ProxyAwareFetchOptions {
                method: Some("GET".to_string()),
                headers: build_headers(token, psd.as_ref()),
                body: None,
                ..Default::default()
            },
            rproxy,
        )
        .await
    };
    let mut response = match request(access_token, resolved_proxy.as_ref()).await {
        Ok(r) => r,
        Err(e) => {
            return json!({
                "models": [],
                "warning": format!("Grok CLI model discovery failed: {e}"),
            })
        }
    };
    let status = response.status().as_u16();
    // Asal: 401/403 + refreshToken -> refreshProviderCredentials("grok-cli"),
    // retry sekali dengan accessToken baru; callback persist best-effort
    // tidak ada seam di pemanggil Rust (warning saja di upstream).
    let has_refresh = credentials
        .and_then(|c| c.get("refreshToken"))
        .and_then(JsonValue::as_str)
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    if (status == 401 || status == 403) && has_refresh {
        if let Some(creds) = credentials {
            let ex = crate::open_sse_executors::grok_cli::GrokCliExecutor::new();
            if let Some(refreshed) = ex.refresh_credentials(creds).await {
                if let Some(tok) = refreshed.get("accessToken").and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
                    match request(tok, resolved_proxy.as_ref()).await {
                        Ok(r2) => response = r2,
                        Err(e) => {
                            return json!({
                                "models": [],
                                "warning": format!("Grok CLI model discovery failed: {e}"),
                            })
                        }
                    }
                }
            }
        }
    }
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        let detail = response.text().await.unwrap_or_default();
        let detail = detail.chars().take(160).collect::<String>();
        let warning = if detail.is_empty() {
            format!("Grok CLI model discovery failed ({status})")
        } else {
            format!("Grok CLI model discovery failed ({status}): {detail}")
        };
        return json!({ "models": [], "warning": warning });
    }
    let data: JsonValue = match response.json().await {
        Ok(v) => v,
        Err(e) => {
            return json!({
                "models": [],
                "warning": format!("Grok CLI model discovery failed: {e}"),
            })
        }
    };
    let models = parse_grok_cli_models(Some(&data));
    if models.is_empty() {
        json!({
            "models": [],
            "warning": "Grok CLI returned no selectable models.",
        })
    } else {
        json!({ "models": models })
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/grokCliModels.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_dedups_and_fills_grok_build_defaults() {
        let data = json!({
            "data": [
                {"id": "grok-build"},
                {"id": "grok-build", "name": "dup"},
                {"model_id": "grok-4", "display_name": "Grok 4",
                 "context_length": 256000, "max_output_tokens": 64000},
                "plain-string-model",
                {"name": "only-name"},
                42,
                {"id": "  "}
            ]
        });
        let models = parse_grok_cli_models(Some(&data));
        let ids: Vec<&str> = models.iter().filter_map(|m| m["id"].as_str()).collect();
        assert_eq!(ids, vec!["grok-build", "grok-4", "plain-string-model", "only-name"]);
        assert_eq!(models[0]["contextLength"], 500000);
        assert_eq!(models[0]["maxOutputTokens"], 64000);
        assert_eq!(models[1]["name"], "Grok 4");
    }

    #[test]
    fn parse_object_map_and_array_shapes() {
        let obj = json!({"models": {"m1": {"display_name": "One"}}});
        let models = parse_grok_cli_models(Some(&obj));
        assert_eq!(models.len(), 1);
        assert_eq!(models[0]["id"], "m1");
        let arr = json!([{"id": "x1"}]);
        assert_eq!(parse_grok_cli_models(Some(&arr)).len(), 1);
    }

    #[test]
    fn headers_carry_email_and_userid() {
        let psd = json!({"email": "a@b.c", "principalId": "u-1"});
        let h = build_headers("tok", Some(&psd));
        assert_eq!(h.get("x-email"), Some("a@b.c"));
        assert_eq!(h.get("x-userid"), Some("u-1"));
        assert_eq!(h.get("x-grok-client-mode"), Some("headless"));
    }
}
