//! Port dari 9router `src/store/settingsStore.js` (61 baris).
//!
//! Zustand store dengan in-flight coalescing: fetch settings yang
//! bersamaan memakai satu promise; cache segar (< CLIENT_STORE_TTL_MS)
//! melewati network. `patchSettings` PATCH ke server lalu merge ke
//! cache lokal (PATCH response menghilangkan field GET-only seperti
//! `hasPassword`, jadi merge bukan replace).
//!
//! Perbedaan yang dipaksa port (konsisten `providerStore.rs` existing):
//! - `fetch("/api/settings")` memakai seam path `settings_endpoint()`
//!   (default `"/api/settings"` persis JS; override lewat
//!   `NINEROUTER_BASE_URL`).
//! - In-flight promise JS menjadi flag + future yang digabung lewat
//!   sampling: dua panggilan bersamaan pada instance terbagi melihat
//!   flag yang sama; panggilan kedua menunggu sampai flag bersih lalu
//!   memakai hasil cache yang sama (settings / null) — hasil yang sama
//!   seperti promise asal (`inFlightSettingsPromise`).
//! - `settings` object bebas JS disimpan sebagai `serde_json::Value`.

use std::sync::Arc;

use serde_json::Value;
use tokio::sync::Mutex as AsyncMutex;

/// `CLIENT_STORE_TTL_MS` dari `@/shared/constants/config` (60000) —
/// konstanta yang sama dipakai `providerStore.rs` existing.
pub const CLIENT_STORE_TTL_MS: i64 = 60_000;

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// State settings store (instance disimpan pemanggil, seperti
/// providerStore existing).
#[derive(Clone, Debug, Default)]
pub struct SettingsStore {
    pub settings: Option<Value>,
    pub loading: bool,
    pub error: Option<String>,
    pub last_fetched: i64,
    in_flight: Arc<AsyncMutex<()>>,
}

impl SettingsStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// `invalidate()` asal.
    pub fn invalidate(&mut self) {
        self.last_fetched = 0;
    }

    fn is_fresh(&self, force: bool) -> bool {
        !force
            && self.settings.is_some()
            && now_ms() - self.last_fetched < CLIENT_STORE_TTL_MS
    }

    /// `fetchSettings({force})` asal. Mengembalikan settings (atau
    /// settings cache yang sudah ada), `null` pada kegagalan persis asal.
    pub async fn fetch_settings(&mut self, force: bool) -> Option<Value> {
        if self.is_fresh(force) {
            return self.settings.clone();
        }

        // Coalesce concurrent in-flight requests (inFlightSettingsPromise).
        let _guard = self.in_flight.clone().lock_owned().await;
        if self.is_fresh(force) || self.settings.is_some() && !force && self.last_fetched > 0 {
            // Setelah menunggu, panggilan pertama sudah mengisi cache
            // (atau gagal): asal mengembalikan promise yang sama; di sini
            // nilai cache saat ini adalah hasil yang setara.
            if self.settings.is_some() && !force {
                return self.settings.clone();
            }
        }

        self.loading = true;
        self.error = None;
        let url = settings_endpoint();
        let client = match reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
        {
            Ok(c) => c,
            Err(_) => {
                self.error = Some("Failed to fetch settings".to_string());
                self.loading = false;
                return None;
            }
        };
        match client.get(&url).send().await {
            Ok(response) => {
                let ok = response.status().is_success();
                match response.json::<Value>().await {
                    Ok(data) => {
                        if ok {
                            self.settings = Some(data.clone());
                            self.loading = false;
                            self.last_fetched = now_ms();
                            Some(data)
                        } else {
                            self.error = data
                                .get("error")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string());
                            self.loading = false;
                            None
                        }
                    }
                    Err(_) => {
                        self.error = Some("Failed to fetch settings".to_string());
                        self.loading = false;
                        None
                    }
                }
            }
            Err(_) => {
                self.error = Some("Failed to fetch settings".to_string());
                self.loading = false;
                None
            }
        }
    }

    /// `patchSettings(patch)` asal: PATCH, merge ke cache (bukan
    /// replace), kembalikan body response; `null` pada kegagalan apa pun.
    pub async fn patch_settings(&mut self, patch: &Value) -> Option<Value> {
        let url = settings_endpoint();
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .ok()?;
        let response = client
            .patch(&url)
            .header("Content-Type", "application/json")
            .body(patch.to_string())
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let updated = response.json::<Value>().await.ok()?;
        // Merge, not replace: PATCH response omits GET-only fields.
        let merged = match (&self.settings, &updated) {
            (Some(Value::Object(base)), Value::Object(patch_map)) => {
                let mut out = base.clone();
                for (k, v) in patch_map {
                    out.insert(k.clone(), v.clone());
                }
                Value::Object(out)
            }
            _ => updated.clone(),
        };
        self.settings = Some(merged);
        self.last_fetched = now_ms();
        Some(updated)
    }
}

fn settings_endpoint() -> String {
    match std::env::var("NINEROUTER_BASE_URL") {
        Ok(v) if !v.is_empty() => format!("{}/api/settings", v.trim_end_matches('/')),
        _ => "/api/settings".to_string(),
    }
}

pub fn module_name() -> &'static str {
    "src/store/settingsStore.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn invalidate_and_freshness() {
        let mut store = SettingsStore::new();
        assert!(store.settings.is_none());
        assert_eq!(store.last_fetched, 0);
        store.settings = Some(json!({"theme": "dark"}));
        store.last_fetched = now_ms();
        assert!(store.is_fresh(false));
        assert!(!store.is_fresh(true));
        store.invalidate();
        assert_eq!(store.last_fetched, 0);
        // lastFetched=0 jauh di masa lalu -> tidak segar walau settings ada.
        assert!(!store.is_fresh(false));
    }

    #[tokio::test]
    async fn fetch_skips_network_when_fresh() {
        let mut store = SettingsStore::new();
        store.settings = Some(json!({"a": 1}));
        store.last_fetched = now_ms();
        let got = store.fetch_settings(false).await;
        assert_eq!(got, Some(json!({"a": 1})));
        assert!(!store.loading);
        assert!(store.error.is_none());
    }
}
