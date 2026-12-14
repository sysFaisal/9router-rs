//! Port 1:1 dari 9router `src/lib/modelCatalog/sync.js` (322 baris).
//!
//! Mapping nama: `getSyncState -> get_sync_state`, `toPricing -> to_pricing`,
//! `build -> build`, `syncModelCatalog -> sync_model_catalog`,
//! `startModelCatalogSync -> start_model_catalog_sync`.
//! Privat asal: `baseId -> base_id`, `writeAtomic -> write_atomic`,
//! `slim -> slim`, `collectEntries -> collect_entries`,
//! `restoreEtag -> restore_etag`.
//! Konstanta: `SYNC_INTERVAL_MS` sama; `CATALOG_URL`, `FETCH_TIMEOUT_MS`,
//! `PROVIDER_ALIASES`, `MODALITY_BY_INPUT`, `LIMIT_TOLERANCE` sama persis.
//!
//! ponytail SEAM: `CATALOG_FILE`/`CATALOG_RAW_FILE`/`CATALOG_VERSION`/
//! `invalidateCatalog`/`installCatalogSource` asal dari
//! `open-sse/providers/catalogOverride.js` — file Rust-nya 5-baris stub
//! belum terport. Seam lokal di bawah: path mengikuti file asal
//! (`<DATA_DIR>/model-catalog.json`, `<DATA_DIR>/model-catalog-raw.json`,
//! versi 3); `invalidate`/`install` adalah no-op terdokumentasi karena
//! `capabilities.rs` existing memang men-skip lapisan katalog (lihat
//! `set_catalog_source` di sana: selalu false). `collect_entries` membaca
//! registry crate-root + `get_capabilities_for_model` crate-root (sumber
//! yang sama seperti impor dinamis asal). Fetch memakai reqwest (timeout
//! 60s, header `accept` + `if-none-match` persis asal).
//! Upgrade path: wiring koordinator mendaftarkan catalogOverride.rs penuh,
//! lalu invalidate/install dipindah ke sana (perilaku file identik).

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::OnceLock;

use serde_json::{json, Map, Value};

pub const CATALOG_URL: &str = "https://models.dev/api.json";
const FETCH_TIMEOUT_MS: u64 = 60000;

pub const SYNC_INTERVAL_MS: u64 = 24 * 60 * 60 * 1000;
const STARTUP_DELAY_MS: u64 = 60 * 1000; // let the server boot and serve first requests
const RETRY_DELAY_MS: u64 = 30 * 60 * 1000;

const MODALITY_BY_INPUT: &[(&str, &str)] = &[
    ("image", "vision"),
    ("pdf", "pdf"),
    ("audio", "audioInput"),
    ("video", "videoInput"),
];
// Ignore limit differences below this: gateways round 200000 vs 202752.
const LIMIT_TOLERANCE: f64 = 0.1;

// 9router provider id -> models.dev provider id (transkripsi `PROVIDER_ALIASES` asal).
pub const PROVIDER_ALIASES: &[(&str, &str)] = &[
    ("github", "github-copilot"),
    ("glm", "zai"),
    ("glm-cn", "zhipuai"),
    ("claude", "anthropic"),
    ("gemini", "google"),
    ("kimi", "moonshotai"),
    ("kimi-cn", "moonshotai-cn"),
    ("qwen", "alibaba"),
    ("qwen-cn", "alibaba-cn"),
    ("zhipu", "zhipuai"),
    ("hunyuan", "tencent"),
    ("doubao", "volcengine"),
    ("cloudflare-ai", "cloudflare-workers-ai"),
];

fn provider_alias(provider: &str) -> Option<&'static str> {
    PROVIDER_ALIASES.iter().find(|(k, _)| *k == provider).map(|(_, v)| *v)
}

pub const CATALOG_VERSION: i64 = 3;

pub fn catalog_file() -> PathBuf {
    data_dir().join("model-catalog.json")
}

pub fn catalog_raw_file() -> PathBuf {
    data_dir().join("model-catalog-raw.json")
}

fn data_dir() -> PathBuf {
    crate::stub_lib_dataDir::get_data_dir()
}

#[derive(Default, Clone)]
struct SyncStateInner {
    running: bool,
    last_sync: Option<i64>,
    last_error: Option<String>,
    last_result: Option<Value>,
    etag: Option<String>,
    file_version: Option<i64>,
}

fn state() -> &'static Mutex<SyncStateInner> {
    static S: OnceLock<Mutex<SyncStateInner>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(SyncStateInner::default()))
}

pub fn get_sync_state() -> Value {
    let s = state().lock().unwrap().clone();
    json!({
        "running": s.running,
        "lastSync": s.last_sync,
        "lastError": s.last_error,
        "lastResult": s.last_result,
        "etag": s.etag,
        "fileVersion": s.file_version,
        "file": catalog_file().to_string_lossy(),
        "url": CATALOG_URL,
        "intervalMs": SYNC_INTERVAL_MS,
    })
}

// "zai-org/GLM-4.6V:free" -> "glm-4.6v"
fn base_id(model_id: &str) -> String {
    let without_vendor = match model_id.rfind('/') {
        Some(i) => &model_id[i + 1..],
        None => model_id,
    };
    let lower = without_vendor.to_lowercase();
    match lower.find(':') {
        Some(i) => lower[..i].to_string(),
        None => lower,
    }
}

fn write_atomic(file: &Path, contents: &str) {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = file.with_extension("json.tmp");
    let _ = std::fs::write(&tmp, contents);
    let _ = std::fs::rename(&tmp, file);
}

// Trimmed copy of the upstream catalog, kept for the add-models skill: same
// models, ~470KB instead of 4.3MB.
fn slim(catalog: &Value) -> Value {
    let mut out = Map::new();
    if let Value::Object(providers) = catalog {
        for (provider_id, provider) in providers {
            let mut models = Map::new();
            if let Some(mobj) = provider.get("models").and_then(Value::as_object) {
                for (model_id, model) in mobj {
                    let inputs: Vec<Value> = model
                        .get("modalities")
                        .and_then(|m| m.get("input"))
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter(|x| x.as_str() != Some("text"))
                                .cloned()
                                .collect()
                        })
                        .unwrap_or_default();
                    let mut entry = Map::new();
                    entry.insert("i".to_string(), Value::Array(inputs));
                    if let Some(c) = model.get("limit").and_then(|l| l.get("context")) {
                        entry.insert("c".to_string(), c.clone());
                    }
                    if let Some(o) = model.get("limit").and_then(|l| l.get("output")) {
                        entry.insert("o".to_string(), o.clone());
                    }
                    if let Some(r) = model.get("reasoning") {
                        entry.insert("r".to_string(), r.clone());
                    }
                    models.insert(model_id.clone(), Value::Object(entry));
                }
            }
            out.insert(provider_id.clone(), Value::Object(models));
        }
    }
    Value::Object(out)
}

fn rates(c: &Value) -> Value {
    let input = c.get("input").cloned().unwrap_or(Value::Null);
    let output = c.get("output").cloned().unwrap_or(Value::Null);
    let mut r = Map::new();
    r.insert("input".to_string(), input);
    let output_val = output.clone();
    r.insert("output".to_string(), output_val.clone());
    let reasoning = c
        .get("reasoning")
        .cloned()
        .unwrap_or_else(|| output_val.clone());
    r.insert("reasoning".to_string(), reasoning);
    if let Some(v) = c.get("cache_read").and_then(Value::as_f64) {
        if v.is_finite() {
            r.insert("cached".to_string(), json!(v));
        }
    }
    if let Some(v) = c.get("cache_write").and_then(Value::as_f64) {
        if v.is_finite() {
            r.insert("cache_creation".to_string(), json!(v));
        }
    }
    Value::Object(r)
}

/// models.dev cost (USD per 1M tokens) -> our pricing shape. A "context" tier
/// (e.g. Claude Haiku 5.5 above 100K prompt tokens) becomes long_context.
pub fn to_pricing(cost: Option<&Value>) -> Option<Value> {
    let cost = cost?;
    if !cost.is_object() {
        return None;
    }
    let input = cost.get("input").and_then(Value::as_f64)?;
    let output = cost.get("output").and_then(Value::as_f64)?;
    if !(input.is_finite() && output.is_finite()) {
        return None;
    }
    let mut pricing = match rates(cost) {
        Value::Object(m) => m,
        _ => return None,
    };
    let tier = cost
        .get("tiers")
        .and_then(Value::as_array)
        .and_then(|tiers| {
            tiers.iter().find(|t| {
                t.get("tier")
                    .and_then(|x| x.get("type"))
                    .and_then(Value::as_str)
                    == Some("context")
                    && t.get("tier")
                        .and_then(|x| x.get("size"))
                        .and_then(Value::as_f64)
                        .map(|v| v.is_finite())
                        .unwrap_or(false)
                    && t.get("input").and_then(Value::as_f64).map(|v| v.is_finite()).unwrap_or(false)
                    && t.get("output").and_then(Value::as_f64).map(|v| v.is_finite()).unwrap_or(false)
            })
        });
    if let Some(tier) = tier {
        let size = tier.get("tier").and_then(|x| x.get("size")).cloned().unwrap_or(Value::Null);
        let tier_rates = rates(tier);
        let mut lc = Map::new();
        lc.insert("threshold".to_string(), size);
        if let Value::Object(rm) = tier_rates {
            for (k, v) in rm {
                lc.insert(k, v);
            }
        }
        pricing.insert("long_context".to_string(), Value::Object(lc));
    }
    Some(Value::Object(pricing))
}

#[derive(Debug, Clone)]
pub struct CatalogEntry {
    pub provider: String,
    pub model: String,
    pub context_length: Option<i64>,
    pub current_context_window: i64,
    pub current_max_output: i64,
}

fn num_field(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

/// `build(catalog, entries)` asal — logika persis (lihat file JS).
pub fn build(catalog: &Value, entries: &[CatalogEntry]) -> Value {
    // Upstream provider id -> the local ids it belongs to...
    let mut local_ids: HashMap<String, Vec<String>> = HashMap::new();
    for e in entries {
        let upstream_id = provider_alias(&e.provider).unwrap_or(&e.provider).to_string();
        let locals = local_ids.entry(upstream_id).or_default();
        if !locals.contains(&e.provider) {
            locals.push(e.provider.clone());
        }
    }

    let by_provider: HashMap<String, HashMap<String, Value>> = HashMap::new();
    let mut providers = Map::new();
    let registry_ids: HashSet<String> = entries.iter().map(|e| e.provider.clone()).collect();
    let mut models = Map::new();
    let mut prices = Map::new();

    let mut by_provider_mut = by_provider;
    if let Value::Object(catalog_obj) = catalog {
        for (provider_id, provider) in catalog_obj {
            let locals: Vec<String> = local_ids.get(provider_id).cloned().unwrap_or_else(|| vec![provider_id.clone()]);
            let mut models_by_id: HashMap<String, Value> = HashMap::new();
            let mut seen: HashSet<String> = HashSet::new();
            if let Some(models_obj) = provider.get("models").and_then(Value::as_object) {
                for (model_id, model) in models_obj {
                    let id = base_id(model_id);
                    models_by_id.insert(id.clone(), model.clone());
                    // A custom gateway can use this catalog ID as its public prefix even
                    // though it has no built-in registry entry to compute a delta against.
                    if !registry_ids.contains(provider_id) {
                        let limit = model.get("limit");
                        let context = limit.and_then(|l| l.get("context")).and_then(Value::as_f64);
                        let output = limit.and_then(|l| l.get("output")).and_then(Value::as_f64);
                        let mut limits = Map::new();
                        if let Some(c) = context {
                            if c.is_finite() && c > 0.0 {
                                limits.insert("contextWindow".to_string(), json!(c as i64));
                            }
                        }
                        if let Some(o) = output {
                            if o.is_finite() && o > 0.0 {
                                limits.insert("maxOutput".to_string(), json!(o as i64));
                            }
                        }
                        if !limits.is_empty() {
                            match providers.entry(provider_id.clone()).or_insert_with(|| Value::Object(Map::new())) {
                                Value::Object(m) => {
                                    m.insert(model_id.clone(), Value::Object(limits));
                                }
                                _ => {}
                            }
                        }
                    }
                    // One entry per provider+model
                    if seen.contains(&id) {
                        continue;
                    }
                    seen.insert(id.clone());
                    let pricing = to_pricing(model.get("cost"));
                    if let Some(pricing) = pricing {
                        for local in &locals {
                            prices.insert(format!("{local}:{id}"), pricing.clone());
                        }
                        if !locals.contains(provider_id) {
                            prices.insert(format!("{provider_id}:{id}"), pricing);
                        }
                    }
                    let mut declared = Map::new();
                    if let Some(inputs) = model
                        .get("modalities")
                        .and_then(|m| m.get("input"))
                        .and_then(Value::as_array)
                    {
                        for input in inputs {
                            let Some(input_str) = input.as_str() else { continue };
                            if let Some((_, key)) = MODALITY_BY_INPUT.iter().find(|(k, _)| *k == input_str) {
                                declared.insert(key.to_string(), json!(true));
                            }
                        }
                    }
                    if !declared.is_empty() {
                        for local in &locals {
                            models.insert(format!("{local}:{id}"), Value::Object(declared.clone()));
                        }
                        if !locals.contains(provider_id) {
                            models.insert(format!("{provider_id}:{id}"), Value::Object(declared));
                        }
                    }
                }
            }
            by_provider_mut.insert(provider_id.clone(), models_by_id);
        }
    }

    // Limits belong to the gateway...
    for e in entries {
        let alias = provider_alias(&e.provider);
        let upstream: Option<String> = if catalog.get(&e.provider).is_some() {
            Some(e.provider.clone())
        } else if let Some(a) = alias {
            if catalog.get(a).is_some() {
                Some(a.to_string())
            } else {
                None
            }
        } else {
            None
        };
        let entry = upstream.and_then(|u| {
            by_provider_mut.get(&u).and_then(|m| m.get(&base_id(&e.model)).cloned())
        });
        let Some(entry) = entry else { continue };

        let mut delta = Map::new();
        let limit = entry.get("limit");
        let context = limit.and_then(|l| l.get("context")).and_then(Value::as_f64).unwrap_or(0.0);
        let output = limit.and_then(|l| l.get("output")).and_then(Value::as_f64).unwrap_or(0.0);
        let has_context_length = e.context_length.map(|c| c != 0).unwrap_or(false);
        if context > 0.0
            && !has_context_length
            && (context - e.current_context_window as f64).abs() / e.current_context_window as f64 > LIMIT_TOLERANCE
        {
            delta.insert("contextWindow".to_string(), json!(context as i64));
        }
        if output > 0.0
            && (output - e.current_max_output as f64).abs() / e.current_max_output as f64 > LIMIT_TOLERANCE
        {
            delta.insert("maxOutput".to_string(), json!(output as i64));
        }
        if !delta.is_empty() {
            match providers.entry(e.provider.clone()).or_insert_with(|| Value::Object(Map::new())) {
                Value::Object(m) => {
                    m.insert(e.model.clone(), Value::Object(delta));
                }
                _ => {}
            }
        }
    }

    // MiniMax can advertise models before the registry lists them...
    let registered_minimax: HashSet<String> = entries
        .iter()
        .filter(|e| e.provider == "minimax")
        .map(|e| base_id(&e.model))
        .collect();
    if let Some(minimax_models) = by_provider_mut.get("minimax").cloned() {
        for (id, entry) in minimax_models {
            if registered_minimax.contains(&id) {
                continue;
            }
            let limit = entry.get("limit");
            let context = limit.and_then(|l| l.get("context")).and_then(Value::as_f64);
            let output = limit.and_then(|l| l.get("output")).and_then(Value::as_f64);
            let mut limits = Map::new();
            if let Some(c) = context {
                if c.is_finite() && c > 0.0 {
                    limits.insert("contextWindow".to_string(), json!(c as i64));
                }
            }
            if let Some(o) = output {
                if o.is_finite() && o > 0.0 {
                    limits.insert("maxOutput".to_string(), json!(o as i64));
                }
            }
            if !limits.is_empty() {
                match providers.entry("minimax".to_string()).or_insert_with(|| Value::Object(Map::new())) {
                    Value::Object(m) => {
                        m.insert(id, Value::Object(limits));
                    }
                    _ => {}
                }
            }
        }
    }

    json!({
        "models": models,
        "providers": providers,
        "prices": prices,
    })
}

// Snapshot every registered model with the capabilities the hand-written tables
// resolve on their own, so build() can tell which upstream values are a change.
// The previous catalog MUST be detached first...
fn collect_entries() -> Vec<CatalogEntry> {
    // setCatalogSource(null) asal — no-op di Rust (capabilities skip katalog).
    let _ = crate::providers_capabilities::set_catalog_source(None);
    let mut entries = Vec::new();
    for provider in crate::registry::all() {
        let Some(models) = provider.models() else { continue };
        for model in models {
            let Some(model_id) = model.get("id").and_then(|v| v.as_str()) else { continue };
            let caps = crate::providers_capabilities::get_capabilities_for_model(Some(provider.id), model_id);
            entries.push(CatalogEntry {
                provider: provider.id.to_string(),
                model: model_id.to_string(),
                context_length: model
                    .get("contextLength")
                    .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))),
                current_context_window: caps.context_window,
                current_max_output: caps.max_output,
            });
        }
    }
    entries
}

fn invalidate_catalog() {
    // Seam (lihat header): catalogOverride.rs belum terport; capabilities.rs
    // men-skip lapisan katalog sehingga tidak ada cache yang perlu dibuang.
}

async fn install_catalog_source() {
    // Seam (lihat header): setCatalogSource no-op di capabilities Rust.
    let _ = crate::providers_capabilities::set_catalog_source(None);
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Run one sync. Returns a summary, or null when it could not complete.
pub async fn sync_model_catalog() -> Option<Value> {
    {
        let mut s = state().lock().unwrap();
        if s.running {
            return None;
        }
        s.running = true;
    }

    let result = sync_model_catalog_inner().await;

    // collectEntries() detaches the reader; put it back whatever happened.
    install_catalog_source().await;
    state().lock().unwrap().running = false;
    result
}

async fn sync_model_catalog_inner() -> Option<Value> {
    let headers: Vec<(String, String)> = {
        let s = state().lock().unwrap();
        let mut h = vec![("accept".to_string(), "application/json".to_string())];
        // A file written by an older schema has to be rebuilt even when upstream is
        // unchanged, so only ask upstream for a 304 when the file is current.
        if s.etag.is_some() && s.file_version == Some(CATALOG_VERSION) {
            h.push((
                "if-none-match".to_string(),
                s.etag.clone().unwrap_or_default(),
            ));
        }
        h
    };

    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(FETCH_TIMEOUT_MS))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            let mut s = state().lock().unwrap();
            s.last_error = Some(e.to_string());
            println!("[modelCatalog] sync failed: {e}");
            return None;
        }
    };

    let mut req = client.get(CATALOG_URL);
    for (k, v) in &headers {
        req = req.header(k.as_str(), v.as_str());
    }
    let response = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            let mut s = state().lock().unwrap();
            s.last_error = Some(e.to_string());
            println!("[modelCatalog] sync failed: {e}");
            return None;
        }
    };

    let status = response.status().as_u16();
    let result: Value = if status == 304 {
        json!({"status": "unchanged"})
    } else if !(200..300).contains(&(status as i32)) {
        let msg = format!("HTTP {status}");
        let mut s = state().lock().unwrap();
        s.last_error = Some(msg.clone());
        println!("[modelCatalog] sync failed: {msg}");
        return None;
    } else {
        let etag = response
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        let catalog: Value = match response.json().await {
            Ok(v) => v,
            Err(e) => {
                let mut s = state().lock().unwrap();
                s.last_error = Some(e.to_string());
                println!("[modelCatalog] sync failed: {e}");
                return None;
            }
        };
        let entries = collect_entries();
        let built = build(&catalog, &entries);
        let models = built.get("models").cloned().unwrap_or(json!({}));
        let providers = built.get("providers").cloned().unwrap_or(json!({}));
        let prices = built.get("prices").cloned().unwrap_or(json!({}));
        let serialized = json!({
            "v": CATALOG_VERSION,
            "etag": etag,
            "syncedAt": now_ms(),
            "models": models,
            "providers": providers,
            "prices": prices,
        })
        .to_string();

        write_atomic(&catalog_file(), &serialized);
        write_atomic(
            &catalog_raw_file(),
            &slim(&catalog).to_string(),
        );

        {
            let mut s = state().lock().unwrap();
            s.etag = etag.clone();
            s.file_version = Some(CATALOG_VERSION);
        }
        invalidate_catalog();
        let models_len = models.as_object().map(|m| m.len()).unwrap_or(0);
        let providers_len = providers.as_object().map(|m| m.len()).unwrap_or(0);
        let bytes = serialized.len();
        println!(
            "[modelCatalog] {models_len} models, {providers_len} providers, {:.1}KB",
            bytes as f64 / 1024.0
        );
        json!({
            "status": "updated",
            "etag": etag,
            "bytes": bytes,
            "models": models_len,
            "providers": providers_len,
        })
    };

    {
        let mut s = state().lock().unwrap();
        s.last_sync = Some(now_ms());
        s.last_error = None;
        s.last_result = Some(result.clone());
    }
    Some(result)
}

// The etag lives in the file we wrote, so a restart can resume from it instead
// of re-downloading 4.3MB to be told nothing changed.
fn restore_etag() {
    match std::fs::read_to_string(catalog_file()) {
        Ok(text) => match serde_json::from_str::<Value>(&text) {
            Ok(parsed) => {
                let mut s = state().lock().unwrap();
                s.etag = parsed.get("etag").and_then(Value::as_str).map(|x| x.to_string());
                s.file_version = Some(parsed.get("v").and_then(Value::as_i64).unwrap_or(1));
                if let Ok(meta) = std::fs::metadata(catalog_file()) {
                    if let Ok(mtime) = meta.modified() {
                        s.last_sync = mtime
                            .duration_since(std::time::UNIX_EPOCH)
                            .ok()
                            .map(|d| d.as_millis() as i64);
                    }
                }
            }
            Err(_) => {
                let mut s = state().lock().unwrap();
                s.etag = None;
                s.file_version = None;
            }
        },
        Err(_) => {
            let mut s = state().lock().unwrap();
            s.etag = None;
            s.file_version = None;
        }
    }
}

static TIMER_STARTED: OnceLock<Mutex<bool>> = OnceLock::new();

fn timer_started() -> &'static Mutex<bool> {
    TIMER_STARTED.get_or_init(|| Mutex::new(false))
}

// Schedule the recurring sync. Disable entirely with MODEL_CATALOG_SYNC=off.
pub fn start_model_catalog_sync() {
    {
        let mut started = timer_started().lock().unwrap();
        if *started {
            return;
        }
        *started = true;
    }
    if std::env::var("MODEL_CATALOG_SYNC")
        .map(|v| v.to_lowercase() == "off")
        .unwrap_or(false)
    {
        return;
    }
    restore_etag();

    tokio::spawn(async move {
        let mut delay = STARTUP_DELAY_MS;
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
            let result = sync_model_catalog().await;
            delay = if result.is_some() {
                SYNC_INTERVAL_MS
            } else {
                RETRY_DELAY_MS
            };
        }
    });
}

pub fn module_name() -> &'static str {
    "src/lib/modelCatalog/sync.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(provider: &str, model: &str, ctx: i64, out: i64) -> CatalogEntry {
        CatalogEntry {
            provider: provider.to_string(),
            model: model.to_string(),
            context_length: None,
            current_context_window: ctx,
            current_max_output: out,
        }
    }

    #[test]
    fn to_pricing_basic_and_tier() {
        assert!(to_pricing(None).is_none());
        assert!(to_pricing(Some(&json!({"input": 1}))).is_none());
        let p = to_pricing(Some(&json!({
            "input": 3, "output": 15, "cache_read": 0.3, "cache_write": 3.75,
            "tiers": [{"tier": {"type": "context", "size": 100000}, "input": 6, "output": 22.5}]
        })))
        .unwrap();
        assert_eq!(p["input"], 3);
        assert_eq!(p["output"], 15);
        assert_eq!(p["reasoning"], 15);
        assert_eq!(p["cached"], 0.3);
        assert_eq!(p["cache_creation"], 3.75);
        assert_eq!(p["long_context"]["threshold"], 100000);
        assert_eq!(p["long_context"]["output"], 22.5);
    }

    #[test]
    fn build_modalities_prices_and_limits() {
        let catalog = json!({
            "anthropic": {"models": {
                "claude-sonnet-4-5": {
                    "modalities": {"input": ["text", "image"]},
                    "limit": {"context": 1000000, "output": 64000},
                    "cost": {"input": 3, "output": 15}
                }
            }},
            "minimax": {"models": {
                "minimax-m-new": {
                    "limit": {"context": 500000, "output": 128000}
                },
                "Vendor/MiniMax-M2:free": {
                    "limit": {"context": 300000, "output": 16000}
                }
            }}
        });
        let entries = vec![
            entry("claude", "claude-sonnet-4-5", 200000, 64000),
            entry("minimax", "minimax-m2", 200000, 64000),
        ];
        let built = build(&catalog, &entries);
        // claude -> anthropic alias: modalities + prices di bawah "claude:".
        assert_eq!(built["models"]["claude:claude-sonnet-4-5"]["vision"], true);
        assert_eq!(built["prices"]["claude:claude-sonnet-4-5"]["input"], 3);
        // Limit delta: context menyimpang >10% dari current.
        assert_eq!(built["providers"]["claude"]["claude-sonnet-4-5"]["contextWindow"], 1000000);
        // MiniMax tak terdaftar diambil dari minimax sendiri.
        assert_eq!(built["providers"]["minimax"]["minimax-m-new"]["contextWindow"], 500000);
        assert_eq!(built["providers"]["minimax"]["minimax-m2"]["contextWindow"], 300000);
        // base_id normalisasi vendor + suffix.
        assert_eq!(base_id("zai-org/GLM-4.6V:free"), "glm-4.6v");
    }

    #[test]
    fn slim_strips_text_modality() {
        let catalog = json!({"p": {"models": {"m": {
            "modalities": {"input": ["text", "image"]},
            "limit": {"context": 10, "output": 5},
            "reasoning": true
        }}}});
        let s = slim(&catalog);
        assert_eq!(s["p"]["m"]["i"], json!(["image"]));
        assert_eq!(s["p"]["m"]["c"], 10);
        assert_eq!(s["p"]["m"]["o"], 5);
        assert_eq!(s["p"]["m"]["r"], true);
    }
}
