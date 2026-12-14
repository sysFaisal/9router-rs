//! Port 1:1 dari 9router `open-sse/shared/qoder/constants.js` (239 baris).
//!
//! Mapping nama: `QODER_* -> QODER_*` (konstanta), `qoderRegionBases ->
//! qoder_region_bases`, `qoderRegionOf -> qoder_region_of`,
//! `qoderOpenApiBase -> qoder_open_api_base`, `qoderDeviceTokenUrl ->
//! qoder_device_token_url`, `qoderUserInfoUrl -> qoder_user_info_url`,
//! `qoderQuotaUsageUrl -> qoder_quota_usage_url`, `qoderRefreshTokenUrl ->
//! qoder_refresh_token_url`, `qoderLoginUrl -> qoder_login_url`,
//! `qoderWebsiteUrl -> qoder_website_url`, `qoderJobTokenExchangeUrl ->
//! qoder_job_token_exchange_url`, `qoderModelListUrl -> qoder_model_list_url`,
//! `qoderInferenceBase -> qoder_inference_base`,
//! `getQoderStaticModelConfig -> get_qoder_static_model_config`.
//!
//! Perbedaan yang dipaksa bahasa: object JS (`QODER_REGION_BASES`,
//! `QODER_MODEL_MAP`, `QODER_STATIC_MODEL_CONFIGS`, `QODER_CONTEXT_TIER_MODES`)
//! menjadi struct/slice statis / `serde_json::Value` untuk config block.
//! `qoder_region_bases` mengembalikan struct nilai (salinan), bukan referensi
//! ke object JS — pemanggil hanya membaca field-nya.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

pub const QODER_REGION_INTL: &str = "intl";
pub const QODER_REGION_CN: &str = "cn";

/// Satu set base URL per region (`QODER_REGION_BASES[region]` asal).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QoderRegionBases {
    pub chat: &'static str,
    pub chat_alt: &'static str,
    pub open_api: &'static str,
    pub center: &'static str,
    pub login: &'static str,
    pub website: &'static str,
}

const INTL_BASES: QoderRegionBases = QoderRegionBases {
    chat: "https://api3.qoder.sh",
    chat_alt: "https://api2.qoder.sh",
    open_api: "https://openapi.qoder.sh",
    center: "https://center.qoder.sh",
    login: "https://qoder.com/device/selectAccounts",
    website: "https://qoder.com",
};

const CN_BASES: QoderRegionBases = QoderRegionBases {
    chat: "https://gateway.qoder.com.cn",
    chat_alt: "https://gateway.qoder.com.cn",
    open_api: "https://openapi.qoder.com.cn",
    center: "https://gateway.qoder.com.cn",
    login: "https://qoder.com.cn/device/selectAccounts",
    website: "https://qoder.com.cn",
};

/** Base URL set for a region; unknown regions fall back to intl. */
pub fn qoder_region_bases(region: Option<&str>) -> QoderRegionBases {
    match region {
        Some(QODER_REGION_CN) => CN_BASES,
        _ => INTL_BASES,
    }
}

/** Region for a provider id — "cn" for qoder-cn, "intl" otherwise. */
pub fn qoder_region_of(provider_id: Option<&str>) -> &'static str {
    match provider_id {
        Some("qoder-cn") => QODER_REGION_CN,
        _ => QODER_REGION_INTL,
    }
}

pub const QODER_OPENAPI_BASE: &str = INTL_BASES.open_api;
pub const QODER_CENTER_BASE: &str = INTL_BASES.center;
pub const QODER_CHAT_BASE: &str = INTL_BASES.chat;
// Job-token (jt-...) traffic is rejected by api3 with "Login expired" (403);
// the official qodercli serves it from api2 instead (intl only).
pub const QODER_CHAT_BASE_ALT: &str = INTL_BASES.chat_alt;

pub const QODER_LOGIN_URL: &str = INTL_BASES.login;

// Device flow endpoints (region-aware variants; these are the intl defaults)
pub fn qoder_open_api_base(region: Option<&str>) -> &'static str {
    qoder_region_bases(region).open_api
}
pub fn qoder_device_token_url(region: Option<&str>) -> String {
    format!("{}/api/v1/deviceToken/poll", qoder_open_api_base(region))
}
pub fn qoder_user_info_url(region: Option<&str>) -> String {
    format!("{}/api/v1/userinfo", qoder_open_api_base(region))
}
pub fn qoder_quota_usage_url(region: Option<&str>) -> String {
    format!("{}/api/v2/quota/usage", qoder_open_api_base(region))
}
pub fn qoder_refresh_token_url(region: Option<&str>) -> String {
    format!(
        "{}/algo/api/v3/user/refresh_token",
        qoder_region_bases(region).center
    )
}
pub fn qoder_login_url(region: Option<&str>) -> &'static str {
    qoder_region_bases(region).login
}
pub fn qoder_website_url(region: Option<&str>) -> &'static str {
    qoder_region_bases(region).website
}

pub const QODER_DEVICE_TOKEN_URL: &str = concat!(
    "https://openapi.qoder.sh",
    "/api/v1/deviceToken/poll"
);
pub const QODER_USERINFO_URL: &str = concat!("https://openapi.qoder.sh", "/api/v1/userinfo");
pub const QODER_QUOTA_USAGE_URL: &str =
    concat!("https://openapi.qoder.sh", "/api/v2/quota/usage");
pub const QODER_REFRESH_TOKEN_URL: &str =
    concat!("https://center.qoder.sh", "/algo/api/v3/user/refresh_token");

// PAT (Personal Access Token, pt-...) → short-lived job token (jt-...) exchange.
// PATs cannot sign COSY requests directly — they must be exchanged first.
// This endpoint is NOT COSY-signed (plain JSON POST).
pub fn qoder_job_token_exchange_url(region: Option<&str>) -> String {
    format!("{}/api/v1/jobToken/exchange", qoder_open_api_base(region))
}
pub const QODER_JOB_TOKEN_EXCHANGE_URL: &str =
    concat!("https://openapi.qoder.sh", "/api/v1/jobToken/exchange");

// Inference endpoints (under /algo on the chat host, all COSY-signed)
pub const QODER_CHAT_SIG_PATH: &str = "/api/v2/service/pro/sse/agent_chat_generation";
pub const QODER_CHAT_URL: &str = concat!(
    "https://api3.qoder.sh",
    "/algo",
    "/api/v2/service/pro/sse/agent_chat_generation",
    "?FetchKeys=llm_model_result&AgentId=agent_common"
);
pub const QODER_CHAT_URL_ENCODED: &str = concat!(
    "https://api3.qoder.sh",
    "/algo",
    "/api/v2/service/pro/sse/agent_chat_generation",
    "?FetchKeys=llm_model_result&AgentId=agent_common",
    "&Encode=1"
);
pub fn qoder_model_list_url(region: Option<&str>) -> String {
    format!("{}/algo/api/v2/model/list", qoder_region_bases(region).chat)
}
pub const QODER_MODEL_LIST_URL: &str =
    concat!("https://api3.qoder.sh", "/algo/api/v2/model/list");
// Official qodercli uploads images here (COSY-signed PUT multipart, field "file")
// instead of inlining base64 into agent_chat_generation.
pub const QODER_IMAGE_UPLOAD_SIG_PATH: &str = "/api/v2/image/upload";

// Drop remaining inlined binaries if the Qoder JSON body would still exceed this.
// 30MB+ payloads are what blow past Claude-Code's ~200k context on the wire.
pub const QODER_MAX_PAYLOAD_BYTES: usize = 6 * 1024 * 1024;
// If OSS upload fails, keep tiny data-URIs; anything larger is stubbed.
pub const QODER_INLINE_FALLBACK_MAX_BYTES: usize = 512 * 1024;

// Context-window tier selection (see shared/qoder/contextTier.js). The IDE exposes the
// model's context_config tiers (200K/400K/1M); we auto-escalate when the estimated prompt
// (+ headroom, tokenizer variance) no longer fits the current max_input_tokens.
pub const QODER_CONTEXT_TIER_HEADROOM: f64 = 0.15;
pub const QODER_CONTEXT_TIER_ENV: &str = "QODER_CONTEXT_TIER";

/// `QODER_CONTEXT_TIER_MODES` asal (`Object.freeze({ AUTO, MAX, DEFAULT })`).
pub mod modes {
    pub const AUTO: &str = "auto";
    pub const MAX: &str = "max";
    pub const DEFAULT: &str = "default";
}

/**
 * Job-token (jt-...) traffic must hit api2.qoder.sh — api3 rejects jt- with
 * "Login expired" (403). Device tokens (dt-...) stay on api3. PATs (pt-...)
 * are exchanged for jt- before this is consulted.
 */
pub fn qoder_inference_base(credentials: Option<&JsonValue>, region: Option<&str>) -> &'static str {
    let region = region.unwrap_or(QODER_REGION_INTL);
    // CN serves every token kind from the single gateway host.
    if region == QODER_REGION_CN {
        return CN_BASES.chat;
    }
    let raw = credentials
        .and_then(|c| c.get("apiKey"))
        .and_then(JsonValue::as_str)
        .or_else(|| credentials.and_then(|c| c.get("accessToken")).and_then(JsonValue::as_str));
    let access = credentials
        .and_then(|c| c.get("accessToken"))
        .and_then(JsonValue::as_str)
        .unwrap_or("");
    if let Some(raw) = raw {
        if !raw.starts_with("pt-") && (raw.starts_with("jt-") || access.starts_with("jt-")) {
            return INTL_BASES.chat_alt;
        }
    }
    INTL_BASES.chat
}

// COSY header constants. These are not arbitrary — the upstream signature
// validation matches them against the values used at signing time.
pub const QODER_IDE_VERSION: &str = "1.0.0";
pub const QODER_CLIENT_TYPE: &str = "5";
pub const QODER_DATA_POLICY: &str = "disagree";
pub const QODER_LOGIN_VERSION: &str = "v2";
pub const QODER_MACHINE_OS: &str = "x86_64_windows";
pub const QODER_MACHINE_TYPE: &str = "5";

// Canonical model identifiers. Identity map — keep as a map so callers can
// cheaply test "is this a known qoder model?" before sending the request.
pub const QODER_MODEL_MAP: &[&str] = &[
    // Tier models
    "auto",
    "ultimate",
    "performance",
    "efficient",
    "lite",
    // Frontier models
    "qmodel",
    "qfmodel",
    "qmodel_latest",
    "qmodel_38max",
    "dmodel",
    "dfmodel",
    "gmodel",
    "gfmodel",
    "kmodel",
    "mmodel",
    // Frontier reasoning pair. Canonical keys are `smodel` / `cmodel`; the Qoder
    // picker only shows the display names Sonus / Cantus. The per-account catalog
    // frequently omits them even for entitled accounts — see
    // QODER_STATIC_MODEL_CONFIGS below.
    "smodel",
    "cmodel",
];

/// Apakah `key` ada di `QODER_MODEL_MAP` (identity map JS).
pub fn qoder_is_known_model(key: &str) -> bool {
    QODER_MODEL_MAP.contains(&key)
}

/**
 * Static `model_config` blocks for models the per-account catalog does not
 * reliably publish. (Dokumentasi asal dipertahankan di header file JS;
 * ringkasan: fallback untuk smodel/cmodel yang sering absen dari catalog,
 * live catalog entry selalu menang.) Di Rust berupa JSON value karena
 * pemanggil menyisipkannya ke payload JSON.
 */
fn static_model_config(key: &str, display_name: &str) -> JsonValue {
    json!({
        "model": "",
        "format": "openai",
        "source": "system",
        "url": "",
        "key": key,
        "display_name": display_name,
        "is_vl": true,
        "is_reasoning": true,
        "max_input_tokens": 180000,
    })
}

/// `QODER_STATIC_MODEL_CONFIGS` asal sebagai pasangan (key, config).
pub fn qoder_static_model_configs() -> [(&'static str, JsonValue); 2] {
    [
        ("smodel", static_model_config("smodel", "Sonus")),
        ("cmodel", static_model_config("cmodel", "Cantus")),
    ]
}

/**
 * Static `model_config` for a canonical Qoder key, or null when there is no
 * block for it (so genuinely unknown keys still fail loudly). Returns a fresh
 * copy — callers may mutate `key` while aligning the alias path.
 */
pub fn get_qoder_static_model_config(key: &str) -> Option<JsonValue> {
    let (name, _) = qoder_static_model_configs()
        .into_iter()
        .find(|(k, _)| *k == key)?;
    let mut cfg = static_model_config(name, if name == "smodel" { "Sonus" } else { "Cantus" });
    if let Some(obj) = cfg.as_object_mut() {
        obj.insert("key".to_string(), JsonValue::String(key.to_string()));
    }
    Some(cfg)
}

// RSA public key for COSY encryption (extracted from Qoder IDE v0.9).
// Matches the CLIProxyAPIPlus branch and live qodercli traffic.
pub const QODER_RSA_PUBLIC_KEY: &str = "-----BEGIN PUBLIC KEY-----\n\
MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQDA8iMH5c02LilrsERw9t6Pv5Nc\n\
4k6Pz1EaDicBMpdpxKduSZu5OANqUq8er4GM95omAGIOPOh+Nx0spthYA2BqGz+l\n\
6HRkPJ7S236FZz73In/KVuLnwI8JJ2CbuJap8kvheCCZpmAWpb/cPx/3Vr/J6I17\n\
XcW+ML9FoCI6AOvOzwIDAQAB\n\
-----END PUBLIC KEY-----";

pub fn module_name() -> &'static str {
    "open-sse/shared/qoder/constants.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn region_bases_and_urls() {
        assert_eq!(qoder_region_bases(Some("cn")).chat, "https://gateway.qoder.com.cn");
        assert_eq!(qoder_region_bases(Some("xx")).chat, "https://api3.qoder.sh");
        assert_eq!(qoder_region_bases(None).chat, "https://api3.qoder.sh");
        assert_eq!(qoder_region_of(Some("qoder-cn")), "cn");
        assert_eq!(qoder_region_of(Some("qoder")), "intl");
        assert_eq!(qoder_region_of(None), "intl");
        assert_eq!(qoder_device_token_url(Some("cn")), "https://openapi.qoder.com.cn/api/v1/deviceToken/poll");
        assert_eq!(QODER_DEVICE_TOKEN_URL, qoder_device_token_url(Some("intl")));
        assert_eq!(QODER_REFRESH_TOKEN_URL, "https://center.qoder.sh/algo/api/v3/user/refresh_token");
        assert_eq!(qoder_model_list_url(Some("cn")), "https://gateway.qoder.com.cn/algo/api/v2/model/list");
        assert_eq!(qoder_login_url(None), "https://qoder.com/device/selectAccounts");
        assert_eq!(qoder_website_url(Some("cn")), "https://qoder.com.cn");
    }

    #[test]
    fn inference_base_routes_job_tokens_to_api2() {
        // CN selalu gateway tunggal.
        let jt = json!({"accessToken": "jt-abc"});
        assert_eq!(qoder_inference_base(Some(&jt), Some("cn")), "https://gateway.qoder.com.cn");
        assert_eq!(qoder_inference_base(Some(&jt), None), "https://api2.qoder.sh");
        // apiKey jt- juga ke api2; pt- tidak; dt- tetap api3.
        assert_eq!(qoder_inference_base(Some(&json!({"apiKey": "jt-x"})), None), "https://api2.qoder.sh");
        assert_eq!(qoder_inference_base(Some(&json!({"apiKey": "pt-x", "accessToken": "jt-x"})), None), "https://api3.qoder.sh");
        assert_eq!(qoder_inference_base(Some(&json!({"accessToken": "dt-x"})), None), "https://api3.qoder.sh");
        assert_eq!(qoder_inference_base(None, None), "https://api3.qoder.sh");
    }

    #[test]
    fn static_model_configs_and_map() {
        let s = get_qoder_static_model_config("smodel").expect("smodel");
        assert_eq!(s["key"], "smodel");
        assert_eq!(s["display_name"], "Sonus");
        assert_eq!(s["max_input_tokens"], 180000);
        assert_eq!(s["is_vl"], true);
        assert_eq!(s["format"], "openai");
        let c = get_qoder_static_model_config("cmodel").expect("cmodel");
        assert_eq!(c["display_name"], "Cantus");
        assert!(get_qoder_static_model_config("nope").is_none());
        assert!(qoder_is_known_model("qmodel_38max"));
        assert!(!qoder_is_known_model("gpt"));
        assert_eq!(QODER_MAX_PAYLOAD_BYTES, 6 * 1024 * 1024);
        assert!(QODER_RSA_PUBLIC_KEY.starts_with("-----BEGIN PUBLIC KEY-----\nMIGf"));
        assert!(QODER_RSA_PUBLIC_KEY.ends_with("-----END PUBLIC KEY-----"));
    }
}
