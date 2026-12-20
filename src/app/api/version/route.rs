//! Port dari 9router `src/app/api/version/route.js` (1:1).

//! `currentVersion` JS dari package.json 9router; Rust memakai env!("CARGO_PKG_VERSION") — versi Cargo.toml diparitaskan ke package.json upstream, jadi paritasnya terjaga. Cache npm latest 1 jam sama asal.
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const NPM_PACKAGE_NAME: &str = "9router";
pub const VERSION_CACHE_TTL_MS: u64 = 3600000;

static VERSION_CACHE: Mutex<Option<(String, Instant)>> = Mutex::new(None);

pub fn compare_versions(a: &str, b: &str) -> i32 {
    let pa: Vec<i64> = a
        .split('.')
        .map(|s| s.parse::<i64>().unwrap_or(0))
        .collect();
    let pb: Vec<i64> = b
        .split('.')
        .map(|s| s.parse::<i64>().unwrap_or(0))
        .collect();
    for i in 0..3 {
        let x = pa.get(i).cloned().unwrap_or(0);
        let y = pb.get(i).cloned().unwrap_or(0);
        if x > y {
            return 1;
        }
        if x < y {
            return -1;
        }
    }
    0
}

pub async fn fetch_latest_version() -> Option<String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(4000))
        .build()
        .ok()?;
    let resp = client
        .get(format!(
            "https://registry.npmjs.org/{NPM_PACKAGE_NAME}/latest"
        ))
        .send()
        .await
        .ok()?;
    let text = resp.text().await.ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value
        .get("version")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

pub async fn get_latest_version_cached() -> Option<String> {
    {
        let guard = VERSION_CACHE.lock().unwrap();
        if let Some((value, at)) = &*guard {
            if at.elapsed() < Duration::from_millis(VERSION_CACHE_TTL_MS) {
                return Some(value.clone());
            }
        }
    }
    let latest = fetch_latest_version().await;
    if let Some(ref v) = latest {
        *VERSION_CACHE.lock().unwrap() = Some((v.clone(), Instant::now()));
    }
    latest
}

pub async fn get() -> Response {
    let latest_version = get_latest_version_cached().await;
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let has_update = latest_version
        .as_deref()
        .map(|l| compare_versions(l, &current_version) > 0)
        .unwrap_or(false);
    Json(json!({ "currentVersion": current_version, "latestVersion": latest_version, "hasUpdate": has_update })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_c_compare_versions_smoke() {
        assert_eq!(compare_versions("1.2.3", "1.2.3"), 0);
        assert_eq!(compare_versions("1.3.0", "1.2.9"), 1);
        assert_eq!(compare_versions("1.2.3", "1.2.4"), -1);
    }
}
