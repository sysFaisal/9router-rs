//! Port dari 9router `src/lib/db/repos/pricingRepo.js`:
//! getPricing, getPricingForModel, updatePricing, resetPricing,
//! resetAllPricing. Mapping snake_case seperti repo lain.
//!
//! ponytail: JS mengimpor PROVIDER_PRICING statis dari
//! `open-sse/providers/pricing.js` (Agent E, belum di-port). Di sini tabel
//! statis diterima sebagai argumen `base_pricing: &Value` dari pemanggil —
//! `get_pricing(db, base)` / `get_pricing_for_model(db, provider, model, base)`.
//! Merge user-pricing (kv scope pricing) persis seperti asal. Bila Agent E
//! selesai, pemanggil cukup meneruskan PROVIDER_PRICING hasil port.
//! Cache TTL 5s dipertahankan (cache dalam proses).
#![allow(dead_code)]

use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Result;
use serde_json::{Map, Value};
use sqlx::Row;

use super::super::driver::DbPool;
use super::super::helpers::jsonCol::{parse_json, stringify_json};
use super::super::helpers::kvStore::make_kv;
use super::super::helpers::nullBytes::strip_null_bytes;

const CACHE_TTL_MS: u64 = 5000;

struct PricingCache {
    value: Option<Value>,
    expires_at: Option<Instant>,
}

static CACHE: Mutex<PricingCache> = Mutex::new(PricingCache { value: None, expires_at: None });

fn invalidate() {
    if let Ok(mut c) = CACHE.lock() {
        c.value = None;
        c.expires_at = None;
    }
}

async fn get_user_pricing(db: &DbPool) -> Result<Value> {
    make_kv("pricing").get_all(db).await
}

/// `getPricing()` — merged PROVIDER_PRICING + user pricing, cache 5s.
/// `base_pricing` = PROVIDER_PRICING ({} sampai Agent E port selesai).
pub async fn get_pricing(db: &DbPool, base_pricing: &Value) -> Result<Value> {
    {
        let lock = CACHE.lock().unwrap();
        if let (Some(v), Some(exp)) = (&lock.value, lock.expires_at) {
            if exp > Instant::now() {
                return Ok(v.clone());
            }
        }
    }
    let user = get_user_pricing(db).await?;
    let mut merged: Map<String, Value> = Map::new();

    if let Some(base) = base_pricing.as_object() {
        for (provider, models) in base {
            let mut pmap: Map<String, Value> = models.as_object().cloned().unwrap_or_default();
            if let Some(user_models) = user.get(provider).and_then(Value::as_object) {
                for (model, pricing) in user_models {
                    match pmap.get(model) {
                        Some(existing) => {
                            let mut m = existing.as_object().cloned().unwrap_or_default();
                            if let Some(p) = pricing.as_object() {
                                for (k, v) in p {
                                    m.insert(k.clone(), v.clone());
                                }
                            }
                            pmap.insert(model.clone(), Value::Object(m));
                        }
                        None => {
                            pmap.insert(model.clone(), pricing.clone());
                        }
                    }
                }
            }
            merged.insert(provider.clone(), Value::Object(pmap));
        }
    }
    if let Some(user_obj) = user.as_object() {
        for (provider, models) in user_obj {
            if !merged.contains_key(provider) {
                merged.insert(provider.clone(), models.clone());
            } else if let (Some(mp), Some(up)) = (
                merged.get_mut(provider).and_then(Value::as_object_mut),
                models.as_object(),
            ) {
                for (model, pricing) in up {
                    if !mp.contains_key(model) {
                        mp.insert(model.clone(), pricing.clone());
                    }
                }
            }
        }
    }

    let merged = Value::Object(merged);
    if let Ok(mut c) = CACHE.lock() {
        c.value = Some(merged.clone());
        c.expires_at = Some(Instant::now() + Duration::from_millis(CACHE_TTL_MS));
    }
    Ok(merged)
}

/// `getPricingForModel(provider, model)` — user pricing menang; lalu katalog
/// statis (base_pricing). ponytail: branch catalogOverride/models.dev dari
/// asal butuh Agent E; placeholder None bila tidak ditemukan.
pub async fn get_pricing_for_model(db: &DbPool, provider: Option<&str>, model: Option<&str>, base_pricing: &Value) -> Result<Option<Value>> {
    let Some(model) = model else { return Ok(None) };
    if model.is_empty() {
        return Ok(None);
    }
    let user = get_user_pricing(db).await?;
    if let Some(p) = provider {
        if let Some(v) = user.get(p).and_then(|m| m.as_object()).and_then(|m| m.get(model)) {
            return Ok(Some(v.clone()));
        }
    }
    if let Some(p) = provider {
        if let Some(v) = base_pricing.get(p).and_then(|m| m.get(model)) {
            return Ok(Some(v.clone()));
        }
    }
    // ponytail: getCatalogPricing (catalogOverride.js) + resolveConst
    // (pricing.js) belum di-port — Agent E. Return None untuk sekarang.
    Ok(None)
}

/// `updatePricing(pricingData)` — atomic merge per-provider dalam tx.
pub async fn update_pricing(db: &DbPool, pricing_data: &Value) -> Result<Value> {
    let mut tx = db.begin().await?;
    if let Some(obj) = pricing_data.as_object() {
        for (provider, models) in obj {
            let row = sqlx::query("SELECT value FROM kv WHERE scope = 'pricing' AND key = ?")
                .bind(strip_null_bytes(provider))
                .fetch_optional(&mut *tx)
                .await?;
            let current = match row {
                Some(r) => {
                    let v: String = r.get("value");
                    parse_json(Some(&v), Value::Object(Map::new())).as_object().cloned().unwrap_or_default()
                }
                None => Map::new(),
            };
            let mut merged = current;
            if let Some(mobj) = models.as_object() {
                for (model, pricing) in mobj {
                    merged.insert(model.clone(), pricing.clone());
                }
            }
            sqlx::query("INSERT INTO kv(scope, key, value) VALUES('pricing', ?, ?) ON CONFLICT(scope, key) DO UPDATE SET value = excluded.value")
                .bind(strip_null_bytes(provider))
                .bind(strip_null_bytes(&stringify_json(&Value::Object(merged))))
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    invalidate();
    get_user_pricing(db).await
}

/// `resetPricing(provider, model)` — tanpa provider → user pricing apa adanya.
pub async fn reset_pricing(db: &DbPool, provider: &str, model: Option<&str>) -> Result<Value> {
    if provider.is_empty() {
        return get_user_pricing(db).await;
    }
    let mut tx = db.begin().await?;
    match model {
        None => {
            sqlx::query("DELETE FROM kv WHERE scope = 'pricing' AND key = ?").bind(provider).execute(&mut *tx).await?;
        }
        Some(model) => {
            let row = sqlx::query("SELECT value FROM kv WHERE scope = 'pricing' AND key = ?")
                .bind(provider)
                .fetch_optional(&mut *tx)
                .await?;
            let mut current: Map<String, Value> = match row {
                Some(r) => {
                    let v: String = r.get("value");
                    parse_json(Some(&v), Value::Object(Map::new())).as_object().cloned().unwrap_or_default()
                }
                None => Map::new(),
            };
            current.remove(model);
            if current.is_empty() {
                sqlx::query("DELETE FROM kv WHERE scope = 'pricing' AND key = ?").bind(provider).execute(&mut *tx).await?;
            } else {
                sqlx::query("INSERT INTO kv(scope, key, value) VALUES('pricing', ?, ?) ON CONFLICT(scope, key) DO UPDATE SET value = excluded.value")
                    .bind(provider)
                    .bind(strip_null_bytes(&stringify_json(&Value::Object(current))))
                    .execute(&mut *tx)
                    .await?;
            }
        }
    }
    tx.commit().await?;
    invalidate();
    get_user_pricing(db).await
}

/// `resetAllPricing()` → {}.
pub async fn reset_all_pricing(db: &DbPool) -> Result<Value> {
    make_kv("pricing").clear(db).await?;
    invalidate();
    Ok(Value::Object(Map::new()))
}

pub fn module_name() -> &'static str {
    "src/lib/db/repos/pricingRepo.js"
}
