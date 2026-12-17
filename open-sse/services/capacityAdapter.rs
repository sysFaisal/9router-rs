//! ponytail: port dari 9router `open-sse/services/capacityAdapter.js`

use crate::open_sse_services_model::resolve_provider_alias;
use crate::providers_capabilities::get_capabilities_for_model;
use serde_json::Value;

const CAPABILITY_KEYS: &[&str] = &["vision", "pdf", "audioInput", "videoInput"];
const HARD_CAPS: &[&str] = CAPABILITY_KEYS;
pub const DEFAULT_FALLBACK_MODEL: &str = "oc/mimo-v2.6-flash-free";

fn upgrade_legacy_model(m: &str) -> &str {
    if m == "oc/mimo-v2.5-free" {
        DEFAULT_FALLBACK_MODEL
    } else {
        m
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CapacityCapEntry {
    pub enabled: bool,
    pub round_robin: bool,
    pub models: Vec<String>,
}

fn normalize_cap_entry(entry: Option<&Value>) -> CapacityCapEntry {
    match entry {
        Some(v) if v.is_array() => {
            let models = v
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|e| {
                    let raw = e
                        .get("model")
                        .and_then(|m| m.as_str())
                        .map(str::to_string)
                        .or_else(|| e.as_str().map(str::to_string));
                    raw.map(|s| upgrade_legacy_model(&s).to_string())
                })
                .filter(|s| !s.is_empty())
                .collect();
            CapacityCapEntry { enabled: true, round_robin: false, models }
        }
        Some(v) if v.is_object() => {
            let enabled = v.get("enabled").map(|e| e.as_bool().unwrap_or(true)).unwrap_or(true);
            // JS: enabled !== false → only explicit false disables; non-bool truthy counts enabled.
            let enabled = if v.get("enabled") == Some(&Value::Bool(false)) { false } else { enabled };
            let round_robin = v.get("roundRobin").map(|r| !r.is_null() && r.as_bool() != Some(false) && !(r.as_str().map(|s| s.is_empty()).unwrap_or(false))).unwrap_or(false);
            let models = match v.get("models").and_then(|m| m.as_array()) {
                Some(arr) => arr
                    .iter()
                    .filter_map(|m| m.as_str().map(str::to_string))
                    .map(|s| upgrade_legacy_model(&s).to_string())
                    .filter(|s| !s.is_empty())
                    .collect(),
                None => Vec::new(),
            };
            CapacityCapEntry { enabled, round_robin, models }
        }
        _ => CapacityCapEntry { enabled: false, round_robin: false, models: Vec::new() },
    }
}

/// Resolve one capability's full config.
pub fn get_capacity_adapter_config(cap: &str, settings: Option<&Value>) -> CapacityCapEntry {
    let entry_value = settings
        .and_then(|s| s.get("capacityAdapter"))
        .and_then(|c| c.get(cap));
    let entry = normalize_cap_entry(entry_value);
    if entry.enabled && entry.models.is_empty() {
        return CapacityCapEntry {
            enabled: entry.enabled,
            round_robin: entry.round_robin,
            models: vec![DEFAULT_FALLBACK_MODEL.to_string()],
        };
    }
    entry
}

/// Flatten enabled models across all capability pools, priority order, deduped.
pub fn get_capacity_adapter_models(settings: Option<&Value>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut models = Vec::new();
    for cap in CAPABILITY_KEYS {
        let entry = get_capacity_adapter_config(cap, settings);
        if !entry.enabled {
            continue;
        }
        for m in entry.models {
            if seen.insert(m.clone()) {
                models.push(m);
            }
        }
    }
    models
}

/// Strategy for a capability: "round-robin" when enabled+roundRobin, else "fallback".
pub fn get_capacity_adapter_strategy(cap: &str, settings: Option<&Value>) -> &'static str {
    let entry = get_capacity_adapter_config(cap, settings);
    if entry.enabled && entry.round_robin {
        "round-robin"
    } else {
        "fallback"
    }
}

/// Strategy from request's required capabilities.
pub fn get_active_adapter_strategy(
    required_capabilities: Option<&[String]>,
    settings: Option<&Value>,
) -> &'static str {
    let Some(required) = required_capabilities else { return "fallback" };
    for cap in required.iter().filter(|c| HARD_CAPS.contains(&c.as_str())) {
        let entry = get_capacity_adapter_config(cap, settings);
        if !entry.enabled || entry.models.is_empty() {
            continue;
        }
        return get_capacity_adapter_strategy(cap, settings);
    }
    "fallback"
}

fn cap_bool(caps: &crate::providers_capabilities::Capabilities, cap: &str) -> bool {
    match cap {
        "vision" => caps.vision,
        "pdf" => caps.pdf,
        "audioInput" => caps.audio_input,
        "videoInput" => caps.video_input,
        _ => false,
    }
}

fn model_satisfies(model_str: &str, required_hard: &[String]) -> bool {
    let slash = model_str.find('/');
    let (provider, model) = if let Some(idx) = slash.filter(|i| *i > 0) {
        (
            resolve_provider_alias(&model_str[..idx]),
            model_str[idx + 1..].to_string(),
        )
    } else {
        (String::new(), model_str.to_string())
    };
    let provider_ref = if provider.is_empty() { None } else { Some(provider.as_str()) };
    let caps = get_capabilities_for_model(provider_ref, &model);
    required_hard.iter().all(|c| cap_bool(&caps, c))
}

/// Prepend capacity-adapter models when NONE of originals can satisfy.
pub fn augment_models_with_capacity_adapter(
    models: &[String],
    required_capabilities: Option<&[String]>,
    settings: Option<&Value>,
) -> Vec<String> {
    let required = required_capabilities.unwrap_or(&[]);
    let hard: Vec<String> = required
        .iter()
        .filter(|c| HARD_CAPS.contains(&c.as_str()))
        .cloned()
        .collect();
    if hard.is_empty() || models.is_empty() {
        return models.to_vec();
    }
    if models.iter().any(|m| model_satisfies(m, &hard)) {
        return models.to_vec();
    }
    let pool: Vec<String> = get_capacity_adapter_models(settings)
        .into_iter()
        .filter(|m| !models.contains(m) && model_satisfies(m, &hard))
        .collect();
    if pool.is_empty() {
        return models.to_vec();
    }
    let mut out = pool;
    out.extend_from_slice(models);
    out
}

const CHARS_PER_TOKEN: f64 = 4.0;
const HEAD_KEEP: usize = 6;

fn block_length(content: Option<&Value>) -> usize {
    match content {
        Some(Value::String(s)) => s.len(),
        Some(Value::Array(arr)) => arr
            .iter()
            .map(|b| match b.get("text").and_then(|v| v.as_str()) {
                Some(t) => t.len(),
                None => 50,
            })
            .sum(),
        _ => 0,
    }
}

fn content_of(m: &Value) -> Option<&Value> {
    m.get("content").or_else(|| m.get("parts"))
}

/// Trim history to fit context window by dropping MIDDLE.
pub fn strip_history_for_context(body: &Value, context_window: Option<f64>) -> Value {
    let key = if body.get("messages").map(|v| v.is_array()).unwrap_or(false) {
        "messages"
    } else if body.get("input").map(|v| v.is_array()).unwrap_or(false) {
        "input"
    } else if body.get("contents").map(|v| v.is_array()).unwrap_or(false) {
        "contents"
    } else {
        return body.clone();
    };
    let Some(arr) = body.get(key).and_then(|v| v.as_array()) else {
        return body.clone();
    };
    if arr.is_empty() {
        return body.clone();
    }
    let is_system = |r: &Value| {
        matches!(r.get("role").and_then(|v| v.as_str()), Some("system") | Some("developer"))
    };
    let system_msgs: Vec<Value> = arr.iter().filter(|m| is_system(m)).cloned().collect();
    let rest: Vec<Value> = arr.iter().filter(|m| !is_system(m)).cloned().collect();
    if rest.is_empty() {
        return body.clone();
    }
    let is_assistant = |r: &Value| {
        matches!(r.get("role").and_then(|v| v.as_str()), Some("assistant") | Some("model"))
    };
    let mut i = rest.len() as i64 - 1;
    while i >= 0 && !is_assistant(&rest[i as usize]) {
        i -= 1;
    }
    // Tidak ada pesan assistant (mis. request pertama): tidak ada histori yang
    // bisa dipangkas — sama dengan `rest.slice(0, i+1)` kosong di upstream.
    if i < 0 {
        return body.clone();
    }
    let tail_start = (i + 1) as usize;
    let tail: Vec<Value> = rest[tail_start..].to_vec();
    let older: Vec<Value> = rest[..=i as usize].to_vec();
    if older.is_empty() {
        return body.clone();
    }
    let budget_chars = context_window
        .filter(|w| *w > 0.0)
        .unwrap_or(200000.0)
        * 0.8
        * CHARS_PER_TOKEN;
    let mut head: Vec<Value> = older.iter().take(HEAD_KEEP).cloned().collect();
    let mut total: usize = system_msgs
        .iter()
        .chain(head.iter())
        .chain(tail.iter())
        .map(|m| block_length(content_of(m)))
        .sum();
    while (total as f64) > budget_chars && !head.is_empty() {
        let dropped = head.pop().unwrap();
        total -= block_length(content_of(&dropped));
    }
    if head.len() == older.len() {
        return body.clone();
    }
    let mut new_arr = Vec::new();
    new_arr.extend(system_msgs);
    new_arr.extend(head);
    new_arr.extend(tail);
    let mut out = body.clone();
    if let Some(obj) = out.as_object_mut() {
        obj.insert(key.to_string(), Value::Array(new_arr));
    }
    out
}

/// Wrap handleSingleModel: returns stripped body for adapter models; passthrough otherwise.
/// JS closure -> Rust helper menerima body+model dan konteks adapter.
pub fn with_capacity_adapter_stripping_body(
    body: &Value,
    model_str: &str,
    adapter_models: &[String],
) -> Value {
    if adapter_models.is_empty() || !adapter_models.iter().any(|m| m == model_str) {
        return body.clone();
    }
    let slash = model_str.find('/');
    let (provider, model) = if let Some(idx) = slash.filter(|i| *i > 0) {
        (&model_str[..idx], &model_str[idx + 1..])
    } else {
        ("", model_str)
    };
    let provider_ref = if provider.is_empty() { None } else { Some(provider) };
    let caps = get_capabilities_for_model(provider_ref, model);
    let context_window = if caps.context_window > 0 {
        Some(caps.context_window as f64)
    } else {
        None
    };
    strip_history_for_context(body, context_window)
}

pub fn module_name() -> &'static str {
    "open-sse/services/capacityAdapter.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn config_and_models() {
        let settings = json!({"capacityAdapter": {"vision": {"enabled": true, "roundRobin": true, "models": ["oc/mimo-v2.6-flash-free"]}}});
        let entry = get_capacity_adapter_config("vision", Some(&settings));
        assert!(entry.enabled);
        assert!(entry.round_robin);
        assert_eq!(entry.models, vec!["oc/mimo-v2.6-flash-free"]);
        assert_eq!(get_capacity_adapter_strategy("vision", Some(&settings)), "round-robin");
        assert_eq!(
            get_active_adapter_strategy(Some(&["vision".to_string()]), Some(&settings)),
            "round-robin"
        );
        // enabled without models -> default fallback
        let s2 = json!({"capacityAdapter": {"pdf": {"enabled": true}}});
        assert_eq!(get_capacity_adapter_config("pdf", Some(&s2)).models, vec![DEFAULT_FALLBACK_MODEL]);
        // legacy array + legacy model upgrade
        let s3 = json!({"capacityAdapter": {"vision": [{"model": "oc/mimo-v2.5-free"}]}});
        assert_eq!(get_capacity_adapter_config("vision", Some(&s3)).models, vec![DEFAULT_FALLBACK_MODEL]);
    }

    #[test]
    fn strip_first_message_without_assistant_does_not_panic() {
        // Regresi: request pertama (satu pesan user, tanpa assistant) dulu panic
        // di `rest[..=i as usize]` dengan i = -1.
        let body = json!({"messages": [{"role":"user","content":"hi"}]});
        let out = strip_history_for_context(&body, Some(200000.0));
        assert_eq!(out, body);
        // system + user saja juga tidak panic
        let body2 = json!({"messages": [{"role":"system","content":"sys"},{"role":"user","content":"hi"}]});
        assert_eq!(strip_history_for_context(&body2, Some(200000.0)), body2);
    }

    #[test]
    fn strip_middle() {
        let mut msgs = vec![json!({"role":"system","content":"sys"})];
        for i in 0..10 {
            msgs.push(json!({"role":"user","content": format!("{i}")}));
            msgs.push(json!({"role":"assistant","content":"a"}));
        }
        msgs.push(json!({"role":"user","content":"current"}));
        let body = json!({"messages": msgs});
        let stripped = strip_history_for_context(&body, Some(1.0));
        let arr = stripped.get("messages").and_then(|v| v.as_array()).unwrap();
        assert_eq!(arr.last().unwrap().get("content").and_then(|v| v.as_str()), Some("current"));
        assert_eq!(arr.first().unwrap().get("role").and_then(|v| v.as_str()), Some("system"));
    }
}
