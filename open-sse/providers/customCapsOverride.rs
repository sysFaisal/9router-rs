//! Port dari 9router `open-sse/providers/customCapsOverride.js` (92 baris).
//!
//! Read side of the capabilities a user declares for a custom model.
//! `getCapabilitiesForModel` sudah mengetahui tabel statis, katalog
//! tersinkron, dan heuristik nama; reader ini membaca deklarasi user
//! (`customModels` kv) yang dulu tidak pernah dibaca balik — tanpa itu
//! model yang tidak terkatalog selalu text-only.
//!
//! Nilai disimpan apa adanya (`serde_json::Value`): capability boolean, teks
//! (`thinkingFormat`/`thinkingOffType`), objek (`thinkingRange`), dan angka
//! (`contextWindow`/`maxOutput`). `get` mengembalikan bool untuk key boolean;
//! `get_value` untuk key non-boolean.
//!
//! Lookup sinkron per request; reader menyimpan parsed copy dan re-read
//! sekali copy lebih tua dari `TTL_MS`. Re-read async dan tidak pernah
//! memblokir: lookup memakai copy yang ada.
//!
//! Perbedaan yang dipaksa port:
//! - JS membaca lewat `@/lib/db/index.js` global (`getCustomModels()`,
//!   `getProviderNodes()` tanpa argumen). Di Rust kedua fungsi repo
//!   menerima `&DbPool` eksplisit. File ini memakai seam pool statis
//!   [`custom_caps_db_pool()`] yang harus diisi koordinator saat wiring
//!   (satu tempat — lihat doc di fungsi itu). Bila pool belum diisi,
//!   read memperlakukan tabel kosong (fail-open seperti cache asal yang
//!   kosong) — tidak pernah sukses palsu: deklarasi yang belum terbaca
//!   menghasilkan `null`, sama seperti cache awal JS.
//! - `installCustomCapsSource` (dynamic import capabilities) menjadi
//!   pemanggilan seam `set_custom_caps_source` capabilities.rs yang saat
//!   ini stub `false` (lihat `catalogOverride.rs` header).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

/// `TTL_MS` asal: batas atas umur copy sebelum re-read.
pub const TTL_MS: u64 = 5000;

type CapsMap = HashMap<String, HashMap<String, HashMap<String, Value>>>;

#[derive(Default)]
struct CapsCache {
    providers: CapsMap,
    prefixes: CapsMap,
    loaded_at_ms: i64,
    reloading: bool,
}

fn cache() -> &'static Mutex<CapsCache> {
    static CACHE: OnceLock<Mutex<CapsCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(CapsCache::default()))
}

// ---------------------------------------------------------------------------
// Seam pool DB (koordinator isi saat wiring)
// ---------------------------------------------------------------------------

static DB_POOL: OnceLock<Mutex<Option<crate::db::driver::DbPool>>> = OnceLock::new();

/// Isi pool yang dipakai reader ini (dipanggil koordinator sekali saat
/// startup, setelah `init_db`). ponytail: satu-satunya tempat wiring;
/// pemanggil lain tetap memakai `&DbPool` eksplisit.
pub fn set_custom_caps_db_pool(pool: crate::db::driver::DbPool) {
    let slot = DB_POOL.get_or_init(|| Mutex::new(None));
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(pool);
}

fn custom_caps_db_pool() -> Option<crate::db::driver::DbPool> {
    DB_POOL
        .get()
        .and_then(|slot| slot.lock().ok())
        .and_then(|guard| guard.clone())
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

async fn read_tables() -> (CapsMap, CapsMap) {
    let Some(db) = custom_caps_db_pool() else {
        // Pool belum diisi koordinator: fail-open kosong (cache awal JS
        // juga kosong sampai read pertama selesai).
        return (HashMap::new(), HashMap::new());
    };
    let custom_models = crate::db::repos::aliasRepo::get_custom_models(&db)
        .await
        .unwrap_or_default();
    let nodes = crate::db::repos::nodesRepo::get_provider_nodes(&db, &serde_json::json!({}))
        .await
        .unwrap_or_default();
    build_tables_from_rows(&custom_models, &nodes)
}

/// Jantung `read()` asal, dipisah agar bisa diuji tanpa DB: semua nilai
/// eksplisit (`true`, `false`, teks, objek, angka) dihitung; row diindeks di
/// bawah `providerAlias` dan juga di bawah `prefix` node-nya. `false` ikut
/// disimpan agar deklarasi user bisa menimpa heuristik nama. Nilai `null`
/// dibuang, sama seperti `undefined` di JS.
pub fn build_tables_from_rows(
    custom_models: &[Value],
    nodes: &[Value],
) -> (CapsMap, CapsMap) {
    let mut providers: CapsMap = HashMap::new();
    for custom in custom_models {
        let (Some(alias), Some(id)) = (
            custom.get("providerAlias").and_then(|v| v.as_str()),
            custom.get("id").and_then(|v| v.as_str()),
        ) else {
            continue;
        };
        let mut caps: HashMap<String, Value> = HashMap::new();
        if let Some(caps_obj) = custom.get("caps").and_then(|v| v.as_object()) {
            for (key, value) in caps_obj {
                if !value.is_null() {
                    // `false` dipertahankan: deklarasi user harus bisa menimpa
                    // heuristik nama (mis. vision:false pada nama "gpt-4o").
                    caps.insert(key.clone(), value.clone());
                }
            }
        }
        if caps.is_empty() {
            continue;
        }
        providers
            .entry(alias.to_string())
            .or_default()
            .insert(id.to_string(), caps);
    }

    // chatCore bertanya dengan provider-node id, capacity adapter dengan
    // prefix user-defined — indeks row yang sama di kedua kunci.
    let mut prefixes: CapsMap = HashMap::new();
    for node in nodes {
        if let (Some(prefix), Some(models)) = (
            node.get("prefix").and_then(|v| v.as_str()),
            node.get("id")
                .and_then(|v| v.as_str())
                .and_then(|id| providers.get(id)),
        ) {
            prefixes.insert(prefix.to_string(), models.clone());
        }
    }
    (providers, prefixes)
}

fn refresh() {
    // Re-read async tak memblokir: task spawn meniru promise `reloading`
    // asal; loadedAt bergerak walau gagal (retry setelah TTL, bukan tiap
    // lookup).
    let should_spawn = {
        let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
        if guard.reloading {
            false
        } else {
            guard.reloading = true;
            true
        }
    };
    if !should_spawn {
        return;
    }
    // ponytail: di luar konteks runtime (mis. test sinkron/plugin), spawn
    // tidak tersedia — refresh ditunda ke lookup berikutnya yang punya
    // runtime; lookup saat ini tetap memakai copy yang ada (fail-open
    // seperti promise refresh JS yang gagal).
    if tokio::runtime::Handle::try_current().is_err() {
        let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
        guard.reloading = false;
        return;
    }
    tokio::task::spawn(async move {
        let (providers, prefixes) = read_tables().await;
        let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
        guard.providers = providers;
        guard.prefixes = prefixes;
        guard.loaded_at_ms = now_ms();
        guard.reloading = false;
    });
}

/// `getDeclaredCaps(provider, model)` asal: `{capability: bool}` atau
/// `null` bila model tidak punya deklarasi sama sekali.
pub fn get_declared_caps(provider: Option<&str>, model: Option<&str>) -> Option<MapView> {
    let (provider, model) = (provider?, model?);
    if provider.is_empty() || model.is_empty() {
        return None;
    }
    let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
    if now_ms() - guard.loaded_at_ms > TTL_MS as i64 {
        drop(guard);
        refresh();
        guard = cache().lock().unwrap_or_else(|e| e.into_inner());
    }
    let by_model = guard.providers.get(provider).or_else(|| guard.prefixes.get(provider))?;
    by_model.get(model).map(|caps| MapView { caps: caps.clone() })
}

/// Pandangan read-only atas caps terdeklarasi (nilai apa adanya).
#[derive(Debug, Clone, PartialEq)]
pub struct MapView {
    caps: HashMap<String, Value>,
}

impl MapView {
    pub fn new(caps: HashMap<String, Value>) -> Self {
        Self { caps }
    }
    /// Nilai boolean untuk key boolean; `None` bila tidak ada atau bukan bool.
    pub fn get(&self, capability: &str) -> Option<bool> {
        self.caps.get(capability).and_then(Value::as_bool)
    }
    /// Nilai mentah untuk key non-boolean (`thinkingFormat`, `thinkingRange`,
    /// `contextWindow`, ...).
    pub fn get_value(&self, capability: &str) -> Option<&Value> {
        self.caps.get(capability)
    }
    pub fn capabilities(&self) -> &HashMap<String, Value> {
        &self.caps
    }
    pub fn is_empty(&self) -> bool {
        self.caps.is_empty()
    }
}

/// `reloadCustomCaps()` asal: re-read sekarang; tidak pernah reject.
/// Bila read sedang berjalan, ikuti dengan read baru setelahnya (perubahan
/// yang terjadi selama read pertama tidak boleh tak terlihat).
pub fn reload_custom_caps() {
    let reloading = {
        let guard = cache().lock().unwrap_or_else(|e| e.into_inner());
        guard.reloading
    };
    if reloading {
        // ponytail: polling halus pada flag sampai read berjalan selesai,
        // lalu refresh sekali — mendekati `reloading.then(reload)` asal.
        tokio::task::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                let still = {
                    let guard = cache().lock().unwrap_or_else(|e| e.into_inner());
                    guard.reloading
                };
                if !still {
                    break;
                }
            }
            refresh();
        });
    } else {
        refresh();
    }
}

/// `installCustomCapsSource()` asal: serahkan reader ke capabilities lalu
/// refresh sekali (await refresh di asal).
pub async fn install_custom_caps_source() {
    crate::providers_capabilities::set_custom_caps_source(Some("custom-caps-installed"));
    // Refresh dan tunggu selesai (asal: `await refresh()`).
    loop {
        refresh();
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        let reloading = {
            let guard = cache().lock().unwrap_or_else(|e| e.into_inner());
            guard.reloading
        };
        if !reloading {
            break;
        }
    }
}

pub fn module_name() -> &'static str {
    "open-sse/providers/customCapsOverride.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn explicit_false_is_preserved() {
        let customs = vec![
            json!({"providerAlias": "prov-a", "id": "m1", "caps": {"vision": true, "audio": false}}),
            json!({"providerAlias": "prov-a", "id": "m2", "caps": {"vision": false}}),
            json!({"id": "m3", "caps": {"vision": true}}),
            json!({"providerAlias": "prov-b", "id": "m4"}),
        ];
        let nodes = vec![
            json!({"id": "prov-a", "prefix": "myprov"}),
            json!({"id": "prov-b"}),
        ];
        let (providers, prefixes) = build_tables_from_rows(&customs, &nodes);
        assert_eq!(providers["prov-a"]["m1"]["vision"], true);
        assert_eq!(providers["prov-a"]["m1"]["audio"], false);
        assert_eq!(providers["prov-a"]["m2"]["vision"], false);
        assert!(!providers.contains_key("prov-b") || providers["prov-b"].is_empty());
        assert!(prefixes.contains_key("myprov"));
        assert!(!prefixes.contains_key("prov-b"));
    }

    #[test]
    fn non_boolean_caps_and_null_handling() {
        let customs = vec![json!({
            "providerAlias": "prov-a",
            "id": "m1",
            "caps": {
                "thinkingFormat": "openai",
                "thinkingRange": {"min": 1024, "max": 32768},
                "contextWindow": 128000,
                "vision": null
            }
        })];
        let (providers, _) = build_tables_from_rows(&customs, &[]);
        let caps = &providers["prov-a"]["m1"];
        assert_eq!(caps["thinkingFormat"], json!("openai"));
        assert_eq!(caps["thinkingRange"], json!({"min": 1024, "max": 32768}));
        assert_eq!(caps["contextWindow"], json!(128000));
        assert!(caps.get("vision").is_none());
    }

    #[tokio::test]
    async fn declared_caps_empty_until_loaded() {
        // Cache awal kosong (asal: loadedAt=0 memicu refresh background,
        // lookup saat ini tetap null).
        assert!(get_declared_caps(Some("prov-a"), Some("m1")).is_none());
        assert!(get_declared_caps(None, Some("m1")).is_none());
        assert!(get_declared_caps(Some("prov-a"), None).is_none());
    }
}
