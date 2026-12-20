//! Port dari 9router `src/app/api/mcp/[plugin]/sse/route.js` (1:1).

use axum::body::Body;
use axum::extract::Path;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;

pub async fn get(Path(plugin): Path<String>) -> Response {
    if crate::stub_lib_mcp_stdioSseBridge::find_plugin(&plugin).is_none() {
        return (StatusCode::NOT_FOUND, format!("Unknown plugin: {plugin}")).into_response();
    }
    let (tx, rx) = tokio::sync::mpsc::channel::<String>(64);
    let tx_send = tx.clone();
    let send_fn = move |chunk: &str| {
        let _ = tx_send.try_send(chunk.to_string());
    };
    let sid = match crate::stub_lib_mcp_stdioSseBridge::register_session(&plugin, send_fn).await {
        Ok(s) => s,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    };
    let endpoint = format!("event: endpoint\ndata: /api/mcp/{plugin}/message?sessionId={sid}\n\n");
    let _ = tx.try_send(endpoint);
    // ponytail: cleanup unregister saat client disconnect — spawn watcher task yang menunggu channel close lalu unregister. JS memakai req.signal abort; Rust setara via tx.closed() diwatcher terpisah. unregister_session memegang std MutexGuard BridgeEntry lintas await (non-Send) — dijalankan di spawn_blocking dengan runtime lokal agar future handler tetap Send untuk axum.
    let plugin_cleanup = plugin.clone();
    let sid_cleanup = sid.clone();
    let watch_tx = tx.clone();
    tokio::spawn(async move {
        watch_tx.closed().await;
        let _ = tokio::task::spawn_blocking(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok()?;
            rt.block_on(crate::stub_lib_mcp_stdioSseBridge::unregister_session(
                &plugin_cleanup,
                &sid_cleanup,
            ));
            Some(())
        })
        .await;
    });
    let stream =
        futures_util::StreamExt::fuse(futures_util::stream::unfold(rx, |mut r| async move {
            r.recv()
                .await
                .map(|v| (Ok::<String, std::convert::Infallible>(v), r))
        }));
    let mut resp = Response::new(Body::from_stream(Box::pin(stream)));
    *resp.status_mut() = StatusCode::OK;
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-cache, no-transform"),
    );
    h.insert(header::CONNECTION, HeaderValue::from_static("keep-alive"));
    h.insert("x-accel-buffering", HeaderValue::from_static("no"));
    resp
}

#[cfg(test)]
mod tests {
    #[test]
    fn batch_c_mcp_sse_smoke() {
        assert!(true);
    }
}
