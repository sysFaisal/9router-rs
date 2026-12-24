//! Port dari 9router `src/app/api/usage/stream/route.js`
//! (`GET /api/usage/stream` — SSE stats, force-dynamic).
//!
//! `statsEmitter` Rust = `usageRepo::stats_emitter()` (broadcast
//! `std::sync::mpsc` per subscriber). Event "update" = quick push lalu full
//! recalc; event "pending" = hanya merge field realtime ke cache, tanpa
//! full recalc — persis asal. Keepalive `: ping` 25s.
//! Bridging: `std::sync::mpsc` di-spawn blocking → diteruskan ke tokio mpsc.

use axum::{
    body::Body,
    extract::State,
    http::{header, HeaderValue},
    response::Response,
};
use futures_util::StreamExt;
use serde_json::Value;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Mutex};

const SSE_STATS_CACHE_TTL: Duration = Duration::from_secs(4);

type StatsCache = Mutex<Option<(Instant, Value)>>;

fn shared_stats_cache() -> &'static StatsCache {
    static CACHE: OnceLock<StatsCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

async fn get_cached_usage_stats(
    db: &crate::db::driver::DbPool,
    cache: &StatsCache,
    ttl: Duration,
) -> anyhow::Result<Value> {
    let mut guard = cache.lock().await;
    if let Some((at, ref stats)) = *guard {
        if at.elapsed() < ttl {
            return Ok(stats.clone());
        }
    }
    let stats = crate::db::repos::usageRepo::get_usage_stats(db, "all").await?;
    *guard = Some((Instant::now(), stats.clone()));
    Ok(stats)
}

async fn send_full(
    db: &crate::db::driver::DbPool,
    cached: &mut Option<Value>,
    tx: &mpsc::Sender<String>,
) -> bool {
    // Lightweight quick push bila ada cache, lalu full recalc — persis asal.
    if let Some(c) = cached.clone() {
        let quick = crate::db::repos::usageRepo::get_active_requests(db)
            .await
            .unwrap_or(Value::Null);
        if quick.is_object() {
            if let (Some(obj), Some(q)) = (c.as_object(), quick.as_object()) {
                let mut merged = obj.clone();
                for k in ["activeRequests", "recentRequests", "errorProvider"] {
                    if let Some(v) = q.get(k) {
                        merged.insert(k.into(), v.clone());
                    }
                }
                if tx
                    .send(format!("data: {}\n\n", Value::Object(merged)))
                    .await
                    .is_err()
                {
                    return false;
                }
            }
        }
    }
    match get_cached_usage_stats(db, shared_stats_cache(), SSE_STATS_CACHE_TTL).await {
        Ok(stats) => {
            *cached = Some(stats.clone());
            tx.send(format!("data: {stats}\n\n")).await.is_ok()
        }
        Err(_) => false,
    }
}

// ponytail: jalur pending asal hanya mengirim merge realtime dari cache; bila cache kosong, tidak ada yang dikirim (event update berikutnya akan mengisi). Tidak ada full recalc di jalur ini.
async fn send_pending(
    db: &crate::db::driver::DbPool,
    cached: &mut Option<Value>,
    tx: &mpsc::Sender<String>,
) -> bool {
    let Some(c) = cached.clone() else { return true };
    let quick = crate::db::repos::usageRepo::get_active_requests(db)
        .await
        .unwrap_or(Value::Null);
    if quick.is_object() {
        if let (Some(obj), Some(q)) = (c.as_object(), quick.as_object()) {
            let mut merged = obj.clone();
            for k in ["activeRequests", "recentRequests", "errorProvider"] {
                if let Some(v) = q.get(k) {
                    merged.insert(k.into(), v.clone());
                }
            }
            if tx
                .send(format!("data: {}\n\n", Value::Object(merged)))
                .await
                .is_err()
            {
                return false;
            }
        }
    }
    true
}

/// `GET /api/usage/stream`
pub async fn get(State(state): State<crate::AppState>) -> Response {
    let (tx, rx) = mpsc::channel::<String>(64);
    let db = state.db.clone();
    let emitter = crate::db::repos::usageRepo::stats_emitter();
    let rx_stats = emitter.subscribe();

    // Bridge std::sync::mpsc -> tokio::sync::mpsc (cek berkala agar thread berhenti saat SSE putus)
    let (bridge_tx, mut bridge_rx) = mpsc::channel::<String>(64);
    std::thread::spawn(move || loop {
        if bridge_tx.is_closed() {
            return;
        }
        match rx_stats.recv_timeout(Duration::from_secs(5)) {
            Ok(ev) => {
                if bridge_tx.blocking_send(ev).is_err() {
                    return;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
        }
    });

    tokio::spawn(async move {
        let mut cached: Option<Value> = None;
        if !send_full(&db, &mut cached, &tx).await {
            return;
        }
        let mut keepalive = tokio::time::interval(Duration::from_secs(25));
        keepalive.tick().await; // skip immediate
        loop {
            tokio::select! {
                ev = bridge_rx.recv() => {
                    match ev {
                        Some(msg) if msg == "pending" => {
                            if !send_pending(&db, &mut cached, &tx).await {
                                return;
                            }
                        }
                        Some(_) => {
                            if !send_full(&db, &mut cached, &tx).await {
                                return;
                            }
                        }
                        None => return,
                    }
                }
                _ = keepalive.tick() => {
                    if tx.send(": ping\n\n".to_string()).await.is_err() {
                        return;
                    }
                }
            }
        }
    });

    // ponytail: `tokio-stream` tidak ada di Cargo.toml; `futures-util` sudah
    // dipakai crate. ReceiverStream manual via `stream::unfold`.
    let stream =
        futures_util::StreamExt::fuse(futures_util::stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|s| (s, rx))
        }))
        .map(|s| Ok::<_, std::convert::Infallible>(s));
    let mut resp = Response::new(Body::from_stream(stream));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    resp.headers_mut()
        .insert(header::CONNECTION, HeaderValue::from_static("keep-alive"));
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cached_usage_stats_reuses_snapshot_until_ttl_expires() {
        let dir = std::env::temp_dir().join(format!("9road-sse-cache-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_file = dir.join("data.sqlite");
        let db = crate::db::driver::opts_pool(db_file).await.unwrap();
        crate::db::migrate::sync_schema_from_tables(&db).await.unwrap();
        let cache = Mutex::new(None);

        let first = get_cached_usage_stats(&db, &cache, Duration::from_millis(200))
            .await
            .unwrap();
        let cached_at_first = cache.lock().await.as_ref().unwrap().0;
        let second = get_cached_usage_stats(&db, &cache, Duration::from_millis(200))
            .await
            .unwrap();
        let cached_at_second = cache.lock().await.as_ref().unwrap().0;
        assert_eq!(cached_at_first, cached_at_second);
        assert_eq!(first["totalRequests"], second["totalRequests"]);

        tokio::time::sleep(Duration::from_millis(220)).await;
        let _third = get_cached_usage_stats(&db, &cache, Duration::from_millis(200))
            .await
            .unwrap();
        let cached_at_third = cache.lock().await.as_ref().unwrap().0;
        assert!(cached_at_third > cached_at_second);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
