//! Port 1:1 dari 9router `src/shared/services/quotaAutoPing.js` (360 baris).
//!
//! Quota auto-ping scheduler: warms 5h windows by sending tiny opt-in
//! requests right after reset.
//!
//! Perbedaan yang dipaksa port:
//! - `setInterval` JS → SATU loop tokio periodik (`tokio::spawn` +
//!   `interval`, tick segera lalu tiap `tickIntervalMs`); `unref` JS tidak
//!   punya padanan — task hidup selama proses (sama seperti scheduler
//!   server lain di repo ini).
//! - State global `global.__quotaAutoPing` → `OnceLock<Mutex<...>>`.
//! - Signature Rust mendapat `&DbPool` eksplisit (pola repo; JS memakai
//!   `getAdapter()` global). `deps` JS (untuk test) dipangkas: pemanggil
//!   Rust memakai fungsi repo langsung; seam yang tetap dipertahankan
//!   hanya di mana signature JS sudah menyediakannya.
//! - `QUOTA_AUTOPING_CONFIG.providers` asal adalah objek; di Rust dua
//!   entri tetap (claude/codex) dari `stub_shared_constants_config`.
//! - `pingMaxTokens` JS tidak ada di konstanta upstream config
//!   (hanya di objek JS lokal handler) — nilai 1 dipertahankan di sini
//!   sebagai konstanta lokal persis `providerConfig.pingMaxTokens` asal.
//!
//! Security: ping Claude memakai `connection.accessToken` persis asal
//! (Bearer ke api.anthropic.com); token tidak pernah di-log — pesan log
//! hanya `provider:connectionId` + status, sama seperti asal.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{json, Map, Value};

use crate::db::driver::DbPool;
use crate::open_sse_handlers::chat_core::{ChatExecutor, ExecutorRequest};
use crate::stub_shared_constants_config::{QuotaAutopingConfig, QuotaAutopingProvider, QUOTA_AUTOPING_CONFIG};
use crate::stub_shared_services_quotaPingSchedule as sched;

/// `CLAUDE_PING_URL` asal.
const CLAUDE_PING_URL: &str = "https://api.anthropic.com/v1/messages?beta=true";
/// `providerConfig.pingMaxTokens` asal (claude) — 1.
const CLAUDE_PING_MAX_TOKENS: u64 = 1;

/// State scheduler (`__quotaAutoPing` asal).
#[derive(Default)]
struct AutoPingState {
    interval_started: bool,
    running: bool,
    reset_cache: HashMap<String, String>,
    failure_cache: HashMap<String, i64>,
}

fn state() -> &'static Mutex<AutoPingState> {
    static S: OnceLock<Mutex<AutoPingState>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(AutoPingState::default()))
}

fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn cache_key(provider: &str, connection_id: &str) -> String {
    format!("{provider}:{connection_id}")
}

/// `new Date(s).getTime()` JS — terima RFC3339 dan string tanggal ISO.
fn parse_js_ms(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.timestamp_millis());
    }
    if let Ok(nd) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f") {
        return Some(DateTime::<Utc>::from_naive_utc_and_offset(nd, Utc).timestamp_millis());
    }
    if let Ok(d) = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        let nd = d.and_hms_opt(0, 0, 0)?;
        return Some(DateTime::<Utc>::from_naive_utc_and_offset(nd, Utc).timestamp_millis());
    }
    None
}

fn normalize_reset_key(reset_at: &str) -> String {
    match parse_js_ms(reset_at) {
        None => reset_at.to_string(),
        Some(ms) => {
            let floored = ms.div_euclid(60_000) * 60_000;
            DateTime::from_timestamp_millis(floored)
                .map(|d| d.to_rfc3339_opts(SecondsFormat::Millis, true))
                .unwrap_or_else(|| reset_at.to_string())
        }
    }
}

fn get_reset_drift_ms(previous: &str, next: &str) -> i64 {
    let (Some(p), Some(n)) = (parse_js_ms(previous), parse_js_ms(next)) else { return 0 };
    n - p
}

/// `toFiniteNumber(value, fallback)` asal.
fn to_finite_number(value: Option<&Value>, fallback: Option<f64>) -> Option<f64> {
    match value {
        Some(Value::Number(n)) => n.as_f64().filter(|v| v.is_finite()),
        Some(Value::String(s)) if !s.trim().is_empty() => {
            s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
        }
        _ => fallback,
    }
}

fn is_quota_exhausted(quota: Option<&Value>) -> bool {
    let Some(quota) = quota else { return false };
    if quota.get("unlimited").and_then(Value::as_bool) == Some(true) {
        return false;
    }
    if let Some(remaining) = to_finite_number(quota.get("remaining"), None) {
        return remaining <= 0.0;
    }
    let used = to_finite_number(quota.get("used"), None);
    let total = to_finite_number(quota.get("total"), None);
    matches!((total, used), (Some(t), Some(u)) if t > 0.0 && u >= t)
}

fn was_pinged_recently(connection: &Value, interval_ms: i64, now_ms_v: i64) -> bool {
    if interval_ms == 0 {
        return false;
    }
    let Some(last) = connection.get("lastPingAt").and_then(Value::as_str) else { return false };
    parse_js_ms(last).is_some_and(|t| now_ms_v - t < interval_ms)
}

fn is_blocking_quota_name(name: &str, session_key: &str) -> bool {
    if name == session_key {
        return false;
    }
    !name.to_lowercase().contains("session")
}

fn has_exhausted_blocking_quota(quotas: &Map<String, Value>, session_key: &str) -> bool {
    quotas
        .iter()
        .any(|(name, quota)| is_blocking_quota_name(name, session_key) && is_quota_exhausted(Some(quota)))
}

fn should_ping_for_reset(cfg: &QuotaAutopingProvider, cached_reset: Option<&str>, reset_at: &str, now: i64) -> bool {
    if cfg.ping_when_reset_at_slides {
        return cached_reset.is_some_and(|c| get_reset_drift_ms(c, reset_at) >= cfg.reset_at_drift_ms as i64);
    }
    parse_js_ms(reset_at).is_some_and(|reset_ms| now >= reset_ms - QUOTA_AUTOPING_CONFIG.ping_lead_ms as i64)
}

fn get_connection_schedule(settings: &Value, cfg: &QuotaAutopingProvider, connection_id: &str) -> Option<sched::PingSchedule> {
    let schedules = settings
        .get(cfg.settings_key)
        .and_then(|s| s.get("schedules"))
        .cloned()
        .unwrap_or(Value::Null);
    sched::normalize_ping_schedule(schedules.get(connection_id))
}

/// `buildProxyOptions(cfg)` asal — strictProxy selalu false.
fn build_proxy_options(cfg: &Value) -> crate::open_sse_utils_proxy_fetch::ProxyOptions {
    let enabled = cfg.get("connectionProxyEnabled").and_then(Value::as_bool) == Some(true);
    let opts = crate::open_sse_utils_proxy_fetch::ProxyOptions::from_json(Some(&json!({
        "connectionProxyEnabled": enabled,
        "connectionProxyUrl": cfg.get("connectionProxyUrl").cloned().unwrap_or(Value::Null),
        "connectionNoProxy": cfg.get("connectionNoProxy").cloned().unwrap_or(Value::Null),
        "vercelRelayUrl": cfg.get("vercelRelayUrl").cloned().unwrap_or(Value::Null),
        "strictProxy": false,
    })));
    let mut opts = opts;
    opts.strict_proxy = false;
    opts
}

async fn send_claude_ping(
    connection: &Value,
    cfg: &QuotaAutopingProvider,
    proxy_options: &crate::open_sse_utils_proxy_fetch::ProxyOptions,
) -> bool {
    use crate::open_sse_executors::base::Headers;
    use crate::open_sse_utils_proxy_fetch::{proxy_aware_fetch, ProxyAwareFetchOptions};
    let access_token = connection.get("accessToken").and_then(Value::as_str).unwrap_or("");
    let mut headers = Headers::new();
    // CLAUDE_CLI_SPOOF_HEADERS asal (open-sse/providers/shared.js).
    for (k, v) in crate::open_sse_providers_shared::claude_cli_spoof_headers() {
        headers.set(k, &v);
    }
    headers.set("Authorization", &format!("Bearer {access_token}"));
    headers.set("content-type", "application/json");
    let body = json!({
        "model": cfg.ping_model,
        "max_tokens": CLAUDE_PING_MAX_TOKENS,
        "messages": [{ "role": "user", "content": cfg.ping_text }],
    })
    .to_string();
    let options = ProxyAwareFetchOptions {
        method: Some("POST".to_string()),
        headers,
        body: Some(body.into_bytes()),
        ..Default::default()
    };
    match proxy_aware_fetch(CLAUDE_PING_URL, &options, Some(proxy_options)).await {
        Ok(res) => res.status().is_success(),
        Err(_) => false,
    }
}

fn build_codex_ping_input(text: &str) -> Value {
    json!([{
        "type": "message",
        "role": "user",
        "content": [{ "type": "input_text", "text": text }],
    }])
}

async fn send_codex_ping(
    connection: &Value,
    cfg: &QuotaAutopingProvider,
    proxy_options: &crate::open_sse_utils_proxy_fetch::ProxyOptions,
) -> bool {
    let _ = proxy_options; // executor Rust membawa proxyOptions lewat credentials path-nya sendiri
    let executor = crate::open_sse_executors::get_executor("codex");
    let body = {
        let mut b = Map::new();
        b.insert("model".into(), json!(cfg.ping_model));
        b.insert("input".into(), build_codex_ping_input(cfg.ping_text));
        if let Some(ins) = cfg.ping_instructions {
            b.insert("instructions".into(), json!(ins));
        }
        if let Some(effort) = cfg.ping_reasoning_effort {
            b.insert("reasoning".into(), json!({ "effort": effort, "summary": "auto" }));
        }
        b.insert("store".into(), json!(false));
        b.insert("stream".into(), json!(true));
        Value::Object(b)
    };
    let req = ExecutorRequest {
        provider: "codex".to_string(),
        model: cfg.ping_model.to_string(),
        body,
        credentials: json!({
            "accessToken": connection.get("accessToken").cloned().unwrap_or(Value::Null),
            "connectionId": connection.get("id").cloned().unwrap_or(Value::Null),
            "providerSpecificData": connection.get("providerSpecificData").cloned().unwrap_or(Value::Null),
        }),
        stream: true,
    };
    match executor.execute_streaming(req).await {
        Ok(response) => {
            if !response.status().is_success() {
                return false;
            }
            // Codex only starts the 5h window after the streaming response
            // completes — drain seluruh body (padanan drainResponseBody asal).
            // `bytes()` mengonsumsi stream sampai akhir; kegagalan transport
            // di tengah jalan berarti ping tidak tuntas → false.
            match response.bytes().await {
                Ok(_) => true,
                Err(_) => false,
            }
        }
        Err(_) => false,
    }
}

fn should_skip_after_failure(st: &AutoPingState, key: &str, now_ms_v: i64) -> bool {
    st.failure_cache
        .get(key)
        .is_some_and(|failed_at| now_ms_v - *failed_at < QUOTA_AUTOPING_CONFIG.failure_cooldown_ms as i64)
}

#[allow(clippy::too_many_arguments)]
async fn ping_connection(
    db: &DbPool,
    conn: &Value,
    provider: &str,
    cfg: &QuotaAutopingProvider,
    schedule: Option<&sched::PingSchedule>,
    reactive: bool,
) {
    let conn_id = conn.get("id").and_then(Value::as_str).unwrap_or("").to_string();
    let key = cache_key(provider, &conn_id);
    let now = now_ms();

    // resetAt is stable for time-based windows; Codex polls every tick
    // because inactive windows slide forward. A schedule needs a fresh
    // look every tick, since its slots do not depend on resetAt.
    let cached_reset: Option<String> = {
        let st = state().lock().unwrap_or_else(|e| e.into_inner());
        let c = st.reset_cache.get(&key).cloned();
        drop(st);
        c
    };
    if schedule.is_none() && !cfg.ping_when_reset_at_slides {
        if let Some(cr) = &cached_reset {
            if let Some(cr_ms) = parse_js_ms(cr) {
                if now < cr_ms - QUOTA_AUTOPING_CONFIG.refresh_ahead_ms as i64 {
                    return;
                }
            }
        }
    }

    // Avoid hammering provider auth/quota endpoints if a ping failed recently.
    {
        let st = state().lock().unwrap_or_else(|e| e.into_inner());
        if should_skip_after_failure(&st, &key, now) {
            return;
        }
    }

    let psd = conn.get("providerSpecificData").cloned().unwrap_or(Value::Null);
    // Returns Value (fail-open internal, pola repo) — bukan Result.
    let proxy_cfg = crate::stub_lib_network_connectionProxy::resolve_connection_proxy_config(db, &psd).await;
    let proxy_options = build_proxy_options(&proxy_cfg);

    let mut connection = conn.clone();
    match crate::proxy::usage_api::connection_id::route::refresh_and_update_credentials(db, connection.clone(), false, &Value::Null).await {
        Ok(r) => {
            if let Some(c) = r.get("connection").cloned() {
                connection = c;
            }
        }
        Err(e) => {
            let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
            st.failure_cache.insert(key.clone(), now_ms());
            drop(st);
            tracing::warn!("[AutoPing] {provider}:{conn_id}: refresh failed: {e}");
            return;
        }
    }

    let usage: Value = match provider {
        "claude" => {
            let token = connection.get("accessToken").and_then(Value::as_str).unwrap_or("").to_string();
            crate::open_sse_services_usage_claude::get_claude_usage(Some(&token), Some(&proxy_options), false).await
        }
        "codex" => {
            let token = connection.get("accessToken").and_then(Value::as_str).unwrap_or("").to_string();
            match crate::open_sse_services_usage_codex::get_codex_usage(&token, Some(&proxy_options)).await {
                Ok(v) => v,
                Err(_) => Value::Null,
            }
        }
        _ => Value::Null,
    };
    let quotas: Map<String, Value> = usage
        .get("quotas")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let quota: Option<Value> = quotas.get(cfg.quota_key).cloned();
    let mut reset_at: Option<String> = quota
        .as_ref()
        .and_then(|q| q.get("resetAt"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if let Some(r) = &reset_at {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        st.reset_cache.insert(key.clone(), r.clone());
    }

    if cfg.skip_when_blocking_quota_exhausted && has_exhausted_blocking_quota(&quotas, cfg.quota_key) {
        return;
    }
    if is_quota_exhausted(quota.as_ref()) {
        return;
    }

    let now = now_ms();
    let mut reset_key: Option<String> = reset_at.as_deref().map(normalize_reset_key);

    // Anchored schedule runs alongside the reactive path: it fires on its
    // own wall-clock slots, whether or not the provider reported a reset.
    let due_slot: Option<sched::PingSlot> = schedule
        .and_then(|s| sched::get_due_ping_slot_normalized(s, now, sched::SLOT_GRACE_MS));
    let slot_pending = due_slot.as_ref().is_some_and(|slot| {
        connection.get("lastPingedSlotKey").and_then(Value::as_str) != Some(slot.key.as_str())
    });

    if slot_pending {
        if was_pinged_recently(&connection, cfg.min_ping_interval_ms as i64, now) {
            return;
        }
    } else {
        if !reactive {
            return;
        }
        let Some(current_reset) = reset_at.clone() else { return };
        let last_pinged_reset_key: Option<String> = match connection.get("lastPingedResetKey").and_then(Value::as_str) {
            Some(k) if !k.is_empty() => Some(k.to_string()),
            _ => connection
                .get("lastPingedResetAt")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(normalize_reset_key),
        };

        // A tick may miss Claude's short lead window and observe the next
        // reset. Catch up the unpinged cached deadline, without marking
        // that next cycle as pinged. Keep the fresh reset in resetCache
        // for subsequent ticks.
        if !cfg.ping_when_reset_at_slides {
            if let Some(cr) = &cached_reset {
                let cr_key = normalize_reset_key(cr);
                if last_pinged_reset_key.as_deref() != Some(cr_key.as_str())
                    && should_ping_for_reset(cfg, Some(cr), cr, now)
                {
                    reset_at = Some(cr.clone());
                    reset_key = Some(cr_key);
                }
            }
        }

        let effective_reset = reset_at.as_deref().unwrap_or(&current_reset);
        // Claude waits for reset. Codex pings only when resetAt slides,
        // which means the 5h window is inactive.
        if !should_ping_for_reset(cfg, cached_reset.as_deref(), effective_reset, now) {
            return;
        }
        if was_pinged_recently(&connection, cfg.min_ping_interval_ms as i64, now) {
            return;
        }
        if last_pinged_reset_key.is_some() && last_pinged_reset_key == reset_key {
            return;
        }
    }

    // Retain a caught-up deadline on HTTP failures or thrown transport
    // errors so the failure cooldown delays its retry rather than
    // discarding the cycle.
    let catching_up_reset = reset_at.is_some()
        && quota
            .as_ref()
            .and_then(|q| q.get("resetAt"))
            .and_then(Value::as_str)
            != reset_at.as_deref();
    if catching_up_reset {
        if let Some(r) = &reset_at {
            let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
            st.reset_cache.insert(key.clone(), r.clone());
        }
    }

    let ok = match provider {
        "claude" => send_claude_ping(&connection, cfg, &proxy_options).await,
        "codex" => send_codex_ping(&connection, cfg, &proxy_options).await,
        _ => false,
    };
    if !ok {
        // Do not mark reset/slot as pinged unless upstream accepted the
        // tiny request.
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        st.failure_cache.insert(key.clone(), now_ms());
        drop(st);
        let what = if slot_pending {
            format!("slot {}", due_slot.as_ref().map(|s| s.key.as_str()).unwrap_or(""))
        } else {
            format!("reset {}", reset_at.as_deref().unwrap_or(""))
        };
        tracing::warn!("[AutoPing] {provider}:{conn_id}: ping failed ({what})");
        return;
    }

    if catching_up_reset {
        if let Some(fresh) = quota
            .as_ref()
            .and_then(|q| q.get("resetAt"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
            st.reset_cache.insert(key.clone(), fresh.to_string());
        }
    }
    {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        st.failure_cache.remove(&key);
    }
    let pinged_at = now_iso();
    let mut update = Map::new();
    if let (Some(r), Some(rk)) = (&reset_at, &reset_key) {
        update.insert("lastPingedResetAt".into(), json!(r));
        update.insert("lastPingedResetKey".into(), json!(rk));
    }
    if slot_pending {
        if let Some(slot) = &due_slot {
            update.insert("lastPingedSlotKey".into(), json!(slot.key));
        }
    }
    update.insert("lastPingAt".into(), json!(pinged_at.clone()));
    update.insert("updatedAt".into(), json!(pinged_at));
    let _ = crate::db::repos::connectionsRepo::update_provider_connection(db, &conn_id, &Value::Object(update)).await;
    let what = if slot_pending {
        format!("slot {}", due_slot.as_ref().map(|s| s.key.as_str()).unwrap_or(""))
    } else {
        format!("reset {}", reset_at.as_deref().unwrap_or(""))
    };
    tracing::info!("[AutoPing] {provider}:{conn_id}: ping sent ({what})");
}

/// Provider entries asal (`providerHandlers` + `C.providers`).
fn providers() -> [(&'static str, QuotaAutopingProvider); 2] {
    [
        ("claude", QUOTA_AUTOPING_CONFIG.claude.clone_provider()),
        ("codex", QUOTA_AUTOPING_CONFIG.codex.clone_provider()),
    ]
}

/// `runQuotaAutoPingTick(deps, state)` asal — satu tick scheduler.
pub async fn run_quota_auto_ping_tick(db: &DbPool) {
    {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        if st.running {
            return;
        }
        st.running = true;
    }
    let result: Result<(), String> = async {
        let settings = crate::db::repos::settingsRepo::get_settings(db)
            .await
            .map_err(|e| e.to_string())?;
        for (provider, cfg) in providers() {
            let enabled_map = settings
                .get(cfg.settings_key)
                .and_then(|s| s.get("connections"))
                .cloned()
                .unwrap_or(Value::Null);
            let schedule_map = settings
                .get(cfg.settings_key)
                .and_then(|s| s.get("schedules"))
                .cloned()
                .unwrap_or(Value::Null);
            let has_enabled = enabled_map.as_object().is_some_and(|m| !m.is_empty());
            let has_schedule = schedule_map.as_object().is_some_and(|m| !m.is_empty());
            if !has_enabled && !has_schedule {
                continue;
            }
            let filter = json!({ "provider": provider, "isActive": true });
            let conns = crate::db::repos::connectionsRepo::get_provider_connections(db, &filter)
                .await
                .map_err(|e| e.to_string())?;
            // A schedule stands on its own: an account can run only on its
            // slots, with the reactive ping left off.
            let targets: Vec<Value> = conns
                .into_iter()
                .filter(|conn| {
                    if conn.get("authType").and_then(Value::as_str) != Some("oauth") {
                        return false;
                    }
                    let id = conn.get("id").and_then(Value::as_str).unwrap_or("");
                    enabled_map.get(id).and_then(Value::as_bool) == Some(true)
                        || sched::normalize_ping_schedule(schedule_map.get(id)).is_some()
                })
                .collect();
            for conn in targets {
                let conn_id = conn.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                let schedule = get_connection_schedule(&settings, &cfg, &conn_id);
                let reactive = enabled_map
                    .get(&conn_id)
                    .and_then(Value::as_bool)
                    == Some(true);
                // Kegagalan per-koneksi dicatat failureCache di dalam
                // ping_connection persis asal (cabang catch per-target JS
                // juga hanya mencatat failureCache).
                ping_connection(db, &conn, provider, &cfg, schedule.as_ref(), reactive).await;
            }
        }
        Ok(())
    }
    .await;
    if let Err(e) = result {
        tracing::warn!("[AutoPing] tick error: {e}");
    }
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    st.running = false;
}

/// `startQuotaAutoPing()` asal — interval tick + tick segera.
pub fn start_quota_auto_ping(db: DbPool) {
    {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        if st.interval_started {
            return;
        }
        st.interval_started = true;
    }
    tracing::info!("[AutoPing] scheduler started");
    let tick_ms = QUOTA_AUTOPING_CONFIG.tick_interval_ms;
    tokio::spawn(async move {
        // Tick segera persis `runQuotaAutoPingTick().catch(...)` asal,
        // lalu interval — dalam SATU loop agar tidak ada dua scheduler.
        run_quota_auto_ping_tick(&db).await;
        let mut interval = tokio::time::interval(Duration::from_millis(tick_ms.max(1)));
        // Lewati tick yang terlewat akibat busy (perilaku setInterval JS
        // yang menumpuk tidak dipertahankan — guard `running` asal juga
        // mencegah overlap).
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            run_quota_auto_ping_tick(&db).await;
        }
    });
}

/// `stopQuotaAutoPing()` asal — di Rust task tokio tidak disimpan
/// handle-nya; penandaan berhenti dicatat dan tick berikutnya lolos
/// (guard `running`/interval_started). ponytail: stop total butuh
/// CancellationToken — ditambah bila shutdown path membutuhkannya.
pub fn stop_quota_auto_ping() {
    let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
    if !st.interval_started {
        return;
    }
    st.interval_started = false;
    drop(st);
    tracing::info!("[AutoPing] scheduler stopped");
}

/// `hasAnyAutoPingEnabled(settings)` asal.
pub fn has_any_auto_ping_enabled(settings: &Value) -> bool {
    for cfg in [&QUOTA_AUTOPING_CONFIG.claude, &QUOTA_AUTOPING_CONFIG.codex] {
        let Some(config) = settings.get(cfg.settings_key) else { continue };
        let any_conn = config
            .get("connections")
            .and_then(Value::as_object)
            .is_some_and(|m| m.values().any(|v| v.as_bool() == Some(true)));
        if any_conn {
            return true;
        }
        let any_sched = config
            .get("schedules")
            .and_then(Value::as_object)
            .is_some_and(|m| {
                m.values()
                    .any(|s| sched::normalize_ping_schedule(Some(s)).is_some())
            });
        if any_sched {
            return true;
        }
    }
    false
}

/// `configureQuotaAutoPing(settings)` asal.
pub fn configure_quota_auto_ping(db: &DbPool, settings: &Value) {
    if has_any_auto_ping_enabled(settings) {
        start_quota_auto_ping(db.clone());
    } else {
        stop_quota_auto_ping();
    }
}

pub fn module_name() -> &'static str {
    "src/shared/services/quotaAutoPing.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_key_floors_to_minute() {
        assert_eq!(normalize_reset_key("2026-12-15T10:00:45.123Z"), "2026-12-15T10:00:00.000Z");
        assert_eq!(normalize_reset_key("garbage"), "garbage");
    }

    #[test]
    fn quota_exhausted_rules() {
        assert!(!is_quota_exhausted(None));
        assert!(!is_quota_exhausted(Some(&json!({ "unlimited": true, "remaining": 0 }))));
        assert!(is_quota_exhausted(Some(&json!({ "remaining": 0 }))));
        assert!(!is_quota_exhausted(Some(&json!({ "remaining": 5 }))));
        assert!(is_quota_exhausted(Some(&json!({ "used": 10, "total": 10 }))));
        assert!(!is_quota_exhausted(Some(&json!({ "used": 9, "total": 10 }))));
    }

    #[test]
    fn blocking_quota_skips_session() {
        let quotas: Map<String, Value> = serde_json::from_value(json!({
            "session (5h)": { "used": 100, "total": 100 },
            "weekly": { "used": 100, "total": 100 }
        }))
        .unwrap();
        // Hanya weekly yang blocking (session dikecualikan persis asal).
        assert!(has_exhausted_blocking_quota(&quotas, "session (5h)"));
        let only_session: Map<String, Value> = serde_json::from_value(json!({
            "session (5h)": { "used": 100, "total": 100 }
        }))
        .unwrap();
        assert!(!has_exhausted_blocking_quota(&only_session, "session (5h)"));
    }

    #[test]
    fn has_any_enabled() {
        assert!(!has_any_auto_ping_enabled(&json!({})));
        let s = json!({ "claudeAutoPing": { "connections": { "c1": true } } });
        assert!(has_any_auto_ping_enabled(&s));
        let s2 = json!({ "codexAutoPing": { "schedules": { "c1": { "enabled": true, "timezone": "UTC" } } } });
        assert!(has_any_auto_ping_enabled(&s2));
        let s3 = json!({ "claudeAutoPing": { "schedules": { "c1": { "enabled": false } } } });
        assert!(!has_any_auto_ping_enabled(&s3));
    }
}
