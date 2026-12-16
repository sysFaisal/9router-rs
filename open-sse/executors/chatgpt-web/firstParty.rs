//! Port dari 9router `open-sse/executors/chatgpt-web/firstParty.js` (988 baris).
//!
//! Fungsi murni (parse kontrak modul dari source bundle, koleksi kandidat
//! aset, describe kegagalan bridge, `directModel`) diport 1:1; regex kontrak
//! direplikasi manual sebagai pencocokan string (tanpa crate regex).
//!
//! Jalur page nyata berjalan lewat CDP (`*_on_page`, `CdpContextHandle`
//! `evaluate`/`evaluate_with_arg` dari browserPool): probe bridge-ready,
//! discovery aset + parse kontrak, install bridge via dynamic `import()`,
//! lalu satu driver turn in-page yang meniru langkah upstream
//! (register → upload → process → draft → headers → submit → read).
//! API page-less (`ensure_first_party_bridge`/
//! `execute_chat_gpt_web_first_party_turn`/`abort_chat_gpt_web_first_party_turn`)
//! tetap fail-closed — tidak pernah sukses palsu.
//!
//! ponytail (batas port CDP, upgrade path dicatat di sini):
//! - Fetch source aset in-page di-slice 4MB (asal fetch penuh 24MB di Node
//!   lalu regex atas seluruh source) — regex kontrak di Rust bisa melewatkan
//!   marker/export block di luar slice. Upgrade: pencarian marker in-page
//!   yang mengembalikan snippet saja.
//! - Install bridge memakai dynamic `import(url)` (asal: blob `<script
//!   type=module>` + listener CSP/requestfailed/pageerror Playwright); di
//!   CDP tidak ada collector sinyal itu, error install dibungkus
//!   `describe_bridge_load_failure` dengan sinyal `pageerror` dari error
//!   evaluate yang sudah disanitasi W1.
//! - `parse_partial_contract` port Rust belum punya field integrity
//!   (`resolveIntegrity*`), jadi cabang resolver di JS install/driver ada
//!   tapi tak terjangkau dari discovery Rust; hanya cabang legacy yang jalan.
//! - Upload attachment (asal fetch PUT dari Node) kini fetch in-page —
//!   berisiko CORS ke host upload. Upgrade: pisah driver jadi
//!   register (page) → PUT (Rust) → process/submit (page).
//! - Lock per-page di map statis tidak pernah dievict (padanan WeakMap
//!   upstream); alamat `Arc` yang dipakai ulang hanya berbagi lock — aman.
//! - Input JSON hanya lewat serialisasi arg `evaluate_with_arg` (W1), tidak
//!   pernah string-concat; source JS adalah konstanta Rust dengan hanya
//!   window-key/response-limit ter-serialize yang diinterpolasi. Nilai
//!   prompt/attachment/cookie tidak pernah di-log di modul ini.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value as JsonValue};

use crate::open_sse_services_browser_pool::CdpContextHandle;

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
/// `DEFAULT_TURN_TIMEOUT_MS` asal (`browserSession.js:13`) — deadline in-page
/// driver saat pemanggil tidak memberi timeout eksplisit.
pub const DEFAULT_TURN_TIMEOUT_MS: u64 = 180_000;
/// Batas slice source aset yang dikembalikan fetch in-page via CDP.
/// Asal fetch penuh sampai `MAX_ASSET_SOURCE_BYTES` (24MB) di Node; lewat
/// CDP `returnByValue` teks penuh berisiko membengkak — discovery hanya
/// butuh marker kontrak, jadi cap 4MB di dalam page (deviasi terdokumentasi
/// di header modul).
pub const ASSET_FETCH_SLICE_BYTES: usize = 4_000_000;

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

// ---------------------------------------------------------------------------
// Jalur page via CDP (browserPool `CdpContextHandle`)
//
// Source JS di bawah adalah konstanta string Rust. Satu-satunya interpolasi
// adalah window-key (konstanta ASCII dari file ini, lewat serialisasi JSON)
// dan limit numerik — input pemanggil tidak pernah masuk ke source, hanya
// lewat arg `evaluate_with_arg` yang diserialisasi W1.
// ---------------------------------------------------------------------------

/// Probe `window[BRIDGE_KEY]`-ready asal (`ensureFirstPartyBridge`):
/// `(key) => typeof root[key] === "object" && root[key] !== null`.
pub const BRIDGE_READY_FN_SOURCE: &str =
    r##"(key) => typeof globalThis[key] === "object" && globalThis[key] !== null"##;

/// Probe kandidat aset asal (`collectPageAssetCandidates`): resource entries
/// + modulepreload links. Script `src` ditambahkan ke resourceUrls (filter
/// origin/path di Rust menyaringnya) supaya chunk yang belum masuk
/// performance entries tetap terjangkau.
pub const COLLECT_PAGE_ASSET_CANDIDATES_EXPR: &str = r##"({modulePreloadUrls: Array.from(document.querySelectorAll('link[rel="modulepreload"][href]'), (link) => link.href), resourceUrls: [...performance.getEntriesByType("resource").map((entry) => entry.name), ...Array.from(document.querySelectorAll("script[src]"), (script) => script.src)]})"##;

/// Fetch source aset in-page (`readAssetSource` asal berjalan di Node):
/// `async (url) => {ok, status, text, error}` dengan abort timeout dan
/// slice `ASSET_FETCH_SLICE_BYTES` (lihat deviasi di header modul).
const ASSET_FETCH_FN_TEMPLATE: &str = r##"async (__arg) => {
  const url = __arg;
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), __ASSET_TIMEOUT_MS__);
  try {
    const response = await fetch(url, {credentials: "include", signal: controller.signal});
    const declared = Number(response.headers.get("content-length") ?? "0");
    if (Number.isFinite(declared) && declared > __MAX_ASSET_BYTES__) {
      return {ok: false, status: response.status, text: "", error: "size"};
    }
    const reader = response.body?.getReader?.();
    if (!reader) {
      return {ok: false, status: response.status, text: "", error: "load"};
    }
    const decoder = new TextDecoder();
    let text = "";
    let total = 0;
    try {
      for (;;) {
        const {done, value} = await reader.read();
        if (done) break;
        if (!value) continue;
        total += value.byteLength;
        if (total > __MAX_ASSET_BYTES__) {
          await reader.cancel().catch(() => {});
          return {ok: false, status: response.status, text: "", error: "size"};
        }
        text += decoder.decode(value, {stream: true});
      }
      text += decoder.decode();
    } finally {
      try { reader.releaseLock(); } catch {}
    }
    if (!response.ok) {
      return {ok: false, status: response.status, text: "", error: "load"};
    }
    return {ok: response.ok, status: response.status, text: text.slice(0, __SLICE_BYTES__), error: null};
  } catch {
    return {ok: false, status: 0, text: "", error: "load"};
  } finally {
    clearTimeout(timer);
  }
}"##;

/// Source fetch aset dengan konstanta asal terinterpolasi (angka + timeout).
pub fn asset_fetch_fn_source() -> String {
    ASSET_FETCH_FN_TEMPLATE
        .replace("__ASSET_TIMEOUT_MS__", &ASSET_FETCH_TIMEOUT_MS.to_string())
        .replace("__MAX_ASSET_BYTES__", &MAX_ASSET_SOURCE_BYTES.to_string())
        .replace("__SLICE_BYTES__", &ASSET_FETCH_SLICE_BYTES.to_string())
}

/// Install bridge asal (`buildBridgeModuleSource` + blob `<script module>`):
/// dynamic `import(assetUrl)` lalu assign `window[bridgeKey]`. Cabang
/// resolver meniru logika webpack-factory asal persis; saat ini tak
/// terjangkau karena kontrak Rust tak punya field integrity (header modul).
pub const BRIDGE_INSTALL_FN_SOURCE: &str = r##"async (__arg) => {
  const assetUrl = __arg.assetUrl;
  const names = __arg.contract;
  const bridgeKey = __arg.bridgeKey;
  const root = globalThis;
  if (typeof root[bridgeKey] === "object" && root[bridgeKey] !== null) return true;
  const upstream = await import(assetUrl);
  if (names.resolveIntegrity && names.resolveIntegrityModule) {
    const modules = upstream.__webpack_modules__;
    const factory = modules?.[names.resolveIntegrityModule];
    if (typeof factory !== "function") throw new Error("ChatGPT integrity module factory is unavailable");
    const exports = {};
    const requireShim = (id) => {
      if (id === "TI" || id === "DD") return {a: () => crypto.randomUUID()};
      const real = modules[id];
      if (typeof real === "function") {
        const nested = {};
        real({}, nested, requireShim);
        return nested;
      }
      throw new Error("Unsupported ChatGPT integrity dependency: " + id);
    };
    requireShim.d = (target, definitions) => {
      for (const [name, getter] of Object.entries(definitions)) {
        Object.defineProperty(target, name, {enumerable: true, get: getter});
      }
    };
    factory({}, exports, requireShim);
    const resolveIntegrity = exports[names.resolveIntegrity];
    if (typeof resolveIntegrity !== "function") throw new Error("ChatGPT integrity resolver is unavailable");
    const sessionPromise = fetch("/api/auth/session", {credentials: "include"}).then(async (response) => {
      if (!response.ok) throw new Error("ChatGPT browser session is unavailable");
      return response.json();
    });
    const requestClient = {
      safePost: async (path, options = {}) => {
        const headers = new Headers(options.additionalHeaders || {});
        const session = await sessionPromise;
        if (typeof session?.accessToken === "string" && session.accessToken) {
          headers.set("Authorization", "Bearer " + session.accessToken);
        }
        headers.set("Accept", "application/json");
        if (!headers.has("Content-Type")) headers.set("Content-Type", "application/json");
        const body = typeof options.requestBody === "string" ? options.requestBody : JSON.stringify(options.requestBody ?? {});
        const response = await fetch("/backend-api" + path, {
          method: "POST", credentials: "include", headers, body, signal: options.signal
        });
        if (options.skipJsonTransform) return response;
        if (!response.ok) throw new Error("ChatGPT request failed with status " + response.status);
        return response.json();
      }
    };
    root[bridgeKey] = {requestClient, resolveIntegrity};
  } else {
    root[bridgeKey] = {
      finalizeRequirements: upstream[names.finalizeRequirements],
      proofManager: upstream[names.proofManager],
      turnstileManager: upstream[names.turnstileManager],
      requestClient: upstream[names.requestClient],
      buildSentinelHeaders: upstream[names.buildSentinelHeaders],
      resolveIntegrity: names.resolveIntegrity ? upstream[names.resolveIntegrity] : undefined
    };
  }
  return typeof root[bridgeKey] === "object" && root[bridgeKey] !== null;
}"##;

/// Arg install bridge: `{assetUrl, bridgeKey, contract}` (camelCase asal).
pub fn build_bridge_install_arg(asset_url: &str, contract: &FirstPartyModuleContract) -> JsonValue {
    json!({
        "assetUrl": asset_url,
        "bridgeKey": FIRST_PARTY_BRIDGE_KEY,
        "contract": {
            "finalizeRequirements": contract.finalize_requirements,
            "proofManager": contract.proof_manager,
            "turnstileManager": contract.turnstile_manager,
            "requestClient": contract.request_client,
            "buildSentinelHeaders": contract.build_sentinel_headers,
        },
    })
}

/// Abort turn asal: `store?.[requestId]?.abort()`. Store driver kini
/// `{controller, timer}` (deadline in-page); unwrap ke controller-nya.
/// Bentuk Map (`store.get`) dan controller polos lama juga ditoleransi.
pub const ABORT_TURN_FN_SOURCE: &str = r##"(__arg) => {
  const root = globalThis;
  const store = root[__arg.abortKey];
  const entry = store && typeof store.get === "function"
    ? store.get(__arg.requestId)
    : store?.[__arg.requestId];
  const controller = entry && typeof entry === "object" && "controller" in entry
    ? entry.controller
    : entry;
  controller?.abort();
}"##;

/// Cleanup request asal (`cleanupRequest`): clear timer deadline bila ada,
/// lalu hapus entri abort/request store.
pub const CLEANUP_REQUEST_FN_SOURCE: &str = r##"(__arg) => {
  const root = globalThis;
  const abortStore = root[__arg.abortKey];
  const requestStore = root[__arg.requestKey];
  const entry = abortStore && typeof abortStore.get === "function"
    ? abortStore.get(__arg.requestId)
    : abortStore?.[__arg.requestId];
  if (entry && typeof entry === "object" && entry.timer) clearTimeout(entry.timer);
  if (abortStore && typeof abortStore.delete === "function") abortStore.delete(__arg.requestId);
  else delete abortStore?.[__arg.requestId];
  if (requestStore && typeof requestStore.delete === "function") requestStore.delete(__arg.requestId);
  else delete requestStore?.[__arg.requestId];
}"##;

/// Driver turn in-page: seluruh langkah asal yang in-page (`registerAttachments`
/// → upload → `processRegisteredAttachments` → `storeConversationDraft` →
/// `storeConversationHeaders` → `submitConversationRequest` →
/// `readConversationResponse`) digabung satu evaluate, mengembalikan
/// `{text}`. Upload PUT yang asal dari Node kini in-page (batas di header).
const TURN_DRIVER_FN_TEMPLATE: &str = r##"async (__arg) => {
  const input = (__arg && __arg.input) || {};
  const requestId = __arg.requestId;
  const bridgeKey = __BRIDGE_KEY_JSON__;
  const abortKey = __ABORT_KEY_JSON__;
  const requestKey = __REQUEST_KEY_JSON__;
  const responseLimit = __RESPONSE_LIMIT__;
  const root = globalThis;
  const bridge = root[bridgeKey];
  if (typeof bridge?.requestClient?.safePost !== "function") {
    throw new Error("ChatGPT Web first-party request client is unavailable");
  }
  const abortStore = (root[abortKey] ??= {});
  const controller = new AbortController();
  // ponytail: deadline in-page meniru race timeout JS di Node dan tetap
  // menjadi backstop. Abort eksternal dari Rust kini bisa menyela lewat
  // evaluate CDP konkuren (dispatcher browserPool, evaluate_abort); bila
  // future Rust dibatalkan tokio (timeout sesi), page dipensiunkan
  // browserSession (cleanup_force).
  const timer = __arg.timeoutMs ? setTimeout(() => controller.abort(), __arg.timeoutMs) : null;
  abortStore[requestId] = {controller, timer};
  const requestStore = (root[requestKey] ??= {});
  const attachmentBytes = (data) => {
    if (Array.isArray(data)) return Uint8Array.from(data);
    if (data && typeof data === "object") {
      if (Array.isArray(data.data)) return Uint8Array.from(data.data);
      const values = Object.values(data);
      if (values.length && values.every((value) => typeof value === "number")) return Uint8Array.from(values);
    }
    if (typeof data === "string") {
      const b64 = data.includes(",") ? data.slice(data.indexOf(",") + 1) : data;
      const bin = atob(b64);
      const out = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
      return out;
    }
    return new Uint8Array(0);
  };
  const directModel = (selection) => {
    const s = selection || {};
    if (s.kind === "free") return {model: "auto", reason: !!s.thinkEnabled};
    const base = s.modelLabel === "GPT-5.6 Sol" ? "gpt-5-6" : "gpt-5-5";
    if (s.effortIndex === 4) return {model: `${base}-pro`, reason: false};
    return {model: base, reason: s.effortIndex > 0};
  };
  try {
    const attachments = Array.isArray(input.attachments) ? input.attachments : [];
    const registered = [];
    for (const attachment of attachments) {
      const useCase = attachment.kind === "image" ? "multimodal" : "my_files";
      const response = await bridge.requestClient.safePost("/files", {
        requestBody: {
          file_name: attachment.name,
          file_size: attachment.size,
          use_case: useCase,
          timezone_offset_min: new Date().getTimezoneOffset(),
          reset_rate_limits: false,
          supports_direct_azure_multipart: true,
          mime_type: attachment.mimeType,
          entry_surface: "chat_composer",
          selection_method: "file_picker",
          client_resolved_mime_type: attachment.mimeType,
          mime_resolution_source: "filename_extension",
          store_in_library: false
        },
        signal: controller.signal
      });
      let payload = response;
      if (response instanceof Response) {
        if (!response.ok) {
          const status = response.status;
          await response.body?.cancel().catch(() => {});
          throw new Error(`ChatGPT Web file registration failed with status ${status}`);
        }
        payload = await response.json();
      }
      if (!payload || typeof payload !== "object" || typeof payload.file_id !== "string" || typeof payload.upload_url !== "string") {
        throw new Error("ChatGPT Web file registration returned an invalid response");
      }
      registered.push({fileId: payload.file_id, uploadUrl: payload.upload_url, attachment});
    }
    for (const item of registered) {
      const url = new URL(item.uploadUrl);
      if (url.protocol !== "https:" || !/(?:^|\.)oaiusercontent\.com$/i.test(url.hostname)) {
        throw new Error("ChatGPT Web returned an invalid upload destination");
      }
      const upload = await fetch(url.toString(), {
        method: "PUT",
        headers: {
          Accept: "application/json, text/plain, */*",
          "Content-Type": item.attachment.mimeType,
          "x-ms-blob-type": "BlockBlob",
          "x-ms-version": "2020-04-08"
        },
        body: attachmentBytes(item.attachment.data),
        signal: controller.signal
      });
      if (!upload.ok) throw new Error(`ChatGPT Web attachment upload failed with status ${upload.status}`);
    }
    const browserRegistered = registered.map(({attachment, fileId}) => ({
      fileId,
      kind: attachment.kind,
      mimeType: attachment.mimeType,
      name: attachment.name,
      size: attachment.size,
      width: attachment.width,
      height: attachment.height
    }));
    for (const item of browserRegistered) {
      const useCase = item.kind === "image" ? "multimodal" : "my_files";
      const processResponse = await bridge.requestClient.safePost("/files/process_upload_stream", {
        requestBody: {
          file_id: item.fileId,
          use_case: useCase,
          index_for_retrieval: item.kind !== "image",
          file_name: item.name,
          entry_surface: "chat_composer",
          metadata: {
            store_in_library: false,
            is_temporary_chat: true,
            library_eligibility_reason: "eligible",
            is_project_thread: false
          }
        },
        signal: controller.signal,
        skipJsonTransform: true
      });
      if (processResponse instanceof Response) {
        const status = processResponse.status;
        const ok = processResponse.ok;
        await processResponse.text();
        if (!ok) throw new Error(`ChatGPT Web file processing failed with status ${status}`);
      }
    }
    const mode = directModel(input.selection);
    const prompt = input.prompt;
    const pluginHints = Array.isArray(input.pluginHints) ? input.pluginHints : [];
    {
      const images = browserRegistered.filter((item) => item.kind === "image");
      const draftAttachments = browserRegistered.map((item) => ({
        id: item.fileId,
        size: item.size,
        name: item.name,
        mime_type: item.mimeType,
        ...(item.kind === "image" ? {width: item.width, height: item.height} : {non_library_my_files_injest_upload: true}),
        source: "local",
        is_big_paste: false
      }));
      const systemHints = [...(mode.reason ? ["reason"] : []), ...pluginHints];
      const metadata = {
        ...(systemHints.length ? {system_hints: systemHints} : {}),
        ...(draftAttachments.length ? {attachments: draftAttachments} : {}),
        serialization_metadata: {custom_symbol_offsets: []}
      };
      const content = images.length
        ? {
            content_type: "multimodal_text",
            parts: [
              ...images.map((item) => ({
                content_type: "image_asset_pointer",
                asset_pointer: `sediment://${item.fileId}`,
                size_bytes: item.size,
                width: item.width,
                height: item.height
              })),
              prompt
            ]
          }
        : {content_type: "text", parts: [prompt]};
      requestStore[requestId] = {
        body: {
          action: "next",
          messages: [{
            id: crypto.randomUUID(),
            author: {role: "user"},
            create_time: Date.now() / 1000,
            content,
            metadata
          }],
          parent_message_id: "client-created-root",
          model: mode.model,
          timezone_offset_min: new Date().getTimezoneOffset(),
          timezone: Intl.DateTimeFormat().resolvedOptions().timeZone,
          history_and_training_disabled: true,
          conversation_mode: {kind: "primary_assistant"},
          system_hints: systemHints,
          supports_buffering: true,
          supported_encodings: ["v1"]
        }
      };
    }
    {
      const draft = requestStore[requestId];
      const legacyBridgeReady = [
        bridge?.finalizeRequirements,
        bridge?.proofManager?.getEnforcementToken,
        bridge?.turnstileManager?.getEnforcementToken,
        bridge?.buildSentinelHeaders
      ].every((member) => typeof member === "function");
      const resolverReady =
        typeof bridge?.resolveIntegrity === "function" &&
        typeof bridge?.requestClient?.safePost === "function";
      if (!legacyBridgeReady && !resolverReady) {
        throw new Error("ChatGPT Web first-party challenge bridge is incomplete");
      }
      if (!controller || !draft) throw new Error("ChatGPT Web request scope is unavailable");
      if (resolverReady) {
        const integrity = await bridge.resolveIntegrity(async (proof) =>
          bridge.requestClient.safePost("/sentinel/chat-requirements/prepare", {
            requestBody: {p: proof},
            signal: controller.signal
          })
        );
        draft.additionalHeaders = integrity?.headers ?? {};
      } else {
        const requirements = await bridge.finalizeRequirements(false, "none");
        if (controller.signal.aborted) throw new DOMException("Aborted", "AbortError");
        const [proof, turnstile] = await Promise.all([
          bridge.proofManager.getEnforcementToken(requirements, {forceSync: true}),
          bridge.turnstileManager.getEnforcementToken(requirements)
        ]);
        draft.additionalHeaders = bridge.buildSentinelHeaders(requirements, turnstile, proof, null, null, null);
      }
    }
    let response;
    {
      const draft = requestStore[requestId];
      if (typeof bridge.requestClient?.safePost !== "function" || !controller || !draft) {
        throw new Error("ChatGPT Web conversation request scope is unavailable");
      }
      response = await bridge.requestClient.safePost("/f/conversation", {
        requestBody: draft.body,
        additionalHeaders: draft.additionalHeaders,
        signal: controller.signal,
        skipJsonTransform: true
      });
      if (!(response instanceof Response)) {
        throw new Error("ChatGPT Web conversation returned an invalid response");
      }
      if (!response.ok) {
        const status = response.status;
        let detail = "";
        try {
          const payload = await response.json();
          const nested =
            payload.detail && typeof payload.detail === "object"
              ? payload.detail
              : payload.error && typeof payload.error === "object"
                ? payload.error
                : payload;
          const candidate = nested.code ?? nested.message ?? nested.type;
          if (typeof candidate === "string") detail = candidate.slice(0, 160);
        } catch {
          await response.body?.cancel().catch(() => {});
        }
        throw new Error(`ChatGPT Web conversation failed with status ${status}${detail ? ` (${detail})` : ""}`);
      }
    }
    const reader = response.body?.getReader();
    if (!reader) throw new Error("ChatGPT Web conversation returned an empty stream");
    const decoder = new TextDecoder();
    const chunks = [];
    let total = 0;
    try {
      for (;;) {
        const {done, value} = await reader.read();
        if (done) break;
        if (!value) continue;
        total += value.byteLength;
        if (total > responseLimit) {
          await reader.cancel().catch(() => {});
          throw new Error("ChatGPT Web conversation response exceeded the size limit");
        }
        chunks.push(decoder.decode(value, {stream: true}));
      }
      chunks.push(decoder.decode());
    } finally {
      try {
        reader.releaseLock();
      } catch {}
    }
    return {text: chunks.join("")};
  } finally {
    if (timer) clearTimeout(timer);
    delete abortStore?.[requestId];
    delete requestStore?.[requestId];
  }
}"##;

fn serialized_key(key: &str) -> String {
    serde_json::to_string(key).unwrap_or_else(|_| "\"\"".to_string())
}

/// Source driver turn dengan window-key ter-serialize JSON + response limit
/// asal yang diinterpolasi. Input pemanggil tidak disentuh di sini.
pub fn turn_driver_fn_source() -> String {
    TURN_DRIVER_FN_TEMPLATE
        .replace(
            "__BRIDGE_KEY_JSON__",
            &serialized_key(FIRST_PARTY_BRIDGE_KEY),
        )
        .replace("__ABORT_KEY_JSON__", &serialized_key(FIRST_PARTY_ABORT_KEY))
        .replace(
            "__REQUEST_KEY_JSON__",
            &serialized_key(FIRST_PARTY_REQUEST_KEY),
        )
        .replace(
            "__RESPONSE_LIMIT__",
            &MAX_CONVERSATION_RESPONSE_BYTES.to_string(),
        )
}

/// Arg driver turn persis kontrak tugas: `{input, requestId}` (+ deadline
/// in-page `timeoutMs`; `None`/0 memakai `DEFAULT_TURN_TIMEOUT_MS` asal).
pub fn build_turn_driver_arg(input: &JsonValue, request_id: &str) -> JsonValue {
    build_turn_driver_arg_with_timeout(input, request_id, None)
}

pub fn build_turn_driver_arg_with_timeout(
    input: &JsonValue,
    request_id: &str,
    timeout_ms: Option<u64>,
) -> JsonValue {
    let effective = timeout_ms.filter(|v| *v > 0).unwrap_or(DEFAULT_TURN_TIMEOUT_MS);
    json!({"input": input, "requestId": request_id, "timeoutMs": effective})
}

// Satu titik adaptasi ke signature W1 (`evaluate`/`evaluate_with_arg`).
async fn eval_expr(page: &CdpContextHandle, expr: String) -> Result<JsonValue, String> {
    page.evaluate(expr).await
}

async fn eval_with_arg(
    page: &CdpContextHandle,
    fn_source: String,
    arg: JsonValue,
) -> Result<JsonValue, String> {
    page.evaluate_with_arg(fn_source, arg).await
}

/// Padanan `contractCache` asal: kontrak penuh per asset URL.
fn contract_cache() -> &'static std::sync::Mutex<HashMap<String, FirstPartyModuleContract>> {
    static CACHE: OnceLock<std::sync::Mutex<HashMap<String, FirstPartyModuleContract>>> =
        OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

/// Padanan `lastKnownModuleAssetUrl` asal.
fn last_known_module_asset_url() -> &'static std::sync::Mutex<Option<String>> {
    static LAST: OnceLock<std::sync::Mutex<Option<String>>> = OnceLock::new();
    LAST.get_or_init(|| std::sync::Mutex::new(None))
}

/// Padanan `pageRequestTails` WeakMap asal: mutex per alamat `Arc` page.
/// Entri tidak dievict (lihat header modul) — reuse alamat hanya berbagi lock.
fn page_turn_lock(page: &Arc<CdpContextHandle>) -> Arc<tokio::sync::Mutex<()>> {
    static LOCKS: OnceLock<std::sync::Mutex<HashMap<usize, Arc<tokio::sync::Mutex<()>>>>> =
        OnceLock::new();
    let locks = LOCKS.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
    let key = Arc::as_ptr(page) as usize;
    locks
        .lock()
        .unwrap()
        .entry(key)
        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

async fn bridge_ready(page: &CdpContextHandle) -> Result<bool, String> {
    let value = eval_with_arg(
        page,
        BRIDGE_READY_FN_SOURCE.to_string(),
        json!(FIRST_PARTY_BRIDGE_KEY),
    )
    .await?;
    Ok(value.as_bool() == Some(true))
}

/// `collectPageAssetCandidates(page)` asal via probe CDP.
async fn collect_page_asset_candidates(page: &CdpContextHandle) -> Result<Vec<String>, String> {
    let value = eval_expr(page, COLLECT_PAGE_ASSET_CANDIDATES_EXPR.to_string()).await?;
    let resources: Vec<&str> = value
        .get("resourceUrls")
        .and_then(JsonValue::as_array)
        .map(|items| items.iter().filter_map(JsonValue::as_str).collect())
        .unwrap_or_default();
    let preloads: Vec<&str> = value
        .get("modulePreloadUrls")
        .and_then(JsonValue::as_array)
        .map(|items| items.iter().filter_map(JsonValue::as_str).collect())
        .unwrap_or_default();
    Ok(collect_chat_gpt_web_first_party_asset_candidates(
        &resources, &preloads,
    ))
}

/// State `discoverFirstPartyModule` asal.
struct DiscoveryState {
    queue: Vec<String>,
    visited: HashSet<String>,
    index: usize,
    last_error: Option<String>,
    partial: HashMap<String, String>,
    partial_keys: Vec<String>,
    symbol_asset_urls: HashMap<String, String>,
}

impl DiscoveryState {
    fn queue_push(&mut self, url: String) {
        if !self.visited.contains(&url) && !self.queue[self.index..].contains(&url) {
            self.queue.push(url);
        }
    }
}

fn merge_partial_contract(state: &mut DiscoveryState, partial: &JsonValue, asset_url: &str) {
    if let Some(obj) = partial.as_object() {
        for (key, value) in obj {
            if let Some(text) = value.as_str() {
                if !state.partial.contains_key(key) {
                    state.partial.insert(key.clone(), text.to_string());
                    state
                        .symbol_asset_urls
                        .insert(key.clone(), asset_url.to_string());
                    state.partial_keys.push(key.clone());
                }
            }
        }
    }
}

/// Fetch source aset in-page, map error ke string `readAssetSource` asal.
async fn fetch_asset_source_in_page(
    page: &CdpContextHandle,
    asset_url: &str,
) -> Result<String, String> {
    let value = eval_with_arg(page, asset_fetch_fn_source(), json!(asset_url)).await?;
    if value.get("ok").and_then(JsonValue::as_bool) != Some(true) {
        return Err(match value.get("error").and_then(JsonValue::as_str) {
            Some("size") => "ChatGPT Web first-party asset exceeded the size limit".to_string(),
            _ => "ChatGPT Web first-party asset could not be loaded".to_string(),
        });
    }
    value
        .get("text")
        .and_then(JsonValue::as_str)
        .map(str::to_string)
        .ok_or_else(|| "ChatGPT Web first-party asset could not be loaded".to_string())
}

/// `inspectFirstPartyAsset` asal (subset legacy; lihat header modul soal
/// field integrity). Mengembalikan `(assetUrl, contract)` bila ketemu.
async fn inspect_first_party_asset(
    page: &CdpContextHandle,
    candidate: &str,
    state: &mut DiscoveryState,
) -> Option<(String, FirstPartyModuleContract)> {
    let asset_url = match require_chat_gpt_asset_url(candidate) {
        Ok(url) => url,
        Err(e) => {
            state.last_error = Some(e);
            return None;
        }
    };
    if state.visited.contains(&asset_url) {
        return None;
    }
    state.visited.insert(asset_url.clone());

    if let Some(cached) = contract_cache().lock().unwrap().get(&asset_url).cloned() {
        return Some((asset_url, cached));
    }

    let source = match fetch_asset_source_in_page(page, &asset_url).await {
        Ok(source) => source,
        Err(e) => {
            state.last_error = Some(e);
            return None;
        }
    };

    match parse_chat_gpt_web_first_party_module_contract(&source) {
        Ok(contract) => {
            contract_cache()
                .lock()
                .unwrap()
                .insert(asset_url.clone(), contract.clone());
            *last_known_module_asset_url().lock().unwrap() = Some(asset_url.clone());
            Some((asset_url, contract))
        }
        Err(parse_error) => {
            let partial = parse_partial_contract(&source);
            merge_partial_contract(state, &partial, &asset_url);

            // Syarat sintesis asal subset legacy: requestClient + (finalize +
            // proof + buildSentinel); turnstile fallback ke proof seperti asal.
            let has = |key: &str| state.partial.contains_key(key);
            if has("requestClient")
                && has("finalizeRequirements")
                && has("proofManager")
                && has("buildSentinelHeaders")
            {
                let proof = state.partial["proofManager"].clone();
                let contract = FirstPartyModuleContract {
                    finalize_requirements: state.partial["finalizeRequirements"].clone(),
                    proof_manager: proof.clone(),
                    turnstile_manager: state
                        .partial
                        .get("turnstileManager")
                        .cloned()
                        .unwrap_or(proof),
                    request_client: state.partial["requestClient"].clone(),
                    build_sentinel_headers: state.partial["buildSentinelHeaders"].clone(),
                };
                let primary = state
                    .symbol_asset_urls
                    .get("finalizeRequirements")
                    .cloned()
                    .unwrap_or_else(|| asset_url.clone());
                *last_known_module_asset_url().lock().unwrap() = Some(primary.clone());
                return Some((primary, contract));
            }

            state.last_error = Some(if state.partial_keys.is_empty() {
                parse_error.clone()
            } else {
                format!(
                    "ChatGPT module discovery incomplete: found {}",
                    state.partial_keys.join(", ")
                )
            });
            for reference in extract_chat_gpt_web_first_party_asset_references(&source, &asset_url)
            {
                state.queue_push(reference);
            }
            None
        }
    }
}

/// `discoverFirstPartyModule(page)` asal via CDP.
async fn discover_first_party_module(
    page: &CdpContextHandle,
) -> Result<(String, FirstPartyModuleContract), String> {
    let mut state = DiscoveryState {
        queue: Vec::new(),
        visited: HashSet::new(),
        index: 0,
        last_error: None,
        partial: HashMap::new(),
        partial_keys: Vec::new(),
        symbol_asset_urls: HashMap::new(),
    };
    if let Some(known) = last_known_module_asset_url().lock().unwrap().clone() {
        state.queue_push(known);
    }
    let deadline = Instant::now() + Duration::from_millis(MODULE_DISCOVERY_TIMEOUT_MS);

    while Instant::now() <= deadline && state.visited.len() < MAX_DISCOVERY_ASSETS {
        for candidate in collect_page_asset_candidates(page).await? {
            state.queue_push(candidate);
        }
        while state.index < state.queue.len() && state.visited.len() < MAX_DISCOVERY_ASSETS {
            let candidate = state.queue[state.index].clone();
            state.index += 1;
            if let Some(found) = inspect_first_party_asset(page, &candidate, &mut state).await {
                return Ok(found);
            }
        }
        if Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(MODULE_DISCOVERY_POLL_MS)).await;
        }
    }
    // Asal melempar string tetap ini; `last_error` hanya internal discovery.
    Err("ChatGPT Web first-party request module was not loaded".to_string())
}

/// `ensureFirstPartyBridge(page)` asal via CDP: probe ready, discovery,
/// install dynamic import. Kegagalan install dibungkus
/// `describe_bridge_load_failure` seperti asal (tanpa collector CSP/
/// requestfailed/pageerror Playwright — lihat header modul).
pub async fn ensure_first_party_bridge_on_page(page: Arc<CdpContextHandle>) -> Result<(), String> {
    if bridge_ready(&page).await? {
        return Ok(());
    }
    let (asset_url, contract) = discover_first_party_module(&page).await?;
    let installed = eval_with_arg(
        &page,
        BRIDGE_INSTALL_FN_SOURCE.to_string(),
        build_bridge_install_arg(&asset_url, &contract),
    )
    .await;
    match installed {
        Ok(value) if value.as_bool() == Some(true) => Ok(()),
        Ok(_) => Err(describe_bridge_load_failure(&[BridgeFailureSignal {
            kind: "pageerror".to_string(),
            detail: "ChatGPT Web first-party bridge did not initialize".to_string(),
        }])),
        Err(e) => {
            let signals = if e.trim().is_empty() || e == "no in-page reason" {
                Vec::new()
            } else {
                vec![BridgeFailureSignal {
                    kind: "pageerror".to_string(),
                    detail: e,
                }]
            };
            Err(describe_bridge_load_failure(&signals))
        }
    }
}

/// `executeChatGptWebFirstPartyTurn(page, input, options)` asal via CDP.
/// `input` berbentuk `{prompt, attachments, selection, pluginHints}` seperti
/// yang dibangun `browserSession.submitPrompt` asal.
pub async fn execute_chat_gpt_web_first_party_turn_on_page(
    page: Arc<CdpContextHandle>,
    input: &JsonValue,
    timeout_ms: Option<u64>,
) -> Result<String, String> {
    let request_id = uuid::Uuid::new_v4().to_string();
    execute_chat_gpt_web_first_party_turn_on_page_with_id(page, input, &request_id, timeout_ms)
        .await
}

/// Varian dengan `requestId` eksplisit (padanan `options.requestId` asal)
/// supaya pemanggil bisa memanggil abort di tengah turn. `timeout_ms`
/// dipasang sebagai deadline in-page di driver (`None` = default asal).
pub async fn execute_chat_gpt_web_first_party_turn_on_page_with_id(
    page: Arc<CdpContextHandle>,
    input: &JsonValue,
    request_id: &str,
    timeout_ms: Option<u64>,
) -> Result<String, String> {
    // `runSerialized` asal: satu turn per page, kunci dipegang seluruh turn
    // (termasuk ensure + cleanup).
    let turn_lock = page_turn_lock(&page);
    let _guard = turn_lock.lock().await;
    let result = async {
        ensure_first_party_bridge_on_page(page.clone()).await?;
        let value = eval_with_arg(
            &page,
            turn_driver_fn_source(),
            build_turn_driver_arg_with_timeout(input, request_id, timeout_ms),
        )
        .await?;
        match value.get("text").and_then(JsonValue::as_str) {
            Some(text) if text.len() <= MAX_CONVERSATION_RESPONSE_BYTES => Ok(text.to_string()),
            Some(_) => Err("ChatGPT Web conversation response exceeded the size limit".to_string()),
            None => Err("ChatGPT Web conversation returned an invalid response".to_string()),
        }
    }
    .await;
    // `cleanupRequest` asal di `finally`: best-effort, error ditelan.
    let _ = eval_with_arg(
        &page,
        CLEANUP_REQUEST_FN_SOURCE.to_string(),
        json!({
            "abortKey": FIRST_PARTY_ABORT_KEY,
            "requestId": request_id,
            "requestKey": FIRST_PARTY_REQUEST_KEY,
        }),
    )
    .await;
    result
}

/// `abortChatGptWebFirstPartyTurn(page, requestId)` asal via CDP.
/// Abort nyata: `evaluate_abort` dispatcher browserPool mengirim frame
/// pada WS yang sama tanpa menunggu turn in-flight selesai (lock writer
/// hanya selama satu frame; respons di-route per `id`), lalu JS
/// `window[ABORT_KEY]` memanggil `.abort()` pada controller turn —
/// yang berjalan di page saat main thread mencapai titik `await`
/// berikutnya pada driver. Tidak mengambil `page_turn_lock`: lock itu
/// justru dipegang turn yang ingin dibatalkan. Kegagalan evaluate
/// dikembalikan sebagai Err generik values-free (requestId tidak
/// pernah di-echo). Deadline timer in-page pada driver tetap menjadi
/// backstop bila abort eksternal tidak pernah masuk.
pub async fn abort_chat_gpt_web_first_party_turn_on_page(
    page: Arc<CdpContextHandle>,
    request_id: &str,
) -> Result<(), String> {
    let abort_eval = page.evaluate_abort(
        ABORT_TURN_FN_SOURCE.to_string(),
        json!({"abortKey": FIRST_PARTY_ABORT_KEY, "requestId": request_id}),
    );
    // Timeout keras: bila main thread page macet sebelum titik await
    // berikutnya, evaluate abort tidak pernah kembali — tanpa batas
    // ini race di browserSession menggantung selamanya dan
    // turn_lock ikut tertahan. Kegagalan timeout diperlakukan sama
    // seperti kegagalan evaluate lain (Err generik values-free);
    // cleanup_force pemanggil tetap menjadi jaring pengaman.
    tokio::time::timeout(std::time::Duration::from_secs(10), abort_eval)
        .await
        .map_err(|_| "ChatGPT Web first-party abort evaluate timed out".to_string())?
        .map_err(|_| "ChatGPT Web first-party abort evaluate failed".to_string())?;
    Ok(())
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

/// `abortChatGptWebFirstPartyTurn(page, requestId)` asal — fail-closed:
/// tanpa page tidak ada tempat mengirim evaluate abort (berbeda dengan
/// varian on-page di atas yang nyata). Benar secara konstruksi, bukan
/// stub yang menunggu implementasi.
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

    #[test]
    fn turn_driver_arg_serializes_input_verbatim() {
        let input = json!({"prompt": "hi \"quoted\"\nsecret-prompt", "selection": {"kind": "free", "thinkEnabled": true}});
        let arg = build_turn_driver_arg(&input, "req-123");
        assert_eq!(arg["requestId"], "req-123");
        assert_eq!(arg["timeoutMs"], json!(DEFAULT_TURN_TIMEOUT_MS));
        assert_eq!(
            build_turn_driver_arg_with_timeout(&input, "req-123", Some(5_000))["timeoutMs"],
            json!(5_000)
        );
        assert_eq!(
            build_turn_driver_arg_with_timeout(&input, "req-123", Some(0))["timeoutMs"],
            json!(DEFAULT_TURN_TIMEOUT_MS)
        );
        let serialized_input = serde_json::to_string(&input).unwrap();
        let serialized_arg = serde_json::to_string(&arg).unwrap();
        assert!(
            serialized_arg.contains(&serialized_input),
            "{serialized_arg}"
        );
        // Source builder tidak menerima input: hanya window-key ter-serialize
        // JSON + limit respons asal yang terinterpolasi.
        let source = turn_driver_fn_source();
        assert!(source.contains(&serialized_key(FIRST_PARTY_BRIDGE_KEY)));
        assert!(source.contains(&serialized_key(FIRST_PARTY_ABORT_KEY)));
        assert!(source.contains(&serialized_key(FIRST_PARTY_REQUEST_KEY)));
        assert!(source.contains(&MAX_CONVERSATION_RESPONSE_BYTES.to_string()));
        assert!(!source.contains("secret-prompt"));
        assert!(!source.contains("__BRIDGE_KEY_JSON__"));
    }

    #[test]
    fn asset_fetch_source_caps_slice_and_install_arg_keys() {
        let source = asset_fetch_fn_source();
        assert!(source.contains(&ASSET_FETCH_SLICE_BYTES.to_string()));
        assert!(source.contains(&MAX_ASSET_SOURCE_BYTES.to_string()));
        assert!(source.contains("credentials"));
        assert!(source.contains("text.slice"));
        assert!(source.contains("getReader"), "streamed capped read: {source}");
        assert!(source.contains("reader.cancel"), "abort reader past cap: {source}");
        assert!(source.contains("content-length"));

        let contract = FirstPartyModuleContract {
            finalize_requirements: "fin".to_string(),
            proof_manager: "proof".to_string(),
            turnstile_manager: "turn".to_string(),
            request_client: "client".to_string(),
            build_sentinel_headers: "hb".to_string(),
        };
        let arg = build_bridge_install_arg("https://chatgpt.com/cdn/assets/a.js", &contract);
        assert_eq!(arg["bridgeKey"], FIRST_PARTY_BRIDGE_KEY);
        assert_eq!(arg["contract"]["finalizeRequirements"], "fin");
        assert_eq!(arg["contract"]["buildSentinelHeaders"], "hb");
        assert!(BRIDGE_INSTALL_FN_SOURCE.contains("await import(assetUrl)"));
        assert!(ABORT_TURN_FN_SOURCE.contains(".abort()"));
        assert!(ABORT_TURN_FN_SOURCE.contains("entry.controller"));
        assert!(CLEANUP_REQUEST_FN_SOURCE.contains("clearTimeout"));
        let driver = turn_driver_fn_source();
        assert!(driver.contains("setTimeout"), "in-page deadline: {driver}");
        assert!(driver.contains("{controller, timer}"));
    }

    #[tokio::test]
    async fn page_less_abort_stays_fail_closed() {
        // Varian page-less memang tidak punya page untuk evaluate abort;
        // yang nyata adalah varian on-page (evaluate_abort dispatcher).
        assert_eq!(
            abort_chat_gpt_web_first_party_turn().await.unwrap_err(),
            FIRST_PARTY_PAGE_UNAVAILABLE
        );
    }
}
