//! ponytail: port dari 9router `open-sse/services/provider.js`

use crate::open_sse_config_providers;
use crate::open_sse_translator::schema::ROLE;
use serde_json::Value;

// PROVIDERS asal (providers/index.js: buildTransport per registry entry).
// Di Rust dibaca dari `crate::registry` lewat accessor config/providers.rs:
// `provider_transport(id)` = transport hasil build; field `format`/`baseUrl`
// dibaca dari transport bila ada (bentuk registry statis sumber tunggal).
// OPENAI_COMPAT_BASE / ANTHROPIC_COMPAT_BASE: providers/shared.js asal,
// nilai sama persis (juga dipakai executors/base.rs).
pub const OPENAI_COMPAT_BASE: &str = "https://api.openai.com/v1";
pub const ANTHROPIC_COMPAT_BASE: &str = "https://api.anthropic.com/v1";

const OPENAI_COMPATIBLE_PREFIX: &str = "openai-compatible-";
const ANTHROPIC_COMPATIBLE_PREFIX: &str = "anthropic-compatible-";

fn is_open_ai_compatible(provider: &str) -> bool {
    provider.starts_with(OPENAI_COMPATIBLE_PREFIX)
}

fn is_anthropic_compatible(provider: &str) -> bool {
    provider.starts_with(ANTHROPIC_COMPATIBLE_PREFIX)
}

// Resolve the API type (chat vs responses) for an openai-compatible node.
// The stored apiType on the connection's providerSpecificData (kept in sync with
// the node on create/update) is authoritative. Falls back to the node ID
// substring for legacy nodes created before apiType was persisted — their IDs
// embed the type: openai-compatible-<chat|responses>-<uuid>.
pub fn resolve_open_ai_compatible_api_type(provider: &str, credentials: Option<&Value>) -> &'static str {
    let stored = credentials
        .and_then(|c| c.get("providerSpecificData"))
        .and_then(|d| d.get("apiType"))
        .and_then(|v| v.as_str());
    if stored == Some("chat") {
        return "chat";
    }
    if stored == Some("responses") {
        return "responses";
    }
    if provider.contains("responses") {
        "responses"
    } else {
        "chat"
    }
}

fn js_truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
    }
}

// Detect request format from body structure
pub fn detect_format(body: &Value) -> &'static str {
    // OpenAI Responses API: has input (array or string) instead of messages[]
    // The Responses API accepts both input as array and input as a plain string
    let input = body.get("input");
    if (input.map(|v| v.is_array()).unwrap_or(false)
        || input.map(|v| v.as_str().is_some()).unwrap_or(false))
        && body.get("messages").is_none()
    {
        return "openai-responses";
    }

    // Antigravity format: Gemini wrapped in body.request
    if body
        .get("request")
        .and_then(|r| r.get("contents"))
        .is_some()
        && body.get("userAgent").and_then(|v| v.as_str()) == Some("antigravity")
    {
        return "antigravity";
    }

    // Gemini format: has contents array
    if body.get("contents").map(|v| v.is_array()).unwrap_or(false) && body.get("contents").is_some() {
        return "gemini";
    }

    // OpenAI-specific indicators (check BEFORE Claude)
    // These fields are OpenAI-specific and never appear in Claude format
    if js_truthy(body.get("stream_options"))
        || js_truthy(body.get("response_format"))
        || body.get("logprobs").is_some()
        || body.get("top_logprobs").is_some()
        || body.get("n").is_some()
        || body.get("presence_penalty").is_some()
        || body.get("frequency_penalty").is_some()
        || js_truthy(body.get("logit_bias"))
        || js_truthy(body.get("user"))
    {
        return "openai";
    }

    // Claude format: messages with content as array of objects with type
    // Claude requires content to be array with specific structure
    if let Some(messages) = body.get("messages").and_then(|v| v.as_array()) {
        let first_msg = messages.first();
        if let Some(content) = first_msg.and_then(|m| m.get("content")).and_then(|v| v.as_array()) {
            let first_content = content.first();
            let model_has_slash = body
                .get("model")
                .and_then(|v| v.as_str())
                .map(|m| m.contains('/'))
                .unwrap_or(false);
            if first_content.and_then(|c| c.get("type")).and_then(|v| v.as_str()) == Some("text")
                && !model_has_slash
            {
                // Could be Claude or OpenAI multimodal
                // Check for Claude-specific fields
                if js_truthy(body.get("system")) || js_truthy(body.get("anthropic_version")) {
                    return "claude";
                }
                // Check if image format is Claude (source.type) vs OpenAI (image_url.url)
                let has_claude_image = content.iter().any(|c| {
                    c.get("type").and_then(|v| v.as_str()) == Some("image")
                        && c.get("source")
                            .and_then(|s| s.get("type"))
                            .and_then(|v| v.as_str())
                            == Some("base64")
                });
                let has_openai_image = content.iter().any(|c| {
                    c.get("type").and_then(|v| v.as_str()) == Some("image_url")
                        && c.get("image_url")
                            .and_then(|s| s.get("url"))
                            .map(|v| js_truthy(Some(v)))
                            .unwrap_or(false)
                });
                if has_claude_image {
                    return "claude";
                }
                if has_openai_image {
                    return "openai";
                }
                // If still unclear, check for tool format
                let has_claude_tool = content.iter().any(|c| {
                    matches!(
                        c.get("type").and_then(|v| v.as_str()),
                        Some("tool_use") | Some("tool_result")
                    )
                });
                if has_claude_tool {
                    return "claude";
                }
            }
        }

        // If content is string, it's likely OpenAI (Claude also supports this)
        // Check for other Claude-specific indicators
        if body.get("system").is_some() || js_truthy(body.get("anthropic_version")) {
            return "claude";
        }
    }

    // Default to OpenAI format
    "openai"
}

// Get provider config (internal — no external runtime consumer)
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderConfig {
    pub base_url: Option<String>,
    pub format: Option<String>,
}

fn get_provider_config(provider: &str, credentials: Option<&Value>) -> ProviderConfig {
    if is_open_ai_compatible(provider) {
        let api_type = resolve_open_ai_compatible_api_type(provider, credentials);
        return ProviderConfig {
            base_url: Some(OPENAI_COMPAT_BASE.to_string()),
            format: Some(
                if api_type == "responses" {
                    "openai-responses"
                } else {
                    "openai"
                }
                .to_string(),
            ),
        };
    }
    if is_anthropic_compatible(provider) {
        return ProviderConfig {
            base_url: Some(ANTHROPIC_COMPAT_BASE.to_string()),
            format: Some("claude".to_string()),
        };
    }
    let def = crate::registry::by_id(provider);
    if let Some(def) = def {
        return ProviderConfig {
            base_url: def.transport_base_url().map(str::to_string),
            format: def.transport_format().map(str::to_string),
        };
    }
    // PROVIDERS[provider] || PROVIDERS.openai
    let def = crate::registry::by_id("openai");
    match def {
        Some(def) => ProviderConfig {
            base_url: def.transport_base_url().map(str::to_string),
            format: def.transport_format().map(str::to_string),
        },
        None => ProviderConfig {
            base_url: None,
            format: None,
        },
    }
}

// Get target format for provider
pub fn get_target_format(provider: &str, credentials: Option<&Value>) -> String {
    if is_open_ai_compatible(provider) {
        return if resolve_open_ai_compatible_api_type(provider, credentials) == "responses" {
            "openai-responses".to_string()
        } else {
            "openai".to_string()
        };
    }
    if is_anthropic_compatible(provider) {
        return "claude".to_string();
    }
    let config = get_provider_config(provider, credentials);
    config.format.unwrap_or_else(|| "openai".to_string())
}

// Resolve which transport to use for a provider given the client sourceFormat.
// Multi-endpoint providers (transport.transports[]) pick the entry matching sourceFormat
// to avoid lossy translation; falls back to the default transport when no match.
fn registry_value_to_json(v: &crate::registry::Value) -> Value {
    match v {
        crate::registry::Value::Null => Value::Null,
        crate::registry::Value::Bool(b) => Value::Bool(*b),
        crate::registry::Value::Int(n) => Value::Number((*n).into()),
        crate::registry::Value::Float(f) => serde_json::Number::from_f64(*f)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        crate::registry::Value::Str(s) => Value::String(s.to_string()),
        crate::registry::Value::Arr(a) => {
            Value::Array(a.iter().map(registry_value_to_json).collect())
        }
        crate::registry::Value::Obj(o) => {
            let mut map = serde_json::Map::new();
            for (k, val) in o.iter() {
                map.insert(k.to_string(), registry_value_to_json(val));
            }
            Value::Object(map)
        }
    }
}

pub fn resolve_transport(provider: &str, source_format: &str) -> Option<Value> {
    let def = crate::registry::by_id(provider)?;
    let transports = def.get("transports").and_then(|v| v.as_arr())?;
    if transports.is_empty() {
        return None;
    }
    for t in transports {
        if t.get("format").and_then(|v| v.as_str()) == Some(source_format) {
            return Some(registry_value_to_json(t));
        }
    }
    None
}

// Check if last message is from user
pub fn is_last_message_from_user(body: &Value) -> bool {
    let messages = body
        .get("messages")
        .filter(|v| js_truthy(Some(v)))
        .or_else(|| body.get("contents"));
    let Some(messages) = messages.and_then(|v| v.as_array()) else {
        return true;
    };
    if messages.is_empty() {
        return true;
    }
    let last_msg = &messages[messages.len() - 1];
    last_msg.get("role").and_then(|v| v.as_str()) == Some("user")
}

// Check if request has thinking config
pub fn has_thinking_config(body: &Value) -> bool {
    js_truthy(body.get("reasoning_effort"))
        || body
            .get("thinking")
            .and_then(|t| t.get("type"))
            .and_then(|v| v.as_str())
            == Some("enabled")
}

// Normalize provider-native thinking config based on last message role.
// OpenAI tool results continue a user turn and must retain its thinking intent.
pub fn normalize_thinking_config(body: &mut Value) {
    let last_role = body
        .get("messages")
        .and_then(|v| v.as_array())
        .and_then(|ms| ms.last())
        .and_then(|m| m.get("role"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    if !is_last_message_from_user(body) && last_role.as_deref() != Some(ROLE::TOOL) {
        if let Some(obj) = body.as_object_mut() {
            obj.remove("thinking");
        }
    }
}

pub fn module_name() -> &'static str {
    "open-sse/services/provider.js"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn compat_api_type() {
        assert_eq!(
            resolve_open_ai_compatible_api_type("openai-compatible-responses-x", None),
            "responses"
        );
        assert_eq!(resolve_open_ai_compatible_api_type("openai-compatible-chat-x", None), "chat");
        let creds = json!({"providerSpecificData": {"apiType": "responses"}});
        assert_eq!(
            resolve_open_ai_compatible_api_type("openai-compatible-chat-x", Some(&creds)),
            "responses"
        );
        assert_eq!(get_target_format("anthropic-compatible-x", None), "claude");
        assert_eq!(get_target_format("openai-compatible-responses-x", None), "openai-responses");
    }

    #[test]
    fn detect_formats() {
        assert_eq!(detect_format(&json!({"input": "hi"})), "openai-responses");
        assert_eq!(detect_format(&json!({"contents": []})), "gemini");
        assert_eq!(detect_format(&json!({"messages": [], "stream_options": {}})), "openai");
        assert_eq!(
            detect_format(&json!({
                "messages": [{"role":"user","content":[{"type":"text","text":"hi"}]}],
                "system": "sys"
            })),
            "claude"
        );
        assert_eq!(detect_format(&json!({"messages": [{"role":"user","content":"hi"}]})), "openai");
    }

    #[test]
    fn thinking_and_last_user() {
        let mut body = json!({
            "messages": [
                {"role":"user","content":"hi"},
                {"role":"assistant","content":"ok"}
            ],
            "thinking": {"type":"enabled"}
        });
        assert!(!is_last_message_from_user(&body));
        assert!(has_thinking_config(&body));
        normalize_thinking_config(&mut body);
        assert!(body.get("thinking").is_none());

        let mut body2 = json!({
            "messages": [
                {"role":"user","content":"hi"},
                {"role":"tool","content":"result"}
            ],
            "thinking": {"type":"enabled"}
        });
        normalize_thinking_config(&mut body2);
        assert!(body2.get("thinking").is_some());
    }
}
