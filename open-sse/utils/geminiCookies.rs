//! port dari 9router `open-sse/utils/geminiCookies.js` — 1:1.

#![allow(dead_code)]

use serde_json::Value;

fn cookie_pairs_from_json(raw: &str) -> Vec<String> {
    if !raw.starts_with('{') {
        return Vec::new();
    }
    let Ok(parsed) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let cookies = match parsed.get("cookies") {
        Some(c) if c.is_object() && !c.is_array() => c.clone(),
        _ => parsed.clone(),
    };
    let Some(obj) = cookies.as_object() else {
        return Vec::new();
    };
    obj.iter()
        .filter(|(_, value)| {
            value
                .as_str()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
        })
        .map(|(name, value)| format!("{}={}", name, value.as_str().unwrap_or("").trim()))
        .collect()
}

/// `normalizeGeminiCookieInput(raw, cookieName = "__Secure-1PSID")` asal.
pub fn normalize_gemini_cookie_input(raw: &str, cookie_name: Option<&str>) -> String {
    let cookie_name = cookie_name.unwrap_or("__Secure-1PSID");
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let json_pairs = cookie_pairs_from_json(trimmed);
    if !json_pairs.is_empty() {
        return json_pairs.join("; ");
    }
    if trimmed.contains('=') {
        trimmed.to_string()
    } else {
        format!("{}={}", cookie_name, trimmed)
    }
}

/// `normalizeGeminiValidationCookie(raw)` asal.
pub fn normalize_gemini_validation_cookie(raw: &str) -> Option<String> {
    let stripped = strip_cookie_prefix(raw.trim());
    let cookie = normalize_gemini_cookie_input(&stripped, None);
    let psid = cookie
        .split(';')
        .map(|part| part.trim())
        .find(|part| part.to_lowercase().starts_with("__secure-1psid="));
    let psid = psid?;
    if psid[psid.find('=')? + 1..].trim().is_empty() {
        return None;
    }
    Some(cookie)
}

/// `raw.trim().replace(/^cookie:\s*/i, "")` asal.
fn strip_cookie_prefix(raw: &str) -> String {
    let lower = raw.to_lowercase();
    if lower.starts_with("cookie:") {
        raw["cookie:".len()..].trim_start().to_string()
    } else {
        raw.to_string()
    }
}

pub fn module_name() -> &'static str {
    "open-sse/utils/geminiCookies.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_bare_psid_and_header_prefix() {
        assert_eq!(normalize_gemini_cookie_input("abc", None), "__Secure-1PSID=abc");
        assert_eq!(
            normalize_gemini_validation_cookie("Cookie: __Secure-1PSID=abc; other=1").as_deref(),
            Some("__Secure-1PSID=abc; other=1")
        );
        assert_eq!(normalize_gemini_validation_cookie("other=1"), None);
        assert_eq!(normalize_gemini_validation_cookie("__Secure-1PSID="), None);
    }
}
