//! port dari 9router `open-sse/services/usage.js` — dispatcher usage per provider.
//!
//! Mapping: `USAGE_HANDLERS -> USAGE_HANDLERS` (match di `get_usage_for_provider`),
//! `getUsageForProvider -> get_usage_for_provider`,
//! `getQoderUsageFor -> get_qoder_usage_for`.
//! Re-export asal dipertahankan: `get_codex_usage`,
//! `consume_codex_rate_limit_reset_credit`, `get_codex_rate_limit_reset_credits`,
//! `consume_claude_reset_grant`.
//!
//! ponytail (koordinator):
//! - qoder/qoder-cn: `resolve_qoder_credentials` (`services/qoderModels.rs`,
//!   terdaftar `open_sse_services_qoder_models`) dipanggil persis
//!   `getQoderUsageFor` asal — `Err`/resolved-tanpa-token jatuh ke fallback
//!   `.catch(() => null)` -> `connection.accessToken`, tanpa perubahan
//!   perilaku bila token bukan PAT (resolve mengembalikan credentials apa adanya).
//! - minimax-code(-global): `get_minimax_code_usage`
//!   (`open_sse_services_minimax_code_usage`, terdaftar) dipanggil dengan
//!   connection JSON penuh (lease borrow bila `authType=mcode-lease`).
//! - Handler yang melempar di asal (github, codex) dibungkus di sini menjadi
//!   `{message}` berbentuk object JS asal (soft-failure), bukan Err.
//! - `proxyOptions` dikonversi sekali dari JSON connection-context via
//!   `ProxyOptions::from_json` dan diteruskan sebagai `Option<&ProxyOptions>`;
//!   zed menerima JSON mentah (`ZedFetchOptions.proxy_options`).

#![allow(dead_code)]

use serde_json::{json, Map, Value as JsonValue};

use crate::open_sse_services_usage_claude::get_claude_usage;
use crate::open_sse_services_usage_clinepass::get_clinepass_usage;
use crate::open_sse_services_usage_codebuddy_cn::{get_codebuddy_cn_usage, get_codebuddy_intl_usage};
use crate::open_sse_services_usage_commandcode::get_command_code_usage;
use crate::open_sse_services_usage_cursor::get_cursor_usage;
use crate::open_sse_services_usage_deeprelay::get_deep_relay_usage;
use crate::open_sse_services_usage_deepseek::get_deepseek_usage;
use crate::open_sse_services_usage_github::get_github_usage;
use crate::open_sse_services_usage_glm::get_glm_usage;
use crate::open_sse_services_usage_google::get_antigravity_usage;
use crate::open_sse_services_usage_google_ai_plan::get_google_ai_plan_usage;
use crate::open_sse_services_usage_grok_cli::get_grok_cli_usage;
use crate::open_sse_services_usage_groq::get_groq_usage;
use crate::open_sse_services_usage_kimi::get_kimi_usage;
use crate::open_sse_services_usage_kiro::get_kiro_usage;
use crate::open_sse_services_usage_minimax::get_mini_max_usage;
use crate::open_sse_services_usage_misc::{
    get_iflow_usage, get_ollama_usage, get_qoder_usage, get_vercel_ai_gateway_usage,
};
use crate::open_sse_services_usage_opencode_go::get_opencode_go_usage;
use crate::open_sse_services_usage_opencode_zen::get_opencode_zen_usage;
use crate::open_sse_services_usage_opendesign::get_opendesign_usage;
use crate::open_sse_services_usage_synthetic::get_synthetic_usage;
use crate::open_sse_services_usage_xiaomi_mimo::get_xiaomi_mimo_usage;
use crate::open_sse_services_usage_zed::get_zed_usage;
use crate::open_sse_utils_proxy_fetch::ProxyOptions;

pub use crate::open_sse_services_usage_claude::consume_claude_reset_grant;
pub use crate::open_sse_services_usage_codex::consume_codex_rate_limit_reset_credit;
pub use crate::open_sse_services_usage_codex::get_codex_rate_limit_reset_credits;
pub use crate::open_sse_services_usage_codex::get_codex_usage;

fn field_str<'a>(connection: &'a JsonValue, key: &str) -> Option<&'a str> {
    connection.get(key).and_then(JsonValue::as_str)
}

fn field_obj<'a>(connection: &'a JsonValue, key: &str) -> Option<&'a JsonValue> {
    connection.get(key).filter(|v| v.is_object())
}

/// Gabungan `{...providerSpecificData, ...(projectId ? {projectId} : {})}` asal.
fn provider_data_with_project_id(connection: &JsonValue) -> JsonValue {
    let mut merged = Map::new();
    if let Some(psd) = field_obj(connection, "providerSpecificData") {
        if let Some(obj) = psd.as_object() {
            merged.extend(obj.clone());
        }
    }
    if let Some(pid) = connection.get("projectId").filter(|v| !v.is_null()) {
        // Asal: truthy saja yang menimpa (projectId kosong string tidak menimpa).
        let truthy = match pid {
            JsonValue::String(s) => !s.is_empty(),
            JsonValue::Bool(b) => *b,
            JsonValue::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
            JsonValue::Array(a) => !a.is_empty(),
            JsonValue::Object(o) => !o.is_empty(),
            _ => false,
        };
        if truthy {
            merged.insert("projectId".to_string(), pid.clone());
        }
    }
    JsonValue::Object(merged)
}

fn api_key_or_token<'a>(api_key: Option<&'a str>, access_token: Option<&'a str>) -> Option<&'a str> {
    // Asal: `c.apiKey || c.accessToken` — hanya string non-kosong; fallback
    // accessToken bila apiKey kosong/absen.
    api_key.filter(|s| !s.is_empty()).or(access_token)
}

/// `getQoderUsageFor(c)` asal: resolve kredensial (PAT -> job token),
/// `Err` -> null persis `.catch(() => null)`; token efektif =
/// `resolved?.accessToken || c.accessToken` (string non-kosong).
async fn get_qoder_usage_for(
    connection: &JsonValue,
    access_token: Option<&str>,
    proxy_options: Option<&ProxyOptions>,
    proxy_options_json: Option<&JsonValue>,
    provider: &str,
) -> JsonValue {
    let resolved = crate::open_sse_services_qoder_models::resolve_qoder_credentials(
        Some(connection),
        proxy_options_json,
        None,
    )
    .await
    .ok()
    .flatten();
    let effective = resolved
        .as_ref()
        .and_then(|r| r.get("accessToken"))
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .or(access_token);
    get_qoder_usage(effective, proxy_options, provider).await
}

/// `getUsageForProvider(connection, proxyOptions, options)` asal.
/// `proxy_options_json` adalah bentuk JSON `proxyOptions` asal.
pub async fn get_usage_for_provider(
    connection: &JsonValue,
    proxy_options_json: Option<&JsonValue>,
    force: bool,
) -> JsonValue {
    let provider = field_str(connection, "provider").unwrap_or("");
    let access_token = field_str(connection, "accessToken");
    let api_key = field_str(connection, "apiKey");
    let provider_specific_data = field_obj(connection, "providerSpecificData");
    let with_project_id = provider_data_with_project_id(connection);
    let proxy_options = proxy_options_json.map(|v| ProxyOptions::from_json(Some(v)));

    match provider {
        "github" => {
            match get_github_usage(access_token, provider_specific_data, proxy_options.as_ref()).await {
                Ok(v) => v,
                Err(message) => json!({ "message": message }),
            }
        }
        "gemini-cli" => {
            get_gemini_usage_dispatch(access_token, Some(&with_project_id), proxy_options.as_ref()).await
        }
        "google-ai-plan" => get_google_ai_plan_usage(access_token, proxy_options.as_ref()).await,
        "antigravity" => {
            get_antigravity_usage(access_token, provider_specific_data, proxy_options.as_ref()).await
        }
        "claude" => get_claude_usage(access_token, proxy_options.as_ref(), force).await,
        "codex" => {
            // Asal: getCodexUsage(accessToken, proxyOptions) — token asal
            // `&str` (bukan Option); token kosong diteruskan apa adanya.
            match get_codex_usage(access_token.unwrap_or(""), proxy_options.as_ref()).await {
                Ok(v) => v,
                Err(message) => json!({ "message": message }),
            }
        }
        "kiro" => get_kiro_usage(access_token, provider_specific_data, proxy_options.as_ref()).await,
        "qoder" | "qoder-cn" => {
            get_qoder_usage_for(connection, access_token, proxy_options.as_ref(), proxy_options_json, provider).await
        }
        "iflow" => get_iflow_usage(access_token).await,
        "ollama" => get_ollama_usage(api_key, provider_specific_data, proxy_options.as_ref()).await,
        "glm" | "glm-cn" => {
            get_glm_usage(api_key_or_token(api_key, access_token), Some(provider), proxy_options.as_ref()).await
        }
        "minimax" | "minimax-cn" => {
            get_mini_max_usage(api_key, provider, proxy_options.as_ref()).await
        }
        "minimax-code" | "minimax-code-global" => {
            crate::open_sse_services_minimax_code_usage::get_minimax_code_usage(connection).await
        }
        "vercel-ai-gateway" => {
            get_vercel_ai_gateway_usage(api_key, proxy_options.as_ref()).await
        }
        "codebuddy-cn" => {
            get_codebuddy_cn_usage(access_token, api_key, provider_specific_data, proxy_options.as_ref()).await
        }
        "codebuddy-intl" => {
            get_codebuddy_intl_usage(access_token, api_key, provider_specific_data, proxy_options.as_ref()).await
        }
        "grok-cli" => {
            get_grok_cli_usage(access_token, provider_specific_data, proxy_options.as_ref()).await
        }
        "kimi" => get_kimi_usage(access_token, api_key, proxy_options.as_ref(), provider_specific_data).await,
        "opencode-go" => {
            get_opencode_go_usage(api_key_or_token(api_key, access_token), proxy_options.as_ref()).await
        }
        "opencode-zen" => {
            get_opencode_zen_usage(api_key_or_token(api_key, access_token), proxy_options.as_ref()).await
        }
        "deepseek" => get_deepseek_usage(api_key, proxy_options.as_ref()).await,
        "groq" => get_groq_usage(api_key, proxy_options.as_ref()).await,
        "zed" => get_zed_usage(access_token, provider_specific_data, proxy_options_json).await,
        "xiaomi-mimo" => {
            get_xiaomi_mimo_usage(access_token, provider_specific_data, proxy_options.as_ref()).await
        }
        "commandcode" => get_command_code_usage(api_key, proxy_options.as_ref()).await,
        "synthetic" => get_synthetic_usage(api_key, proxy_options.as_ref()).await,
        "deeprelay" => get_deep_relay_usage(api_key, proxy_options.as_ref()).await,
        "opendesign-go" => get_opendesign_usage(provider_specific_data, proxy_options.as_ref()).await,
        "cursor" => get_cursor_usage(access_token, provider_specific_data, proxy_options.as_ref()).await,
        "clinepass" => get_clinepass_usage(access_token, api_key, proxy_options.as_ref()).await,
        "chatgpt" => json!({
            "message": "OpenAI exposes no quota API for Sign in with ChatGPT. Check plan usage at https://chatgpt.com/settings/usage.",
        }),
        _ => json!({ "message": format!("Usage API not implemented for {provider}") }),
    }
}

// Alias lokal agar match arm gemini tetap terbaca sebagai handler asal.
async fn get_gemini_usage_dispatch(
    access_token: Option<&str>,
    provider_data_with_project_id: Option<&JsonValue>,
    proxy_options: Option<&ProxyOptions>,
) -> JsonValue {
    crate::open_sse_services_usage_google::get_gemini_usage(
        access_token,
        provider_data_with_project_id,
        proxy_options,
    )
    .await
}

pub fn module_name() -> &'static str {
    "open-sse/services/usage.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_and_chatgpt_providers() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let conn = json!({ "provider": "tidak-ada-provider-xyz" });
        let out = rt.block_on(async { get_usage_for_provider(&conn, None, false).await });
        assert_eq!(
            out["message"],
            json!("Usage API not implemented for tidak-ada-provider-xyz")
        );
        // field order/shape persis asal untuk chatgpt
        let conn2 = json!({ "provider": "chatgpt" });
        let out2 = rt.block_on(async { get_usage_for_provider(&conn2, None, false).await });
        assert_eq!(
            out2,
            json!({
                "message": "OpenAI exposes no quota API for Sign in with ChatGPT. Check plan usage at https://chatgpt.com/settings/usage."
            })
        );
    }

    #[test]
    fn provider_data_merge_project_id() {
        let conn = json!({
            "providerSpecificData": { "a": 1, "projectId": "lama" },
            "projectId": "baru"
        });
        let merged = provider_data_with_project_id(&conn);
        assert_eq!(merged["a"], json!(1));
        assert_eq!(merged["projectId"], json!("baru"));
        // projectId kosong -> tidak menimpa
        let conn2 = json!({
            "providerSpecificData": { "projectId": "lama" },
            "projectId": ""
        });
        assert_eq!(provider_data_with_project_id(&conn2)["projectId"], json!("lama"));
        // tanpa providerSpecificData
        let conn3 = json!({ "projectId": "p1" });
        assert_eq!(provider_data_with_project_id(&conn3)["projectId"], json!("p1"));
        // apiKey||accessToken
        assert_eq!(api_key_or_token(Some("k"), Some("t")), Some("k"));
        assert_eq!(api_key_or_token(Some(""), Some("t")), Some("t"));
        assert_eq!(api_key_or_token(None, Some("t")), Some("t"));
        assert_eq!(api_key_or_token(None, None), None);
    }

    #[test]
    fn missing_credentials_short_circuit() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        // deepseek tanpa apiKey -> pesan persis handler (tidak menyentuh jaringan)
        let conn = json!({ "provider": "deepseek" });
        let out = rt.block_on(async { get_usage_for_provider(&conn, None, false).await });
        assert_eq!(out["message"], json!("DeepSeek API key not available. Add a key to view usage."));
        // iflow selalu pesan statis
        let conn2 = json!({ "provider": "iflow", "accessToken": "x" });
        let out2 = rt.block_on(async { get_usage_for_provider(&conn2, None, false).await });
        assert_eq!(out2["message"], json!("iFlow connected. Usage tracked per request."));
        // minimax-code tanpa token -> handler nyata melaporkan not-implemented
        // (site/token guard di get_minimax_code_usage), bukan stub lokal.
        let conn3 = json!({ "provider": "minimax-code" });
        let out3 = rt.block_on(async { get_usage_for_provider(&conn3, None, false).await });
        assert_eq!(out3["message"], json!("Usage API not implemented for minimax-code"));
        // qoder tanpa token -> resolve no-op, pesan misc::get_qoder_usage persis.
        let conn4 = json!({ "provider": "qoder" });
        let out4 = rt.block_on(async { get_usage_for_provider(&conn4, None, false).await });
        assert_eq!(out4["message"], json!("Qoder usage unavailable: no access token"));
    }
}
