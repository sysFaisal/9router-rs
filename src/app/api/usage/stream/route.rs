//! Port dari 9router `src/app/api/usage/stream/route.js`
//! (`GET /api/usage/stream` — SSE stats, force-dynamic).
//!
//! ponytail: `statsEmitter` Rust = `usageRepo::stats_emitter()` (broadcast
//! `std::sync::mpsc` per subscriber, tanpa nama event "update"/"pending"
//! terpisah). Emit JS asli membedakan "update" (full recalc) vs "pending"
//! (lightweight). Di sini semua event dianggap "update" (quick push lalu full
//! recalc) — perilaku UI informasional sama; upgrade path: tambah channel
//! event terpisah di `StatsEmitter` bila diperlukan. Keepalive `: ping` 25s.
//! Bridging: `std::sync::mpsc` di-spawn blocking → diteruskan ke tokio mpsc.

use axum::{
    body::Body,
    extract::State,
    http::{header, HeaderValue},
    response::Response,
};
use serde_json::Value;
use std::time::Duration;
use futures_util::StreamExt;
use tokio::sync::mpsc;

async fn send_full(db: &crate::db::driver::DbPool, cached: &mut Option<Value>, tx: &mpsc::Sender<String>) -> bool {
    // Lightweight quick push bila ada cache, lalu full recalc — persis asal.
    if let Some(c) = cached.clone() {
        let quick = crate::db::repos::usageRepo::get_active_requests(db).await.unwrap_or(Value::Null);
        if quick.is_object() {
            if let (Some(obj), Some(q)) = (c.as_object(), quick.as_object()) {
                let mut merged = obj.clone();
                for k in ["activeRequests", "recentRequests", "errorProvider"] {
                    if let Some(v) = q.get(k) {
                        merged.insert(k.into(), v.clone());
                    }
                }
                if tx.send(format!("data: {}\n\n", Value::Object(merged))).await.is_err() {
                    return false;
                }
            }
        }
    }
    match crate::db::repos::usageRepo::get_usage_stats(db, "all").await {
        Ok(stats) => {
            *cached = Some(stats.clone());
            tx.send(format!("data: {stats}\n\n")).await.is_ok()
        }
        Err(_) => false,
    }
}

/// `GET /api/usage/stream`
pub async fn get(State(state): State<crate::AppState>) -> Response {
    let (tx, rx) = mpsc::channel::<String>(64);
    let db = state.db.clone();
    let emitter = crate::db::repos::usageRepo::stats_emitter();
    let rx_stats = emitter.subscribe();

    // Bridge std::sync::mpsc -> tokio::sync::mpsc
    let (bridge_tx, mut bridge_rx) = mpsc::channel::<String>(64);
    std::thread::spawn(move || loop {
        match rx_stats.recv() {
            Ok(ev) => {
                if bridge_tx.blocking_send(ev).is_err() {
                    return;
                }
            }
            Err(_) => return,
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
                        Some(_msg) => {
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
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|s| (s, rx))
    })
    .map(|s| Ok::<_, std::convert::Infallible>(s));
    let mut resp = Response::new(Body::from_stream(stream));
    resp.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    resp.headers_mut().insert(header::CONNECTION, HeaderValue::from_static("keep-alive"));
    resp
}
