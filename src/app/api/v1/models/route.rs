//! Port dari 9router `src/app/api/v1/models/route.js` (`GET /v1/models`,
//! `OPTIONS`, `buildModelsList`).
//!
//! ponytail: live resolvers servis (kiro/qoder/github/cline/clinepass/
//! grok-cli/cursor/zed/commandcode/kimchi/minimax) dan capabilities penuh
//! (`capabilities.js` 1000 baris, `thinkingLevels.js`) masih stub Fase 0 di
//! `open-sse/` dan di luar folder slice ini — di port inline hanya yang
//! file-contained di asal: resolusi opencode zen + fetchCompatibleModelIds.
//! Semua resolver lain jatuh ke katalog statis registry (= fallback asal).
//! `model_caps` di bawah memakai `getCapabilitiesForModel` dari library
//! capabilities (urutan gabung: library dulu, field inline registry menimpa).

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use axum::{
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Map, Value};

use crate::db::driver::DbPool;

// LLM kind sentinel — combos/models with no explicit kind default to LLM
pub const LLM_KIND: &str = "llm";

// Header sent by fetchCompatibleModelIds to detect cross-instance /models fetches
// and break recursive loops between 9router instances connected to each other.
pub const INTERNAL_MODELS_FETCH_HEADER: &str = "x-9r-internal-models-fetch";

const OPENAI_COMPATIBLE_PREFIX: &str = "openai-compatible-";
const ANTHROPIC_COMPATIBLE_PREFIX: &str = "anthropic-compatible-";

// ── registry helpers (AI_PROVIDERS / PROVIDER_MODELS asal) ─────────────────

fn provider_id_to_alias(provider_id: &str) -> Option<&'static str> {
    crate::registry::by_id(provider_id).and_then(|d| d.alias().or_else(|| d.ui_alias()))
}

fn get_provider_alias(provider_id: &str) -> String {
    crate::registry::by_id(provider_id)
        .and_then(|d| {
            d.ui_alias()
                .filter(|s| !s.is_empty())
                .or_else(|| d.alias().filter(|s| !s.is_empty()))
        })
        .map(str::to_string)
        .unwrap_or_else(|| provider_id.to_string())
}

fn resolve_provider_id(alias_or_id: &str) -> String {
    crate::sse_services::auth::resolve_provider_id(alias_or_id)
}

fn is_openai_compatible_provider(provider_id: &str) -> bool {
    provider_id.starts_with(OPENAI_COMPATIBLE_PREFIX)
}

fn is_anthropic_compatible_provider(provider_id: &str) -> bool {
    provider_id.starts_with(ANTHROPIC_COMPATIBLE_PREFIX)
}

/// `providerMatchesKinds(providerId, kindFilter)`.
pub fn provider_matches_kinds(provider_id: &str, kind_filter: &[&str]) -> bool {
    let kinds: Vec<&str> = crate::registry::by_id(provider_id)
        .and_then(|d| d.service_kinds())
        .map(|arr| arr.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();
    let kinds = if kinds.is_empty() {
        vec![LLM_KIND]
    } else {
        kinds
    };
    kind_filter.iter().any(|k| kinds.contains(k))
}

/// `comboMatchesKinds(combo, kindFilter)`.
fn combo_matches_kinds(combo: &Value, kind_filter: &[&str]) -> bool {
    let kind = combo
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or(LLM_KIND);
    kind_filter.contains(&kind)
}

/// Map per-model `type` field to service kind. Models without `type` are LLM.
fn model_kind(m: &Value) -> &'static str {
    let k = m
        .get("kind")
        .and_then(Value::as_str)
        .or_else(|| m.get("type").and_then(Value::as_str));
    match k {
        Some(x) => match x {
            "image" => "image",
            "tts" => "tts",
            "embedding" => "embedding",
            "stt" => "stt",
            "imageToText" => "imageToText",
            "video" => "video",
            "systemone" => "systemone",
            _ => LLM_KIND,
        },
        None => LLM_KIND,
    }
}

/// `getModelKind(m)` (kind || type).
pub fn get_model_kind(m: &Value) -> Option<&str> {
    m.get("kind")
        .and_then(Value::as_str)
        .or_else(|| m.get("type").and_then(Value::as_str))
}

/// For dynamic/unknown model IDs fall back to provider-level kind matching.
fn infer_kind_from_unknown_model_id(model_id: &str) -> &'static str {
    let lower = model_id.to_lowercase();
    if lower.contains("embed") {
        return "embedding";
    }
    if lower.contains("tts")
        || lower.contains("speech")
        || lower.contains("audio")
        || lower.contains("voice")
    {
        return "tts";
    }
    if lower.contains("image")
        || lower.contains("imagen")
        || lower.contains("dall-e")
        || lower.contains("dalle")
        || lower.contains("flux")
        || lower.contains("sdxl")
        || lower.contains("sd-")
        || lower.contains("stable-diffusion")
    {
        return "image";
    }
    LLM_KIND
}

fn static_models(provider_id: &str) -> Vec<Value> {
    crate::registry::by_id(provider_id)
        .and_then(|d| d.models())
        .map(|arr| arr.iter().map(reg_value_to_json).collect())
        .unwrap_or_default()
}

fn reg_value_to_json(v: &crate::registry::Value) -> Value {
    match v {
        crate::registry::Value::Null => Value::Null,
        crate::registry::Value::Bool(b) => Value::Bool(*b),
        crate::registry::Value::Int(n) => json!(*n),
        crate::registry::Value::Float(f) => json!(*f),
        crate::registry::Value::Str(s) => Value::String(s.to_string()),
        crate::registry::Value::Arr(a) => Value::Array(a.iter().map(reg_value_to_json).collect()),
        crate::registry::Value::Obj(o) => {
            let mut m = Map::new();
            for (k, val) in *o {
                m.insert(k.to_string(), reg_value_to_json(val));
            }
            Value::Object(m)
        }
    }
}

/// Alias → provider id untuk combo seats (`ALIAS_TO_PROVIDER_ID` asal):
/// transport alias (`alias` registry) maupun ui alias (`uiAlias`, = `ALIAS_TO_ID`).
fn alias_to_provider_id() -> HashMap<String, String> {
    let mut out: HashMap<String, String> = HashMap::new();
    for def in crate::registry::all() {
        if let Some(a) = def.ui_alias() {
            out.insert(a.to_string(), def.id.to_string());
        }
        if let Some(a) = def.alias() {
            out.insert(a.to_string(), def.id.to_string());
        }
        if let Some(list) = def.get("aliases").and_then(|v| v.as_arr()) {
            for a in list.iter().filter_map(|v| v.as_str()) {
                out.entry(a.to_string())
                    .or_insert_with(|| def.id.to_string());
            }
        }
    }
    out
}

/// `getAzureDeploymentPool(psd)` (azureDeployment.js asal).
fn get_azure_deployment_pool(psd: &Value) -> Vec<String> {
    if psd.get("deploymentMode").and_then(Value::as_str) != Some("pool") {
        return Vec::new();
    }
    psd.get("enabledModels")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

// ── capabilities (floor dari registry; lihat ponytail di header) ───────────

fn capabilities_from_service_kind(kind: Option<&str>) -> Option<Value> {
    match kind {
        Some("imageToText") => Some(json!({ "vision": true })),
        Some("image") => Some(json!({ "imageOutput": true })),
        Some("stt") => Some(json!({ "audioInput": true })),
        Some("tts") => Some(json!({ "audioOutput": true })),
        Some("embedding") => Some(json!({ "tools": false })),
        _ => None,
    }
}

/// 18 scalar capability keys yang boleh keluar di `/v1/models` — satu-satunya
/// allowlist, dipakai `caps_to_json` (implisit via field struct) dan merge
/// inline `model_caps`. Key lain (transport/oauth/secret-shaped) tidak pernah lolos.
pub const CAPABILITY_KEYS: [&str; 18] = [
    "vision",
    "pdf",
    "audioInput",
    "videoInput",
    "imageOutput",
    "audioOutput",
    "search",
    "tools",
    "reasoning",
    "thinkingFormat",
    "thinkingCanDisable",
    "thinkingRange",
    "thinkingEffortSupported",
    "thinkingOffType",
    "forcedToolChoice",
    "longDecode",
    "contextWindow",
    "maxOutput",
];

/// Serializer `Capabilities` perpustakaan -> JSON upstream: hanya field
/// capability skalar dengan key upstream, field `None` dilewati (bukan
/// `null`). Tidak ada field transport/oauth yang bisa bocor ke `/v1/models`
/// karena struct ini hanya memuat capability.
fn caps_to_json(caps: &crate::providers_capabilities::Capabilities) -> Value {
    let mut m = Map::new();
    m.insert("vision".into(), Value::Bool(caps.vision));
    m.insert("pdf".into(), Value::Bool(caps.pdf));
    m.insert("audioInput".into(), Value::Bool(caps.audio_input));
    m.insert("videoInput".into(), Value::Bool(caps.video_input));
    m.insert("imageOutput".into(), Value::Bool(caps.image_output));
    m.insert("audioOutput".into(), Value::Bool(caps.audio_output));
    m.insert("search".into(), Value::Bool(caps.search));
    m.insert("tools".into(), Value::Bool(caps.tools));
    m.insert("reasoning".into(), Value::Bool(caps.reasoning));
    if let Some(s) = &caps.thinking_format {
        m.insert("thinkingFormat".into(), Value::String(s.clone()));
    }
    m.insert(
        "thinkingCanDisable".into(),
        Value::Bool(caps.thinking_can_disable),
    );
    if let Some(r) = caps.thinking_range {
        m.insert(
            "thinkingRange".into(),
            json!({ "min": r.min, "max": r.max }),
        );
    }
    m.insert(
        "thinkingEffortSupported".into(),
        Value::Bool(caps.thinking_effort_supported),
    );
    if let Some(s) = &caps.thinking_off_type {
        m.insert("thinkingOffType".into(), Value::String(s.clone()));
    }
    if let Some(b) = caps.forced_tool_choice {
        m.insert("forcedToolChoice".into(), Value::Bool(b));
    }
    if let Some(b) = caps.long_decode {
        m.insert("longDecode".into(), Value::Bool(b));
    }
    m.insert("contextWindow".into(), json!(caps.context_window));
    m.insert("maxOutput".into(), json!(caps.max_output));
    m.retain(|k, _| CAPABILITY_KEYS.contains(&k.as_str()));
    Value::Object(m)
}

/// Capabilities satu model: `getCapabilitiesForModel(provider, model)` dari
/// library dulu, lalu field `capabilities` inline registry menimpa (urutan
/// gabung dipertahankan dari perilaku lama), dan floor lama
/// (contextLength/contextWindow/maxOutput/supportsReasoning) hanya mengisi
/// key yang belum ada. `None` hanya untuk model_id kosong — library selalu
/// mengembalikan lantai default, seperti upstream `route.js:470,633`
/// (static/list) dan `:65` (combo seat); omit-karena-kosong upstream hanya
/// di caps live opencode (`route.js:97`), yang sudah ditangani resolvernya.
fn model_caps(provider_id: &str, model_id: &str, static_model: Option<&Value>) -> Option<Value> {
    if model_id.is_empty() {
        return None;
    }
    let provider = if provider_id.is_empty() {
        None
    } else {
        Some(provider_id)
    };
    let lib = crate::providers_capabilities::get_capabilities_for_model(provider, model_id);
    let mut caps: Map<String, Value> = caps_to_json(&lib).as_object().cloned().unwrap_or_default();
    if let Some(m) = static_model {
        if let Some(inline) = m.get("capabilities").and_then(Value::as_object) {
            for (k, v) in inline {
                if CAPABILITY_KEYS.contains(&k.as_str()) {
                    caps.insert(k.clone(), v.clone());
                }
            }
        }
        if !caps.contains_key("contextWindow") {
            if let Some(n) = m
                .get("contextLength")
                .and_then(Value::as_i64)
                .or_else(|| m.get("contextWindow").and_then(Value::as_i64))
            {
                caps.insert("contextWindow".into(), json!(n));
            }
        }
        if !caps.contains_key("maxOutput") {
            if let Some(n) = m.get("maxOutput").and_then(Value::as_i64) {
                caps.insert("maxOutput".into(), json!(n));
            }
        }
        if !caps.contains_key("reasoning")
            && m.get("supportsReasoning").and_then(Value::as_bool) == Some(true)
        {
            caps.insert("reasoning".into(), Value::Bool(true));
        }
    }
    if caps.is_empty() {
        None
    } else {
        Some(Value::Object(caps))
    }
}

// ── combo seat capabilities/limits (baris 59-68 + 330-364 asal) ───────────

fn combo_seat_capabilities(seat: &str) -> Option<Value> {
    let slash = seat.find('/')?;
    if slash == 0 {
        return None;
    }
    let alias = &seat[..slash];
    let raw_model = &seat[slash + 1..];
    let model = strip_thinking_suffix(raw_model);
    let map = alias_to_provider_id();
    let provider_id = map.get(alias).cloned().unwrap_or_else(|| alias.to_string());
    let static_m = static_models(&provider_id)
        .into_iter()
        .find(|m| m.get("id").and_then(Value::as_str) == Some(model.as_str()));
    model_caps(&provider_id, &model, static_m.as_ref())
}

fn strip_thinking_suffix(model: &str) -> String {
    let t = model.trim();
    if let Some(close) = t.rfind(')') {
        if let Some(open) = t[..close].rfind('(') {
            return t[..open].trim().to_string();
        }
    }
    t.to_string()
}

fn caps_num(caps: &Value, key: &str) -> Option<i64> {
    caps.get(key).and_then(Value::as_i64)
}

fn combo_seat_limits(
    combo: &Value,
    combos_by_name: &HashMap<String, Value>,
    visiting: &mut HashSet<String>,
) -> (Option<i64>, Option<i64>) {
    let name = combo
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_string);
    if let Some(n) = &name {
        if visiting.contains(n) {
            return (None, None);
        }
        visiting.insert(n.clone());
    }
    let (mut ctx, mut out) = (i64::MAX, i64::MAX);
    let seats: Vec<Value> = combo
        .get("models")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for seat_v in &seats {
        let Some(seat) = seat_v.as_str() else {
            continue;
        };
        let slash = seat.find('/');
        if slash.map(|s| s == 0).unwrap_or(true) {
            if slash.is_none() || slash == Some(0) {
                if let Some(nested) = combos_by_name.get(seat) {
                    let nested = nested.clone();
                    let (nctx, nout) = combo_seat_limits(&nested, combos_by_name, visiting);
                    if let Some(v) = nctx {
                        ctx = ctx.min(v);
                    }
                    if let Some(v) = nout {
                        out = out.min(v);
                    }
                    continue;
                }
            }
        }
        let caps = combo_seat_capabilities(seat).unwrap_or(Value::Object(Map::new()));
        if let Some(v) = caps_num(&caps, "contextWindow") {
            ctx = ctx.min(v);
        }
        if let Some(v) = caps_num(&caps, "maxOutput") {
            out = out.min(v);
        }
    }
    if let Some(n) = &name {
        visiting.remove(n);
    }
    (
        if ctx == i64::MAX { None } else { Some(ctx) },
        if out == i64::MAX { None } else { Some(out) },
    )
}

/// `aggregateComboCapabilities` asal (any booleans kecuali tools/reasoning dari
/// seat pertama, contextWindow min, maxOutput max). Seat caps memakai
/// `model_caps` (library `getCapabilitiesForModel`, inline registry menimpa).
fn aggregate_combo_capabilities(
    combo_models: &[Value],
    combo_by_name: &HashMap<String, Value>,
    depth: usize,
) -> Option<Value> {
    if combo_models.is_empty() || depth > 6 {
        return None;
    }
    let mut all: Vec<Value> = Vec::new();
    for full_id in combo_models {
        let Some(full_id) = full_id.as_str() else {
            continue;
        };
        if !full_id.contains('/') {
            if let Some(nested) = combo_by_name.get(full_id) {
                let nested_seats: Vec<Value> = nested
                    .get("models")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if let Some(c) =
                    aggregate_combo_capabilities(&nested_seats, combo_by_name, depth + 1)
                {
                    all.push(c);
                    continue;
                }
                all.push(combo_seat_capabilities(full_id).unwrap_or(Value::Object(Map::new())));
                continue;
            }
        }
        let local = match full_id.split_once('/') {
            Some((p, mdl)) => {
                let pid = alias_to_provider_id()
                    .get(p)
                    .cloned()
                    .unwrap_or_else(|| p.to_string());
                let sm = static_models(&pid)
                    .into_iter()
                    .find(|m| m.get("id").and_then(Value::as_str) == Some(mdl));
                model_caps(&pid, mdl, sm.as_ref()).unwrap_or(Value::Object(Map::new()))
            }
            None => Value::Object(Map::new()),
        };
        let parsed = crate::sse_services::model::parse_model(full_id);
        let override_caps = combo_seat_capabilities(full_id);
        let _ = parsed;
        all.push(match override_caps {
            Some(o) => {
                let mut merged = local.as_object().cloned().unwrap_or_default();
                if let Some(oo) = o.as_object() {
                    for (k, v) in oo {
                        merged.insert(k.clone(), v.clone());
                    }
                }
                Value::Object(merged)
            }
            None => local,
        });
    }
    if all.is_empty() {
        return None;
    }
    let flag = |key: &str| -> bool {
        all.iter()
            .any(|c| c.get(key).and_then(Value::as_bool) == Some(true))
    };
    let first = &all[0];
    let ctx_min = all
        .iter()
        .filter_map(|c| caps_num(c, "contextWindow"))
        .min();
    let out_max = all.iter().filter_map(|c| caps_num(c, "maxOutput")).max();
    Some(json!({
        "vision": flag("vision"),
        "pdf": flag("pdf"),
        "audioInput": flag("audioInput"),
        "videoInput": flag("videoInput"),
        "imageOutput": flag("imageOutput"),
        "audioOutput": flag("audioOutput"),
        "search": flag("search"),
        "tools": all.iter().all(|c| c.get("tools").and_then(Value::as_bool) != Some(false)),
        "reasoning": first.get("reasoning").cloned().unwrap_or(Value::Bool(false)),
        "thinkingFormat": first.get("thinkingFormat").cloned().unwrap_or(Value::Null),
        "thinkingCanDisable": first.get("thinkingCanDisable").cloned().unwrap_or(Value::Bool(true)),
        "thinkingRange": first.get("thinkingRange").cloned().unwrap_or(Value::Null),
        "contextWindow": ctx_min.map(Value::from).unwrap_or(Value::Null),
        "maxOutput": out_max.map(Value::from).unwrap_or(Value::Null),
    }))
}

// ── live fetch (opencode zen + compatible; fallible → null/[] seperti asal) ─

struct LiveModel {
    id: String,
    kind: Option<&'static str>,
    capabilities: Option<Value>,
}

/// Resolver `opencode` asal (baris 75-106): fetch zen katalog, filter free.
async fn resolve_opencode_live() -> Option<Vec<LiveModel>> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .ok()?;
    let res = client
        .get("https://opencode.ai/zen/v1/models")
        .header("x-opencode-client", "desktop")
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    let data: Value = res.json().await.ok()?;
    let raw: Vec<Value> = if let Some(arr) = data.get("models").and_then(Value::as_array) {
        arr.clone()
    } else if let Some(arr) = data.get("data").and_then(Value::as_array) {
        arr.clone()
    } else {
        Vec::new()
    };
    const KNOWN_FREE: &[&str] = &["big-pickle"];
    const DEAD: &[&str] = &["deepseek-v4-flash-free"];
    let mut models = Vec::new();
    for m in &raw {
        let id = m
            .get("id")
            .and_then(Value::as_str)
            .or_else(|| m.get("name").and_then(Value::as_str));
        let Some(id) = id else { continue };
        if !(id.ends_with("-free") || KNOWN_FREE.contains(&id)) {
            continue;
        }
        if DEAD.contains(&id) {
            continue;
        }
        let mut caps = Map::new();
        if let Some(n) = m
            .get("limit")
            .and_then(|l| l.get("context"))
            .and_then(Value::as_i64)
        {
            caps.insert("contextWindow".into(), json!(n));
        }
        if let Some(n) = m
            .get("limit")
            .and_then(|l| l.get("output"))
            .and_then(Value::as_i64)
        {
            caps.insert("maxOutput".into(), json!(n));
        }
        if m.get("capabilities")
            .and_then(|c| c.get("reasoning"))
            .and_then(|r| r.get("supported"))
            .and_then(Value::as_bool)
            == Some(true)
        {
            caps.insert("reasoning".into(), Value::Bool(true));
        }
        if m.get("capabilities")
            .and_then(|c| c.get("tools"))
            .and_then(|t| t.get("supported"))
            .and_then(Value::as_bool)
            == Some(true)
        {
            caps.insert("tools".into(), Value::Bool(true));
        }
        models.push(LiveModel {
            id: id.to_string(),
            kind: None,
            capabilities: if caps.is_empty() {
                None
            } else {
                Some(Value::Object(caps))
            },
        });
    }
    if models.is_empty() {
        None
    } else {
        Some(models)
    }
}

/// `LIVE_MODEL_RESOLVERS[providerId](conn)` asal — kredensial dari baris
/// koneksi DB apa adanya (kolom datar), sama seperti `conn` JS.
async fn resolve_live_models(
    db: &DbPool,
    provider_id: &str,
    conn: &Value,
) -> Option<Vec<LiveModel>> {
    let creds = conn.clone();
    let models_of = |v: &Value| -> Vec<LiveModel> {
        let arr = v
            .get("models")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        arr.iter()
            .filter_map(|m| {
                let id = m
                    .get("id")
                    .and_then(Value::as_str)
                    .or_else(|| m.get("name").and_then(Value::as_str))?;
                Some(LiveModel {
                    id: id.to_string(),
                    kind: m
                        .get("kind")
                        .and_then(Value::as_str)
                        .or_else(|| m.get("type").and_then(Value::as_str))
                        .map(|_| LLM_KIND),
                    capabilities: m.get("capabilities").cloned().filter(|c| !c.is_null()),
                })
            })
            .collect()
    };
    match provider_id {
        "kiro" => {
            let r = crate::open_sse_services_kiro_models::resolve_kiro_models(
                Some(&creds),
                false,
                None,
            )
            .await?;
            let v = models_of(&r);
            if v.is_empty() {
                None
            } else {
                Some(v)
            }
        }
        "qoder" | "qoder-cn" => {
            // Creds bawa provider id agar region benar (asal resolveQoderLiveModels).
            let mut c = creds.clone();
            if let Some(o) = c.as_object_mut() {
                o.insert("provider".to_string(), json!(provider_id));
            }
            let r = crate::open_sse_services_qoder_models::resolve_qoder_models(
                Some(&c),
                None,
                None,
                false,
            )
            .await?;
            let routable = crate::open_sse_services_qoder_models::routable_qoder_models(Some(&r));
            if routable.is_empty() {
                return None;
            }
            Some(
                routable
                    .iter()
                    .filter_map(|m| {
                        let id = m.get("id").and_then(Value::as_str)?;
                        Some(LiveModel {
                            id: id.to_string(),
                            kind: None,
                            capabilities: m.get("capabilities").cloned().filter(|x| !x.is_null()),
                        })
                    })
                    .collect(),
            )
        }
        "kimchi" => {
            let opts = crate::open_sse_services_kimchi_models::KimchiResolveOptions::default();
            let cat =
                crate::open_sse_services_kimchi_models::resolve_kimchi_models(Some(&creds), &opts)
                    .await?;
            let v: Vec<LiveModel> = cat
                .models
                .iter()
                .filter_map(|m| {
                    let id = m
                        .get("id")
                        .and_then(Value::as_str)
                        .or_else(|| m.get("name").and_then(Value::as_str))?;
                    Some(LiveModel {
                        id: id.to_string(),
                        kind: None,
                        capabilities: m.get("capabilities").cloned().filter(|x| !x.is_null()),
                    })
                })
                .collect();
            if v.is_empty() {
                None
            } else {
                Some(v)
            }
        }
        "github" => {
            let r = crate::open_sse_services_copilot_models::resolve_copilot_models(
                Some(&creds),
                false,
                None,
            )
            .await?;
            let v = models_of(&r);
            if v.is_empty() {
                None
            } else {
                Some(v)
            }
        }
        "clinepass" => {
            let r =
                crate::open_sse_services_clinepass_models::resolve_clinepass_models(Some(&creds))
                    .await?;
            let v = models_of(&r);
            if v.is_empty() {
                None
            } else {
                Some(v)
            }
        }
        "cline" => {
            let r = crate::open_sse_services_clinepass_models::resolve_cline_models(Some(&creds))
                .await?;
            let v = models_of(&r);
            if v.is_empty() {
                None
            } else {
                Some(v)
            }
        }
        "grok-cli" => {
            let psd = creds
                .get("providerSpecificData")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let proxy =
                crate::stub_lib_network_connectionProxy::resolve_connection_proxy_config(db, &psd)
                    .await;
            let proxy_json = json!({
                "connectionProxyEnabled": proxy.get("connectionProxyEnabled").cloned().unwrap_or(Value::Bool(false)),
                "connectionProxyUrl": proxy.get("connectionProxyUrl").cloned().unwrap_or(Value::String(String::new())),
                "connectionNoProxy": proxy.get("connectionNoProxy").cloned().unwrap_or(Value::String(String::new())),
                "vercelRelayUrl": proxy.get("vercelRelayUrl").cloned().unwrap_or(Value::String(String::new())),
                "strictProxy": proxy.get("strictProxy").cloned().unwrap_or(Value::Bool(false)),
            });
            let mut c = creds.clone();
            if let Some(o) = c.as_object_mut() {
                o.insert(
                    "connectionId".to_string(),
                    conn.get("id").cloned().unwrap_or(Value::Null),
                );
            }
            let r = crate::open_sse_services_grok_cli_models::resolve_grok_cli_models(
                Some(&c),
                Some(&proxy_json),
            )
            .await;
            let v = models_of(&r);
            if v.is_empty() {
                None
            } else {
                Some(v)
            }
        }
        "cursor" => {
            let r =
                crate::open_sse_services_cursor_models::resolve_cursor_models(Some(&creds), false)
                    .await?;
            let v = models_of(&r);
            if v.is_empty() {
                None
            } else {
                Some(v)
            }
        }
        "zed" => {
            let opts = crate::open_sse_shared_zed_auth::ZedFetchOptions {
                config: None,
                proxy_options: None,
                force_refresh: false,
                organization_id: None,
            };
            let cat = crate::open_sse_shared_zed_auth::resolve_zed_models(&creds, &opts)
                .await
                .ok()??;
            // Asal: filter isDisabled + capabilities tools dari supportsTools.
            let v: Vec<LiveModel> = cat
                .models
                .iter()
                .filter(|m| m.get("isDisabled").and_then(Value::as_bool) != Some(true))
                .filter_map(|m| {
                    let id = m.get("id").and_then(Value::as_str)?;
                    let caps = if m.get("supportsTools").and_then(Value::as_bool) == Some(true) {
                        Some(json!({ "tools": true }))
                    } else {
                        m.get("capabilities").cloned().filter(|x| !x.is_null())
                    };
                    Some(LiveModel {
                        id: id.to_string(),
                        kind: None,
                        capabilities: caps,
                    })
                })
                .collect();
            if v.is_empty() {
                None
            } else {
                Some(v)
            }
        }
        "commandcode" => {
            // Account-independent: koneksi hanya perlu ada (sudah di sini).
            let r =
                crate::open_sse_services_commandcode_models::resolve_command_code_models().await?;
            let v = models_of(&r);
            if v.is_empty() {
                None
            } else {
                Some(v)
            }
        }
        "minimax" => {
            let r = crate::open_sse_services_minimax_models::resolve_minimax_models(Some(&creds))
                .await?;
            let v = models_of(&r);
            if v.is_empty() {
                None
            } else {
                Some(v)
            }
        }
        _ => None,
    }
}

fn parse_openai_style_models(data: &Value) -> Vec<Value> {
    if let Some(arr) = data.as_array() {
        return arr.clone();
    }
    for key in ["data", "models", "results"] {
        if let Some(arr) = data.get(key).and_then(Value::as_array) {
            return arr.clone();
        }
    }
    Vec::new()
}

/// `fetchCompatibleModelIds(connection)` asal (timeout 5s, header internal).
async fn fetch_compatible_model_ids(connection: &Value) -> Vec<String> {
    let Some(api_key) = connection
        .get("apiKey")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    else {
        return Vec::new();
    };
    let psd = connection
        .get("providerSpecificData")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let base_url = psd
        .get("baseUrl")
        .and_then(Value::as_str)
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .unwrap_or_default();
    if base_url.is_empty() {
        return Vec::new();
    }
    let provider = connection
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("");
    let mut url = format!("{base_url}/models");
    let mut headers: Vec<(String, String)> =
        vec![("Content-Type".into(), "application/json".into())];
    if is_openai_compatible_provider(provider) {
        headers.push(("Authorization".into(), format!("Bearer {api_key}")));
    } else if is_anthropic_compatible_provider(provider) {
        if url.ends_with("/messages/models") {
            url.truncate(url.len() - 9);
        } else if url.ends_with("/messages") {
            url = format!("{}/models", &url[..url.len() - 9]);
        }
        headers.push(("x-api-key".into(), api_key.to_string()));
        headers.push(("anthropic-version".into(), "2023-06-01".into()));
        headers.push(("Authorization".into(), format!("Bearer {api_key}")));
    } else {
        return Vec::new();
    }
    headers.push((INTERNAL_MODELS_FETCH_HEADER.into(), "1".into()));
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
    {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    let mut req = client.get(&url);
    for (k, v) in &headers {
        req = req.header(k.as_str(), v.as_str());
    }
    let Ok(res) = req.send().await else {
        return Vec::new();
    };
    if !res.status().is_success() {
        return Vec::new();
    }
    let Ok(data) = res.json::<Value>().await else {
        return Vec::new();
    };
    let raw = parse_openai_style_models(&data);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for m in &raw {
        let id = m
            .get("id")
            .and_then(Value::as_str)
            .or_else(|| m.get("name").and_then(Value::as_str))
            .or_else(|| m.get("model").and_then(Value::as_str));
        if let Some(id) = id.filter(|s| !s.trim().is_empty()) {
            if seen.insert(id.to_string()) {
                out.push(id.to_string());
            }
        }
    }
    out
}

// ── key access (filterModelsListForKey; keyAccess.js masih stub) ───────────

fn extract_client_api_key(headers: &HeaderMap) -> Option<String> {
    if let Some(auth) = headers.get("Authorization").and_then(|v| v.to_str().ok()) {
        if let Some(k) = auth.strip_prefix("Bearer ") {
            return Some(k.to_string());
        }
    }
    for name in ["x-api-key", "x-goog-api-key"] {
        if let Some(v) = headers.get(name).and_then(|v| v.to_str().ok()) {
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

fn lower(s: &str) -> String {
    s.to_lowercase()
}

fn canonical_model(provider: &str, model: &str) -> String {
    lower(&format!("{provider}/{model}"))
}

/// Konteks akses per-API-key (asal: `getKeyAccessContext` di `keyAccess.js`).
pub struct KeyAccessContext {
    restricted: bool,
    allow: Vec<String>,
    sets: Option<(HashSet<String>, HashSet<String>, HashSet<String>)>,
}

async fn get_allow_sets(
    db: &DbPool,
    ctx: &mut KeyAccessContext,
) -> (HashSet<String>, HashSet<String>, HashSet<String>) {
    if let Some(s) = &ctx.sets {
        return s.clone();
    }
    let combos = crate::db::repos::combosRepo::get_combos(db)
        .await
        .unwrap_or_default();
    let combo_names: HashSet<String> = combos
        .iter()
        .filter_map(|c| c.get("name").and_then(Value::as_str))
        .map(lower)
        .collect();
    let (mut combo_set, mut models, mut providers) =
        (HashSet::new(), HashSet::new(), HashSet::new());
    for entry in ctx.allow.clone() {
        let key = lower(&entry);
        if combo_names.contains(&key) {
            combo_set.insert(key);
            continue;
        }
        match crate::sse_services::model::get_model_info(db, &entry).await {
            Ok(info) => {
                if let (Some(p), Some(m)) = (&info.provider, &info.model) {
                    models.insert(canonical_model(p, m));
                }
            }
            Err(_) => {}
        }
        if !entry.contains('/') {
            providers.insert(lower(&resolve_provider_id(&entry)));
        }
    }
    ctx.sets = Some((combo_set.clone(), models.clone(), providers.clone()));
    (combo_set, models, providers)
}

pub async fn get_key_access_context(
    db: &DbPool,
    headers: &HeaderMap,
) -> Result<Option<KeyAccessContext>, String> {
    let Some(api_key) = extract_client_api_key(headers) else {
        return Ok(None);
    };
    // ponytail: checkKeyLimits di asal (expired→401, over-limit→429) — skrip
    // keyAccess.js/keyLimits.js belum terport di 9router-rs (stub). Mengikuti chat
    // MVP yang juga melewati ini; saat keyAccess terport, denied menimpa hasil.
    let record = crate::db::repos::apiKeysRepo::get_api_key_by_key(db, &api_key)
        .await
        .map_err(|e| e.to_string())?;
    let Some(record) = record else {
        return Ok(None);
    };
    let restricted = record
        .get("access")
        .and_then(|a| a.get("restricted"))
        .and_then(Value::as_bool)
        == Some(true);
    if !restricted {
        return Ok(None);
    }
    let allow = record
        .get("access")
        .and_then(|a| a.get("allow"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    Ok(Some(KeyAccessContext {
        restricted: true,
        allow,
        sets: None,
    }))
}

pub async fn filter_models_list_for_key(
    db: &DbPool,
    ctx: &mut Option<KeyAccessContext>,
    list: Vec<Value>,
) -> Vec<Value> {
    let Some(ctx) = ctx.as_mut() else {
        return list;
    };
    if !ctx.restricted {
        return list;
    }
    let (combos, models, providers) = get_allow_sets(db, ctx).await;
    let mut out = Vec::new();
    for entry in list {
        let Some(id) = entry.get("id").and_then(Value::as_str).map(str::to_string) else {
            continue;
        };
        if entry.get("owned_by").and_then(Value::as_str) == Some("combo") {
            if combos.contains(&lower(&id)) {
                out.push(entry);
            }
            continue;
        }
        let Ok(info) = crate::sse_services::model::get_model_info(db, &id).await else {
            continue;
        };
        let (Some(p), Some(m)) = (&info.provider, &info.model) else {
            continue;
        };
        let kind = entry.get("kind").and_then(Value::as_str).unwrap_or("");
        if kind == "webSearch" || kind == "webFetch" {
            if providers.contains(&lower(p)) {
                out.push(entry);
            }
            continue;
        }
        if models.contains(&canonical_model(p, m)) {
            out.push(entry);
        }
    }
    out
}

// ── buildModelsList (baris 370-704 asal) ───────────────────────────────────

/// `buildModelsList(kindFilter, options)` — `db` menggantikan getProviderConnections
/// global. Error DB per-sumber ditelan (= log asal), registry tetap keluar.
pub async fn build_models_list(
    db: &DbPool,
    kind_filter: &[&str],
    skip_dynamic_fetch: bool,
) -> Result<Vec<Value>, String> {
    let connections: Vec<Value> =
        match crate::db::repos::connectionsRepo::get_provider_connections(db, &json!({})).await {
            Ok(list) => list
                .into_iter()
                .filter(|c| c.get("isActive").and_then(Value::as_bool) != Some(false))
                .collect(),
            Err(e) => {
                tracing::info!("Could not fetch providers, returning all models: {e}");
                Vec::new()
            }
        };
    let combos: Vec<Value> = match crate::db::repos::combosRepo::get_combos(db).await {
        Ok(c) => c,
        Err(e) => {
            tracing::info!("Could not fetch combos: {e}");
            Vec::new()
        }
    };
    let custom_models: Vec<Value> = match crate::db::repos::aliasRepo::get_custom_models(db).await {
        Ok(c) => c,
        Err(e) => {
            tracing::info!("Could not fetch custom models: {e}");
            Vec::new()
        }
    };
    let model_aliases: Value = match crate::db::repos::aliasRepo::get_model_aliases(db).await {
        Ok(a) => a,
        Err(e) => {
            tracing::info!("Could not fetch model aliases: {e}");
            Value::Object(Map::new())
        }
    };
    let disabled_by_alias: Value =
        match crate::db::repos::disabledModelsRepo::get_disabled_models(db).await {
            Ok(d) => d,
            Err(e) => {
                tracing::info!("Could not fetch disabled models: {e}");
                Value::Object(Map::new())
            }
        };
    let is_disabled = |alias: &str, model_id: &str| -> bool {
        disabled_by_alias
            .get(alias)
            .and_then(Value::as_array)
            .map(|arr| arr.iter().any(|v| v.as_str() == Some(model_id)))
            .unwrap_or(false)
    };

    // activeConnectionByProvider — first connection per provider (prioritas repo).
    let mut active_by_provider: Vec<(String, Value)> = Vec::new();
    let mut seen_providers: HashSet<String> = HashSet::new();
    for conn in &connections {
        let Some(pid) = conn.get("provider").and_then(Value::as_str) else {
            continue;
        };
        if seen_providers.insert(pid.to_string()) {
            active_by_provider.push((pid.to_string(), conn.clone()));
        }
    }
    // Include no-auth free providers (e.g. opencode) so their models are exposed.
    for def in crate::registry::all() {
        let no_auth = def.get("noAuth").and_then(|v| v.as_bool()) == Some(true);
        if no_auth && def.category() == Some("free") && !seen_providers.contains(def.id) {
            seen_providers.insert(def.id.to_string());
            active_by_provider.push((
                def.id.to_string(),
                json!({ "id": "noauth", "provider": def.id, "isActive": true }),
            ));
        }
    }

    let mut models: Vec<Value> = Vec::new();
    let mut combos_by_name: HashMap<String, Value> = HashMap::new();
    for c in &combos {
        if let Some(n) = c.get("name").and_then(Value::as_str) {
            combos_by_name.insert(n.to_string(), c.clone());
        }
    }
    let combo_by_name: HashMap<String, Value> = combos_by_name.clone();

    // Combos first (filtered by kind).
    for combo in &combos {
        if !combo_matches_kinds(combo, kind_filter) {
            continue;
        }
        let Some(name) = combo.get("name").and_then(Value::as_str) else {
            continue;
        };
        let mut entry = json!({ "id": name, "object": "model", "owned_by": "combo" });
        let ckind = combo.get("kind").and_then(Value::as_str);
        if ckind == Some("webSearch") || ckind == Some("webFetch") {
            entry["kind"] = json!(ckind.unwrap());
        } else {
            let seats: Vec<Value> = combo
                .get("models")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if let Some(caps) = aggregate_combo_capabilities(&seats, &combo_by_name, 0) {
                entry["capabilities"] = caps;
            }
            let (ctxw, outw) = combo_seat_limits(combo, &combos_by_name, &mut HashSet::new());
            if let Some(v) = ctxw {
                entry["context_length"] = json!(v);
            }
            if let Some(v) = outw {
                entry["max_completion_tokens"] = json!(v);
            }
        }
        models.push(entry);
    }

    if connections.is_empty() {
        // DB unavailable -> return static models, filtered by per-model kind.
        for def in crate::registry::all() {
            if !provider_matches_kinds(def.id, kind_filter) {
                continue;
            }
            let static_alias = provider_id_to_alias(def.id).unwrap_or(def.id);
            for model in static_models(def.id) {
                if def.hidden() && !kind_filter.contains(&model_kind(&model)) {
                    continue;
                }
                if !kind_filter.contains(&model_kind(&model)) {
                    continue;
                }
                let Some(mid) = model.get("id").and_then(Value::as_str) else {
                    continue;
                };
                if is_disabled(static_alias, mid) || is_disabled(def.id, mid) {
                    continue;
                }
                let mut entry = json!({
                    "id": format!("{static_alias}/{mid}"),
                    "object": "model",
                    "owned_by": static_alias,
                });
                if let Some(caps) = model_caps(def.id, mid, Some(&model)) {
                    entry["capabilities"] = caps;
                }
                models.push(entry);
            }
        }
        for custom in &custom_models {
            if custom.get("id").and_then(Value::as_str).is_none() {
                continue;
            }
            if let Some(t) = custom.get("type").and_then(Value::as_str) {
                if t != "llm" {
                    continue;
                }
            }
            if !kind_filter.contains(&LLM_KIND) {
                continue;
            }
            let Some(palias) = custom.get("providerAlias").and_then(Value::as_str) else {
                continue;
            };
            let mid = custom
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if mid.is_empty() {
                continue;
            }
            models.push(json!({
                "id": format!("{palias}/{mid}"),
                "object": "model",
                "owned_by": palias,
            }));
        }
    } else {
        for (provider_id, conn) in &active_by_provider {
            if !provider_matches_kinds(provider_id, kind_filter) {
                continue;
            }
            let static_alias = provider_id_to_alias(provider_id)
                .unwrap_or(provider_id.as_str())
                .to_string();
            let psd = conn
                .get("providerSpecificData")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            let output_alias = psd
                .get("prefix")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|| {
                    let a = get_provider_alias(provider_id);
                    if a.trim().is_empty() {
                        static_alias.clone()
                    } else {
                        a
                    }
                });
            let provider_models = static_models(provider_id);
            let mut enabled_models: Vec<String> = psd
                .get("enabledModels")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            if provider_id == "azure" {
                let mut pooled: Vec<String> = Vec::new();
                for c in &connections {
                    if c.get("provider").and_then(Value::as_str) == Some("azure") {
                        let cpsd = c
                            .get("providerSpecificData")
                            .and_then(Value::as_object)
                            .cloned()
                            .unwrap_or_default();
                        pooled.extend(get_azure_deployment_pool(&Value::Object(cpsd)));
                    }
                }
                enabled_models.extend(pooled);
            }
            let has_explicit = !enabled_models.is_empty();
            let is_compatible = is_openai_compatible_provider(provider_id)
                || is_anthropic_compatible_provider(provider_id);
            let catalog_provider = if is_compatible {
                output_alias.clone()
            } else {
                provider_id.clone()
            };
            let _ = catalog_provider;

            let mut static_kind_by_id: HashMap<String, &'static str> = HashMap::new();
            for m in &provider_models {
                if let Some(mid) = m.get("id").and_then(Value::as_str) {
                    static_kind_by_id.insert(mid.to_string(), model_kind(m));
                }
            }
            let mut live_kind_by_id: HashMap<String, &'static str> = HashMap::new();
            let mut live_caps_by_id: HashMap<String, Value> = HashMap::new();

            let mut raw_ids: Vec<String> = if has_explicit {
                let mut seen = HashSet::new();
                let mut v = Vec::new();
                for mid in enabled_models.iter().filter(|s| !s.trim().is_empty()) {
                    if seen.insert(mid.clone()) {
                        v.push(mid.clone());
                    }
                }
                v
            } else {
                provider_models
                    .iter()
                    .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_string))
                    .collect()
            };

            if is_compatible && raw_ids.is_empty() && !skip_dynamic_fetch {
                raw_ids = fetch_compatible_model_ids(conn).await;
            }

            // Live resolvers per-provider (LIVE_MODEL_RESOLVERS asal): hanya
            // bila tak ada enabledModels eksplisit; gagal -> fallback statis.
            // ponytail: copilot onCredentialsRefreshed persist + grok proxy
            // resolution dilewati di sini (resolvers tetap live read-only);
            // minimax tidak ada di peta upstream route ini (cek route.js asal).
            if !has_explicit {
                if let Some(live) = resolve_live_models(db, provider_id, conn).await {
                    if !live.is_empty() {
                        raw_ids = live.iter().map(|m| m.id.clone()).collect();
                        for lm in &live {
                            if let Some(k) = lm.kind {
                                live_kind_by_id.insert(lm.id.clone(), k);
                            }
                            if let Some(c) = &lm.capabilities {
                                live_caps_by_id.insert(lm.id.clone(), c.clone());
                            }
                        }
                    }
                }
            }

            // Live catalog override — opencode file-contained di asal (fetch
            // zen katalog + filter free; resolver servis lain di atas).
            if provider_id == "opencode" && !has_explicit {
                match resolve_opencode_live().await {
                    Some(live) => {
                        raw_ids = live.iter().map(|m| m.id.clone()).collect();
                        for lm in &live {
                            if let Some(k) = lm.kind {
                                live_kind_by_id.insert(lm.id.clone(), k);
                            }
                            if let Some(c) = &lm.capabilities {
                                live_caps_by_id.insert(lm.id.clone(), c.clone());
                            }
                        }
                    }
                    None => {
                        tracing::info!("Live model fetch failed for opencode (fallback static)");
                    }
                }
            }

            let strip_prefix = |id: &str| -> String {
                for p in [&output_alias, &static_alias, provider_id] {
                    if let Some(rest) = id.strip_prefix(&format!("{p}/")) {
                        return rest.to_string();
                    }
                }
                id.to_string()
            };
            let model_ids: Vec<String> = raw_ids
                .iter()
                .map(|id| strip_prefix(id))
                .filter(|s| !s.trim().is_empty())
                .collect();

            let mut custom_kind_by_id: HashMap<String, Option<&str>> = HashMap::new();
            let mut custom_ids: Vec<String> = Vec::new();
            for m in &custom_models {
                let Some(mid_raw) = m.get("id").and_then(Value::as_str) else {
                    continue;
                };
                let kind = get_model_kind(m).unwrap_or(LLM_KIND);
                if !kind_filter.contains(&kind)
                    && !(kind == "imageToText" && kind_filter.contains(&LLM_KIND))
                {
                    continue;
                }
                let Some(alias) = m.get("providerAlias").and_then(Value::as_str) else {
                    continue;
                };
                if alias != static_alias && alias != output_alias && alias != provider_id.as_str() {
                    continue;
                }
                let mid = mid_raw.trim().to_string();
                if !mid.is_empty() {
                    custom_kind_by_id.insert(mid.clone(), get_model_kind(m));
                    custom_ids.push(mid);
                }
            }

            let mut alias_ids: Vec<String> = Vec::new();
            if let Some(obj) = model_aliases.as_object() {
                for full in obj.values() {
                    let Some(full) = full.as_str() else { continue };
                    if !full.contains('/') {
                        continue;
                    }
                    let matched = full.starts_with(&format!("{output_alias}/"))
                        || full.starts_with(&format!("{static_alias}/"))
                        || full.starts_with(&format!("{provider_id}/"));
                    if !matched {
                        continue;
                    }
                    alias_ids.push(strip_prefix(full));
                }
            }

            let mut merged: Vec<String> = Vec::new();
            let mut seen_ids: HashSet<String> = HashSet::new();
            for id in model_ids
                .iter()
                .chain(custom_ids.iter())
                .chain(alias_ids.iter())
            {
                if seen_ids.insert(id.clone()) {
                    merged.push(id.clone());
                }
            }

            for model_id in &merged {
                let custom_kind = custom_kind_by_id.get(model_id).copied().flatten();
                let live_kind = live_kind_by_id.get(model_id).copied();
                let kind: &str = custom_kind
                    .or(live_kind)
                    .or_else(|| static_kind_by_id.get(model_id).copied())
                    .unwrap_or_else(|| infer_kind_from_unknown_model_id(model_id));
                let allow_as_llm = kind == "imageToText" && kind_filter.contains(&LLM_KIND);
                if !kind_filter.contains(&kind) && !allow_as_llm {
                    continue;
                }
                if is_disabled(&output_alias, model_id)
                    || is_disabled(&static_alias, model_id)
                    || is_disabled(provider_id, model_id)
                {
                    continue;
                }
                let mut model = json!({
                    "id": format!("{output_alias}/{model_id}"),
                    "object": "model",
                    "owned_by": output_alias,
                });
                let static_m = provider_models
                    .iter()
                    .find(|m| m.get("id").and_then(Value::as_str) == Some(model_id.as_str()));
                let live_caps = live_caps_by_id.get(model_id).cloned();
                let service_caps = capabilities_from_service_kind(custom_kind.or(live_kind));
                // Upstream (:633): library caps hanya untuk LLM (live/service
                // caps di atas tetap menang untuk kind lain); tanpa ketiganya
                // key `capabilities` tidak ditulis.
                let caps = live_caps.or(service_caps).or_else(|| {
                    if kind == LLM_KIND || allow_as_llm {
                        model_caps(provider_id, model_id, static_m)
                    } else {
                        None
                    }
                });
                if let Some(c) = &caps {
                    model["capabilities"] = c.clone();
                }
                if kind == LLM_KIND || allow_as_llm {
                    let mut ctxw = caps.as_ref().and_then(|c| caps_num(c, "contextWindow"));
                    let mut outw = caps.as_ref().and_then(|c| caps_num(c, "maxOutput"));
                    if ctxw.is_none() || outw.is_none() {
                        if let Some(fb) = model_caps(provider_id, model_id, static_m) {
                            if ctxw.is_none() {
                                ctxw = caps_num(&fb, "contextWindow");
                            }
                            if outw.is_none() {
                                outw = caps_num(&fb, "maxOutput");
                            }
                        }
                    }
                    if let Some(v) = ctxw {
                        model["context_length"] = json!(v);
                    }
                    if let Some(v) = outw {
                        model["max_completion_tokens"] = json!(v);
                    }
                    // ponytail: thinking_levels di asal dari thinkingLevels.js
                    // (stub Fase 0) — ditambahkan saat modul itu terport.
                }
                models.push(model);
            }

            // Web search/fetch — provider IS the model.
            if kind_filter.contains(&"webSearch") {
                if let Some(def) = crate::registry::by_id(provider_id) {
                    if def.get("searchConfig").is_some() {
                        models.push(json!({
                            "id": format!("{output_alias}/search"),
                            "object": "model",
                            "kind": "webSearch",
                            "owned_by": output_alias,
                        }));
                    }
                }
            }
            if kind_filter.contains(&"webFetch") {
                if let Some(def) = crate::registry::by_id(provider_id) {
                    if def.get("fetchConfig").is_some() {
                        models.push(json!({
                            "id": format!("{output_alias}/fetch"),
                            "object": "model",
                            "kind": "webFetch",
                            "owned_by": output_alias,
                        }));
                    }
                }
            }
        }
    }

    let mut deduped: Vec<Value> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for model in models {
        let Some(id) = model.get("id").and_then(Value::as_str) else {
            continue;
        };
        if seen.insert(id.to_string()) {
            deduped.push(model);
        }
    }
    Ok(deduped)
}

// ── handlers (OPTIONS + GET, baris 706-741 asal) ───────────────────────────

fn cors_headers() -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert("Access-Control-Allow-Origin", HeaderValue::from_static("*"));
    h.insert(
        "Access-Control-Allow-Methods",
        HeaderValue::from_static("GET, OPTIONS"),
    );
    h.insert(
        "Access-Control-Allow-Headers",
        HeaderValue::from_static("*"),
    );
    h
}

fn json_response(status: StatusCode, body: Value) -> Response {
    let mut h = cors_headers();
    let mut resp = (status, Json(body)).into_response();
    h.remove("Access-Control-Allow-Methods");
    h.remove("Access-Control-Allow-Headers");
    resp.headers_mut().extend(h);
    resp
}

fn server_error(message: &str) -> Response {
    json_response(
        StatusCode::INTERNAL_SERVER_ERROR,
        json!({ "error": { "message": message, "type": "server_error" } }),
    )
}

/// `OPTIONS()` — CORS preflight.
pub async fn options() -> Response {
    let mut resp = Response::new(axum::body::Body::empty());
    *resp.headers_mut() = cors_headers();
    resp
}

/// `GET /v1/models` — OpenAI compatible models list (LLM only by default).
pub async fn get(State(state): State<crate::AppState>, headers: HeaderMap) -> Response {
    let skip_dynamic_fetch = headers
        .get(INTERNAL_MODELS_FETCH_HEADER)
        .and_then(|v| v.to_str().ok())
        == Some("1");
    match build_models_list(&state.db, &[LLM_KIND], skip_dynamic_fetch).await {
        Ok(list) => {
            let mut ctx = match get_key_access_context(&state.db, &headers).await {
                Ok(c) => c,
                Err(e) => return server_error(&e),
            };
            let data = filter_models_list_for_key(&state.db, &mut ctx, list).await;
            json_response(StatusCode::OK, json!({ "object": "list", "data": data }))
        }
        Err(e) => {
            tracing::info!("Error fetching models: {e}");
            server_error(&e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_to_json_emits_only_capability_scalars() {
        // Dikenal dari library: claude-opus-4-8 = vision/pdf/reasoning/search.
        let caps = crate::providers_capabilities::get_capabilities_for_model(
            Some("anthropic"),
            "claude-opus-4-8",
        );
        let v = caps_to_json(&caps);
        let obj = v.as_object().expect("caps object");
        for key in [
            "vision",
            "pdf",
            "audioInput",
            "videoInput",
            "imageOutput",
            "audioOutput",
            "search",
            "tools",
            "reasoning",
            "thinkingFormat",
            "thinkingCanDisable",
            "thinkingEffortSupported",
            "contextWindow",
            "maxOutput",
        ] {
            assert!(obj.contains_key(key), "missing {key}");
        }
        assert_eq!(obj["vision"], Value::Bool(true));
        assert_eq!(obj["thinkingFormat"], json!("claude-adaptive"));
        assert_eq!(obj["contextWindow"], json!(1_000_000));
        // Tidak ada kebocoran field transport/oauth/sekret ke rute publik.
        let text = v.to_string();
        for leak in ["transport", "oauth", "clientSecret", "clientId", "tokenUrl"] {
            assert!(!text.contains(leak), "leaked {leak}");
        }
    }

    #[test]
    fn model_caps_inline_merge_drops_non_allowlisted_keys() {
        assert_eq!(CAPABILITY_KEYS.len(), 18);
        let v = model_caps(
            "anthropic",
            "claude-opus-4-8",
            Some(&json!({
                "capabilities": {
                    "vision": false,
                    "transport": "http",
                    "oauth": {"clientSecret": "x"},
                    "tokenUrl": "https://evil.invalid/token"
                }
            })),
        )
        .expect("caps present");
        let obj = v.as_object().expect("caps object");
        assert_eq!(obj["vision"], Value::Bool(false));
        for leak in ["transport", "oauth", "tokenUrl"] {
            assert!(!obj.contains_key(leak), "leaked {leak} in {v}");
        }
        assert!(obj.keys().all(|k| CAPABILITY_KEYS.contains(&k.as_str())));
    }

    #[test]
    fn caps_to_json_skips_none_fields() {
        let v = caps_to_json(&crate::providers_capabilities::default_capabilities());
        let obj = v.as_object().expect("caps object");
        for key in [
            "thinkingFormat",
            "thinkingRange",
            "thinkingOffType",
            "forcedToolChoice",
            "longDecode",
        ] {
            assert!(!obj.contains_key(key), "should skip None {key}");
        }
        assert_eq!(obj["contextWindow"], json!(200_000));
        assert_eq!(obj["maxOutput"], json!(64_000));
    }
}
