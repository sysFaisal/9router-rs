//! Port 1:1 dari 9router `open-sse/shared/qoder/contextTier.js` (160 baris).
//!
//! Mapping nama: `parseTierTokenCount -> parse_tier_token_count`,
//! `getQoderContextTiers -> get_qoder_context_tiers`,
//! `estimateQoderPromptTokens -> estimate_qoder_prompt_tokens`,
//! `resolveQoderContextTier -> resolve_qoder_context_tier`,
//! `applyQoderContextTier -> apply_qoder_context_tier`.
//! Helper privat asal (`tierName`, `normalizeMode`, `findNamedTier`) menjadi
//! fn privat dengan nama sama snake_case.
//!
//! Perbedaan yang dipaksa bahasa:
//! - `UNIT` menjadi konstanta `UNIT_K`/`UNIT_M`.
//! - Struct [`QoderContextTier`] menggantikan object `{name, tokenCount,
//!   isDefault}`; [`QoderTierResolution`] menggantikan object hasil resolve.
//! - `apply_qoder_context_tier` memutasi `&mut JsonValue` (asal memutasi object
//!   JS dan mengembalikannya). Bila payload bukan object perlakuan asal
//!   (`payload.parameters = ...` pada non-object) tidak bisa terjadi di Rust —
//!   payload non-object dibiarkan apa adanya.
//! - `estimate_qoder_prompt_tokens` menerima `Option<&JsonValue>` prompt
//!   (asal: destructuring `{system, messages, tools}` dengan default).
//!
//! Modul ini pure (tanpa I/O) persis asal.

#![allow(dead_code)]

use serde_json::{Map, Value as JsonValue};

use crate::open_sse_shared_qoder_constants::{modes, QODER_CONTEXT_TIER_HEADROOM};

const UNIT_K: i64 = 1_000;
const UNIT_M: i64 = 1_000_000;

/// Satu tier dari `getQoderContextTiers` asal: `{name, tokenCount, isDefault}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QoderContextTier {
    pub name: String,
    pub token_count: i64,
    pub is_default: bool,
}

/// Hasil `resolveQoderContextTier` asal: `{tier, estimatedTokens, reason}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QoderTierResolution {
    pub tier: QoderContextTier,
    pub estimated_tokens: i64,
    pub reason: String,
}

/// "200K" | "1M" | "204800" | 204800 → integer token count (0 when unparseable).
pub fn parse_tier_token_count(value: Option<&JsonValue>) -> i64 {
    let Some(value) = value else {
        return 0;
    };
    if let Some(n) = value.as_f64() {
        // `typeof value === "number"` asal.
        if value.is_number() {
            return if n.is_finite() && n > 0.0 { n.floor() as i64 } else { 0 };
        }
    }
    let Some(value) = value.as_str() else {
        return 0;
    };
    // Padanan manual regex asal /^(\d+(?:\.\d+)?)\s*([KM])?$/ pada string ter-trim + upper.
    let trimmed = value.trim().to_ascii_uppercase();
    let (digits, unit) = split_tier_suffix(&trimmed);
    let Ok(n) = digits.parse::<f64>() else {
        return 0;
    };
    let unit_mult: f64 = match unit {
        Some('K') => UNIT_K as f64,
        Some('M') => UNIT_M as f64,
        _ => 1.0,
    };
    let n = n * unit_mult;
    if n.is_finite() && n > 0.0 {
        n.floor() as i64
    } else {
        0
    }
}

/// Pisah digit/desimal dari suffix K/M; `None` bila bentuk di luar regex asal.
fn split_tier_suffix(s: &str) -> (&str, Option<char>) {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut seen_digit = false;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        seen_digit = true;
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        let mut frac = false;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            frac = true;
            i += 1;
        }
        if !frac {
            return ("", None);
        }
    }
    if !seen_digit {
        return ("", None);
    }
    // \s* sebelum suffix opsional: whitespace internal sudah ter-trim hanya di tepi;
    // regex mengizinkan spasi antara angka dan unit ("200 K").
    let mut j = i;
    while j < bytes.len() && (bytes[j] as char).is_whitespace() {
        j += 1;
    }
    if j == bytes.len() {
        return (&s[..i], None);
    }
    if j + 1 == bytes.len() && (bytes[j] == b'K' || bytes[j] == b'M') {
        return (&s[..i], Some(bytes[j] as char));
    }
    ("", None)
}

fn tier_name(entry: &JsonValue, token_count: i64) -> String {
    let raw = ["name", "label", "display_name", "displayName", "key", "id"]
        .iter()
        .find_map(|k| entry.get(*k));
    if let Some(raw) = raw.and_then(JsonValue::as_str) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if token_count >= UNIT_M && token_count % UNIT_M == 0 {
        return format!("{}M", token_count / UNIT_M);
    }
    if token_count >= UNIT_K && token_count % UNIT_K == 0 {
        return format!("{}K", token_count / UNIT_K);
    }
    token_count.to_string()
}

/**
 * Normalize a model_config into sorted tiers: [{ name, tokenCount, isDefault }] ascending.
 * Accepts snake_case and camelCase shapes; returns [] when the model has no tiers.
 */
pub fn get_qoder_context_tiers(model_config: Option<&JsonValue>) -> Vec<QoderContextTier> {
    let list = model_config
        .and_then(|c| c.get("context_config").or_else(|| c.get("contextConfig")))
        .and_then(JsonValue::as_array);
    let Some(list) = list else {
        return Vec::new();
    };
    // Map<tokenCount, tier> asal — urutan akhir di-sort, jadi HashMap cukup.
    let mut by_count: std::collections::HashMap<i64, QoderContextTier> =
        std::collections::HashMap::new();
    for entry in list {
        if !entry.is_object() {
            continue;
        }
        let token_count = parse_tier_token_count(
            ["tokenCount", "token_count", "max_input_tokens", "maxInputTokens", "contextLength", "context_length"]
                .iter()
                .find_map(|k| entry.get(*k)),
        );
        if token_count == 0 {
            continue;
        }
        let is_default = entry.get("isDefault") == Some(&JsonValue::Bool(true))
            || entry.get("is_default") == Some(&JsonValue::Bool(true))
            || entry.get("default") == Some(&JsonValue::Bool(true));
        let prev_default = by_count.get(&token_count).map(|t| t.is_default).unwrap_or(false);
        by_count.insert(
            token_count,
            QoderContextTier {
                name: tier_name(entry, token_count),
                token_count,
                is_default: prev_default || is_default,
            },
        );
    }
    let mut tiers: Vec<QoderContextTier> = by_count.into_values().collect();
    tiers.sort_by_key(|t| t.token_count);
    tiers
}

fn is_cjk(ch: char) -> bool {
    let cp = ch as u32;
    (0x1100..=0x11ff).contains(&cp)
        || (0x2e80..=0x9fff).contains(&cp)
        || (0xac00..=0xd7af).contains(&cp)
        || (0xf900..=0xfaff).contains(&cp)
        || (0xff00..=0xffef).contains(&cp)
}

/**
 * Rough prompt-size estimate in tokens. CJK characters count ~1 token each, everything
 * else ~4 chars/token — the plain chars/4 rule underestimates Chinese/Japanese by up to
 * 4x, which is exactly when a tier decision matters.
 *
 * Catatan: `text.length` asal adalah panjang UTF-16 (`String.length` JS) dan
 * `CJK_RE` global menghitung code unit; di Rust dihitung per `char` — untuk
 * input BMP (CJK berada di BMP) hasilnya identik.
 */
pub fn estimate_qoder_prompt_tokens(prompt: Option<&JsonValue>) -> i64 {
    let empty = JsonValue::Null;
    let prompt = prompt.unwrap_or(&empty);
    let pick = |key: &str, fallback: JsonValue| -> JsonValue {
        prompt
            .get(key)
            .filter(|v| !v.is_null())
            .cloned()
            .unwrap_or(fallback)
    };
    let shaped = serde_json::json!({
        "system": pick("system", JsonValue::String(String::new())),
        "messages": pick("messages", JsonValue::Array(Vec::new())),
        "tools": pick("tools", JsonValue::Array(Vec::new())),
    });
    // `system || ""` / `messages || []` / `tools || []` asal: falsy JS (termasuk
    // 0/false/"") diganti default sebelum JSON.stringify.
    let shaped = {
        let mut obj = shaped.as_object().cloned().unwrap_or_default();
        for (key, fallback) in [
            ("system", JsonValue::String(String::new())),
            ("messages", JsonValue::Array(Vec::new())),
            ("tools", JsonValue::Array(Vec::new())),
        ] {
            let falsy = match obj.get(key) {
                None | Some(JsonValue::Null) | Some(JsonValue::Bool(false)) => true,
                Some(JsonValue::Number(n)) => n.as_f64() == Some(0.0),
                Some(JsonValue::String(s)) => s.is_empty(),
                _ => false,
            };
            if falsy {
                obj.insert(key.to_string(), fallback);
            }
        }
        JsonValue::Object(obj)
    };
    let Ok(text) = serde_json::to_string(&shaped) else {
        return 0;
    };
    let cjk = text.chars().filter(|c| is_cjk(*c)).count() as i64;
    let total = text.chars().count() as i64;
    // Math.ceil(cjk + (len - cjk) / 4)
    let rest = (total - cjk) as f64 / 4.0;
    (cjk as f64 + rest).ceil() as i64
}

fn normalize_mode(preference: Option<&str>) -> String {
    let p = preference.unwrap_or("").trim();
    if p.is_empty() {
        modes::AUTO.to_string()
    } else {
        p.to_string()
    }
}

fn find_named_tier<'a>(tiers: &'a [QoderContextTier], name: &str) -> Option<&'a QoderContextTier> {
    let wanted: String = name.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_uppercase();
    let as_count = parse_tier_token_count(Some(&JsonValue::String(wanted.clone())));
    tiers.iter().find(|t| {
        let tname: String = t.name.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_uppercase();
        tname == wanted || (as_count != 0 && t.token_count == as_count)
    })
}

/** Opsi `resolveQoderContextTier` asal: `{preference?, headroom?}`. */
#[derive(Debug, Clone, Default)]
pub struct QoderTierOptions {
    pub preference: Option<String>,
    pub headroom: Option<f64>,
}

/**
 * Decide which tier a request should run under.
 *
 * @param modelConfig   raw Qoder model_config (has context_config + max_input_tokens)
 * @param prompt        what will be sent ({system, messages, tools})
 * @param options       {preference, headroom}
 * @returns resolution, atau None → leave the payload exactly as before.
 */
pub fn resolve_qoder_context_tier(
    model_config: Option<&JsonValue>,
    prompt: Option<&JsonValue>,
    options: Option<&QoderTierOptions>,
) -> Option<QoderTierResolution> {
    let tiers = get_qoder_context_tiers(model_config);
    if tiers.is_empty() {
        return None;
    }
    let options = options.cloned().unwrap_or_default();
    let mode = normalize_mode(options.preference.as_deref());
    let mode_lower = mode.to_ascii_lowercase();
    let largest = tiers.last().expect("non-empty").clone();
    let default_tier = tiers
        .iter()
        .find(|t| t.is_default)
        .cloned()
        .unwrap_or_else(|| tiers[0].clone());
    let estimated_tokens = estimate_qoder_prompt_tokens(prompt);
    let headroom = options.headroom.unwrap_or(QODER_CONTEXT_TIER_HEADROOM);
    let need = (estimated_tokens as f64 * (1.0 + headroom)).ceil() as i64;

    if mode_lower == modes::MAX {
        return Some(QoderTierResolution {
            tier: largest,
            estimated_tokens,
            reason: "forced:max".to_string(),
        });
    }
    if mode_lower == modes::DEFAULT {
        return Some(QoderTierResolution {
            tier: default_tier,
            estimated_tokens,
            reason: "forced:default".to_string(),
        });
    }
    if mode_lower != modes::AUTO {
        if let Some(named) = find_named_tier(&tiers, &mode) {
            let named = named.clone();
            return Some(QoderTierResolution {
                reason: format!("forced:{}", named.name),
                tier: named,
                estimated_tokens,
            });
        }
        // Unknown tier name → fall through to auto rather than silently breaking requests.
    }

    // auto: keep the upstream default (current behaviour) while the prompt fits in it.
    let current_max = parse_tier_token_count(
        model_config.and_then(|c| c.get("max_input_tokens").or_else(|| c.get("maxInputTokens"))),
    );
    let current_limit = if current_max != 0 { current_max } else { default_tier.token_count };
    if need <= current_limit {
        return None;
    }

    let fits = tiers
        .iter()
        .find(|t| t.token_count >= need && t.token_count > current_limit)
        .cloned();
    let tier = fits.clone().unwrap_or_else(|| largest.clone());
    if tier.token_count <= current_limit {
        return None; // nothing bigger to escalate to
    }
    Some(QoderTierResolution {
        reason: if fits.is_some() { "auto:fits" } else { "auto:largest" }.to_string(),
        tier,
        estimated_tokens,
    })
}

/**
 * Write the chosen tier into a Qoder chat payload (mutates + returns it).
 * Mirrors the IDE: parameters.context_length, ideModelConfigOverride, model_config.
 */
pub fn apply_qoder_context_tier(payload: &mut JsonValue, tier: Option<&QoderContextTier>) {
    let Some(tier) = tier.filter(|t| t.token_count != 0) else {
        return;
    };
    let Some(obj) = payload.as_object_mut() else {
        return;
    };
    merge_into(obj, "parameters", [("context_length", tier.token_count)]);
    // chat_context.extra.ideModelConfigOverride.max_input_tokens
    let chat_context = obj
        .entry("chat_context".to_string())
        .or_insert_with(|| JsonValue::Object(Map::new()));
    if !chat_context.is_object() {
        *chat_context = JsonValue::Object(Map::new());
    }
    let extra = chat_context
        .as_object_mut()
        .expect("object")
        .entry("extra".to_string())
        .or_insert_with(|| JsonValue::Object(Map::new()));
    if !extra.is_object() {
        *extra = JsonValue::Object(Map::new());
    }
    let extra_obj = extra.as_object_mut().expect("object");
    let override_obj = extra_obj
        .entry("ideModelConfigOverride".to_string())
        .or_insert_with(|| JsonValue::Object(Map::new()));
    if !override_obj.is_object() {
        *override_obj = JsonValue::Object(Map::new());
    }
    override_obj
        .as_object_mut()
        .expect("object")
        .insert("max_input_tokens".to_string(), JsonValue::from(tier.token_count));
    if let Some(mc) = obj.get_mut("model_config") {
        if mc.is_object() {
            mc.as_object_mut()
                .expect("object")
                .insert("max_input_tokens".to_string(), JsonValue::from(tier.token_count));
        }
    }
}

/// `{...existing, key: value}` pada field object payload (spread asal).
fn merge_into(obj: &mut Map<String, JsonValue>, key: &str, pairs: [(&str, i64); 1]) {
    let entry = obj.entry(key.to_string()).or_insert_with(|| JsonValue::Object(Map::new()));
    if !entry.is_object() {
        *entry = JsonValue::Object(Map::new());
    }
    let entry_obj = entry.as_object_mut().expect("object");
    for (k, v) in pairs {
        entry_obj.insert(k.to_string(), JsonValue::from(v));
    }
}

pub fn module_name() -> &'static str {
    "open-sse/shared/qoder/contextTier.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config() -> JsonValue {
        json!({
            "max_input_tokens": 180000,
            "context_config": [
                {"name": "200K", "token_count": 200000},
                {"name": "400K", "token_count": 400000, "is_default": true},
                {"name": "1M", "token_count": 1000000},
            ]
        })
    }

    #[test]
    fn parse_counts() {
        assert_eq!(parse_tier_token_count(Some(&json!("200K"))), 200_000);
        assert_eq!(parse_tier_token_count(Some(&json!("1M"))), 1_000_000);
        assert_eq!(parse_tier_token_count(Some(&json!("204800"))), 204_800);
        assert_eq!(parse_tier_token_count(Some(&json!(204800))), 204_800);
        assert_eq!(parse_tier_token_count(Some(&json!("1.5M"))), 1_500_000);
        assert_eq!(parse_tier_token_count(Some(&json!(" 200 k "))), 200_000);
        assert_eq!(parse_tier_token_count(Some(&json!("abc"))), 0);
        assert_eq!(parse_tier_token_count(Some(&json!(-5))), 0);
        assert_eq!(parse_tier_token_count(Some(&json!(null))), 0);
        assert_eq!(parse_tier_token_count(None), 0);
    }

    #[test]
    fn tiers_sorted_deduped_default() {
        let tiers = get_qoder_context_tiers(Some(&config()));
        assert_eq!(tiers.len(), 3);
        assert_eq!(tiers[0].name, "200K");
        assert!(tiers[1].is_default);
        assert_eq!(tiers[2].token_count, 1_000_000);
        assert!(get_qoder_context_tiers(None).is_empty());
        assert!(get_qoder_context_tiers(Some(&json!({}))).is_empty());
    }

    #[test]
    fn resolve_forced_and_auto() {
        let cfg = config();
        let small = json!({"system": "hi", "messages": [], "tools": []});
        // auto + fits default -> None
        assert!(resolve_qoder_context_tier(Some(&cfg), Some(&small), None).is_none());
        // forced modes
        let r = resolve_qoder_context_tier(Some(&cfg), Some(&small), Some(&QoderTierOptions {
            preference: Some("max".into()), headroom: None,
        })).expect("max");
        assert_eq!(r.tier.name, "1M");
        assert_eq!(r.reason, "forced:max");
        let r = resolve_qoder_context_tier(Some(&cfg), Some(&small), Some(&QoderTierOptions {
            preference: Some("default".into()), headroom: None,
        })).expect("default");
        assert_eq!(r.tier.name, "400K");
        let r = resolve_qoder_context_tier(Some(&cfg), Some(&small), Some(&QoderTierOptions {
            preference: Some("1m".into()), headroom: None,
        })).expect("named");
        assert_eq!(r.reason, "forced:1M");
        // unknown name -> auto (fits -> None)
        assert!(resolve_qoder_context_tier(Some(&cfg), Some(&small), Some(&QoderTierOptions {
            preference: Some("bogus".into()), headroom: None,
        })).is_none());
    }

    #[test]
    fn resolve_auto_escalates_when_huge() {
        let cfg = config();
        // need harus melewati tier terbesar (1M) agar reason auto:largest:
        // need = est*1.15 > 1_000_000 -> est > 869_565 -> chars/4 > ~870k -> 4M char.
        let huge = json!({"messages": [{"content": "x".repeat(4_000_000)}]});
        let r = resolve_qoder_context_tier(Some(&cfg), Some(&huge), None).expect("escalate");
        assert_eq!(r.tier.token_count, 1_000_000);
        assert_eq!(r.reason, "auto:largest");
        assert!(r.estimated_tokens > 869_565);
    }

    #[test]
    fn resolve_auto_fits_picks_smallest_above_need() {
        let cfg = config();
        // est ~600k (2.4M char /4), need ~690k: currentLimit=max_input 180k,
        // tier pertama >= need dan > 180k adalah 1M? Tidak — 400K < 690K, jadi 1M fits.
        let big = json!({"messages": [{"content": "x".repeat(2_400_000)}]});
        let r = resolve_qoder_context_tier(Some(&cfg), Some(&big), None).expect("fits");
        assert_eq!(r.tier.token_count, 1_000_000);
        assert_eq!(r.reason, "auto:fits");
    }

    #[test]
    fn estimate_cjk_weights() {
        // 4 CJK char = 4 token (bukan 1); ASCII 4 char = ~1 token + wrapper JSON.
        let cjk_only_text = "中".repeat(4);
        let prompt = json!({"system": cjk_only_text, "messages": [], "tools": []});
        let est = estimate_qoder_prompt_tokens(Some(&prompt));
        // Wrapper: {"system":"....","messages":[],"tools":[]} — 44 + 4 code units,
        // 4 CJK + 44 non-CJK/4 = 4 + 11 = 15 -> ceil 15. (est aktual 14 bila
        // wrapper 40 char; yang penting CJK terhitung ~1/token, bukan 1/4.)
        assert!(est >= 4 + 10, "est={est}");
        assert_eq!(estimate_qoder_prompt_tokens(None), estimate_qoder_prompt_tokens(Some(&json!({}))));
    }

    #[test]
    fn apply_writes_three_places() {
        let tier = QoderContextTier { name: "1M".into(), token_count: 1_000_000, is_default: false };
        let mut payload = json!({"model_config": {"key": "qmodel", "max_input_tokens": 180000}});
        apply_qoder_context_tier(&mut payload, Some(&tier));
        assert_eq!(payload["parameters"]["context_length"], 1_000_000);
        assert_eq!(payload["chat_context"]["extra"]["ideModelConfigOverride"]["max_input_tokens"], 1_000_000);
        assert_eq!(payload["model_config"]["max_input_tokens"], 1_000_000);
        assert_eq!(payload["model_config"]["key"], "qmodel");
        // tier kosong / None: no-op.
        let mut p2 = json!({});
        apply_qoder_context_tier(&mut p2, None);
        assert_eq!(p2, json!({}));
    }
}
