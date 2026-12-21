//! Port dari 9router `src/lib/db/repos/usageRepo.js`:
//! statsEmitter, trackPendingRequest, getActiveRequests, saveRequestUsage,
//! getUsageHistory, getUsageStats, getChartData, appendRequestLog (no-op),
//! getRecentLogs. Mapping snake_case seperti repo lain.
//!
//! ponytail #1: state in-memory JS (global._pendingRequests dll) menjadi
//! static Mutex — satu proses, sama seperti asal.
//! ponytail #2: timer pending 60s JS menjadi lazy-prune saat
//! getActiveRequests/track dipanggil (tidak ada task background).
//! ponytail #3: calculateCost — user-pricing dari pricingRepo menang,
//! lalu katalog statis `providers_pricing::get_pricing_for_model`
//! (MODEL/PRICING patterns) + `get_default_pricing()` sebagai base
//! fallback persis asal. Rumus calculateCostFromTokens di-port 1:1 di bawah.
//! ponytail #4: statsEmitter (EventEmitter JS) menjadi broadcast mpsc
//! sederhana tanpa dependensi baru; debounce 150ms dipertahankan.
#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::Result;
use chrono::{Datelike, Local, NaiveDate, TimeZone, Timelike};
use serde_json::{json, Map, Value};
use sqlx::Row;

use super::super::driver::DbPool;
use super::super::helpers::jsonCol::{get_str, now_iso, obj_or_empty, parse_json, stringify_json};
use super::super::helpers::metaStore::{get_meta, set_meta};
use super::super::helpers::nullBytes::strip_null_bytes;
use super::pricingRepo;

pub const PENDING_TIMEOUT: Duration = Duration::from_secs(60);
const RING_CAP: usize = 50;
const CONN_CACHE_TTL: Duration = Duration::from_secs(30);

// ── maskApiKey ────────────────────────────────────────────────────────────
pub fn mask_api_key(key: Option<&str>) -> Option<String> {
    let key = key?;
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return None;
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 12 {
        let first = chars.first().copied().unwrap_or('*');
        return Some(format!("{first}***"));
    }
    let head: String = chars.iter().take(8).collect();
    let tail: String = chars.iter().skip(chars.len() - 4).collect();
    // Keep the tail: keys sharing a machine-id prefix (team keys) must not collide.
    Some(format!("{head}***{tail}"))
}

// ── statsEmitter (ponytail #4) ────────────────────────────────────────────
pub struct StatsEmitter {
    senders: Mutex<Vec<std::sync::mpsc::Sender<String>>>,
    scheduled: Mutex<HashSet<String>>,
}

impl StatsEmitter {
    fn new() -> Self {
        Self { senders: Mutex::new(Vec::new()), scheduled: Mutex::new(HashSet::new()) }
    }
    pub fn subscribe(&self) -> std::sync::mpsc::Receiver<String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.senders.lock().unwrap().push(tx);
        rx
    }
    fn emit_now(&self, event: &str) {
        let mut senders = self.senders.lock().unwrap();
        senders.retain(|tx| tx.send(event.to_string()).is_ok());
    }
    /// `scheduleStatsEvent(event, delayMs)` asal: trailing debounce — timer
    /// pertama dijadwalkan, event berikut dalam window diabaikan (bukan
    /// leading throttle).
    pub fn emit(self: &std::sync::Arc<Self>, event: &str, debounce_ms: u64) {
        {
            let mut scheduled = self.scheduled.lock().unwrap();
            if !scheduled.insert(event.to_string()) {
                return;
            }
        }
        let this = std::sync::Arc::clone(self);
        let event_owned = event.to_string();
        let fire = move || {
            this.scheduled.lock().unwrap().remove(&event_owned);
            this.emit_now(&event_owned);
        };
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                handle.spawn(async move {
                    tokio::time::sleep(Duration::from_millis(debounce_ms)).await;
                    fire();
                });
            }
            Err(_) => fire(),
        }
    }
}

static STATS_EMITTER: std::sync::OnceLock<std::sync::Arc<StatsEmitter>> = std::sync::OnceLock::new();
pub fn stats_emitter() -> std::sync::Arc<StatsEmitter> {
    STATS_EMITTER.get_or_init(|| std::sync::Arc::new(StatsEmitter::new())).clone()
}

// ── pending requests (ponytail #1, #2) ────────────────────────────────────
#[derive(Default)]
struct PendingState {
    by_model: HashMap<String, i64>,
    by_account: HashMap<String, HashMap<String, i64>>,
    expiries: HashMap<String, Instant>,
    last_error_provider: String,
    last_error_ts: Option<Instant>,
}

static PENDING: std::sync::OnceLock<Mutex<PendingState>> = std::sync::OnceLock::new();

fn pending() -> &'static Mutex<PendingState> {
    PENDING.get_or_init(|| Mutex::new(PendingState::default()))
}

fn prune_expired(state: &mut PendingState) {
    let now = Instant::now();
    let expired: Vec<String> = state.expiries.iter().filter(|(_, t)| **t <= now).map(|(k, _)| k.clone()).collect();
    for timer_key in expired {
        state.expiries.remove(&timer_key);
        if let Some((connection_id, model_key)) = timer_key.split_once('|') {
            if let Some(c) = state.by_model.get(model_key).copied() {
                if c > 0 {
                    state.by_model.insert(model_key.to_string(), 0);
                }
            }
            if let Some(m) = state.by_account.get_mut(connection_id) {
                if let Some(c) = m.get(model_key).copied() {
                    if c > 0 {
                        m.insert(model_key.to_string(), 0);
                    }
                }
            }
        }
    }
    state.by_model.retain(|_, v| *v != 0);
}

/// `trackPendingRequest(model, provider, connectionId, started, error=false)`
pub fn track_pending_request(model: &str, provider: &str, connection_id: &str, started: bool, error: bool) {
    let model_key = if !provider.is_empty() { format!("{model} ({provider})") } else { model.to_string() };
    let timer_key = format!("{connection_id}|{model_key}");
    {
        let mut state = pending().lock().unwrap();
        prune_expired(&mut state);
        let cur = state.by_model.entry(model_key.clone()).or_insert(0);
        *cur = (*cur + if started { 1 } else { -1 }).max(0);
        if state.by_model.get(&model_key) == Some(&0) {
            state.by_model.remove(&model_key);
        }
        if !connection_id.is_empty() {
            let by_acct = state.by_account.entry(connection_id.to_string()).or_default();
            let c = by_acct.entry(model_key.clone()).or_insert(0);
            *c = (*c + if started { 1 } else { -1 }).max(0);
            if by_acct.get(&model_key) == Some(&0) {
                by_acct.remove(&model_key);
            }
            if by_acct.is_empty() {
                state.by_account.remove(connection_id);
            }
        }
        if started {
            state.expiries.insert(timer_key.clone(), Instant::now() + PENDING_TIMEOUT);
        } else {
            state.expiries.remove(&timer_key);
        }
        if !started && error && !provider.is_empty() {
            state.last_error_provider = provider.to_lowercase();
            state.last_error_ts = Some(Instant::now());
        }
    }
    stats_emitter().emit("pending", 150);
}

#[derive(Default)]
struct RecentRing {
    items: Vec<Value>,
    initialized: bool,
}

static RECENT_RING: Mutex<RecentRing> = Mutex::new(RecentRing { items: Vec::new(), initialized: false });

fn push_to_ring(entry: &Value) {
    let mut ring = RECENT_RING.lock().unwrap();
    ring.items.push(entry.clone());
    if ring.items.len() > RING_CAP {
        let drop = ring.items.len() - RING_CAP;
        ring.items.drain(0..drop);
    }
}

#[derive(Default)]
struct ConnCache {
    map: HashMap<String, String>,
    at: Option<Instant>,
}

static CONN_CACHE: std::sync::OnceLock<Mutex<ConnCache>> = std::sync::OnceLock::new();

fn conn_cache() -> &'static Mutex<ConnCache> {
    CONN_CACHE.get_or_init(|| Mutex::new(ConnCache::default()))
}

async fn get_connection_map_cached(db: &DbPool) -> HashMap<String, String> {
    {
        let cache = conn_cache().lock().unwrap();
        if let Some(at) = cache.at {
            if at.elapsed() < CONN_CACHE_TTL {
                return cache.map.clone();
            }
        }
    }
    let mut map = HashMap::new();
    if let Ok(all) = super::connectionsRepo::get_provider_connections(db, &json!({})).await {
        for c in &all {
            if let Some(id) = get_str(c, "id") {
                let label = get_str(c, "name").or_else(|| get_str(c, "email")).unwrap_or(id).to_string();
                map.insert(id.to_string(), label);
            }
        }
    }
    if let Ok(mut cache) = conn_cache().lock() {
        cache.map = map.clone();
        cache.at = Some(Instant::now());
    }
    map
}

async fn ensure_ring_initialized(db: &DbPool) {
    {
        let ring = RECENT_RING.lock().unwrap();
        if ring.initialized {
            return;
        }
    }
    RECENT_RING.lock().unwrap().initialized = true;
    if let Ok(mut rows) = sqlx::query("SELECT timestamp, provider, model, connectionId, apiKey, endpoint, cost, status, tokens FROM usageHistory ORDER BY id DESC LIMIT ?")
        .bind(RING_CAP as i64)
        .fetch_all(db)
        .await
    {
        rows.reverse();
        let items: Vec<Value> = rows
            .iter()
            .map(|r| {
                json!({
                    "timestamp": r.get::<String, _>("timestamp"),
                    "provider": r.get::<Option<String>, _>("provider"),
                    "model": r.get::<Option<String>, _>("model"),
                    "connectionId": r.get::<Option<String>, _>("connectionId"),
                    "apiKey": r.get::<Option<String>, _>("apiKey"),
                    "endpoint": r.get::<Option<String>, _>("endpoint"),
                    "cost": r.get::<f64, _>("cost"),
                    "status": r.get::<Option<String>, _>("status"),
                    "tokens": parse_json(Some(&r.get::<Option<String>, _>("tokens").unwrap_or_default()), json!({})),
                })
            })
            .collect();
        RECENT_RING.lock().unwrap().items = items;
    }
}

fn re_split_model_key(model_key: &str) -> (String, String) {
    // modelKey.match(/^(.*) \((.*)\)$/)
    if let Some(open) = model_key.rfind(" (") {
        if model_key.ends_with(')') {
            return (model_key[..open].to_string(), model_key[open + 2..model_key.len() - 1].to_string());
        }
    }
    (model_key.to_string(), "unknown".to_string())
}

/// `getActiveRequests()` → { activeRequests, recentRequests, errorProvider }
pub async fn get_active_requests(db: &DbPool) -> Result<Value> {
    let connection_map = get_connection_map_cached(db).await;
    let (by_account, error_provider) = {
        let mut state = pending().lock().unwrap();
        prune_expired(&mut state);
        let err = match state.last_error_ts {
            Some(t) if t.elapsed() < Duration::from_secs(10) => state.last_error_provider.clone(),
            _ => String::new(),
        };
        (state.by_account.clone(), err)
    };

    let mut active_requests: Vec<Value> = Vec::new();
    for (connection_id, models) in &by_account {
        for (model_key, count) in models {
            if *count > 0 {
                let account_name = connection_map
                    .get(connection_id)
                    .cloned()
                    .unwrap_or_else(|| format!("Account {}...", connection_id.chars().take(8).collect::<String>()));
                let (model, provider) = re_split_model_key(model_key);
                active_requests.push(json!({
                    "model": model,
                    "provider": provider,
                    "account": account_name,
                    "count": count,
                }));
            }
        }
    }

    ensure_ring_initialized(db).await;
    let items: Vec<Value> = RECENT_RING.lock().unwrap().items.clone();
    let mut sorted = items;
    sorted.sort_by(|a, b| {
        let ta = get_str(a, "timestamp").unwrap_or("");
        let tb = get_str(b, "timestamp").unwrap_or("");
        tb.cmp(ta)
    });
    let mut seen: HashSet<String> = HashSet::new();
    let mut recent_requests: Vec<Value> = Vec::new();
    for e in &sorted {
        let t = e.get("tokens").cloned().unwrap_or(json!({}));
        let prompt = t.get("prompt_tokens").and_then(Value::as_i64).or_else(|| t.get("input_tokens").and_then(Value::as_i64)).unwrap_or(0);
        let completion = t.get("completion_tokens").and_then(Value::as_i64).or_else(|| t.get("output_tokens").and_then(Value::as_i64)).unwrap_or(0);
        if prompt == 0 && completion == 0 {
            continue;
        }
        let ts = get_str(e, "timestamp").unwrap_or("");
        let minute = if ts.len() >= 16 { &ts[..16] } else { "" };
        let provider = get_str(e, "provider").unwrap_or("");
        let model = get_str(e, "model").unwrap_or("");
        let key = format!("{model}|{provider}|{prompt}|{completion}|{minute}");
        if !seen.insert(key) {
            continue;
        }
        recent_requests.push(json!({
            "timestamp": e.get("timestamp").cloned().unwrap_or(Value::Null),
            "model": e.get("model").cloned().unwrap_or(Value::Null),
            "provider": if provider.is_empty() { "" } else { provider },
            "promptTokens": prompt,
            "completionTokens": completion,
            "status": e.get("status").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("ok"),
        }));
        if recent_requests.len() >= 20 {
            break;
        }
    }

    Ok(json!({
        "activeRequests": active_requests,
        "recentRequests": recent_requests,
        "errorProvider": error_provider,
    }))
}

// ── cost (calculateCostFromTokens 1:1 dari open-sse/providers/pricing.js) ──
pub fn calculate_cost_from_tokens(tokens: &Value, pricing: &Value) -> f64 {
    let g = |k: &str| tokens.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let input_tokens = {
        let v = tokens.get("prompt_tokens").and_then(Value::as_f64);
        match v {
            Some(n) if n != 0.0 => n,
            _ => tokens.get("input_tokens").and_then(Value::as_f64).unwrap_or(0.0),
        }
    };
    let cached_tokens = {
        let v = tokens.get("cached_tokens").and_then(Value::as_f64);
        match v {
            Some(n) if n != 0.0 => n,
            _ => tokens.get("cache_read_input_tokens").and_then(Value::as_f64).unwrap_or(0.0),
        }
    };
    let cache_creation_tokens = g("cache_creation_input_tokens");
    // prompt_tokens is cache-inclusive: cached + cache_creation are subsets.
    let non_cached_input = (input_tokens - cached_tokens - cache_creation_tokens).max(0.0);

    let rate = |name: &str| pricing.get(name).and_then(Value::as_f64);
    let (input_rate, cached_rate, output_rate, reasoning_rate, cc_rate, cc1h_rate) = {
        let lc = pricing.get("long_context");
        let threshold = lc.and_then(|l| l.get("threshold")).and_then(Value::as_f64);
        let use_lc = lc.is_some() && threshold.map(|t| input_tokens > t).unwrap_or(false);
        let src = if use_lc { lc.unwrap() } else { pricing };
        let get = |k: &str| src.get(k).and_then(Value::as_f64).or_else(|| pricing.get(k).and_then(Value::as_f64));
        (
            get("input").unwrap_or(0.0),
            get("cached").or_else(|| get("input")),
            get("output").unwrap_or(0.0),
            get("reasoning"),
            get("cache_creation"),
            get("cache_creation_1h"),
        )
    };

    let mut cost = non_cached_input * (input_rate / 1_000_000.0);
    if cached_tokens > 0.0 {
        cost += cached_tokens * (cached_rate.unwrap_or(input_rate) / 1_000_000.0);
    }
    let output_tokens = {
        let v = tokens.get("completion_tokens").and_then(Value::as_f64);
        match v {
            Some(n) if n != 0.0 => n,
            _ => tokens.get("output_tokens").and_then(Value::as_f64).unwrap_or(0.0),
        }
    };
    cost += output_tokens * (output_rate / 1_000_000.0);
    let reasoning_tokens = g("reasoning_tokens");
    if reasoning_tokens > 0.0 {
        cost += reasoning_tokens * (reasoning_rate.unwrap_or(0.0) / 1_000_000.0);
    }
    if cache_creation_tokens > 0.0 {
        let one_hour = cache_creation_tokens.min(g("cache_creation_1h_input_tokens"));
        let five_minute = cache_creation_tokens - one_hour;
        cost += five_minute * (cc_rate.unwrap_or(input_rate) / 1_000_000.0);
        cost += one_hour * (cc1h_rate.unwrap_or(input_rate * 2.0) / 1_000_000.0);
    }
    cost
}

/// `PROVIDER_PRICING` statis (`getDefaultPricing()`) sebagai JSON
/// `{provider: {model: {input,output,cached,reasoning,cache_creation}}}` —
/// bentuk yang sama dengan argumen `base_pricing` pemanggil lama (`{}`).
/// ponytail: dibangun sekali via OnceLock (katalog kecil, linear scan).
fn default_base_pricing_json() -> &'static Value {
    static CACHE: OnceLock<Value> = OnceLock::new();
    CACHE.get_or_init(|| {
        let mut root = Map::new();
        for (provider, models) in crate::providers_pricing::get_default_pricing() {
            let mut pmap = Map::new();
            for (model, p) in *models {
                let mut entry = Map::new();
                if let Some(v) = p.input { entry.insert("input".into(), json!(v)); }
                if let Some(v) = p.output { entry.insert("output".into(), json!(v)); }
                if let Some(v) = p.cached { entry.insert("cached".into(), json!(v)); }
                if let Some(v) = p.reasoning { entry.insert("reasoning".into(), json!(v)); }
                if let Some(v) = p.cache_creation { entry.insert("cache_creation".into(), json!(v)); }
                pmap.insert(model.to_string(), Value::Object(entry));
            }
            root.insert(provider.to_string(), Value::Object(pmap));
        }
        Value::Object(root)
    })
}

async fn calculate_cost(db: &DbPool, provider: Option<&str>, model: Option<&str>, tokens: &Value, base_pricing: &Value) -> f64 {
    let (Some(provider), Some(model)) = (provider, model) else { return 0.0 };
    if tokens.as_object().map(|o| o.is_empty()).unwrap_or(true) || provider.is_empty() || model.is_empty() {
        return 0.0;
    }
    // Urutan asal: user pricing -> base_pricing pemanggil -> katalog default.
    // Pemanggil lama mengirim `{}` sehingga katalog default yang dipakai.
    let effective = if base_pricing.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
        base_pricing
    } else {
        default_base_pricing_json()
    };
    if let Ok(Some(pricing)) = pricingRepo::get_pricing_for_model(db, Some(provider), Some(model), effective).await {
        return calculate_cost_from_tokens(tokens, &pricing);
    }
    // Fallback katalog penuh (MODEL_PRICING/PATTERN, bukan hanya PROVIDER).
    if let Some(p) = crate::providers_pricing::get_pricing_for_model(Some(provider), Some(model)) {
        let mut entry = Map::new();
        if let Some(v) = p.input { entry.insert("input".into(), json!(v)); }
        if let Some(v) = p.output { entry.insert("output".into(), json!(v)); }
        if let Some(v) = p.cached { entry.insert("cached".into(), json!(v)); }
        if let Some(v) = p.reasoning { entry.insert("reasoning".into(), json!(v)); }
        if let Some(v) = p.cache_creation { entry.insert("cache_creation".into(), json!(v)); }
        return calculate_cost_from_tokens(tokens, &Value::Object(entry));
    }
    0.0
}

fn get_local_date_key(timestamp: Option<&str>) -> String {
    let now = Local::now();
    let d = timestamp
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&Local))
        .unwrap_or(now);
    format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
}

fn add_to_counter(target: &mut Map<String, Value>, key: &str, values: &Value) {
    let entry = target.entry(key.to_string()).or_insert_with(|| {
        json!({ "requests": 0, "promptTokens": 0, "completionTokens": 0, "cachedTokens": 0, "cost": 0.0 })
    });
    let bump = |entry: &mut Value, field: &str, delta: &Value| {
        let cur = entry.get(field).and_then(Value::as_f64).unwrap_or(0.0);
        let add = delta.as_f64().unwrap_or(0.0);
        entry.as_object_mut().unwrap().insert(field.into(), json!(cur + add));
    };
    let requests_delta = values.get("requests").cloned().unwrap_or(json!(1));
    bump(entry, "requests", &requests_delta);
    for f in ["promptTokens", "completionTokens", "cachedTokens", "cost"] {
        let d = values.get(f).cloned().unwrap_or(json!(0));
        bump(entry, f, &d);
    }
    if let Some(meta) = values.get("meta").and_then(Value::as_object) {
        let obj = entry.as_object_mut().unwrap();
        for (k, v) in meta {
            obj.insert(k.clone(), v.clone());
        }
    }
}

fn tok_i64(tokens: &Value, a: &str, b: &str) -> i64 {
    tokens.get(a).and_then(Value::as_i64).or_else(|| tokens.get(b).and_then(Value::as_i64)).unwrap_or(0)
}

fn aggregate_entry_to_day(day: &mut Map<String, Value>, entry: &Value) {
    let tokens = entry.get("tokens").cloned().unwrap_or(Value::Null);
    let prompt_tokens = tok_i64(&tokens, "prompt_tokens", "input_tokens");
    let completion_tokens = tok_i64(&tokens, "completion_tokens", "output_tokens");
    let cached_tokens = tok_i64(&tokens, "cached_tokens", "cache_read_input_tokens");
    let cost = entry.get("cost").and_then(Value::as_f64).unwrap_or(0.0);
    let vals = json!({
        "promptTokens": prompt_tokens,
        "completionTokens": completion_tokens,
        "cachedTokens": cached_tokens,
        "cost": cost,
    });

    let bump_day = |day: &mut Map<String, Value>, field: &str, delta: f64| {
        let cur = day.get(field).and_then(Value::as_f64).unwrap_or(0.0);
        day.insert(field.into(), json!(cur + delta));
    };
    bump_day(day, "requests", 1.0);
    bump_day(day, "promptTokens", prompt_tokens as f64);
    bump_day(day, "completionTokens", completion_tokens as f64);
    bump_day(day, "cachedTokens", cached_tokens as f64);
    bump_day(day, "cost", cost);

    for group in ["byProvider", "byModel", "byAccount", "byApiKey", "byEndpoint"] {
        if !day.contains_key(group) {
            day.insert(group.into(), json!({}));
        }
    }
    let provider = get_str(entry, "provider").unwrap_or("");
    let model = get_str(entry, "model").unwrap_or("");
    if !provider.is_empty() {
        let by_provider = day.get_mut("byProvider").unwrap().as_object_mut().unwrap();
        add_to_counter(by_provider, provider, &vals);
    }
    let model_key = if !provider.is_empty() { format!("{model}|{provider}") } else { model.to_string() };
    {
        let mut v = vals.clone();
        v.as_object_mut().unwrap().insert("meta".into(), json!({ "rawModel": entry.get("model").cloned().unwrap_or(Value::Null), "provider": entry.get("provider").cloned().unwrap_or(Value::Null) }));
        let by_model = day.get_mut("byModel").unwrap().as_object_mut().unwrap();
        add_to_counter(by_model, &model_key, &v);
    }
    if let Some(conn) = get_str(entry, "connectionId").filter(|s| !s.is_empty()) {
        let mut v = vals.clone();
        v.as_object_mut().unwrap().insert("meta".into(), json!({ "rawModel": entry.get("model").cloned().unwrap_or(Value::Null), "provider": entry.get("provider").cloned().unwrap_or(Value::Null) }));
        let by_account = day.get_mut("byAccount").unwrap().as_object_mut().unwrap();
        add_to_counter(by_account, conn, &v);
    }
    let api_key_val = get_str(entry, "apiKey").filter(|s| !s.is_empty()).unwrap_or("local-no-key");
    let ak_model_key = format!("{api_key_val}|{model}|{}", if provider.is_empty() { "unknown" } else { provider });
    {
        let mut v = vals.clone();
        v.as_object_mut().unwrap().insert("meta".into(), json!({ "rawModel": entry.get("model").cloned().unwrap_or(Value::Null), "provider": entry.get("provider").cloned().unwrap_or(Value::Null), "apiKey": entry.get("apiKey").cloned().unwrap_or(Value::Null) }));
        let by_api_key = day.get_mut("byApiKey").unwrap().as_object_mut().unwrap();
        add_to_counter(by_api_key, &ak_model_key, &v);
    }
    let endpoint = get_str(entry, "endpoint").filter(|s| !s.is_empty()).unwrap_or("Unknown");
    let ep_key = format!("{endpoint}|{model}|{}", if provider.is_empty() { "unknown" } else { provider });
    {
        let mut v = vals.clone();
        v.as_object_mut().unwrap().insert("meta".into(), json!({ "endpoint": endpoint, "rawModel": entry.get("model").cloned().unwrap_or(Value::Null), "provider": entry.get("provider").cloned().unwrap_or(Value::Null) }));
        let by_endpoint = day.get_mut("byEndpoint").unwrap().as_object_mut().unwrap();
        add_to_counter(by_endpoint, &ep_key, &v);
    }
}

/// `saveRequestUsage(entry)` — 3 writes dalam SATU transaction.
/// `base_pricing` = PROVIDER_PRICING statis; `{}` dari pemanggil lama jatuh
/// ke `get_default_pricing()` + katalog `get_pricing_for_model` di calculate_cost.
pub async fn save_request_usage(db: &DbPool, entry: &Value, base_pricing: &Value) -> Result<()> {
    let mut entry = entry.clone();
    if get_str(&entry, "timestamp").is_none() {
        entry.as_object_mut().unwrap().insert("timestamp".into(), Value::String(now_iso()));
    }
    let cost = calculate_cost(db, get_str(&entry, "provider"), get_str(&entry, "model"), entry.get("tokens").unwrap_or(&Value::Null), base_pricing).await;
    entry.as_object_mut().unwrap().insert("cost".into(), json!(cost));

    let tokens = entry.get("tokens").cloned().unwrap_or(json!({}));
    let prompt_tokens = tok_i64(&tokens, "prompt_tokens", "input_tokens");
    let completion_tokens = tok_i64(&tokens, "completion_tokens", "output_tokens");

    let mut tx = crate::db::driver::begin_immediate(db).await?;
    let existing = sqlx::query(
        "SELECT id, endpoint FROM usageHistory WHERE timestamp = ? AND COALESCE(provider, '') = COALESCE(?, '') AND COALESCE(model, '') = COALESCE(?, '') AND COALESCE(connectionId, '') = COALESCE(?, '') AND COALESCE(apiKey, '') = COALESCE(?, '') AND promptTokens = ? AND completionTokens = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(get_str(&entry, "timestamp").unwrap_or(""))
    .bind(get_str(&entry, "provider"))
    .bind(get_str(&entry, "model"))
    .bind(get_str(&entry, "connectionId"))
    .bind(get_str(&entry, "apiKey"))
    .bind(prompt_tokens)
    .bind(completion_tokens)
    .fetch_optional(&mut *tx)
    .await?;

    if let Some(existing) = existing {
        let endpoint_none: Option<String> = existing.get("endpoint");
        if endpoint_none.is_none() {
            if let Some(ep) = get_str(&entry, "endpoint") {
                sqlx::query("UPDATE usageHistory SET endpoint = ? WHERE id = ?")
                    .bind(ep)
                    .bind(existing.get::<i64, _>("id"))
                    .execute(&mut *tx)
                    .await?;
            }
        }
        tx.commit().await?;
        return Ok(());
    }

    sqlx::query("INSERT INTO usageHistory(timestamp, provider, model, connectionId, apiKey, endpoint, promptTokens, completionTokens, cost, status, tokens, meta) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(strip_null_bytes(get_str(&entry, "timestamp").unwrap_or("")))
        .bind(get_str(&entry, "provider").map(strip_null_bytes))
        .bind(get_str(&entry, "model").map(strip_null_bytes))
        .bind(get_str(&entry, "connectionId").map(strip_null_bytes))
        .bind(get_str(&entry, "apiKey").map(strip_null_bytes))
        .bind(get_str(&entry, "endpoint").map(strip_null_bytes))
        .bind(prompt_tokens)
        .bind(completion_tokens)
        .bind(entry.get("cost").and_then(Value::as_f64).unwrap_or(0.0))
        .bind(strip_null_bytes(get_str(&entry, "status").unwrap_or("ok")))
        .bind(strip_null_bytes(&stringify_json(&tokens)))
        .bind(strip_null_bytes(&stringify_json(&json!({}))))
        .execute(&mut *tx)
        .await?;

    let date_key = get_local_date_key(get_str(&entry, "timestamp"));
    let row = sqlx::query("SELECT data FROM usageDaily WHERE dateKey = ?").bind(&date_key).fetch_optional(&mut *tx).await?;
    let mut day: Map<String, Value> = match row {
        Some(r) => parse_json(Some(&r.get::<String, _>("data")), json!({})).as_object().cloned().unwrap_or_default(),
        None => json!({
            "requests": 0, "promptTokens": 0, "completionTokens": 0, "cost": 0.0,
            "byProvider": {}, "byModel": {}, "byAccount": {}, "byApiKey": {}, "byEndpoint": {},
        })
        .as_object()
        .cloned()
        .unwrap(),
    };
    aggregate_entry_to_day(&mut day, &entry);
    sqlx::query("INSERT INTO usageDaily(dateKey, data) VALUES(?, ?) ON CONFLICT(dateKey) DO UPDATE SET data = excluded.data")
        .bind(&date_key)
        .bind(strip_null_bytes(&stringify_json(&Value::Object(day))))
        .execute(&mut *tx)
        .await?;

    let cur_row = sqlx::query("SELECT value FROM _meta WHERE key = 'totalRequestsLifetime'")
        .fetch_optional(&mut *tx)
        .await?;
    let next: i64 = cur_row
        .as_ref()
        .and_then(|r| r.try_get::<String, _>("value").ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
        + 1;
    sqlx::query("INSERT INTO _meta(key, value) VALUES('totalRequestsLifetime', ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(next.to_string())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    push_to_ring(&entry);
    stats_emitter().emit("update", 2000);
    Ok(())
}

/// `getUsageHistory(filter = {})`
pub async fn get_usage_history(db: &DbPool, filter: &Value) -> Result<Vec<Value>> {
    let mut conds: Vec<String> = Vec::new();
    let mut binds: Vec<Value> = Vec::new();
    if let Some(p) = get_str(filter, "provider") {
        if !p.is_empty() {
            conds.push("provider = ?".into());
            binds.push(Value::String(p.to_string()));
        }
    }
    if let Some(m) = get_str(filter, "model") {
        if !m.is_empty() {
            conds.push("model = ?".into());
            binds.push(Value::String(m.to_string()));
        }
    }
    if let Some(sd) = get_str(filter, "startDate") {
        conds.push("timestamp >= ?".into());
        binds.push(Value::String(sd.to_string()));
    }
    if let Some(ed) = get_str(filter, "endDate") {
        conds.push("timestamp <= ?".into());
        binds.push(Value::String(ed.to_string()));
    }
    let where_sql = if conds.is_empty() { String::new() } else { format!("WHERE {}", conds.join(" AND ")) };
    let sql = format!("SELECT timestamp, provider, model, connectionId, apiKey, endpoint, cost, status, tokens FROM usageHistory {where_sql} ORDER BY id ASC");
    let mut q = sqlx::query(&sql);
    for b in &binds {
        q = q.bind(b.as_str().unwrap_or(""));
    }
    let rows = q.fetch_all(db).await?;
    Ok(rows
        .iter()
        .map(|r| {
            json!({
                "timestamp": r.get::<String, _>("timestamp"),
                "provider": r.get::<Option<String>, _>("provider"),
                "model": r.get::<Option<String>, _>("model"),
                "connectionId": r.get::<Option<String>, _>("connectionId"),
                "apiKeyMasked": mask_api_key(r.get::<Option<String>, _>("apiKey").as_deref()),
                "endpoint": r.get::<Option<String>, _>("endpoint"),
                "cost": r.get::<f64, _>("cost"),
                "status": r.get::<Option<String>, _>("status"),
                "tokens": parse_json(r.get::<Option<String>, _>("tokens").as_deref(), json!({})),
            })
        })
        .collect())
}

async fn load_days_in_range(db: &DbPool, max_days: Option<i64>) -> Result<Vec<(String, Value)>> {
    let rows = match max_days {
        None => sqlx::query("SELECT dateKey, data FROM usageDaily ORDER BY dateKey ASC").fetch_all(db).await?,
        Some(max_days) => {
            let today = Local::now().date_naive();
            let cutoff_date = today.checked_sub_days(chrono::Days::new((max_days - 1).max(0) as u64)).unwrap_or(today);
            let cutoff_key = format!("{:04}-{:02}-{:02}", cutoff_date.year(), cutoff_date.month(), cutoff_date.day());
            sqlx::query("SELECT dateKey, data FROM usageDaily WHERE dateKey >= ? ORDER BY dateKey ASC")
                .bind(cutoff_key)
                .fetch_all(db)
                .await?
        }
    };
    Ok(rows.iter().map(|r| (r.get::<String, _>("dateKey"), parse_json(Some(&r.get::<String, _>("data")), json!({})))).collect())
}

fn empty_counter() -> Value {
    json!({ "requests": 0, "promptTokens": 0, "completionTokens": 0, "cachedTokens": 0, "cost": 0.0 })
}

fn accumulate_counter(map: &mut Map<String, Value>, key: &str, src: &Value, fields: &[&str]) {
    let entry = map.entry(key.to_string()).or_insert_with(empty_counter);
    let obj = entry.as_object_mut().unwrap();
    for f in fields {
        let cur = obj.get(*f).and_then(Value::as_f64).unwrap_or(0.0);
        let add = src.get(*f).and_then(Value::as_f64).unwrap_or(0.0);
        obj.insert(f.to_string(), json!(cur + add));
    }
}

fn split_key2(key: &str) -> (String, String) {
    match key.split_once('|') {
        Some((a, b)) => (a.to_string(), b.to_string()),
        None => (key.to_string(), String::new()),
    }
}

/// `getUsageStats(period = "all")` — port agregasi harian + overlay lastUsed.
/// Periode "24h"/"today" dari history live persis seperti asal.
pub async fn get_usage_stats(db: &DbPool, period: &str) -> Result<Value> {
    let connection_map = get_connection_map_cached(db).await;
    let mut node_names: HashMap<String, String> = HashMap::new();
    if let Ok(nodes) = super::nodesRepo::get_provider_nodes(db, &json!({})).await {
        for n in &nodes {
            if let (Some(id), Some(name)) = (get_str(n, "id"), get_str(n, "name")) {
                if !id.is_empty() && !name.is_empty() {
                    node_names.insert(id.to_string(), name.to_string());
                }
            }
        }
    }
    let mut api_key_map: HashMap<String, Value> = HashMap::new();
    if let Ok(keys) = super::apiKeysRepo::get_api_keys(db).await {
        for k in &keys {
            if let Some(key) = get_str(k, "key") {
                api_key_map.insert(
                    key.trim().to_string(),
                    json!({ "name": k.get("name").cloned().unwrap_or(Value::Null), "id": k.get("id").cloned().unwrap_or(Value::Null), "createdAt": k.get("createdAt").cloned().unwrap_or(Value::Null) }),
                );
            }
        }
    }

    // recentRequests (last 100 → dedup → 20)
    let recent_rows = sqlx::query("SELECT timestamp, provider, model, tokens, status FROM usageHistory ORDER BY id DESC LIMIT 100")
        .fetch_all(db)
        .await?;
    let mut seen: HashSet<String> = HashSet::new();
    let mut recent_requests: Vec<Value> = Vec::new();
    for r in &recent_rows {
        let t = parse_json(r.get::<Option<String>, _>("tokens").as_deref(), json!({}));
        let prompt = tok_i64(&t, "prompt_tokens", "input_tokens");
        let completion = tok_i64(&t, "completion_tokens", "output_tokens");
        let cached = tok_i64(&t, "cached_tokens", "cache_read_input_tokens");
        if prompt == 0 && completion == 0 {
            continue;
        }
        let ts: String = r.get("timestamp");
        let minute = if ts.len() >= 16 { &ts[..16] } else { "" };
        let provider = r.get::<Option<String>, _>("provider").unwrap_or_default();
        let model = r.get::<Option<String>, _>("model").unwrap_or_default();
        let key = format!("{model}|{provider}|{prompt}|{completion}|{minute}");
        if !seen.insert(key) {
            continue;
        }
        recent_requests.push(json!({
            "timestamp": ts,
            "model": r.get::<Option<String>, _>("model"),
            "provider": if provider.is_empty() { "" } else { provider.as_str() },
            "promptTokens": prompt,
            "completionTokens": completion,
            "cachedTokens": cached,
            "status": r.get::<Option<String>, _>("status").filter(|s| !s.is_empty()).unwrap_or_else(|| "ok".to_string()),
        }));
        if recent_requests.len() >= 20 {
            break;
        }
    }

    let (pending_snapshot, mut active_requests, error_provider) = {
        let mut state = pending().lock().unwrap();
        prune_expired(&mut state);
        let pending_json = json!({ "byModel": state.by_model, "byAccount": state.by_account });
        let mut act: Vec<Value> = Vec::new();
        for (connection_id, models) in state.by_account.clone() {
            for (model_key, count) in &models {
                if *count > 0 {
                    let account_name = connection_map
                        .get(&connection_id)
                        .cloned()
                        .unwrap_or_else(|| format!("Account {}...", connection_id.chars().take(8).collect::<String>()));
                    let (model, provider) = re_split_model_key(model_key);
                    act.push(json!({ "model": model, "provider": provider, "account": account_name, "count": count }));
                }
            }
        }
        let err = match state.last_error_ts {
            Some(t) if t.elapsed() < Duration::from_secs(10) => state.last_error_provider.clone(),
            _ => String::new(),
        };
        (pending_json, act, err)
    };
    let _ = &mut active_requests;

    // last10Minutes buckets
    let now = Local::now();
    let current_minute_start = now.with_second(0).unwrap().with_nanosecond(0).unwrap();
    let ten_ago = current_minute_start - chrono::Duration::minutes(9);
    let mut bucket_map: HashMap<i64, usize> = HashMap::new();
    let mut last10: Vec<Value> = Vec::new();
    for i in 0..10 {
        let ts = ten_ago.timestamp() + i * 60;
        bucket_map.insert(ts, last10.len());
        last10.push(json!({ "requests": 0, "promptTokens": 0, "completionTokens": 0, "cost": 0.0 }));
    }
    let recent10 = sqlx::query("SELECT timestamp, promptTokens, completionTokens, cost FROM usageHistory WHERE timestamp >= ? AND timestamp <= ?")
        .bind(ten_ago.to_rfc3339_opts(chrono::SecondsFormat::Millis, true).replace("+00:00", "Z"))
        .bind(now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true).replace("+00:00", "Z"))
        .fetch_all(db)
        .await?;
    for r in &recent10 {
        let ts_str: String = r.get("timestamp");
        let Some(dt) = chrono::DateTime::parse_from_rfc3339(&ts_str).ok() else { continue };
        let minute_start = dt.timestamp() - dt.timestamp().rem_euclid(60);
        if let Some(&idx) = bucket_map.get(&minute_start) {
            let b = &mut last10[idx];
            let bump = |b: &mut Value, f: &str, d: f64| {
                let cur = b.get(f).and_then(Value::as_f64).unwrap_or(0.0);
                b.as_object_mut().unwrap().insert(f.into(), json!(cur + d));
            };
            bump(b, "requests", 1.0);
            bump(b, "promptTokens", r.get::<i64, _>("promptTokens") as f64);
            bump(b, "completionTokens", r.get::<i64, _>("completionTokens") as f64);
            bump(b, "cost", r.get::<f64, _>("cost"));
        }
    }

    let mut stats = json!({
        "totalRequests": 0,
        "totalPromptTokens": 0.0, "totalCompletionTokens": 0.0, "totalCachedTokens": 0.0, "totalCost": 0.0,
        "byProvider": {}, "byModel": {}, "byAccount": {}, "byApiKey": {}, "byEndpoint": {},
        "last10Minutes": last10,
        "pending": pending_snapshot,
        "activeRequests": active_requests,
        "recentRequests": recent_requests,
        "errorProvider": error_provider,
    });

    let use_daily = period != "24h" && period != "today";
    if use_daily {
        let max_days: Option<i64> = match period { "7d" => Some(7), "30d" => Some(30), "60d" => Some(60), _ => None };
        let day_rows = load_days_in_range(db, max_days).await?;

        for (date_key, day) in &day_rows {
            let add_total = |stats: &mut Value, field: &str, delta: f64| {
                let cur = stats.get(field).and_then(Value::as_f64).unwrap_or(0.0);
                stats.as_object_mut().unwrap().insert(field.into(), json!(cur + delta));
            };
            add_total(&mut stats, "totalPromptTokens", day.get("promptTokens").and_then(Value::as_f64).unwrap_or(0.0));
            add_total(&mut stats, "totalCompletionTokens", day.get("completionTokens").and_then(Value::as_f64).unwrap_or(0.0));
            add_total(&mut stats, "totalCachedTokens", day.get("cachedTokens").and_then(Value::as_f64).unwrap_or(0.0));
            add_total(&mut stats, "totalCost", day.get("cost").and_then(Value::as_f64).unwrap_or(0.0));

            if let Some(by_provider) = day.get("byProvider").and_then(Value::as_object) {
                let target = stats.get_mut("byProvider").unwrap().as_object_mut().unwrap();
                for (prov, p) in by_provider {
                    accumulate_counter(target, prov, p, &["requests", "promptTokens", "completionTokens", "cachedTokens", "cost"]);
                }
            }
            if let Some(by_model) = day.get("byModel").and_then(Value::as_object) {
                let target = stats.get_mut("byModel").unwrap().as_object_mut().unwrap();
                for (mk, m) in by_model {
                    let (raw_from_key, prov_from_key) = split_key2(mk);
                    let raw_model = get_str(m, "rawModel").unwrap_or(&raw_from_key).to_string();
                    let provider = get_str(m, "provider").filter(|s| !s.is_empty()).map(|s| s.to_string()).unwrap_or(prov_from_key);
                    let stats_key = if !provider.is_empty() { format!("{raw_model} ({provider})") } else { raw_model.clone() };
                    let display = node_names.get(&provider).cloned().unwrap_or_else(|| provider.clone());
                    let entry = target.entry(stats_key).or_insert_with(|| {
                        json!({ "requests": 0, "promptTokens": 0, "completionTokens": 0, "cachedTokens": 0, "cost": 0.0, "rawModel": raw_model, "provider": display, "lastUsed": date_key })
                    });
                    let obj = entry.as_object_mut().unwrap();
                    for f in ["requests", "promptTokens", "completionTokens", "cachedTokens", "cost"] {
                        let cur = obj.get(f).and_then(Value::as_f64).unwrap_or(0.0);
                        obj.insert(f.into(), json!(cur + m.get(f).and_then(Value::as_f64).unwrap_or(0.0)));
                    }
                    if date_key.as_str() > obj.get("lastUsed").and_then(Value::as_str).unwrap_or("") {
                        obj.insert("lastUsed".into(), Value::String(date_key.clone()));
                    }
                }
            }
            if let Some(by_account) = day.get("byAccount").and_then(Value::as_object) {
                let target = stats.get_mut("byAccount").unwrap().as_object_mut().unwrap();
                for (conn_id, a) in by_account {
                    let account_name = connection_map.get(conn_id).cloned().unwrap_or_else(|| format!("Account {}...", conn_id.chars().take(8).collect::<String>()));
                    let raw_model = get_str(a, "rawModel").unwrap_or("").to_string();
                    let provider = get_str(a, "provider").unwrap_or("").to_string();
                    let display = node_names.get(&provider).cloned().unwrap_or_else(|| provider.clone());
                    let account_key = format!("{raw_model} ({provider} - {account_name})");
                    let entry = target.entry(account_key).or_insert_with(|| {
                        json!({ "requests": 0, "promptTokens": 0, "completionTokens": 0, "cachedTokens": 0, "cost": 0.0, "rawModel": raw_model, "provider": display, "connectionId": conn_id, "accountName": account_name, "lastUsed": date_key })
                    });
                    let obj = entry.as_object_mut().unwrap();
                    for f in ["requests", "promptTokens", "completionTokens", "cachedTokens", "cost"] {
                        let cur = obj.get(f).and_then(Value::as_f64).unwrap_or(0.0);
                        obj.insert(f.into(), json!(cur + a.get(f).and_then(Value::as_f64).unwrap_or(0.0)));
                    }
                    if date_key.as_str() > obj.get("lastUsed").and_then(Value::as_str).unwrap_or("") {
                        obj.insert("lastUsed".into(), Value::String(date_key.clone()));
                    }
                }
            }
            if let Some(by_api_key) = day.get("byApiKey").and_then(Value::as_object) {
                let target = stats.get_mut("byApiKey").unwrap().as_object_mut().unwrap();
                for (ak_key, ak) in by_api_key {
                    let raw_model = get_str(ak, "rawModel").unwrap_or("").to_string();
                    let provider = get_str(ak, "provider").unwrap_or("").to_string();
                    let display = node_names.get(&provider).cloned().unwrap_or_else(|| provider.clone());
                    let api_key_val = get_str(ak, "apiKey").map(|s| s.trim().to_string());
                    let key_info = api_key_val.as_ref().and_then(|k| api_key_map.get(k));
                    let api_key_masked = mask_api_key(api_key_val.as_deref());
                    let key_name = key_info
                        .and_then(|info| info.get("name").and_then(Value::as_str).map(|s| s.to_string()))
                        .or_else(|| api_key_val.as_ref().map(|k| api_key_masked.clone().unwrap_or_else(|| format!("{}...", &k.chars().take(8).collect::<String>()))))
                        .unwrap_or_else(|| "Local (No API Key)".to_string());
                    let api_key_key = api_key_masked.clone().unwrap_or_else(|| "local-no-key".to_string());
                    let entry = target.entry(ak_key.clone()).or_insert_with(|| {
                        json!({ "requests": 0, "promptTokens": 0, "completionTokens": 0, "cachedTokens": 0, "cost": 0.0, "rawModel": raw_model, "provider": display, "apiKeyMasked": api_key_masked, "keyName": key_name, "apiKeyKey": api_key_key, "lastUsed": date_key })
                    });
                    let _ = entry;
                    let obj = target.get_mut(ak_key).unwrap().as_object_mut().unwrap();
                    for f in ["requests", "promptTokens", "completionTokens", "cachedTokens", "cost"] {
                        let cur = obj.get(f).and_then(Value::as_f64).unwrap_or(0.0);
                        obj.insert(f.into(), json!(cur + ak.get(f).and_then(Value::as_f64).unwrap_or(0.0)));
                    }
                    if date_key.as_str() > obj.get("lastUsed").and_then(Value::as_str).unwrap_or("") {
                        obj.insert("lastUsed".into(), Value::String(date_key.clone()));
                    }
                }
            }
            if let Some(by_endpoint) = day.get("byEndpoint").and_then(Value::as_object) {
                let target = stats.get_mut("byEndpoint").unwrap().as_object_mut().unwrap();
                for (ep_key, ep) in by_endpoint {
                    let endpoint = get_str(ep, "endpoint").unwrap_or_else(|| ep_key.split('|').next().unwrap_or("Unknown")).to_string();
                    let raw_model = get_str(ep, "rawModel").unwrap_or("").to_string();
                    let provider = get_str(ep, "provider").unwrap_or("").to_string();
                    let display = node_names.get(&provider).cloned().unwrap_or_else(|| provider.clone());
                    target.entry(ep_key.clone()).or_insert_with(|| {
                        json!({ "requests": 0, "promptTokens": 0, "completionTokens": 0, "cachedTokens": 0, "cost": 0.0, "endpoint": endpoint, "rawModel": raw_model, "provider": display, "lastUsed": date_key })
                    });
                    let obj = target.get_mut(ep_key).unwrap().as_object_mut().unwrap();
                    for f in ["requests", "promptTokens", "completionTokens", "cachedTokens", "cost"] {
                        let cur = obj.get(f).and_then(Value::as_f64).unwrap_or(0.0);
                        obj.insert(f.into(), json!(cur + ep.get(f).and_then(Value::as_f64).unwrap_or(0.0)));
                    }
                    if date_key.as_str() > obj.get("lastUsed").and_then(Value::as_str).unwrap_or("") {
                        obj.insert("lastUsed".into(), Value::String(date_key.clone()));
                    }
                }
            }
        }

        // Overlay precise lastUsed timestamps from history (2d window).
        let overlay_cutoff_ms = {
            let by_period = max_days.map(|d| chrono::Utc::now().timestamp_millis() - d * 86_400_000).unwrap_or(0);
            let by_window = chrono::Utc::now().timestamp_millis() - 2 * 86_400_000;
            by_period.max(by_window)
        };
        let cutoff_iso = chrono::DateTime::from_timestamp_millis(overlay_cutoff_ms)
            .map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true).replace("+00:00", "Z"))
            .unwrap_or_else(|| "1970-01-01T00:00:00.000Z".to_string());
        // ponytail: overlay asal (usageRepo.js) mengambil SEMUA baris periode
        // lalu mem-bandingkan satu per satu hanya untuk mendapat timestamp
        // maksimum per grup. Di sini agregasi itu dipindah ke SQL: satu baris
        // per tuple (provider, model, connectionId, apiKey, endpoint) dengan
        // MAX(timestamp). Hasilnya identik — yang dipakai dari tiap baris cuma
        // timestamp, dan MAX per tuple halus = MAX per grup kasar (byModel,
        // byAccount, byApiKey, byEndpoint) — tapi 5.373 baris jadi 44 baris.
        // Komentar upstream juga sudah menunjuk arah ini ("Upgrade to a
        // materialized per-key MAX(timestamp) table").
        let hist_rows = sqlx::query(
            "SELECT provider, model, connectionId, apiKey, endpoint, MAX(timestamp) AS lastTs \
             FROM usageHistory WHERE timestamp >= ? \
             GROUP BY provider, model, connectionId, apiKey, endpoint",
        )
        .bind(cutoff_iso)
        .fetch_all(db)
        .await?;
        for e in &hist_rows {
            let ts: String = e.get::<Option<String>, _>("lastTs").unwrap_or_default();
            let provider = e.get::<Option<String>, _>("provider").unwrap_or_default();
            let model = e.get::<Option<String>, _>("model").unwrap_or_default();
            let model_key = if !provider.is_empty() { format!("{model} ({provider})") } else { model.clone() };
            let mut bump_last = |stats: &mut Value, group: &str, key: &str| {
                if let Some(entry) = stats.get_mut(group).and_then(Value::as_object_mut).and_then(|m| m.get_mut(key)) {
                    let cur = entry.get("lastUsed").and_then(Value::as_str).unwrap_or("").to_string();
                    if ts.as_str() > cur.as_str() {
                        entry.as_object_mut().unwrap().insert("lastUsed".into(), Value::String(ts.clone()));
                    }
                }
            };
            bump_last(&mut stats, "byModel", &model_key);
            if let Some(conn) = e.get::<Option<String>, _>("connectionId").filter(|s| !s.is_empty()) {
                let account_name = connection_map.get(&conn).cloned().unwrap_or_else(|| format!("Account {}...", conn.chars().take(8).collect::<String>()));
                let account_key = format!("{model} ({provider} - {account_name})");
                bump_last(&mut stats, "byAccount", &account_key);
            }
            let api_key = e.get::<Option<String>, _>("apiKey");
            let api_key_key = match &api_key {
                Some(k) if !k.trim().is_empty() => format!("{k}|{model}|{}", if provider.is_empty() { "unknown".to_string() } else { provider.clone() }),
                _ => "local-no-key".to_string(),
            };
            bump_last(&mut stats, "byApiKey", &api_key_key);
            let endpoint = e.get::<Option<String>, _>("endpoint").filter(|s| !s.is_empty()).unwrap_or_else(|| "Unknown".to_string());
            let endpoint_key = format!("{endpoint}|{model}|{}", if provider.is_empty() { "unknown".to_string() } else { provider.clone() });
            bump_last(&mut stats, "byEndpoint", &endpoint_key);
        }
    } else {
        // 24h / today: live history
        let cutoff_iso = if period == "today" {
            let today = Local::now().date_naive();
            let start = Local.from_local_datetime(&today.and_hms_opt(0, 0, 0).unwrap()).earliest().unwrap();
            start.to_rfc3339_opts(chrono::SecondsFormat::Millis, true).replace("+00:00", "Z")
        } else {
            (Local::now() - chrono::Duration::hours(24)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true).replace("+00:00", "Z")
        };
        // Aggregate live 24h/today rows in SQL by the finest grouping tuple
        // (provider, model, connectionId, apiKey, endpoint) instead of
        // pulling thousands of raw rows + JSON blobs across sqlx's channel.
        // json_valid + json_type(..., ...) = 'integer' matches serde_json's
        // Value::as_i64() fallback semantics verbatim.
        let filtered = sqlx::query(
            "SELECT \
                 provider, model, connectionId, apiKey, endpoint, \
                 COUNT(*) AS requests, \
                 MAX(timestamp) AS lastTs, \
                 COALESCE(SUM(CASE \
                     WHEN json_valid(tokens) AND json_type(tokens, '$.prompt_tokens') = 'integer' AND json_extract(tokens, '$.prompt_tokens') != 0 \
                         THEN json_extract(tokens, '$.prompt_tokens') \
                     WHEN json_valid(tokens) AND json_type(tokens, '$.input_tokens') = 'integer' AND json_extract(tokens, '$.input_tokens') != 0 \
                         THEN json_extract(tokens, '$.input_tokens') \
                     ELSE COALESCE(promptTokens, 0) \
                 END), 0) AS promptTokens, \
                 COALESCE(SUM(CASE \
                     WHEN json_valid(tokens) AND json_type(tokens, '$.completion_tokens') = 'integer' AND json_extract(tokens, '$.completion_tokens') != 0 \
                         THEN json_extract(tokens, '$.completion_tokens') \
                     WHEN json_valid(tokens) AND json_type(tokens, '$.output_tokens') = 'integer' AND json_extract(tokens, '$.output_tokens') != 0 \
                         THEN json_extract(tokens, '$.output_tokens') \
                     ELSE COALESCE(completionTokens, 0) \
                 END), 0) AS completionTokens, \
                 COALESCE(SUM(CASE \
                     WHEN json_valid(tokens) AND json_type(tokens, '$.cached_tokens') = 'integer' \
                         THEN json_extract(tokens, '$.cached_tokens') \
                     WHEN json_valid(tokens) AND json_type(tokens, '$.cache_read_input_tokens') = 'integer' \
                         THEN json_extract(tokens, '$.cache_read_input_tokens') \
                     ELSE 0 \
                 END), 0) AS cachedTokens, \
                 COALESCE(SUM(COALESCE(cost, 0.0)), 0.0) AS cost \
             FROM usageHistory \
             WHERE timestamp >= ? \
             GROUP BY provider, model, connectionId, apiKey, endpoint",
        )
        .bind(cutoff_iso)
        .fetch_all(db)
        .await?;
        for r in &filtered {
            let req_count = r.get::<i64, _>("requests") as f64;
            let prompt_tokens = r.get::<i64, _>("promptTokens");
            let completion_tokens = r.get::<i64, _>("completionTokens");
            let cached_tokens = r.get::<i64, _>("cachedTokens");
            let entry_cost = r.get::<f64, _>("cost");
            let provider_raw = r.get::<Option<String>, _>("provider").unwrap_or_default();
            let provider_display = node_names.get(&provider_raw).cloned().unwrap_or_else(|| provider_raw.clone());
            let ts: String = r.get::<Option<String>, _>("lastTs").unwrap_or_default();
            let model = r.get::<Option<String>, _>("model").unwrap_or_default();

            let add_total = |stats: &mut Value, field: &str, delta: f64| {
                let cur = stats.get(field).and_then(Value::as_f64).unwrap_or(0.0);
                stats.as_object_mut().unwrap().insert(field.into(), json!(cur + delta));
            };
            add_total(&mut stats, "totalPromptTokens", prompt_tokens as f64);
            add_total(&mut stats, "totalCompletionTokens", completion_tokens as f64);
            add_total(&mut stats, "totalCachedTokens", cached_tokens as f64);
            add_total(&mut stats, "totalCost", entry_cost);

            let inc = |stats: &mut Value, group: &str, key: &str, init: Value| {
                let target = stats.get_mut(group).unwrap().as_object_mut().unwrap();
                let entry = target.entry(key.to_string()).or_insert(init);
                let obj = entry.as_object_mut().unwrap();
                let cur = obj.get("requests").and_then(Value::as_f64).unwrap_or(0.0);
                obj.insert("requests".into(), json!(cur + req_count));
                for (f, d) in [("promptTokens", prompt_tokens as f64), ("completionTokens", completion_tokens as f64), ("cachedTokens", cached_tokens as f64), ("cost", entry_cost)] {
                    let cur = obj.get(f).and_then(Value::as_f64).unwrap_or(0.0);
                    obj.insert(f.into(), json!(cur + d));
                }
                if ts.as_str() > obj.get("lastUsed").and_then(Value::as_str).unwrap_or("") {
                    obj.insert("lastUsed".into(), Value::String(ts.clone()));
                }
            };

            inc(&mut stats, "byProvider", &provider_raw, json!({ "requests": 0, "promptTokens": 0, "completionTokens": 0, "cachedTokens": 0, "cost": 0.0 }));
            let model_key = if !provider_raw.is_empty() { format!("{model} ({provider_raw})") } else { model.clone() };
            inc(&mut stats, "byModel", &model_key, json!({ "requests": 0, "promptTokens": 0, "completionTokens": 0, "cachedTokens": 0, "cost": 0.0, "rawModel": r.get::<Option<String>, _>("model"), "provider": provider_display, "lastUsed": ts.clone() }));

            if let Some(conn) = r.get::<Option<String>, _>("connectionId").filter(|s| !s.is_empty()) {
                let account_name = connection_map.get(&conn).cloned().unwrap_or_else(|| format!("Account {}...", conn.chars().take(8).collect::<String>()));
                let account_key = format!("{model} ({provider_raw} - {account_name})");
                inc(&mut stats, "byAccount", &account_key, json!({ "requests": 0, "promptTokens": 0, "completionTokens": 0, "cachedTokens": 0, "cost": 0.0, "rawModel": r.get::<Option<String>, _>("model"), "provider": provider_display, "connectionId": conn, "accountName": account_name, "lastUsed": ts.clone() }));
            }

            let api_key = r.get::<Option<String>, _>("apiKey");
            match api_key.filter(|s| !s.trim().is_empty()) {
                Some(k) => {
                    let trimmed = k.trim().to_string();
                    let masked = mask_api_key(Some(&trimmed));
                    let key_name = api_key_map
                        .get(&trimmed)
                        .and_then(|info| info.get("name").and_then(Value::as_str).map(|s| s.to_string()))
                        .or_else(|| masked.clone())
                        .unwrap_or_else(|| format!("{}...", &k.chars().take(8).collect::<String>()));
                    let ak_key = format!("{k}|{model}|{}", if provider_raw.is_empty() { "unknown".to_string() } else { provider_raw.clone() });
                    inc(&mut stats, "byApiKey", &ak_key, json!({ "requests": 0, "promptTokens": 0, "completionTokens": 0, "cachedTokens": 0, "cost": 0.0, "rawModel": r.get::<Option<String>, _>("model"), "provider": provider_display, "apiKeyMasked": masked, "keyName": key_name, "apiKeyKey": mask_api_key(Some(&trimmed)), "lastUsed": ts.clone() }));
                }
                None => {
                    inc(&mut stats, "byApiKey", "local-no-key", json!({ "requests": 0, "promptTokens": 0, "completionTokens": 0, "cachedTokens": 0, "cost": 0.0, "rawModel": r.get::<Option<String>, _>("model"), "provider": provider_display, "apiKeyMasked": Value::Null, "keyName": "Local (No API Key)", "apiKeyKey": "local-no-key", "lastUsed": ts.clone() }));
                }
            }

            let endpoint = r.get::<Option<String>, _>("endpoint").filter(|s| !s.is_empty()).unwrap_or_else(|| "Unknown".to_string());
            let ep_key = format!("{endpoint}|{model}|{}", if provider_raw.is_empty() { "unknown".to_string() } else { provider_raw.clone() });
            inc(&mut stats, "byEndpoint", &ep_key, json!({ "requests": 0, "promptTokens": 0, "completionTokens": 0, "cachedTokens": 0, "cost": 0.0, "endpoint": endpoint, "rawModel": r.get::<Option<String>, _>("model"), "provider": provider_display, "lastUsed": ts.clone() }));
        }
    }

    let total_requests: f64 = stats
        .get("byProvider")
        .and_then(Value::as_object)
        .map(|m| m.values().map(|p| p.get("requests").and_then(Value::as_f64).unwrap_or(0.0)).sum())
        .unwrap_or(0.0);
    stats.as_object_mut().unwrap().insert("totalRequests".into(), json!(total_requests));
    Ok(stats)
}

const MONTH_SHORT: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

fn month_day_label(date: NaiveDate) -> String {
    format!("{} {}", MONTH_SHORT[(date.month() - 1) as usize], date.day())
}

fn hour_label(ts_ms: i64) -> String {
    let dt = chrono::DateTime::from_timestamp_millis(ts_ms).map(|d| d.with_timezone(&Local)).unwrap_or_else(Local::now);
    format!("{:02}:00", dt.hour())
}

/// `getChartData(period = "7d")` → [{label, tokens, cost, requests}]
pub async fn get_chart_data(db: &DbPool, period: &str) -> Result<Vec<Value>> {
    let now_ms = chrono::Utc::now().timestamp_millis();

    if period == "today" {
        let today = Local::now().date_naive();
        let start_dt = Local.from_local_datetime(&today.and_hms_opt(0, 0, 0).unwrap()).earliest().unwrap();
        let start_ms = start_dt.timestamp_millis();
        let bucket_ms: i64 = 3_600_000;
        let bucket_count = 24usize;
        let mut buckets: Vec<Value> = (0..bucket_count)
            .map(|i| json!({ "label": hour_label(start_ms + i as i64 * bucket_ms), "tokens": 0, "cost": 0.0, "requests": 0 }))
            .collect();
        let rows = sqlx::query("SELECT timestamp, promptTokens, completionTokens, cost FROM usageHistory WHERE timestamp >= ?")
            .bind(start_dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true).replace("+00:00", "Z"))
            .fetch_all(db)
            .await?;
        for r in &rows {
            let ts_str: String = r.get("timestamp");
            let Some(dt) = chrono::DateTime::parse_from_rfc3339(&ts_str).ok() else { continue };
            let t = dt.timestamp_millis();
            if t < start_ms || t >= start_ms + bucket_count as i64 * bucket_ms {
                continue;
            }
            let idx = ((t - start_ms) / bucket_ms) as usize;
            let b = &mut buckets[idx];
            let tok = r.get::<i64, _>("promptTokens") + r.get::<i64, _>("completionTokens");
            let cur_tok = b.get("tokens").and_then(Value::as_f64).unwrap_or(0.0);
            b.as_object_mut().unwrap().insert("tokens".into(), json!(cur_tok + tok as f64));
            let cur_cost = b.get("cost").and_then(Value::as_f64).unwrap_or(0.0);
            b.as_object_mut().unwrap().insert("cost".into(), json!(cur_cost + r.get::<f64, _>("cost")));
            let cur_req = b.get("requests").and_then(Value::as_f64).unwrap_or(0.0);
            b.as_object_mut().unwrap().insert("requests".into(), json!(cur_req + 1.0));
        }
        return Ok(buckets);
    }

    if period == "24h" {
        let bucket_ms: i64 = 3_600_000;
        let bucket_count = 24usize;
        let start_ms = now_ms - bucket_count as i64 * bucket_ms;
        let mut buckets: Vec<Value> = (0..bucket_count)
            .map(|i| json!({ "label": hour_label(start_ms + i as i64 * bucket_ms), "tokens": 0, "cost": 0.0, "requests": 0 }))
            .collect();
        let start_iso = chrono::DateTime::from_timestamp_millis(start_ms)
            .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true).replace("+00:00", "Z"))
            .unwrap_or_default();
        let rows = sqlx::query("SELECT timestamp, promptTokens, completionTokens, cost FROM usageHistory WHERE timestamp >= ?")
            .bind(start_iso)
            .fetch_all(db)
            .await?;
        for r in &rows {
            let ts_str: String = r.get("timestamp");
            let Some(dt) = chrono::DateTime::parse_from_rfc3339(&ts_str).ok() else { continue };
            let t = dt.timestamp_millis();
            if t < start_ms || t > now_ms {
                continue;
            }
            let idx = (((t - start_ms) / bucket_ms) as usize).min(bucket_count - 1);
            let b = &mut buckets[idx];
            let tok = r.get::<i64, _>("promptTokens") + r.get::<i64, _>("completionTokens");
            let cur_tok = b.get("tokens").and_then(Value::as_f64).unwrap_or(0.0);
            b.as_object_mut().unwrap().insert("tokens".into(), json!(cur_tok + tok as f64));
            let cur_cost = b.get("cost").and_then(Value::as_f64).unwrap_or(0.0);
            b.as_object_mut().unwrap().insert("cost".into(), json!(cur_cost + r.get::<f64, _>("cost")));
            let cur_req = b.get("requests").and_then(Value::as_f64).unwrap_or(0.0);
            b.as_object_mut().unwrap().insert("requests".into(), json!(cur_req + 1.0));
        }
        return Ok(buckets);
    }

    if period == "all" {
        let day_rows = load_days_in_range(db, None).await?;
        if day_rows.is_empty() {
            return Ok(Vec::new());
        }
        let day_map: HashMap<String, Value> = day_rows.iter().cloned().collect();
        let earliest = NaiveDate::parse_from_str(&day_rows[0].0, "%Y-%m-%d").unwrap_or_else(|_| Local::now().date_naive());
        let today = Local::now().date_naive();
        let diff_days = ((today - earliest).num_days() + 1).max(1);
        let mut out: Vec<Value> = Vec::new();
        for i in 0..diff_days {
            let d = earliest.checked_add_days(chrono::Days::new(i as u64)).unwrap_or(earliest);
            let date_key = format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day());
            let day_data = day_map.get(&date_key);
            let tokens = day_data.map(|day| day.get("promptTokens").and_then(Value::as_f64).unwrap_or(0.0) + day.get("completionTokens").and_then(Value::as_f64).unwrap_or(0.0)).unwrap_or(0.0);
            let cost = day_data.and_then(|day| day.get("cost")).and_then(Value::as_f64).unwrap_or(0.0);
            let requests = day_data.and_then(|day| day.get("requests")).and_then(Value::as_f64).unwrap_or(0.0);
            out.push(json!({ "label": month_day_label(d), "tokens": tokens, "cost": cost, "requests": requests }));
        }
        return Ok(out);
    }

    let bucket_count: i64 = if period == "7d" { 7 } else if period == "30d" { 30 } else { 60 };
    let today = Local::now().date_naive();
    let day_rows = load_days_in_range(db, Some(bucket_count)).await?;
    let day_map: HashMap<String, Value> = day_rows.iter().cloned().collect();
    let mut out: Vec<Value> = Vec::new();
    for i in 0..bucket_count {
        let offset = bucket_count - 1 - i;
        let d = today.checked_sub_days(chrono::Days::new(offset.max(0) as u64)).unwrap_or(today);
        let date_key = format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day());
        let day_data = day_map.get(&date_key);
        let tokens = day_data.map(|day| day.get("promptTokens").and_then(Value::as_f64).unwrap_or(0.0) + day.get("completionTokens").and_then(Value::as_f64).unwrap_or(0.0)).unwrap_or(0.0);
        let cost = day_data.and_then(|day| day.get("cost")).and_then(Value::as_f64).unwrap_or(0.0);
        let requests = day_data.and_then(|day| day.get("requests")).and_then(Value::as_f64).unwrap_or(0.0);
        out.push(json!({ "label": month_day_label(d), "tokens": tokens, "cost": cost, "requests": requests }));
    }
    Ok(out)
}

fn format_log_date(ts_str: &str) -> String {
    match chrono::DateTime::parse_from_rfc3339(ts_str) {
        Ok(dt) => {
            let l = dt.with_timezone(&Local);
            format!("{:02}-{:02}-{} {:02}:{:02}:{:02}", l.day(), l.month(), l.year(), l.hour(), l.minute(), l.second())
        }
        Err(_) => ts_str.to_string(),
    }
}

/// `appendRequestLog()` — No-op: request log is now derived from
/// usageHistory table on read.
pub async fn append_request_log() {}

/// `getRecentLogs(limit = 200)` → string baris log.
pub async fn get_recent_logs(db: &DbPool, limit: i64) -> Result<Vec<String>> {
    let lim = if limit <= 0 { 200 } else { limit };
    let rows = sqlx::query("SELECT timestamp, provider, model, connectionId, promptTokens, completionTokens, status, tokens FROM usageHistory ORDER BY id DESC LIMIT ?")
        .bind(lim)
        .fetch_all(db)
        .await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let mut conn_map: HashMap<String, String> = HashMap::new();
    if let Ok(conns) = super::connectionsRepo::get_provider_connections(db, &json!({})).await {
        for c in &conns {
            if let Some(id) = get_str(c, "id") {
                conn_map.insert(id.to_string(), get_str(c, "name").unwrap_or("").to_string());
            }
        }
    }
    let mut out: Vec<String> = Vec::new();
    for r in &rows {
        let ts_str: String = r.get("timestamp");
        let ts = format_log_date(&ts_str);
        let provider = r.get::<Option<String>, _>("provider").unwrap_or_default();
        let p = if provider.is_empty() { "-".to_string() } else { provider.to_uppercase() };
        let m = r.get::<Option<String>, _>("model").unwrap_or_else(|| "-".to_string());
        let conn_id = r.get::<Option<String>, _>("connectionId").unwrap_or_default();
        let account = conn_map.get(&conn_id).cloned().unwrap_or_else(|| {
            if conn_id.is_empty() { "-".to_string() } else { conn_id.chars().take(8).collect() }
        });
        let tokens_raw = r.get::<Option<String>, _>("tokens");
        let tk = parse_json(tokens_raw.as_deref(), json!({}));
        let sent = r.get::<Option<i64>, _>("promptTokens").map(|n| n.to_string())
            .or_else(|| tk.get("prompt_tokens").map(|v| v.to_string()))
            .unwrap_or_else(|| "-".to_string());
        let received = r.get::<Option<i64>, _>("completionTokens").map(|n| n.to_string())
            .or_else(|| tk.get("completion_tokens").map(|v| v.to_string()))
            .unwrap_or_else(|| "-".to_string());
        let status = r.get::<Option<String>, _>("status").filter(|s| !s.is_empty()).unwrap_or_else(|| "-".to_string());
        out.push(format!("{ts} | {m} | {p} | {account} | {sent} | {received} | {status}"));
    }
    Ok(out)
}

pub fn module_name() -> &'static str {
    "src/lib/db/repos/usageRepo.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stats_emitter_trailing_debounce_coalesces() {
        let emitter = std::sync::Arc::new(StatsEmitter::new());
        let rx = emitter.subscribe();
        emitter.emit("update", 50);
        emitter.emit("update", 50);
        assert!(rx.recv_timeout(Duration::from_millis(10)).is_err());
        assert_eq!(rx.recv_timeout(Duration::from_millis(500)).unwrap(), "update");
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
    }

    #[tokio::test]
    async fn get_usage_stats_today_sql_aggregation_handles_token_fallbacks() {
        let dir = std::env::temp_dir().join(format!("9road-usage-agg-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = crate::db::driver::opts_pool(dir.join("data.sqlite")).await.unwrap();
        for (name, def) in crate::db::schema::tables() {
            sqlx::query(&crate::db::schema::build_create_table_sql(name, &def))
                .execute(&db)
                .await
                .unwrap();
            for idx in &def.indexes {
                sqlx::query(idx).execute(&db).await.unwrap();
            }
        }

        let now = chrono::Utc::now();
        let ts1 = (now - chrono::Duration::seconds(30))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            .replace("+00:00", "Z");
        let ts2 = (now - chrono::Duration::seconds(10))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            .replace("+00:00", "Z");
        let ts3 = (now - chrono::Duration::seconds(5))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            .replace("+00:00", "Z");

        // Row 1: prompt_tokens / completion_tokens / cached_tokens in JSON
        sqlx::query("INSERT INTO usageHistory(timestamp, provider, model, connectionId, apiKey, endpoint, promptTokens, completionTokens, cost, status, tokens, meta) VALUES(?, 'openai', 'gpt-4o', 'c1', 'sk-1234567890abcdef', '/v1/chat/completions', 1, 2, 0.5, 'ok', '{\"prompt_tokens\":100,\"completion_tokens\":20,\"cached_tokens\":40}', '{}')")
            .bind(&ts1)
            .execute(&db)
            .await
            .unwrap();
        // Row 2: same tuple, input_tokens/output_tokens fallback + cached_tokens:null fallback to cache_read_input_tokens
        sqlx::query("INSERT INTO usageHistory(timestamp, provider, model, connectionId, apiKey, endpoint, promptTokens, completionTokens, cost, status, tokens, meta) VALUES(?, 'openai', 'gpt-4o', 'c1', 'sk-1234567890abcdef', '/v1/chat/completions', 9, 9, 0.25, 'ok', '{\"prompt_tokens\":0,\"input_tokens\":50,\"output_tokens\":10,\"cached_tokens\":null,\"cache_read_input_tokens\":15}', '{}')")
            .bind(&ts2)
            .execute(&db)
            .await
            .unwrap();
        // Row 3: malformed JSON + NULL apiKey/endpoint/provider falls back to columns
        sqlx::query("INSERT INTO usageHistory(timestamp, provider, model, connectionId, apiKey, endpoint, promptTokens, completionTokens, cost, status, tokens, meta) VALUES(?, NULL, 'm-x', NULL, NULL, NULL, 7, 3, 0.1, 'ok', '{bad-json', '{}')")
            .bind(&ts3)
            .execute(&db)
            .await
            .unwrap();

        let stats = get_usage_stats(&db, "24h").await.unwrap();
        assert_eq!(stats["totalRequests"], json!(3.0));
        assert_eq!(stats["totalPromptTokens"], json!(157.0));
        assert_eq!(stats["totalCompletionTokens"], json!(33.0));
        assert_eq!(stats["totalCachedTokens"], json!(55.0));
        assert!((stats["totalCost"].as_f64().unwrap() - 0.85).abs() < 1e-9);
        assert_eq!(stats["byModel"]["gpt-4o (openai)"]["requests"], json!(2.0));
        assert_eq!(stats["byModel"]["gpt-4o (openai)"]["promptTokens"], json!(150.0));
        assert_eq!(stats["byModel"]["gpt-4o (openai)"]["completionTokens"], json!(30.0));
        assert_eq!(stats["byModel"]["gpt-4o (openai)"]["cachedTokens"], json!(55.0));
        assert_eq!(stats["byModel"]["gpt-4o (openai)"]["lastUsed"], json!(ts2));
        assert_eq!(stats["byApiKey"]["local-no-key"]["promptTokens"], json!(7.0));
        assert_eq!(stats["byEndpoint"]["Unknown|m-x|unknown"]["completionTokens"], json!(3.0));

        let _ = std::fs::remove_dir_all(&dir);
    }
}




