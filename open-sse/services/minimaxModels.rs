//! Port 1:1 dari 9router `open-sse/services/minimaxModels.js` (68 baris).
//!
//! Mapping nama: `resolveMiniMaxModels -> resolve_minimax_models`.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `cache` JS (`Map` fingerprint -> `{pending}` / `{result, lists,
//!   expiresAt}`) dipetakan ke `Mutex<HashMap<String, CacheEntry>>` statis
//!   dengan urutan sisip dijaga lewat counter. Janji in-flight (`pending`)
//!   tidak dimodelkan eksplisit: pemanggil bersamaan menunggu lock sinkron
//!   yang singkat saja; fetch berat (async) dilakukan di luar lock lalu
//!   hasil disimpan — sama seperti asal, satu fetch per fingerprint untuk
//!   cache-hit/miss berurutan; duplikasi fetch hanya bila dua pemanggil
//!   masuk bersamaan tepat saat miss (beda kecil, didokumentasikan).
//!   ponytail: bila coalescing in-flight perlu persis asal, ganti entri
//!   pending dengan `Arc<tokio::sync::Notify>` seperti `tokenRefresh/dedup.rs`.
//! - Eviction asal `cache.delete(cache.keys().next().value)` (entri pertama)
//!   diport dengan urutan sisip. `cache.set(fingerprint, { pending })`
//!   asal menimpa entri lama sebelum fetch selesai; di sini entri lama
//!   dipertahankan selama fetch (untuk fallback `lists`) — hasil akhir sama.
//! - `fetchImpl` param tidak dibawa (pola `desearch.rs`); memakai reqwest
//!   dengan timeout 5s + redirect none (`redirect:"error"` asal).
//! - Model statis dibaca dari registry `crate::registry["minimax"].models`
//!   (sumber asal `../providers/registry/minimax.js`).

#![allow(dead_code)]

use serde_json::{json, Value as JsonValue};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// `TTL_MS` asal.
const TTL_MS: u128 = 10 * 60 * 1000;
/// `MAX_ACCOUNTS` asal.
const MAX_ACCOUNTS: usize = 128;

struct CacheEntry {
    seq: u64,
    result: Option<JsonValue>,
    lists_openai: OptionVec,
    lists_anthropic: OptionVec,
    expires_at_ms: u128,
}

type OptionVec = Option<Vec<JsonValue>>;

fn cache() -> &'static Mutex<HashMap<String, CacheEntry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, CacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn sha256_hex(s: &str) -> String {
    Sha256::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `fetchModels(url, headers, fetchImpl)` asal.
async fn fetch_models(url: &str, headers: &[(&str, String)]) -> Option<Vec<JsonValue>> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(5000))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;
    let mut request = client.get(url);
    for (k, v) in headers {
        request = request.header(*k, v.clone());
    }
    let response = request.send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body: JsonValue = response.json().await.ok()?;
    let data = body.get("data")?;
    let list = data.as_array()?;
    let models: Vec<JsonValue> = list
        .iter()
        .filter(|m| {
            m.get("id")
                .and_then(JsonValue::as_str)
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
        })
        .cloned()
        .collect();
    if models.is_empty() {
        None
    } else {
        Some(models)
    }
}

/// Model statis registry minimax sebagai `(id, JsonValue)` (urutan asal).
fn static_models() -> Vec<(String, JsonValue)> {
    let Some(def) = crate::registry::by_id("minimax") else {
        return Vec::new();
    };
    let Some(models) = def.models() else {
        return Vec::new();
    };
    models
        .iter()
        .filter_map(|m| {
            // registry Value -> serde_json lewat serialisasi manual kecil
            let v = registry_value_to_json(m);
            let id = v.get("id")?.as_str()?.to_string();
            Some((id, v))
        })
        .collect()
}

fn registry_value_to_json(v: &crate::registry::Value) -> JsonValue {
    use crate::registry::Value::*;
    match v {
        Null => JsonValue::Null,
        Bool(b) => json!(b),
        Int(i) => json!(i),
        Float(f) => {
            if f.fract() == 0.0 && f.is_finite() {
                json!(*f as i64)
            } else {
                json!(f)
            }
        }
        Str(s) => json!(s),
        Arr(a) => JsonValue::Array(a.iter().map(registry_value_to_json).collect()),
        Obj(o) => {
            let mut map = serde_json::Map::new();
            for (k, val) in *o {
                map.insert(k.to_string(), registry_value_to_json(val));
            }
            JsonValue::Object(map)
        }
    }
}

/// Gabung daftar live ke katalog statis persis asal (`resolveMiniMaxModels`
/// bagian names/byId) — dipisah agar bisa diuji tanpa jaringan.
fn merge_names(
    openai: OptionVec,
    anthropic: OptionVec,
    prev_openai: OptionVec,
    prev_anthropic: OptionVec,
) -> (Option<JsonValue>, OptionVec, OptionVec) {
    let lists_openai = openai.or(prev_openai);
    let lists_anthropic = anthropic.or(prev_anthropic);
    // names: Map<id, display_name || previous || id>, urutan sisip openai lalu anthropic
    let mut order: Vec<String> = Vec::new();
    let mut names: HashMap<String, String> = HashMap::new();
    let mut push = |model: &JsonValue, order: &mut Vec<String>, names: &mut HashMap<String, String>| {
        let Some(id) = model.get("id").and_then(JsonValue::as_str) else {
            return;
        };
        if !names.contains_key(id) {
            order.push(id.to_string());
        }
        let candidate = model
            .get("display_name")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| names.get(id).cloned())
            .unwrap_or_else(|| id.to_string());
        names.insert(id.to_string(), candidate);
    };
    if let Some(list) = &lists_openai {
        for m in list {
            push(m, &mut order, &mut names);
        }
    }
    if let Some(list) = &lists_anthropic {
        for m in list {
            push(m, &mut order, &mut names);
        }
    }
    let mut by_id: Vec<(String, JsonValue)> = static_models();
    let mut by_id_map: HashMap<String, usize> = HashMap::new();
    for (i, (id, _)) in by_id.iter().enumerate() {
        by_id_map.insert(id.clone(), i);
    }
    for id in &order {
        let name = names.get(id).cloned().unwrap_or_else(|| id.clone());
        if let Some(&idx) = by_id_map.get(id) {
            let existing = by_id[idx].1.clone();
            let existing_name = existing
                .get("name")
                .and_then(JsonValue::as_str)
                .map(str::to_string);
            let mut merged = existing.as_object().cloned().unwrap_or_default();
            merged.insert("id".to_string(), json!(id));
            let final_name = if name == *id {
                existing_name.unwrap_or_else(|| id.clone())
            } else {
                name
            };
            merged.insert("name".to_string(), json!(final_name));
            by_id[idx].1 = JsonValue::Object(merged);
        } else {
            let mut obj = serde_json::Map::new();
            obj.insert("id".to_string(), json!(id));
            obj.insert(
                "name".to_string(),
                json!(if name == *id { id.clone() } else { name }),
            );
            by_id_map.insert(id.clone(), by_id.len());
            by_id.push((id.clone(), JsonValue::Object(obj)));
        }
    }
    let result = if order.is_empty() {
        None
    } else {
        Some(json!({
            "models": by_id.into_iter().map(|(_, v)| v).collect::<Vec<_>>()
        }))
    };
    (result, lists_openai, lists_anthropic)
}

/// `resolveMiniMaxModels(connection)` asal.
pub async fn resolve_minimax_models(connection: Option<&JsonValue>) -> Option<JsonValue> {
    let key = connection
        .and_then(|c| c.get("apiKey"))
        .and_then(JsonValue::as_str)?;
    if key.is_empty() {
        return None;
    }
    let fingerprint = sha256_hex(key);
    let (prev_result, prev_openai, prev_anthropic, both_ok_hint) = {
        let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
        match guard.get(&fingerprint) {
            Some(entry) if entry.expires_at_ms > now_ms() => {
                return entry.result.clone();
            }
            Some(entry) => (
                entry.result.clone(),
                entry.lists_openai.clone(),
                entry.lists_anthropic.clone(),
                false,
            ),
            None => (None, None, None, false),
        }
    };
    let _ = prev_result;
    let _ = both_ok_hint;

    let key_owned = key.to_string();
    let openai_headers: Vec<(&str, String)> =
        vec![("Authorization", format!("Bearer {key_owned}"))];
    let anthropic_headers: Vec<(&str, String)> = vec![
        ("x-api-key", key_owned.clone()),
        ("anthropic-version", "2023-06-01".to_string()),
    ];
    let (openai, anthropic) = tokio::join!(
        fetch_models("https://api.minimax.io/v1/models", &openai_headers),
        fetch_models(
            "https://api.minimax.io/anthropic/v1/models",
            &anthropic_headers,
        ),
    );
    let both_ok = openai.is_some() && anthropic.is_some();
    let (result, lists_openai, lists_anthropic) =
        merge_names(openai, anthropic, prev_openai, prev_anthropic);
    let expires_at = now_ms() + if both_ok { TTL_MS } else { 30_000 };
    {
        let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
        if guard.len() >= MAX_ACCOUNTS && !guard.contains_key(&fingerprint) {
            if let Some(oldest) = guard
                .iter()
                .min_by_key(|(_, e)| e.seq)
                .map(|(k, _)| k.clone())
            {
                guard.remove(&oldest);
            }
        }
        let seq = guard.values().map(|e| e.seq).max().unwrap_or(0) + 1;
        guard.insert(
            fingerprint,
            CacheEntry {
                seq,
                result: result.clone(),
                lists_openai,
                lists_anthropic,
                expires_at_ms: expires_at,
            },
        );
    }
    result
}

pub fn module_name() -> &'static str {
    "open-sse/services/minimaxModels.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_names_static_and_live() {
        let openai = Some(vec![
            json!({"id": "MiniMax-M3", "display_name": "Live M3"}),
            json!({"id": "new-model"}),
        ]);
        let (result, _, _) = merge_names(openai, None, None, None);
        let result = result.expect("result");
        let models = result["models"].as_array().expect("array");
        assert!(!models.is_empty());
        let m3 = models.iter().find(|m| m["id"] == "MiniMax-M3").expect("m3");
        assert_eq!(m3["name"], "Live M3");
        let nm = models.iter().find(|m| m["id"] == "new-model").expect("nm");
        assert_eq!(nm["name"], "new-model");
        // static entries retained (offline fallback in same list)
        assert!(models.iter().any(|m| m["id"] == "MiniMax-M2.7"));
    }

    #[test]
    fn merge_empty_is_none() {
        let (result, _, _) = merge_names(None, None, None, None);
        assert!(result.is_none());
    }
}
