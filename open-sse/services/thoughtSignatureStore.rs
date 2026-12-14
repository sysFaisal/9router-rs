//! Port dari 9router `open-sse/services/thoughtSignatureStore.js`.
//! Mapping nama JS->Rust: `signatureFamily` -> `signature_family`,
//! `isCompatible` -> `is_compatible`, `pruneMemoryExpired` ->
//! `prune_memory_expired`, `maybePrunePersisted` -> `maybe_prune_persisted`,
//! `storeGeminiThoughtSignature` -> `store_gemini_thought_signature`,
//! `getGeminiThoughtSignature` -> `get_gemini_thought_signature`,
//! `getGeminiThoughtSignatureSync` -> `get_gemini_thought_signature_sync`.
//!
//! Persistence memakai `makeKv("gemini_thought_signatures")` asal persis
//! (tabel kv `scope/key/value` yang sudah ada, tanpa tabel/format baru)
//! lewat `crate::db::helpers::kvStore::KvStore` — fungsi repo yang
//! dibutuhkan (`get`/`getAll`/`set`/`remove`) sudah terport di sana.
//! JS membaca adapter lewat `getAdapter()` global; di Rust pool
//! diteruskan eksplisit lewat [`set_db_pool`] (atau argumen `db` pada
//! varian async), pasangan sinkron murni RAM. Bila pool belum terdaftar,
//! tulis persisted dilewati (fail-open seperti `.catch(() => {})` asal)
//! dan get hanya membaca RAM; varasync tetap mengembalikan hanya
//! signature RAM. Daftarkan pool sekali saat startup via
//! [`set_db_pool`] supaya persistence aktif untuk pemanggil sinkron.
//!
//! Urutan langkah logika persis asal: validasi string -> prune
//! (expired, lalu cap tertua di RAM) -> tulis key ber-session lalu key
//! polos; get: prune RAM -> cek session RAM -> cek RAM polos -> fallback
//! SQLite (session lalu polos) dengan TTL check, kompatibilitas family,
//! dan backfill RAM. `makeKv` asal adalah async (`await getAll()`),
//! sedangkan prune persisted di asal berjalan fire-and-forget dari
//! store sinkron; di sini [`maybe_prune_persisted`] adalah async dan
//! dipanggil dengan `tokio::spawn` (fire-and-forget, fail-open) hanya
//! saat pool terdaftar — bila runtime tidak tersedia, prune terlewat
//! seperti `.catch(() => {})` asal.
//! ponytail: `std::collections::HashMap` tidak menjamin urutan insert
//! seperti JS `Map`; urutan insert dipertahankan lewat antrean
//! `INSERT_ORDER` untuk eviction cap tertua. Naikkan ke
//! `IndexMap` bila urutan iterasi umum dibutuhkan.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use sqlx::SqlitePool;

use crate::db::helpers::kvStore::make_kv;

pub const MAX_SIGNATURES: usize = 2000;
pub const MAX_PERSISTED_SIGNATURES: usize = 10_000;
/// `MEMORY_TTL_MS` asal: 1 jam.
pub const MEMORY_TTL_MS: u64 = 1000 * 60 * 60;
/// `PERSISTED_TTL_MS` asal: 7 hari.
pub const PERSISTED_TTL_MS: u64 = 1000 * 60 * 60 * 24 * 7;
const SCOPE: &str = "gemini_thought_signatures";

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Entri RAM (`{ signature, family, expiresAt }` asal; `createdAt` hanya
/// ada di baris persisted).
#[derive(Clone, Debug)]
struct MemoryEntry {
    signature: String,
    family: Option<String>,
    expires_at: u64,
}

static MEMORY_SIGNATURES: Mutex<Option<HashMap<String, MemoryEntry>>> = Mutex::new(None);
/// Urutan insert key (pengganti urutan iterasi `Map` JS untuk eviction
/// cap): key tertua-inserted di depan.
static INSERT_ORDER: Mutex<Option<VecDeque<String>>> = Mutex::new(None);
static PRUNE_COUNTER: Mutex<u64> = Mutex::new(0);
/// Pool opsional untuk persistence; `set_db_pool` sekali saat startup.
static DB_POOL: OnceLock<SqlitePool> = OnceLock::new();

fn lock_map() -> std::sync::MutexGuard<'static, Option<HashMap<String, MemoryEntry>>> {
    MEMORY_SIGNATURES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn lock_order() -> std::sync::MutexGuard<'static, Option<VecDeque<String>>> {
    INSERT_ORDER.lock().unwrap_or_else(|e| e.into_inner())
}

/// Daftarkan pool DB sekali (pengganti `getAdapter()` global JS untuk
/// pemanggil sinkron). Panggilan kedua diabaikan (tanpa panic).
pub fn set_db_pool(pool: SqlitePool) {
    let _ = DB_POOL.set(pool);
}

fn db_pool() -> Option<&'static SqlitePool> {
    DB_POOL.get()
}

/// Model family that produced / will consume a signature. Antigravity serves Gemini and Claude
/// models behind the same API, and each backend only accepts its own signatures: a Claude
/// signature replayed to Gemini fails with 400 "Corrupted thought signature." (and vice versa).
pub fn signature_family(model: Option<&str>) -> Option<String> {
    let m = model.map(|s| s.to_lowercase()).unwrap_or_default();
    if m.is_empty() {
        return None;
    }
    if m.contains("claude") {
        return Some("claude".to_string());
    }
    if m.contains("gemini") {
        return Some("gemini".to_string());
    }
    Some(m)
}

/// Entries stored before families were recorded (no `family`) stay usable for any model.
fn is_compatible(entry_family: Option<&str>, family: Option<&str>) -> bool {
    match (entry_family, family) {
        (None, _) | (_, None) => true,
        (Some(e), Some(f)) => e == f,
    }
}

/// Kompatibilitas dua nilai `family` dari baris persisted (JSON mentah):
/// `!entry.family || !family || entry.family === family` asal.
fn is_compatible_value(entry_family: &Value, family: Option<&str>) -> bool {
    let fam = match family {
        None => return true,
        Some(f) => f,
    };
    match entry_family.as_str() {
        None => true,
        Some(e) => e == fam,
    }
}

fn prune_memory_expired(map: &mut HashMap<String, MemoryEntry>) {
    let now = now_ms();
    map.retain(|_, v| v.expires_at > now);

    // Cap: buang tertua-inserted sampai <= MAX_SIGNATURES, persis
    // `memorySignatures.keys().next()` asal (Map JS berurutan insert).
    // ponytail: antrean INSERT_ORDER menggantikan urutan Map JS; kunci
    // yang sudah dihapus manual (retain di atas) dibuang dari antrean
    // saat gilirannya, dan re-insert key lama tidak memindah posisi —
    // sama seperti JS Map (set pada key ada tidak mengubah urutan).
    let mut order = lock_order();
    let q = order.get_or_insert_with(VecDeque::new);
    q.retain(|k| map.contains_key(k));
    while map.len() > MAX_SIGNATURES {
        match q.pop_front() {
            Some(oldest) => {
                map.remove(&oldest);
            }
            None => break,
        }
    }
}

/// `maybePrunePersisted` asal: tiap panggilan ke-100, buang baris cacat/
/// kedaluwarsa lalu potong ke `MAX_PERSISTED_SIGNATURES` terbaru
/// (sort `createdAt` menurun). Fail-open: error apa pun diabaikan.
async fn maybe_prune_persisted(db: &SqlitePool) {
    let kv = make_kv(SCOPE);
    {
        let mut counter = PRUNE_COUNTER.lock().unwrap_or_else(|e| e.into_inner());
        *counter += 1;
        if *counter % 100 != 0 {
            return;
        }
    }

    let all = match kv.get_all(db).await {
        Ok(v) => v,
        Err(_) => return, // Fail-open
    };
    let obj = match all.as_object() {
        Some(o) => o,
        None => return,
    };
    let now = now_ms();
    let mut expired_keys: Vec<String> = Vec::new();
    let mut valid: Vec<(String, u64)> = Vec::new();

    for (k, entry) in obj {
        let sig_ok = entry.get("signature").and_then(Value::as_str).is_some();
        let expired = entry
            .get("expiresAt")
            .and_then(Value::as_u64)
            .is_some_and(|e| e <= now);
        // `!entry || typeof entry.signature !== "string" || (expiresAt && <= now)`
        if !sig_ok || expired {
            expired_keys.push(k.clone());
        } else {
            let created = entry.get("createdAt").and_then(Value::as_u64).unwrap_or(0);
            valid.push((k.clone(), created));
        }
    }

    for k in &expired_keys {
        let _ = kv.remove(db, k).await; // .catch(() => {})
    }

    if valid.len() > MAX_PERSISTED_SIGNATURES {
        valid.sort_by(|a, b| b.1.cmp(&a.1));
        for (key, _) in valid.iter().skip(MAX_PERSISTED_SIGNATURES) {
            let _ = kv.remove(db, key).await;
        }
    }
}

fn maybe_prune_persisted_spawn(db: Option<&SqlitePool>) {
    if let Some(pool) = db.cloned() {
        if tokio::runtime::Handle::try_current().is_ok() {
            tokio::spawn(async move {
                maybe_prune_persisted(&pool).await;
            });
        }
    }
}

/// Store a thought signature for a tool_call_id with optional sessionId namespace (RAM + SQLite async).
/// `model` is the model that produced the signature; lookups for another model family skip it.
///
/// Varian dengan pool eksplisit untuk pemanggil async yang sudah
/// memegang `&DbPool` (persisten + prunePersisted ter-await di dalam
/// spawn); sinkron [`store_gemini_thought_signature`] memakai pool yang
/// terdaftar via [`set_db_pool`].
pub fn store_gemini_thought_signature(
    tool_call_id: &str,
    signature: &str,
    session_id: Option<&str>,
    model: Option<&str>,
) {
    store_gemini_thought_signature_with_pool(tool_call_id, signature, session_id, model, db_pool());
}

/// `storeGeminiThoughtSignature` dengan pool eksplisit. Urutan asal:
/// validasi -> hitung family -> prune RAM -> tulis tiap key ke RAM dan
/// ke SQLite (fire-and-forget) -> `maybePrunePersisted` fire-and-forget.
pub fn store_gemini_thought_signature_with_pool(
    tool_call_id: &str,
    signature: &str,
    session_id: Option<&str>,
    model: Option<&str>,
    db: Option<&SqlitePool>,
) {
    if tool_call_id.is_empty() || signature.is_empty() {
        return;
    }

    let now = now_ms();
    let family = signature_family(model);

    let mut keys: Vec<String> = Vec::new();
    if let Some(s) = session_id.filter(|s| !s.is_empty()) {
        keys.push(format!("{s}:{tool_call_id}"));
    }
    keys.push(tool_call_id.to_string());

    {
        let mut guard = lock_map();
        let map = guard.get_or_insert_with(HashMap::new);
        prune_memory_expired(map);

        let mut order = lock_order();
        let q = order.get_or_insert_with(VecDeque::new);
        for k in &keys {
            if !map.contains_key(k) {
                q.push_back(k.clone());
            }
        }
        for k in &keys {
            map.insert(
                k.clone(),
                MemoryEntry {
                    signature: signature.to_string(),
                    family: family.clone(),
                    expires_at: now + MEMORY_TTL_MS,
                },
            );
        }
    }

    // Async persist to SQLite kv table without blocking (fire-and-forget,
    // `.catch(() => {})` asal). Tanpa runtime/pool, persist dilewati —
    // fail-open seperti asal.
    if let Some(pool) = db.cloned() {
        if tokio::runtime::Handle::try_current().is_ok() {
            let kv = make_kv(SCOPE);
            let persisted = json!({
                "signature": signature,
                "family": family,
                "createdAt": now,
                "expiresAt": now + PERSISTED_TTL_MS,
            });
            for k in &keys {
                let k = k.clone();
                let p = persisted.clone();
                let pool = pool.clone();
                let kv = kv.clone();
                tokio::spawn(async move {
                    let _ = kv.set(&pool, &k, &p).await;
                });
            }
        }
    }

    maybe_prune_persisted_spawn(db);
}

/// Retrieve a thought signature by tool_call_id (RAM first, then SQLite fallback).
/// `model` is the target model; signatures produced by another model family are ignored.
pub async fn get_gemini_thought_signature(
    tool_call_id: &str,
    session_id: Option<&str>,
    model: Option<&str>,
) -> Option<String> {
    get_gemini_thought_signature_with_pool(tool_call_id, session_id, model, db_pool()).await
}

/// `getGeminiThoughtSignature` dengan pool eksplisit (None = RAM saja).
/// Urutan asal: validasi -> family -> prune RAM -> cek session RAM ->
/// cek RAM polos -> SQLite session -> SQLite polos (TTL check, family
/// check, backfill RAM dengan TTL memori baru). Semua error fail-open.
pub async fn get_gemini_thought_signature_with_pool(
    tool_call_id: &str,
    session_id: Option<&str>,
    model: Option<&str>,
    db: Option<&SqlitePool>,
) -> Option<String> {
    if tool_call_id.is_empty() {
        return None;
    }

    let family = signature_family(model);

    {
        let mut guard = lock_map();
        let map = guard.get_or_insert_with(HashMap::new);
        prune_memory_expired(map);

        if let Some(s) = session_id.filter(|s| !s.is_empty()) {
            let session_key = format!("{s}:{tool_call_id}");
            if let Some(entry) = map.get(&session_key) {
                if entry.expires_at > now_ms()
                    && is_compatible(entry.family.as_deref(), family.as_deref())
                {
                    return Some(entry.signature.clone());
                }
            }
        }

        if let Some(entry) = map.get(tool_call_id) {
            if entry.expires_at > now_ms()
                && is_compatible(entry.family.as_deref(), family.as_deref())
            {
                return Some(entry.signature.clone());
            }
        }
    }

    let pool = match db {
        Some(p) => p,
        None => return None,
    };
    let kv = make_kv(SCOPE);

    // Fail-open: seluruh blok SQLite di asal dibungkus try/catch kosong.
    if let Some(s) = session_id.filter(|s| !s.is_empty()) {
        let session_key = format!("{s}:{tool_call_id}");
        if let Ok(row) = kv.get(pool, &session_key, Value::Null).await {
            if !row.is_null() {
                let sig = row.get("signature").and_then(Value::as_str);
                let not_expired = match row.get("expiresAt").and_then(Value::as_u64) {
                    Some(e) => e > now_ms(),
                    None => true,
                };
                if let Some(sig) = sig {
                    if not_expired && is_compatible_value(row.get("family").unwrap_or(&Value::Null), family.as_deref()) {
                        let fam = row
                            .get("family")
                            .and_then(Value::as_str)
                            .map(|s| s.to_string());
                        let mut guard = lock_map();
                        let map = guard.get_or_insert_with(HashMap::new);
                        let mut order = lock_order();
                        let q = order.get_or_insert_with(VecDeque::new);
                        if !map.contains_key(&session_key) {
                            q.push_back(session_key.clone());
                        }
                        map.insert(
                            session_key.clone(),
                            MemoryEntry {
                                signature: sig.to_string(),
                                family: fam,
                                expires_at: now_ms() + MEMORY_TTL_MS,
                            },
                        );
                        return Some(sig.to_string());
                    }
                }
            }
        }
    }

    if let Ok(row) = kv.get(pool, tool_call_id, Value::Null).await {
        if !row.is_null() {
            if let Some(sig) = row.get("signature").and_then(Value::as_str) {
                if let Some(exp) = row.get("expiresAt").and_then(Value::as_u64) {
                    if exp <= now_ms() {
                        // Kedaluwarsa: hapus baris lalu return null (asal).
                        let kv2 = make_kv(SCOPE);
                        let pool2 = pool.clone();
                        let key = tool_call_id.to_string();
                        tokio::spawn(async move {
                            let _ = kv2.remove(&pool2, &key).await;
                        });
                        return None;
                    }
                }
                if !is_compatible_value(row.get("family").unwrap_or(&Value::Null), family.as_deref()) {
                    return None;
                }
                let fam = row
                    .get("family")
                    .and_then(Value::as_str)
                    .map(|s| s.to_string());
                let mut guard = lock_map();
                let map = guard.get_or_insert_with(HashMap::new);
                let mut order = lock_order();
                let q = order.get_or_insert_with(VecDeque::new);
                if !map.contains_key(tool_call_id) {
                    q.push_back(tool_call_id.to_string());
                }
                map.insert(
                    tool_call_id.to_string(),
                    MemoryEntry {
                        signature: sig.to_string(),
                        family: fam,
                        expires_at: now_ms() + MEMORY_TTL_MS,
                    },
                );
                return Some(sig.to_string());
            }
        }
    }

    None
}

/// Synchronous get from RAM cache only (for sync translators).
/// `model` is the target model; signatures produced by another model family are ignored.
pub fn get_gemini_thought_signature_sync(
    tool_call_id: &str,
    session_id: Option<&str>,
    model: Option<&str>,
) -> Option<String> {
    if tool_call_id.is_empty() {
        return None;
    }
    let family = signature_family(model);

    let mut guard = lock_map();
    let map = guard.get_or_insert_with(HashMap::new);
    // pruneMemoryExpired pada map yang sudah diambil guard-nya: retain +
    // cap di inline di sini agar tidak deadlock dengan INSERT_ORDER
    // (lock_order diambil di dalam prune_memory_expired; urutan lock
    // selalu MEMORY_SIGNATURES -> INSERT_ORDER, konsisten).
    prune_memory_expired(map);

    if let Some(s) = session_id.filter(|s| !s.is_empty()) {
        let session_key = format!("{s}:{tool_call_id}");
        if let Some(entry) = map.get(&session_key) {
            if entry.expires_at > now_ms()
                && is_compatible(entry.family.as_deref(), family.as_deref())
            {
                return Some(entry.signature.clone());
            }
        }
    }

    if let Some(entry) = map.get(tool_call_id) {
        if entry.expires_at > now_ms()
            && is_compatible(entry.family.as_deref(), family.as_deref())
        {
            return Some(entry.signature.clone());
        }
    }
    None
}

pub fn module_name() -> &'static str {
    "open-sse/services/thoughtSignatureStore.js"
}
