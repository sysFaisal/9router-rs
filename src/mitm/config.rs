//! Port dari 9router `src/mitm/config.js` (host, URL patterns, model synonyms/patterns, extract helpers).

use std::collections::HashMap;
use std::sync::OnceLock;

pub fn is_dev() -> bool {
    std::env::var("NODE_ENV").map(|v| v == "development").unwrap_or(false)
}

/// Resolve lsof absolute path — packaged apps / sudo secure_path may strip /usr/sbin from PATH.
pub fn lsof_bin() -> &'static str {
    static BIN: OnceLock<String> = OnceLock::new();
    BIN.get_or_init(|| {
        if cfg!(windows) {
            return String::new();
        }
        for p in ["/usr/sbin/lsof", "/usr/bin/lsof", "/sbin/lsof"] {
            let exists = std::fs::metadata(p)
                .map(|m| {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        m.permissions().mode() & 0o111 != 0
                    }
                    #[cfg(not(unix))]
                    {
                        true
                    }
                })
                .unwrap_or(false);
            if exists {
                return p.to_string();
            }
        }
        "lsof".to_string()
    })
}

pub const TARGET_HOSTS: &[&str] = &[
    "daily-cloudcode-pa.googleapis.com",
    "cloudcode-pa.googleapis.com",
    "api.individual.githubcopilot.com",
    "q.us-east-1.amazonaws.com",
    "codewhisperer.us-east-1.amazonaws.com",
    "runtime.us-east-1.kiro.dev",
    "api2.cursor.sh",
];

pub fn url_patterns(tool: &str) -> &'static [&'static str] {
    match tool {
        "antigravity" => &[":generateContent", ":streamGenerateContent"],
        "copilot" => &["/chat/completions", "/v1/messages", "/responses"],
        "kiro" => &["/generateAssistantResponse"],
        "cursor" => &["/BidiAppend", "/RunSSE", "/RunPoll", "/Run"],
        _ => &[],
    }
}

/// Kiro Runtime moved to `POST /` + `x-amz-target: ...GenerateAssistantResponse`.
pub fn is_chat_request(tool: &str, url: &str, headers: &HashMap<String, String>) -> bool {
    let url = url;
    if url_patterns(tool).iter().any(|p| url.contains(p)) {
        return true;
    }
    if tool == "kiro" {
        let target = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("x-amz-target"))
            .map(|(_, v)| v.as_str())
            .unwrap_or("");
        return target.contains("GenerateAssistantResponse");
    }
    false
}

pub fn model_synonyms(tool: &str, model: &str) -> Option<String> {
    if tool != "antigravity" {
        return None;
    }
    let map: &[(&str, &str)] = &[
        ("gemini-default", "gemini-3.8-flash-medium"),
        ("gemini-4-hydrogen", "gemini-4-hydrogen-high"),
        ("gemini-3.5-flash-high", "gemini-3.8-flash-high"),
        ("gemini-3.5-flash-medium", "gemini-3.8-flash-medium"),
        ("gemini-3.5-flash-low", "gemini-3.8-flash-low"),
        ("gemini-3.5-flash-extra-low", "gemini-3.8-flash-low"),
        ("gemini-3.8-flash", "gemini-3.8-flash-medium"),
        ("gemini-3.8-flash-high", "gemini-3.8-flash-high"),
        ("gemini-3.8-flash-medium", "gemini-3.8-flash-medium"),
        ("gemini-3.8-flash-low", "gemini-3.8-flash-low"),
        ("gemini-3.7-flash-high", "gemini-3.7-flash-high"),
        ("gemini-3.7-flash-medium", "gemini-3.7-flash-medium"),
        ("gemini-3.7-flash-low", "gemini-3.7-flash-low"),
        ("gemini-3.6-flash-high", "gemini-3.6-flash-high"),
        ("gemini-3.6-flash-medium", "gemini-3.6-flash-medium"),
        ("gemini-3.6-flash-low", "gemini-3.6-flash-low"),
        ("gemini-3.1-pro-high", "gemini-pro-agent"),
        ("gemini-3-pro-high", "gemini-pro-agent"),
        ("gemini-3-pro-low", "gemini-3.1-pro-low"),
        ("claude-sonnet-5-5-max", "claude-sonnet-5-5-max"),
        ("claude-sonnet-5-5-high", "claude-sonnet-5-5-high"),
        ("claude-sonnet-5-5-medium", "claude-sonnet-5-5-medium"),
        ("claude-sonnet-5-5-low", "claude-sonnet-5-5-low"),
        ("claude-sonnet-5-5", "claude-sonnet-5-5"),
        ("claude-sonnet-5.5", "claude-sonnet-5-5"),
        ("claude-sonnet-5.5-max", "claude-sonnet-5-5-max"),
        ("claude-sonnet-5.5-high", "claude-sonnet-5-5-high"),
        ("claude-sonnet-5.5-medium", "claude-sonnet-5-5-medium"),
        ("claude-sonnet-5.5-low", "claude-sonnet-5-5-low"),
        ("claude-sonnet-5-5-thinking", "claude-sonnet-5-5"),
        ("claude-sonnet-5.5-thinking", "claude-sonnet-5-5"),
        ("claude-opus-5-5-max", "claude-opus-5-5-max"),
        ("claude-opus-5-5-high", "claude-opus-5-5-high"),
        ("claude-opus-5-5-medium", "claude-opus-5-5-medium"),
        ("claude-opus-5-5-low", "claude-opus-5-5-low"),
        ("claude-opus-5-5", "claude-opus-5-5"),
        ("claude-opus-5.5", "claude-opus-5-5"),
        ("claude-opus-5.5-max", "claude-opus-5-5-max"),
        ("claude-opus-5.5-high", "claude-opus-5-5-high"),
        ("claude-opus-5.5-medium", "claude-opus-5-5-medium"),
        ("claude-opus-5.5-low", "claude-opus-5-5-low"),
        ("claude-opus-5-5-thinking", "claude-opus-5-5"),
        ("claude-opus-5.5-thinking", "claude-opus-5-5"),
        ("claude-sonnet-4.6", "claude-sonnet-4-6"),
        ("claude-opus-4.6", "claude-opus-4-6-thinking"),
        ("claude-opus-4.6-thinking", "claude-opus-4-6-thinking"),
    ];
    map.iter().find(|(k, _)| *k == model).map(|(_, v)| v.to_string())
}

pub struct ModelPattern {
    pub needle_groups: &'static [&'static [&'static str]],
    pub alias: &'static str,
}

/// Pattern fallback regex asal direpresentasikan sebagai kelompok substring
/// case-insensitive (regex asal: `flash.*low|low.*flash` dst.). Urutan persis asal.
pub fn model_patterns(tool: &str) -> &'static [ModelPattern] {
    if tool != "antigravity" {
        return &[];
    }
    static P: &[ModelPattern] = &[
        ModelPattern { needle_groups: &[&["flash", "low"], &["extra", "low", "flash"], &["low", "flash"]], alias: "gemini-3.8-flash-low" },
        ModelPattern { needle_groups: &[&["flash", "medium"], &["medium", "flash"]], alias: "gemini-3.8-flash-medium" },
        ModelPattern { needle_groups: &[&["flash", "agent"], &["agent", "flash"], &["flash"]], alias: "gemini-3.8-flash-high" },
        ModelPattern { needle_groups: &[&["pro", "low"], &["low", "pro"]], alias: "gemini-3.1-pro-low" },
        ModelPattern { needle_groups: &[&["gemini", "pro"], &["pro", "gemini"]], alias: "gemini-pro-agent" },
        ModelPattern { needle_groups: &[&["opus", "5-5", "max"], &["opus", "5.5", "max"]], alias: "claude-opus-5-5-max" },
        ModelPattern { needle_groups: &[&["opus", "5-5", "high"], &["opus", "5.5", "high"]], alias: "claude-opus-5-5-high" },
        ModelPattern { needle_groups: &[&["opus", "5-5", "medium"], &["opus", "5.5", "medium"]], alias: "claude-opus-5-5-medium" },
        ModelPattern { needle_groups: &[&["opus", "5-5", "low"], &["opus", "5.5", "low"]], alias: "claude-opus-5-5-low" },
        ModelPattern { needle_groups: &[&["sonnet", "5-5", "max"], &["sonnet", "5.5", "max"]], alias: "claude-sonnet-5-5-max" },
        ModelPattern { needle_groups: &[&["sonnet", "5-5", "high"], &["sonnet", "5.5", "high"]], alias: "claude-sonnet-5-5-high" },
        ModelPattern { needle_groups: &[&["sonnet", "5-5", "medium"], &["sonnet", "5.5", "medium"]], alias: "claude-sonnet-5-5-medium" },
        ModelPattern { needle_groups: &[&["sonnet", "5-5", "low"], &["sonnet", "5.5", "low"]], alias: "claude-sonnet-5-5-low" },
        ModelPattern { needle_groups: &[&["opus", "5-5"], &["opus", "5.5"]], alias: "claude-opus-5-5" },
        ModelPattern { needle_groups: &[&["sonnet", "5-5"], &["sonnet", "5.5"]], alias: "claude-sonnet-5-5" },
        ModelPattern { needle_groups: &[&["opus"]], alias: "claude-opus-4-6-thinking" },
        ModelPattern { needle_groups: &[&["sonnet"], &["claude"]], alias: "claude-sonnet-4-6" },
        ModelPattern { needle_groups: &[&["gpt", "oss"], &["oss"]], alias: "gpt-oss-120b-medium" },
    ];
    P
}

pub fn model_pattern_matches(lookup: &str, pattern: &ModelPattern) -> bool {
    let lower = lookup.to_ascii_lowercase();
    pattern.needle_groups.iter().any(|g| {
        // semua needle harus ada dan berurutan (padanan `a.*b`, kecuali grup 1 needle)
        let mut pos = 0usize;
        g.iter().all(|n| match lower[pos..].find(&n.to_ascii_lowercase()) {
            Some(i) => {
                pos += i + n.len();
                true
            }
            None => false,
        })
    })
}

/// Models never re-routed (antigravity tab-autocomplete: `/^tab[_-]/i`).
pub fn is_model_no_map(tool: &str, model: &str) -> bool {
    if tool != "antigravity" {
        return false;
    }
    let lower = model.to_ascii_lowercase();
    lower.starts_with("tab_") || lower.starts_with("tab-")
}

pub const LOG_BLACKLIST_URL_PARTS: &[&str] = &[
    "recordCodeAssistMetrics",
    "recordTrajectoryAnalytics",
    "fetchAdminControls",
    "listExperiments",
    "fetchUserInfo",
];

pub fn is_blacklisted_url(url: &str) -> bool {
    LOG_BLACKLIST_URL_PARTS.iter().any(|p| url.contains(p))
}

pub fn get_tool_for_host(host: &str) -> Option<&'static str> {
    let h = host.split(':').next().unwrap_or("");
    match h {
        "api.individual.githubcopilot.com" => Some("copilot"),
        "daily-cloudcode-pa.googleapis.com" | "cloudcode-pa.googleapis.com" => Some("antigravity"),
        "q.us-east-1.amazonaws.com" | "codewhisperer.us-east-1.amazonaws.com" | "runtime.us-east-1.kiro.dev" => Some("kiro"),
        "api2.cursor.sh" => Some("cursor"),
        _ => None,
    }
}

pub fn is_binary_data(buffer: &[u8]) -> bool {
    if buffer.is_empty() {
        return false;
    }
    let sample = &buffer[..buffer.len().min(100)];
    let mut non_printable = 0usize;
    for &b in sample {
        if (b < 0x20 && b != 0x09 && b != 0x0A && b != 0x0D) || b > 0x7E {
            non_printable += 1;
        }
    }
    (non_printable as f64 / sample.len() as f64) > 0.3
}

fn url_model(url: &str) -> Option<String> {
    let start = url.find("/models/")? + "/models/".len();
    let rest = &url[start..];
    let end = rest.find(|c: char| c == '/' || c == ':').unwrap_or(rest.len());
    let m = &rest[..end];
    if m.is_empty() { None } else { Some(m.to_string()) }
}

/// Extract model from URL path (Gemini), body (OpenAI/Anthropic), or Kiro conversationState.
pub fn extract_model(url: &str, body: &[u8]) -> Option<String> {
    let url_model = url_model(url);
    if is_binary_data(body) {
        return url_model;
    }
    let parsed: serde_json::Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(_) => return url_model,
    };
    if parsed.get("conversationState").is_some() {
        return parsed
            .pointer("/conversationState/currentMessage/userInputMessage/modelId")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }
    let model = url_model.or_else(|| {
        parsed
            .get("model")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    });
    let clean = model.clone().map(|m| m.strip_prefix("models/").unwrap_or(&m).to_string());
    if let Some(clean_name) = &clean {
        if clean_name == "gemini-3.6-flash-tiered"
            || clean_name == "gemini-3.7-flash-tiered"
            || clean_name == "gemini-3.8-flash-tiered"
        {
            let ver = if clean_name.contains("3.8") {
                "3.8"
            } else if clean_name.contains("3.7") {
                "3.7"
            } else {
                "3.6"
            };
            let raw_level = parsed
                .pointer("/request/generationConfig/thinkingConfig/thinkingLevel")
                .or_else(|| parsed.pointer("/generationConfig/thinkingConfig/thinkingLevel"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let level = {
                let l = raw_level.to_ascii_lowercase();
                if ["high", "medium", "low"].contains(&l.as_str()) { l } else { "medium".to_string() }
            };
            return Some(format!("gemini-{ver}-flash-{level}"));
        }
    }
    model
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn tool_for_host() {
        assert_eq!(get_tool_for_host("api2.cursor.sh:443"), Some("cursor"));
        assert_eq!(get_tool_for_host("unknown.example.com"), None);
    }

    #[test]
    fn kiro_header_chat() {
        let mut h = HashMap::new();
        h.insert("x-amz-target".to_string(), "KiroRuntimeService.GenerateAssistantResponse".to_string());
        assert!(is_chat_request("kiro", "/", &h));
        assert!(!is_chat_request("kiro", "/", &HashMap::new()));
    }

    #[test]
    fn extract_gemini_url_model() {
        assert_eq!(extract_model("/v1beta/models/gemini-2.5-pro:generateContent", b"{}"), Some("gemini-2.5-pro".into()));
    }

    #[test]
    fn tiered_level() {
        let body = br#"{"model":"models/gemini-3.8-flash-tiered","generationConfig":{"thinkingConfig":{"thinkingLevel":"HIGH"}}}"#;
        assert_eq!(extract_model("/x", body), Some("gemini-3.8-flash-high".into()));
    }
}
