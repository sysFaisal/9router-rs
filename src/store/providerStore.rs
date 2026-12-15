//! Port dari 9router `src/store/providerStore.js` (1:1).
//!
//! ponytail: `fetch("/api/providers")` di Rust memakai path seam
//! `get_providers_endpoint()` (default `"/api/providers"` persis JS);
//! koordinator me-wire base URL dashboard saat integrasi. TTL persis
//! `CLIENT_STORE_TTL_MS = 60000` dari `@/shared/constants/config`.

use serde_json::{json, Map, Value};

/// `CLIENT_STORE_TTL_MS` dari `@/shared/constants/config` (60000) — dedup.
pub use crate::stub_shared_constants_config::CLIENT_STORE_TTL_MS;

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Clone, Debug, Default)]
pub struct ProviderStore {
    pub providers: Vec<Map<String, Value>>,
    pub loading: bool,
    pub error: Option<String>,
    pub last_fetched: i64,
}

impl ProviderStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_providers(&mut self, providers: Vec<Map<String, Value>>) {
        self.providers = providers;
        self.last_fetched = now_ms();
    }

    pub fn add_provider(&mut self, provider: Map<String, Value>) {
        self.providers.insert(0, provider);
    }

    pub fn update_provider(&mut self, id: &str, updates: &Map<String, Value>) {
        for p in self.providers.iter_mut() {
            if p.get("_id").and_then(|v| v.as_str()) == Some(id) {
                for (k, v) in updates.iter() {
                    p.insert(k.clone(), v.clone());
                }
            }
        }
    }

    pub fn remove_provider(&mut self, id: &str) {
        self.providers
            .retain(|p| p.get("_id").and_then(|v| v.as_str()) != Some(id));
    }

    pub fn invalidate(&mut self) {
        self.last_fetched = 0;
    }

    pub fn set_loading(&mut self, loading: bool) {
        self.loading = loading;
    }

    pub fn set_error(&mut self, error: Option<&str>) {
        self.error = error.map(|s| s.to_string());
    }

    /// Skips network when cache is fresh (< CLIENT_STORE_TTL_MS). Pass {force:true} to override.
    pub async fn fetch_providers(&mut self, force: bool) {
        if !force
            && !self.providers.is_empty()
            && now_ms() - self.last_fetched < CLIENT_STORE_TTL_MS
        {
            return;
        }
        self.loading = true;
        self.error = None;
        let url = providers_endpoint();
        let client = match reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
        {
            Ok(c) => c,
            Err(_) => {
                self.error = Some("Failed to fetch providers".to_string());
                self.loading = false;
                return;
            }
        };
        match client.get(&url).send().await {
            Ok(response) => {
                let ok = response.status().is_success();
                match response.json::<Value>().await {
                    Ok(data) => {
                        if ok {
                            let list = data
                                .get("connections")
                                .or_else(|| data.get("providers"))
                                .and_then(|v| v.as_array())
                                .cloned()
                                .unwrap_or_default();
                            self.providers = list
                                .into_iter()
                                .filter_map(|v| match v {
                                    Value::Object(m) => Some(m),
                                    _ => None,
                                })
                                .collect();
                            self.loading = false;
                            self.last_fetched = now_ms();
                        } else {
                            self.error = data
                                .get("error")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string());
                            self.loading = false;
                        }
                    }
                    Err(_) => {
                        if ok {
                            self.providers = Vec::new();
                            self.loading = false;
                            self.last_fetched = now_ms();
                        } else {
                            self.error = Some("Failed to fetch providers".to_string());
                            self.loading = false;
                        }
                    }
                }
            }
            Err(_) => {
                self.error = Some("Failed to fetch providers".to_string());
                self.loading = false;
            }
        }
    }
}

fn providers_endpoint() -> String {
    match std::env::var("NINEROUTER_BASE_URL") {
        Ok(v) if !v.is_empty() => format!("{}/api/providers", v.trim_end_matches('/')),
        _ => "/api/providers".to_string(),
    }
}

/// Bentuk provider minimal untuk pemakaian store (dipakai test).
pub fn provider_json(id: &str, name: &str) -> Value {
    json!({ "_id": id, "name": name })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map_of(v: Value) -> Map<String, Value> {
        match v {
            Value::Object(m) => m,
            _ => Map::new(),
        }
    }

    #[test]
    fn crud_matches_js_semantics() {
        let mut s = ProviderStore::new();
        assert!(s.providers.is_empty());
        assert!(!s.loading);
        assert!(s.error.is_none());
        assert_eq!(s.last_fetched, 0);

        s.set_providers(vec![map_of(provider_json("1", "Alpha"))]);
        assert_eq!(s.providers.len(), 1);
        assert!(s.last_fetched > 0);

        // addProvider: prepend
        s.add_provider(map_of(provider_json("2", "Beta")));
        assert_eq!(s.providers[0]["_id"], "2");

        // updateProvider: merge by _id
        let mut upd = Map::new();
        upd.insert("name".to_string(), Value::String("Beta2".to_string()));
        s.update_provider("2", &upd);
        assert_eq!(s.providers[0]["name"], "Beta2");

        s.remove_provider("1");
        assert_eq!(s.providers.len(), 1);
        assert_eq!(s.providers[0]["_id"], "2");

        s.invalidate();
        assert_eq!(s.last_fetched, 0);
        s.set_loading(true);
        assert!(s.loading);
        s.set_error(Some("nope"));
        assert_eq!(s.error.as_deref(), Some("nope"));
        s.set_error(None);
        assert!(s.error.is_none());
    }

    #[tokio::test]
    async fn fetch_skips_when_cache_fresh() {
        let mut s = ProviderStore::new();
        s.set_providers(vec![map_of(provider_json("1", "Alpha"))]);
        let before = s.last_fetched;
        s.fetch_providers(false).await;
        // Tidak ada request: state tidak berubah.
        assert_eq!(s.last_fetched, before);
        assert!(!s.loading);
        assert!(s.error.is_none());
    }
}
