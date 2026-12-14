//! Slice terbatas dari 9router `open-sse/config/providerModels.js`
//! (slice grok-cli executor): hanya `getModelUpstreamId` + helper murni
//! minimalnya (`findModel`, `findTierEntry`, `normalizeModelId`).
//!
//! ponytail: seluruh `providerModels.js` asal (188 baris, bergantung
//! `PROVIDER_MODELS` dari `providers/index.js` + `models/schema.js` +
//! `models/helpers.js`) belum terport penuh dan di luar scope slice ini.
//! File ini dideklarasikan lokal SATU tempat di tree-root executors
//! (`open-sse/executors/index.rs`, modul `provider_models`) agar
//! `executors/grok-cli.rs` bisa import; koordinator hoist ke deklarasi
//! crate root (`open_sse_config_provider_models`) di `src/main.rs` saat
//! menata, lalu ganti path import.
//!
//! Padanan Rust PROVIDER_MODELS: registry statis `crate::registry`
//! terindeks `alias || id` (persis `providers/index.js` asal:
//! `PROVIDER_MODELS[entry.alias || entry.id] = entry.models`). Lookup
//! `aliasOrId` di sini mencocokkan `alias` atau `id` provider registry;
//! bila keduanya tidak cocok, models kosong (sama seperti
//! `PROVIDER_MODELS[aliasOrId]` undefined di asal).

#![allow(dead_code)]

use serde_json::Value as JsonValue;

/// `CODEX_REVIEW_SUFFIX` (`providers/models/helpers.js`).
pub const CODEX_REVIEW_SUFFIX: &str = "-review";

/// `DOT_VERSION_PROVIDERS` (providerModels.js): toleransi dash/dot hanya
/// untuk `kr`/`kiro`.
const DOT_VERSION_PROVIDERS: &[&str] = &["kr", "kiro"];

/// `normalizeModelId(modelId)` (`providers/models/schema.js`):
/// digit-hyphen-digit menjadi digit-dot-digit. Non-string dikembalikan
/// apa adanya di asal; di Rust hanya `&str` yang masuk.
pub fn normalize_model_id(model_id: &str) -> String {
    let bytes = model_id.as_bytes();
    let mut out = String::with_capacity(model_id.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'-'
            && i > 0
            && bytes[i - 1].is_ascii_digit()
            && i + 1 < bytes.len()
            && bytes[i + 1].is_ascii_digit()
        {
            out.push('.');
        } else {
            // char-boundary aman: `-` dan digit adalah ASCII.
            out.push(bytes[i] as char);
        }
        i += 1;
    }
    out
}

/// Models registry untuk `aliasOrId` (mirror `PROVIDER_MODELS[aliasOrId]`
/// asal: key = `alias || id`). Digunakan hanya slice ini.
fn provider_models(alias_or_id: &str) -> Option<&'static [crate::registry::Value]> {
    crate::registry::all()
        .iter()
        .find(|p| p.alias().unwrap_or(p.id) == alias_or_id || p.id == alias_or_id)
        .and_then(|p| p.models())
}

/// `findModel(models, modelId, aliasOrId)` — exact id atau base id
/// (strip suffix `(level)` trailing + trim); khusus DOT_VERSION_PROVIDERS
/// coba id ternormalisasi. Mengembalikan entry registry mentah.
fn find_model<'a>(
    models: Option<&'a [crate::registry::Value]>,
    model_id: &str,
    alias_or_id: &str,
) -> Option<&'a crate::registry::Value> {
    let models = models?;
    let base_model_id = strip_parenthesized_suffix(model_id);
    if let Some(found) = models.iter().find(|m| {
        let id = m.get("id").and_then(|v| v.as_str());
        id == Some(model_id) || id == Some(base_model_id.as_str())
    }) {
        return Some(found);
    }
    if !DOT_VERSION_PROVIDERS.contains(&alias_or_id) {
        return None;
    }
    let normalized = normalize_model_id(&base_model_id);
    if normalized == base_model_id {
        return None;
    }
    models
        .iter()
        .find(|m| m.get("id").and_then(|v| v.as_str()) == Some(normalized.as_str()))
}

/// `modelId.replace(/\([^()]+\)\s*$/, "").trim()` (findModel asal):
/// buang suffix `(...)` di akhir (+ whitespace sesudahnya), lalu trim.
fn strip_parenthesized_suffix(model_id: &str) -> String {
    match parenthesized_suffix(model_id) {
        Some((idx, _)) => model_id[..idx].trim().to_string(),
        None => model_id.to_string(),
    }
}

/// Pencocokan manual pola `/\([^()]+\)\s*$/`: kemunculan `(` paling kiri
/// yang sisanya sampai akhir (setelah trim-end whitespace) berbentuk
/// `(isi)` tanpa `(` atau `)` di dalam isi. Mengembalikan (index byte
/// dari `(`, suffix teks `(`..akhir termasuk whitespace trailing asal).
fn parenthesized_suffix(model_id: &str) -> Option<(usize, &str)> {
    let trimmed_end = model_id.trim_end();
    if !trimmed_end.ends_with(')') {
        return None;
    }
    let mut search_from = 0usize;
    while let Some(rel) = trimmed_end[search_from..].find('(') {
        let idx = search_from + rel;
        let inner = &trimmed_end[idx + 1..trimmed_end.len() - 1];
        if !inner.is_empty() && !inner.contains('(') && !inner.contains(')') {
            return Some((idx, &model_id[idx..]));
        }
        search_from = idx + 1;
    }
    None
}

/// `TIER_FALLBACKS` (providerModels.js).
fn tier_fallbacks(level: &str) -> &[&str] {
    match level {
        "xhigh" => &["xhigh", "high"],
        "max" => &["max", "xhigh", "high"],
        "minimal" => &["low"],
        _ => &[],
    }
}

/// `findTierEntry(models, baseId, level, aliasOrId)` — tier pertama yang
/// ditemukan; tier terpromosi (bukan terakhir) hanya dihormati bila
/// `upstreamModelId` entry berakhiran `(tier)` yang sama.
fn find_tier_entry<'a>(
    models: Option<&'a [crate::registry::Value]>,
    base_id: &str,
    level: &str,
    alias_or_id: &str,
) -> Option<(&'a crate::registry::Value, String)> {
    let tiers = tier_fallbacks(level);
    let candidates: Vec<String> = if tiers.is_empty() {
        vec![level.to_string()]
    } else {
        tiers.iter().map(|t| t.to_string()).collect()
    };
    let last = candidates.len() - 1;
    for (i, tier) in candidates.iter().enumerate() {
        let probe = format!("{base_id}-{tier}");
        let Some(entry) = find_model(models, &probe, alias_or_id) else {
            continue;
        };
        let is_promoted = i < last;
        if is_promoted {
            let upstream = entry
                .get("upstreamModelId")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if !upstream.ends_with(&format!("({tier})")) {
                continue;
            }
        }
        return Some((entry, tier.clone()));
    }
    None
}

/// `getModelUpstreamId(aliasOrId, modelId, clientBody = null)` — port 1:1
/// slice ini. `model_id` non-string tidak ada di Rust; caller grok-cli
/// selalu meneruskan string (model terpilih).
pub fn get_model_upstream_id(
    alias_or_id: &str,
    model_id: &str,
    client_body: Option<&JsonValue>,
) -> String {
    // Split off thinking suffix "(level)" so lookup hits the base id.
    let (suffix, base_id) = match parenthesized_suffix(model_id) {
        Some((idx, suf)) => (suf.to_string(), model_id[..idx].trim().to_string()),
        None => (String::new(), model_id.to_string()),
    };
    let models = provider_models(alias_or_id);

    // Resolve requested thinking level from suffix or client request body.
    let mut level = if suffix.is_empty() {
        String::new()
    } else {
        suffix[1..suffix.len() - 1].trim().to_lowercase()
    };
    if level.is_empty() {
        if let Some(body) = client_body.filter(|b| b.is_object()) {
            let raw_effort = body
                .get("reasoning_effort")
                .or_else(|| body.get("output_config").and_then(|o| o.get("effort")))
                .or_else(|| {
                    body.get("reasoning")
                        .filter(|r| r.is_object())
                        .and_then(|r| r.get("effort"))
                });
            if let Some(raw) = raw_effort.and_then(JsonValue::as_str).filter(|s| !s.is_empty()) {
                level = raw.to_lowercase().trim().to_string();
            } else if let Some(thinking) = body.get("thinking").filter(|t| t.is_object()) {
                let budget = thinking
                    .get("budget_tokens")
                    .and_then(JsonValue::as_f64)
                    .unwrap_or(f64::NAN);
                if budget.is_finite() && budget > 0.0 {
                    level = if budget > 16384.0 {
                        "high".to_string()
                    } else if budget <= 4096.0 {
                        "low".to_string()
                    } else {
                        "medium".to_string()
                    };
                }
            }
        }
    }

    // Look for tiered variant first if a tier was requested.
    let tier_hit = if level.is_empty() {
        None
    } else {
        find_tier_entry(models, &base_id, &level, alias_or_id)
    };
    let tier: String = match &tier_hit {
        Some((_, t)) => t.clone(),
        None => tier_fallbacks(&level).last().map(|s| s.to_string()).unwrap_or_else(|| level.clone()),
    };
    let found = tier_hit
        .as_ref()
        .map(|(entry, _)| *entry)
        .or_else(|| find_model(models, &base_id, alias_or_id));
    let resolved_id: Option<String> = found.and_then(|entry| {
        entry
            .get("upstreamModelId")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .or_else(|| entry.get("id").and_then(|v| v.as_str()).map(str::to_string))
    });
    if let Some(resolved_id) = resolved_id {
        let (preset_suffix, resolved_base) = match parenthesized_suffix(&resolved_id) {
            Some((idx, suf)) => (
                suf.to_string(),
                resolved_id[..idx].trim().to_string(),
            ),
            None => (String::new(), resolved_id.clone()),
        };
        let tail = if !suffix.is_empty() {
            suffix.clone()
        } else if !preset_suffix.is_empty() && !tier.is_empty() {
            format!("({tier})")
        } else {
            preset_suffix.clone()
        };
        return format!("{resolved_base}{tail}");
    }
    if alias_or_id == "cx" && base_id.ends_with(CODEX_REVIEW_SUFFIX) {
        return format!(
            "{}{}",
            &base_id[..base_id.len() - CODEX_REVIEW_SUFFIX.len()],
            suffix
        );
    }
    format!("{base_id}{suffix}")
}

pub fn module_name() -> &'static str {
    "open-sse/config/providerModels.js"
}
