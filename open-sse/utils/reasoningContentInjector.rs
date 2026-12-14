//! Port dari 9router `open-sse/utils/reasoningContentInjector.js` (76 baris).
//!
//! `injectReasoningContent({ provider, model, body })` — port 1:1:
//! provider rule (`transport.reasoningInject` dari registry) menang atas
//! model rule (`kimi-*` → toolCalls, `deepseek` → all), lalu alias
//! DeepSeek V4 Pro, lalu injeksi `reasoning_content: " "` pada assistant
//! message yang belum punya reasoning_content non-string-kosong.
//!
//! Di asal fungsi mengembalikan body baru (`{ ...body, messages }`);
//! di sini body diteruskan dengan `&JsonValue` dan dikloning di dalam
//! (pola sama seperti `default.rs::inject_reasoning_content`).

#![allow(dead_code)]

use serde_json::{Map, Value as JsonValue};

const PLACEHOLDER: &str = " ";

struct ModelRule {
    scope: &'static str,
}

fn provider_rule_for(provider: &str) -> Option<ModelRule> {
    let def = crate::registry::by_id(provider)?;
    let scope = def
        .transport()?
        .get("reasoningInject")?
        .get("scope")?
        .as_str()?;
    // Nilai registry selalu string statis; scope selain "toolCalls" jatuh
    // ke cabang `return true` di `shouldInject` asal (scope "all").
    Some(ModelRule {
        scope: if scope == "toolCalls" {
            "toolCalls"
        } else {
            "all"
        },
    })
}

fn model_rule_for(model: &str) -> Option<ModelRule> {
    // MODEL_RULES asal: `^kimi-` (i) → toolCalls; `deepseek` (i) → all.
    let lower = model.to_lowercase();
    if lower.starts_with("kimi-") {
        Some(ModelRule { scope: "toolCalls" })
    } else if lower.contains("deepseek") {
        Some(ModelRule { scope: "all" })
    } else {
        None
    }
}

const DEEPSEEK_V4_PRO: &str = "deepseek-v4-pro";

struct DeepSeekV4ProAlias {
    thinking_type: &'static str,
    reasoning_effort: Option<&'static str>,
}

fn deepseek_v4_pro_alias(model: &str) -> Option<DeepSeekV4ProAlias> {
    match model {
        "deepseek-v4-pro-max" => Some(DeepSeekV4ProAlias {
            thinking_type: "enabled",
            reasoning_effort: Some("max"),
        }),
        "deepseek-v4-pro-none" => Some(DeepSeekV4ProAlias {
            thinking_type: "disabled",
            reasoning_effort: None,
        }),
        _ => None,
    }
}

fn should_inject(message: &JsonValue, scope: &str) -> bool {
    if message.get("role").and_then(JsonValue::as_str) != Some("assistant") {
        return false;
    }
    match message.get("reasoning_content") {
        Some(JsonValue::String(rc)) if !rc.is_empty() => return false,
        _ => {}
    }
    if scope == "toolCalls" {
        return message
            .get("tool_calls")
            .and_then(JsonValue::as_array)
            .is_some_and(|a| !a.is_empty());
    }
    true
}

fn apply_rule(body: &JsonValue, rule: Option<&ModelRule>) -> JsonValue {
    let Some(rule) = rule else { return body.clone() };
    let Some(messages) = body.get("messages").and_then(JsonValue::as_array) else {
        return body.clone();
    };
    let next_messages: Vec<JsonValue> = messages
        .iter()
        .map(|m| {
            if should_inject(m, rule.scope) {
                let mut next = m.clone();
                if let Some(obj) = next.as_object_mut() {
                    obj.insert(
                        "reasoning_content".to_string(),
                        JsonValue::String(PLACEHOLDER.to_string()),
                    );
                }
                next
            } else {
                m.clone()
            }
        })
        .collect();
    let mut next = body.clone();
    if let Some(obj) = next.as_object_mut() {
        obj.insert("messages".to_string(), JsonValue::Array(next_messages));
    }
    next
}

fn apply_deepseek_v4_pro_alias(provider: &str, model: &str, body: &JsonValue) -> JsonValue {
    let Some(alias) = deepseek_v4_pro_alias(model) else {
        return body.clone();
    };
    if provider != "deepseek" || !body.is_object() {
        return body.clone();
    }
    let mut next = body.clone();
    if let Some(obj) = next.as_object_mut() {
        obj.insert("model".to_string(), JsonValue::String(DEEPSEEK_V4_PRO.to_string()));
        let mut extra_body = obj
            .get("extra_body")
            .cloned()
            .filter(|v| v.is_object())
            .unwrap_or_else(|| JsonValue::Object(Map::new()));
        if let Some(extra) = extra_body.as_object_mut() {
            let mut thinking = extra
                .get("thinking")
                .cloned()
                .filter(|v| v.is_object())
                .unwrap_or_else(|| JsonValue::Object(Map::new()));
            if let Some(t) = thinking.as_object_mut() {
                t.insert(
                    "type".to_string(),
                    JsonValue::String(alias.thinking_type.to_string()),
                );
            }
            extra.insert("thinking".to_string(), thinking);
        }
        obj.insert("extra_body".to_string(), extra_body);
        match alias.reasoning_effort {
            Some(effort) => {
                obj.insert(
                    "reasoning_effort".to_string(),
                    JsonValue::String(effort.to_string()),
                );
            }
            None => {
                obj.remove("reasoning_effort");
            }
        }
    }
    next
}

/// `injectReasoningContent({ provider, model, body })` — port 1:1.
pub fn inject_reasoning_content(provider: &str, model: &str, body: &JsonValue) -> JsonValue {
    let provider_rule = provider_rule_for(provider);
    let model_rule = model_rule_for(model);
    let rule = provider_rule.as_ref().or(model_rule.as_ref());
    let next_body = apply_deepseek_v4_pro_alias(provider, model, body);
    apply_rule(&next_body, rule)
}

pub fn module_name() -> &'static str {
    "open-sse/utils/reasoningContentInjector.js"
}
