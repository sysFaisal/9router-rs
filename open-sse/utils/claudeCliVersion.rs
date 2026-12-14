//! port dari 9router `open-sse/utils/claudeCliVersion.js` — 1:1.
//!
//! ponytail: `fetchImpl`/`AbortController` asal dipetakan ke
//! `reqwest::Client` + `tokio::time::timeout(TIMEOUT_MS)`; header `Accept`
//! dan URL persis asal. State module-level (`fallback`/`current`/
//! `nextCheckAt`/`inflight`) menjadi `Mutex`/`OnceLock`.

#![allow(dead_code)]

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// `NPM_URL` asal.
pub const NPM_URL: &str = "https://registry.npmjs.org/@anthropic-ai/claude-code/latest";
/// `TTL_MS` asal.
pub const TTL_MS: u64 = 6 * 60 * 60 * 1000;
/// `RETRY_MS` asal.
pub const RETRY_MS: u64 = 10 * 60 * 1000;
/// `TIMEOUT_MS` asal.
pub const TIMEOUT_MS: u64 = 3000;

fn valid_version(v: &str) -> bool {
    // VERSION_RE = /^\d+\.\d+\.\d+$/
    let parts: Vec<&str> = v.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

fn cmp_version(a: &str, b: &str) -> i64 {
    let pa: Vec<i64> = a.split('.').map(|p| p.parse().unwrap_or(0)).collect();
    let pb: Vec<i64> = b.split('.').map(|p| p.parse().unwrap_or(0)).collect();
    for i in 0..3 {
        let x = pa.get(i).cloned().unwrap_or(0);
        let y = pb.get(i).cloned().unwrap_or(0);
        if x != y {
            return x - y;
        }
    }
    0
}

struct CliVersionState {
    fallback: String,
    current: Option<String>,
    next_check_at_ms: u128,
}

fn state() -> &'static Mutex<CliVersionState> {
    static STATE: OnceLock<Mutex<CliVersionState>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(CliVersionState {
            fallback: "2.1.322".to_string(),
            current: None,
            next_check_at_ms: 0,
        })
    })
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `pinned` asal: env `CLAUDE_CLI_VERSION` valid.
fn pinned() -> Option<String> {
    std::env::var("CLAUDE_CLI_VERSION")
        .ok()
        .filter(|v| valid_version(v))
}

/// `setClaudeCliFallback(version)` asal.
pub fn set_claude_cli_fallback(version: &str) {
    if !valid_version(version) {
        return;
    }
    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    if cmp_version(version, &state.fallback) > 0 {
        state.fallback = version.to_string();
    }
}

/// `getClaudeCliVersion()` asal.
pub fn get_claude_cli_version() -> String {
    if let Some(pinned) = pinned() {
        return pinned;
    }
    let state = state().lock().unwrap_or_else(|e| e.into_inner());
    match &state.current {
        Some(current) if cmp_version(current, &state.fallback) > 0 => current.clone(),
        _ => state.fallback.clone(),
    }
}

async fn lookup(client: &reqwest::Client) {
    let result = tokio::time::timeout(Duration::from_millis(TIMEOUT_MS), async {
        let response = client
            .get(NPM_URL)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !response.status().is_success() {
            return Err(format!("npm {}", response.status().as_u16()));
        }
        let json: serde_json::Value = response
            .json()
            .await
            .map_err(|e| e.to_string())?;
        let version = json
            .get("version")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        if !valid_version(&version) {
            return Err("bad version".to_string());
        }
        Ok::<String, String>(version)
    })
    .await;

    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    match result {
        Ok(Ok(version)) => {
            state.current = Some(version);
            state.next_check_at_ms = now_ms() + TTL_MS as u128;
        }
        _ => {
            state.next_check_at_ms = now_ms() + RETRY_MS as u128;
        }
    }
}

/// `ensureClaudeCliVersion(fetchImpl)` asal.
pub async fn ensure_claude_cli_version(client: &reqwest::Client) -> String {
    if pinned().is_some() {
        return get_claude_cli_version();
    }
    let should_lookup = {
        let state = state().lock().unwrap_or_else(|e| e.into_inner());
        now_ms() >= state.next_check_at_ms
    };
    if should_lookup {
        lookup(client).await;
    }
    get_claude_cli_version()
}

/// `applyClaudeCliVersion(headers)` asal — rewrite `claude-cli/x.y.z`
/// (`UA_RE` global) ke versi live; bentuk object/array dipertahankan.
pub fn apply_claude_cli_version(headers: &serde_json::Value) -> serde_json::Value {
    let v = get_claude_cli_version();
    if !valid_version(&v) || cmp_version(&v, "1.0.0") < 0 {
        return headers.clone();
    }
    fn fix(value: &serde_json::Value, version: &str) -> serde_json::Value {
        match value {
            serde_json::Value::String(s) => {
                serde_json::Value::String(replace_ua_version(s, version))
            }
            other => other.clone(),
        }
    }
    match headers {
        serde_json::Value::Array(pairs) => serde_json::Value::Array(
            pairs
                .iter()
                .map(|pair| match pair.as_array() {
                    Some(arr) if arr.len() == 2 => {
                        serde_json::json!([arr[0].clone(), fix(&arr[1], &v)])
                    }
                    _ => pair.clone(),
                })
                .collect(),
        ),
        serde_json::Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, val) in map.iter() {
                out.insert(k.clone(), fix(val, &v));
            }
            serde_json::Value::Object(out)
        }
        other => other.clone(),
    }
}

fn replace_ua_version(text: &str, version: &str) -> String {
    // UA_RE = /claude-cli\/\d+\.\d+\.\d+/g
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find("claude-cli/") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + "claude-cli/".len()..];
        let mut end = 0usize;
        let mut segments = 0;
        let bytes = after.as_bytes();
        let mut i = 0;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == 0 {
            out.push_str("claude-cli/");
            rest = after;
            continue;
        }
        segments += 1;
        end = i;
        for _ in 0..2 {
            if end < bytes.len() && bytes[end] == b'.' {
                let mut j = end + 1;
                let start = j;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                if j > start {
                    segments += 1;
                    end = j;
                }
            }
        }
        if segments == 3 {
            out.push_str(&format!("claude-cli/{}", version));
            rest = &after[end..];
        } else {
            out.push_str("claude-cli/");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

pub fn module_name() -> &'static str {
    "open-sse/utils/claudeCliVersion.js"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_and_ua_rewrite() {
        assert!(cmp_version("2.2.0", "2.1.322") > 0);
        assert!(cmp_version("2.1.322", "2.1.322") == 0);
        assert!(valid_version("2.1.322"));
        assert!(!valid_version("latest"));
        assert_eq!(
            replace_ua_version("claude-cli/1.0.0 (external, cli)", "2.1.337"),
            "claude-cli/2.1.337 (external, cli)"
        );
    }
}
