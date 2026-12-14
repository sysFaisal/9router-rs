//! Port dari 9router `src/mitm/antigravityIdeVersion.js` (import-free, verbatim logic).

use std::collections::HashMap;

pub const ANTIGRAVITY_IDE_VERSION: &str = "2.33.0";
pub const ANTIGRAVITY_IDE_VERSION_OVERRIDE_ENABLED: bool = true;

const ANTIGRAVITY_UA_HUB_PREFIX: &str = "antigravity/hub/";
const ANTIGRAVITY_UA_BARE_PREFIX: &str = "antigravity/";
const ANTIGRAVITY_UA_PLATFORM_SUFFIX: &str = " darwin/arm64";

pub fn build_antigravity_user_agent(version: &str) -> String {
    format!("{ANTIGRAVITY_UA_HUB_PREFIX}{version}{ANTIGRAVITY_UA_PLATFORM_SUFFIX}")
}

fn should_rewrite_metadata(metadata: &serde_json::Value) -> bool {
    let Some(obj) = metadata.as_object() else { return false };
    if obj.get("ideName").and_then(|v| v.as_str()).unwrap_or("").eq_ignore_ascii_case("antigravity") {
        return true;
    }
    if obj.get("ideType").and_then(|v| v.as_str()).unwrap_or("").eq_ignore_ascii_case("antigravity") {
        return true;
    }
    obj.contains_key("ideVersion")
}

fn trailing_suffix<'a>(user_agent: &'a str, prefix: &str) -> &'a str {
    let rest = &user_agent[prefix.len()..];
    match rest.find(' ') {
        Some(i) => &rest[i..],
        None => "",
    }
}

pub fn rewrite_antigravity_user_agent(user_agent: &str, version: &str) -> String {
    if let Some(_rest) = user_agent.strip_prefix(ANTIGRAVITY_UA_HUB_PREFIX) {
        return format!(
            "{ANTIGRAVITY_UA_HUB_PREFIX}{version}{}",
            trailing_suffix(user_agent, ANTIGRAVITY_UA_HUB_PREFIX)
        );
    }
    if user_agent.starts_with(ANTIGRAVITY_UA_BARE_PREFIX) {
        return format!(
            "{ANTIGRAVITY_UA_BARE_PREFIX}{version}{}",
            trailing_suffix(user_agent, ANTIGRAVITY_UA_BARE_PREFIX)
        );
    }
    user_agent.to_string()
}

pub struct IdeVersionOverride {
    pub body_buffer: Vec<u8>,
    pub headers: HashMap<String, String>,
    pub applied: bool,
    pub version: &'static str,
}

pub fn apply_antigravity_ide_version_override(
    body_buffer: &[u8],
    headers: &HashMap<String, String>,
    request_url: &str,
) -> IdeVersionOverride {
    let is_generation = request_url.contains(":generateContent")
        || request_url.contains(":streamGenerateContent");
    if !ANTIGRAVITY_IDE_VERSION_OVERRIDE_ENABLED || !is_generation {
        return IdeVersionOverride {
            body_buffer: body_buffer.to_vec(),
            headers: headers.clone(),
            applied: false,
            version: ANTIGRAVITY_IDE_VERSION,
        };
    }

    let mut next_headers = headers.clone();
    let ua_key = next_headers
        .keys()
        .find(|k| k.eq_ignore_ascii_case("user-agent"))
        .cloned();
    let mut user_agent_changed = false;
    if let Some(key) = &ua_key {
        let cur = next_headers.get(key).cloned().unwrap_or_default();
        let next = rewrite_antigravity_user_agent(&cur, ANTIGRAVITY_IDE_VERSION);
        if next != cur {
            user_agent_changed = true;
            if let Some(v) = next_headers.get_mut(key) {
                *v = next;
            }
        }
    }

    match serde_json::from_slice::<serde_json::Value>(body_buffer) {
        Ok(mut parsed) => {
            let should = parsed
                .get("metadata")
                .map(should_rewrite_metadata)
                .unwrap_or(false);
            if !should {
                return IdeVersionOverride {
                    body_buffer: body_buffer.to_vec(),
                    headers: next_headers,
                    applied: user_agent_changed,
                    version: ANTIGRAVITY_IDE_VERSION,
                };
            }
            if let Some(obj) = parsed.get_mut("metadata").and_then(|m| m.as_object_mut()) {
                obj.insert(
                    "ideVersion".to_string(),
                    serde_json::Value::String(ANTIGRAVITY_IDE_VERSION.to_string()),
                );
            }
            IdeVersionOverride {
                body_buffer: serde_json::to_vec(&parsed).unwrap_or_else(|_| body_buffer.to_vec()),
                headers: next_headers,
                applied: true,
                version: ANTIGRAVITY_IDE_VERSION,
            }
        }
        Err(_) => IdeVersionOverride {
            body_buffer: body_buffer.to_vec(),
            headers: next_headers,
            applied: user_agent_changed,
            version: ANTIGRAVITY_IDE_VERSION,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrite_hub_keeps_suffix() {
        assert_eq!(
            rewrite_antigravity_user_agent("antigravity/hub/1.0.0 darwin/arm64 x", "2.33.0"),
            "antigravity/hub/2.33.0 darwin/arm64 x"
        );
    }

    #[test]
    fn rewrite_bare_no_hub() {
        assert_eq!(
            rewrite_antigravity_user_agent("antigravity/1.2 linux", "2.33.0"),
            "antigravity/2.33.0 linux"
        );
    }

    #[test]
    fn non_generation_untouched() {
        let h = HashMap::new();
        let out = apply_antigravity_ide_version_override(b"{}", &h, "https://x/models");
        assert!(!out.applied);
        assert_eq!(out.version, "2.33.0");
    }
}
