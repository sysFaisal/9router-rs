//! Port dari 9router `open-sse/executors/chatgpt-web/firstParty.js` (988 baris).
//!
//!ponytail (browser fail-closed): modul ini menggerakkan halaman first-party
//! chatgpt.com lewat Playwright — padanan Rust belum ada. Fungsi murni
//! (parse kontrak modul dari source bundle, koleksi kandidat aset, describe
//! kegagalan bridge, `directModel`) diport 1:1; regex kontrak direplikasi
//! manual sebagai pencocokan string (tanpa crate regex). Semua jalur yang
//! butuh `page.evaluate` berhenti di fail-closed eksplisit — tidak pernah
//! sukses palsu. Upgrade path: saat browserPool diport, implementasikan
//! `ensure_first_party_bridge`/`execute_chat_gpt_web_first_party_turn` di
//! titik yang sama.

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};

/// `CHATGPT_ORIGIN` asal.
pub const CHATGPT_ORIGIN: &str = "https://chatgpt.com";
/// `FIRST_PARTY_BRIDGE_KEY` asal.
pub const FIRST_PARTY_BRIDGE_KEY: &str = "__ninerouterChatGptFirstPartyV1";
/// `FIRST_PARTY_ABORT_KEY` asal.
pub const FIRST_PARTY_ABORT_KEY: &str = "__ninerouterChatGptAbortV1";
/// `FIRST_PARTY_REQUEST_KEY` asal.
pub const FIRST_PARTY_REQUEST_KEY: &str = "__ninerouterChatGptRequestV1";
/// `MAX_ASSET_SOURCE_BYTES` asal.
pub const MAX_ASSET_SOURCE_BYTES: usize = 24 * 1024 * 1024;
/// `MAX_CONVERSATION_RESPONSE_BYTES` asal.
pub const MAX_CONVERSATION_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
/// `ASSET_FETCH_TIMEOUT_MS` asal.
pub const ASSET_FETCH_TIMEOUT_MS: u64 = 20_000;
/// `MAX_DISCOVERY_ASSETS` asal.
pub const MAX_DISCOVERY_ASSETS: usize = 512;
/// `MODULE_DISCOVERY_TIMEOUT_MS` asal.
pub const MODULE_DISCOVERY_TIMEOUT_MS: u64 = 15_000;
/// `MODULE_DISCOVERY_POLL_MS` asal.
pub const MODULE_DISCOVERY_POLL_MS: u64 = 250;

/// Pesan fail-closed jalur page (Playwright belum ada).
pub const FIRST_PARTY_PAGE_UNAVAILABLE: &str =
    "ChatGPT Web first-party bridge requires a browser page (Playwright not ported yet)";

fn escape_regexp(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        if ".*+?^${}()|[]\\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || c == '$'
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

/// `exportedName(source, localName)` asal: cari `<local> as <export>` di blok
/// `export{...}` terakhir.
fn exported_name(source: &str, local_name: &str) -> Option<String> {
    let export_start = source.rfind("export{")?;
    let block = &source[export_start + "export{".len()..];
    let escaped = escape_regexp(local_name);
    let needle_start = format!("{} as ", escaped);
    // Pola asal: /(?:^|,)<esc> as ([A-Za-z_$][\w$]*)/
    let mut search_from = 0usize;
    while let Some(pos) = block[search_from..].find(&needle_start) {
        let idx = search_from + pos;
        // awal harus `^` atau `,`
        let boundary_ok = idx == 0 || block.as_bytes().get(idx.wrapping_sub(1)) == Some(&b',');
        if boundary_ok {
            let rest = &block[idx + needle_start.len()..];
            let mut name = String::new();
            for (i, c) in rest.chars().enumerate() {
                if i == 0 {
                    if !is_ident_start(c) {
                        break;
                    }
                } else if !is_ident_char(c) {
                    break;
                }
                name.push(c);
            }
            if !name.is_empty() {
                return Some(name);
            }
        }
        search_from = idx + needle_start.len();
    }
    None
}

/// Kontrak modul asal (`parseChatGptWebFirstPartyModuleContract`).
#[derive(Debug, Clone, PartialEq)]
pub struct FirstPartyModuleContract {
    pub finalize_requirements: String,
    pub proof_manager: String,
    pub turnstile_manager: String,
    pub request_client: String,
    pub build_sentinel_headers: String,
}

fn find_finalize_local(source: &str) -> Option<String> {
    // /function ([A-Za-z_$][\w$]*)\(e=!1,t=`none`(?:,n=[A-Za-z_$][\w$]*(?:\.[A-Za-z_$][\w$]*)?)?\)\{return [A-Za-z_$][\w$]*\(`finalized`,e,t(?:,n)?\)\}/
    let needle = "(e=!1,t=`none`";
    let mut from = 0usize;
    while let Some(pos) = source[from..].find(needle) {
        let idx = from + pos;
        // mundur: "function <ident>" tepat sebelum needle (idx menunjuk '(')
        let head = &source[..idx];
        if let Some(fname_start) = head.rfind("function ") {
            let name = &head[fname_start + "function ".len()..];
            let name = name.trim();
            if !name.is_empty()
                && name.chars().all(is_ident_char)
                && is_ident_start(name.chars().next().unwrap())
            {
                // Verifikasi ekor pola ada sesudah needle.
                let tail = &source[idx + needle.len()..];
                if tail.starts_with(",n=") || tail.starts_with("){return ") {
                    return Some(name.to_string());
                }
            }
        }
        from = idx + needle.len();
    }
    None
}

fn find_enforcement_locals(source: &str) -> Option<(String, String)> {
    // /Promise\.all\(\[([\w$]+)\.getEnforcementToken\(t,\{forceSync:!0\}\),([\w$]+)\.getEnforcementToken\(t\)\]\)/
    let marker = ".getEnforcementToken(t,{forceSync:!0}),";
    let idx = source.find(marker)?;
    let head = &source[..idx];
    let proof = head.rsplit(|c: char| !is_ident_char(c)).next().unwrap_or("");
    if proof.is_empty() || !is_ident_start(proof.chars().next().unwrap_or(' ')) {
        return None;
    }
    let rest = &source[idx + marker.len()..];
    let end_marker = ".getEnforcementToken(t)])";
    let end = rest.find(end_marker)?;
    let turnstile = &rest[..end];
    if turnstile.is_empty() || !turnstile.chars().all(is_ident_char) {
        return None;
    }
    Some((proof.to_string(), turnstile.to_string()))
}

fn find_request_client_local(source: &str) -> Option<String> {
    // /([\w$]+)\.safePost\(`\/sentinel\/chat-requirements\/prepare`/
    let marker = ".safePost(`/sentinel/chat-requirements/prepare`";
    let idx = source.find(marker)?;
    let head = &source[..idx];
    let name = head.rsplit(|c: char| !is_ident_char(c)).next().unwrap_or("");
    if name.is_empty() || !is_ident_start(name.chars().next().unwrap_or(' ')) {
        return None;
    }
    Some(name.to_string())
}

fn find_header_builder_local(source: &str) -> Option<String> {
    // /function ([\w$]+)\(e,t,n,r,i,a\)\{let o=\{\};return e\?\.token\?o\[`OpenAI-Sentinel-Chat-Requirements-Token`\]/
    let marker = "(e,t,n,r,i,a){let o={};return e?.token?o[`OpenAI-Sentinel-Chat-Requirements-Token`]";
    let idx = source.find(marker)?;
    let head = &source[..idx];
    let fname_start = head.rfind("function ")?;
    let name = head[fname_start + "function ".len()..].trim();
    if name.is_empty()
        || !name.chars().all(is_ident_char)
        || !is_ident_start(name.chars().next().unwrap_or(' '))
    {
        return None;
    }
    Some(name.to_string())
}

/// `parseChatGptWebFirstPartyModuleContract(source)` asal.
pub fn parse_chat_gpt_web_first_party_module_contract(
    source: &str,
) -> Result<FirstPartyModuleContract, String> {
    let finalize_local = find_finalize_local(source);
    let enforcement = find_enforcement_locals(source);
    let request_client_local = find_request_client_local(source);
    let header_builder_local = find_header_builder_local(source);
    let (Some(finalize_local), Some((proof_local, turnstile_local)), Some(request_client_local), Some(header_builder_local)) =
        (finalize_local, enforcement, request_client_local, header_builder_local)
    else {
        return Err("ChatGPT Web first-party module contract was not found".to_string());
    };
    let contract = FirstPartyModuleContract {
        finalize_requirements: exported_name(source, &finalize_local)
            .ok_or_else(|| "ChatGPT Web first-party module contract exports were not found".to_string())?,
        proof_manager: exported_name(source, &proof_local)
            .ok_or_else(|| "ChatGPT Web first-party module contract exports were not found".to_string())?,
        turnstile_manager: exported_name(source, &turnstile_local)
            .ok_or_else(|| "ChatGPT Web first-party module contract exports were not found".to_string())?,
        request_client: exported_name(source, &request_client_local)
            .ok_or_else(|| "ChatGPT Web first-party module contract exports were not found".to_string())?,
        build_sentinel_headers: exported_name(source, &header_builder_local)
            .ok_or_else(|| "ChatGPT Web first-party module contract exports were not found".to_string())?,
    };
    Ok(contract)
}

/// Parsial contract asal (`parsePartialChatGptWebFirstPartyModuleContract`,
/// tidak diekspor) — direplikasi sebagai best-effort untuk parity.
fn parse_partial_contract(source: &str) -> JsonValue {
    let mut result = serde_json::Map::new();
    if let Some(finalize_local) = find_finalize_local(source) {
        let name = exported_name(source, &finalize_local).unwrap_or(finalize_local);
        result.insert("finalizeRequirements".to_string(), json!(name));
    }
    if let Some((proof, turnstile)) = find_enforcement_locals(source) {
        result.insert(
            "proofManager".to_string(),
            json!(exported_name(source, &proof).unwrap_or(proof)),
        );
        result.insert(
            "turnstileManager".to_string(),
            json!(exported_name(source, &turnstile).unwrap_or(turnstile)),
        );
    }
    if let Some(client) = find_request_client_local(source) {
        result.insert(
            "requestClient".to_string(),
            json!(exported_name(source, &client).unwrap_or(client)),
        );
    }
    if let Some(builder) = find_header_builder_local(source) {
        result.insert(
            "buildSentinelHeaders".to_string(),
            json!(exported_name(source, &builder).unwrap_or(builder)),
        );
    }
    JsonValue::Object(result)
}

/// `requireChatGptAssetUrl(value)` asal.
pub fn require_chat_gpt_asset_url(value: &str) -> Result<String, String> {
    let parsed = parse_url(value);
    let (origin, pathname) = match &parsed {
        Some((o, p)) => (o.clone(), p.clone()),
        None => return Err("ChatGPT Web exposed an invalid first-party asset URL".to_string()),
    };
    if origin != CHATGPT_ORIGIN || !is_chatgpt_asset_path(&pathname) {
        return Err("ChatGPT Web exposed an invalid first-party asset URL".to_string());
    }
    Ok(value.to_string())
}

fn parse_url(value: &str) -> Option<(String, String)> {
    let after = value.splitn(2, "://").nth(1)?;
    let (host, path) = match after.find('/') {
        Some(i) => (&after[..i], &after[i..]),
        None => (after, ""),
    };
    // Strip userinfo/port sederhana untuk origin; pathname tanpa query/hash.
    let host = host.rsplit('@').next().unwrap_or(host);
    let scheme = value.split("://").next().unwrap_or("");
    let origin = format!("{}://{}", scheme, host);
    let pathname = path
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .to_string();
    Some((origin, pathname))
}

/// `/^\/(?:cdn|unauth-mweb|auth-mweb)\/(?:assets|scripts)\/[A-Za-z0-9._-]+\.js$/`
pub fn is_chatgpt_asset_path(pathname: &str) -> bool {
    let segments: Vec<&str> = pathname.split('/').collect();
    // ["", kind, group, file]
    if segments.len() != 4 || !segments[0].is_empty() {
        return false;
    }
    if !matches!(segments[1], "cdn" | "unauth-mweb" | "auth-mweb") {
        return false;
    }
    if !matches!(segments[2], "assets" | "scripts") {
        return false;
    }
    let file = segments[3];
    file.len() > 3
        && file.ends_with(".js")
        && file[..file.len() - 3]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

/// `collectChatGptWebFirstPartyAssetCandidates(resourceUrls, modulePreloadUrls)` asal.
pub fn collect_chat_gpt_web_first_party_asset_candidates(
    resource_urls: &[&str],
    module_preload_urls: &[&str],
) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for url in resource_urls.iter().chain(module_preload_urls.iter()) {
        if seen.iter().any(|u| u == url) {
            continue;
        }
        if let Some((origin, pathname)) = parse_url(url) {
            if origin == CHATGPT_ORIGIN && is_chatgpt_asset_path(&pathname) {
                seen.push(url.to_string());
            }
        }
    }
    seen
}

/// `extractChatGptWebFirstPartyAssetReferences(source, parentAssetUrl)` asal:
/// kutipan `"./<file>.js"` / `'./<file>.js'`, diresolve relatif ke parent.
pub fn extract_chat_gpt_web_first_party_asset_references(
    source: &str,
    parent_asset_url: &str,
) -> Vec<String> {
    let mut references: Vec<String> = Vec::new();
    let bytes = source.as_bytes();
    let mut i = 0usize;
    while i + 1 < bytes.len() {
        let quote = bytes[i];
        if (quote == b'"' || quote == b'\'') && bytes[i + 1] == b'.' {
            // pola: "<quote>./<name>.js<quote>"
            let start = i + 2;
            if start < bytes.len() && bytes[start] == b'/' {
                let mut j = start + 1;
                while j < bytes.len()
                    && (bytes[j].is_ascii_alphanumeric()
                        || bytes[j] == b'_'
                        || bytes[j] == b'-')
                {
                    j += 1;
                }
                if j + 3 < bytes.len()
                    && &source[j..j + 3] == ".js"
                    && bytes[j + 3] == quote
                    && j > start + 1
                {
                    let file = &source[start + 1..j + 3];
                    let resolved = resolve_relative_js(parent_asset_url, file);
                    if let Ok(url) = resolved {
                        if !references.contains(&url) {
                            references.push(url);
                        }
                    }
                    i = j + 4;
                    continue;
                }
            }
        }
        i += 1;
    }
    references
}

fn resolve_relative_js(parent_asset_url: &str, file: &str) -> Result<String, String> {
    // `new URL("./<file>", parent)`: ganti segmen terakhir pathname parent.
    let parent = require_chat_gpt_asset_url(parent_asset_url)?;
    let base_dir = match parent.rfind('/') {
        Some(i) => &parent[..i + 1],
        None => return Err("invalid parent".to_string()),
    };
    let joined = format!("{}{}", base_dir, file);
    require_chat_gpt_asset_url(&joined)
}

/// Sinyal kegagalan bridge asal (`collectBridgeFailureSignals`).
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeFailureSignal {
    pub kind: String,
    pub detail: String,
}

/// `describeBridgeLoadFailure(signals)` asal.
pub fn describe_bridge_load_failure(signals: &[BridgeFailureSignal]) -> String {
    let base = "ChatGPT Web first-party bridge module failed to load";
    if signals.is_empty() {
        return format!(
            "{} (no CSP violation, failed request or page error was captured)",
            base
        );
    }
    let ranked = signals
        .iter()
        .find(|s| s.kind == "csp")
        .or_else(|| signals.iter().find(|s| s.kind == "requestfailed"))
        .unwrap_or(&signals[0]);
    format!("{}: {}: {}", base, ranked.kind, ranked.detail)
}

/// `directModel(selection)` asal.
pub fn direct_model(selection: &JsonValue) -> JsonValue {
    if selection.get("kind").and_then(JsonValue::as_str) == Some("free") {
        let reason = selection
            .get("thinkEnabled")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        return json!({"model": "auto", "reason": reason});
    }
    let base = if selection.get("modelLabel").and_then(JsonValue::as_str) == Some("GPT-5.6 Sol") {
        "gpt-5-6"
    } else {
        "gpt-5-5"
    };
    let effort_index = selection
        .get("effortIndex")
        .and_then(JsonValue::as_u64)
        .unwrap_or(0);
    if effort_index == 4 {
        json!({"model": format!("{base}-pro"), "reason": false})
    } else {
        json!({"model": base, "reason": effort_index > 0})
    }
}

/// `ensureFirstPartyBridge(page)` asal — fail-closed tanpa page/Playwright.
pub async fn ensure_first_party_bridge() -> Result<(), String> {
    Err(FIRST_PARTY_PAGE_UNAVAILABLE.to_string())
}

/// `executeChatGptWebFirstPartyTurn(page, input, options)` asal — fail-closed.
pub async fn execute_chat_gpt_web_first_party_turn(
    _input: &JsonValue,
) -> Result<String, String> {
    Err(FIRST_PARTY_PAGE_UNAVAILABLE.to_string())
}

/// `abortChatGptWebFirstPartyTurn(page, requestId)` asal — fail-closed.
pub async fn abort_chat_gpt_web_first_party_turn() -> Result<(), String> {
    Err(FIRST_PARTY_PAGE_UNAVAILABLE.to_string())
}

pub fn module_name() -> &'static str {
    "open-sse/executors/chatgpt-web/firstParty.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_path_validation() {
        assert!(is_chatgpt_asset_path("/cdn/assets/685809.dec86dcdc1.js"));
        assert!(is_chatgpt_asset_path("/auth-mweb/scripts/x_y-1.js"));
        assert!(!is_chatgpt_asset_path("/cdn/other/x.js"));
        assert!(!is_chatgpt_asset_path("/evil/assets/x.js"));
    }

    #[test]
    fn collect_candidates_dedupes_and_filters() {
        let out = collect_chat_gpt_web_first_party_asset_candidates(
            &[
                "https://chatgpt.com/cdn/assets/a.js",
                "https://chatgpt.com/cdn/assets/a.js",
                "https://evil.com/cdn/assets/b.js",
            ],
            &["https://chatgpt.com/unauth-mweb/scripts/c.js"],
        );
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn extract_relative_refs() {
        let src = "import(\"./chunk-1.js\"); import('./chunk-2.js'); import(\"./nope\");";
        let refs = extract_chat_gpt_web_first_party_asset_references(
            src,
            "https://chatgpt.com/cdn/assets/main.js",
        );
        assert_eq!(refs.len(), 2);
        assert!(refs[0].ends_with("/cdn/assets/chunk-1.js"), "{refs:?}");
    }

    #[test]
    fn contract_parse_minimal() {
        let src = concat!(
            "function fin(e=!1,t=`none`){return x(`finalized`,e,t)}",
            "Promise.all([proof.getEnforcementToken(t,{forceSync:!0}),turn.getEnforcementToken(t)])",
            "client.safePost(`/sentinel/chat-requirements/prepare`);",
            "function hb(e,t,n,r,i,a){let o={};return e?.token?o[`OpenAI-Sentinel-Chat-Requirements-Token`]}",
            "export{fin as finalizeRequirements,proof as proofManager,turn as turnstileManager,client as requestClient,hb as buildSentinelHeaders}"
        );
        let c = parse_chat_gpt_web_first_party_module_contract(src).unwrap();
        assert_eq!(c.finalize_requirements, "finalizeRequirements");
        assert_eq!(c.proof_manager, "proofManager");
        assert_eq!(c.build_sentinel_headers, "buildSentinelHeaders");
        let missing = parse_chat_gpt_web_first_party_module_contract("nothing");
        assert!(missing.unwrap_err().contains("contract was not found"));
    }

    #[test]
    fn parse_partial_contract_best_effort() {
        let src = "client.safePost(`/sentinel/chat-requirements/prepare`)";
        let v = parse_partial_contract(src);
        assert_eq!(v["requestClient"], "client");
    }

    #[test]
    fn direct_model_mapping() {
        assert_eq!(
            direct_model(&json!({"kind": "free", "thinkEnabled": true})),
            json!({"model": "auto", "reason": true})
        );
        assert_eq!(
            direct_model(&json!({"kind": "picker", "modelLabel": "GPT-5.5", "effortIndex": 4})),
            json!({"model": "gpt-5-5-pro", "reason": false})
        );
        assert_eq!(
            direct_model(&json!({"kind": "picker", "modelLabel": "GPT-5.6 Sol", "effortIndex": 2})),
            json!({"model": "gpt-5-6", "reason": true})
        );
    }

    #[test]
    fn bridge_failure_ranking() {
        let signals = vec![
            BridgeFailureSignal { kind: "pageerror".into(), detail: "boom".into() },
            BridgeFailureSignal { kind: "csp".into(), detail: "script-src blocked x".into() },
        ];
        let s = describe_bridge_load_failure(&signals);
        assert!(s.contains("csp: script-src blocked x"), "{s}");
        assert!(describe_bridge_load_failure(&[]).contains("no CSP violation"));
    }
}
