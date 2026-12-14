//! ponytail: port dari 9router `open-sse/services/systemoneRouter.js`

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub const DEFAULT_SYSTEMONE_ROUTER_MODEL: &str = "oc/jev-1.13-free";
pub const DEFAULT_SYSTEMONE_TIMEOUT_MS: u64 = 8000;
pub const MAX_STATE_CHARS: usize = 2000;
pub const MAX_STICKY_SESSIONS: usize = 5000;
pub const STICKY_SESSION_TTL_MS: u64 = 2 * 60 * 60 * 1000; // 2 hours

#[derive(Debug, Clone)]
struct StickyEntry {
    model: String,
    last_used: u64,
}

static COMBO_SESSION_MODEL_STORE: Mutex<Option<HashMap<String, StickyEntry>>> = Mutex::new(None);

fn store() -> std::sync::MutexGuard<'static, Option<HashMap<String, StickyEntry>>> {
    COMBO_SESSION_MODEL_STORE.lock().unwrap()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Extract prompt text from request body for System One classification.
/// Takes last user turn (or prompt) and truncates. `max_chars` None uses default 2000.
pub fn extract_prompt_state(body: Option<&Value>, max_chars: Option<usize>) -> String {
    let max_chars = max_chars.unwrap_or(MAX_STATE_CHARS);
    let Some(body) = body else { return String::new() };
    if !body.is_object() {
        return String::new();
    }

    let messages = if let Some(m) = body.get("messages").and_then(|v| v.as_array()) {
        Some(m.clone())
    } else if let Some(m) = body.get("input").and_then(|v| v.as_array()) {
        Some(m.clone())
    } else {
        None
    };

    if let Some(messages) = messages {
        if !messages.is_empty() {
            for msg in messages.iter().rev() {
                let role = msg.get("role").and_then(|v| v.as_str());
                let typ = msg.get("type").and_then(|v| v.as_str());
                let content = msg.get("content");
                if role == Some("user")
                    || typ == Some("message")
                    || (role.is_none() && content.is_some())
                {
                    let text = extract_text_from_content(
                        content.or_else(|| msg.get("text")),
                    );
                    if !text.trim().is_empty() {
                        return text.trim().chars().take(max_chars).collect();
                    }
                }
            }
            let last_msg = messages.last().unwrap();
            let text = extract_text_from_content(
                last_msg.get("content").or_else(|| last_msg.get("text")),
            );
            if !text.is_empty() {
                return text.trim().chars().take(max_chars).collect();
            }
        }
    }

    if let Some(prompt) = body.get("prompt").and_then(|v| v.as_str()) {
        if !prompt.trim().is_empty() {
            return prompt.trim().chars().take(max_chars).collect();
        }
    }
    if let Some(input) = body.get("input").and_then(|v| v.as_str()) {
        if !input.trim().is_empty() {
            return input.trim().chars().take(max_chars).collect();
        }
    }

    String::new()
}

fn extract_text_from_content(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|part| match part {
                Value::String(s) => Some(s.clone()),
                _ => {
                    if part.get("type").and_then(|v| v.as_str()) == Some("text") {
                        part.get("text").and_then(|v| v.as_str()).map(str::to_string)
                    } else {
                        None
                    }
                }
            })
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

/// Build choice criteria dictionary: keys are model names, values null.
pub fn build_choice_criteria(models: Option<&[String]>) -> Value {
    let mut criteria = serde_json::Map::new();
    let Some(models) = models else { return Value::Object(criteria) };
    for m in models {
        let trimmed = m.trim();
        if !trimmed.is_empty() {
            criteria.insert(trimmed.to_string(), Value::Null);
        }
    }
    Value::Object(criteria)
}

/// Parsed System One route answer.
#[derive(Debug, Clone, PartialEq)]
pub struct SystemOneRouteAnswer {
    pub choice: String,
    pub confidence: Option<f64>,
    pub probabilities: Option<HashMap<String, f64>>,
}

/// Parse a System One route response JSON.
pub fn parse_system_one_route_answer(json: Option<&Value>) -> Option<SystemOneRouteAnswer> {
    let json = json?;
    if !json.is_object() {
        return None;
    }
    let route = json.get("answers")?.get("route")?;
    if !route.is_object() {
        return None;
    }
    let raw_choice = route
        .get("choice")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if raw_choice.is_empty() {
        return None;
    }
    let confidence = route
        .get("confidence")
        .and_then(|v| v.as_f64())
        .filter(|n| n.is_finite());
    let mut probabilities = None;
    if let Some(probs) = route.get("probabilities") {
        if probs.is_object() {
            let mut map = HashMap::new();
            if let Some(obj) = probs.as_object() {
                for (k, v) in obj {
                    let num = v.as_f64().or_else(|| {
                        v.as_str().and_then(|s| s.parse::<f64>().ok())
                    });
                    if let Some(n) = num {
                        if n.is_finite() {
                            map.insert(k.clone(), n);
                        }
                    }
                }
            }
            probabilities = Some(map);
        }
    }
    Some(SystemOneRouteAnswer {
        choice: raw_choice.to_string(),
        confidence,
        probabilities,
    })
}

/// Order combo models based on System One choice result.
pub fn order_models_by_choice(
    models: Option<&[String]>,
    choice_result: Option<&SystemOneRouteAnswer>,
) -> Vec<String> {
    let Some(models) = models else { return Vec::new() };
    if models.len() <= 1 {
        return models.to_vec();
    }
    let Some(choice_result) = choice_result else {
        return models.to_vec();
    };
    if choice_result.choice.is_empty() || !models.contains(&choice_result.choice) {
        return models.to_vec();
    }
    let choice = choice_result.choice.clone();
    let mut others: Vec<String> = models.iter().filter(|m| *m != &choice).cloned().collect();
    if let Some(probabilities) = &choice_result.probabilities {
        others.sort_by(|a, b| {
            let pa = probabilities.get(a).copied().unwrap_or(0.0);
            let pb = probabilities.get(b).copied().unwrap_or(0.0);
            // JS sort comparator returns pB - pA (descending). Stable: Rust sort_by is stable.
            pb.partial_cmp(&pa).unwrap_or(std::cmp::Ordering::Equal)
        });
    }
    let mut out = vec![choice];
    out.extend(others);
    out
}

/// Check if a session already has a sticky model assigned for this combo.
pub fn get_sticky_combo_model(
    combo_name: Option<&str>,
    session_id: Option<&str>,
    models: Option<&[String]>,
) -> Option<String> {
    let combo_name = combo_name?;
    let session_id = session_id?;
    if combo_name.is_empty() || session_id.is_empty() {
        return None;
    }
    let models = models?;
    let key = format!("{combo_name}:{session_id}");
    let now = now_ms();
    let mut guard = store();
    let map = guard.get_or_insert_with(HashMap::new);
    let model = {
        let Some(entry) = map.get(&key) else { return None };
        if now.saturating_sub(entry.last_used) > STICKY_SESSION_TTL_MS {
            map.remove(&key);
            return None;
        }
        if !models.contains(&entry.model) {
            map.remove(&key);
            return None;
        }
        entry.model.clone()
    };
    if let Some(entry) = map.get_mut(&key) {
        entry.last_used = now;
    }
    Some(model)
}

/// Record sticky model for this session.
pub fn set_sticky_combo_model(combo_name: Option<&str>, session_id: Option<&str>, model: Option<&str>) {
    let (Some(combo_name), Some(session_id), Some(model)) = (combo_name, session_id, model) else {
        return;
    };
    if combo_name.is_empty() || session_id.is_empty() || model.is_empty() {
        return;
    }
    prune_sticky_combo_sessions();
    let key = format!("{combo_name}:{session_id}");
    let mut guard = store();
    guard
        .get_or_insert_with(HashMap::new)
        .insert(key, StickyEntry { model: model.to_string(), last_used: now_ms() });
}

/// Clear a sticky session mapping.
pub fn clear_sticky_combo_session(combo_name: Option<&str>, session_id: Option<&str>) {
    let mut guard = store();
    let Some(map) = guard.as_mut() else { return };
    match combo_name {
        None => map.clear(),
        Some(name) if name.is_empty() => map.clear(),
        Some(name) => {
            if let Some(sid) = session_id {
                if !sid.is_empty() {
                    map.remove(&format!("{name}:{sid}"));
                    return;
                }
            }
            let prefix = format!("{name}:");
            map.retain(|k, _| !k.starts_with(&prefix));
        }
    }
}

/// Prune old or excess sticky sessions.
pub fn prune_sticky_combo_sessions() {
    let mut guard = store();
    let Some(map) = guard.as_mut() else { return };
    if map.len() < MAX_STICKY_SESSIONS {
        return;
    }
    let now = now_ms();
    map.retain(|_, v| now.saturating_sub(v.last_used) <= STICKY_SESSION_TTL_MS);
    if map.len() >= MAX_STICKY_SESSIONS {
        let mut entries: Vec<(String, u64)> =
            map.iter().map(|(k, v)| (k.clone(), v.last_used)).collect();
        entries.sort_by_key(|(_, last_used)| *last_used);
        let to_drop = entries.len() / 4;
        for (k, _) in entries.into_iter().take(to_drop) {
            map.remove(&k);
        }
    }
}

/// Reset sticky store (for testing).
pub fn reset_sticky_combo_store() {
    let mut guard = store();
    if let Some(map) = guard.as_mut() {
        map.clear();
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/systemoneRouter.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_prompt_user_turn() {
        let body = json!({
            "messages": [
                {"role":"system","content":"sys"},
                {"role":"user","content":[{"type":"text","text":"hello"},{"type":"image_url","image_url":{}}]}
            ]
        });
        assert_eq!(extract_prompt_state(Some(&body), None), "hello");
        let body2 = json!({"input": "  plain prompt  "});
        assert_eq!(extract_prompt_state(Some(&body2), None), "plain prompt");
    }

    #[test]
    fn parse_and_order() {
        let models = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        let parsed = parse_system_one_route_answer(Some(&json!({
            "answers": {"route": {"choice": "b", "confidence": 0.9, "probabilities": {"a": 0.2, "c": 0.8}}}
        })))
        .unwrap();
        assert_eq!(parsed.choice, "b");
        assert_eq!(order_models_by_choice(Some(&models), Some(&parsed)), vec!["b", "c", "a"]);
        assert!(parse_system_one_route_answer(Some(&json!({}))).is_none());
        let criteria = build_choice_criteria(Some(&models));
        assert_eq!(criteria.get("a"), Some(&Value::Null));
    }

    #[test]
    fn sticky_lifecycle() {
        reset_sticky_combo_store();
        let models = vec!["m1".to_string(), "m2".to_string()];
        set_sticky_combo_model(Some("combo"), Some("sess"), Some("m2"));
        assert_eq!(
            get_sticky_combo_model(Some("combo"), Some("sess"), Some(&models)).as_deref(),
            Some("m2")
        );
        clear_sticky_combo_session(Some("combo"), Some("sess"));
        assert_eq!(get_sticky_combo_model(Some("combo"), Some("sess"), Some(&models)), None);
    }
}
